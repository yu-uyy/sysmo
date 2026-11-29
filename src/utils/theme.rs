use clap::ValueEnum;

pub struct ThemeConfig {}

#[derive(Clone, ValueEnum)]
pub enum ThemeName {
    Dark,
    Light,
}
