//! Lengths of time as people type them: `90s`, `2h`, `3d12h`.
//!
//! A command takes one with [`kind::Span`](crate::command::kind::Span), a setting with
//! [`config::Span`](crate::config::Span). [`read`] is for one inside another value. To show one,
//! there are [`Message::span`] and [`Message::ago`].
//!
//! ```
//! use std::time::Duration;
//!
//! use soulkit::span;
//!
//! assert_eq!(span::read("3d12h"), Ok(Duration::from_secs(84 * 3600)));
//! assert!(span::read("90").is_err());
//! ```

use std::time::Duration;

use crate::message::Message;

/// The letter of each unit, and its seconds.
const UNITS: [(char, u64); 6] = [
    ('s', 1),
    ('m', 60),
    ('h', 3600),
    ('d', 86_400),
    ('w', 7 * 86_400),
    ('y', 365 * 86_400),
];

/// Reads numbers with `s`, `m`, `h`, `d`, `w` or `y` behind them, in any order, small letters or
/// capitals. A year has 365 days. The mistake says what to type instead.
///
/// More seconds than a [`Duration`] holds count as the most it holds, so check the limit you need.
pub fn read(text: &str) -> Result<Duration, Message> {
    let wrong = || Message::new("common.not-span");
    let mut seconds = 0_u64;
    let mut rest = text;
    if rest.is_empty() {
        return Err(wrong());
    }
    while !rest.is_empty() {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let (number, behind) = rest.split_at(digits);
        if number.is_empty() {
            return Err(wrong());
        }
        let Some(letter) = behind.chars().next() else {
            return Err(Message::new("common.span.no-unit"));
        };
        let begin = behind.get(..2).unwrap_or_default();
        if begin.eq_ignore_ascii_case("mo") {
            return Err(Message::new("common.span.no-months"));
        }
        let unit = UNITS
            .iter()
            .find(|(unit, _)| letter.eq_ignore_ascii_case(unit));
        let &(_, unit) = unit.ok_or_else(wrong)?;
        // Only digits, so what fails is too large.
        let number = number.parse().unwrap_or(u64::MAX);
        seconds = seconds.saturating_add(unit.saturating_mul(number));
        rest = &behind[1..];
    }
    Ok(Duration::from_secs(seconds))
}

/// The same between two others, both included.
#[cfg(any(feature = "commands", feature = "config"))]
pub(crate) fn within(text: &str, min: Duration, max: Duration) -> Result<Duration, Message> {
    let length = read(text)?;
    if (min..=max).contains(&length) {
        return Ok(length);
    }
    Err(between("common.span.out-of-range", min, max))
}

/// A text about two lengths.
#[cfg(any(feature = "commands", feature = "config"))]
pub(crate) fn between(key: &'static str, min: Duration, max: Duration) -> Message {
    let text = Message::new(key).arg(Message::span(min));
    text.arg(Message::span(max))
}

/// How a typed text can go on: with each unit it does not have yet behind its last number. Without
/// any text, one of each unit.
#[cfg(feature = "commands")]
pub(crate) fn continued(typed: &str) -> impl Iterator<Item = String> {
    let is_open = typed.is_empty() || typed.ends_with(|last: char| last.is_ascii_digit());
    let begin = if typed.is_empty() { "1" } else { typed };
    let units = UNITS.iter().map(|(unit, _)| *unit);
    let new = units.filter(move |&unit| is_open && !typed.to_ascii_lowercase().contains(unit));
    new.map(move |unit| format!("{begin}{unit}"))
}

/// How a file has it, in days and smaller units: `3d12h`.
#[cfg(feature = "config")]
pub(crate) fn write(length: Duration) -> String {
    use std::fmt::Write as _;

    let mut rest = length.as_secs();
    let mut text = String::new();
    for (unit, seconds) in UNITS.into_iter().take(4).rev() {
        if rest >= seconds {
            // Writing into a text never fails.
            let _ = write!(text, "{}{unit}", rest / seconds);
            rest %= seconds;
        }
    }
    if text.is_empty() {
        text += "0s";
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_is_a_sum_of_units() {
        for (text, seconds) in [
            ("0s", 0),
            ("90s", 90),
            ("3d12h", 84 * 3600),
            ("12h3d", 84 * 3600),
            ("1Y2w5m7S", 379 * 86_400 + 307),
            ("1d1d", 2 * 86_400),
            ("99999999999999999999d", u64::MAX),
            ("999999999999999999y", u64::MAX),
        ] {
            assert_eq!(read(text), Ok(Duration::from_secs(seconds)), "{text}");
        }
    }

    #[test]
    fn a_mistake_says_what_helps() {
        for (text, key) in [
            ("", "common.not-span"),
            ("d", "common.not-span"),
            ("3x", "common.not-span"),
            ("3ä", "common.not-span"),
            ("-3d", "common.not-span"),
            ("3 d", "common.not-span"),
            ("1.5h", "common.not-span"),
            ("90", "common.span.no-unit"),
            ("5w3", "common.span.no-unit"),
            ("2mo", "common.span.no-months"),
            ("1d3Months", "common.span.no-months"),
        ] {
            assert_eq!(read(text), Err(Message::new(key)), "{text}");
        }
    }

    #[test]
    fn what_is_written_is_read_again() {
        for (seconds, text) in [
            (0, "0s"),
            (90, "1m30s"),
            (84 * 3600, "3d12h"),
            (365 * 86_400, "365d"),
        ] {
            let length = Duration::from_secs(seconds);
            assert_eq!(write(length), text);
            assert_eq!(read(text), Ok(length));
        }
    }
}
