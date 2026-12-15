//! Renders the System panel with host metadata, live uptime, and distro artwork.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::distro_art;
use crate::{
    ratatui_core::{app::App, ui::panel_block},
    utils::theme::Theme,
};

/// Minimum width reserved for the metadata rows before hiding artwork.
const MIN_INFO_WIDTH: u16 = 28;

/// Maximum byte size allowed for `~/.config/sysmo/art.txt`.
const MAX_CUSTOM_ART_BYTES: u64 = 64 * 1024;

/// Static host metadata collected once at startup for the System panel.
#[derive(Debug, Clone)]
pub struct SystemMeta {
    pub user: String,
    pub kernel: String,
    pub packages: String,
    pub shell: String,
    pub wm: String,
    pub custom_art: Option<Vec<String>>,
    pub fastfetch_art: Option<Vec<String>>,
}

impl SystemMeta {
    /// Collects static host details and optional custom or fastfetch artwork once.
    pub fn collect() -> Self {
        let kernel = sysinfo::System::kernel_version()
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "—".to_owned());

        Self {
            user: detect_user(),
            kernel,
            packages: detect_packages(),
            shell: detect_shell(),
            wm: detect_wm(),
            custom_art: load_custom_art(),
            fastfetch_art: detect_fastfetch_art(),
        }
    }
}

/// Renders the System panel inside its layout rectangle.
pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    let panel_color = app.theme.panel_color(Theme::PANEL_SYSTEM);
    let block = panel_block("  System ", panel_color);

    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let available_art_w = inner.width.saturating_sub(MIN_INFO_WIDTH + 4);
    let lines = build_info_lines(app, panel_color, inner.height as usize);

    // Art priority: user art.txt -> fitting fastfetch logo -> sized built-in logo.
    if let Some(custom) = app.sys_meta.custom_art.as_deref()
        && let (w, _) = art_dimensions(custom)
        && should_show_art(inner, w)
    {
        render_split(frame, inner, lines, custom, panel_color);
        return;
    }

    if let Some(ff) = app.sys_meta.fastfetch_art.as_deref()
        && let (w, h) = art_dimensions(ff)
        && h <= inner.height
        && should_show_art(inner, w)
    {
        render_split(frame, inner, lines, ff, panel_color);
        return;
    }

    let builtin = distro_art::for_os_sized(&app.snapshot.sys.os, available_art_w, inner.height);
    let (builtin_w, _) = art_dimensions(builtin);
    if should_show_art(inner, builtin_w) {
        render_split(frame, inner, lines, builtin, panel_color);
    } else {
        render_info_centered(frame, inner, lines);
    }
}

/// Splits `inner` horizontally to show vertically centered metadata on left and artwork on right.
fn render_split<T: AsRef<str>>(
    frame: &mut Frame,
    inner: Rect,
    info_lines: Vec<Line<'static>>,
    art: &[T],
    color: Color,
) {
    let (art_w, _) = art_dimensions(art);
    let [info_area, art_area] = Layout::horizontal([
        Constraint::Min(MIN_INFO_WIDTH),
        Constraint::Length(art_w + 4),
    ])
    .areas(inner);

    render_info_centered(frame, info_area, info_lines);
    render_art(frame, art_area, art, color);
}

/// Vertically centers the metadata lines inside `area`.
fn render_info_centered(frame: &mut Frame, area: Rect, lines: Vec<Line<'static>>) {
    let info_h = lines.len().min(area.height as usize) as u16;
    let y = area.y + area.height.saturating_sub(info_h) / 2;
    let target = Rect {
        x: area.x,
        y,
        width: area.width,
        height: info_h,
    };

    frame.render_widget(Paragraph::new(lines), target);
}

/// Builds header, core host rows, and optional WM/CPU rows to fit `max_rows`.
fn build_info_lines(app: &App, panel_color: Color, max_rows: usize) -> Vec<Line<'static>> {
    let os = format_os(&app.snapshot.sys.os);
    let uptime = format_uptime(app.snapshot.sys.uptime_in_secs);

    let mut rows = vec![
        icon_row("", "OS", os, panel_color),
        icon_row("", "Kernel", &app.sys_meta.kernel, panel_color),
        icon_row("", "Uptime", &uptime, panel_color),
        icon_row("", "Packages", &app.sys_meta.packages, panel_color),
        icon_row("", "Shell", &app.sys_meta.shell, panel_color),
    ];

    if !app.sys_meta.wm.is_empty() && rows.len() < max_rows {
        rows.push(icon_row("", "WM", &app.sys_meta.wm, panel_color));
    }

    let cpu = format_cpu_brand(&app.snapshot.cpu_brand);
    if !cpu.is_empty() && rows.len() < max_rows {
        rows.push(icon_row("", "CPU", &cpu, panel_color));
    }

    let header = format_user_host(&app.sys_meta.user, &app.snapshot.sys.hostname);
    if !header.is_empty() && rows.len() + 2 <= max_rows {
        let rule = "─".repeat(header.chars().count().clamp(12, 26));
        let mut with_header = Vec::with_capacity(rows.len() + 2);
        with_header.push(Line::from(Span::styled(
            header,
            Style::default()
                .fg(panel_color)
                .add_modifier(Modifier::BOLD),
        )));
        with_header.push(Line::from(Span::styled(
            rule,
            Style::default().fg(app.theme.dim),
        )));
        with_header.extend(rows);
        return with_header;
    }

    rows
}

/// Formats one icon-prefixed, aligned label-value row for the System panel.
fn icon_row(icon: &str, label: &str, value: &str, label_color: Color) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            format!("{icon} {label:<9}"),
            Style::default()
                .fg(label_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(value.to_owned()),
    ])
}

/// Joins non-empty user and hostname into `user@hostname`.
fn format_user_host(user: &str, host: &str) -> String {
    match (user.is_empty(), host.is_empty()) {
        (false, false) => format!("{user}@{host}"),
        (false, true) => user.to_owned(),
        (true, false) => host.to_owned(),
        (true, true) => String::new(),
    }
}

/// Shortens verbose CPU brand strings for compact single-line display.
fn format_cpu_brand(raw: &str) -> String {
    let mut s = raw
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace(" with Radeon Graphics", "");

    if let Some((head, _)) = s.split_once(" @ ") {
        s = head.to_owned();
    }
    if let Some(stripped) = s.trim().strip_suffix(" CPU") {
        s = stripped.to_owned();
    }

    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Computes the `(width, height)` bounding box of an ASCII art slice.
fn art_dimensions<T: AsRef<str>>(lines: &[T]) -> (u16, u16) {
    let width = lines
        .iter()
        .map(|l| l.as_ref().chars().count())
        .max()
        .unwrap_or(0)
        .min(u16::MAX as usize) as u16;
    let height = lines.len().min(u16::MAX as usize) as u16;
    (width, height)
}

/// Checks whether the inner panel area can cleanly fit both metadata and artwork.
fn should_show_art(inner: Rect, art_w: u16) -> bool {
    inner.width >= MIN_INFO_WIDTH + art_w + 4 && inner.height >= 5
}

/// Centers and renders ASCII artwork left-aligned inside `area` to preserve line spacing.
fn render_art<T: AsRef<str>>(frame: &mut Frame, area: Rect, lines: &[T], color: Color) {
    let (art_w, art_h) = art_dimensions(lines);
    let centered = Rect {
        x: area.x + area.width.saturating_sub(art_w) / 2,
        y: area.y + area.height.saturating_sub(art_h) / 2,
        width: art_w.min(area.width),
        height: art_h.min(area.height),
    };

    let styled_lines: Vec<Line<'_>> = lines
        .iter()
        .map(|line| Line::from(Span::styled(line.as_ref(), Style::default().fg(color))))
        .collect();

    frame.render_widget(Paragraph::new(styled_lines), centered);
}

/// Resolves `$XDG_CONFIG_HOME/sysmo/art.txt` or `~/.config/sysmo/art.txt`.
fn art_config_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("sysmo").join("art.txt"));
    }

    std::env::var("HOME")
        .ok()
        .filter(|h| !h.is_empty())
        .map(|home| PathBuf::from(home).join(".config/sysmo/art.txt"))
}

/// Loads custom ASCII artwork from the user's config directory if present.
fn load_custom_art() -> Option<Vec<String>> {
    art_config_path().and_then(|path| load_custom_art_from_path(&path))
}

/// Reads and parses custom ASCII art from `path`, ignoring oversized or empty files.
fn load_custom_art_from_path(path: &Path) -> Option<Vec<String>> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_CUSTOM_ART_BYTES {
        return None;
    }

    let contents = fs::read_to_string(path).ok()?;
    parse_custom_art(&contents)
}

/// Extracts the user's configured `fastfetch` logo as plain text when `fastfetch` is installed.
fn detect_fastfetch_art() -> Option<Vec<String>> {
    let output = Command::new("fastfetch")
        .args([
            "-s",
            "break",
            "--pipe",
            "true",
            "--logo-padding-right",
            "0",
            "--logo-padding-left",
            "0",
        ])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let clean = strip_ansi(&String::from_utf8_lossy(&output.stdout));
    parse_custom_art(&clean)
}

/// Strips ANSI CSI escape sequences (`ESC [ ...`) from command output.
fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for seq_ch in chars.by_ref() {
                if ('@'..='~').contains(&seq_ch) {
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }

    out
}

/// Normalizes custom art lines while keeping leading alignment spaces and internal blank lines.
fn parse_custom_art(contents: &str) -> Option<Vec<String>> {
    let mut lines: Vec<String> = contents.lines().map(|l| l.trim_end().to_owned()).collect();

    while lines.first().is_some_and(|l| l.is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }

    (!lines.is_empty()).then_some(lines)
}

/// Cleans `sysinfo` OS strings like `"Linux (Arch Linux rolling)"` for display.
fn format_os(raw: &str) -> &str {
    if raw.is_empty() {
        return "—";
    }

    if let Some(inner) = raw
        .strip_prefix("Linux (")
        .and_then(|s| s.strip_suffix(')'))
    {
        return inner.strip_suffix(" rolling").unwrap_or(inner);
    }

    raw
}

/// Formats raw uptime seconds into compact days, hours, and minutes.
fn format_uptime(secs: u64) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let mins = (secs % 3_600) / 60;

    if days > 0 {
        format!("{days}d {hours}h {mins}m")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    }
}

/// Reads the current username from `$USER` or `$LOGNAME`.
fn detect_user() -> String {
    std::env::var("USER")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("LOGNAME").ok().filter(|s| !s.is_empty()))
        .unwrap_or_default()
}

/// Reads the active desktop or window manager from session environment variables.
fn detect_wm() -> String {
    let raw = std::env::var("XDG_CURRENT_DESKTOP")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            std::env::var("DESKTOP_SESSION")
                .ok()
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default();

    raw.split(':')
        .rev()
        .find(|part| !part.trim().is_empty())
        .map(|part| part.trim().to_owned())
        .unwrap_or_default()
}

/// Counts installed packages via fast package-database reads before falling back to `rpm`.
fn detect_packages() -> String {
    if let Ok(entries) = fs::read_dir("/var/lib/pacman/local") {
        let count = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|ft| ft.is_dir()))
            .count();
        if count > 0 {
            return format!("{count} (pacman)");
        }
    }

    if let Ok(contents) = fs::read_to_string("/var/lib/dpkg/status") {
        let count = count_dpkg_status(&contents);
        if count > 0 {
            return format!("{count} (dpkg)");
        }
    }

    if let Ok(contents) = fs::read_to_string("/lib/apk/db/installed") {
        let count = count_apk_installed(&contents);
        if count > 0 {
            return format!("{count} (apk)");
        }
    }

    if Path::new("/var/lib/rpm").exists()
        && let Ok(output) = Command::new("rpm").arg("-qa").output()
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let count = stdout.lines().filter(|l| !l.trim().is_empty()).count();
        if count > 0 {
            return format!("{count} (rpm)");
        }
    }

    "—".to_owned()
}

/// Counts installed packages in `/var/lib/dpkg/status`.
fn count_dpkg_status(contents: &str) -> usize {
    contents
        .lines()
        .filter(|line| *line == "Status: install ok installed")
        .count()
}

/// Counts installed packages in `/lib/apk/db/installed`.
fn count_apk_installed(contents: &str) -> usize {
    contents
        .lines()
        .filter(|line| line.starts_with("P:"))
        .count()
}

/// Detects the user's `$SHELL` name and version when supported.
fn detect_shell() -> String {
    let Ok(raw) = std::env::var("SHELL") else {
        return "—".to_owned();
    };
    let Some(name) = Path::new(&raw).file_name().and_then(|n| n.to_str()) else {
        return "—".to_owned();
    };
    if name.is_empty() {
        return "—".to_owned();
    }

    if matches!(name, "zsh" | "bash" | "fish" | "nu" | "elvish")
        && let Ok(output) = Command::new(&raw).arg("--version").output()
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        if let Some(ver) = parse_shell_version(name, &stdout) {
            return format!("{name} {ver}");
        }
    }

    name.to_owned()
}

/// Extracts a clean version number from a shell's `--version` output.
fn parse_shell_version(name: &str, stdout: &str) -> Option<String> {
    let line = stdout.lines().next()?.trim();
    if line.is_empty() {
        return None;
    }

    match name {
        "bash" => {
            let after = line.split_once("version ")?.1;
            let token = after.split_whitespace().next()?;
            let ver = token.split('(').next()?.trim();
            (!ver.is_empty()).then(|| ver.to_owned())
        }
        "fish" => {
            let after = line.split_once("version ")?.1;
            let token = after.split_whitespace().next()?;
            let ver = token.trim_end_matches(|c: char| !c.is_alphanumeric());
            (!ver.is_empty()).then(|| ver.to_owned())
        }
        _ => {
            let token = line
                .split_whitespace()
                .find(|t| t.chars().next().is_some_and(|c| c.is_ascii_digit()))?;
            let ver = token.trim_end_matches(|c: char| !c.is_alphanumeric());
            (!ver.is_empty()).then(|| ver.to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ratatui::layout::Rect;

    use super::{
        art_dimensions, count_apk_installed, count_dpkg_status, format_cpu_brand, format_os,
        format_uptime, load_custom_art_from_path, parse_custom_art, parse_shell_version,
        should_show_art, strip_ansi,
    };

    /// Verifies uptime formatting across minute, hour, and day boundaries.
    #[test]
    fn formats_uptime_ranges() {
        assert_eq!(format_uptime(0), "0m");
        assert_eq!(format_uptime(59), "0m");
        assert_eq!(format_uptime(60), "1m");
        assert_eq!(format_uptime(4_320), "1h 12m");
        assert_eq!(format_uptime(93_780), "1d 2h 3m");
    }

    /// Verifies OS string unwrapping and empty fallback.
    #[test]
    fn formats_os_names() {
        assert_eq!(format_os(""), "—");
        assert_eq!(format_os("Linux (Arch Linux rolling)"), "Arch Linux");
        assert_eq!(format_os("NixOS 24.05"), "NixOS 24.05");
    }

    /// Verifies version extraction for supported shells and fallback cases.
    #[test]
    fn parses_shell_versions() {
        assert_eq!(
            parse_shell_version("zsh", "zsh 5.9 (x86_64-pc-linux-gnu)"),
            Some("5.9".to_owned())
        );
        assert_eq!(
            parse_shell_version("bash", "GNU bash, version 5.2.37(1)-release"),
            Some("5.2.37".to_owned())
        );
        assert_eq!(
            parse_shell_version("fish", "fish, version 4.0.2"),
            Some("4.0.2".to_owned())
        );
        assert_eq!(parse_shell_version("sh", ""), None);
        assert_eq!(parse_shell_version("nu", "nushell"), None);
    }

    /// Verifies dpkg and apk installed-package line counters.
    #[test]
    fn counts_dpkg_and_apk_packages() {
        let dpkg = "\
Package: bash
Status: install ok installed

Package: oldpkg
Status: deinstall ok config-files

Package: zsh
Status: install ok installed
";
        assert_eq!(count_dpkg_status(dpkg), 2);

        let apk = "\
C:Q1abc
P:alpine-baselayout
V:3.6.5-r0

C:Q1def
P:busybox
V:1.36.1-r29
";
        assert_eq!(count_apk_installed(apk), 2);
    }

    /// Verifies artwork hides when the panel width or height is too small.
    #[test]
    fn hides_art_when_panel_too_narrow() {
        assert!(!should_show_art(Rect::new(0, 0, 30, 8), 14));
        assert!(!should_show_art(Rect::new(0, 0, 50, 4), 14));
        assert!(should_show_art(Rect::new(0, 0, 50, 8), 14));
    }

    /// Verifies custom art trimming preserves leading alignment and falls back when blank.
    #[test]
    fn parses_custom_art_and_falls_back_on_blank() {
        assert_eq!(parse_custom_art(""), None);
        assert_eq!(parse_custom_art("   \n\t\n  "), None);

        let raw = "\n   \n  /\\   \n\n /__\\  \n   \n";
        assert_eq!(
            parse_custom_art(raw),
            Some(vec!["  /\\".to_owned(), "".to_owned(), " /__\\".to_owned()])
        );
    }

    /// Verifies custom art loading from a file path and missing-path fallback.
    #[test]
    fn loads_custom_art_from_file() {
        let unique = format!("sysmo_custom_art_test_{}.txt", std::process::id());
        let path = std::env::temp_dir().join(unique);
        fs::write(&path, "\n  /\\\n /  \\\n\n").expect("write temp art file");

        let loaded = load_custom_art_from_path(&path);
        let _ = fs::remove_file(&path);

        assert_eq!(loaded, Some(vec!["  /\\".to_owned(), " /  \\".to_owned()]));
        assert_eq!(load_custom_art_from_path(&path), None);
    }

    /// Verifies art dimensions work for both static `&str` slices and owned `String` lines.
    #[test]
    fn art_dimensions_handles_borrowed_and_owned() {
        let static_art = ["  /\\", " /__\\"];
        let owned_art = vec!["  /\\".to_owned(), " /__\\".to_owned()];

        assert_eq!(art_dimensions(&static_art), (5, 2));
        assert_eq!(art_dimensions(&owned_art), (5, 2));
    }

    /// Verifies ANSI CSI escape sequences are stripped without altering ASCII art.
    #[test]
    fn strips_ansi_escape_sequences() {
        let raw = "\x1b[36m   /\\\x1b[0m\n\x1b[1;34m  /__\\\x1b[0m";
        assert_eq!(strip_ansi(raw), "   /\\\n  /__\\");
    }

    /// Verifies verbose CPU vendor suffixes and clock suffixes are stripped cleanly.
    #[test]
    fn formats_cpu_brand_cleanly() {
        assert_eq!(
            format_cpu_brand("AMD Ryzen 5 5500U with Radeon Graphics"),
            "AMD Ryzen 5 5500U"
        );
        assert_eq!(
            format_cpu_brand("12th Gen Intel(R) Core(TM) i7-12700H CPU @ 2.30GHz"),
            "12th Gen Intel Core i7-12700H"
        );
    }
}
