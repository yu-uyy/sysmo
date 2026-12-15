use clap::ValueEnum;
use ratatui::style::Color;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum ThemeName {
    Dark,
    Light,
    Mono,
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub dim: Color,
    pub surface: Color,
    pub accent: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
    pub rx: Color,
    pub tx: Color,
    pub highlight_fg: Color,
    pub highlight_bg: Color,
    pub has_custom_accent: bool,
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            dim: Color::DarkGray,
            surface: Color::Rgb(20, 24, 36),
            accent: Color::Cyan,
            good: Color::Green,
            warn: Color::Yellow,
            bad: Color::Red,
            rx: Color::LightGreen,
            tx: Color::LightMagenta,
            highlight_fg: Color::Black,
            highlight_bg: Color::Cyan,
            has_custom_accent: false,
        }
    }

    pub fn light() -> Self {
        Self {
            dim: Color::Gray,
            surface: Color::White,
            accent: Color::Blue,
            good: Color::Green,
            warn: Color::Yellow,
            bad: Color::Red,
            rx: Color::Green,
            tx: Color::Magenta,
            highlight_fg: Color::White,
            highlight_bg: Color::Blue,
            has_custom_accent: false,
        }
    }

    pub fn mono() -> Self {
        Self {
            dim: Color::Gray,
            surface: Color::Black,
            accent: Color::White,
            good: Color::White,
            warn: Color::White,
            bad: Color::White,
            rx: Color::White,
            tx: Color::Gray,
            highlight_fg: Color::Black,
            highlight_bg: Color::White,
            has_custom_accent: false,
        }
    }

    /// Colour for a 0..=100 usage value: green, then yellow, then red.
    pub fn level(&self, percent: f64) -> Color {
        if percent < 50.0 {
            self.good
        } else if percent < 80.0 {
            self.warn
        } else {
            self.bad
        }
    }

    /// Linearly blends two RGB colors by 'alpha', fall back to 'base' when either color is a named ANSI color.
    pub fn blend(base: Color, accent: Color, alpha: f32) -> Color {
        let a = alpha.clamp(0.0, 1.0);
        match (base, accent) {
            (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => {
                // Mix each RGB channel independently
                let mix = |c1: u8, c2: u8| -> u8 {
                    (f32::from(c1) + (f32::from(c2) - f32::from(c1)) * a).round() as u8
                };
                Color::Rgb(mix(r1, r2), mix(g1, g2), mix(b1, b2))
            }
            _ => base,
        }
    }

    /// Loads ~/.config/sysmo/colors.toml if it exists, falling back to `base`.
    pub fn load_with_fallback(base: Self) -> Self {
        let Some(path) = Self::config_path() else {
            return base;
        };
        Self::load_from_file(&path, base).unwrap_or(base)
    }

    /// Loads a specific theme file, returning an error if it cannot be read.
    pub fn load_from_file(path: &Path, base: Self) -> std::io::Result<Self> {
        let content = std::fs::read_to_string(path)?;
        Ok(Self::from_config_str(&content, base))
    }

    /// Resolves $XDG_CONFIG_HOME/sysmo/colors.toml (if non-empty) or ~/.config/sysmo/colors.toml
    pub fn config_path() -> Option<PathBuf> {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return Some(PathBuf::from(xdg).join("sysmo").join("colors.toml"));
            }
        }
        std::env::var("HOME")
            .ok()
            .filter(|h| !h.is_empty())
            .map(|home| PathBuf::from(home).join(".config/sysmo/colors.toml"))
    }

    /// Parses simple `key = "#RRGGBB"` or named ANSI color lines on top of `base`.
    pub fn from_config_str(content: &str, mut base: Self) -> Self {
        for line in content.lines() {
            let line = line.trim();
            // Skip empty lines, full-line comments, and [section] headers
            if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
                continue;
            }
            let Some((key, raw_val)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let val = strip_inline_comment(raw_val)
                .trim()
                .trim_matches('"')
                .trim_matches('\'');

            let Some(color) = parse_color(val) else {
                continue;
            };

            match key {
                "dim" => base.dim = color,
                "surface" => base.surface = color,
                "accent" => {
                    base.accent = color;
                    base.has_custom_accent = true;
                }
                "good" => base.good = color,
                "warn" => base.warn = color,
                "bad" => base.bad = color,
                "rx" => base.rx = color,
                "tx" => base.tx = color,
                "highlight_fg" => base.highlight_fg = color,
                "highlight_bg" => base.highlight_bg = color,
                _ => {}
            }
        }
        base
    }

    /// Default per-panel colors for the built-in dark theme.
    pub const PANEL_CPU: Color = Color::Cyan;
    pub const PANEL_MEMORY: Color = Color::Rgb(180, 130, 255);
    pub const PANEL_DISK: Color = Color::Green;
    pub const PANEL_NETWORK: Color = Color::Rgb(222, 140, 176);
    pub const PANEL_PROCESSES: Color = Color::Rgb(154, 136, 204);
    pub const PANEL_SYSTEM: Color = Color::Rgb(110, 168, 255);
    pub const PANEL_TEMPERATURES: Color = Color::Rgb(150, 206, 252);

    /// Returns `self.accent` when a custom/Matugen accent is active, otherwise `default_color`.
    pub fn panel_color(&self, default_color: Color) -> Color {
        if self.has_custom_accent {
            self.accent
        } else {
            default_color
        }
    }
}

impl From<ThemeName> for Theme {
    fn from(name: ThemeName) -> Self {
        match name {
            ThemeName::Dark => Self::dark(),
            ThemeName::Light => Self::light(),
            ThemeName::Mono => Self::mono(),
        }
    }
}

/// Strips `# comments` that appear outside of quotes.
fn strip_inline_comment(s: &str) -> &str {
    let mut in_quotes = false;
    let mut quote_char = '\0';
    for (idx, ch) in s.char_indices() {
        if in_quotes {
            if ch == quote_char {
                in_quotes = false;
            }
        } else if ch == '"' || ch == '\'' {
            in_quotes = true;
            quote_char = ch;
        } else if ch == '#' {
            return &s[..idx];
        }
    }
    s
}

/// Parses either "#RRGGBB" hex or common named ANSI colors.
fn parse_color(val: &str) -> Option<Color> {
    if val.starts_with('#') {
        return parse_hex(val);
    }
    match val.to_ascii_lowercase().as_str() {
        "reset" => Some(Color::Reset),
        "black" => Some(Color::Black),
        "red" => Some(Color::Red),
        "green" => Some(Color::Green),
        "yellow" => Some(Color::Yellow),
        "blue" => Some(Color::Blue),
        "magenta" => Some(Color::Magenta),
        "cyan" => Some(Color::Cyan),
        "gray" | "grey" => Some(Color::Gray),
        "darkgray" | "darkgrey" => Some(Color::DarkGray),
        "white" => Some(Color::White),
        _ => None,
    }
}

/// Converts "#RRGGBB" into ratatui's Color::Rgb(r, g, b).
fn parse_hex(hex: &str) -> Option<Color> {
    let hex = hex.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color::Rgb(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_thresholds() {
        let t = Theme::dark();
        assert_eq!(t.level(0.0), t.good);
        assert_eq!(t.level(49.9), t.good);
        assert_eq!(t.level(50.0), t.warn);
        assert_eq!(t.level(79.9), t.warn);
        assert_eq!(t.level(80.0), t.bad);
        assert_eq!(t.level(100.0), t.bad);
    }

    #[test]
    fn parses_valid_hex_colors() {
        assert_eq!(parse_hex("#ff00aa"), Some(Color::Rgb(255, 0, 170)));
        assert_eq!(parse_hex("invalid"), None);
        assert_eq!(parse_hex("#fff"), None);
    }

    #[test]
    fn config_overrides_and_falls_back() {
        let cfg = r##"
            # Matugen generated
            accent = "#cba6f7"
            bad = "#f38ba8"
        "##;
        let base = Theme::dark();
        let loaded = Theme::from_config_str(cfg, base);

        assert_eq!(loaded.accent, Color::Rgb(203, 166, 247));
        assert_eq!(loaded.bad, Color::Rgb(243, 139, 168));
        assert_eq!(loaded.good, base.good);
    }

    #[test]
    fn handles_sections_inline_comments_and_ansi_names() {
        let cfg = r##"
            [colors]
            accent = "#cba6f7" # primary
            warn = "yellow"    # named ANSI
        "##;
        let loaded = Theme::from_config_str(cfg, Theme::dark());
        assert_eq!(loaded.accent, Color::Rgb(203, 166, 247));
        assert_eq!(loaded.warn, Color::Yellow);
    }

    #[test]
    fn blends_rgb_and_falls_back_for_ansi() {
        let black = Color::Rgb(0, 0, 0);
        let white = Color::Rgb(200, 100, 50);

        assert_eq!(Theme::blend(black, white, 0.5), Color::Rgb(100, 50, 25));
        assert_eq!(
            Theme::blend(Color::DarkGray, Color::Cyan, 0.5),
            Color::DarkGray
        );
    }
}
