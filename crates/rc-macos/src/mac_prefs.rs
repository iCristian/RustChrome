//! Settings that only the macOS shell has. Settings shared with the other shells
//! stay in rc-core's `prefs.json`, which drops keys it does not know.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::language::Choice;

pub const DEFAULT_HOME: &str = "https://www.google.com/";

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// Which tabs run the shared anti-fingerprinting script. It reports UTC and
/// English to every page, which shifts the times in calendars and mail, so
/// normal tabs only use it when asked.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Fingerprint {
    Off,
    #[default]
    Private,
    All,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct MacPrefs {
    pub language: Choice,
    pub appearance: Appearance,
    pub home: String,
    pub show_resources: bool,
    pub fingerprint: Fingerprint,
    pub https_first: bool,
    pub block_third_party_cookies: bool,
    pub clear_on_quit: bool,
    pub offer_passwords: bool,
    pub check_updates: bool,
    /// Origins where the user chose "Never".
    pub never_save: Vec<String>,
}

impl Default for MacPrefs {
    fn default() -> Self {
        Self {
            language: Choice::System,
            appearance: Appearance::System,
            home: DEFAULT_HOME.into(),
            show_resources: false,
            fingerprint: Fingerprint::Private,
            https_first: true,
            block_third_party_cookies: true,
            clear_on_quit: false,
            offer_passwords: true,
            check_updates: true,
            never_save: Vec::new(),
        }
    }
}

pub fn path() -> PathBuf {
    rc_core::data_dir().join("macos-settings.json")
}

fn read(path: &Path) -> io::Result<MacPrefs> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(serde_json::from_str(&text)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(MacPrefs::default()),
        Err(error) => Err(error),
    }
}

/// A damaged file must not stop the browser, so it counts as the defaults here.
/// `update` refuses to overwrite it.
pub fn load() -> MacPrefs {
    read(&path()).unwrap_or_else(|error| {
        eprintln!("RustChrome: could not read macos-settings.json: {error}");
        MacPrefs::default()
    })
}

/// The language of a profile that is not the open one.
pub fn language_in(folder: &Path) -> Choice {
    read(&folder.join("macos-settings.json")).map_or(Choice::System, |prefs| prefs.language)
}

pub fn update(change: impl FnOnce(&mut MacPrefs)) -> io::Result<MacPrefs> {
    update_at(&path(), change)
}

fn update_at(path: &Path, change: impl FnOnce(&mut MacPrefs)) -> io::Result<MacPrefs> {
    let mut prefs = read(path)?;
    change(&mut prefs);
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, serde_json::to_string_pretty(&prefs)?)?;
    std::fs::rename(&temporary, path)?;
    Ok(prefs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_one_change_and_keeps_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.json");
        update_at(&path, |p| p.show_resources = true).unwrap();
        update_at(&path, |p| p.fingerprint = Fingerprint::All).unwrap();
        let prefs = read(&path).unwrap();
        assert!(prefs.show_resources && prefs.fingerprint == Fingerprint::All);
        assert!(prefs.https_first && prefs.block_third_party_cookies);
    }

    #[test]
    fn older_files_get_defaults_for_new_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.json");
        std::fs::write(&path, r#"{"clear_on_quit":true}"#).unwrap();
        let prefs = read(&path).unwrap();
        assert!(prefs.clear_on_quit && prefs.home == DEFAULT_HOME);
    }

    #[test]
    fn never_overwrites_a_damaged_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.json");
        std::fs::write(&path, "{oops").unwrap();
        assert!(update_at(&path, |p| p.clear_on_quit = true).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{oops");
    }
}
