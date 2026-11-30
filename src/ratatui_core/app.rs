//! Sysmo: A terminal based system monitor - By, @xxyu.rioxx

use ratatui::widgets::TableState;
use std::cmp::Ordering;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use crate::{
    ratatui_core::event::Command, sysinfo_core::model::SystemSnapshot, utils::theme::Theme,
};

/// Refresh intervals the `+` / `-` keys step through, in milliseconds.
pub const INTERVALS: [u64; 6] = [200, 500, 1000, 2000, 5000, 10_000];

/// How many rows PageUp / PageDown move.
const PAGE: isize = 10;

/// How long a footer stays visible.
const NOTICE_TTL: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Overview,
    Processes,
    Network,
    Disks,
}

impl Tab {
    /// The order you want `[Tab]` to switch then you press the key `tab`
    pub const ALL: [Tab; 4] = [Tab::Overview, Tab::Processes, Tab::Network, Tab::Disks];

    pub fn title(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::Processes => "Processes",
            Tab::Network => "Network",
            Tab::Disks => "Disks",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }

    fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }

    fn prev(self) -> Self {
        Self::ALL[(self.index() + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Usage Modes of the application
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    /// Typing into the process filter.
    Search,
    ConfirmKill {
        pid: u32,
        name: String,
    },
    Help,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Cpu,
    Mem,
    Pid,
    Name,
}

/// Application
#[derive(Debug)]
pub struct App {
    pub tab: Tab,
    pub mode: Mode,
    pub theme: Theme,
    pub should_quit: bool,

    pub snapshot: SystemSnapshot,
    // pub history: History,
    /// Process table state. `selected()` indexes into `view`.
    pub table_state: TableState,
    /// Indices into `snapshot.procs` filtered and sorted for display.
    pub view: Vec<usize>,
    /// PID of the selected row, so the selection survives re-sorting.
    selected_pid: Option<u32>,
    pub sort: SortKey,
    pub sort_desc: bool,
    pub search: String,

    /// Current refresh interval, shared with the collector thread.
    pub interval_ms: Arc<AtomicU64>,
    commands: Sender<Command>,
    notice: Option<(String, Instant)>,
}

impl App {
    pub fn new(theme: Theme, interval_ms: Arc<AtomicU64>, commands: Sender<Command>) -> Self {
        Self {
            tab: Tab::Overview,
            mode: Mode::Normal,
            theme,
            should_quit: false,
            snapshot: SystemSnapshot::default(),
            table_state: TableState::default(),
            view: Vec::new(),
            selected_pid: None,
            sort: SortKey::Cpu,
            sort_desc: true,
            search: String::new(),
            interval_ms,
            commands,
            notice: None,
        }
    }

    pub fn apply_snapshot(&mut self, snapshot: SystemSnapshot) {
        self.snapshot = snapshot;
    }

    pub fn quit(&mut self) {
        self.should_quit = true;
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::sysinfo_core::model::sample;
    use std::sync::mpsc;

    #[test]
    /// Verify if App::apply_snapshot overwrites the empty default state inside App
    fn apply_snapshot_replaces_state() {
        let (cmd_tx, _cmd_rx) = mpsc::channel();
        let interval = Arc::new(AtomicU64::new(1000));
        let mut app = App::new(Theme::dark(), interval, cmd_tx);

        let snap = sample::snapshot();
        app.apply_snapshot(snap.clone());

        assert_eq!(app.snapshot.sys.hostname, snap.sys.hostname);
        assert_eq!(app.snapshot.procs.len(), snap.procs.len());
    }
}