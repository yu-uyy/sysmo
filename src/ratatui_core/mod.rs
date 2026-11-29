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

use color_eyre::Result;
use event::{Event, EventHandler};
use ratatui::{Terminal, backend::CrosstermBackend};

use crate::{
    cli::parser::Cli, ratatui_core::ui::splash, sysinfo_core::collector::Collector,
    utils::theme::Theme,
};

pub fn ratatui_runner(_collector: Collector, _cli: Cli) -> Result<()> {
    // Create an application
    let mut app = app::App::new();

    // Initialize the terminal user interface.
    let backend = CrosstermBackend::new(std::io::stderr());
    let terminal = Terminal::new(backend)?;
    let events = EventHandler::new(250);
    let mut tui = tui::Tui::new(terminal, events);
    tui.enter()?;

    // ---- splash phase ----
    let theme = Theme::dark();
    match splash::run(tui.terminal_mut(), &theme)? {
        splash::Outcome::Quit => {
            tui.exit()?;
            return Ok(());
        }
        splash::Outcome::Done | splash::Outcome::Skipped => {}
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
            Event::Snapshot(_) => {}
            Event::Notice(_) => {}
        }
    }

    // Exit the user interface.
    tui.exit()?;
    Ok(())
}
