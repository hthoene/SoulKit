//! What differs between languages when something is counted: the form of a text that belongs to a
//! number, and how the number is written.
//!
//! A text that counts has a key for each form its language has, `zoo.fed_one` and `zoo.fed_other`.
//! Code names it `fed`, see [`Message::count`](crate::message::Message::count).
//!
//! ```
//! use soulkit::language::{Form, Language};
//!
//! let polish = Language::of("pl_pl");
//! assert_eq!(polish.form(22), Form::Few);
//! assert_eq!(polish.forms(), [Form::One, Form::Few, Form::Many, Form::Other]);
//! assert_eq!(Language::of("de_at").whole(1204), "1\u{a0}204");
//! assert_eq!(Language::of("de").decimal("1204.5"), "1.204,5");
//! ```

/// The forms of a text that counts, as the Unicode CLDR names them. Which numbers a form stands
/// for depends on the language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Form {
    /// None at all, in some languages.
    Zero,
    /// One, in some languages 21 and 31 as well.
    One,
    /// Two.
    Two,
    /// A few, such as 2 to 4.
    Few,
    /// Many, such as 5 to 20.
    Many,
    /// Everything else. Each text that counts has it.
    Other,
}

impl Form {
    /// All of them.
    pub const ALL: [Self; 6] = [
        Self::Zero,
        Self::One,
        Self::Two,
        Self::Few,
        Self::Many,
        Self::Other,
    ];

    /// What stands behind the key of a text in this form.
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Zero => "_zero",
            Self::One => "_one",
            Self::Two => "_two",
            Self::Few => "_few",
            Self::Many => "_many",
            Self::Other => "_other",
        }
    }

    /// The key of a text without its form, and the form.
    pub fn split(key: &str) -> Option<(&str, Self)> {
        let mut found = Self::ALL.into_iter();
        found.find_map(|form| Some((key.strip_suffix(form.suffix())?, form)))
    }
}

/// The name of a language as its file has it, `de` or `pt_br`; `None` if it cannot be one.
pub fn name(text: &str) -> Option<String> {
    let name = text.trim().to_ascii_lowercase();
    let is_part = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric());
    (name.len() <= 16 && name.split('_').all(is_part)).then_some(name)
}

/// How a language counts and writes numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language {
    plural: Plural,
    numbers: Numbers,
}

/// Languages with the same rules for whole numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plural {
    Never,
    One,
    ZeroOrOne,
    /// Millions are "of" something: "un million de blocs".
    OneAndMillions,
    ZeroOrOneAndMillions,
    EastSlavic,
    Polish,
    Czech,
    SouthSlavic,
    Macedonian,
    Slovenian,
    Lithuanian,
    Latvian,
    Romanian,
    Arabic,
    Hebrew,
    Maltese,
    Irish,
    Gaelic,
    Welsh,
    Filipino,
}

/// How numbers are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Numbers {
    group: char,
    point: char,
    /// Whether four digits already have a separator.
    from_four: bool,
    /// Whether groups after the first one have two digits.
    by_two: bool,
}

/// A space at which no line ends. The narrow one some languages prefer is a box in Minecraft's font.
const SPACE: char = '\u{a0}';

impl Numbers {
    const fn new(group: char, point: char) -> Self {
        Self {
            group,
            point,
            from_four: true,
            by_two: false,
        }
    }

    const fn from_five(group: char, point: char) -> Self {
        Self {
            from_four: false,
            ..Self::new(group, point)
        }
    }

    /// `region` is empty for the language alone.
    fn of(language: &str, region: &str) -> Self {
        match (language, region) {
            ("de", "at")
            | (
                "af" | "ast" | "br" | "cs" | "eo" | "fi" | "fr" | "gl" | "kk" | "ky" | "lt" | "nb"
                | "nn" | "no" | "ru" | "sk" | "sv" | "tt" | "uk",
                _,
            ) => Self::new(SPACE, ','),
            ("de", "ch") => Self::new('\'', '.'),
            ("es", "mx") => Self::new(',', '.'),
            ("pt", "pt") => Self::from_five(SPACE, ','),
            ("es", "" | "es") | ("it" | "sl", _) => Self::from_five('.', ','),
            (
                "az" | "bs" | "ca" | "da" | "de" | "el" | "es" | "eu" | "fo" | "hr" | "id" | "is"
                | "lb" | "mk" | "nl" | "pt" | "ro" | "sr" | "tr" | "vi",
                _,
            ) => Self::new('.', ','),
            ("be" | "bg" | "et" | "hu" | "hy" | "ka" | "lv" | "pl" | "sq", _) => {
                Self::from_five(SPACE, ',')
            }
            ("hi" | "ta", _) => Self {
                by_two: true,
                ..Self::new(',', '.')
            },
            _ => Self::new(',', '.'),
        }
    }

    fn write(self, whole: &str) -> String {
        let mut out = String::with_capacity(whole.len() * 2);
        let is_grouped = whole.len() > if self.from_four { 3 } else { 4 };
        for (at, digit) in whole.chars().enumerate() {
            let left = whole.len() - at;
            let size = if self.by_two { 2 } else { 3 };
            let is_edge = left >= 3 && (left - 3).is_multiple_of(size);
            if is_grouped && at > 0 && is_edge {
                out.push(self.group);
            }
            out.push(digit);
        }
        out
    }
}

impl Language {
    /// English, for the console and for whoever's language nobody knows.
    pub const ENGLISH: Self = Self {
        plural: Plural::One,
        numbers: Numbers::new(',', '.'),
    };

    /// The language of a client, `de_at`, or of a file, `de`. One without rules here counts as
    /// English does, Breton and Cornish among them.
    pub fn of(locale: &str) -> Self {
        let (language, region) = locale.split_once('_').unwrap_or((locale, ""));
        Self {
            plural: Plural::of(language, region),
            numbers: Numbers::of(language, region),
        }
    }

    /// The form of a text for this many.
    pub fn form(self, count: u64) -> Form {
        self.plural.form(count)
    }

    /// The forms this language has for whole numbers, [`Form::Other`] last.
    pub fn forms(self) -> &'static [Form] {
        self.plural.forms()
    }

    /// A whole number as people write it.
    pub fn whole(self, number: u64) -> String {
        self.numbers.write(&number.to_string())
    }

    /// A number as people write it, given as Rust does: `-1204.5`.
    pub fn decimal(self, number: &str) -> String {
        let (sign, number) = match number.strip_prefix('-') {
            Some(number) => ("-", number),
            None => ("", number),
        };
        let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
        if !whole.bytes().all(|digit| digit.is_ascii_digit()) {
            // Not finite.
            return format!("{sign}{number}");
        }
        let whole = self.numbers.write(whole);
        if fraction.is_empty() {
            format!("{sign}{whole}")
        } else {
            format!("{sign}{whole}{}{fraction}", self.numbers.point)
        }
    }

    /// The same language with numbers as `other` writes them.
    #[must_use]
    pub const fn with_numbers_of(self, other: Self) -> Self {
        Self {
            numbers: other.numbers,
            ..self
        }
    }
}

impl Plural {
    fn of(language: &str, region: &str) -> Self {
        match language {
            "id" | "ig" | "ja" | "jbo" | "ko" | "lo" | "lzh" | "ms" | "my" | "sah" | "th"
            | "tok" | "yo" | "zh" | "zlm" => Self::Never,
            "fa" | "hi" | "hy" | "kab" | "kn" | "vi" => Self::ZeroOrOne,
            "ca" | "es" | "gl" | "it" | "vec" => Self::OneAndMillions,
            "pt" if region == "pt" => Self::OneAndMillions,
            "fr" | "pt" => Self::ZeroOrOneAndMillions,
            "be" | "ru" | "uk" => Self::EastSlavic,
            "pl" => Self::Polish,
            "cs" | "sk" => Self::Czech,
            "bs" | "hr" | "sr" => Self::SouthSlavic,
            "is" | "mk" => Self::Macedonian,
            "sl" => Self::Slovenian,
            "lt" => Self::Lithuanian,
            "lv" => Self::Latvian,
            "ro" => Self::Romanian,
            "ar" => Self::Arabic,
            "he" => Self::Hebrew,
            "mt" => Self::Maltese,
            "ga" => Self::Irish,
            "gd" => Self::Gaelic,
            "cy" => Self::Welsh,
            "fil" | "tl" => Self::Filipino,
            _ => Self::One,
        }
    }

    fn form(self, n: u64) -> Form {
        let (last, last_two) = (n % 10, n % 100);
        let is_million = n != 0 && n.is_multiple_of(1_000_000);
        // 1, 21, 31 but not 11; 2 to 4, 22 to 24 but not 12 to 14.
        let is_one = last == 1 && last_two != 11;
        let is_few = matches!(last, 2..=4) && !matches!(last_two, 12..=14);
        match self {
            Self::One | Self::OneAndMillions if n == 1 => Form::One,
            Self::ZeroOrOne | Self::ZeroOrOneAndMillions if n <= 1 => Form::One,
            Self::OneAndMillions | Self::ZeroOrOneAndMillions if is_million => Form::Many,
            Self::EastSlavic | Self::SouthSlavic | Self::Macedonian if is_one => Form::One,
            Self::EastSlavic | Self::SouthSlavic if is_few => Form::Few,
            Self::EastSlavic => Form::Many,
            Self::Polish => match n {
                1 => Form::One,
                _ if is_few => Form::Few,
                _ => Form::Many,
            },
            Self::Czech => match n {
                1 => Form::One,
                2..=4 => Form::Few,
                _ => Form::Other,
            },
            Self::Slovenian => match last_two {
                1 => Form::One,
                2 => Form::Two,
                3 | 4 => Form::Few,
                _ => Form::Other,
            },
            Self::Lithuanian => match last {
                _ if matches!(last_two, 11..=19) => Form::Other,
                1 => Form::One,
                2..=9 => Form::Few,
                _ => Form::Other,
            },
            Self::Latvian => match last {
                0 => Form::Zero,
                _ if matches!(last_two, 11..=19) => Form::Zero,
                1 => Form::One,
                _ => Form::Other,
            },
            Self::Romanian => match n {
                1 => Form::One,
                0 => Form::Few,
                _ if matches!(last_two, 1..=19) => Form::Few,
                _ => Form::Other,
            },
            Self::Arabic => match n {
                0 => Form::Zero,
                1 => Form::One,
                2 => Form::Two,
                _ if matches!(last_two, 3..=10) => Form::Few,
                _ if last_two >= 11 => Form::Many,
                _ => Form::Other,
            },
            Self::Hebrew => match n {
                1 => Form::One,
                2 => Form::Two,
                _ => Form::Other,
            },
            Self::Maltese => match n {
                1 => Form::One,
                2 => Form::Two,
                0 => Form::Few,
                _ if matches!(last_two, 3..=10) => Form::Few,
                _ if matches!(last_two, 11..=19) => Form::Many,
                _ => Form::Other,
            },
            Self::Irish => match n {
                1 => Form::One,
                2 => Form::Two,
                3..=6 => Form::Few,
                7..=10 => Form::Many,
                _ => Form::Other,
            },
            Self::Gaelic => match n {
                1 | 11 => Form::One,
                2 | 12 => Form::Two,
                3..=10 | 13..=19 => Form::Few,
                _ => Form::Other,
            },
            Self::Welsh => match n {
                0 => Form::Zero,
                1 => Form::One,
                2 => Form::Two,
                3 => Form::Few,
                6 => Form::Many,
                _ => Form::Other,
            },
            Self::Filipino if matches!(n, 1..=3) || !matches!(last, 4 | 6 | 9) => Form::One,
            _ => Form::Other,
        }
    }

    const fn forms(self) -> &'static [Form] {
        use Form::{Few, Many, One, Other, Two, Zero};
        match self {
            Self::Never => &[Other],
            Self::One | Self::ZeroOrOne | Self::Macedonian | Self::Filipino => &[One, Other],
            Self::OneAndMillions | Self::ZeroOrOneAndMillions => &[One, Many, Other],
            Self::EastSlavic | Self::Polish => &[One, Few, Many, Other],
            Self::Czech | Self::SouthSlavic | Self::Lithuanian | Self::Romanian => {
                &[One, Few, Other]
            }
            Self::Slovenian | Self::Gaelic => &[One, Two, Few, Other],
            Self::Latvian => &[Zero, One, Other],
            Self::Hebrew => &[One, Two, Other],
            Self::Maltese | Self::Irish => &[One, Two, Few, Many, Other],
            Self::Arabic | Self::Welsh => &[Zero, One, Two, Few, Many, Other],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_group_of_languages_counts_as_it_does() {
        // The forms of 0, 1, 2, 3, 5, 11, 21, 22, 100, 101, 103, 1000000 by their first letters,
        // with `w` for two.
        let expected = [
            ("ja_jp", "oooooooooooo"),
            ("en_us", "o1oooooooooo"),
            ("fa_ir", "11oooooooooo"),
            ("es_es", "o1ooooooooom"),
            ("pt_pt", "o1ooooooooom"),
            ("pt_br", "11ooooooooom"),
            ("fr", "11ooooooooom"),
            ("ru_ru", "m1ffmm1fm1fm"),
            ("pl_pl", "m1ffmmmfmmfm"),
            ("cs_cz", "o1ffoooooooo"),
            ("sr_sp", "o1ffoo1fo1fo"),
            ("mk_mk", "o1oooo1oo1oo"),
            ("sl_si", "o1wfooooo1fo"),
            ("lt_lt", "o1fffo1fo1fo"),
            ("lv_lv", "z1oooz1oz1oz"),
            ("ro_ro", "f1ffffoooffo"),
            ("ar_sa", "z1wffmmmoofo"),
            ("he_il", "o1wooooooooo"),
            ("mt_mt", "f1wffmoooofo"),
            ("ga_ie", "o1wffooooooo"),
            ("gd_gb", "o1wff1oooooo"),
            ("cy_gb", "z1wfoooooooo"),
            ("fil_ph", "111111111111"),
        ];
        let counts = [0, 1, 2, 3, 5, 11, 21, 22, 100, 101, 103, 1_000_000];
        for (locale, expected) in expected {
            let language = Language::of(locale);
            let letter = |form| match form {
                Form::Zero => 'z',
                Form::One => '1',
                Form::Two => 'w',
                Form::Few => 'f',
                Form::Many => 'm',
                Form::Other => 'o',
            };
            let found: String = counts.map(|n| letter(language.form(n))).iter().collect();
            assert_eq!(found, expected, "{locale}");
            // No form is asked for that a file need not have, and none that nobody uses.
            for form in Form::ALL {
                let mut some = (0..200).chain([1_000_000]);
                let is_used = some.any(|n| language.form(n) == form);
                let is_named = language.forms().contains(&form);
                assert!(
                    is_named == is_used || form == Form::Other,
                    "{locale} {form:?}"
                );
            }
            assert_eq!(language.forms().last(), Some(&Form::Other));
        }
    }

    #[test]
    fn numbers_look_as_they_do_in_each_country() {
        let shown = |locale: &str| {
            let language = Language::of(locale);
            [1204, 1_234_567].map(|n| language.whole(n)).join(" ")
        };
        assert_eq!(shown("en_gb"), "1,204 1,234,567");
        assert_eq!(shown("de_de"), "1.204 1.234.567");
        assert_eq!(shown("de_ch"), "1'204 1'234'567");
        assert_eq!(shown("fr_ca"), "1\u{a0}204 1\u{a0}234\u{a0}567");
        assert_eq!(shown("es_es"), "1204 1.234.567");
        assert_eq!(shown("es_ar"), "1.204 1.234.567");
        assert_eq!(shown("hi_in"), "1,204 12,34,567");
        let english = |number| Language::ENGLISH.decimal(number);
        assert_eq!(english("-1204.50"), "-1,204.50");
        assert_eq!(["7", "NaN", "-inf"].map(english), ["7", "NaN", "-inf"]);
        assert_eq!(Language::of("nl").decimal("0.5"), "0,5");
        assert_eq!(
            [0, 999, u64::MAX]
                .map(|n| Language::ENGLISH.whole(n))
                .concat(),
            "099918,446,744,073,709,551,615"
        );
    }
}
