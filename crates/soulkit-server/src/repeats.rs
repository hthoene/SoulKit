//! What players were told last, so that the same sentence does not fill their chat.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use soulkit::message::Message;

/// So many players are remembered before those whose time is over are looked for.
const FEW: usize = 32;

/// See the module.
#[derive(Debug)]
pub struct Repeats(Mutex<State>);

#[derive(Debug)]
struct State {
    /// How long the same line waits; zero: not at all, and nothing is remembered.
    wait: Duration,
    /// The last line of each player and when it was told. `None` until the first one.
    last: Option<HashMap<u128, (Message, Instant)>>,
    /// Beyond so many, those whose time is over are forgotten.
    most: usize,
}

impl Repeats {
    pub const fn new() -> Self {
        Self(Mutex::new(State {
            wait: Duration::ZERO,
            last: None,
            most: FEW,
        }))
    }

    pub fn set(&self, wait: Duration) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.wait = wait;
        if wait.is_zero() {
            state.last = None;
        }
    }

    /// Whether an answer is to be told. If so, its last line is remembered. Several lines are
    /// always told, or a list would come without its beginning.
    pub fn is_news(&self, player: u128, lines: &[Message], now: Instant) -> bool {
        let Some(line) = lines.last() else {
            return false;
        };
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let state = &mut *state;
        let wait = state.wait;
        if wait.is_zero() {
            return true;
        }
        let is_over = |at: Instant| now.saturating_duration_since(at) >= wait;
        let last = state.last.get_or_insert_default();
        if let [only] = lines
            && let Some((before, at)) = last.get(&player)
            && before == only
            && !is_over(*at)
        {
            return false;
        }
        if last.len() >= state.most {
            last.retain(|_, (_, at)| !is_over(*at));
            state.most = (last.len() * 2).max(FEW);
        }
        last.insert(player, (line.clone(), now));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAIT: Duration = Duration::from_secs(5);

    #[test]
    fn only_the_same_line_right_after_itself_waits() {
        let (repeats, start) = (Repeats::new(), Instant::now());
        let tell = |player, lines: &[&'static str], ms| {
            let lines: Vec<_> = lines.iter().map(|&line| Message::text(line)).collect();
            repeats.is_news(player, &lines, start + Duration::from_millis(ms))
        };
        assert!(tell(1, &["road"], 0) && tell(1, &["road"], 0));
        repeats.set(WAIT);
        assert!(tell(1, &["road"], 0) && !tell(1, &["road"], 4000) && tell(2, &["road"], 4000));
        // What was not told does not put it off.
        assert!(tell(1, &["road"], 5000));
        assert!(tell(1, &["other"], 5100) && tell(1, &["road"], 5200) && !tell(1, &["road"], 5300));
        // A list is told as often as it is asked for.
        assert!(tell(1, &["title", "end"], 5400) && tell(1, &["title", "end"], 5500));
        assert!(!tell(1, &["end"], 5600) && tell(1, &["title"], 5700));
        assert!(!tell(1, &[], 5800));
        repeats.set(Duration::ZERO);
        assert!(tell(1, &["title"], 5900));
    }

    #[test]
    fn players_are_forgotten_when_their_time_is_over() {
        let (repeats, start) = (Repeats::new(), Instant::now());
        repeats.set(WAIT);
        for player in 0..10_000 {
            let now = start + Duration::from_secs(player);
            assert!(repeats.is_news(player.into(), &[Message::text("a")], now));
        }
        let state = repeats.0.lock().unwrap();
        assert!(state.last.as_ref().unwrap().len() <= FEW);
    }
}
