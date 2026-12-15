//! Renders the Disk panel with space usage, live R/W throughput, Braille I/O curve, and per-mount gauges.

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{LineGauge, Paragraph},
};

use super::graphs::BrailleArea;
use crate::{
    ratatui_core::{app::App, ui::panel_block},
    sysinfo_core::model::ratio,
    utils::theme::Theme,
};

/// Number of bytes in one Gibibyte.
const BYTES_PER_GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// Minimum I/O scale floor (64 KiB/s) so idle background noise stays flat.
const MIN_IO_SCALE: f64 = 64.0 * 1024.0;

/// Renders the Disk panel, including aggregate usage, live R/W rates, I/O curve, and mount bars.
pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    let panel_color = app.theme.panel_color(Theme::PANEL_DISK);
    let block = panel_block(" 󰋊 Disk ", panel_color);

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let [left_col, right_col] =
        Layout::horizontal([Constraint::Percentage(65), Constraint::Percentage(35)]).areas(inner);

    let [summary_area, graph_area] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).areas(left_col);

    render_summary(app, frame, summary_area, panel_color);
    render_mounts(app, frame, right_col);
    render_graph(app, frame, graph_area, panel_color);
}

/// Renders aggregate disk usage, live R/W throughput, and I/O peak scale badge.
fn render_summary(app: &App, frame: &mut Frame, area: Rect, panel_color: Color) {
    let theme = &app.theme;

    // Sum used, total space, and live I/O rates across all reported disks.
    let (total_used, total_space, read_rate, write_rate) =
        app.snapshot
            .disks
            .iter()
            .fold((0u64, 0u64, 0u64, 0u64), |(u, t, r, w), d| {
                (
                    u.saturating_add(d.used()),
                    t.saturating_add(d.total),
                    r.saturating_add(d.read_rate),
                    w.saturating_add(d.write_rate),
                )
            });

    let percent = ratio(total_used, total_space) * 100.0;
    let usage_color = theme.level(percent);

    let top_lines = vec![
        Line::from(Span::styled(
            format!("{:.0}%", percent),
            Style::default()
                .fg(usage_color)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!(
                "{:.1} / {:.1} GiB",
                bytes_to_gib(total_used),
                bytes_to_gib(total_space)
            ),
            Style::default().fg(panel_color),
        )),
    ];

    let [top_area, rw_area] =
        Layout::vertical([Constraint::Length(2), Constraint::Length(1)]).areas(area);

    if area.width >= 30 {
        let [left_area, peak_area] =
            Layout::horizontal([Constraint::Min(20), Constraint::Length(22)]).areas(top_area);
        frame.render_widget(Paragraph::new(top_lines), left_area);

        let peak_io = app
            .history
            .disk_io
            .iter()
            .copied()
            .max()
            .unwrap_or(0)
            .max(read_rate.saturating_add(write_rate));
        let badge = Paragraph::new(format!("I/O peak {} ", format_rate(peak_io)))
            .alignment(Alignment::Right)
            .style(Style::default().fg(panel_color));
        frame.render_widget(badge, peak_area);
    } else {
        frame.render_widget(Paragraph::new(top_lines), top_area);
    }

    let rw_line = Line::from(Span::styled(
        format!(
            "R {}  W {}",
            format_rate(read_rate),
            format_rate(write_rate)
        ),
        Style::default().fg(panel_color),
    ));
    frame.render_widget(Paragraph::new(rw_line), rw_area);
}

/// Renders one horizontal LineGauge bar per mounted disk that fits in the available height.
fn render_mounts(app: &App, frame: &mut Frame, area: Rect) {
    let disks = &app.snapshot.disks;
    let visible = (area.height as usize).min(disks.len());

    // Stop early if no disks are reported  yet or there is no vertical space.
    if visible == 0 {
        return;
    }

    let rows = Layout::vertical(vec![Constraint::Length(1); visible]).split(area);

    for (disk, &row_area) in disks.iter().zip(rows.iter()) {
        let used_ratio = disk.used_ratio();
        let percent = used_ratio * 100.0;
        let bar_color = app.theme.level(percent);

        // Fall back to the device name if a disk has a no mount path.
        let mount_name = if disk.mount.is_empty() {
            disk.name.as_str()
        } else {
            disk.mount.as_str()
        };
        let label = format!(" {:<10} {:>3.0}% ", mount_name, percent);

        let gauge = LineGauge::default()
            .ratio(used_ratio)
            .label(label)
            .filled_symbol("━")
            .unfilled_symbol("─")
            .filled_style(Style::default().fg(bar_color))
            .unfilled_style(Style::default().fg(app.theme.dim));

        frame.render_widget(gauge, row_area);
    }
}

/// Converts raw bytes into Gibibytes.
fn bytes_to_gib(bytes: u64) -> f64 {
    bytes as f64 / BYTES_PER_GIB
}

/// Formats a bytes-per-second I/O rate into B/s, KiB/s, MiB/s, or GiB/s.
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

/// Renders aggregate disk read/write activity as a right-anchored Braille pulse curve.
fn render_graph(app: &App, frame: &mut Frame, area: Rect, panel_color: Color) {
    let data: Vec<f64> = app.history.disk_io.iter().map(|&v| v as f64).collect();
    let y_max = data.iter().copied().fold(MIN_IO_SCALE, f64::max);

    let graph = BrailleArea::new(&data, y_max, panel_color).guide(app.theme.dim);
    frame.render_widget(graph, area);
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, atomic::AtomicU64, mpsc};

    use ratatui::{Terminal, backend::TestBackend};

    use super::{bytes_to_gib, render};
    use crate::{ratatui_core::app::App, sysinfo_core::model::sample, utils::theme::Theme};

    /// Verifies raw byte counts convert cleanly into Gibibytes.
    #[test]
    fn converts_bytes_to_gib() {
        assert_eq!(bytes_to_gib(0), 0.0);
        assert_eq!(bytes_to_gib(500 << 30), 500.0);
    }

    /// Verifies Disk panel renders aggregate GiB usage, R/W rates, I/O peak, and Braille curve.
    #[test]
    fn renders_disk_summary_and_mount_gauge() {
        let (tx, _rx) = mpsc::channel();
        let mut app = App::new(Theme::dark(), Arc::new(AtomicU64::new(1000)), tx);
        app.apply_snapshot(sample::snapshot());

        let mut terminal = Terminal::new(TestBackend::new(72, 10)).unwrap();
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
        assert!(text.contains("Disk"));
        assert!(text.contains("60%"));
        assert!(text.contains("300.0 / 500.0 GiB"));
        assert!(text.contains("R 40.0 MiB/s"));
        assert!(text.contains("W 12.0 MiB/s"));
        assert!(text.contains("I/O peak 52.0 MiB/s"));
        assert!(text.contains("/"));
        assert!(text.chars().any(|c| ('\u{2800}'..='\u{28FF}').contains(&c)));
    }
}
