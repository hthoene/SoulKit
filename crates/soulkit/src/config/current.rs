//! The settings in force.

use std::fs;
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use super::Section;
use super::missing::{Missing, changed, missing};
use super::renewed::{Renewal, renew};
use super::section::VERSION_KEY;
use crate::files::{self, NewFile, Problem};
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
    /// Held while the file is read or changed, so that no change is lost.
    file: Mutex<()>,
}

impl<S: Section> Current<S> {
    /// Reads a file as [`load`] does: writes it if there is none, and adds the settings that came
    /// with a later version of the plugin. Wrong values keep their defaults. Touches files.
    pub fn open(path: PathBuf) -> (Self, Vec<Problem>) {
        let mut current = Self {
            path,
            now: RwLock::default(),
            file: Mutex::default(),
        };
        let (settings, problems) = load(&current.path, &current.name());
        current.now = RwLock::new(Arc::new(settings));
        (current, problems)
    }

    /// The settings as they are now, for once per command. Whoever keeps them does not see later
    /// changes.
    pub fn get(&self) -> Arc<S> {
        Arc::clone(&self.now.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Reads the file again. If anything is wrong, the old settings stay as a whole; a
    /// [notice](Problem::is_notice) alone holds nothing up. Adds nothing to a file, since somebody
    /// may be editing it just now. Touches files.
    pub fn reload(&self) -> Vec<Problem> {
        let _file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        let (settings, problems) = read(&self.path, &self.name());
        if problems.iter().all(Problem::is_notice) {
            self.set(settings);
        }
        problems
    }

    /// Changes settings, in the file as [`change`] does and in force, for a command that sets one.
    /// If a value is wrong or the file cannot be written, nothing changes and the problems say
    /// why. If only an unusual file has no place for a setting, it holds until the next start.
    /// Touches files.
    ///
    /// ```
    /// # let folder = soulkit::testing::folder("current-change-example");
    /// # soulkit::settings! {
    /// #     /// Settings of the zoo.
    /// #     struct Zoo {
    /// #         /// Whether it is open.
    /// #         open: bool = true => soulkit::config::Switch,
    /// #     }
    /// # }
    /// use soulkit::config::Current;
    ///
    /// let (settings, _) = Current::<Zoo>::open(folder.join("config.toml"));
    /// let problems = settings.change(|zoo| zoo.open = false);
    /// assert!(problems.is_empty() && !settings.get().open);
    /// ```
    pub fn change(&self, make: impl FnOnce(&mut S)) -> Vec<Problem> {
        let _file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        let from = self.get();
        let mut to = S::clone(&from);
        make(&mut to);
        // As the file will say it, so the rules are asked, and sections with free names take over
        // what has changed in the one they fall back on.
        let (to, mut problems) = S::parse(&self.name(), &to.text());
        if !problems.is_empty() {
            for problem in &mut problems {
                problem.line = None;
            }
            return problems;
        }
        match change(&self.path, &*from, &to) {
            Err(error) => vec![Problem::failed(self.name(), &error)],
            Ok(left) => {
                self.set(to);
                let left = left.into_iter().map(|key| {
                    let what = Message::new("common.config.no-place");
                    let mut problem = Problem::of(self.name(), what);
                    problem.key = key;
                    problem
                });
                left.collect()
            }
        }
    }

    fn set(&self, settings: S) {
        *self.now.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(settings);
    }

    fn name(&self) -> String {
        let name = self.path.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }
}

/// Reads the settings of a file at the start; writes it first if there is none. `name` stands
/// before each problem. For plugins that keep their settings themselves instead of in a
/// [`Current`]. Touches files.
///
/// Settings the file does not have, because they came with a later version of the plugin, are
/// added with comment and default where the shipped file has them, and a
/// [notice](Problem::is_notice) names them. Everything else stays byte for byte. A setting that is
/// commented out, `# delay-seconds = 3`, does not come back. If tables have changed as a whole, a
/// file without a `config-version` gets one. A file that is no TOML or belongs to a newer version of
/// the plugin is left alone.
pub fn load<S: Section>(path: &Path, name: &str) -> (S, Vec<Problem>) {
    match fs::read_to_string(path) {
        Ok(text) => {
            let (text, renewal) = renewed::<S>(path, name, text);
            let (settings, mut problems) = S::parse(name, &text);
            problems.extend(renewal);
            let is_newer = problems.iter().any(|p| p.key == VERSION_KEY);
            let missing = missing(&text, &S::default().parts("")).filter(|_| !is_newer);
            let Some(Missing { keys, text: new }) = missing else {
                return (settings, problems);
            };
            let keys = keys.join(", ");
            let added = new.map(|new| add(path, &text, &new).map(|()| new));
            let (mut problems, notice) = match added {
                // Their lines have moved.
                Some(Ok(new)) => {
                    let notices = problems
                        .into_iter()
                        .filter(|p| p.is_notice() && p.line.is_none());
                    let problems = S::parse(name, &new).1.into_iter().chain(notices);
                    (problems.collect(), "common.config.added")
                }
                Some(Err(error)) => {
                    let failed = Problem::failed(name, &error);
                    let problems = problems.into_iter().chain([failed]);
                    (problems.collect(), "common.config.not-added")
                }
                None => (problems, "common.config.not-added"),
            };
            let notice = Message::new(notice).arg(keys).tone(Tone::Quiet);
            problems.push(Problem::of(name, notice));
            (settings, problems)
        }
        Err(_) => read(path, name),
    }
}

/// The text of a file, with the tables that have changed as a whole exchanged if an earlier version
/// has written it, and what an admin should know about that.
fn renewed<S: Section>(path: &Path, name: &str, text: String) -> (String, Vec<Problem>) {
    let notice = |key: &'static str, args: String| {
        let what = Message::new(key).arg(args).tone(Tone::Quiet);
        Problem::of(name, what)
    };
    match renew::<S>(&text) {
        Renewal::None => (text, Vec::new()),
        Renewal::Kept { text: new, former } => {
            let is_changed = new != text;
            let failed = is_changed
                .then(|| add(path, &text, &new))
                .and_then(Result::err);
            let text = if failed.is_none() { new } else { text };
            let notices = (!former.is_empty())
                .then(|| notice("common.config.former", former.join(", ")))
                .into_iter();
            let failed = failed.map(|error| Problem::failed(name, &error));
            (text, notices.chain(failed).collect())
        }
        Renewal::Done { text: new, lost } => {
            let before = path.with_extension(format!("before-{}.toml", S::VERSION));
            let kept = files::write(&before, text.as_bytes());
            if let Err(error) = kept.and_then(|()| add(path, &text, &new)) {
                return (text, vec![Problem::failed(name, &error)]);
            }
            let before = before.file_name().unwrap_or_default();
            let before = before.to_string_lossy().into_owned();
            let mut notices = vec![notice("common.config.renewed", before)];
            let lost = lost.into_iter();
            notices.extend(lost.map(|line| notice("common.config.lost", line)));
            (new, notices)
        }
    }
}

/// Puts the new text in the place of the old one, unless somebody has changed the file meanwhile.
fn add(path: &Path, old: &str, new: &str) -> io::Result<()> {
    // Otherwise a link would be replaced instead of the file it leads to.
    let path = fs::canonicalize(path)?;
    let mut file = NewFile::beside(&path)?;
    file.write_all(new.as_bytes())?;
    let file = file.finish()?;
    if fs::read(&path)? != old.as_bytes() {
        return Err(ErrorKind::ResourceBusy.into());
    }
    file.put(&path)
}

/// Reads the settings of a file; writes it if there is none.
fn read<S: Section>(path: &Path, name: &str) -> (S, Vec<Problem>) {
    match fs::read_to_string(path) {
        Ok(text) => S::parse(name, &text),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let settings = S::default();
            let written = files::write(path, settings.text().as_bytes());
            let problem = written.err().map(|error| Problem::failed(name, &error));
            (settings, problem.into_iter().collect())
        }
        Err(error) => (S::default(), vec![Problem::failed(name, &error)]),
    }
}

/// Reads a file that names only what differs from `base`, such as the settings of one world;
/// see [`Section::read_part`] for `only_main`. Without a file everything is as in `base`. Touches
/// files.
pub fn load_part<S: Section>(
    base: &S,
    path: &Path,
    name: &str,
    only_main: &[&str],
) -> (S, Vec<Problem>) {
    match fs::read_to_string(path) {
        Ok(text) => S::read_part(base, name, &text, only_main),
        Err(error) if error.kind() == ErrorKind::NotFound => (base.clone(), Vec::new()),
        Err(error) => (base.clone(), vec![Problem::failed(name, &error)]),
    }
}

/// Brings the settings of `to` that differ from `from` into a file, for a command that changes
/// settings. A value that is there is replaced, a new one comes with its comment where the shipped
/// file has it, everything else stays byte for byte. Without a file one with only these settings
/// is written, as for a single world. Answers the keys an unusual file has no place for. A file
/// that is no TOML, or that somebody changes just now, is left alone and an error. Touches files.
///
/// ```
/// # let folder = soulkit::testing::folder("change-example");
/// soulkit::settings! {
///     /// Settings of the zoo.
///     struct Zoo {
///         /// Whether it is open.
///         open: bool = true => soulkit::config::Switch,
///     }
/// }
///
/// let path = folder.join("config.toml");
/// std::fs::write(&path, "open = true # always")?;
/// let left = soulkit::config::change(&path, &Zoo::default(), &Zoo { open: false })?;
/// assert_eq!(std::fs::read_to_string(&path)?, "open = false # always");
/// assert!(left.is_empty());
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn change<S: Section>(path: &Path, from: &S, to: &S) -> io::Result<Vec<String>> {
    let old = match fs::read_to_string(path) {
        Ok(old) => Some(old),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let text = old.as_deref().unwrap_or_default();
    let new = changed(text, &from.parts(""), &to.parts(""));
    let new = new.ok_or(ErrorKind::InvalidData)?;
    match &old {
        _ if new.text == text => {}
        Some(old) => add(path, old, &new.text)?,
        None => files::write(path, new.text.as_bytes())?,
    }
    Ok(new.left)
}

/// The answer of a command that has read settings and texts again: what was wrong with them.
pub fn reloaded(settings: &[Problem], texts: &[Problem]) -> Vec<Message> {
    let is_right = |problems: &[Problem]| problems.iter().all(Problem::is_notice);
    let first = match (is_right(settings), is_right(texts)) {
        (true, true) => Message::new("common.reload.done"),
        (true, false) => Message::new("common.reload.texts").tone(Tone::Error),
        (false, _) => Message::new("common.reload.kept").tone(Tone::Error),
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
        gone {
            "zoo" => "It has closed.",
            "speed" => "It is always fast.",
        }
    }

    #[test]
    fn what_is_gone_holds_up_neither_start_nor_reload() {
        let path = folder("current-gone").join("config.toml");
        let text = "speed = 'any'\nnumber = 5\n[zoo.food]\nmeat = 1\n[zoo]\nopen = true\n";
        fs::write(&path, text).unwrap();
        let shown = |problems: &[Problem]| -> Vec<_> {
            let shown = problems.iter();
            shown
                .map(|p| (p.is_notice(), p.line, p.key.clone()))
                .collect()
        };
        let gone = [
            (true, Some(1), "speed".to_owned()),
            (true, Some(4), "zoo".to_owned()),
        ];
        let (current, problems) = Current::<Settings>::open(path.clone());
        assert_eq!((current.get().number, shown(&problems)), (5, gone.to_vec()));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);

        fs::write(&path, text.replace('5', "6")).unwrap();
        let problems = current.reload();
        assert_eq!((current.get().number, shown(&problems)), (6, gone.to_vec()));
        assert_eq!(
            reloaded(&problems, &[])[0].render(&|_| None),
            "common.reload.done"
        );

        // Beside a mistake the old settings stay, and in the file of a world it is the same.
        fs::write(&path, format!("zoos = 1\n{}", text.replace('5', "7"))).unwrap();
        assert_eq!((current.reload().len(), current.get().number), (3, 6));
        fs::write(&path, "speed = 3").unwrap();
        let (_, problems) = load_part(&Settings::default(), &path, "", &["number"]);
        assert_eq!(shown(&problems), gone[..1]);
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
    fn a_file_of_an_earlier_version_gets_the_new_settings_at_the_start() {
        let path = folder("current-added").join("config.toml");
        fs::write(&path, "config-version = 1\nold = 5\n").unwrap();
        let (current, problems) = Current::<Settings>::open(path.clone());
        let shown: Vec<_> = problems.iter().map(|p| (p.is_notice(), p.line)).collect();
        assert_eq!(shown, [(false, Some(6)), (true, None)]);
        let text = "config-version = 1\n\n# A number.\nnumber = 1\n\nold = 5\n";
        assert_eq!(fs::read_to_string(&path).unwrap(), text);

        // Neither while the server runs nor in the file of a newer version.
        for text in ["", "config-version = 2\n"] {
            fs::write(&path, text).unwrap();
            if text.is_empty() {
                assert_eq!(current.reload(), []);
            } else {
                assert_eq!(Current::<Settings>::open(path.clone()).1.len(), 1);
            }
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
    }

    settings! {
        /// Colours.
        struct Colors {
            /// Names.
            name: u8 = 1 => Whole(0, 9),
            /// Texts.
            text: u8 = 2 => Whole(0, 9),
        }
    }

    settings! {
        /// Settings.
        struct Colored {
            colors: Colors,
        }
        renewed 2 {
            "colors" => &[("name", "5", "name"), ("text", "2", "text"), ("line", "6", "")],
        }
    }

    #[test]
    fn a_file_without_a_version_gets_it_at_the_first_start() {
        let path = folder("current-unnumbered").join("config.toml");
        let backup = path.with_extension("before-2.toml");
        let old = "[colors]\nname = 5\ntext = 2\nline = 6\n";
        let own = "[colors]\nname = 5\ntext = 3\n";
        for (text, first, colors) in [
            ("", vec!["common.config.added"], (1, 2)),
            (own, vec![], (5, 3)),
            (old, vec!["common.config.renewed"], (1, 2)),
        ] {
            fs::write(&path, text).unwrap();
            for expected in [first, vec![]] {
                let (current, problems) = Current::<Colored>::open(path.clone());
                let now = current.get().colors.clone();
                assert_eq!((now.name, now.text), colors, "{text}");
                assert_eq!(problems.len(), expected.len(), "{text}: {problems:?}");
                for (problem, key) in problems.iter().zip(expected) {
                    assert!(problem.message().render(&|_| None).contains(key), "{text}");
                }
                let new = fs::read_to_string(&path).unwrap();
                assert_eq!(new.matches("config-version = 2").count(), 1, "{new}");
                assert!(text != own || new.ends_with(own), "{new}");
            }
            assert_eq!(backup.exists(), text == old);
        }
        assert_eq!(fs::read_to_string(backup).unwrap(), old);
    }

    #[test]
    fn a_change_holds_at_once_and_after_a_reload() {
        let path = folder("current-change").join("config.toml");
        fs::write(&path, "config-version = 1\nnumber = 5 # mine\n").unwrap();
        let (current, _) = Current::<Settings>::open(path.clone());
        assert_eq!(current.change(|settings| settings.number = 6), []);
        assert_eq!(current.get().number, 6);
        let text = "config-version = 1\nnumber = 6 # mine\n";
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert_eq!((current.reload(), current.get().number), (vec![], 6));

        let problems = current.change(|settings| settings.number = 10);
        assert_eq!(
            (problems[0].key.as_str(), problems[0].line),
            ("number", None)
        );
        assert_eq!(current.get().number, 6);
        fs::write(&path, "number = ").unwrap();
        assert_eq!(current.change(|settings| settings.number = 7).len(), 1);
        assert_eq!(current.get().number, 6);
        assert_eq!(fs::read_to_string(&path).unwrap(), "number = ");
    }

    #[test]
    fn a_part_that_is_missing_changes_nothing() {
        let folder = folder("load-part");
        let base = Settings { number: 4 };
        let path = folder.join("world.toml");
        assert_eq!(load_part(&base, &path, "", &[]), (base.clone(), vec![]));
        assert!(!path.exists());
        fs::write(&path, "number = 5").unwrap();
        assert_eq!(load_part(&base, &path, "", &[]).0.number, 5);
        let (kept, problems) = load_part(&base, &path, "world.toml", &["number"]);
        assert_eq!((kept.number, problems.len()), (4, 1));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_a_problem() {
        let (current, problems) = Current::<Settings>::open(folder("current-folder"));
        assert_eq!((current.get().number, problems.len()), (1, 1));
        assert_eq!(problems[0].line, None);
    }
}
