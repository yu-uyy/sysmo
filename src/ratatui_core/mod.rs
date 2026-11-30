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

use color_eyre::Result;
use event::{Event, EventHandler};
use ratatui::{Terminal, backend::CrosstermBackend};

use crate::{
    cli::parser::Cli, ratatui_core::ui::splash, sysinfo_core::collector::Collector,
    utils::theme::Theme,
};

pub fn ratatui_runner(mut collector: Collector, cli: Cli) -> Result<()> {
    let (event_tx, event_rx) = mpsc::channel();
    let (command_tx, command_rx) = mpsc::channel();
    let interval_ms = Arc::new(AtomicU64::new(cli.refresh));
    let theme = Theme::from(cli.theme);
    // Start collecting first so that the real data is already ready when the splash ends.
    Collector::spawn(
        collector, 
        event_tx.clone(), 
        command_rx, 
        Arc::clone(&interval_ms)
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
        let theme = Theme::dark();
        match splash::run(tui.terminal_mut(), &theme)? {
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
            Event::Tick => {}
            Event::Key(key_event) => update::update(&mut app, key_event),
            Event::Mouse(_) => {}
            Event::Resize(_, _) => {}
            Event::Snapshot(snap) => app.apply_snapshot(*snap),
            Event::Notice(_) => {}
        }
    }

    // Exit the user interface.
    tui.exit()?;
    Ok(())
}
