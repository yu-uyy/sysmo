//! Reusable right-anchored 2x4 sub-pixel Braille graph widgets.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::Widget,
};

use crate::utils::theme::Theme;

/// Unicode Braille dot bitmasks for the left sub-column from top (`dy = 0`) to bottom (`dy = 3`).
const BRAILLE_LEFT: [u8; 4] = [0x01, 0x02, 0x04, 0x40];

/// Unicode Braille dot bitmasks for the right sub-column from top (`dy = 0`) to bottom (`dy = 3`).
const BRAILLE_RIGHT: [u8; 4] = [0x08, 0x10, 0x20, 0x80];

/// Right-anchored filled Braille area graph with 2x horizontal and 4x vertical sub-pixel resolution.
pub struct BrailleArea<'a> {
    values: &'a [f64],
    y_max: f64,
    color: Color,
    guide_color: Option<Color>,
    gradient_surface: Option<Color>,
}

impl<'a> BrailleArea<'a> {
    /// Creates a new right-anchored Braille area graph scaled to `0.0..=y_max`.
    pub fn new(values: &'a [f64], y_max: f64, color: Color) -> Self {
        Self {
            values,
            y_max,
            color,
            guide_color: None,
            gradient_surface: None,
        }
    }

    /// Enables a subtle horizontal `50%` dotted reference line when height allows.
    pub fn guide(mut self, color: Color) -> Self {
        self.guide_color = Some(color);
        self
    }

    /// Shades filled Braille cells from `surface` upward and highlights the top ridge.
    pub fn ridge_gradient(mut self, surface: Color) -> Self {
        self.gradient_surface = Some(surface);
        self
    }
}

impl Widget for BrailleArea<'_> {
    /// Renders the newest samples flush against the right edge using bottom-up Braille dots.
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width == 0 || area.height == 0 {
            return;
        }

        if let Some(gc) = self.guide_color
            && area.height >= 3
        {
            let mid_y = area.y + area.height / 2;
            for col in 0..area.width {
                buf[(area.x + col, mid_y)].set_char('┄').set_fg(gc);
            }
        }

        if self.values.is_empty() || !self.y_max.is_finite() || self.y_max <= 0.0 {
            return;
        }

        let visible_len = self.values.len().min(area.width as usize);
        let start = self.values.len() - visible_len;
        let col_offset = area.width - visible_len as u16;
        let sub_h = area.height * 4;

        for k in 0..visible_len {
            let idx = start + k;
            let curr = sanitize(self.values[idx]);
            let prev = if idx > 0 {
                sanitize(self.values[idx - 1])
            } else {
                curr
            };

            let left_dots = filled_subpixels(0.5 * (prev + curr), self.y_max, sub_h);
            let right_dots = filled_subpixels(curr, self.y_max, sub_h);
            let col_peak = left_dots.max(right_dots);
            let top_row_from_bottom = col_peak.saturating_sub(1) / 4;
            let top_r = area.height.saturating_sub(1 + top_row_from_bottom);
            let x = area.x + col_offset + k as u16;

            for r in 0..area.height {
                let row_bottom_sub = (area.height - 1 - r) * 4;
                let mut mask = 0u8;

                for s in 0..4u16 {
                    let sub_y = row_bottom_sub + s;
                    let dy = (3 - s) as usize;
                    if sub_y < left_dots {
                        mask |= BRAILLE_LEFT[dy];
                    }
                    if sub_y < right_dots {
                        mask |= BRAILLE_RIGHT[dy];
                    }
                }

                if mask != 0 {
                    let (fg, bold) = match self.gradient_surface {
                        Some(surface) => {
                            if col_peak > 0 && r == top_r {
                                (self.color, true)
                            } else if matches!(
                                (surface, self.color),
                                (Color::Rgb(_, _, _), Color::Rgb(_, _, _))
                            ) {
                                let row_from_bottom = area.height - 1 - r;
                                let ratio = f32::from(row_from_bottom)
                                    / f32::from(top_row_from_bottom.max(1));
                                (
                                    Theme::blend(surface, self.color, 0.25 + 0.45 * ratio),
                                    false,
                                )
                            } else {
                                (self.color, false)
                            }
                        }
                        None => (self.color, false),
                    };

                    let mut style = Style::default().fg(fg);
                    if bold {
                        style = style.add_modifier(Modifier::BOLD);
                    }
                    buf[(x, area.y + r)]
                        .set_char(braille_char(mask))
                        .set_style(style);
                }
            }
        }
    }
}

/// Split-horizon bidirectional Braille graph (`upper` grows up, `lower` mirrors down).
pub struct MirroredBraille<'a> {
    upper: &'a [f64],
    lower: &'a [f64],
    y_max: f64,
    upper_color: Color,
    lower_color: Color,
    horizon_color: Color,
}

impl<'a> MirroredBraille<'a> {
    /// Creates a mirrored split-horizon Braille graph sharing a common `y_max` scale.
    pub fn new(
        upper: &'a [f64],
        lower: &'a [f64],
        y_max: f64,
        upper_color: Color,
        lower_color: Color,
        horizon_color: Color,
    ) -> Self {
        Self {
            upper,
            lower,
            y_max,
            upper_color,
            lower_color,
            horizon_color,
        }
    }
}

impl Widget for MirroredBraille<'_> {
    /// Renders `upper` bottom-up above the center seam and `lower` top-down below it.
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width == 0 || area.height == 0 {
            return;
        }

        if area.height == 1 {
            BrailleArea::new(self.lower, self.y_max, self.lower_color).render(area, buf);
            return;
        }

        let (top_h, bot_y, bot_h) = if area.height >= 3 {
            let top_h = (area.height - 1) / 2;
            let horizon_y = area.y + top_h;
            for col in 0..area.width {
                buf[(area.x + col, horizon_y)]
                    .set_char('┄')
                    .set_fg(self.horizon_color);
            }
            (top_h, horizon_y + 1, area.height - 1 - top_h)
        } else {
            (1, area.y + 1, 1)
        };

        if !self.y_max.is_finite() || self.y_max <= 0.0 {
            return;
        }

        let top_area = Rect {
            x: area.x,
            y: area.y,
            width: area.width,
            height: top_h,
        };
        BrailleArea::new(self.upper, self.y_max, self.upper_color).render(top_area, buf);

        if self.lower.is_empty() {
            return;
        }

        let visible_len = self.lower.len().min(area.width as usize);
        let start = self.lower.len() - visible_len;
        let col_offset = area.width - visible_len as u16;
        let sub_h = bot_h * 4;

        for k in 0..visible_len {
            let idx = start + k;
            let curr = sanitize(self.lower[idx]);
            let prev = if idx > 0 {
                sanitize(self.lower[idx - 1])
            } else {
                curr
            };

            let left_dots = filled_subpixels(0.5 * (prev + curr), self.y_max, sub_h);
            let right_dots = filled_subpixels(curr, self.y_max, sub_h);
            let x = area.x + col_offset + k as u16;

            for r in 0..bot_h {
                let row_top_sub = r * 4;
                let mut mask = 0u8;

                for s in 0..4u16 {
                    let sub_y = row_top_sub + s;
                    let dy = s as usize;
                    if sub_y < left_dots {
                        mask |= BRAILLE_LEFT[dy];
                    }
                    if sub_y < right_dots {
                        mask |= BRAILLE_RIGHT[dy];
                    }
                }

                if mask != 0 {
                    buf[(x, bot_y + r)]
                        .set_char(braille_char(mask))
                        .set_fg(self.lower_color);
                }
            }
        }
    }
}

/// Replaces non-finite or negative sample readings with `0.0`.
fn sanitize(val: f64) -> f64 {
    if val.is_finite() && val > 0.0 {
        val
    } else {
        0.0
    }
}

/// Converts a sample reading into `0..=sub_h` lit sub-pixels, ensuring non-zero values light >=1 dot.
fn filled_subpixels(val: f64, y_max: f64, sub_h: u16) -> u16 {
    if val <= 0.0 || y_max <= 0.0 || sub_h == 0 {
        return 0;
    }
    let norm = (val / y_max).clamp(0.0, 1.0);
    (norm * f64::from(sub_h)).ceil().max(1.0) as u16
}

/// Maps an 8-bit Braille dot mask to its `U+2800..=U+28FF` Unicode character.
fn braille_char(mask: u8) -> char {
    char::from_u32(0x2800 + u32::from(mask)).unwrap_or(' ')
}

#[cfg(test)]
mod tests {
    use ratatui::{
        buffer::Buffer,
        layout::Rect,
        style::{Color, Modifier},
        widgets::Widget,
    };

    use super::{BrailleArea, MirroredBraille, braille_char};

    /// Verifies Braille bitmasks map to expected Unicode characters.
    #[test]
    fn maps_braille_bitmasks_to_unicode() {
        assert_eq!(braille_char(0xFF), '⣿');
        assert_eq!(braille_char(0xC0), '⣀');
        assert_eq!(braille_char(0x09), '⠉');
    }

    /// Verifies BrailleArea anchors short sample slices flush against the right edge.
    #[test]
    fn right_anchors_samples_and_draws_midline_guide() {
        let area = Rect::new(0, 0, 10, 4);
        let mut buf = Buffer::empty(area);
        let samples = [100.0, 100.0];

        BrailleArea::new(&samples, 100.0, Color::Cyan)
            .guide(Color::DarkGray)
            .render(area, &mut buf);

        assert_eq!(buf[(0, 2)].symbol(), "┄");
        assert_eq!(buf[(7, 3)].symbol(), " ");
        assert_eq!(buf[(8, 0)].symbol(), "⣿");
        assert_eq!(buf[(9, 0)].symbol(), "⣿");
    }

    /// Verifies MirroredBraille keeps the horizon row unbroken between TX above and RX below.
    #[test]
    fn renders_mirrored_upper_and_lower_halves() {
        let area = Rect::new(0, 0, 6, 5);
        let mut buf = Buffer::empty(area);
        let tx = [10.0];
        let rx = [10.0];

        MirroredBraille::new(
            &tx,
            &rx,
            100.0,
            Color::Magenta,
            Color::Cyan,
            Color::DarkGray,
        )
        .render(area, &mut buf);

        assert_eq!(buf[(5, 1)].symbol(), "⣀");
        assert_eq!(buf[(0, 2)].symbol(), "┄");
        assert_eq!(buf[(5, 2)].symbol(), "┄");
        assert_eq!(buf[(5, 3)].symbol(), "⠉");
    }

    /// Verifies ridge_gradient highlights the upper top ridge and shades lower cells darker.
    #[test]
    fn highlights_top_ridge_and_shades_body_in_gradient_mode() {
        let area = Rect::new(0, 0, 4, 4);
        let mut buf = Buffer::empty(area);
        let ridge = Color::Rgb(180, 130, 255);
        let surface = Color::Rgb(20, 20, 30);

        BrailleArea::new(&[100.0], 100.0, ridge)
            .ridge_gradient(surface)
            .render(area, &mut buf);

        assert_eq!(buf[(3, 0)].fg, ridge);
        assert!(buf[(3, 0)].modifier.contains(Modifier::BOLD));
        assert_ne!(buf[(3, 3)].fg, ridge);
        assert!(!buf[(3, 3)].modifier.contains(Modifier::BOLD));
    }
}
