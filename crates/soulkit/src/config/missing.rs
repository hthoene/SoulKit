//! Settings that came with a later version, or have changed, brought into the file an admin has.
//!
//! What stands in the file stays byte for byte; new lines come only between its lines, where the
//! shipped file has them. A setting that is commented out counts as known, so it does not come
//! back. A table written on one line, `trace = { max-range = 9 }`, is left alone.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

use super::section::{Entry, Part, VERSION_ABOUT, VERSION_KEY, below, comment, is_within};

/// What was missing in a file.
#[derive(Debug)]
pub(super) struct Missing {
    /// The keys, and of tables that are new as a whole only those.
    pub keys: Vec<String>,
    /// The file with them; `None` if they fit nowhere.
    pub text: Option<String>,
}

/// Finds the shipped settings a file does not name. `None` if there are none or if it is no TOML.
pub(super) fn missing(text: &str, shipped: &[Part]) -> Option<Missing> {
    let file = Layout::of(text)?;
    let new = file.add(shipped, |part| {
        Some(file.missing(part)).filter(|entries| !entries.is_empty())
    });
    (!new.settings.is_empty()).then(|| {
        let (keys, settings) = (new.keys.clone(), new.settings.clone());
        let text = Some(new.into_text(&file)).filter(|new| holds_all(text, new, &settings));
        Missing { keys, text }
    })
}

/// A file with other values.
#[derive(Debug)]
pub(super) struct Changed {
    pub text: String,
    /// The keys that fit nowhere, such as those of a table on one line.
    pub left: Vec<String>,
}

/// Brings the settings of `to` that differ from `from` into a file. What a section with a free name
/// says in `from` and no longer in `to` goes, and so does a whole section. `None` if it is no TOML.
pub(super) fn changed(text: &str, from: &[Part], to: &[Part]) -> Option<Changed> {
    let (text, stays) = without(text, &gone(from, to))?;
    let text = text.as_str();
    let before = |part: &Part, entry: &Entry| {
        let part = from.iter().find(|other| other.path == part.path)?;
        let entry = part.entries.iter().find(|other| other.name == entry.name)?;
        Some(entry.value.clone())
    };
    let wanted: BTreeMap<_, _> = to
        .iter()
        .flat_map(|part| part.entries.iter().map(move |entry| (part, entry)))
        .filter(|(part, entry)| before(part, entry).as_ref() != Some(&entry.value))
        .map(|(part, entry)| (part.key(entry), entry.value.as_str()))
        .collect();
    let old = leaves(text)?;
    let mut new = text.to_owned();
    // From the end, so that the places of the others stay.
    for leaf in old.iter().rev().filter(|leaf| !leaf.is_empty_table) {
        if let Some(value) = wanted.get(&leaf.key) {
            new.replace_range(leaf.value..leaf.end, value);
        }
    }
    let file = Layout::of(&new)?;
    let is_new_table =
        |part: &&Part| part.is_listed && !from.iter().any(|old| old.path == part.path);
    let additions = file.add(to, |part| {
        let is_wanted = |entry: &Entry| wanted.contains_key(&part.key(entry));
        // A table that only comes as a whole comes with all of its settings.
        let is_whole = part.is_whole && !file.names(&part.path);
        let is_changed = is_whole && part.entries.iter().any(is_wanted);
        let is_new = |entry: &Entry| !file.names(&part.key(entry));
        let entries = part.entries.iter();
        let entries = entries.filter(|entry| is_new(entry) && (is_changed || is_wanted(entry)));
        let entries: Vec<_> = entries.collect();
        let is_new_table = is_new_table(&part) && !file.names(&part.path);
        (!entries.is_empty() || is_new_table).then_some(entries)
    });
    let settings = additions.settings.clone();
    let mut result = new.clone();
    if !additions.lines.is_empty() {
        let added = additions.into_text(&file);
        if holds_all(&new, &added, &settings) {
            result = added;
        }
    }
    let there = leaves(&result).unwrap_or_default();
    let is_there = |key: &String, value: &str| {
        let mut there = there.iter();
        there.any(|leaf| leaf.key == *key && result.get(leaf.value..leaf.end) == Some(value))
    };
    let left = wanted.iter().filter(|(key, value)| !is_there(key, value));
    let has_table = |part: &&Part| there.iter().any(|leaf| is_within(&leaf.key, &part.path));
    let tables = to.iter().filter(is_new_table);
    let tables = tables.filter(|part| !has_table(part));
    let left = left.map(|(key, _)| key.clone());
    let left = left.chain(tables.map(|part| part.path.clone()));
    let left = left.chain(stays).collect();
    Some(Changed { text: result, left })
}

/// What sections with free names no longer have.
#[derive(Default)]
struct Gone<'p> {
    /// The sections that are gone as a whole.
    sections: Vec<&'p str>,
    /// Single settings of others, by their whole keys.
    settings: Vec<(String, &'p Entry)>,
}

fn gone<'p>(from: &'p [Part], to: &[Part]) -> Gone<'p> {
    let mut gone = Gone::default();
    for section in from.iter().filter(|part| part.is_listed) {
        if !to.iter().any(|part| part.path == section.path) {
            gone.sections.push(&section.path);
            continue;
        }
        for part in from
            .iter()
            .filter(|part| section.path.is_empty() || is_within(&part.path, &section.path))
        {
            let now = to.iter().find(|other| other.path == part.path);
            let has = |entry: &Entry| {
                now.is_some_and(|now| now.entries.iter().any(|other| other.name == entry.name))
            };
            let lost = part.entries.iter().filter(|entry| !has(entry));
            gone.settings
                .extend(lost.map(|entry| (part.key(entry), entry)));
        }
    }
    gone
}

/// The file without these, and the keys of those that cannot be taken out of it, such as one of a
/// table on one line. The comment the plugin has written above a setting goes with it, any other one
/// stays; what stands above the header of a section belongs to that. `None` if it is no TOML.
fn without(text: &str, gone: &Gone<'_>) -> Option<(String, Vec<String>)> {
    if gone.sections.is_empty() && gone.settings.is_empty() {
        return leaves(text).map(|_| (text.to_owned(), Vec::new()));
    }
    let file = Layout::of(text)?;
    let is_gone = |key: &str| {
        gone.sections.iter().any(|section| is_within(key, section))
            || gone.settings.iter().any(|(own, _)| own == key)
    };
    let mut cuts = Vec::new();
    for (at, block) in file.blocks.iter().enumerate().skip(1) {
        let is_section = |section: &&str| is_within(&block.path, section);
        if gone.sections.iter().any(is_section) {
            cuts.push((file.blocks[at - 1].end, block.end));
        }
    }
    for leaf in file.leaves.iter().filter(|leaf| is_gone(&leaf.key)) {
        if cuts
            .iter()
            .any(|&(from, to)| (from..to).contains(&leaf.start))
        {
            continue;
        }
        let start = text[..leaf.start].rfind('\n').map_or(0, |at| at + 1);
        let end = text[leaf.end..].find('\n');
        let end = end.map_or(text.len(), |at| leaf.end + at + 1);
        let mut entries = gone.settings.iter();
        let entry = entries.find(|(key, _)| *key == leaf.key);
        let above = entry.map_or(0, |(_, entry)| own_comment(&text[..start], entry));
        cuts.push((start - above, end));
    }
    let mut new = text.to_owned();
    cuts.sort_unstable();
    for &(start, end) in cuts.iter().rev() {
        new.replace_range(start..end, "");
    }
    // Only if everything else is as it was: several values can stand on one line.
    let mut rest = values(text)?;
    rest.retain(|key, _| !is_gone(key));
    let is_right = values(&new).as_ref() == Some(&rest);
    let keys = gone.settings.iter().map(|(key, _)| &**key);
    let keys = keys.chain(gone.sections.iter().copied());
    // What is still there stands within a table on one line.
    let stays = keys.filter(|key| !is_right || rest.keys().any(|leaf| is_within(key, leaf)));
    let stays = stays.map(str::to_owned).collect();
    Some((if is_right { new } else { text.to_owned() }, stays))
}

/// How long the comment of the plugin at the end of this text is; 0 if it is another one.
fn own_comment(above: &str, entry: &Entry) -> usize {
    let mut comment = String::new();
    entry.comment(&mut comment);
    let ends = [comment.replace('\n', "\r\n"), comment];
    let own = ends.iter().find(|own| above.ends_with(own.as_str()));
    own.map_or(0, String::len)
}

/// All values of a file as they stand there, by their whole keys. `None` if it is no TOML.
pub(super) fn values(text: &str) -> Option<BTreeMap<String, String>> {
    let leaves = leaves(text)?
        .into_iter()
        .filter(|leaf| !leaf.is_empty_table);
    let value = |leaf: Leaf| Some((leaf.key, text.get(leaf.value..leaf.end)?.to_owned()));
    leaves.map(value).collect()
}

/// The file with other values for settings it has. `None` if it lacks one.
pub(super) fn replaced(text: &str, wanted: &[(String, String)]) -> Option<String> {
    let mut leaves = leaves(text)?;
    leaves.retain(|leaf| wanted.iter().any(|(key, _)| *key == leaf.key));
    let mut new = text.to_owned();
    // From the end, so that the places of the others stay.
    for leaf in leaves.iter().rev() {
        let (_, value) = wanted.iter().find(|(key, _)| *key == leaf.key)?;
        new.replace_range(leaf.value..leaf.end, value);
    }
    (leaves.len() == wanted.len() && self::leaves(&new).is_some()).then_some(new)
}

/// A file without a `config-version` with this one. `None` if it is no TOML.
pub(super) fn numbered(text: &str, version: u32) -> Option<String> {
    let entry = Entry::named(VERSION_KEY.to_owned(), VERSION_ABOUT, version.to_string());
    let first = [Part::new("", "", vec![entry])];
    let file = Layout::of(text)?;
    let new = file.add(&first, |part| Some(part.entries.iter().collect()));
    let settings = new.settings.clone();
    let new = new.into_text(&file);
    holds_all(text, &new, &settings).then_some(new)
}

/// The file with a table as it is shipped in place of its own, and these settings in it. A file
/// without the table stays as it is. `None` if the table does not stand below one header.
pub(super) fn exchange(
    text: &str,
    shipped: &[Part],
    table: &str,
    own: &[(String, String)],
) -> Option<String> {
    let file = Layout::of(text)?;
    if !file.names(table) {
        return Some(text.to_owned());
    }
    let at = file.block(table).filter(|&at| at > 0)?;
    let block = &file.blocks[at];
    let is_elsewhere = |leaf: &Leaf| {
        let is_in_block = (block.head..block.end).contains(&leaf.start);
        is_within(&leaf.key, table) != is_in_block
    };
    if file.leaves.iter().any(is_elsewhere) {
        return None;
    }
    // From the end of the table before, with the comment above the header.
    let start = file.blocks[at - 1].end;
    let rest = text[..start].to_owned() + &text[block.end..];
    let file = Layout::of(&rest)?;
    let new = file.add(shipped, |part| {
        (part.path == table).then(|| part.entries.iter().collect())
    });
    let settings = new.settings.clone();
    let new = new.into_text(&file);
    if !holds_all(&rest, &new, &settings) {
        return None;
    }
    replaced(&new, own)
}

impl Layout<'_> {
    /// The settings `wanted` names of each table, with their places in the file. A table with an
    /// empty list gets its header.
    fn add<'p>(
        &self,
        shipped: &'p [Part],
        wanted: impl Fn(&'p Part) -> Option<Vec<&'p Entry>>,
    ) -> Additions {
        let file = self;
        let mut new = Additions::default();
        for (index, part) in shipped.iter().enumerate() {
            let Some(entries) = wanted(part) else {
                continue;
            };
            if part.is_whole {
                new.keys.push(part.path.clone());
            } else {
                let keys = entries.iter().map(|entry| part.key(entry));
                new.keys.extend(keys);
            }
            let keys = entries.iter().map(|entry| part.key(entry));
            new.settings.extend(keys);
            if part.path.is_empty() {
                for entry in entries {
                    let at = file.after_earlier(0, part, entry);
                    let at = at.unwrap_or_else(|| file.end_of(0));
                    new.push(at, format!("\n{}", written(entry, "")), Kind::First);
                }
            } else if let Some(block) = file.block(&part.path) {
                for entry in entries {
                    let at = file.after_earlier(block, part, entry);
                    let at = at.unwrap_or(file.blocks[block].head);
                    new.push(at, written(entry, ""), Kind::Inner);
                }
            } else if let Some((block, last)) = file.dotted(&part.path) {
                let table = &file.blocks[block].path;
                let prefix = part.header.strip_prefix(table.as_str());
                let prefix = prefix.or_else(|| part.path.strip_prefix(table.as_str()));
                let prefix = prefix.unwrap_or(&part.header);
                let prefix = format!("{}.", prefix.trim_start_matches('.'));
                for entry in entries {
                    let at = file.after_earlier(block, part, entry).unwrap_or(last);
                    new.push(at, written(entry, &prefix), Kind::Inner);
                }
            } else {
                let mut table = String::from("\n");
                comment(&mut table, part.about);
                let _ = writeln!(table, "[{}]", part.header);
                table.extend(entries.iter().map(|entry| written(entry, "")));
                new.push(file.end_before(index, shipped), table, Kind::Table);
            }
        }
        new
    }
}

/// A setting with its comment, as in the shipped file.
fn written(entry: &Entry, prefix: &str) -> String {
    let mut out = String::new();
    entry.comment(&mut out);
    let _ = writeln!(out, "{prefix}{} = {}", entry.name, entry.value);
    out
}

/// Whether the new text has everything of the old one unchanged, and these settings more.
fn holds_all(old: &str, new: &str, more: &[String]) -> bool {
    let (Some(before), Some(after)) = (leaves(old), leaves(new)) else {
        return false;
    };
    let value = |text: &str, leaf: &Leaf| text.get(leaf.value..leaf.end).map(str::to_owned);
    let values = |text: &str, leaves: Vec<Leaf>| -> BTreeMap<_, _> {
        let leaves = leaves.into_iter().filter(|leaf| !leaf.is_empty_table);
        leaves
            .map(|leaf| (value(text, &leaf), leaf.key))
            .map(|(value, key)| (key, value))
            .collect()
    };
    let (before, after) = (values(old, before), values(new, after));
    let is_kept = |(key, value)| after.get(key) == Some(value);
    before.iter().all(is_kept)
        && more.iter().all(|key| after.contains_key(key))
        && after.len() == before.len() + more.len()
}

/// New lines and where they go.
#[derive(Default)]
struct Additions {
    keys: Vec<String>,
    /// The whole keys of all settings.
    settings: Vec<String>,
    /// In the order of the shipped file: the place, the lines, and what they are.
    lines: Vec<(usize, String, Kind)>,
}

/// In the order in which they stand at the same place: what follows a header belongs to its table.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// A setting without a table, with a blank line around it.
    First,
    /// A setting of a table that is there.
    Inner,
    /// A new table with its header, and a blank line around it.
    Table,
}

impl Additions {
    fn push(&mut self, at: usize, lines: String, kind: Kind) {
        self.lines.push((at, lines, kind));
    }

    fn into_text(mut self, file: &Layout<'_>) -> String {
        // Keeps the order of the others.
        self.lines.sort_by_key(|&(at, _, kind)| (at, kind));
        let (mut out, mut done) = (String::new(), 0);
        for same in self.lines.chunk_by(|a, b| a.0 == b.0) {
            let at = same[0].0;
            out.push_str(&file.text[done..at]);
            done = at;
            if !out.is_empty() && !out.ends_with('\n') {
                out.push_str(file.newline);
            }
            let mut lines: String = same.iter().map(|(_, lines, _)| lines.as_str()).collect();
            if at == 0 {
                lines = lines.trim_start_matches('\n').to_owned();
            }
            let next = file.text[at..].lines().next();
            let is_spaced = same.last().is_some_and(|&(.., kind)| kind != Kind::Inner);
            if is_spaced && next.is_some_and(|next| !next.trim().is_empty()) {
                lines.push('\n');
            }
            out.push_str(&lines.replace('\n', file.newline));
        }
        out.push_str(&file.text[done..]);
        out
    }
}

/// A value of the file with its place.
#[derive(Debug)]
struct Leaf {
    /// The whole key.
    key: String,
    /// Where the last part of the key begins.
    start: usize,
    /// Where the value begins.
    value: usize,
    /// Where it ends.
    end: usize,
    is_empty_table: bool,
}

/// All values of a text; `None` if it is no TOML. A table on one line counts as one value, and
/// so does a list of tables.
fn leaves(text: &str) -> Option<Vec<Leaf>> {
    fn collect(text: &str, above: &str, table: DeTable<'_>, out: &mut Vec<Leaf>) {
        for (key, value) in table {
            let path = below(above, key.get_ref());
            let span = value.span();
            let is_inline = text.get(span.start..).is_some_and(|v| v.starts_with('{'));
            match value.into_inner() {
                DeValue::Table(table) if !is_inline && !table.is_empty() => {
                    collect(text, &path, table, out);
                }
                value => out.push(Leaf {
                    key: path,
                    start: key.span().start,
                    value: span.start,
                    end: span.end,
                    is_empty_table: value.is_table() && !is_inline,
                }),
            }
        }
    }
    let table = DeTable::parse(text).ok().map(Spanned::into_inner)?;
    let mut leaves = Vec::new();
    collect(text, "", table, &mut leaves);
    leaves.sort_by_key(|leaf| leaf.start);
    Some(leaves)
}

/// The file as it stands there.
struct Layout<'a> {
    text: &'a str,
    newline: &'static str,
    leaves: Vec<Leaf>,
    /// The beginning of the file, then what follows each header.
    blocks: Vec<Block>,
    /// Settings and tables that are commented out.
    unused: BTreeSet<String>,
}

/// A header with the lines up to the next one.
#[derive(Default)]
struct Block {
    /// The table; empty for the beginning of the file.
    path: String,
    /// Where the line after the header begins.
    head: usize,
    /// Where something new goes behind all that is there: after the last line, without the
    /// comment that belongs to the next header.
    end: usize,
    /// Settings, also those commented out, and where the line after them begins.
    settings: Vec<(String, usize)>,
}

impl<'a> Layout<'a> {
    fn of(text: &'a str) -> Option<Self> {
        let leaves = leaves(text)?;
        let mut unused = BTreeSet::new();
        let mut blocks = vec![Block::default()];
        // The table that is commented out, if the last header is.
        let mut unused_table: Option<String> = None;
        // Where the file goes on after a value of several lines, and the next leaf.
        let (mut value_end, mut next_leaf) = (0, 0);
        // Where the comment directly above the present line begins.
        let mut above: Option<usize> = None;
        let mut start = 0;
        for line in text.split_inclusive('\n') {
            let (begin, end) = (start, start + line.len());
            start = end;
            let last = blocks.len() - 1;
            let block = &mut blocks[last];
            // The byte order mark is no part of the first line.
            let content = line.trim_start_matches('\u{feff}').trim();
            if begin < value_end {
                // The rest of a value.
                if let Some((_, after)) = block.settings.last_mut() {
                    *after = end;
                }
                block.end = end;
            } else if content.is_empty() {
                above = None;
            } else if let Some(content) = content.strip_prefix('#') {
                let content = content.trim_start_matches('#').trim();
                let table = unused_table.as_ref().unwrap_or(&block.path);
                if let Some(path) = header(content) {
                    unused.insert(path.clone());
                    unused_table = Some(path);
                } else if let Some(key) = setting(content) {
                    let key = below(table, &key);
                    unused.insert(key.clone());
                    block.settings.push((key, end));
                } else {
                    above = above.or(Some(block.end));
                    block.end = end;
                    continue;
                }
                above = None;
                block.end = end;
            } else if content.starts_with('[') {
                if let Some(end) = above.take() {
                    block.end = end;
                }
                unused_table = None;
                blocks.push(Block {
                    path: header(content).unwrap_or_default(),
                    head: end,
                    end,
                    settings: Vec::new(),
                });
            } else {
                above = None;
                while let Some(leaf) = leaves.get(next_leaf).filter(|leaf| leaf.start < end) {
                    next_leaf += 1;
                    value_end = leaf.end;
                    block.settings.push((leaf.key.clone(), end));
                }
                block.end = end;
            }
        }
        Some(Self {
            text,
            newline: if text.contains("\r\n") { "\r\n" } else { "\n" },
            leaves,
            blocks,
            unused,
        })
    }

    /// The settings of a table that the file neither has nor has commented out.
    fn missing<'p>(&self, part: &'p Part) -> Vec<&'p Entry> {
        if part.is_whole {
            let is_there = self.names(&part.path) || self.unused.contains(&part.path);
            return if is_there {
                Vec::new()
            } else {
                part.entries.iter().collect()
            };
        }
        let is_missing = |entry: &&Entry| {
            let key = part.key(entry);
            !self.names(&key) && !self.unused.contains(&key)
        };
        part.entries.iter().filter(is_missing).collect()
    }

    /// Whether the file has a value or table with this key, or a value where its table would be.
    fn names(&self, key: &str) -> bool {
        let has = |leaf: &Leaf| {
            is_within(&leaf.key, key) || !leaf.is_empty_table && is_within(key, &leaf.key)
        };
        self.leaves.iter().any(has)
    }

    /// The block of a table.
    fn block(&self, table: &str) -> Option<usize> {
        self.blocks.iter().position(|block| block.path == table)
    }

    /// The block that sets values of a table by keys such as `trace.max-range`, and where the
    /// last of them ends. Such a table must not get a header.
    fn dotted(&self, table: &str) -> Option<(usize, usize)> {
        self.blocks.iter().enumerate().find_map(|(index, block)| {
            if is_within(&block.path, table) {
                return None;
            }
            let is_used = |key: &str| is_within(key, table) && !self.unused.contains(key);
            let last = block.settings.iter().rfind(|(key, _)| is_used(key));
            last.map(|&(_, end)| (index, end))
        })
    }

    /// The place behind the nearest setting that stands before this one in the shipped file.
    fn after_earlier(&self, block: usize, part: &Part, entry: &Entry) -> Option<usize> {
        let earlier = part.entries.iter().take_while(|other| *other != entry);
        let mut keys: Vec<_> = earlier.map(|other| part.key(other)).collect();
        if part.path.is_empty() {
            keys.insert(0, VERSION_KEY.to_owned());
        }
        let settings = &self.blocks[block].settings;
        let end = |key: &String| settings.iter().rfind(|(other, _)| is_within(other, key));
        keys.iter().rev().find_map(end).map(|&(_, end)| end)
    }

    fn end_of(&self, block: usize) -> usize {
        self.blocks[block].end
    }

    /// The place of a new table: behind the nearest one that stands before it in the shipped file,
    /// and behind what an admin has added to that, such as another group of limits.
    fn end_before(&self, index: usize, shipped: &[Part]) -> usize {
        let mut earlier = shipped[..index].iter().rev();
        let block = earlier.find_map(|part| self.block(&part.path));
        let mut block = block.unwrap_or(0);
        let family = |path: &str| path.split('.').next().map(str::to_owned);
        while let Some(next) = self.blocks.get(block + 1) {
            let is_shipped = shipped.iter().any(|part| part.path == next.path);
            if is_shipped || family(&next.path) != family(&self.blocks[block].path) {
                break;
            }
            block += 1;
        }
        self.end_of(block)
    }
}

/// The table of a line such as `[a.b]`.
fn header(line: &str) -> Option<String> {
    line.starts_with('[').then(|| only_key(line)).flatten()
}

/// The key of a line such as `a.b = 5`, whatever stands behind the sign.
fn setting(line: &str) -> Option<String> {
    let signs = line.match_indices('=');
    signs
        .map(|(at, _)| at)
        .find_map(|at| only_key(&format!("{}= 0", &line[..at])))
}

/// The key of the only value or table of a text.
fn only_key(text: &str) -> Option<String> {
    let mut table = DeTable::parse(text).ok()?.into_inner();
    let mut path = String::new();
    loop {
        let mut entries = table.into_iter();
        let Some((key, value)) = entries.next() else {
            return (!path.is_empty()).then_some(path);
        };
        path = below(&path, key.get_ref());
        match value.into_inner() {
            DeValue::Table(next) => table = next,
            _ => return Some(path),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Id, Section, Switch, Whole};
    use super::*;
    use crate::settings;

    settings! {
        /// Food for the animals.
        struct Food {
            /// Portions a day.
            portions: u8 = 3 => Whole(1, 9),
            /// Whether there are sweets.
            sweets: bool = false => Switch,
        }
    }

    settings! {
        /// What they drink.
        struct Drinks {
            /// From where.
            source: String = "minecraft:water".to_owned() => Id,
        }
    }

    settings! {
        /// Settings of the zoo.
        struct Zoo {
            /// Whether it is open.
            is_open: bool = true => Switch,
            /// Visitors at once.
            visitors: u8 = 9 => Whole(0, 99),
            food: Food,
            drinks: Drinks,
        }
    }

    fn added(text: &str) -> Option<(Vec<String>, String)> {
        let missing = missing(text, &Zoo::default().parts(""))?;
        Some((missing.keys, missing.text.expect("fits")))
    }

    #[test]
    fn new_settings_come_where_the_shipped_file_has_them() {
        let old = "# My zoo!\nconfig-version = 1\nis-open   =  false # winter\n\n\
            # Mine.\n[food]\nsweets = true\n";
        let (keys, text) = added(old).unwrap();
        assert_eq!(keys, ["visitors", "food.portions", "drinks.source"]);
        assert_eq!(
            text,
            "# My zoo!\nconfig-version = 1\nis-open   =  false # winter\n\n\
            # Visitors at once.\nvisitors = 9\n\n\
            # Mine.\n[food]\n# Portions a day.\nportions = 3\nsweets = true\n\n\
            # What they drink.\n[drinks]\n# From where.\nsource = \"minecraft:water\"\n"
        );
        let (zoo, problems) = Zoo::parse("", &text);
        assert_eq!(
            (zoo.is_open, zoo.food.sweets, problems),
            (false, true, vec![])
        );
        assert!(added(&text).is_none(), "nothing is added twice");
    }

    #[test]
    fn a_file_of_any_form_keeps_its_lines_and_gets_every_setting_once() {
        let forms = [
            "",
            "\u{feff}is-open = false",
            "is-open = false\r\n[food]\r\nsweets = true",
            "food.sweets = true\nis-open = false",
            "food = { sweets = true }",
            "[drinks]\nsource = 'honey'\n[food]",
            "visitors = [\n  1,\n  # is-open = 3\n]\n\n\n[food] # x\n\n",
            "unknown = '''\n[food]\n'''\n[other.table]\na = 1",
            "\"is-open\" = false\n['food']\n\"portions\" = 2",
        ];
        for old in forms {
            let (keys, text) = added(old).unwrap_or_else(|| panic!("nothing missing in {old:?}"));
            let mut lines = text.lines();
            let is_kept = old.lines().all(|line| lines.any(|new| new == line));
            assert!(is_kept, "{old:?} became {text:?}");
            assert_eq!(old.contains("\r\n"), text.contains("\r\n"));
            assert!(!text.replace("\r\n", "").contains('\r'));
            assert!(!keys.is_empty() && added(&text).is_none(), "{text:?}");
        }
    }

    #[test]
    fn dotted_keys_stay_in_front_of_new_tables() {
        let entry = |name| Entry::new(name, "", "5".to_owned());
        let shipped = [
            Part::new("food", "", vec![entry("a")]),
            Part::new("drinks", "", vec![entry("a"), entry("b")]),
        ];
        let new = missing("drinks.a = 1\n", &shipped).unwrap();
        let text = "drinks.a = 1\ndrinks.b = 5\n\n[food]\na = 5\n";
        assert_eq!(new.text.as_deref(), Some(text));
    }

    #[test]
    fn what_is_commented_out_or_no_toml_stays_so() {
        let old =
            "# is-open = true\n#visitors = 5\n[food]\n#portions = 1\n# sweets = 1\n#[drinks]\n";
        let old = format!("{old}#source = 'honey'\n");
        assert!(added(&old).is_none());
        assert!(added("is-open = ").is_none());
    }

    fn changed_to(old: &str, change: impl FnOnce(&mut Zoo)) -> Changed {
        let mut zoo = Zoo::default();
        change(&mut zoo);
        changed(old, &Zoo::default().parts(""), &zoo.parts("")).unwrap()
    }

    #[test]
    fn changed_values_replace_the_old_ones_and_nothing_else() {
        let change = |zoo: &mut Zoo| {
            zoo.is_open = false;
            zoo.food.portions = 5;
            zoo.drinks.source = "minecraft:honey".to_owned();
        };
        let old = "# Mine.\nis-open  = true # summer\n[food]\n# portions = 1\nsweets = true\n";
        let new = changed_to(old, change);
        assert_eq!(
            (new.text.as_str(), new.left),
            (
                "# Mine.\nis-open  = false # summer\n[food]\n# Portions a day.\n\
                portions = 5\n# portions = 1\nsweets = true\n\n\
                # What they drink.\n[drinks]\n# From where.\nsource = \"minecraft:honey\"\n",
                vec![]
            )
        );
        assert_eq!(changed_to(&new.text, change).text, new.text);
        // A new file has only them.
        let text = changed_to("", |zoo| zoo.visitors = 5).text;
        assert_eq!(text, "# Visitors at once.\nvisitors = 5\n");

        for old in [
            "food.sweets = true",
            "food.portions = 1",
            "['food']\n\"portions\" = 2",
        ] {
            let new = changed_to(old, change);
            let (zoo, problems) = Zoo::parse("", &new.text);
            assert_eq!((zoo.food.portions, new.left, problems), (5, vec![], vec![]));
        }
    }

    #[test]
    fn a_new_table_does_not_take_what_follows_it() {
        let (_, text) = added("drinks.source = 'honey'\nvisitors = 1\nfood.sweets = true").unwrap();
        let (zoo, problems) = Zoo::parse("", &text);
        assert_eq!((zoo.food.portions, problems), (3, vec![]), "{text}");
        let new = changed_to("drinks.source = 'milk'", |zoo| {
            zoo.food.portions = 5;
            zoo.visitors = 5;
            zoo.drinks.source = "minecraft:honey".to_owned();
        });
        let (zoo, problems) = Zoo::parse("", &new.text);
        assert_eq!((zoo.food.portions, zoo.visitors), (5, 5), "{}", new.text);
        assert_eq!((new.left, problems), (vec![], vec![]));
        assert_eq!(zoo.drinks.source, "minecraft:honey");
    }

    #[test]
    fn changes_that_fit_nowhere_are_named() {
        let old = "food = { sweets = true }\n";
        let new = changed_to(old, |zoo| {
            zoo.food.portions = 5;
            zoo.visitors = 5;
        });
        assert_eq!(new.left, ["food.portions"]);
        assert_eq!(Zoo::parse("", &new.text).0.visitors, 5);
        assert!(new.text.contains(old));
        assert!(changed("is-open = ", &[], &[]).is_none());
    }

    #[test]
    fn a_table_with_free_names_comes_only_as_a_whole() {
        let entry = |name| Entry::new(name, "A vein.", "5".to_owned());
        let part = Part::new("ores", "Ores.\n", vec![entry("coal"), entry("iron")]);
        let shipped = [part.only_together()];
        for old in ["[ores]\nclay = 3\n", "[ores]\n", "#[ores]\n"] {
            assert!(missing(old, &shipped).is_none(), "{old:?}");
        }
        let new = missing("a = 1\n", &shipped).unwrap();
        assert_eq!(new.keys, ["ores"]);
        let text = "a = 1\n\n# Ores.\n[ores]\n# A vein.\ncoal = 5\n# A vein.\niron = 5\n";
        assert_eq!(new.text.as_deref(), Some(text));
    }
}
