//! Renders the Temperatures panel with sensor labels, Celsius readings, and level bars.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    widgets::{LineGauge, Paragraph},
};

use crate::{
    ratatui_core::{app::App, ui::panel_block},
    utils::theme::Theme,
};

/// Renders the Temperatures panel inside its layout rectangle.
pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    let theme = app.theme;
    let panel_color = theme.panel_color(Theme::PANEL_TEMPERATURES);
    let block = panel_block("  Temperatures ", panel_color);

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let sensors: Vec<(&'static str, f32)> = app
        .snapshot
        .temps
        .iter()
        .filter_map(|t| friendly_label(&t.label).map(|name| (name, t.temp_c)))
        .collect();

    let visible = (area.height as usize).min(sensors.len());

    if visible == 0 {
        let msg = Paragraph::new("No temperature sensors").style(Style::default().fg(theme.dim));
        frame.render_widget(msg, inner);
        return;
    }

    let rows = Layout::vertical(vec![Constraint::Length(1); visible]).split(inner);

    for ((name, temp_c), &row_area) in sensors.iter().zip(rows.iter()) {
        let ratio = (f64::from(*temp_c) / 100.0).clamp(0.0, 1.0);
        let bar_color = temp_color(&theme, *temp_c);
        let label = format!(" {:<6} {:>3.0}°C ", name, temp_c);

        let gauge = LineGauge::default()
            .ratio(ratio)
            .label(label)
            .filled_symbol("━")
            .unfilled_symbol("─")
            .filled_style(Style::default().fg(bar_color))
            .unfilled_style(Style::default().fg(theme.dim));

        frame.render_widget(gauge, row_area);
    }
}

/// Picks a color for Celsius readings using theme thresholds.
fn temp_color(theme: &Theme, temp_c: f32) -> Color {
    theme.level(f64::from(temp_c))
}

/// Maps verbose `hwmon` sensor names to short, uniform labels.
fn friendly_label(raw: &str) -> Option<&'static str> {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("k10temp") || lower.contains("coretemp") || lower.contains("cpu") {
        Some("CPU")
    } else if lower.contains("amdgpu") || lower.contains("nvidia") || lower.contains("gpu") {
        Some("GPU")
    } else if lower.contains("nvme") {
        Some("SSD")
    } else if lower.contains("mt79") || lower.contains("iwlwifi") || lower.contains("wifi") {
        Some("Wi-Fi")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, atomic::AtomicU64, mpsc};

    use ratatui::{Terminal, backend::TestBackend};

    use super::{friendly_label, render};
    use crate::{
        ratatui_core::app::App,
        sysinfo_core::model::{TempInfo, sample},
        utils::theme::Theme,
    };

    /// Verifies raw hwmon labels map to uniform hardware categories.
    #[test]
    fn maps_hwmon_labels_to_friendly_names() {
        assert_eq!(friendly_label("k10temp Tctl"), Some("CPU"));
        assert_eq!(friendly_label("amdgpu edge"), Some("GPU"));
        assert_eq!(friendly_label("nvme Composite"), Some("SSD"));
        assert_eq!(friendly_label("mt7921_phy0"), Some("Wi-Fi"));
        assert_eq!(friendly_label("acpitz temp1"), None);
    }

    /// Verifies Temperatures panel renders fallback message when empty and sensor bars when populated.
    #[test]
    fn renders_placeholder_when_empty_and_gauges_when_present() {
        let (tx, _rx) = mpsc::channel();
        let mut app = App::new(Theme::dark(), Arc::new(AtomicU64::new(1000)), tx);
        app.apply_snapshot(sample::snapshot());

        let mut terminal = Terminal::new(TestBackend::new(45, 6)).unwrap();
        terminal
            .draw(|frame| render(&app, frame, frame.area()))
            .unwrap();

        let empty_text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(empty_text.contains("No temperature sensors"));

        app.snapshot.temps.push(TempInfo {
            label: "k10temp Tctl".to_owned(),
            temp_c: 52.0,
        });
        terminal
            .draw(|frame| render(&app, frame, frame.area()))
            .unwrap();

        let sensor_text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(sensor_text.contains("CPU"));
        assert!(sensor_text.contains("52°C"));
    }
}
