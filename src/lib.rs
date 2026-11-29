pub mod cli;
pub mod ratatui_core;
pub mod sysinfo_core;
pub mod utils;
pub fn run() -> color_eyre::Result<()> {
    ratatui_core::ratatui_runner()?;
    Ok(())
}
