//! A time as a calendar and a clock show it, for names of files and lines of a log.
//!
//! ```
//! use soulkit::moment::Moment;
//!
//! let at = Moment::of(951_868_799);
//! assert_eq!((at.year, at.month, at.day), (2000, 2, 29));
//! assert_eq!(at.date(), "2000-02-29");
//! assert_eq!(at.to_string(), "2000-02-29 23:59:59");
//! ```

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

const DAY: i64 = 86_400;

/// A time in UTC, or in the time zone whose distance was added before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Moment {
    /// 1970 to 9999. A clock beyond that is wrong anyway.
    pub year: u32,
    /// From 1.
    pub month: u32,
    /// From 1.
    pub day: u32,
    /// From 0 to 23.
    pub hour: u32,
    /// From 0.
    pub minute: u32,
    /// From 0.
    pub second: u32,
    /// The day of the week: Monday is 0.
    pub weekday: u32,
    /// The day of the year, from 0.
    pub day_of_year: u32,
}

const fn is_leap(year: u32) -> bool {
    year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400)
}

impl Moment {
    /// So many seconds after the beginning of 1970.
    pub fn of(seconds: i64) -> Self {
        let small = |number: i64| u32::try_from(number).unwrap_or_default();
        let seconds = seconds.max(0);
        let (mut left, second) = (seconds / DAY, small(seconds % DAY));
        // 1970 began on a Thursday.
        let weekday = small((left + 3) % 7);
        let days = |year| 365 + i64::from(is_leap(year));
        let mut year = 1970;
        while year < 9999 && left >= days(year) {
            left -= days(year);
            year += 1;
        }
        let day_of_year = small(left.min(days(year) - 1));
        let february = 28 + u32::from(is_leap(year));
        let (mut day, mut month) = (day_of_year, 1);
        for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30] {
            if day < length {
                break;
            }
            day -= length;
            month += 1;
        }
        Self {
            year,
            month,
            day: day + 1,
            hour: second / 3600,
            minute: second / 60 % 60,
            second: second % 60,
            weekday,
            day_of_year,
        }
    }

    /// The date alone, such as `2026-12-24`.
    pub fn date(&self) -> String {
        format!("{}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// In UTC.
impl From<SystemTime> for Moment {
    fn from(time: SystemTime) -> Self {
        let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
        Self::of(i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
    }
}

/// `2026-12-24 15:30:00`.
impl fmt::Display for Moment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let date = self.date();
        write!(
            f,
            "{date} {:02}:{:02}:{:02}",
            self.hour, self.minute, self.second
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_those_of_the_calendar() {
        for (day, expected, weekday, day_of_year) in [
            (0, "1970-01-01", 3, 0),
            (59, "1970-03-01", 6, 59),
            (789, "1972-02-29", 1, 59),
            (11_016, "2000-02-29", 1, 59),
            (20_811, "2026-12-24", 3, 357),
            (20_818, "2026-12-31", 3, 364),
            (20_819, "2027-01-01", 4, 0),
        ] {
            for second in [0, DAY - 1] {
                let at = Moment::of(day * DAY + second);
                assert_eq!(at.date(), expected);
                assert_eq!((at.weekday, at.day_of_year), (weekday, day_of_year), "{at}");
            }
        }
        assert_eq!(Moment::of(-5).date(), "1970-01-01");
        assert_eq!(Moment::of(i64::MAX).date(), "9999-12-31");
    }
}
