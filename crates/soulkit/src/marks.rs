//! What the patterns of language files say about how a text looks: backticks around what can be
//! typed, and the first sentence of a refusal, which is its reason.
//!
//! ```
//! use soulkit::marks::{Piece, pieces, reason};
//!
//! let pattern = "Type `/zoo` for more.";
//! let typed = |piece| matches!(piece, Piece::Typed("/zoo"));
//! assert_eq!(pieces(pattern).filter(|&piece| typed(piece)).count(), 1);
//!
//! let (why, way_out) = reason("There is no animal %s. Try %s.").unwrap();
//! assert_eq!((why.as_str(), way_out.as_str()), ("There is no animal %1$s.", " Try %2$s."));
//! ```

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::message::fill;

/// A part of a pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece<'a> {
    /// Text.
    Text(&'a str),
    /// What stood between two backticks: something to type as it is.
    Typed(&'a str),
    /// A dot with a space on both sides, which separates parts of a line.
    Dot,
}

/// A dot between parts of a line.
pub const DOT: &str = " · ";

/// The parts of a pattern. A backtick without a second one is text.
pub fn pieces(pattern: &str) -> impl Iterator<Item = Piece<'_>> {
    let dotted = |text| {
        let parts = str::split(text, DOT).enumerate();
        parts.flat_map(|(at, part)| [(at > 0).then_some(Piece::Dot), Some(Piece::Text(part))])
    };
    typed_or_not(pattern).flat_map(move |piece| match piece {
        Piece::Text(text) => dotted(text).flatten().collect(),
        piece => vec![piece],
    })
}

/// The parts with their dots still in them.
fn typed_or_not(pattern: &str) -> impl Iterator<Item = Piece<'_>> {
    let mut rest = pattern;
    let mut typed = None;
    std::iter::from_fn(move || {
        if let Some(typed) = typed.take() {
            return Some(Piece::Typed(typed));
        }
        if rest.is_empty() {
            return None;
        }
        let marked = rest.split_once('`').and_then(|(before, after)| {
            let (inner, after) = after.split_once('`')?;
            (!inner.is_empty()).then_some((before, inner, after))
        });
        let Some((before, inner, after)) = marked else {
            return Some(Piece::Text(std::mem::take(&mut rest)));
        };
        rest = after;
        typed = Some(inner);
        Some(Piece::Text(before))
    })
}

/// The pattern without its backticks.
pub fn without(pattern: &str) -> Cow<'_, str> {
    if !pattern.contains('`') {
        return Cow::Borrowed(pattern);
    }
    let pieces = pieces(pattern).map(|piece| match piece {
        Piece::Text(text) | Piece::Typed(text) => text,
        Piece::Dot => DOT,
    });
    pieces.collect::<String>().into()
}

/// The first sentence of a pattern and all that follows with the space before it, both with
/// numbered arguments (`%1$s`). `None` if there is only one sentence.
pub fn reason(pattern: &str) -> Option<(String, String)> {
    end_of_sentence(pattern)?;
    let pattern = numbered(pattern);
    let (first, rest) = pattern.split_at(end_of_sentence(&pattern)?);
    Some((first.to_owned(), rest.to_owned()))
}

/// Where the first sentence ends, if another one follows it.
fn end_of_sentence(pattern: &str) -> Option<usize> {
    pattern
        .match_indices(['.', '?', '!', '。'])
        .find_map(|(at, sign)| {
            let end = at + sign.len();
            let rest = &pattern[end..];
            if sign == "。" {
                return (!rest.is_empty()).then_some(end);
            }
            let next = rest.strip_prefix(' ')?.trim_start().chars().next()?;
            // Not behind an abbreviation.
            (!next.is_lowercase()).then_some(end)
        })
}

/// Whether there are arguments between backticks. Taken out of the pattern, they would no longer
/// count as the ones they are.
pub fn has_typed_arguments(pattern: &str) -> bool {
    let has_some = |typed: &str| typed.replace("%%", "").contains('%');
    pattern.contains('`')
        && pieces(pattern).any(|piece| matches!(piece, Piece::Typed(typed) if has_some(typed)))
}

/// Which arguments a pattern takes, the first one as 0. `None` if a `%` in it stands for nothing:
/// then Minecraft shows the pattern as it is written.
pub fn arguments(pattern: &str) -> Option<BTreeSet<usize>> {
    let mut found = BTreeSet::new();
    let (mut rest, mut next) = (pattern, 0);
    while let Some((_, after)) = rest.split_once('%') {
        rest = if let Some(tail) = after.strip_prefix('%') {
            tail
        } else if let Some(tail) = after.strip_prefix('s') {
            found.insert(next);
            next += 1;
            tail
        } else {
            let (number, tail) = after.split_once("$s")?;
            found.insert(number.parse::<usize>().ok()?.checked_sub(1)?);
            tail
        };
    }
    Some(found)
}

/// The pattern with a number for each argument.
pub fn numbered(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    // `fill` turns two signs into one.
    let pattern = pattern.replace("%%", "%%%%");
    fill(&pattern, &mut out, &mut |index, out| {
        // Writing to a string cannot fail.
        let _ = write!(out, "%{}$s", index + 1);
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_ends_before_the_next_one() {
        assert_eq!(reason("Not a number, e.g. a word: %s."), None);
        assert_eq!(reason("Type 1.5 or config.toml."), None);
        let (why, rest) = reason("At most 5%% of %2$s. `%s` is 100%%.").unwrap();
        assert_eq!(
            (why.as_str(), rest.as_str()),
            ("At most 5%% of %2$s.", " `%1$s` is 100%%.")
        );
        assert!(reason("这里没有。请输入").is_some());
    }

    #[test]
    fn a_pattern_says_which_arguments_it_takes() {
        assert_eq!(arguments("%s of %3$s, 5 %%"), Some(BTreeSet::from([0, 2])));
        for wrong in ["100 % of %s", "%", "%0$s", "%d"] {
            assert_eq!(arguments(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_single_backtick_is_text() {
        assert_eq!(without("a ` b"), "a ` b");
        assert_eq!(without("`a` and `b`` c"), "a and b` c");
        let pieces: Vec<_> = pieces("`a`b").collect();
        assert_eq!(
            pieces,
            [Piece::Text(""), Piece::Typed("a"), Piece::Text("b")]
        );
    }
}
