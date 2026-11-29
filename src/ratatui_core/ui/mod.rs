pub mod splash;

use ratatui::Frame;

use crate::ratatui_core::app::App;

/// Smallest terminal we lay out for.
pub const MIN_WIDTH: u16 = 80;
pub const MIN_HEIGHT: u16 = 24;

pub fn render(_app: &mut App, frame: &mut Frame) {
    frame.render_widget("Hello World", frame.area());
}
