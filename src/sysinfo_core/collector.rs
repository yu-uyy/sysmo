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
    Disks, MINIMUM_CPU_UPDATE_INTERVAL, Networks, Pid, ProcessRefreshKind, System, Users,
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
