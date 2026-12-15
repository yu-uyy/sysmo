//! Renders the sortable, selectable Processes table panel.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Cell, Clear, Paragraph, Row, Table, Wrap},
};

use crate::{
    ratatui_core::{app::App, ui::panel_block},
    sysinfo_core::model::ratio,
    utils::theme::Theme,
};

/// Renders the Processes panel as a stateful table with a highlighted active row.
pub fn render(app: &mut App, frame: &mut Frame, area: Rect) {
    let theme = app.theme;
    let panel_color = theme.panel_color(Theme::PANEL_PROCESSES);
    let block = panel_block(" 󰒓 Processes ", panel_color);

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let header = Row::new(["PID", "User", "CPU%", "MEM%", "Command"]).style(
        Style::default()
            .fg(panel_color)
            .add_modifier(Modifier::BOLD),
    );

    let total_mem = app.snapshot.mem.total;
    let rows: Vec<Row> = app
        .view
        .iter()
        .map(|&idx| {
            let p = &app.snapshot.procs[idx];
            let mem_pct = ratio(p.memory_used, total_mem) * 100.0;
            // Fall back to the executable name if the full command line is empty.
            let cmd = if p.cmd.is_empty() {
                p.name.as_str()
            } else {
                p.cmd.as_str()
            };

            Row::new([
                Cell::from(format!("{:<6}", p.pid)),
                Cell::from(p.user.as_str()),
                Cell::from(format!("{:>5.1}", p.cpu_used)),
                Cell::from(format!("{:>5.1}", mem_pct)),
                Cell::from(cmd),
            ])
        })
        .collect();

    let widths = [
        Constraint::Length(7),
        Constraint::Length(10),
        Constraint::Length(6),
        Constraint::Length(6),
        Constraint::Min(10),
    ];

    let highlight_bg = if theme.has_custom_accent {
        theme.highlight_bg
    } else {
        panel_color
    };

    let table = Table::new(rows, widths).header(header).row_highlight_style(
        Style::default()
            .fg(theme.highlight_fg)
            .bg(highlight_bg)
            .add_modifier(Modifier::BOLD),
    );

    frame.render_stateful_widget(table, inner, &mut app.table_state);
}

/// Computes a centered rectangle clamped to fit inside `area` with a margin.
pub(super) fn centered_rect(area: Rect, max_w: u16, max_h: u16) -> Rect {
    let width = max_w.min(area.width.saturating_sub(4)).max(1);
    let height = max_h.min(area.height.saturating_sub(4)).max(1);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

/// Renders the live process detail modal for `pid`.
pub fn render_inspect_modal(app: &App, frame: &mut Frame, area: Rect, pid: u32) {
    let accent = app.theme.panel_color(Theme::PANEL_PROCESSES);
    let modal = centered_rect(area, 66, 14);
    let block = panel_block(" 󰒓 Process Inspect ", accent);
    let inner = block.inner(modal);

    frame.render_widget(Clear, modal);
    frame.render_widget(block, modal);

    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let [body_area, hint_area] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(inner);

    if let Some(p) = app.process_by_pid(pid) {
        let user = if p.user.is_empty() { "—" } else { &p.user };
        let cmd = if p.cmd.is_empty() { &p.name } else { &p.cmd };
        let mem_pct = ratio(p.memory_used, app.snapshot.mem.total) * 100.0;
        let mem_str = format!("{} ({mem_pct:.1}%)", format_bytes(p.memory_used));

        let lines = vec![
            inspect_row("PID", &p.pid.to_string(), accent),
            inspect_row("Name", &p.name, accent),
            inspect_row("User", user, accent),
            inspect_row("Status", &p.status, accent),
            inspect_row("CPU", &format!("{:.1}%", p.cpu_used), accent),
            inspect_row("Memory", &mem_str, accent),
            inspect_row("Command", cmd, accent),
        ];

        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), body_area);
    } else {
        let exited = Paragraph::new(format!("Process {pid} has exited."))
            .style(Style::default().fg(app.theme.dim));
        frame.render_widget(exited, body_area);
    }

    let pill = Style::default()
        .fg(app.theme.highlight_fg)
        .bg(accent)
        .add_modifier(Modifier::BOLD);
    let hint = Paragraph::new(Line::from(vec![
        Span::styled(" Esc ", pill),
        Span::raw(" / "),
        Span::styled(" Enter ", pill),
        Span::raw(" Close   "),
        Span::styled(" F9 ", pill),
        Span::raw(" Kill"),
    ]))
    .style(Style::default().fg(app.theme.dim));
    frame.render_widget(hint, hint_area);
}

/// Renders the confirmation modal before sending a kill signal to `pid`.
pub fn render_confirm_kill_modal(app: &App, frame: &mut Frame, area: Rect, pid: u32, name: &str) {
    let accent = app.theme.panel_color(Theme::PANEL_PROCESSES);
    let modal = centered_rect(area, 56, 9);
    let block = panel_block(" 󰒓 Confirm Kill ", accent);
    let inner = block.inner(modal);

    frame.render_widget(Clear, modal);
    frame.render_widget(block, modal);

    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let [body_area, hint_area] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(inner);

    let name_style = Style::default().fg(accent).add_modifier(Modifier::BOLD);
    let body = vec![
        Line::from(vec![
            Span::raw("Kill process "),
            Span::styled(name.to_owned(), name_style),
            Span::raw(" (PID "),
            Span::styled(pid.to_string(), name_style),
            Span::raw(")?"),
        ]),
        Line::from(Span::styled(
            "This sends a termination signal immediately.",
            Style::default().fg(app.theme.warn),
        )),
    ];
    frame.render_widget(Paragraph::new(body).wrap(Wrap { trim: false }), body_area);

    let confirm_pill = Style::default()
        .fg(app.theme.highlight_fg)
        .bg(app.theme.bad)
        .add_modifier(Modifier::BOLD);
    let cancel_pill = Style::default()
        .fg(app.theme.highlight_fg)
        .bg(accent)
        .add_modifier(Modifier::BOLD);
    let hint = Paragraph::new(Line::from(vec![
        Span::styled(" y / Enter ", confirm_pill),
        Span::raw(" Confirm   "),
        Span::styled(" n / Esc ", cancel_pill),
        Span::raw(" Cancel"),
    ]))
    .style(Style::default().fg(app.theme.dim));
    frame.render_widget(hint, hint_area);
}

/// Formats one aligned label-value line for the Inspect modal.
fn inspect_row(label: &str, value: &str, accent: Color) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            format!("{label:<10}"),
            Style::default().fg(accent).add_modifier(Modifier::BOLD),
        ),
        Span::raw(value.to_owned()),
    ])
}

/// Formats byte counts into compact binary units.
fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;

    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use ratatui::layout::Rect;

    use super::{centered_rect, format_bytes};

    /// Verifies binary byte formatting across B, KiB, MiB, and GiB thresholds.
    #[test]
    fn formats_byte_units() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2 * 1024), "2.0 KiB");
        assert_eq!(format_bytes(128 * 1024 * 1024), "128.0 MiB");
        assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.0 GiB");
    }

    /// Verifies modal rectangles center cleanly and clamp inside small terminals.
    #[test]
    fn centers_modal_within_small_and_large_areas() {
        let large = centered_rect(Rect::new(0, 0, 100, 40), 60, 14);
        assert_eq!(large, Rect::new(20, 13, 60, 14));

        let tiny = centered_rect(Rect::new(0, 0, 20, 10), 60, 14);
        assert_eq!(tiny, Rect::new(2, 2, 16, 6));
    }
}
