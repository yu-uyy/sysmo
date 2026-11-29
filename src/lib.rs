pub mod cli;
pub mod ratatui_core;
pub mod sysinfo_core;
pub mod utils;
pub fn run() -> color_eyre::Result<()> {
    let cli = cli::cli::parse()?;
    dbg!(&cli);
    // Fail with a normal error message before the terminal is taken over.
    let collector = sysinfo_core::collector::Collector::new()?;
    ratatui_core::ratatui_runner(collector, cli)?;
    Ok(())
}
