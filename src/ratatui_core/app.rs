//! Sysmo: A terminal based system monitor - By, @xxyu.rioxx
/// Application
#[derive(Debug, Default)]
struct App {
    pub should_quit: bool,
}

impl App {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn quit(&mut self) {
        self.should_quit = true;
    }
}
