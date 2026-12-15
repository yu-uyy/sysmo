//! Every data type required in a functioning system monitor and to be shown in the UI.
//!
//! The struct fields are collected using the `sysinfo` crate.

use std::time::SystemTime;

#[derive(Debug, Clone)]
pub struct SystemSnapshot {
    /// When this snapshot was collected. Used to compute rates and detect
    /// stale data in the UI.
    pub timestamp: SystemTime,
    /// The host system information.
    pub sys: SysInfo,
    /// The brand of the host CPU.
    pub cpu_brand: String,
    /// Number of cores available in the CPU.
    pub cpu_core_count: usize,
    /// Aggregate CPU usage across all cores, as a percentage (0.0–100.0).
    pub cpu_usage_total: f32,
    /// Usage of each individual CPU core, as a percentage (0.0–100.0).
    pub cpu_cores_usage: Vec<f32>,
    /// The memory status of the host system.
    pub mem: MemoryStats,
    /// The network status of the host system.
    pub nets: Vec<NetworkStats>,
    /// The disk status of the host system.
    pub disks: Vec<DiskStats>,
    /// Every running process in the system.
    pub procs: Vec<ProcessInfo>,
    /// Temperature sensor readings in Celsius.
    pub temps: Vec<TempInfo>,
}

impl Default for SystemSnapshot {
    fn default() -> Self {
        Self {
            timestamp: SystemTime::now(),
            sys: SysInfo::default(),
            cpu_brand: String::new(),
            cpu_core_count: 0,
            cpu_usage_total: 0.0,
            cpu_cores_usage: Vec::new(),
            mem: MemoryStats::default(),
            nets: Vec::new(),
            disks: Vec::new(),
            procs: Vec::new(),
            temps: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SysInfo {
    pub hostname: String,
    /// Long OS description, e.g. `"NixOS 24.05"` (from `sysinfo`'s
    /// `long_os_version()` when available).
    pub os: String,
    pub uptime_in_secs: u64,
    /// System load averages over the last 1, 5, and 15 minutes.
    /// Represents the average number of runnable (or I/O waiting) processes;
    /// compare against CPU core count to gauge system saturation.
    pub load: [f64; 3],
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MemoryStats {
    /// Total physical memory, in bytes.
    pub total: u64,
    /// Used physical memory, in bytes (`sysinfo`'s `used_memory`, which
    /// excludes reclaimable cache).
    pub used: u64,
    /// Memory available to new allocations, in bytes (`sysinfo`'s
    /// `available_memory`; may exceed `total - used`).
    pub available: u64,
    /// Total swap space, in bytes.
    pub swap_total: u64,
    /// Used swap space, in bytes.
    pub swap_used: u64,
}

impl MemoryStats {
    pub fn used_ratio(&self) -> f64 {
        ratio(self.used, self.total)
    }

    pub fn swap_ratio(&self) -> f64 {
        ratio(self.swap_used, self.swap_total)
    }
}

pub fn ratio(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Default)]
pub struct DiskStats {
    /// Name of the storage device.
    pub name: String,
    /// The directory path where the device is mounted and accessible in the
    /// filesystem (e.g. `/`, `/home`, `/mnt/usb`). Empty if not mounted.
    pub mount: String,
    /// Filesystem type of the device (e.g. `ext4`, `ntfs`, `apfs`, `tmpfs`).
    pub fs: String,
    /// Kind of device (e.g. `disk`, `part`, `loop`, `network`), indicating
    /// whether it's a whole disk, a partition, a loopback device, etc.
    pub kind: String,
    /// Total disk space, in bytes.
    pub total: u64,
    /// Available disk space, in bytes.
    pub available: u64,
    /// Bytes read per second since the previous snapshot.
    pub read_rate: u64,
    /// Bytes written per second since the previous snapshot.
    pub write_rate: u64,
}

impl DiskStats {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }

    pub fn used_ratio(&self) -> f64 {
        ratio(self.used(), self.total)
    }
}

#[derive(Debug, Clone, Default)]
pub struct ProcessInfo {
    pub pid: u32,
    /// Name of the process (e.g. the executable name).
    pub name: String,
    /// Full command line, if available.
    pub cmd: String,
    /// CPU usage of the process, as a percentage (0.0–100.0).
    pub cpu_used: f32,
    /// Resident memory used by the process, in bytes.
    pub memory_used: u64,
    /// The process current execution state, e.g. `R` (running), `S` (sleeping),
    /// `Z` (zombie), `T` (stopped).
    pub status: String,
    /// User that owns the process.
    pub user: String,
}

#[derive(Debug, Clone, Default)]
pub struct TempInfo {
    pub label: String,
    pub temp_c: f32,
}

#[derive(Debug, Clone, Default)]
pub struct NetworkStats {
    pub name: String,
    /// Bytes per second received since the previous snapshot.
    pub rx_rate: u64,
    /// Bytes per second transmitted since the previous snapshot.
    pub tx_rate: u64,
    /// Total bytes received since the interface came up.
    pub rx_total: u64,
    /// Total bytes transmitted since the interface came up.
    pub tx_total: u64,
}

/// Loopback interfaces are excluded from the aggregate network graphs.
pub fn is_loopback(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "lo" || lower == "lo0" || lower.starts_with("loopback")
}

#[cfg(test)]
pub mod sample {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    /// Create a fixed snapshot for unit and render tests.
    pub fn snapshot() -> SystemSnapshot {
        let procs = [
            (1, "init", "/sbin/init", 0.1, 4 << 20, "Sleep", "root"),
            (
                42,
                "firefox",
                "/usr/bin/firefox",
                35.5,
                900 << 20,
                "Run",
                "yuri",
            ),
            (
                77,
                "rust-analyzer",
                "/usr/bin/rust-analyzer",
                12.0,
                600 << 20,
                "Sleep",
                "yuri",
            ),
            (
                100,
                "Code",
                "/usr/bin/code",
                5.5,
                300 << 20,
                "Sleep",
                "yuri",
            ),
            (
                200,
                "zsh",
                "/run/current-system/sw/bin/zsh",
                0.0,
                8 << 20,
                "Sleep",
                "yuri",
            ),
        ]
        .into_iter()
        .map(
            |(pid, name, cmd, cpu_used, memory_used, status, user)| ProcessInfo {
                pid,
                name: name.into(),
                cmd: cmd.into(),
                cpu_used,
                memory_used,
                status: status.into(),
                user: user.into(),
            },
        )
        .collect();

        let cpu_cores_usage = vec![10.0, 20.0, 30.0, 0.0, 0.0, 10.8, 0.0, 0.0];
        let cpu_core_count = cpu_cores_usage.len();
        let cpu_usage_total = cpu_cores_usage.iter().sum::<f32>() / cpu_core_count as f32;

        SystemSnapshot {
            timestamp: UNIX_EPOCH + Duration::from_secs(1_700_000_000),
            sys: SysInfo {
                hostname: "yuriko-test-system".into(),
                os: "NixOS 24.05".into(),
                uptime_in_secs: 86_400,
                load: [0.3, 0.2, 0.1],
            },
            cpu_brand: "YuriH6000H".into(),
            cpu_core_count,
            cpu_usage_total,
            cpu_cores_usage,
            mem: MemoryStats {
                total: 16 << 30,
                used: 6 << 30,
                available: 9 << 30,
                swap_total: 4 << 30,
                swap_used: 1 << 30,
            },
            nets: vec![
                NetworkStats {
                    name: "eth0".into(),
                    rx_rate: 2 << 20,
                    tx_rate: 512 << 10,
                    rx_total: 10 << 30,
                    tx_total: 2 << 30,
                },
                NetworkStats {
                    name: "lo".into(),
                    rx_rate: 100 << 20,
                    tx_rate: 100 << 20,
                    rx_total: 1 << 30,
                    tx_total: 1 << 30,
                },
            ],
            disks: vec![DiskStats {
                name: "nvme0n1p2".into(),
                mount: "/".into(),
                fs: "ext4".into(),
                kind: "SSD".into(),
                total: 500 << 30,
                available: 200 << 30,
                read_rate: 40 << 20,
                write_rate: 12 << 20,
            }],
            procs,
            temps: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_handles_zero_and_overflow() {
        assert_eq!(ratio(5, 0), 0.0);
        assert_eq!(ratio(5, 10), 0.5);
        assert_eq!(ratio(20, 10), 1.0);
    }

    #[test]
    fn loopback_detection() {
        assert!(is_loopback("lo"));
        assert!(is_loopback("lo0"));
        assert!(is_loopback("Loopback Pseudo-Interface 1"));
        assert!(is_loopback("LOOPBACK"));
        assert!(!is_loopback("eth0"));
    }

    #[test]
    fn disk_used_never_underflows() {
        let disk = DiskStats {
            total: 10,
            available: 20,
            ..Default::default()
        };

        assert_eq!(disk.used(), 0);
    }

    #[test]
    fn sample_core_count_matches_usage_len() {
        let snap = sample::snapshot();
        assert_eq!(snap.cpu_core_count, snap.cpu_cores_usage.len());
    }

    #[test]
    fn sample_has_non_loopback_interface() {
        let snap = sample::snapshot();
        assert!(snap.nets.iter().any(|n| !is_loopback(&n.name)));
    }
}
