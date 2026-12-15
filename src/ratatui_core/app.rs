//! Sysmo: A terminal based system monitor - By, @xxyu.rioxx

use ratatui::widgets::TableState;
use std::cmp::Ordering;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use crate::{
    ratatui_core::{event::Command, ui::system::SystemMeta},
    sysinfo_core::{
        history::History,
        model::{ProcessInfo, SystemSnapshot},
    },
    utils::theme::Theme,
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
    /// Inspecting details for a selected process.
    Inspect {
        pid: u32,
    },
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
    pub history: History,
    /// Static host metadata collected once at startup for the System panel.
    pub sys_meta: SystemMeta,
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
            history: History::default(),
            sys_meta: SystemMeta::collect(),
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
        self.history.record(&snapshot);
        self.snapshot = snapshot;
        self.rebuild_view();
    }

    /// Rebuilds the sorted process index list and keeps the highlighted row valid.
    pub fn rebuild_view(&mut self) {
        let procs = &self.snapshot.procs;
        let mut indices: Vec<usize> = (0..procs.len()).collect();

        indices.sort_by(|&a, &b| {
            let ord = match self.sort {
                SortKey::Cpu => procs[a]
                    .cpu_used
                    .partial_cmp(&procs[b].cpu_used)
                    .unwrap_or(Ordering::Equal),
                SortKey::Mem => procs[a].memory_used.cmp(&procs[b].memory_used),
                SortKey::Pid => procs[a].pid.cmp(&procs[b].pid),
                SortKey::Name => procs[a].name.cmp(&procs[b].name),
            };
            if self.sort_desc { ord.reverse() } else { ord }
        });

        self.view = indices;

        // Keep the same PID selected after re-sorting, or default to row 0.
        if self.view.is_empty() {
            self.table_state.select(None);
            self.selected_pid = None;
        } else {
            let pos = self
                .selected_pid
                .and_then(|pid| self.view.iter().position(|&i| procs[i].pid == pid))
                .unwrap_or(0);
            self.table_state.select(Some(pos));
            self.selected_pid = Some(procs[self.view[pos]].pid);
        }
    }

    /// Moves the process table selection by `delta` rows, clamping to valid bounds.
    pub fn select_move(&mut self, delta: isize) {
        if self.view.is_empty() {
            self.table_state.select(None);
            self.selected_pid = None;
            return;
        }

        let current = self.table_state.selected().unwrap_or(0) as isize;
        let max_idx = (self.view.len() - 1) as isize;
        let next = (current + delta).clamp(0, max_idx) as usize;
        self.select_index(next);
    }

    /// Moves the process table selection by one page in `dir` (`-1` up, `1` down).
    pub fn select_page(&mut self, dir: isize) {
        self.select_move(dir * PAGE);
    }

    /// Selects the first row in the process table if non-empty.
    pub fn select_first(&mut self) {
        if !self.view.is_empty() {
            self.select_index(0);
        }
    }

    /// Selects the last row in the process table if non-empty.
    pub fn select_last(&mut self) {
        if !self.view.is_empty() {
            self.select_index(self.view.len() - 1);
        }
    }

    /// Updates table state and tracks the selected PID across refreshes.
    fn select_index(&mut self, pos: usize) {
        self.table_state.select(Some(pos));
        self.selected_pid = Some(self.snapshot.procs[self.view[pos]].pid);
    }

    /// Returns the currently highlighted process in the table, if any.
    pub fn selected_process(&self) -> Option<&ProcessInfo> {
        let pos = self.table_state.selected()?;
        let idx = *self.view.get(pos)?;
        self.snapshot.procs.get(idx)
    }

    /// Opens the detail inspect modal for the selected process.
    pub fn open_inspect(&mut self) {
        if let Some(p) = self.selected_process() {
            self.mode = Mode::Inspect { pid: p.pid };
        }
    }

    /// Looks up a live process by PID in the current snapshot.
    pub fn process_by_pid(&self, pid: u32) -> Option<&ProcessInfo> {
        self.snapshot.procs.iter().find(|p| p.pid == pid)
    }

    /// Returns the application from any modal back to normal view.
    pub fn close_modal(&mut self) {
        self.mode = Mode::Normal;
    }

    /// Opens the kill confirmation modal for the currently selected process.
    pub fn request_kill(&mut self) {
        if let Some(p) = self.selected_process() {
            self.mode = Mode::ConfirmKill {
                pid: p.pid,
                name: p.name.clone(),
            };
        }
    }

    /// Opens the kill confirmation modal for a specific PID if still running.
    pub fn request_kill_pid(&mut self, pid: u32) {
        if let Some(p) = self.process_by_pid(pid) {
            self.mode = Mode::ConfirmKill {
                pid: p.pid,
                name: p.name.clone(),
            };
        }
    }

    /// Sends a kill command for the pending process and closes the modal.
    pub fn confirm_kill(&mut self) {
        if let Mode::ConfirmKill { pid, .. } = self.mode {
            let _ = self.commands.send(Command::Kill(pid));
            self.mode = Mode::Normal;
        }
    }

    /// Stores a short-lived status notice for display in the footer.
    pub fn set_notice(&mut self, message: String) {
        self.notice = Some((message, Instant::now()));
    }

    /// Returns the current notice if it has not expired yet.
    pub fn active_notice(&self) -> Option<&str> {
        let (msg, at) = self.notice.as_ref()?;
        (at.elapsed() < NOTICE_TTL).then_some(msg.as_str())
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

    /// Builds an `App` pre-loaded with the deterministic sample snapshot.
    fn primed_app() -> (App, mpsc::Receiver<Command>) {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let interval = Arc::new(AtomicU64::new(1000));
        let mut app = App::new(Theme::dark(), interval, cmd_tx);
        app.apply_snapshot(sample::snapshot());
        (app, cmd_rx)
    }

    #[test]
    /// Verify if App::apply_snapshot overwrites the empty default state inside App
    fn apply_snapshot_replaces_state() {
        let (app, _cmd_rx) = primed_app();
        let snap = sample::snapshot();

        assert_eq!(app.snapshot.sys.hostname, snap.sys.hostname);
        assert_eq!(app.snapshot.procs.len(), snap.procs.len());
    }

    /// Verifies row selection clamps to bounds and preserves PID across re-sorts.
    #[test]
    fn selection_clamps_and_tracks_pid_across_resorts() {
        let (mut app, _cmd_rx) = primed_app();

        assert_eq!(app.table_state.selected(), Some(0));
        assert_eq!(app.selected_process().map(|p| p.pid), Some(42));

        app.select_move(-5);
        assert_eq!(app.table_state.selected(), Some(0));

        app.select_last();
        assert_eq!(app.table_state.selected(), Some(4));
        assert_eq!(app.selected_process().map(|p| p.pid), Some(200));

        app.select_move(10);
        assert_eq!(app.table_state.selected(), Some(4));

        app.select_first();
        assert_eq!(app.table_state.selected(), Some(0));

        app.select_move(1);
        assert_eq!(app.selected_process().map(|p| p.pid), Some(77));

        app.sort = SortKey::Pid;
        app.sort_desc = false;
        app.rebuild_view();
        assert_eq!(app.selected_process().map(|p| p.pid), Some(77));
    }

    /// Verifies selection helpers do not panic or select rows when process list is empty.
    #[test]
    fn selection_handles_empty_process_list() {
        let (cmd_tx, _cmd_rx) = mpsc::channel();
        let interval = Arc::new(AtomicU64::new(1000));
        let mut app = App::new(Theme::dark(), interval, cmd_tx);

        app.select_move(1);
        app.select_first();
        app.select_last();

        assert_eq!(app.table_state.selected(), None);
        assert!(app.selected_process().is_none());
    }

    /// Verifies footer notices stay active within TTL and expire afterward.
    #[test]
    fn notice_reports_active_and_expires_after_ttl() {
        let (mut app, _cmd_rx) = primed_app();

        app.set_notice("Sent kill signal".to_owned());
        assert_eq!(app.active_notice(), Some("Sent kill signal"));

        app.notice = Some((
            "Expired".to_owned(),
            Instant::now() - NOTICE_TTL - Duration::from_secs(1),
        ));
        assert_eq!(app.active_notice(), None);
    }
}
