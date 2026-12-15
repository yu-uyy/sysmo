//! Renders the Network panel with live TX/RX rates and a mirrored split-horizon Braille graph.

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::graphs::MirroredBraille;
use crate::{
    ratatui_core::{app::App, ui::panel_block},
    sysinfo_core::model::is_loopback,
    utils::theme::Theme,
};

/// Minimum network scale floor (1 KiB/s) so tiny idle background pings stay subtle.
const MIN_NET_SCALE: f64 = 1024.0;

/// Renders the Network panel, including live TX/RX rates and mirrored history graph.
pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    let panel_color = app.theme.panel_color(Theme::PANEL_NETWORK);
    let tx_color = panel_color;
    let rx_color = rx_shade(&app.theme, panel_color);
    let block = panel_block(" 󰛳 Network ", panel_color);

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let [summary_area, graph_area] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).areas(inner);

    render_summary(app, frame, summary_area, panel_color, tx_color, rx_color);
    render_graph(app, frame, graph_area, tx_color, rx_color);
}

/// Computes a slightly softer shade of `panel_color` to distinguish RX from TX.
fn rx_shade(theme: &Theme, panel_color: Color) -> Color {
    if !matches!(panel_color, Color::Rgb(_, _, _)) {
        return panel_color;
    }
    let surface = match theme.surface {
        Color::Rgb(_, _, _) => theme.surface,
        _ => Color::Rgb(24, 18, 38),
    };
    Theme::blend(surface, panel_color, 0.72)
}

/// Renders aggregate upload (TX) and download (RX) rates plus peak throughput badge.
fn render_summary(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    panel_color: Color,
    tx_color: Color,
    rx_color: Color,
) {
    let (rx_rate, tx_rate) = app
        .snapshot
        .nets
        .iter()
        .filter(|n| !is_loopback(&n.name))
        .fold((0u64, 0u64), |(rx, tx), n| {
            (rx.saturating_add(n.rx_rate), tx.saturating_add(n.tx_rate))
        });

    let lines = vec![
        Line::from(vec![
            Span::styled("▲ ", Style::default().fg(tx_color)),
            Span::styled(
                format_rate(tx_rate),
                Style::default().fg(tx_color).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::styled("▼ ", Style::default().fg(rx_color)),
            Span::styled(
                format_rate(rx_rate),
                Style::default().fg(rx_color).add_modifier(Modifier::BOLD),
            ),
        ]),
    ];

    if area.width >= 34 {
        let [left_area, peak_area] =
            Layout::horizontal([Constraint::Min(18), Constraint::Length(20)]).areas(area);
        frame.render_widget(Paragraph::new(lines), left_area);

        let peak = app
            .history
            .net_tx
            .iter()
            .chain(app.history.net_rx.iter())
            .copied()
            .max()
            .unwrap_or(0)
            .max(tx_rate)
            .max(rx_rate);

        let badge_lines = vec![
            Line::from(Span::styled(
                format!("peak {} ", format_rate(peak)),
                Style::default().fg(panel_color),
            )),
            Line::from(vec![
                Span::styled("▲ TX", Style::default().fg(tx_color)),
                Span::styled(" / ", Style::default().fg(app.theme.dim)),
                Span::styled("▼ RX ", Style::default().fg(rx_color)),
            ]),
        ];
        let badge = Paragraph::new(badge_lines).alignment(Alignment::Right);
        frame.render_widget(badge, peak_area);
    } else {
        frame.render_widget(Paragraph::new(lines), area);
    }
}

/// Formats a bytes-per-second rate into a human-readable string (B/s, KiB/s, MiB/s, GiB/s).
fn format_rate(bytes_per_sec: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;

    let rate = bytes_per_sec as f64;
    if rate >= GIB {
        format!("{:.1} GiB/s", rate / GIB)
    } else if rate >= MIB {
        format!("{:.1} MiB/s", rate / MIB)
    } else if rate >= KIB {
        format!("{:.1} KiB/s", rate / KIB)
    } else {
        format!("{} B/s", bytes_per_sec)
    }
}

/// Renders TX above the center horizon and RX mirrored below it using Braille dots.
fn render_graph(app: &App, frame: &mut Frame, area: Rect, tx_color: Color, rx_color: Color) {
    let tx_data: Vec<f64> = app.history.net_tx.iter().map(|&v| v as f64).collect();
    let rx_data: Vec<f64> = app.history.net_rx.iter().map(|&v| v as f64).collect();
    let y_max = tx_data
        .iter()
        .chain(rx_data.iter())
        .copied()
        .fold(MIN_NET_SCALE, f64::max);

    let graph = MirroredBraille::new(&tx_data, &rx_data, y_max, tx_color, rx_color, app.theme.dim);
    frame.render_widget(graph, area);
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, atomic::AtomicU64, mpsc};

    use ratatui::{Terminal, backend::TestBackend};

    use super::{format_rate, render};
    use crate::{ratatui_core::app::App, sysinfo_core::model::sample, utils::theme::Theme};

    /// Verifies network throughput formatting across B/s, KiB/s, MiB/s, and GiB/s.
    #[test]
    fn formats_network_rates_across_units() {
        assert_eq!(format_rate(0), "0 B/s");
        assert_eq!(format_rate(2048), "2.0 KiB/s");
        assert_eq!(format_rate(5 << 20), "5.0 MiB/s");
        assert_eq!(format_rate(3 << 30), "3.0 GiB/s");
    }

    /// Verifies Network panel aggregates non-loopback rates, peak badge, and mirrored Braille graph.
    #[test]
    fn renders_non_loopback_rates_only() {
        let (tx, _rx) = mpsc::channel();
        let mut app = App::new(Theme::dark(), Arc::new(AtomicU64::new(1000)), tx);
        app.apply_snapshot(sample::snapshot());

        let mut terminal = Terminal::new(TestBackend::new(56, 10)).unwrap();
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
        assert!(text.contains("Network"));
        assert!(text.contains("512.0 KiB/s"));
        assert!(text.contains("2.0 MiB/s"));
        assert!(text.contains("peak 2.0 MiB/s"));
        assert!(text.contains("┄"));
        assert!(!text.contains("102.0 MiB/s"));
        assert!(text.chars().any(|c| ('\u{2800}'..='\u{28FF}').contains(&c)));
    }
}
