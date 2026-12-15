//! Start-up splash: shows the app name, then a little cat waves next to the
//! banner before the real application starts.
//!
//! The splash is a pure function of elapsed time ([`scene`]), so it is easy
//! to test. [`draw`] renders one frame and [`run`] plays the whole thing.

use std::time::{Duration, Instant};

use color_eyre::{Report, Result};
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::prelude::*;

use crate::utils::theme::Theme;

// ---- timeline ------------------------------------------------------------

/// How long the cat takes to settle in.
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
const CAT_WIDTH: usize = 11;
/// Height of the cat art.
const CAT_HEIGHT: usize = 6;
/// Gap between the banner and the cat, in cells.
const CAT_GAP: i32 = 2;

fn cat_art(wave: u32) -> [String; CAT_HEIGHT] {
    // Paw up on even beats, down on odd beats. Tail flicks the other way.
    let paw_up = wave.is_multiple_of(2);
    let paw = if paw_up { r" / " } else { r" \ " };
    let tail = if paw_up { "~" } else { " " };
    let wink = if paw_up { "-" } else { "o" };

    [
        format!("  /\\_/\\ {tail}"),
        format!(" ( {wink}.{wink} ) "),
        format!(r" (  ω  ){paw}"),
        r" /|   |\   ".to_owned(),
        r"(_|   |_)  ".to_owned(),
        r"  d   b    ".to_owned(),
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

// Banner rows have NO trailing spaces — their visible width is their real
// width, so measuring is exact and nothing gets pushed apart.
const BANNER: [&str; 6] = [
    r"           _",
    r" ___ _   _ ___ _ __ ___   ___",
    r"/ __| | | / __| '_ ` _ \ / _ \ ",
    r"\__ \ |_| \__ \ | | | | | (_) |",
    r"|___/\__, |___/_| |_| |_|\___/ ",
    r"     |___/",
];

/// Visible width of the banner (the widest trimmed row).
fn banner_width() -> i32 {
    BANNER
        .iter()
        .map(|l| l.trim_end().chars().count())
        .max()
        .unwrap_or(0) as i32
}

/// The total number of rows the splash block occupies, from the top of the
/// banner down through the credit line.
const BLOCK_H: u16 = 9;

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

    // Official Rust orange (#E9573F) for the "Rust" keyword.
    // let rust_orange = Style::new().fg(Color::Rgb(233, 87, 63)).bold();
    let rust_orange = Style::new().fg(theme.accent).bold();
    // A distinct colour for the handle so it pops next to the orange.
    let handle_style = Style::new().fg(theme.accent).bold();

    let banner_h = BANNER.len() as u16;

    // Center the whole block (banner + divider + tagline + credit) on the
    // screen. The cat rides alongside the banner, so it doesn't add height.
    let top = area.height.saturating_sub(BLOCK_H) / 2;

    // Group banner + gap + cat horizontally so the pair is centered together.
    let group_w = banner_width() + CAT_GAP + CAT_WIDTH as i32;
    let group_x = (i32::from(area.width) - group_w) / 2;

    // Banner.
    for (row, line) in BANNER.iter().enumerate() {
        blit(buf, area, group_x, top + row as u16, line, accent.bold());
    }

    // The waving cat, sitting snug to the right of the banner and vertically
    // aligned with its middle.
    let cat_x = group_x + banner_width() + CAT_GAP;
    let cat_top = top + (banner_h.saturating_sub(CAT_HEIGHT as u16)) / 2;
    for (row, line) in cat_art(scene.wave).iter().enumerate() {
        blit(buf, area, cat_x, cat_top + row as u16, line, accent);
    }

    // Thin divider spanning the full group width (banner + gap + cat), so it
    // underlines the cat too.
    let divider_w = group_w.min(i32::from(area.width)) as usize;
    let divider = "─".repeat(divider_w);
    blit(
        buf,
        area,
        group_x,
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

    // Credit line, drawn in segments so "Rust" and the handle can each get
    // their own colour.
    let credit_y = top + banner_h + 3;
    let before = "Written in ";
    let rust = "Rust";
    let mid = " — by ";
    let handle = "@xxyu.rioxx";

    let total_w = before.chars().count() as i32
        + rust.chars().count() as i32
        + mid.chars().count() as i32
        + handle.chars().count() as i32;
    let mut cx = (i32::from(area.width) - total_w) / 2;

    blit(buf, area, cx, credit_y, before, faint);
    cx += before.chars().count() as i32;

    blit(buf, area, cx, credit_y, rust, rust_orange);
    cx += rust.chars().count() as i32;

    blit(buf, area, cx, credit_y, mid, faint);
    cx += mid.chars().count() as i32;

    blit(buf, area, cx, credit_y, handle, handle_style);

    // Footer hint.
    let footer_y = top + banner_h + 5;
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ratatui::{Terminal, backend::TestBackend};

    use super::{CAT_ENTER, Scene, WAVE_BEAT, draw, scene, total};
    use crate::utils::theme::Theme;

    /// Verifies splash timeline transitions from entrance to waving beats to completion.
    #[test]
    fn scene_progresses_from_enter_to_waving_to_done() {
        assert_eq!(
            scene(Duration::from_millis(100)),
            Some(Scene {
                wave: 0,
                settled: false,
            })
        );
        assert_eq!(
            scene(CAT_ENTER),
            Some(Scene {
                wave: 0,
                settled: true,
            })
        );
        assert_eq!(
            scene(CAT_ENTER + WAVE_BEAT),
            Some(Scene {
                wave: 1,
                settled: true,
            })
        );
        assert_eq!(scene(total()), None);
    }

    /// Verifies splash frame renders banner and tagline into a terminal buffer cleanly.
    #[test]
    fn draw_renders_banner_and_cat_without_panicking() {
        let theme = Theme::dark();
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| draw(frame, CAT_ENTER, &theme))
            .unwrap();

        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(text.contains("A   S Y S T E M   M O N I T O R"));
    }
}
