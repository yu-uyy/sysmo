use std::panic;

use color_eyre::Result;

use ratatui::crossterm::{
    event::{DisableMouseCapture, EnableMouseCapture},
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};

use crate::ratatui_core::{app::App, event::EventHandler, ui};

pub type CrossTermTerminal = ratatui::Terminal<ratatui::backend::CrosstermBackend<std::io::Stderr>>;

/// Representation of a terminal user interface.
///
/// It is responsible for setting up the terminal,
/// Initializing the interface and handling the draw events.
pub struct Tui {
    /// Interface to the terminal.
    terminal: CrossTermTerminal,
    /// Terminal event handler
    pub events: EventHandler,
}

impl Tui {
    /// Constructs a new instance of [`Tui`].
    pub fn new(terminal: CrossTermTerminal, events: EventHandler) -> Self {
        Self { terminal, events }
    }

    /// The underlying terminal, for one-off full-screen sequences (the splash).
    ///
    /// The splash owns the screen for a few seconds and polls the keyboard
    /// itself, so it needs direct access to the terminal. Only to call this
    /// before the main loop starts.
    pub fn terminal_mut(&mut self) -> &mut CrossTermTerminal {
        &mut self.terminal
    }

    /// Initializes the terminal interface
    ///
    /// It enables the raw mode and sets terminal properties.
    // There normally is raw mode and cooked mode.
    pub fn enter(&mut self) -> Result<()> {
        terminal::enable_raw_mode()?;
        execute!(std::io::stderr(), EnterAlternateScreen, EnableMouseCapture)?;
        // Define a custom panic hook to reset the terminal properties incase the program somehow crashes.
        let panic_hook = panic::take_hook();
        panic::set_hook(Box::new(move |panic| {
            Self::reset().expect("Failed to reset the terminal");
            panic_hook(panic);
        }));

        self.terminal.hide_cursor()?;
        self.terminal.clear()?;
        Ok(())
    }

    /// [`Draw`] the terminal interface by [`rendering`] the widgets.
    ///
    /// [`Draw`]: tui::Terminal::draw
    /// [`rendering`]: crate::ui::render
    pub fn draw(&mut self, app: &mut App) -> Result<()> {
        self.terminal.draw(|frame| ui::render(app, frame))?;
        Ok(())
    }

    /// Resets the terminal itnerface
    ///
    /// This function is also used for the panic hook to revert
    /// The terminal retains it's properties if unexpected error occur.
    fn reset() -> Result<()> {
        terminal::disable_raw_mode()?;
        execute!(std::io::stderr(), LeaveAlternateScreen, DisableMouseCapture)?;
        Ok(())
    }

    /// Exits the terminal interface.
    ///
    /// IT disables the raw mode and reverts back the terminal properties.
    pub fn exit(&mut self) -> Result<()> {
        Self::reset()?;
        self.terminal.show_cursor()?;
        Ok(())
    }
}
