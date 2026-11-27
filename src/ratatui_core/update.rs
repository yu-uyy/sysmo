use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::ratatui_core::app::App;

pub fn update(app: &mut App, key_event: KeyEvent) {
    match key_event.code {
        KeyCode::Esc | KeyCode::Char('q') => app.quit(),
        // Do I want control C feature to quit?
        KeyCode::Char('c') | KeyCode::Char('C') if key_event.modifiers == KeyModifiers::CONTROL => {
            app.quit();
        }
        _ => {}
    }
}
