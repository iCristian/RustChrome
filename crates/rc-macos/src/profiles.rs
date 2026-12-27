//! The list of profiles. Each profile keeps its data in a folder of its own and
//! runs in a process of its own; `macos/profiles.rs` does the rest.
//!
//! The first profile is the data folder itself, so data from before profiles
//! existed stays where it is.

use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};

use fs2::FileExt;
use serde::{Deserialize, Serialize};

pub const FIRST: &str = "default";
const LONGEST_NAME: usize = 60;

/// Names and sRGB values of the avatars' colours.
pub const COLOURS: [(&str, [f64; 3]); 8] = [
    ("Blue", [0.13, 0.42, 0.82]),
    ("Purple", [0.47, 0.32, 0.76]),
    ("Pink", [0.76, 0.24, 0.50]),
    ("Red", [0.76, 0.24, 0.20]),
    ("Orange", [0.72, 0.38, 0.06]),
    ("Green", [0.20, 0.50, 0.24]),
    ("Teal", [0.05, 0.48, 0.52]),
    ("Grey", [0.38, 0.42, 0.46]),
];

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub colour: usize,
}

impl Profile {
    /// The letter on the avatar.
    pub fn initial(&self) -> String {
        let first = self.name.chars().find(|c| c.is_alphanumeric());
        first.map_or_else(|| "?".into(), |c| c.to_uppercase().to_string())
    }

    pub fn rgb(&self) -> [f64; 3] {
        COLOURS[self.colour % COLOURS.len()].1
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Registry {
    pub profiles: Vec<Profile>,
    /// Ask who is using the browser when it starts, if there is a choice.
    pub ask_at_startup: bool,
    /// The profile used last.
    pub last: String,
}

impl Default for Registry {
    fn default() -> Self {
        Self {
            profiles: vec![Profile {
                id: FIRST.into(),
                name: "Personal".into(),
                colour: 0,
            }],
            ask_at_startup: true,
            last: FIRST.into(),
        }
    }
}

impl Registry {
    pub fn get(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }
}

/// Ids become folder names, so a damaged file must not point anywhere else.
pub fn valid_id(id: &str) -> bool {
    id == FIRST || (id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
}

pub fn clean_name(name: &str) -> Option<String> {
    let name: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(LONGEST_NAME)
        .collect();
    (!name.is_empty()).then_some(name)
}

fn file(root: &Path) -> PathBuf {
    root.join("macos-profiles.json")
}

pub fn load(root: &Path) -> io::Result<Registry> {
    let mut registry: Registry = match std::fs::read_to_string(file(root)) {
        Ok(text) => serde_json::from_str(&text)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Registry::default()),
        Err(error) => return Err(error),
    };
    registry.profiles.retain(|profile| valid_id(&profile.id));
    if registry.get(FIRST).is_none() {
        let first = Registry::default().profiles.remove(0);
        registry.profiles.insert(0, first);
    }
    Ok(registry)
}

/// Change the list. Every profile's process may do so, hence the lock.
pub fn update(root: &Path, change: impl FnOnce(&mut Registry)) -> io::Result<Registry> {
    let lock = File::create(root.join("macos-profiles.lock"))?;
    lock.lock_exclusive()?;
    let mut registry = load(root)?;
    change(&mut registry);
    let temporary = root.join("macos-profiles.tmp");
    std::fs::write(&temporary, serde_json::to_string_pretty(&registry)?)?;
    std::fs::rename(&temporary, file(root))?;
    Ok(registry)
}

/// Where a profile keeps its data. `id` must be valid.
pub fn folder(root: &Path, id: &str) -> PathBuf {
    assert!(valid_id(id), "invalid profile id");
    if id == FIRST {
        root.to_owned()
    } else {
        root.join("profiles").join(id)
    }
}

/// Held while a profile is open.
pub struct Claim(#[allow(dead_code)] File);

/// Two processes must not share a profile. Answers with the claim, or with the
/// process that already has the profile open.
pub fn claim(folder: &Path) -> io::Result<Result<Claim, i32>> {
    std::fs::create_dir_all(folder)?;
    let mut file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(folder.join("macos-running.lock"))?;
    match FileExt::try_lock_exclusive(&file) {
        Ok(()) => {
            file.set_len(0)?;
            write!(file, "{}", std::process::id())?;
            Ok(Ok(Claim(file)))
        }
        Err(error) if error.kind() == fs2::lock_contended_error().kind() => {
            let mut text = String::new();
            file.rewind()?;
            file.read_to_string(&mut text)?;
            Ok(Err(text.trim().parse().unwrap_or(0)))
        }
        Err(error) => Err(error),
    }
}

#[derive(Debug, PartialEq)]
pub enum Start {
    Ask,
    Open(String),
    Guest,
}

/// What to do at startup. `direct` means that a page was asked for by name.
pub fn start(arguments: &[String], registry: &Registry, direct: bool) -> Result<Start, String> {
    if arguments.iter().any(|argument| argument == "--guest") {
        return Ok(Start::Guest);
    }
    if let Some(at) = arguments.iter().position(|a| a == "--profile") {
        let id = arguments.get(at + 1).map_or("", String::as_str);
        return match registry.get(id) {
            Some(profile) => Ok(Start::Open(profile.id.clone())),
            None => Err(format!("there is no profile {id:?}")),
        };
    }
    if registry.ask_at_startup && registry.profiles.len() > 1 && !direct {
        return Ok(Start::Ask);
    }
    let last = registry.get(&registry.last);
    Ok(Start::Open(last.map_or(FIRST, |last| &last.id).to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0F0E0D0C-0B0A-0908-0706-050403020100";

    fn two() -> Registry {
        let mut registry = Registry::default();
        registry.profiles.push(Profile {
            id: ID.into(),
            name: "Work".into(),
            colour: 9,
        });
        registry
    }

    #[test]
    fn existing_data_becomes_the_first_profile() {
        let dir = tempfile::tempdir().unwrap();
        let registry = load(dir.path()).unwrap();
        assert_eq!(registry.profiles.len(), 1);
        assert_eq!(folder(dir.path(), &registry.profiles[0].id), dir.path());
    }

    #[test]
    fn ids_cannot_leave_the_data_folder() {
        for id in [
            "",
            "..",
            "../../../etc",
            "a/b",
            "0F0E0D0C-0B0A-0908-0706-05040302010/",
        ] {
            assert!(!valid_id(id), "{id}");
        }
        let dir = tempfile::tempdir().unwrap();
        let text = r#"{"profiles":[{"id":"../x","name":"Bad"}]}"#;
        std::fs::write(file(dir.path()), text).unwrap();
        let registry = load(dir.path()).unwrap();
        assert_eq!(registry.profiles.len(), 1);
        assert_eq!(registry.profiles[0].id, FIRST);
    }

    #[test]
    fn never_overwrites_a_damaged_list() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(file(dir.path()), "{oops").unwrap();
        assert!(update(dir.path(), |r| r.ask_at_startup = false).is_err());
        assert_eq!(std::fs::read_to_string(file(dir.path())).unwrap(), "{oops");
    }

    #[test]
    fn a_profile_opens_only_once() {
        let dir = tempfile::tempdir().unwrap();
        let folder = folder(dir.path(), ID);
        let first = claim(&folder).unwrap();
        assert!(first.is_ok());
        assert_eq!(
            claim(&folder).unwrap().err(),
            Some(std::process::id() as i32)
        );
        drop(first);
        assert!(claim(&folder).unwrap().is_ok());
    }

    #[test]
    fn startup_asks_only_when_there_is_a_choice() {
        let none: [String; 0] = [];
        let one = Registry::default();
        assert_eq!(start(&none, &one, false), Ok(Start::Open(FIRST.into())));
        let mut two = two();
        assert_eq!(start(&none, &two, false), Ok(Start::Ask));
        two.last = ID.into();
        assert_eq!(start(&none, &two, true), Ok(Start::Open(ID.into())));
        two.last = "gone".into();
        two.ask_at_startup = false;
        assert_eq!(start(&none, &two, false), Ok(Start::Open(FIRST.into())));
    }

    #[test]
    fn arguments_choose_a_known_profile() {
        let arguments = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let two = two();
        let open = start(&arguments(&["--profile", ID]), &two, false);
        assert_eq!(open, Ok(Start::Open(ID.into())));
        assert_eq!(
            start(&arguments(&["--guest"]), &two, false),
            Ok(Start::Guest)
        );
        assert!(start(&arguments(&["--profile", "x"]), &two, false).is_err());
        assert!(start(&arguments(&["--profile"]), &two, false).is_err());
    }

    #[test]
    fn names_and_initials() {
        assert_eq!(clean_name("  Work\n "), Some("Work".into()));
        assert_eq!(clean_name(" \t"), None);
        assert_eq!(clean_name(&"x".repeat(99)).unwrap().len(), LONGEST_NAME);
        let profile = |name: &str| Profile {
            id: FIRST.into(),
            name: name.into(),
            colour: 0,
        };
        assert_eq!(profile("ñandú").initial(), "Ñ");
        assert_eq!(profile("(…)").initial(), "?");
    }
}
