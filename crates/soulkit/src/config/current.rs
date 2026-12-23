//! The settings in force.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};

use super::Section;
use crate::files::{self, Problem};
use crate::message::{Message, Tone};

/// The settings of a file that are in force.
///
/// ```
/// # let folder = soulkit::testing::folder("current-example");
/// use soulkit::config::{Current, Switch};
///
/// soulkit::settings! {
///     /// Settings of the zoo.
///     struct Zoo {
///         /// Whether it is open.
///         open: bool = true => Switch,
///     }
/// }
///
/// // Writes the file, since there is none.
/// let (settings, problems) = Current::<Zoo>::open(folder.join("config.toml"));
/// assert!(settings.get().open && problems.is_empty());
///
/// std::fs::write(folder.join("config.toml"), "open = 5")?;
/// assert_eq!(settings.reload().len(), 1);
/// assert!(settings.get().open);
/// # Ok::<(), std::io::Error>(())
/// ```
#[derive(Debug)]
pub struct Current<S> {
    path: PathBuf,
    now: RwLock<Arc<S>>,
}

impl<S: Section> Current<S> {
    /// Reads a file; writes it first if there is none. Wrong values keep their defaults. Touches
    /// files.
    pub fn open(path: PathBuf) -> (Self, Vec<Problem>) {
        let mut current = Self {
            path,
            now: RwLock::default(),
        };
        let (settings, problems) = current.load();
        current.now = RwLock::new(Arc::new(settings));
        (current, problems)
    }

    /// The settings as they are now, for once per command. Whoever keeps them does not see later
    /// changes.
    pub fn get(&self) -> Arc<S> {
        Arc::clone(&self.now.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Reads the file again. If anything is wrong, the old settings stay as a whole. Touches
    /// files.
    pub fn reload(&self) -> Vec<Problem> {
        let (settings, problems) = self.load();
        if problems.is_empty() {
            *self.now.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(settings);
        }
        problems
    }

    fn load(&self) -> (S, Vec<Problem>) {
        let name = self.path.file_name().unwrap_or_default();
        let file = name.to_string_lossy();
        let failed = |error| (S::default(), vec![Problem::failed(file.as_ref(), &error)]);
        match fs::read_to_string(&self.path) {
            Ok(text) => S::parse(&file, &text),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                let written = files::write(&self.path, S::default().text().as_bytes());
                written.map_or_else(failed, |()| (S::default(), Vec::new()))
            }
            Err(error) => failed(error),
        }
    }
}

/// The answer of a command that has read settings and texts again: what was wrong with them.
pub fn reloaded(settings: &[Problem], texts: &[Problem]) -> Vec<Message> {
    let first = match (settings, texts) {
        ([], []) => Message::new("common.reload.done"),
        ([], _) => Message::new("common.reload.texts").tone(Tone::Error),
        _ => Message::new("common.reload.kept").tone(Tone::Error),
    };
    let problems = settings.iter().chain(texts).map(Problem::message);
    std::iter::once(first).chain(problems).collect()
}

#[cfg(test)]
mod tests {
    use super::super::Whole;
    use super::*;
    use crate::settings;
    use crate::testing::folder;

    settings! {
        /// Settings.
        struct Settings {
            /// A number.
            number: u8 = 1 => Whole(0, 9),
        }
    }

    #[test]
    fn a_missing_file_is_written_and_a_wrong_one_changes_nothing() {
        let path = folder("current").join("new/config.toml");
        let (current, problems) = Current::<Settings>::open(path.clone());
        assert_eq!((current.get().number, problems), (1, vec![]));
        assert_eq!(fs::read_to_string(&path).unwrap(), current.get().text());

        fs::write(&path, "number = 5").unwrap();
        assert_eq!((current.reload(), current.get().number), (vec![], 5));
        fs::write(&path, "number = 6\nmore = 7").unwrap();
        let problems = current.reload();
        assert_eq!((problems.len(), current.get().number), (1, 5));
        let lines: Vec<_> = reloaded(&problems, &[])
            .iter()
            .map(|line| line.render(&|_| None))
            .collect();
        assert_eq!(
            lines,
            [
                "common.reload.kept",
                "config.toml:2: more: common.config.unknown-key"
            ]
        );

        // At the start the right values of such a file count.
        let (current, problems) = Current::<Settings>::open(path);
        assert_eq!((current.get().number, problems.len()), (6, 1));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_a_problem() {
        let (current, problems) = Current::<Settings>::open(folder("current-folder"));
        assert_eq!((current.get().number, problems.len()), (1, 1));
        assert_eq!(problems[0].line, None);
    }
}
