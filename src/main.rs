fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    sysmo::run()?;
    Ok(())
}
