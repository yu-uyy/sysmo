/// Application
pub mod app;

/// Terminal events handeler
pub mod event;

/// Widget renderer
pub mod ui;

/// Terminal user interface
pub mod tui;

/// Application updater.
pub mod update;

use std::sync::{Arc, atomic::AtomicU64, mpsc};
use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

use color_eyre::Result;
use event::{Event, EventHandler};
use ratatui::{Terminal, backend::CrosstermBackend};

use crate::{
    cli::parser::Cli, ratatui_core::ui::splash, sysinfo_core::collector::Collector,
    utils::theme::Theme,
};

pub fn ratatui_runner(collector: Collector, cli: Cli) -> Result<()> {
    let (event_tx, event_rx) = mpsc::channel();
    let (command_tx, command_rx) = mpsc::channel();
    let interval_ms = Arc::new(AtomicU64::new(cli.refresh));
    let theme = if let Some(path) = &cli.theme_file {
        Theme::load_from_file(path, Theme::dark())?
    } else if let Some(preset) = cli.theme {
        Theme::from(preset)
    } else {
        Theme::load_with_fallback(Theme::dark())
    };
    let watch_path = if let Some(path) = &cli.theme_file {
        Some(path.clone())
    } else if cli.theme.is_none() {
        Theme::config_path()
    } else {
        None
    };
    let mut theme_watcher = watch_path.map(ThemeWatcher::new);
    // Start collecting first so that the real data is already ready when the splash ends.
    Collector::spawn(
        collector,
        event_tx.clone(),
        command_rx,
        Arc::clone(&interval_ms),
    );
    // Create an application
    let mut app = app::App::new(theme, interval_ms, command_tx);
    // Initialize the terminal user interface.
    let backend = CrosstermBackend::new(std::io::stderr());
    let terminal = Terminal::new(backend)?;
    let events = EventHandler::new(250, event_tx, event_rx);
    let mut tui = tui::Tui::new(terminal, events);
    tui.enter()?;

    if !cli.no_splash {
        // ---- splash phase ----
        match splash::run(tui.terminal_mut(), &app.theme)? {
            splash::Outcome::Quit => {
                tui.exit()?;
                return Ok(());
            }
            splash::Outcome::Done | splash::Outcome::Skipped => {}
        }
    }

    // Start the main loop
    while !app.should_quit {
        // Render the user interface.
        tui.draw(&mut app)?;
        // Handle Events.
        match tui.events.next()? {
            Event::Key(key_event) => update::update(&mut app, key_event),
            Event::Mouse(_) => {}
            Event::Resize(_, _) => {}
            Event::Snapshot(snap) => app.apply_snapshot(*snap),
            Event::Notice(msg) => app.set_notice(msg),
            Event::Tick => {
                if let Some(watcher) = theme_watcher.as_mut() {
                    if let Some(new_theme) = watcher.poll(Theme::dark()) {
                        app.theme = new_theme;
                    }
                }
            }
        }
    }

    // Exit the user interface.
    tui.exit()?;
    Ok(())
}

struct ThemeWatcher {
    path: PathBuf,
    last_check: Instant,
    last_stamp: Option<(SystemTime, u64)>,
}

impl ThemeWatcher {
    fn new(path: PathBuf) -> Self {
        let last_stamp = Self::stamp(&path);
        Self {
            path,
            last_check: Instant::now(),
            last_stamp,
        }
    }

    fn stamp(path: &PathBuf) -> Option<(SystemTime, u64)> {
        let meta = std::fs::metadata(path).ok()?;
        let modified = meta.modified().ok()?;
        Some((modified, meta.len()))
    }

    /// Checks file metadata at most once per second; reloads Theme only when changed.
    fn poll(&mut self, base: Theme) -> Option<Theme> {
        if self.last_check.elapsed() < Duration::from_secs(1) {
            return None;
        }
        self.last_check = Instant::now();

        let current_stamp = Self::stamp(&self.path);
        if current_stamp == self.last_stamp {
            return None;
        }

        // File was deleted -> fall back to base theme
        let Some(stamp) = current_stamp else {
            self.last_stamp = None;
            return Some(base);
        };

        let content = std::fs::read_to_string(&self.path).ok()?;
        // Guard against mid-write empty files so the UI doesn't flash defaults.
        if content.trim().is_empty() {
            return None;
        }

        self.last_stamp = Some(stamp);
        Some(Theme::from_config_str(&content, base))
    }
}
