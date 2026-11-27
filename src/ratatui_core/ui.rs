use ratatui::Frame;

use crate::ratatui_core::app::App;

pub fn render(_app: &mut App, frame: &mut Frame) {
    frame.render_widget("Hello World", frame.area());
}
