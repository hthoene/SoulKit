//! A page with everything a plugin offers, written from the descriptions in its code.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use super::commands::{English, keys_in_code};
use crate::command::args::{Role, Shape};
use crate::command::spec::{Command, Commands, SenderKind, all};
use crate::command::{App, Group};
#[cfg(feature = "config")]
use crate::config::{Entry, Section, Shown};
use crate::message::Message;

/// The variable that makes [`Reference::check`] write the page.
const UPDATE: &str = "UPDATE_REFERENCE";

/// Writes a page in Markdown about commands, permissions, settings and whatever else a plugin
/// has a list of. A test compares it with the file in the repository, so that the file is never
/// out of date:
///
/// ```no_run
/// use soulkit::command::{App, Commands};
/// use soulkit::testing::{English, Reference};
///
/// struct Zoo;
/// impl App for Zoo {
///     type Own = ();
///     type Effect = ();
/// }
/// const COMMANDS: Commands<Zoo> = &[];
///
/// let english = English::read("zoo", "lang");
/// let mut page = Reference::new("Zoo", "Everything the plugin offers.", &english);
/// page.section("Commands", "");
/// page.commands(COMMANDS.concat());
/// page.section("Permissions", "Operators have all of them by default.");
/// page.permissions(COMMANDS, &[("zoo.others", "The animals of others.")], "zoo", "src");
/// page.check("docs/reference.md");
/// ```
#[derive(Debug)]
pub struct Reference<'a> {
    text: String,
    english: Option<&'a English>,
}

impl<'a> Reference<'a> {
    /// A page with a title and what it is about.
    pub fn new(title: &str, about: &str, english: &'a English) -> Self {
        let english = Some(english);
        Self {
            english,
            ..Self::plain(title, about)
        }
    }

    /// A page about something that has no texts for players.
    pub fn plain(title: &str, about: &str) -> Self {
        let text = format!(
            "<!-- Written from the code by a test, see its end for how. Do not edit. -->\n\n\
             # {title}\n\n{about}\n"
        );
        let english = None;
        Self { text, english }
    }

    /// Begins a section. What it is about is Markdown and may be empty.
    pub fn section(&mut self, title: &str, about: &str) {
        self.line(&format!("\n## {title}"));
        if !about.is_empty() {
            self.line(&format!("\n{about}"));
        }
    }

    /// Describes some commands, each with usage, other names, arguments, flags and permission.
    ///
    /// # Panics
    ///
    /// If a text is missing.
    pub fn commands<A: App, R: 'static>(
        &mut self,
        commands: impl IntoIterator<Item = &'static Command<A, R>>,
    ) {
        let commands: Vec<_> = commands.into_iter().collect();
        let mut groups: Vec<&Group<A>> = Vec::new();
        for group in commands.iter().filter_map(|command| command.group) {
            if !groups.contains(&group) {
                groups.push(group);
            }
        }
        for group in groups {
            let others = group.names.iter().skip(1).chain(group.familiar);
            let others: Vec<_> = others.map(|name| code(&format!("/{name}"))).collect();
            if !others.is_empty() {
                let (typed, others) = (code(&group.typed()), others.join(", "));
                self.line(&format!("\n{typed} can also be typed as {others}."));
            }
        }
        for command in commands {
            self.command(command);
        }
    }

    fn command<A: App, R: 'static>(&mut self, command: &'static Command<A, R>) {
        let usage = code(&command.syntax());
        let help = self.prose(&command.help());
        self.line(&format!("\n### {usage}\n\n{help}\n"));

        let before = command
            .group
            .map_or("/".to_owned(), |group| group.typed() + " ");
        let names = command.names.iter().skip(1);
        let others: Vec<_> = names
            .map(|name| code(&format!("{before}{name}")))
            .chain(command.familiar.iter().map(|n| code(&format!("/{n}"))))
            .collect();
        if !others.is_empty() {
            self.line(&format!("- Also: {}", others.join(", ")));
        }
        for param in command.params {
            let kind = param.shape.kind().map(|kind| self.prose(&kind.explain()));
            let line = match (param.shape.role(), kind) {
                (Role::Switch(flag) | Role::Setting(flag) | Role::Either(flag), kind) => {
                    let help = self.prose(&command.flag_help(flag));
                    let kind = kind.map_or(String::new(), |kind| format!(" ({kind})"));
                    let typed: Vec<_> = flag.typed().map(|typed| code(&typed)).collect();
                    format!("- {} – {help}{kind}", typed.join(", "))
                }
                (Role::Ignored(_), _) | (_, None) => continue,
                (_, Some(kind)) => {
                    let setting = setting(param.shape);
                    format!("- {} – {kind}{setting}", code(param.name))
                }
            };
            self.line(&line);
        }
        let depends = if command.asks_itself {
            ", depends on the arguments"
        } else {
            ""
        };
        let everybody = if command.everybody {
            ", by default for everybody"
        } else {
            ""
        };
        self.line(&format!(
            "- Permission: {}{everybody}{depends}",
            code(command.permission)
        ));
        if command.sender == SenderKind::Player {
            self.line("- Only for players in the game");
        }
    }

    /// Lists all permissions: those of the commands with what they are for, and `more` with a
    /// sentence for each. Whatever else begins with the plugin's id in the Rust files below
    /// `source` and looks like a permission has to be among them.
    ///
    /// # Panics
    ///
    /// If the code names a permission that is in neither list.
    pub fn permissions<A: App, R: 'static>(
        &mut self,
        commands: Commands<A, R>,
        more: &[(&str, &str)],
        plugin: &str,
        source: impl AsRef<Path>,
    ) {
        let mut found: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        let open = |node| all(commands).any(|c| c.permission == node && c.everybody);
        for command in all(commands) {
            let uses = found.entry(command.permission).or_default();
            uses.push(code(&command.typed()));
        }
        for &(node, about) in more {
            found.entry(node).or_default().push(escaped(about));
        }
        let mut named = keys_in_code(source.as_ref(), &BTreeSet::from([plugin]));
        let is_file = |name: &str| [".json", ".toml"].iter().any(|end| name.ends_with(end));
        let is_ours = |name: &str| name.split('.').next() == Some(plugin) && !is_file(name);
        named.retain(|name| is_ours(name) && !found.contains_key(name.as_str()));
        assert!(
            named.is_empty(),
            "permissions without a sentence: {named:?}"
        );
        let rows = found.into_iter().map(|(node, uses)| {
            let default = if open(node) { "everybody" } else { "operators" };
            [code(node), default.to_owned(), uses.join(", ")]
        });
        self.table(["Permission", "Default", "Allows"], rows);
    }

    /// Lists all settings with their defaults, a table for each section of the file.
    #[cfg(feature = "config")]
    pub fn settings<S: Section>(&mut self) {
        for part in S::default().parts("") {
            if part.has_free_names {
                let title = code(&format!("[{}.<name>]", part.path));
                let about = escaped(&one_line(part.about));
                self.line(&format!("\n### {title}\n\n{about}"));
            }
            if part.entries.is_empty() {
                continue;
            }
            if !part.path.is_empty() {
                self.line(&format!("\n### {}", code(&format!("[{}]", part.header))));
            }
            let about = one_line(part.about);
            if !about.is_empty() {
                self.line(&format!("\n{}", escaped(&about)));
            }
            let rows = part.entries.iter().map(|entry| {
                let value = match entry.shown() {
                    Shown::Secret { is_set: true } => "secret".to_owned(),
                    // One that is not set is no secret.
                    _ => code(&entry.value),
                };
                [code(&entry.name), value, about_setting(entry)]
            });
            self.table(["Setting", "Default", "What it does"], rows);
        }
    }

    /// Adds a table. Cells are Markdown, see [`code`] and [`Reference::prose`].
    pub fn table<const N: usize>(
        &mut self,
        titles: [&str; N],
        rows: impl IntoIterator<Item = [String; N]>,
    ) {
        self.line(&format!("\n| {} |", titles.join(" | ")));
        self.line(&format!("|{}", "---|".repeat(N)));
        for row in rows {
            // Also within code a bar ends the cell.
            let cells = row.map(|cell| cell.replace('|', "\\|"));
            self.line(&format!("| {} |", cells.join(" | ")));
        }
    }

    /// A message in English, as Markdown that shows it as it is.
    ///
    /// # Panics
    ///
    /// If its text is missing, or the page is a [plain](Self::plain) one.
    pub fn prose(&self, message: &Message) -> String {
        let text = match self.english {
            Some(english) => english.text(message),
            None => panic!("a page without texts for players has no {message:?}"),
        };
        escaped(&text)
    }

    /// Adds Markdown of any kind.
    pub fn text(&mut self, text: &str) {
        self.line(text);
    }

    fn line(&mut self, line: &str) {
        // Writing to a string cannot fail.
        let _ = writeln!(self.text, "{line}");
    }

    /// Compares the page with a file, or writes the file if the variable `UPDATE_REFERENCE` is
    /// set.
    ///
    /// # Panics
    ///
    /// If the file differs or cannot be written.
    pub fn check(mut self, file: impl AsRef<Path>) {
        let package = std::env::var("CARGO_PKG_NAME").unwrap_or_default();
        let how = format!("{UPDATE}=1 cargo test --package={package} reference");
        self.line(&format!("\n---\n\nWritten with `{how}`."));

        let file = file.as_ref();
        let shown = file.display();
        if std::env::var_os(UPDATE).is_some() {
            std::fs::write(file, self.text).unwrap_or_else(|e| panic!("{shown}: {e}"));
            return;
        }
        let there = std::fs::read_to_string(file).unwrap_or_default();
        let mut lines = there.lines().zip(self.text.lines()).enumerate();
        let differs = lines.find(|(_, (old, new))| old != new);
        let place = differs.map_or(String::new(), |(at, (old, new))| {
            format!("\nline {}: {old}\n    now: {new}", at + 1)
        });
        assert!(
            there == self.text,
            "{shown} is out of date, write it with\n    {how}{place}"
        );
    }
}

/// Which setting the default of an argument is, if any.
fn setting<A: App>(shape: &dyn Shape<A>) -> String {
    #[cfg(feature = "config")]
    if let Some(preset) = shape.preset() {
        return format!(", default in the setting {}", code(preset.name()));
    }
    let _ = shape;
    String::new()
}

/// Text as code in Markdown.
pub fn code(text: &str) -> String {
    format!("`{text}`")
}

#[cfg(feature = "config")]
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a setting does, and behind it what its marks say.
#[cfg(feature = "config")]
fn about_setting(entry: &Entry) -> String {
    let mut about = escaped(&one_line(entry.about));
    if let Some(unit) = entry.marks.unit {
        let _ = write!(about, " Unit: {}.", escaped(unit));
    }
    if let Some(none) = &entry.marks.none {
        let _ = write!(about, " {}: none.", code(none));
    }
    let note = entry.marks.counts.note();
    if !note.is_empty() {
        let _ = write!(about, " **{note}**");
    }
    about
}

/// Text that Markdown shows as it is, but for code in it. Bars are left to the table.
fn escaped(text: &str) -> String {
    let mut out = String::new();
    let mut is_code = false;
    for c in text.chars() {
        is_code ^= c == '`';
        if !is_code && "\\<*".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(all(test, feature = "config"))]
mod tests {
    use super::*;
    use crate::config::{Text, Whole};

    crate::settings! {
        /// The zoo.
        struct Zoo {
            /// Animals at once.
            animals: i32 = 9 => Whole(-1, 99); none(-1) unit "animals" restart,
            /// Visitors at once.
            visitors: i32 = 5 => Whole(0, 9),
            /// For the back door.
            password: String = "meow".to_owned() => Text; secret reload,
        }
    }

    #[test]
    fn the_marks_of_settings_are_shown() {
        let mut page = Reference::plain("Zoo", "");
        page.settings::<Zoo>();
        let rows = "\
            | `animals` | `9` | Animals at once. Unit: animals. `-1`: none. **Counts after a restart.** |\n\
            | `visitors` | `5` | Visitors at once. |\n\
            | `password` | secret | For the back door. **Counts after a reload.** |\n";
        assert!(page.text.contains(rows), "{}", page.text);
    }
}
