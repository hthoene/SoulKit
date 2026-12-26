//! The library's own texts, and those an admin has changed.
//!
//! Own texts have keys below `common.` and come in English. A plugin registers them under its
//! name, so they stand among its others and can be changed like them.
//!
//! ```
//! assert_eq!(soulkit::texts::own("common.not-number"), Some("Not a number."));
//! ```

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use crate::files::Problem;
#[cfg(all(feature = "commands", any(test, feature = "testing")))]
use crate::language::Form;
use crate::message::Message;

/// The area of the texts a page of a panel says of itself. Nobody writes these keys: they are made
/// of the English words in the code, see `docs/translating.md`.
pub const PAGES: &str = "pages";

type Texts = BTreeMap<String, String>;

/// The library's own texts in one language, read when somebody needs them.
struct Own {
    language: &'static str,
    json: &'static str,
    texts: OnceLock<Texts>,
}

/// One line for each file in `lang`, English first.
static OWN: [Own; 2] = [
    Own::new("en_us", include_str!("../lang/en_us.json")),
    Own::new("de", include_str!("../lang/de.json")),
];

impl Own {
    const fn new(language: &'static str, json: &'static str) -> Self {
        Self {
            language,
            json,
            texts: OnceLock::new(),
        }
    }

    fn texts(&self) -> &Texts {
        // The file is part of the build, and a test reads it.
        self.texts
            .get_or_init(|| serde_json::from_str(self.json).unwrap_or_default())
    }
}

/// All of the library's own texts, by their keys without a plugin's name.
pub fn all_own() -> &'static BTreeMap<String, String> {
    OWN[0].texts()
}

/// The library's own texts in another language, named as its file is, `de`. `None` if nobody has
/// translated them.
pub fn all_own_in(language: &str) -> Option<&'static BTreeMap<String, String>> {
    let own = OWN.iter().find(|own| own.language == language);
    own.map(Own::texts)
}

/// One of the library's own texts, by its key without a plugin's name.
pub fn own(key: &str) -> Option<&'static str> {
    all_own().get(key).map(String::as_str)
}

/// Whether the library has a text with this key, in forms or not.
#[cfg(all(feature = "commands", any(test, feature = "testing")))]
pub(crate) fn is_own(key: &str) -> bool {
    own(key).is_some() || own(&format!("{key}{}", Form::Other.suffix())).is_some()
}

/// The changed texts by language.
pub type Overrides = BTreeMap<String, BTreeMap<String, String>>;

/// The problem of a text nothing asks for.
pub fn unknown(locale: &str, key: &str) -> Problem {
    Problem {
        key: key.to_owned(),
        ..Problem::of(
            format!("lang/{locale}.json"),
            Message::new("common.config.unknown-text"),
        )
    }
}

/// Reads `<locale>.json` for each language from a folder, in the format of the language files. A
/// faulty file is left out; no folder means no changes. Touches files.
pub fn load(folder: &Path) -> (Overrides, Vec<Problem>) {
    let (mut found, mut problems) = (Overrides::new(), Vec::new());
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                problems.push(Problem::failed(folder.display().to_string(), &error));
            }
            return (found, problems);
        }
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let Some(locale) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let file = format!("lang/{locale}.json");
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                problems.push(Problem::failed(file, &error));
                continue;
            }
        };
        match serde_json::from_str(&text) {
            Ok(texts) => {
                found.insert(locale.to_lowercase(), texts);
            }
            Err(error) => {
                let what = Message::new("common.config.syntax").arg(error.to_string());
                problems.push(Problem {
                    line: Some(error.line()),
                    ..Problem::of(file, what)
                });
            }
        }
    }
    (found, problems)
}

/// Texts in the format of the language files.
pub fn json(texts: &BTreeMap<String, String>) -> String {
    let texts = texts
        .iter()
        .map(|(key, text)| (key.clone(), text.as_str().into()));
    serde_json::Value::Object(texts.collect()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_language_of_the_library_is_complete_and_known() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("lang");
        crate::testing::check_languages(&folder);
        let files = fs::read_dir(folder).unwrap().count();
        assert_eq!(files, OWN.len());
        assert!(OWN.iter().all(|own| !own.texts().is_empty()));
    }

    #[test]
    fn own_texts_are_there_and_below_common() {
        assert_eq!(all_own_in("en_us"), Some(all_own()));
        assert!(!all_own().is_empty());
        assert!(all_own().keys().all(|key| key.starts_with("common.")));
        assert_eq!(own("common.no-such-text"), None);
    }

    #[cfg(all(feature = "commands", feature = "config"))]
    #[test]
    fn the_library_uses_all_of_its_texts_and_no_other() {
        let areas = std::collections::BTreeSet::from(["common"]);
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut used = std::collections::BTreeSet::new();
        for source in [
            "soulkit/src",
            "soulkit-api/src",
            "soulkit-server/src",
            "soulkit-protect-server/src",
        ] {
            let source = crates.join(source);
            if source.exists() {
                used.append(&mut crate::testing::keys_in_code(&source, &areas));
            }
        }
        let texts = all_own().keys();
        let texts = texts.map(|key| Form::split(key).map_or(&**key, |(key, _)| key).to_owned());
        let texts = texts.collect();
        assert_eq!(used, texts);
    }

    #[test]
    fn texts_are_read_as_they_are_written() {
        let folder = crate::testing::folder("overrides");
        assert_eq!(load(&folder.join("lang")), (Overrides::new(), vec![]));
        let texts = BTreeMap::from([("a.b".to_owned(), "\"%s\" é".to_owned())]);
        fs::write(folder.join("fr_FR.json"), json(&texts)).unwrap();
        fs::write(folder.join("de.json"), "[").unwrap();
        fs::write(folder.join("notes.txt"), "[").unwrap();
        let (found, problems) = load(&folder);
        assert_eq!(found, Overrides::from([("fr_fr".to_owned(), texts)]));
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].file, "lang/de.json");
    }
}
