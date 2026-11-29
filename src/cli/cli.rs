use clap::Parser;
use color_eyre::Result;

use crate::cli::parser::Cli;

pub fn parse() -> Result<Cli> {
    Cli::parse();
    Ok(Cli::parse())
}
