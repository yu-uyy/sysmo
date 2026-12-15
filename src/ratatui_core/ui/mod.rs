pub mod cpu;
pub mod disk;
mod distro_art;
pub mod graphs;
pub mod memory;
pub mod network;
pub mod processes;
pub mod splash;
pub mod system;
pub mod temperatures;

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Padding, Paragraph},
};

use crate::ratatui_core::app::{App, Mode};
use crate::utils::theme::Theme;

/// Smallest terminal we lay out for.
pub const MIN_WIDTH: u16 = 80;
pub const MIN_HEIGHT: u16 = 24;

pub fn render(app: &mut App, frame: &mut Frame) {
    let area = frame.area();

    // Guard against tiny terminal windows so boxes don't crush each other.
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        let msg = Paragraph::new(format!(
            "Terminal too small ({}x{}), Minimum required: {}{}",
            area.width, area.height, MIN_WIDTH, MIN_HEIGHT
        ));
        frame.render_widget(msg, area);
        return;
    }

    // Slice the whole screen into 4 vertical rows.
    let [row_top, row_mid, row_bot, footer_area] = Layout::vertical([
        Constraint::Percentage(28),
        Constraint::Percentage(28),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(area);

    // SLice top row CPU (50%) | Memory (50%).
    let [cpu_area, mem_area] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(row_top);

    // Slice middle row Disc (50%) | Network (50%).
    let [disk_area, net_area] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(row_mid);

    // Slice bottom row Processes (65%) | Right Column (35%).
    let [proc_area, right_col] =
        Layout::horizontal([Constraint::Percentage(65), Constraint::Percentage(35)]).areas(row_bot);

    // Slice right columtn System (65%) /Temperatures (35%).
    let [sys_area, temp_area] =
        Layout::vertical([Constraint::Percentage(65), Constraint::Percentage(35)]).areas(right_col);

    // Draw empty rounded frames into every slice.
    cpu::render(app, frame, cpu_area);
    memory::render(app, frame, mem_area);
    disk::render(app, frame, disk_area);
    network::render(app, frame, net_area);
    processes::render(app, frame, proc_area);
    system::render(app, frame, sys_area);
    temperatures::render(app, frame, temp_area);

    render_footer(frame, footer_area, &app.theme, app.active_notice());

    match &app.mode {
        Mode::Inspect { pid } => processes::render_inspect_modal(app, frame, area, *pid),
        Mode::ConfirmKill { pid, name } => {
            processes::render_confirm_kill_modal(app, frame, area, *pid, name);
        }
        _ => {}
    }
}

/// Helper functions that builds a rounded, themed box wiith a title.
pub fn panel_block<'a>(title: &'a str, color: Color) -> Block<'a> {
    Block::default()
        .title(title)
        .title_style(Style::default().fg(color))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(color))
        .padding(Padding::uniform(1))
}

/// Renders the bottom action bar using Processes accent pills and optional notice.
fn render_footer(frame: &mut Frame, area: Rect, theme: &Theme, notice: Option<&str>) {
    let accent = theme.panel_color(Theme::PANEL_PROCESSES);
    let keycap = Style::default()
        .fg(theme.highlight_fg)
        .bg(accent)
        .add_modifier(Modifier::BOLD);

    let items = [
        ("↑↓", "Select"),
        ("Enter", "Inspect"),
        ("F9", "Kill"),
        ("F10", "Quit"),
    ];

    let mut spans = Vec::with_capacity(items.len() * 2 + 1);
    spans.push(Span::raw(" "));
    for (key, label) in items {
        spans.push(Span::styled(format!(" {key} "), keycap));
        spans.push(Span::raw(format!(" {label}   ")));
    }

    let pills = Paragraph::new(Line::from(spans)).style(Style::default().fg(theme.dim));

    if let Some(msg) = notice {
        let notice_style = Style::default().fg(accent).add_modifier(Modifier::BOLD);
        let needed = 54 + msg.chars().count() as u16 + 2;
        if area.width >= needed {
            let [left, right] =
                Layout::horizontal([Constraint::Length(54), Constraint::Min(1)]).areas(area);
            frame.render_widget(pills, left);
            let status = Paragraph::new(format!("{msg} "))
                .alignment(Alignment::Right)
                .style(notice_style);
            frame.render_widget(status, right);
        } else {
            let status = Paragraph::new(format!(" {msg} ")).style(notice_style);
            frame.render_widget(status, area);
        }
    } else {
        frame.render_widget(pills, area);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, atomic::AtomicU64, mpsc};

    use ratatui::{Terminal, backend::TestBackend};

    use super::{MIN_HEIGHT, MIN_WIDTH, render};
    use crate::{ratatui_core::app::App, sysinfo_core::model::sample, utils::theme::Theme};

    /// Joins every cell of a test terminal buffer into one searchable string.
    fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect()
    }

    /// Verifies undersized terminals render the minimum-size warning instead of cramped panels.
    #[test]
    fn shows_size_warning_below_minimum_terminal_bounds() {
        let (tx, _rx) = mpsc::channel();
        let mut app = App::new(Theme::dark(), Arc::new(AtomicU64::new(1000)), tx);

        let mut terminal = Terminal::new(TestBackend::new(60, 15)).unwrap();
        terminal.draw(|frame| render(&mut app, frame)).unwrap();

        assert!(buffer_text(&terminal).contains("Terminal too small"));
    }

    /// Verifies full dashboard panels and footer keycaps render at minimum bounds.
    #[test]
    fn renders_full_dashboard_and_footer_at_minimum_bounds() {
        let (tx, _rx) = mpsc::channel();
        let mut app = App::new(Theme::dark(), Arc::new(AtomicU64::new(1000)), tx);
        app.apply_snapshot(sample::snapshot());

        let mut terminal = Terminal::new(TestBackend::new(MIN_WIDTH, MIN_HEIGHT)).unwrap();
        terminal.draw(|frame| render(&mut app, frame)).unwrap();

        let text = buffer_text(&terminal);
        assert!(text.contains("CPU"));
        assert!(text.contains("Processes"));
        assert!(text.contains("Select"));
    }
}
