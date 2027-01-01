//! User settings shared by the GUI and worker processes.
//!
//! `~/.config/cocoa-way/settings.toml` is optional; environment variables take
//! precedence so scripted launches keep working.

use std::path::PathBuf;

#[derive(Debug, Default, serde::Deserialize)]
struct Settings {
    presentation: Option<String>,
}

fn path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|value| !value.is_empty())?;
    Some(PathBuf::from(home).join(".config/cocoa-way/settings.toml"))
}

pub fn presentation() -> Option<String> {
    let text = std::fs::read_to_string(path()?).ok()?;
    let settings: Settings = toml::from_str(&text).ok()?;
    settings
        .presentation
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}
