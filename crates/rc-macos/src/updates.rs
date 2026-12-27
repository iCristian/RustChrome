//! Which release to offer, and when to look. No network and no windows here;
//! those are in `macos/updates.rs`.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The GitHub repository whose releases are offered. Its maintainer holds the
/// private half of `PUBLIC_KEY`; whoever changes one must change the other.
pub const REPOSITORY: &str = "iCristian/RustChrome";

/// Every package must be signed with this key (ECDSA, P-256), so that a stolen
/// GitHub account is not enough to put a program on the user's Mac.
pub const PUBLIC_KEY: &str = "04032bd73bc1a151a807950073beecf3aaed1e6677911abc71f29194356135f5d02a19d0414bdc52d9cd3e59d454f47015f75380599d6a74cb41b3e4f39d191e1e";

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// Packages are a few megabytes. Anything near this is not one of ours.
pub const LARGEST: u64 = 100_000_000;
const DAY: u64 = 24 * 60 * 60;

/// `1.2.3` or `v1.2.3`. Anything else, such as a test version, is not offered.
pub fn version(text: &str) -> Option<[u64; 3]> {
    let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
    let mut next = || {
        let part = parts.next()?;
        let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| part.parse().ok()).flatten()
    };
    let version = [next()?, next()?, next()?];
    parts.next().is_none().then_some(version)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    pub package: String,
    pub signature: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
}

/// The newest release above `current` with a signed package for this Mac.
/// `releases` is GitHub's answer; `prefix` is where its downloads must be.
pub fn newest(
    releases: &[u8],
    current: &str,
    architecture: &str,
    prefix: &str,
) -> Result<Option<Update>, serde_json::Error> {
    let releases: Vec<Release> = serde_json::from_slice(releases)?;
    let current = version(current);
    let find = |release: &Release, name: &str| {
        let asset = release.assets.iter().find(|asset| asset.name == name)?;
        let usable = asset.size <= LARGEST && asset.browser_download_url.starts_with(prefix);
        usable.then(|| asset.browser_download_url.clone())
    };
    Ok(releases
        .iter()
        .filter(|release| !release.draft && !release.prerelease)
        .filter_map(|release| {
            let number = version(&release.tag_name)?;
            let [major, minor, patch] = number;
            let name = format!("{major}.{minor}.{patch}");
            [architecture, "universal"].iter().find_map(|kind| {
                let package = format!("RustChrome-{name}-macos-{kind}.zip");
                let update = Update {
                    version: name.clone(),
                    signature: find(release, &format!("{package}.sig"))?,
                    package: find(release, &package)?,
                };
                Some((number, update))
            })
        })
        .filter(|(number, _)| Some(*number) > current)
        .max_by_key(|(number, _)| *number)
        .map(|(_, update)| update))
}

/// Shared by every profile, so that ten open profiles do not ask ten times.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Memory {
    /// The last time anybody looked, in seconds since 1970.
    pub checked: u64,
    /// A version the user does not want to hear about again.
    pub skipped: String,
}

impl Memory {
    /// A clock that was set back must not stop the checks for years.
    pub fn due(&self, now: u64) -> bool {
        self.checked > now || now - self.checked >= DAY
    }
}

/// Losing this file only means one extra check, so a damaged one is ignored.
pub fn load(root: &Path) -> Memory {
    std::fs::read(root.join("macos-updates.json"))
        .ok()
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default()
}

pub fn save(root: &Path, memory: &Memory) -> io::Result<()> {
    let temporary = root.join(format!("macos-updates.{}.tmp", std::process::id()));
    std::fs::write(&temporary, serde_json::to_string_pretty(memory)?)?;
    std::fs::rename(&temporary, root.join("macos-updates.json"))
}

pub fn bytes(hexadecimal: &str) -> Option<Vec<u8>> {
    let digits = hexadecimal.as_bytes();
    let digit = |b: u8| (b as char).to_digit(16);
    digits
        .len()
        .is_multiple_of(2)
        .then(|| {
            digits
                .chunks(2)
                .map(|pair| Some((digit(pair[0])? * 16 + digit(pair[1])?) as u8))
                .collect()
        })
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const PREFIX: &str = "https://github.com/a/b/releases/download/";

    fn release(tag: &str, kinds: &[&str]) -> Value {
        let name = tag.trim_start_matches('v');
        let assets: Vec<_> = kinds
            .iter()
            .map(|kind| {
                let file = format!("RustChrome-{name}-macos-{kind}");
                json!({"name": file, "size": 5, "browser_download_url": format!("{PREFIX}{tag}/{file}")})
            })
            .collect();
        json!({"tag_name": tag, "assets": assets})
    }

    fn offered(releases: Value, current: &str) -> Option<String> {
        newest(releases.to_string().as_bytes(), current, "arm64", PREFIX)
            .unwrap()
            .map(|update| update.version)
    }

    #[test]
    fn versions_are_three_plain_numbers() {
        assert_eq!(version("v0.10.2"), Some([0, 10, 2]));
        for bad in ["1.2", "1.2.3.4", "1.2.3-beta", "1.+2.3", "", "v", "1..3"] {
            assert_eq!(version(bad), None, "{bad}");
        }
    }

    #[test]
    fn offers_the_highest_newer_version() {
        let both = &["arm64.zip", "arm64.zip.sig"][..];
        let list = json!([
            release("v0.9.0", both),
            release("v0.10.0", both),
            release("v0.3.0", both)
        ]);
        assert_eq!(offered(list.clone(), "0.3.0").as_deref(), Some("0.10.0"));
        assert_eq!(offered(list, "0.10.0"), None);
        assert_eq!(offered(json!([]), "0.3.0"), None);
    }

    #[test]
    fn skips_releases_without_a_signed_package_for_this_mac() {
        for kinds in [
            &[][..],
            &["arm64.zip"],
            &["x86_64.zip", "x86_64.zip.sig"],
            &["arm64.dmg", "arm64.zip.sig"],
        ] {
            assert_eq!(offered(json!([release("v9.0.0", kinds)]), "0.3.0"), None);
        }
        let universal = release("v9.0.0", &["universal.zip", "universal.zip.sig"]);
        assert_eq!(
            offered(json!([universal]), "0.3.0").as_deref(),
            Some("9.0.0")
        );
    }

    #[test]
    fn skips_drafts_test_versions_other_places_and_huge_files() {
        let good = release("v9.0.0", &["arm64.zip", "arm64.zip.sig"]);
        for (pointer, value) in [
            ("/draft", json!(true)),
            ("/prerelease", json!(true)),
            (
                "/assets/0/browser_download_url",
                json!("https://example.com/x.zip"),
            ),
            ("/assets/0/size", json!(LARGEST + 1)),
        ] {
            let mut bad = good.clone();
            bad["draft"] = json!(false);
            bad["prerelease"] = json!(false);
            *bad.pointer_mut(pointer).unwrap() = value;
            assert_eq!(offered(json!([bad]), "0.3.0"), None, "{pointer}");
        }
    }

    #[test]
    fn looks_once_a_day() {
        let memory = Memory {
            checked: 1_000_000,
            ..Default::default()
        };
        assert!(!memory.due(1_000_000 + DAY - 1));
        assert!(memory.due(1_000_000 + DAY));
        assert!(memory.due(5), "the clock was set back");
    }

    #[test]
    fn remembers_and_survives_a_damaged_file() {
        let dir = tempfile::tempdir().unwrap();
        let memory = Memory {
            checked: 7,
            skipped: "1.0.0".into(),
        };
        save(dir.path(), &memory).unwrap();
        assert_eq!(load(dir.path()), memory);
        std::fs::write(dir.path().join("macos-updates.json"), "{oops").unwrap();
        assert_eq!(load(dir.path()), Memory::default());
    }

    #[test]
    fn the_public_key_is_a_point_on_p256() {
        let key = bytes(PUBLIC_KEY).unwrap();
        assert_eq!((key.len(), key[0]), (65, 4));
        assert_eq!(bytes("0g"), None);
        assert_eq!(bytes("012"), None);
    }
}
