//! Settings as they describe themselves, turned into blocks and values of a page.

use soulkit::config::{self, Entry, Part, Plain};
use soulkit_api::panel::{Block, Choice, Counts, Mark, Shape};
use soulshale_plugin::calls::Data;

use super::values::{help, title};

/// All settings with their whole keys.
pub(super) fn keys(parts: &[Part]) -> Vec<(String, Entry)> {
    let of = |part: &Part| -> Vec<_> {
        let entries = part.entries.iter();
        entries
            .map(|entry| (part.key(entry), entry.clone()))
            .collect()
    };
    parts.iter().flat_map(of).collect()
}

pub(super) fn shape(of: &config::Shape) -> Shape {
    match of {
        config::Shape::Switch => Shape::yes_no(),
        config::Shape::Whole { from, to, .. } => Shape::whole(*from, *to),
        config::Shape::Decimal { from, to, .. } => Shape::decimal(*from, *to),
        config::Shape::Text {
            least,
            most,
            markup,
            ..
        } => {
            let text = Shape::text(*least, *most);
            markup.map_or_else(|| text.clone(), |markup| text.clone().markup(markup))
        }
        config::Shape::Word { words, .. } => {
            Shape::word(words.iter().map(|word| Choice::new(&**word)))
        }
        config::Shape::Id => Shape::id(None),
        config::Shape::Color => Shape::color(false),
        config::Shape::Style => Shape::color(true),
        config::Shape::List { of, most, .. } => Shape::list(shape(of), *most),
        config::Shape::Table { of, most, .. } => Shape::map(shape(of), *most),
        // Also what a later version of the settings knows.
        _ => Shape::checked(),
    }
}

pub(super) fn is_checked(shape: &config::Shape) -> bool {
    match shape {
        config::Shape::List { of, .. } | config::Shape::Table { of, .. } => is_checked(of),
        shape => self::shape(shape).name() == "checked",
    }
}

pub(super) fn data(plain: Plain) -> Option<Data> {
    Some(match plain {
        Plain::Switch(is) => is.into(),
        Plain::Whole(number) => Data::Int(number),
        Plain::Decimal(number) => number.into(),
        Plain::Text(text) => text.into(),
        Plain::List(all) => Data::List(all.into_iter().map(data).collect::<Option<_>>()?),
        Plain::Table(all) => {
            let one = |(name, one)| Some((name, data(one)?));
            Data::Fields(all.into_iter().map(one).collect::<Option<_>>()?)
        }
        _ => return None,
    })
}

/// A value of the file as the page has it. What only its rule knows stays as it stands there.
pub(super) fn from_toml(shape: &config::Shape, toml: &str) -> Data {
    let known = if is_checked(shape) {
        None
    } else {
        Plain::read(toml).and_then(data)
    };
    known.unwrap_or_else(|| toml.into())
}

pub(super) fn plain(value: &Data) -> Option<Plain> {
    Some(match value {
        Data::Bool(is) => Plain::Switch(*is),
        Data::Int(number) => Plain::Whole(*number),
        Data::Float(number) => Plain::Decimal(*number),
        Data::Text(text) => Plain::Text(text.clone()),
        Data::List(all) => Plain::List(all.iter().map(plain).collect::<Option<_>>()?),
        Data::Fields(all) => {
            let one = |(name, one): (&String, &Data)| Some((name.clone(), plain(one)?));
            Plain::Table(all.iter().map(one).collect::<Option<_>>()?)
        }
        _ => return None,
    })
}

pub(super) fn to_toml(shape: &config::Shape, value: &Data) -> Option<String> {
    match value {
        // As it was sent, and so that no value can be more than one.
        Data::Text(toml) if is_checked(shape) => Some(toml.clone()),
        value => plain(value).map(|plain| plain.write()),
    }
}

/// When a new value counts, if not at once.
pub(super) const fn counts(entry: &Entry) -> Option<Counts> {
    match entry.marks.counts {
        config::Counts::Reload => Some(Counts::Reload),
        config::Counts::Restart => Some(Counts::Restart),
        _ => None,
    }
}

/// The block of a setting, without its default.
pub(super) fn block(key: &str, entry: &Entry) -> Block {
    let marks = &entry.marks;
    let name = marks
        .title
        .map_or_else(|| title(&entry.name), str::to_owned);
    let shape = if is_checked(&entry.shape) {
        Shape::checked()
    } else {
        shape(&entry.shape)
    };
    let mut block = Block::field(key, name, shape).help(help(entry.about));
    // Without one it stays without one, and counts as power.
    block = match marks.mark {
        Some(config::Mark::Normal) => block.mark(Mark::Normal),
        Some(config::Mark::Careful) => block.mark(Mark::Careful),
        Some(config::Mark::Private) => block.mark(Mark::Private),
        Some(config::Mark::Locked) => block.mark(Mark::Locked),
        _ => block,
    };
    if let Some(unit) = marks.unit {
        block = block.unit(unit);
    }
    if let Some(none) = entry.none() {
        block = block.none(from_toml(&entry.shape, none));
    }
    if let Some(counts) = counts(entry) {
        block = block.counts(counts);
    }
    if marks.is_secret {
        block = block.secret();
    }
    block
}

/// The blocks of these settings: a section for each table.
pub(super) fn blocks<'p>(
    parts: impl IntoIterator<Item = &'p Part>,
    block: impl Fn(&str, &Entry) -> Block,
) -> Vec<Block> {
    let mut blocks = Vec::new();
    for part in parts {
        let entries = part.entries.iter();
        let fields = entries.map(|entry| block(&part.key(entry), entry));
        if part.path.is_empty() {
            blocks.extend(fields);
        } else if !part.entries.is_empty() {
            let name = part.path.rsplit('.').next().unwrap_or_default();
            let section = Block::section(&*part.path, title(name), fields);
            blocks.push(section.help(help(part.about)));
        }
    }
    blocks
}
