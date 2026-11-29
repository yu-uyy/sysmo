use clap::Parser;

use crate::utils::theme::ThemeName;

#[derive(Parser, Debug)]
#[command(name = "Sysmo - System Monitor")]
#[command(version = "1.0")]
#[command(about = "A TUI based system monitor by `xxyu.rioxx`", long_about = None)]
#[command(propagate_version = true)]
pub struct Cli {
    /// Refresh interval in milliseconds (200-1000).
    #[arg(short, long, default_value_t = 1000, value_parser = clap::value_parser!(u64).range(200..=10_000))]
    pub refresh: u64,

    /// Color theme.
    #[arg(short, long, value_enum, default_value_t = ThemeName::Dark)]
    pub theme: ThemeName,

    /// Skip the start-up animation.
    #[arg(long)]
    pub no_splash: bool,
}
