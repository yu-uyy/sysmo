pub mod ratatui_core;
fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    ratatui_core::ratatui_runner()?;
    Ok(())
}
