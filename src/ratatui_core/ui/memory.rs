//! Renders the Memory panel with RAM/Swap readouts and a ridge-highlighted Braille graph.

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::graphs::BrailleArea;
use crate::{
    ratatui_core::{app::App, ui::panel_block},
    utils::theme::Theme,
};

/// Number of bytes in one Gibibyte.
const BYTES_PER_GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// Render the Memory panel, including usage percentage and used/total GiB.
pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    let panel_color = app.theme.panel_color(Theme::PANEL_MEMORY);
    let block = panel_block("  Memory ", panel_color);

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let [summary_area, graph_area] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).areas(inner);

    render_summary(app, frame, summary_area, panel_color);
    render_graph(app, frame, graph_area, panel_color);
}

/// Renders the bold memory percentage and the "used / total GiB" readout.
fn render_summary(app: &App, frame: &mut Frame, area: Rect, panel_color: Color) {
    let theme = &app.theme;
    let mem = &app.snapshot.mem;

    let percent = mem.used_ratio() * 100.0;
    let usage_color = theme.level(percent);

    let used_gib = bytes_to_gib(mem.used);
    let total_gib = bytes_to_gib(mem.total);

    let lines = vec![
        Line::from(Span::styled(
            format!("{:.0}%", percent),
            Style::default()
                .fg(usage_color)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!("{:.1} / {:.1} GiB", used_gib, total_gib),
            Style::default().fg(panel_color),
        )),
    ];

    if mem.swap_total > 0 && area.width >= 34 {
        let [left_area, swap_area] =
            Layout::horizontal([Constraint::Min(18), Constraint::Length(22)]).areas(area);
        frame.render_widget(Paragraph::new(lines), left_area);

        let swap_pct = mem.swap_ratio() * 100.0;
        let swap_lines = vec![
            Line::from(vec![
                Span::styled(
                    "Swap ",
                    Style::default()
                        .fg(panel_color)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("{:.0}% ", swap_pct),
                    Style::default()
                        .fg(theme.level(swap_pct))
                        .add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(Span::styled(
                format!(
                    "{:.1} / {:.1} GiB ",
                    bytes_to_gib(mem.swap_used),
                    bytes_to_gib(mem.swap_total)
                ),
                Style::default().fg(panel_color),
            )),
        ];
        let swap = Paragraph::new(swap_lines).alignment(Alignment::Right);
        frame.render_widget(swap, swap_area);
    } else {
        frame.render_widget(Paragraph::new(lines), area);
    }
}

/// Converts raw bytes into Gibibytes.
fn bytes_to_gib(bytes: u64) -> f64 {
    bytes as f64 / BYTES_PER_GIB
}

/// Renders the memory usage history as a true 0–100% ridge-highlighted Braille graph.
fn render_graph(app: &App, frame: &mut Frame, area: Rect, panel_color: Color) {
    let values: Vec<f64> = app.history.mem_used.iter().copied().collect();

    let surface = match app.theme.surface {
        Color::Rgb(_, _, _) => app.theme.surface,
        _ => Color::Rgb(24, 18, 38),
    };

    let graph = BrailleArea::new(&values, 100.0, panel_color)
        .guide(app.theme.dim)
        .ridge_gradient(surface);

    frame.render_widget(graph, area);
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, atomic::AtomicU64, mpsc};

    use ratatui::{Terminal, backend::TestBackend};

    use super::{bytes_to_gib, render};
    use crate::{ratatui_core::app::App, sysinfo_core::model::sample, utils::theme::Theme};

    /// Verifies byte-to-GiB conversion at zero and whole-GiB boundaries.
    #[test]
    fn converts_bytes_to_gib() {
        assert_eq!(bytes_to_gib(0), 0.0);
        assert_eq!(bytes_to_gib(1 << 30), 1.0);
        assert_eq!(bytes_to_gib(16 << 30), 16.0);
    }

    /// Verifies Memory panel renders RAM percentage, GiB readout, and recorded history.
    #[test]
    fn renders_memory_readout_and_area_graph() {
        let (tx, _rx) = mpsc::channel();
        let mut app = App::new(Theme::dark(), Arc::new(AtomicU64::new(1000)), tx);
        app.apply_snapshot(sample::snapshot());

        let mut terminal = Terminal::new(TestBackend::new(50, 10)).unwrap();
        terminal
            .draw(|frame| render(&app, frame, frame.area()))
            .unwrap();

        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(text.contains("Memory"));
        assert!(text.contains("38%"));
        assert!(text.contains("6.0 / 16.0 GiB"));
        assert!(text.contains("Swap 25%"));
        assert!(text.contains("1.0 / 4.0 GiB"));
        assert!(text.contains("┄"));

        let buf = terminal.backend().buffer();
        // 1-sample fill should sit flush at the right inner edge (x = 47), not left edge (x = 2).
        assert_eq!(buf[(2, 7)].symbol(), " ");
        let ch = buf[(47, 7)].symbol().chars().next().unwrap_or(' ');
        assert!(('\u{2800}'..='\u{28FF}').contains(&ch));
    }
}
