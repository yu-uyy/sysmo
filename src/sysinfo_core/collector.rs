//! Reads the system information using the `SysInfo` crate and turns it into [`SnapShot`].
//!
//! Making the collecter live in it's own thead so it never freezes the UI.
// Debating if I should add temperature monitor too.

use crate::ratatui_core::event;
use crate::sysinfo_core::model::*;
use color_eyre::Result;
use color_eyre::eyre::Ok;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Instant, SystemTime};
use sysinfo::{
    Disks, MINIMUM_CPU_UPDATE_INTERVAL, Networks, Pid, ProcessRefreshKind, ProcessesToUpdate,
    System, UpdateKind, Users,
};
pub struct Collector {
    sys: System,
    networks: Networks,
    disks: Disks, //  tmpfs mounts and network are excluded by default under Linux. Check how I want to deal with it later.
    users: Users,
    last_collected: Instant,
    process_kind: ProcessRefreshKind,
    last_disk_io: HashMap<String, (u64, u64)>,
}

impl Collector {
    /// Create the collector and take the first reading.
    ///
    /// CPU and network values are delta so they only become meaningful after the second refresh.
    /// The collector thread waits [`MINIMUM_CPU_UPDATE_INTERVAL`] before the first real snapshot.
    pub fn new() -> Result<Self> {
        let mut sys = System::new()?;
        // Skip per-thread entries on Linux; I might add an option for the user to filter this later on.
        let process_kind = ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            .with_user(sysinfo::UpdateKind::OnlyIfNotSet)
            .without_tasks();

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

    pub fn collect(&mut self) -> SystemSnapshot {
        let now = Instant::now();
        let secs = now
            .duration_since(self.last_collected)
            .as_secs_f64()
            .max(0.001);
        self.last_collected = now;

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
        nets.sort_by(|a, b| a.name.cmp(&b.name));

        let mut last_disk_io = std::mem::take(&mut self.last_disk_io);

        let disks = self
            .disks
            .iter()
            .filter(|d| d.total_space() > 0)
            .map(|d| {
                let name = d.name().to_string_lossy().into_owned();

                let u = d.usage();
                let read_total = u.total_read_bytes;
                let write_total = u.total_written_bytes;

                let (read_rate, write_rate) = last_disk_io
                    .remove(&name)
                    .map(|(prev_r, prev_w)| {
                        (
                            (read_total.saturating_sub(prev_r) as f64 / secs) as u64,
                            (write_total.saturating_sub(prev_w) as f64 / secs) as u64,
                        )
                    })
                    .unwrap_or((0, 0));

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

        let procs = self
            .sys
            .processes()
            .values()
            .map(|p| ProcessInfo {
                pid: p.pid().as_u32(),
                name: p.name().to_string_lossy().into_owned(),
                cpu_used: p.cpu_usage() / core_count,
                // This needs administrator privelage in windows, there is a bug in here. Fix it later, but do I care about winslop?
                cmd: p
                    .cmd()
                    // Converting OsString to String is so disgusting yucky. I might need to trim it, let's see later.
                    .iter()
                    .map(|a| a.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" "),
                memory_used: p.memory(),
                status: format!("{:?}", p.status()),
                user: p
                    .user_id()
                    .and_then(|uid| self.users.get_user_by_id(uid))
                    .map(|u| u.name().to_owned())
                    .unwrap_or_default(),
            })
            .collect();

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

    /// Send a kill signal and describe the outcome for the footer.
    pub fn kill(&self, pid: u32) -> String {
        if pid <= 1 || pid == std::process::id() {
            return format!("Refusing to kill PID {pid}");
        }
        match self.sys.process(Pid::from_u32(pid)) {
            Some(p) => {
                let name = p.name().to_string_lossy().into_owned();
                if p.kill() {
                    format!("Sent kill signal to {name} ({pid})")
                } else {
                    format!("Could not kill {name} ({pid}); permission denied?")
                }
            }
            None => format!("Process {pid} no longer exists"),
        }
    }
}
