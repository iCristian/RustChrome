//! The language of the interface. The English text in the code is the key to its
//! translation in `spanish.rs`.
//!
//! `tr` takes only text that is part of the program, so nothing a page or the
//! user wrote can end up translated.

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Language {
    #[default]
    English,
    Spanish,
}

impl Language {
    /// The language of a tag such as `es-CL`, if there is a translation.
    fn of(tag: &str) -> Option<Self> {
        match tag.split(['-', '_']).next()? {
            "en" => Some(Self::English),
            "es" => Some(Self::Spanish),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Spanish => "es",
        }
    }
}

/// What the user chose in Settings.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub enum Choice {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "en")]
    English,
    #[serde(rename = "es")]
    Spanish,
}

impl Choice {
    pub fn code(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::English => "en",
            Self::Spanish => "es",
        }
    }

    pub fn from_code(code: &str) -> Self {
        match code {
            "en" => Self::English,
            "es" => Self::Spanish,
            _ => Self::System,
        }
    }

    /// `system` lists the Mac's languages, the preferred one first.
    pub fn language(self, system: &[String]) -> Language {
        match self {
            Self::English => Language::English,
            Self::Spanish => Language::Spanish,
            Self::System => system
                .iter()
                .find_map(|tag| Language::of(tag))
                .unwrap_or_default(),
        }
    }

    /// The order of languages to give macOS and web pages, or `None` to leave the
    /// Mac's. The user's own variant, such as `es-CL`, goes before the plain one.
    pub fn order(self, system: &[String]) -> Option<Vec<String>> {
        if self == Self::System {
            return None;
        }
        let chosen = self.language(system);
        let (mut first, rest): (Vec<_>, Vec<_>) = system
            .iter()
            .cloned()
            .partition(|tag| Language::of(tag) == Some(chosen));
        if first.is_empty() {
            first.push(chosen.code().to_owned());
        }
        first.extend(rest);
        Some(first)
    }
}

thread_local! {
    /// All of the interface lives on the main thread.
    static CURRENT: Cell<Language> = const { Cell::new(Language::English) };
}

pub fn current() -> Language {
    CURRENT.get()
}

pub fn set_current(language: Language) {
    CURRENT.set(language);
}

fn spanish(english: &str) -> Option<&'static str> {
    static TEXTS: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    TEXTS
        .get_or_init(|| crate::spanish::TEXTS.iter().copied().collect())
        .get(english)
        .copied()
}

/// A text of the interface in the current language.
pub fn tr(english: &'static str) -> &'static str {
    match current() {
        Language::English => english,
        Language::Spanish => spanish(english).unwrap_or_else(|| {
            eprintln!("RustChrome: no translation: {english}");
            english
        }),
    }
}

/// Put `values` where the pattern has `{}`, in order.
pub fn fill(pattern: &str, values: &[&dyn Display]) -> String {
    let mut pieces = pattern.split("{}");
    let mut result = pieces.next().unwrap_or_default().to_owned();
    for (piece, value) in pieces.zip(values) {
        result.push_str(&value.to_string());
        result.push_str(piece);
    }
    result
}

/// `format!` for the interface: translates the pattern, then fills in its `{}`.
macro_rules! say {
    ($pattern:literal, $($value:expr),+ $(,)?) => {
        $crate::language::fill($crate::language::tr($pattern), &[$(&$value),+])
    };
}
pub(crate) use say;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::path::Path;

    fn tags(tags: &[&str]) -> Vec<String> {
        tags.iter().map(|tag| (*tag).to_owned()).collect()
    }

    #[test]
    fn follows_the_first_language_it_knows() {
        let language = |list: &[&str]| Choice::System.language(&tags(list));
        assert_eq!(language(&["es-CL", "en-CL"]), Language::Spanish);
        assert_eq!(language(&["fr-FR", "es"]), Language::Spanish);
        assert_eq!(language(&["en-GB", "es"]), Language::English);
        assert_eq!(language(&["ja"]), Language::English);
        assert_eq!(language(&["est-EE"]), Language::English);
        assert_eq!(language(&[]), Language::English);
    }

    #[test]
    fn a_choice_moves_the_users_own_variant_to_the_front() {
        let system = tags(&["en-CL", "es-CL", "fr"]);
        assert_eq!(Choice::System.order(&system), None);
        assert_eq!(
            Choice::Spanish.order(&system).unwrap(),
            tags(&["es-CL", "en-CL", "fr"])
        );
        assert_eq!(
            Choice::Spanish.order(&tags(&["fr"])).unwrap(),
            tags(&["es", "fr"])
        );
    }

    #[test]
    fn values_are_inserted_as_they_are() {
        set_current(Language::Spanish);
        assert_eq!(say!("Close tab: {}", "Stop {}"), "Cerrar pestaña: Stop {}");
        set_current(Language::English);
        assert_eq!(fill("{} of {}", &[&1, &2]), "1 of 2");
    }

    /// The string literals of a source file, without its tests.
    fn literals(source: &str) -> Vec<(String, String)> {
        let source = source.split("#[cfg(test)]\nmod tests").next().unwrap();
        let mut found = Vec::new();
        let mut before = String::new();
        for line in source.lines().filter(|l| !l.trim().starts_with("//")) {
            before.push_str(line);
            before.push('\n');
        }
        let characters: Vec<char> = before.chars().collect();
        let mut at = 0;
        let mut code = String::new();
        while at < characters.len() {
            let here = characters[at];
            if here == '\'' && characters.get(at + 2) == Some(&'\'') {
                at += 3; // a character such as '"'
                continue;
            }
            if here != '"' {
                code.push(here);
                at += 1;
                continue;
            }
            at += 1;
            let mut value = String::new();
            while at < characters.len() && characters[at] != '"' {
                if characters[at] == '\\' {
                    at += 1;
                    if characters[at] == '\n' {
                        while characters[at].is_whitespace() {
                            at += 1;
                        }
                        continue;
                    }
                    value.push('\\');
                }
                value.push(characters[at]);
                at += 1;
            }
            at += 1;
            let context: String = code.split_whitespace().collect::<Vec<_>>().join("");
            found.push((context, value));
            code.clear();
        }
        found
    }

    fn sources() -> Vec<(String, String)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        [root.clone(), root.join("macos")]
            .iter()
            .flat_map(|folder| std::fs::read_dir(folder).unwrap())
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|kind| kind == "rs"))
            .map(|path| {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                (name, std::fs::read_to_string(&path).unwrap())
            })
            .filter(|(name, _)| !["language.rs", "spanish.rs", "ui_test.rs"].contains(&&**name))
            .collect()
    }

    #[test]
    fn every_text_has_a_translation_and_every_translation_a_use() {
        let known: HashSet<&str> = crate::spanish::TEXTS.iter().map(|(key, _)| *key).collect();
        assert_eq!(known.len(), crate::spanish::TEXTS.len(), "repeated texts");
        let mut used = HashSet::new();
        for (file, source) in sources() {
            for (context, literal) in literals(&source) {
                let shown = ["tr(", "say!(", "report_error("].iter().any(|call| {
                    context.strip_suffix(call).is_some_and(|rest| {
                        !rest.ends_with(|c: char| c.is_alphanumeric() || c == '_')
                    })
                });
                assert!(
                    !shown || known.contains(&*literal),
                    "{file}: no translation for {literal:?}"
                );
                used.insert(literal);
            }
        }
        let unused: Vec<_> = known.iter().filter(|key| !used.contains(**key)).collect();
        assert!(unused.is_empty(), "translations nobody uses: {unused:?}");
    }

    #[test]
    fn translations_keep_the_places_for_values() {
        for (english, spanish) in crate::spanish::TEXTS {
            assert_eq!(
                english.matches("{}").count(),
                spanish.matches("{}").count(),
                "{english}"
            );
            assert!(!spanish.trim().is_empty(), "{english}");
        }
    }
}
