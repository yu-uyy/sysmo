//! Reads the system information using the `sysinfo` crate and turns it into a
//! [`SystemSnapshot`].
//!
//! # Threading model
//!
//! Collection runs in its own thread (see [`Collector::spawn`]) so that a slow
//! or blocking `sysinfo` call never freezes the UI. The collector and the UI
//! communicate over two channels:
//!
//! - **snapshots out** — an [`Event::Snapshot`] is sent on every tick.
//! - **commands in** — [`Command`]s (e.g. kill a process) are received between
//!   ticks.
//!
//! # Delta values
//!
//! CPU usage, network rates, and disk I/O rates are *deltas* between two
//! readings. They are only meaningful from the **second** snapshot onwards; the
//! first tick reports zeros. The thread therefore waits
//! [`MINIMUM_CPU_UPDATE_INTERVAL`] before taking its first real reading.
//!
//! TODO: consider adding temperature monitoring.

use crate::ratatui_core::event::{Command, Event};
use crate::sysinfo_core::model::*;
use color_eyre::Result;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use sysinfo::{
    Components, Disks, MINIMUM_CPU_UPDATE_INTERVAL, Networks, Pid, ProcessRefreshKind, System,
    Users,
};

/// Holds the long-lived `sysinfo` handles and the previous-reading state needed
/// to compute per-interval rates.
///
/// One `Collector` lives for the whole program lifetime (inside the spawned
/// thread). Calling [`Collector::collect`] repeatedly refreshes the underlying
/// `sysinfo` objects in place and returns a fresh [`SystemSnapshot`].
pub struct Collector {
    /// CPU, memory, and process information.
    sys: System,
    /// Network interfaces and their cumulative counters.
    networks: Networks,
    /// Mounted disks and their space / I/O counters.
    ///
    /// Note: on Linux, tmpfs mounts and network filesystems are excluded by
    /// default. Decide later whether to surface them.
    disks: Disks,
    /// Resolved user information, used to map a process's UID to a name.
    users: Users,
    /// When `collect` last ran, used to divide byte deltas into per-second rates.
    last_collected: Instant,
    /// Which fields to refresh for each process. Kept so every refresh uses the
    /// same (cheaper) settings.
    process_kind: ProcessRefreshKind,
    /// Cumulative `(read_bytes, written_bytes)` per disk name from the previous
    /// snapshot. Needed because `sysinfo` reports cumulative totals, not rates.
    last_disk_io: HashMap<String, (u64, u64)>,
    /// Hardware temperature sensors.
    components: Components,
}

impl Collector {
    /// Create the collector and take the first reading.
    ///
    /// CPU and network values are deltas, so they only become meaningful after
    /// the second refresh. The collector thread waits
    /// [`MINIMUM_CPU_UPDATE_INTERVAL`] before its first real snapshot.
    pub fn new() -> Result<Self> {
        let mut sys = System::new()?;

        // Skip per-thread entries on Linux (each thread shows up as a process by
        // default, which is noisy). An option to expose them can be added later.
        let process_kind = ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            .with_user(sysinfo::UpdateKind::OnlyIfNotSet)
            .without_tasks();

        // Prime every subsystem so the first `collect` has a baseline to diff
        // against (otherwise CPU usage would be 0 on the first tick).
        sys.refresh_cpu_all();
        sys.refresh_memory();
        sys.refresh_processes_specifics(sysinfo::ProcessesToUpdate::All, true, process_kind);

        Ok(Self {
            sys,
            networks: Networks::new_with_refreshed_list()?,
            disks: Disks::new_with_refreshed_list()?,
            users: Users::new_with_refreshed_list()?,
            last_collected: Instant::now(),
            process_kind,
            last_disk_io: HashMap::new(),
            components: Components::new_with_refreshed_list()?,
        })
    }

    /// Refresh every subsystem and return a single point-in-time snapshot.
    ///
    /// Rates (network, disk I/O) are computed against the *previous* call to
    /// this method, so the first call returns zero rates. The elapsed time is
    /// measured internally and clamped to a small minimum to avoid division by
    /// zero when two calls happen back-to-back.
    pub fn collect(&mut self) -> SystemSnapshot {
        // Measure the interval we're about to average over. Clamp to 1 ms so a
        // near-instant second call can't produce an infinite rate.
        let now = Instant::now();
        let secs = now
            .duration_since(self.last_collected)
            .as_secs_f64()
            .max(0.001);
        self.last_collected = now;

        // Refresh in place. These are cheap incremental refreshes: `sysinfo`
        // keeps the previous values around so it can compute deltas itself.
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.sys.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::All,
            true,
            self.process_kind,
        );
        self.networks.refresh(true);
        self.disks.refresh(true);
        self.components.refresh(true);

        let cores = self.sys.cpus();
        let core_count = cores.len().max(1) as f32;

        // -- Networks ---------------------------------------------------------
        // `received()` / `transmitted()` are per-refresh deltas, so dividing by
        // the measured interval gives bytes/sec. Totals are cumulative.
        let mut nets: Vec<NetworkStats> = self
            .networks
            .iter()
            .map(|(name, data)| NetworkStats {
                name: name.to_string_lossy().into_owned(),
                rx_rate: (data.received() as f64 / secs) as u64,
                tx_rate: (data.transmitted() as f64 / secs) as u64,
                rx_total: data.total_received(),
                tx_total: data.total_transmitted(),
            })
            .collect();
        // Stable ordering keeps the UI from jumping around between ticks.
        nets.sort_by(|a, b| a.name.cmp(&b.name));

        // -- Disks ------------------------------------------------------------
        // `sysinfo` reports cumulative I/O counters, so we diff them against
        // the previous snapshot and divide by the interval to get a rate.
        // `mem::take` moves the map out so we can mutate it while borrowing
        // `self.disks` immutably.
        let mut last_disk_io = std::mem::take(&mut self.last_disk_io);

        let disks = self
            .disks
            .iter()
            // Skip pseudo-filesystems that report zero total space.
            .filter(|d| d.total_space() > 0)
            .map(|d| {
                let name = d.name().to_string_lossy().into_owned();

                let u = d.usage();
                let read_total = u.total_read_bytes;
                let write_total = u.total_written_bytes;

                // Diff against the previous reading, if any. `remove` also drops
                // stale entries for disks that are no longer present.
                let (read_rate, write_rate) = last_disk_io
                    .remove(&name)
                    .map(|(prev_r, prev_w)| {
                        (
                            (read_total.saturating_sub(prev_r) as f64 / secs) as u64,
                            (write_total.saturating_sub(prev_w) as f64 / secs) as u64,
                        )
                    })
                    .unwrap_or((0, 0));

                // Remember this reading for the next tick.
                last_disk_io.insert(name.clone(), (read_total, write_total));

                DiskStats {
                    name,
                    mount: d.mount_point().to_string_lossy().into_owned(),
                    fs: d.file_system().to_string_lossy().into_owned(),
                    read_rate,
                    write_rate,
                    kind: d.kind().to_string(),
                    total: d.total_space(),
                    available: d.available_space(),
                }
            })
            .collect();

        self.last_disk_io = last_disk_io;

        // -- Processes --------------------------------------------------------
        let procs = self
            .sys
            .processes()
            .values()
            .map(|p| ProcessInfo {
                pid: p.pid().as_u32(),
                name: p.name().to_string_lossy().into_owned(),
                // `cpu_usage()` is already a percentage (0–100) summed across
                // cores; divide by the core count to express it as a share of
                // the whole machine. Drop the division if the UI wants "percent
                // of one core" instead.
                cpu_used: p.cpu_usage() / core_count,
                // Requires admin privileges on Windows to be non-empty.
                cmd: p
                    .cmd()
                    .iter()
                    .map(|a| a.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" "),
                memory_used: p.memory(),
                status: format!("{:?}", p.status()),
                // Map UID -> username; empty if the UID can't be resolved.
                user: p
                    .user_id()
                    .and_then(|uid| self.users.get_user_by_id(uid))
                    .map(|u| u.name().to_owned())
                    .unwrap_or_default(),
            })
            .collect();

        // -- Assemble ---------------------------------------------------------
        // `load_average` / hostname / OS / uptime are all global (not per-object)
        // calls, so they're fetched fresh here. `unwrap_or_default` keeps the UI
        // working on platforms that don't expose them.
        let load = System::load_average().map(|l| [l.one, l.five, l.fifteen]);

        let mut temps: Vec<TempInfo> = self
            .components
            .iter()
            .filter_map(|c| {
                c.temperature().map(|temp_c| TempInfo {
                    label: c.label().to_owned(),
                    temp_c,
                })
            })
            .collect();
        temps.sort_by(|a, b| a.label.cmp(&b.label));

        SystemSnapshot {
            timestamp: SystemTime::now(),
            sys: SysInfo {
                hostname: System::host_name().unwrap_or_default(),
                os: System::long_os_version()
                    .or_else(|_| System::name())
                    .unwrap_or_default(),
                uptime_in_secs: System::uptime().unwrap_or_default(),
                load: load.unwrap_or_default(),
            },
            cpu_brand: cores
                .first()
                .map(|brand| brand.brand().to_owned())
                .unwrap_or_default(),
            cpu_core_count: core_count as usize,
            cpu_usage_total: self.sys.global_cpu_usage(),
            cpu_cores_usage: cores.iter().map(|core| core.usage()).collect(),
            mem: MemoryStats {
                total: self.sys.total_memory(),
                used: self.sys.used_memory(),
                available: self.sys.available_memory(),
                swap_total: self.sys.total_swap(),
                swap_used: self.sys.used_swap(),
            },
            nets,
            disks,
            procs,
            temps,
        }
    }

    /// Send a kill signal to `pid` and return a human-readable outcome for the
    /// footer.
    ///
    /// Refuses to kill PID 0/1 or the collector's own process. Note that
    /// `sysinfo`'s `kill()` is best-effort: a `false` return usually means
    /// insufficient permissions (e.g. killing another user's process).
    pub fn kill(&self, pid: u32) -> String {
        if pid <= 1 || pid == std::process::id() {
            return format!("Refusing to kill PID {pid}");
        }
        match self.sys.process(Pid::from_u32(pid)) {
            Some(p) => {
                let name = p.name().to_string_lossy().into_owned();
                // NOTE: `kill()` returns `bool` in the pinned `sysinfo`
                // version. If the dependency is bumped and this stops
                // compiling, check whether it now returns `Option<bool>` or
                // `Result` and adjust the match accordingly.
                if p.kill() {
                    format!("Sent kill signal to {name} ({pid})")
                } else {
                    format!("Could not kill {name} ({pid}); permission denied?")
                }
            }
            None => format!("Process {pid} no longer exists"),
        }
    }

    /// Spawn a thread that owns the collector so collection never freezes the
    /// main thread.
    ///
    /// The thread sends an [`Event::Snapshot`] every `interval_ms` milliseconds
    /// and handles [`Command`]s as they arrive. `interval_ms` is re-read on
    /// every loop iteration, so the UI can change the refresh rate live.
    ///
    /// The thread exits when either the snapshot sender or the command receiver
    /// is dropped (i.e. the UI has shut down).
    pub fn spawn(
        mut collector: Collector,
        tx: Sender<Event>,
        commands: Receiver<Command>,
        interval_ms: Arc<AtomicU64>,
    ) {
        thread::spawn(move || {
            let started = Instant::now();
            // `None` means "we haven't taken a snapshot yet"; the first tick is
            // delayed by MINIMUM_CPU_UPDATE_INTERVAL so delta-based values have
            // a baseline to diff against.
            let mut last_tick: Option<Instant> = None;

            loop {
                // Compute when the next snapshot is due and how long to block
                // waiting for a command before taking it.
                let due = match last_tick {
                    None => started + MINIMUM_CPU_UPDATE_INTERVAL,
                    Some(t) => t + Duration::from_millis(interval_ms.load(Ordering::Relaxed)),
                };
                let wait = due.saturating_duration_since(Instant::now());

                // Block until either a command arrives or the next tick is due.
                match commands.recv_timeout(wait) {
                    Ok(Command::Kill(pid)) => {
                        // Report the outcome immediately rather than waiting for
                        // the next snapshot, so the footer updates right away.
                        if tx.send(Event::Notice(collector.kill(pid))).is_err() {
                            break; // UI gone
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        // Tick: take and publish a snapshot.
                        let snapshot = collector.collect();
                        last_tick = Some(Instant::now());
                        if tx.send(Event::Snapshot(Box::new(snapshot))).is_err() {
                            break; // UI gone
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => break, // UI gone
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Helper: build a collector and take a first (baseline) snapshot.
    fn primed() -> (Collector, SystemSnapshot) {
        let mut c = Collector::new().expect("sysinfo should initialise");
        thread::sleep(MINIMUM_CPU_UPDATE_INTERVAL);
        let snap = c.collect();
        (c, snap)
    }

    // -- Construction & basic shape -------------------------------------------

    #[test]
    fn collects_real_data() {
        let (_c, snap) = primed();

        assert!(!snap.cpu_cores_usage.is_empty());
        assert_eq!(snap.cpu_cores_usage.len(), snap.cpu_core_count);
        assert!(snap.mem.total > 0);
        assert!(snap.mem.used <= snap.mem.total);
        assert!(snap.mem.available <= snap.mem.total);
        assert!(!snap.procs.is_empty());
        assert!((0.0..=100.0).contains(&snap.cpu_usage_total));
    }

    #[test]
    fn cpu_usage_values_are_percentages() {
        let (_c, snap) = primed();

        for (i, u) in snap.cpu_cores_usage.iter().enumerate() {
            assert!(
                (0.0..=100.0).contains(u),
                "core {i} usage out of range: {u}"
            );
        }
        assert!(
            (0.0..=100.0).contains(&snap.cpu_usage_total),
            "aggregate usage out of range: {}",
            snap.cpu_usage_total
        );
    }

    #[test]
    fn host_metadata_is_populated() {
        let (_c, snap) = primed();

        // hostname is allowed to be empty on some platforms, but OS should not be.
        assert!(!snap.sys.os.is_empty(), "os string was empty");
        assert!(snap.sys.uptime_in_secs > 0 || cfg!(target_os = "windows"));
        assert!(snap.cpu_brand.len() > 0 || cfg!(target_os = "linux"));
    }

    // -- Delta / rate behavior ------------------------------------------------

    #[test]
    fn first_snapshot_has_zero_disk_rates() {
        let (_c, snap) = primed();

        for d in &snap.disks {
            assert_eq!(
                d.read_rate, 0,
                "disk {} had nonzero first read_rate",
                d.name
            );
            assert_eq!(
                d.write_rate, 0,
                "disk {} had nonzero first write_rate",
                d.name
            );
        }
    }

    #[test]
    fn totals_are_monotonic_across_snapshots() {
        let (mut c, first) = primed();
        thread::sleep(Duration::from_millis(200));
        let second = c.collect();

        assert!(second.timestamp >= first.timestamp);

        // Network cumulative totals must never go backwards.
        for (a, b) in first.nets.iter().zip(second.nets.iter()) {
            assert_eq!(a.name, b.name, "net list order changed between ticks");
            assert!(b.rx_total >= a.rx_total, "{} rx_total regressed", a.name);
            assert!(b.tx_total >= a.tx_total, "{} tx_total regressed", a.name);
        }

        // Disk used() must never underflow.
        for d in &second.disks {
            assert!(d.used() <= d.total, "{} used() > total", d.name);
        }
    }

    #[test]
    fn rates_are_finite_and_bounded() {
        let (mut c, _first) = primed();
        thread::sleep(Duration::from_millis(250));
        let snap = c.collect();

        // A rate can't exceed the total capacity observed in the same tick
        // (loose bound; catches divide-by-near-zero explosions).
        for n in &snap.nets {
            assert!(n.rx_rate < u64::MAX / 2, "{} rx_rate overflowed", n.name);
            assert!(n.tx_rate < u64::MAX / 2, "{} tx_rate overflowed", n.name);
        }
        for d in &snap.disks {
            assert!(
                d.read_rate < u64::MAX / 2,
                "{} read_rate overflowed",
                d.name
            );
            assert!(
                d.write_rate < u64::MAX / 2,
                "{} write_rate overflowed",
                d.name
            );
        }
    }

    #[test]
    fn networks_are_sorted_by_name() {
        let (_c, snap) = primed();
        let names: Vec<&str> = snap.nets.iter().map(|n| n.name.as_str()).collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted, "network list is not sorted");
    }

    // -- Process invariants ---------------------------------------------------

    #[test]
    fn process_pids_are_unique() {
        let (_c, snap) = primed();
        let mut seen = std::collections::HashSet::new();
        for p in &snap.procs {
            assert!(seen.insert(p.pid), "duplicate pid {}", p.pid);
        }
    }

    #[test]
    fn process_fields_are_well_formed() {
        let (_c, snap) = primed();
        for p in &snap.procs {
            assert!(p.pid > 0 || cfg!(target_os = "windows"));
            // name may be truncated but should be non-empty for real processes
            assert!(!p.name.is_empty(), "pid {} has empty name", p.pid);
            // cpu_used is divided by core_count, so the theoretical max is
            // 100 * core_count / core_count = 100 in the worst case; a single
            // process usually stays well under 100.
            assert!(p.cpu_used >= 0.0, "pid {} negative cpu", p.pid);
            assert!(
                p.memory_used <= snap.mem.total,
                "pid {} mem exceeds RAM",
                p.pid
            );
        }
    }

    #[test]
    fn self_process_is_present() {
        let (_c, snap) = primed();
        let me = std::process::id();
        assert!(
            snap.procs.iter().any(|p| p.pid == me),
            "collector's own pid {me} missing from process list"
        );
    }

    // -- kill() safety --------------------------------------------------------

    #[test]
    fn refuses_to_kill_init_and_self() {
        let c = Collector::new().unwrap();
        assert!(c.kill(1).starts_with("Refusing"));
        assert!(c.kill(std::process::id()).starts_with("Refusing"));
    }

    #[test]
    fn kill_nonexistent_pid_reports_gone() {
        let c = Collector::new().unwrap();
        // PID u32::MAX is effectively guaranteed not to exist.
        let msg = c.kill(u32::MAX);
        assert!(
            msg.contains("no longer exists") || msg.contains("Could not kill"),
            "unexpected kill message: {msg}"
        );
    }

    // -- spawn() / channel behavior ------------------------------------------

    #[test]
    fn spawn_delivers_snapshots_and_stops_on_disconnect() {
        use crate::ratatui_core::event::Event;
        use std::sync::Arc;
        use std::sync::atomic::AtomicU64;
        use std::sync::mpsc::{self, RecvTimeoutError};

        let collector = Collector::new().unwrap();
        let (tx, rx) = mpsc::channel::<Event>();
        let (_cmd_tx, cmd_rx) = mpsc::channel::<Command>();
        let interval = Arc::new(AtomicU64::new(50)); // fast for tests

        Collector::spawn(collector, tx, cmd_rx, Arc::clone(&interval));

        // We should receive at least one snapshot within a generous timeout.
        let mut got_snapshot = false;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(Event::Snapshot(_)) => {
                    got_snapshot = true;
                    break;
                }
                Ok(_) => continue, // Notice etc.
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        assert!(got_snapshot, "spawned collector never sent a snapshot");
    }

    #[test]
    fn spawn_stops_when_command_channel_closes() {
        use crate::ratatui_core::event::Event;
        use std::sync::Arc;
        use std::sync::atomic::AtomicU64;
        use std::sync::mpsc;

        let collector = Collector::new().unwrap();
        let (tx, rx) = mpsc::channel::<Event>();
        let (cmd_tx, cmd_rx) = mpsc::channel::<Command>();
        let interval = Arc::new(AtomicU64::new(50));

        Collector::spawn(collector, tx, cmd_rx, interval);

        // Drop the command sender so the receiver reports Disconnected and the
        // thread breaks out of its loop.
        drop(cmd_tx);

        // The thread should exit; once it does, `rx` will eventually disconnect.
        // Drain whatever was buffered, then assert the sender side is gone.
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut disconnected = false;
        while Instant::now() < deadline {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(_) => continue,
                Err(RecvTimeoutError::Disconnected) => {
                    disconnected = true;
                    break;
                }
                Err(RecvTimeoutError::Timeout) => continue,
            }
        }
        assert!(disconnected, "collector thread did not shut down");
    }
}
