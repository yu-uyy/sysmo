use clap::Parser;

use crate::utils::theme::ThemeName;

use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "Sysmo - System Monitor")]
#[command(version = "1.0")]
#[command(about = "A TUI based system monitor by `xxyu.rioxx`", long_about = None)]
#[command(propagate_version = true)]
pub struct Cli {
    /// Refresh interval in milliseconds (200-1000).
    #[arg(short, long, default_value_t = 1000, value_parser = clap::value_parser!(u64).range(200..=10_000))]
    pub refresh: u64,

    /// Skip the start-up animation.
    #[arg(long)]
    pub no_splash: bool,

    /// Built-in color preset that ignores colors.toml when set.
    #[arg(long, value_enum)]
    pub theme: Option<ThemeName>,

    /// Path to a custom colors.toml file
    #[arg(long, value_name = "PATH")]
    pub theme_file: Option<PathBuf>,
}
