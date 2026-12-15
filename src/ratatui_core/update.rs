//! Handles keyboard events and updates application state.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::ratatui_core::app::{App, Mode};

/// Applies a single terminal key press to `App`.
pub fn update(app: &mut App, key_event: KeyEvent) {
    if matches!(key_event.code, KeyCode::Char('c') | KeyCode::Char('C'))
        && key_event.modifiers.contains(KeyModifiers::CONTROL)
    {
        app.quit();
        return;
    }

    match &app.mode {
        Mode::ConfirmKill { .. } => match key_event.code {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => app.confirm_kill(),
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc | KeyCode::Char('q') => {
                app.close_modal();
            }
            KeyCode::F(10) => app.quit(),
            _ => {}
        },
        Mode::Inspect { pid } => {
            let pid = *pid;
            match key_event.code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => app.close_modal(),
                KeyCode::F(9) => app.request_kill_pid(pid),
                KeyCode::F(10) => app.quit(),
                _ => {}
            }
        }
        _ => match key_event.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::F(10) => app.quit(),
            KeyCode::Up | KeyCode::Char('k') => app.select_move(-1),
            KeyCode::Down | KeyCode::Char('j') => app.select_move(1),
            KeyCode::PageUp => app.select_page(-1),
            KeyCode::PageDown => app.select_page(1),
            KeyCode::Home | KeyCode::Char('g') => app.select_first(),
            KeyCode::End | KeyCode::Char('G') => app.select_last(),
            KeyCode::Enter => app.open_inspect(),
            KeyCode::F(9) => app.request_kill(),
            _ => {}
        },
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, atomic::AtomicU64, mpsc};

    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::update;
    use crate::{
        ratatui_core::{
            app::{App, Mode},
            event::Command,
        },
        sysinfo_core::model::sample,
        utils::theme::Theme,
    };

    /// Builds a plain key press event with no modifiers.
    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    /// Builds an `App` pre-loaded with the deterministic sample snapshot.
    fn primed_app() -> (App, mpsc::Receiver<Command>) {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let interval = Arc::new(AtomicU64::new(1000));
        let mut app = App::new(Theme::dark(), interval, cmd_tx);
        app.apply_snapshot(sample::snapshot());
        (app, cmd_rx)
    }

    /// Verifies arrow, vim, page, and home/end keys move table selection.
    #[test]
    fn navigation_keys_move_selection() {
        let (mut app, _cmd_rx) = primed_app();

        update(&mut app, key(KeyCode::Down));
        assert_eq!(app.table_state.selected(), Some(1));

        update(&mut app, key(KeyCode::Char('j')));
        assert_eq!(app.table_state.selected(), Some(2));

        update(&mut app, key(KeyCode::Up));
        assert_eq!(app.table_state.selected(), Some(1));

        update(&mut app, key(KeyCode::Char('k')));
        assert_eq!(app.table_state.selected(), Some(0));

        update(&mut app, key(KeyCode::PageDown));
        assert_eq!(app.table_state.selected(), Some(4));

        update(&mut app, key(KeyCode::PageUp));
        assert_eq!(app.table_state.selected(), Some(0));

        update(&mut app, key(KeyCode::End));
        assert_eq!(app.table_state.selected(), Some(4));

        update(&mut app, key(KeyCode::Home));
        assert_eq!(app.table_state.selected(), Some(0));
    }

    /// Verifies Enter opens Inspect, locks background navigation, and closes cleanly.
    #[test]
    fn enter_opens_and_closes_inspect_modal() {
        let (mut app, _cmd_rx) = primed_app();

        update(&mut app, key(KeyCode::Enter));
        assert_eq!(app.mode, Mode::Inspect { pid: 42 });

        update(&mut app, key(KeyCode::Down));
        assert_eq!(app.table_state.selected(), Some(0));
        assert_eq!(app.mode, Mode::Inspect { pid: 42 });

        update(&mut app, key(KeyCode::Esc));
        assert_eq!(app.mode, Mode::Normal);
        assert!(!app.should_quit);

        update(&mut app, key(KeyCode::Enter));
        update(&mut app, key(KeyCode::Char('q')));
        assert_eq!(app.mode, Mode::Normal);
        assert!(!app.should_quit);
    }

    /// Verifies F9 confirmation dispatches Command::Kill and cancellation sends nothing.
    #[test]
    fn f9_kill_confirm_sends_command_and_cancel_does_not() {
        let (mut app, cmd_rx) = primed_app();

        update(&mut app, key(KeyCode::F(9)));
        assert_eq!(
            app.mode,
            Mode::ConfirmKill {
                pid: 42,
                name: "firefox".to_owned(),
            }
        );

        update(&mut app, key(KeyCode::Char('n')));
        assert_eq!(app.mode, Mode::Normal);
        assert!(cmd_rx.try_recv().is_err());

        update(&mut app, key(KeyCode::Enter));
        assert_eq!(app.mode, Mode::Inspect { pid: 42 });
        update(&mut app, key(KeyCode::F(9)));
        assert_eq!(
            app.mode,
            Mode::ConfirmKill {
                pid: 42,
                name: "firefox".to_owned(),
            }
        );

        update(&mut app, key(KeyCode::Char('y')));
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(cmd_rx.try_recv(), Ok(Command::Kill(42)));
    }

    /// Verifies F10 and Ctrl+C quit from normal view and active modals.
    #[test]
    fn f10_and_ctrl_c_quit_from_any_mode() {
        let (mut app, _cmd_rx) = primed_app();
        update(&mut app, key(KeyCode::F(10)));
        assert!(app.should_quit);

        let (mut app, _cmd_rx) = primed_app();
        update(&mut app, key(KeyCode::Enter));
        update(&mut app, key(KeyCode::F(10)));
        assert!(app.should_quit);

        let (mut app, _cmd_rx) = primed_app();
        update(&mut app, key(KeyCode::F(9)));
        update(
            &mut app,
            KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
        );
        assert!(app.should_quit);
    }
}
