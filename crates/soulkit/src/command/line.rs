//! Splits a typed line at spaces, except inside quotes and, if the plugin wants it, brackets.

use std::borrow::Cow;

/// Which characters besides quotes keep spaces together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Brackets {
    /// None: a bracket is a character like any other.
    #[default]
    Plain,
    /// Everything between `(`, `[`, `{` and their counterparts, as in `box[a=1, b=2]` or
    /// `{name: "x"}`. A `{` right before a `[` opens nothing, since no list of names begins so.
    Together,
}

/// A piece of a line between spaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token<'a> {
    /// Where it starts in the line, in bytes.
    pub start: usize,
    /// As typed, with quotes and backslashes.
    pub raw: &'a str,
    /// Where in the line a quote or bracket opens that never closes.
    pub open: Option<usize>,
    /// Whether quotes and backslashes are plain characters: the rest of a line.
    pub verbatim: bool,
    /// Which brackets the line was split with.
    pub brackets: Brackets,
}

impl<'a> Token<'a> {
    /// Where it ends in the line.
    pub const fn end(&self) -> usize {
        self.start + self.raw.len()
    }

    /// The meaning of what was typed: without quotes around the whole piece, and without the
    /// backslashes outside of brackets and other quotes. Those inside belong to whoever reads
    /// the brackets.
    pub fn text(&self) -> Cow<'a, str> {
        if self.verbatim || !self.raw.contains(['\\', '"', '\'']) {
            return Cow::Borrowed(self.raw);
        }
        Cow::Owned(self.kept().map(|(_, c)| c).collect())
    }

    /// The place in the line of a byte of [`text`](Self::text).
    pub fn place(&self, offset: usize) -> usize {
        if let Cow::Borrowed(text) = self.text() {
            return self.start + offset.min(text.len());
        }
        let mut passed = 0;
        for (at, c) in self.kept() {
            if passed >= offset {
                return self.start + at;
            }
            passed += c.len_utf8();
        }
        self.end()
    }

    /// The characters that count, with their places in `raw`.
    fn kept(&self) -> impl Iterator<Item = (usize, char)> + use<'a> {
        let quoted = quoted(self.raw);
        let mut scan = Scan::new(self.brackets);
        let last = self.raw.len().saturating_sub(1);
        self.raw.char_indices().filter(move |&(at, c)| {
            if quoted {
                let escape = !scan.escaped && c == '\\';
                scan.escaped = escape;
                return at != 0 && at != last && !escape;
            }
            let outside = scan.outside();
            let escape = !scan.escaped && c == '\\';
            scan.next(at, c, None);
            !(escape && outside)
        })
    }
}

/// Whether one pair of quotes encloses the whole piece.
fn quoted(raw: &str) -> bool {
    let mut chars = raw.char_indices();
    let Some((_, quote @ ('"' | '\''))) = chars.next() else {
        return false;
    };
    let mut escaped = false;
    for (at, c) in chars {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote {
            return at + 1 == raw.len();
        }
    }
    false
}

/// Knows after each character whether the next one is inside quotes or brackets.
#[derive(Clone, Copy, Debug, Default)]
struct Scan {
    brackets: Brackets,
    quote: Option<char>,
    depth: usize,
    escaped: bool,
    before: Option<char>,
    opened: usize,
}

impl Scan {
    fn new(brackets: Brackets) -> Self {
        Self {
            brackets,
            ..Self::default()
        }
    }

    const fn outside(&self) -> bool {
        self.quote.is_none() && self.depth == 0
    }

    fn next(&mut self, at: usize, c: char, after: Option<char>) {
        let before = self.before.replace(c);
        if std::mem::take(&mut self.escaped) {
            return;
        }
        if c == '\\' {
            self.escaped = true;
        } else if let Some(quote) = self.quote {
            if c == quote {
                self.quote = None;
            }
        } else {
            let outside = self.outside();
            match c {
                // In the middle of a word it is an apostrophe.
                '"' | '\'' if !before.is_some_and(char::is_alphanumeric) => self.quote = Some(c),
                _ if self.brackets == Brackets::Plain => {}
                '{' if after == Some('[') => {}
                '(' | '[' | '{' => self.depth += 1,
                ')' | ']' | '}' => self.depth = self.depth.saturating_sub(1),
                _ => {}
            }
            if outside && !self.outside() {
                self.opened = at;
            }
        }
    }
}

/// The pieces of a line.
///
/// ```
/// use soulkit::command::line::{Brackets, split};
///
/// let texts = |brackets| -> Vec<_> {
///     let pieces = split("'my house' f(1 2)", brackets);
///     pieces.iter().map(|piece| piece.text().into_owned()).collect()
/// };
/// assert_eq!(texts(Brackets::Plain), ["my house", "f(1", "2)"]);
/// assert_eq!(texts(Brackets::Together), ["my house", "f(1 2)"]);
/// ```
pub fn split(line: &str, brackets: Brackets) -> Vec<Token<'_>> {
    let token = |start: usize, end: usize, open| Token {
        start,
        raw: line.get(start..end).unwrap_or_default(),
        open,
        verbatim: false,
        brackets,
    };
    let mut tokens = Vec::new();
    let mut scan = Scan::new(brackets);
    let mut start = None;
    let mut chars = line.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if c.is_whitespace() && scan.outside() && !scan.escaped {
            if let Some(start) = start.take() {
                tokens.push(token(start, at, None));
                scan = Scan::new(brackets);
            }
            continue;
        }
        start.get_or_insert(at);
        scan.next(at, c, chars.peek().map(|&(_, c)| c));
    }
    if let Some(start) = start {
        let open = (!scan.outside()).then_some(scan.opened);
        tokens.push(token(start, line.len(), open));
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(line: &str) -> Vec<Token<'_>> {
        super::split(line, Brackets::Together)
    }

    fn texts(line: &str) -> Vec<String> {
        split(line).iter().map(|t| t.text().into_owned()).collect()
    }

    #[test]
    fn spaces_in_quotes_and_brackets_do_not_separate() {
        assert_eq!(texts("  stone  -a 5 "), ["stone", "-a", "5"]);
        assert_eq!(texts(r#""my house" 'b c'"#), ["my house", "b c"]);
        assert_eq!(texts("#a[b, c] (x + 1) y"), ["#a[b, c]", "(x + 1)", "y"]);
        assert_eq!(
            texts(r#"oak_sign{Text1:"a } b"} x"#),
            [r#"oak_sign{Text1:"a } b"}"#, "x"]
        );
    }

    #[test]
    fn plain_brackets_are_characters_like_any_other() {
        let tokens = super::split(r"home(1 a\ [b 'c d'", Brackets::Plain);
        let texts: Vec<_> = tokens.iter().map(Token::text).collect();
        assert_eq!(texts, ["home(1", "a [b", "c d"]);
        assert!(tokens.iter().all(|token| token.open.is_none()));
    }

    #[test]
    fn a_brace_before_a_bracket_opens_nothing() {
        assert_eq!(texts("{[1][2] x"), ["{[1][2]", "x"]);
    }

    #[test]
    fn an_apostrophe_in_a_word_is_no_quote() {
        assert_eq!(texts("jack o'lantern x"), ["jack", "o'lantern", "x"]);
    }

    #[test]
    fn a_backslash_takes_the_next_character_literally() {
        assert_eq!(texts(r"my\ house a"), ["my house", "a"]);
        assert_eq!(texts(r#""a\"b\\" c"#), [r#"a"b\"#, "c"]);
        assert_eq!(texts(r#"sign{T:"a\"b"}"#), [r#"sign{T:"a\"b"}"#]);
    }

    #[test]
    fn what_never_closes_is_known() {
        assert_eq!(split("a stone[x b")[1].open, Some(7));
        assert_eq!(split("a 'b c")[1].open, Some(2));
        assert_eq!(split("a) b")[0].open, None);
    }

    #[test]
    fn places_in_the_text_lead_back_to_the_line() {
        let line = r#"x "a\"bc" d\ e"#;
        let tokens = split(line);
        let c = tokens[1].place(tokens[1].text().find('c').unwrap());
        assert_eq!(&line[c..=c], "c");
        let e = tokens[2].place(tokens[2].text().find('e').unwrap());
        assert_eq!(&line[e..=e], "e");
        assert_eq!(tokens[2].place(99), line.len());
    }
}
