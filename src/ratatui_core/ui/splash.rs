//! Start-up splash: shows the app name, then a little cat waves before the
//! real application starts.
//!
//! The splash is a pure function of elapsed time ([`scene`]), so it is easy
//! to test. [`draw`] renders one frame and [`run`] plays the whole thing.

use std::time::{Duration, Instant};

use color_eyre::{Report, Result};
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::prelude::*;

use crate::utils::theme::Theme;

// ---- timeline ------------------------------------------------------------

/// How long the cat takes to sit down / settle in.
const CAT_ENTER: Duration = Duration::from_millis(600);
/// How long one wave beat is (paw up *or* down).
const WAVE_BEAT: Duration = Duration::from_millis(180);
/// Total running time of the splash.
pub fn total() -> Duration {
    Duration::from_millis(8200)
}

/// Redraw rate while the splash plays.
const FRAME: Duration = Duration::from_millis(25);

// ---- scene ---------------------------------------------------------------

/// The state of the splash `elapsed` after the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scene {
    /// Which wave beat we're on; 0 = paw down, alternating up/down.
    pub wave: u32,
    /// Whether the cat has settled in yet.
    pub settled: bool,
}

/// Whether the splash is still playing `elapsed` after the start.
/// Returns `None` once the splash is over.
pub fn scene(elapsed: Duration) -> Option<Scene> {
    if elapsed >= total() {
        return None;
    }
    if elapsed < CAT_ENTER {
        return Some(Scene {
            wave: 0,
            settled: false,
        });
    }
    let t = elapsed - CAT_ENTER;
    let beat = (t.as_millis() / WAVE_BEAT.as_millis()) as u32;
    Some(Scene {
        wave: beat,
        settled: true,
    })
}

// ---- cat art -------------------------------------------------------------

/// Width of the cat art, in terminal cells.
const CAT_WIDTH: usize = 15;
/// Height of the cat art.
const CAT_HEIGHT: usize = 6;

fn cat_art(wave: u32) -> [String; CAT_HEIGHT] {
    // Paw up on even beats, down on odd beats. Tail flicks the other way.
    let paw_up = wave.is_multiple_of(2);
    let paw = if paw_up { r" / " } else { r" \ " };
    let tail = if paw_up { " ~" } else { "~ " };
    let wink = if paw_up { "-" } else { "o" };

    [
        format!("   /\\_/\\  {tail}"),
        format!("  ( {wink}.{wink} )  "),
        format!(r"  (  ω  ){paw}"),
        r"  /|   |\    ".to_owned(),
        r" (_|   |_)   ".to_owned(),
        r"   d   b     ".to_owned(),
    ]
}

// ---- rendering -----------------------------------------------------------

/// Write `line` into the buffer starting at column `x`, clipping at the
/// edges. Spaces are transparent.
fn blit(buf: &mut Buffer, area: Rect, x: i32, y: u16, line: &str, style: Style) {
    if y < area.top() || y >= area.bottom() {
        return;
    }
    for (i, ch) in line.chars().enumerate() {
        if ch == ' ' {
            continue;
        }
        let col = x + i as i32;
        if col < i32::from(area.left()) || col >= i32::from(area.right()) {
            continue;
        }
        buf[(col as u16, y)].set_char(ch).set_style(style);
    }
}

fn centered(buf: &mut Buffer, area: Rect, y: u16, text: &str, style: Style) {
    let x = (i32::from(area.width) - text.chars().count() as i32) / 2;
    blit(buf, area, x, y, text, style);
}

const BANNER: [&str; 6] = [
    r"           _                                ",
    r" ___ _   _ ___ _ __ ___   ___  ",
    r"/ __| | | / __| '_ ` _ \ / _ \ ",
    r"\__ \ |_| \__ \ | | | | | (_) |",
    r"|___/\__, |___/_| |_| |_|\___/ ",
    r"     |___/                     ",
];

fn banner_width() -> i32 {
    BANNER.iter().map(|l| l.chars().count()).max().unwrap_or(0) as i32
}

/// The total number of rows the splash block occupies, from the top of the
/// banner down through the credit line and cat.
const BLOCK_H: u16 = 16;

/// Draw the splash as it looks `elapsed` after the start.
pub fn draw(frame: &mut Frame, elapsed: Duration, theme: &Theme) {
    let area = frame.area();
    let Some(scene) = scene(elapsed) else {
        return;
    };
    let buf = frame.buffer_mut();

    let accent = Style::new().fg(theme.accent);
    let dim = Style::new().fg(theme.dim);
    let faint = Style::new().fg(theme.dim).dim();

    let banner_h = BANNER.len() as u16;

    // Center the whole block (banner + divider + tagline + cat + credit) on
    // the screen.
    let top = area.height.saturating_sub(BLOCK_H) / 2;

    // Banner.
    let banner_x = (i32::from(area.width) - banner_width()) / 2;
    for (row, line) in BANNER.iter().enumerate() {
        blit(buf, area, banner_x, top + row as u16, line, accent.bold());
    }

    // Thin divider under the banner, exactly as wide as the banner.
    let divider_w = banner_width().min(i32::from(area.width)) as usize;
    let divider = "─".repeat(divider_w);
    centered(
        buf,
        area,
        top + banner_h,
        &divider,
        Style::new().fg(theme.dim),
    );

    // Tagline.
    centered(
        buf,
        area,
        top + banner_h + 1,
        "A   S Y S T E M   M O N I T O R",
        Style::new().fg(theme.accent).bold(),
    );

    // The waving cat, centered under the tagline.
    let cat_top = top + banner_h + 3;
    let cat_x = (i32::from(area.width) - CAT_WIDTH as i32) / 2;
    for (row, line) in cat_art(scene.wave).iter().enumerate() {
        blit(buf, area, cat_x, cat_top + row as u16, line, accent);
    }

    // Credit line below the cat.
    centered(
        buf,
        area,
        cat_top + CAT_HEIGHT as u16 + 1,
        "Written in Rust — by @xxyu.rioxx",
        faint,
    );

    // Footer hint.
    let footer_y = top + banner_h + 13;
    if footer_y < area.height.saturating_sub(1) {
        centered(buf, area, footer_y, "[ press any key to skip ]", dim);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Played to the end.
    Done,
    /// The user pressed a key.
    Skipped,
    /// The user pressed Ctrl+C: leave the program.
    Quit,
}

/// Play the splash. It reads the keyboard itself, so call it before the
/// input thread starts.
pub fn run<B: Backend>(terminal: &mut Terminal<B>, theme: &Theme) -> Result<Outcome>
where
    Report: From<<B as Backend>::Error>,
{
    let start = Instant::now();
    while start.elapsed() < total() {
        let elapsed = start.elapsed();
        terminal.draw(|frame| draw(frame, elapsed, theme))?;

        if event::poll(FRAME)?
            && let Event::Key(key) = event::read()?
            && key.kind != KeyEventKind::Release
        {
            let ctrl_c =
                key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c');
            return Ok(if ctrl_c {
                Outcome::Quit
            } else {
                Outcome::Skipped
            });
        }
    }
    Ok(Outcome::Done)
}
