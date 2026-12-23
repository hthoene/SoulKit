//! Players by name or UUID who need not be in the game, also several in one argument.
//!
//! The argument gives names only. Who is meant may have to be asked of a service, so
//! [`PlayerNames::look_up`] goes on at once if everybody is in the game, and off the tick if not:
//!
//! ```
//! use soulkit::arguments;
//! use soulkit::command::players::{Everyone, PlayerNames, SomePlayers};
//! use soulkit::command::{App, Command, Required};
//! use soulkit::message::Message;
//!
//! struct Zoo;
//! impl App for Zoo {
//!     type Own = ();
//!     type Effect = ();
//! }
//!
//! arguments! {
//!     struct Input for Zoo {
//!         guests: PlayerNames = Required(SomePlayers(Everyone::Yes, 20)),
//!     }
//! }
//!
//! const INVITE: Command<Zoo> = Command::new(&["invite"], "zoo.invite", |given, call| {
//!     Input::read(given)?.guests.look_up(call.caller(), |guests, _| {
//!         let names = guests.known.iter().map(|player| player.shown());
//!         Ok(Message::new("invite.done").arg(Message::join(names)).into())
//!     })
//! })
//! .takes(Input::PARAMS);
//! ```

use super::App;
use super::caller::Caller;
use super::fault::Fault;
use super::kind::Kind;
use super::run::{Answer, Failure, Outcome};
use super::suggest::Offers;
use crate::message::Message;

/// How everybody is typed.
const EVERYONE: &str = "*";

/// A player who need not be in the game.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KnownPlayer {
    /// The UUID.
    pub id: u128,
    /// The name, if anybody knows it.
    pub name: Option<String>,
}

impl KnownPlayer {
    /// The name for a message; without one the beginning of the UUID.
    pub fn shown(&self) -> Message {
        match &self.name {
            Some(name) => Message::text(name),
            None => {
                Message::new("common.player-without-name").arg(format!("{:08x}", self.id >> 96))
            }
        }
    }
}

/// Why nobody is found by a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoPlayer {
    /// Nobody has it.
    Unknown,
    /// The server does not know it, and the service that does gives no answer.
    NoAnswer,
}

/// Whether `*` stands for everybody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Everyone {
    /// It does.
    Yes,
    /// It is a mistake.
    No,
}

/// Players by name or UUID, several with commas, at most so many: `Kim,Lee`. Those in the game are
/// suggested, all others can be typed. See the example of the [module](self).
#[derive(Clone, Copy, Debug)]
pub struct SomePlayers(pub Everyone, pub usize);

/// What [`SomePlayers`] reads: names, without knowing yet who has them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerNames {
    everyone: bool,
    names: Vec<Typed>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Typed {
    Id(u128),
    Name(String),
}

/// The players somebody has named.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Players {
    /// Whether `*` was among the names.
    pub everyone: bool,
    /// The others, in the order of their names, each once.
    pub known: Vec<KnownPlayer>,
}

impl Players {
    fn add(&mut self, player: KnownPlayer) {
        if !self.known.iter().any(|known| known.id == player.id) {
            self.known.push(player);
        }
    }
}

impl PlayerNames {
    /// Goes on with the players meant: at once if all who are named are in the game, else off the
    /// tick, where the server and Mojang's service are asked. If nobody has one of the names, the
    /// command does nothing and says so.
    pub fn look_up<A: App>(
        self,
        caller: &dyn Caller<A>,
        then: impl FnOnce(Players, &dyn Caller<A>) -> Answer<A> + Send + 'static,
    ) -> Answer<A> {
        if let Some(players) = self.at_once(caller) {
            return then(players, caller);
        }
        Ok(Outcome::later(move |caller| {
            let players = self.wait(caller)?;
            then(players, caller)
        }))
    }

    fn at_once<A: App>(&self, caller: &dyn Caller<A>) -> Option<Players> {
        let mut players = Players {
            everyone: self.everyone,
            known: Vec::new(),
        };
        for typed in &self.names {
            players.add(match typed {
                Typed::Id(id) => by_id(*id, caller),
                Typed::Name(name) => caller.player(name)?.into(),
            });
        }
        Some(players)
    }

    fn wait<A: App>(self, caller: &dyn Caller<A>) -> Result<Players, Failure> {
        let mut players = Players {
            everyone: self.everyone,
            known: Vec::new(),
        };
        let mut unknown = Vec::new();
        for typed in self.names {
            match typed {
                Typed::Id(id) => players.add(by_id(id, caller)),
                Typed::Name(name) => match caller.find_player(&name) {
                    Ok(player) => players.add(player),
                    Err(NoPlayer::Unknown) => unknown.push(name),
                    Err(NoPlayer::NoAnswer) => {
                        return Err(Message::new("common.no-answer").arg(name).into());
                    }
                },
            }
        }
        if unknown.is_empty() {
            Ok(players)
        } else {
            let names = unknown.join(", ");
            Err(Message::new("common.unknown-players").arg(names).into())
        }
    }
}

fn by_id<A: App>(id: u128, caller: &dyn Caller<A>) -> KnownPlayer {
    let name = caller.player_name(id);
    KnownPlayer { id, name }
}

/// A UUID with or without hyphens.
fn uuid(text: &str) -> Option<u128> {
    let hyphens = text.match_indices('-').map(|(at, _)| at);
    let is_usual = hyphens.eq([8, 13, 18, 23]);
    let digits = if is_usual {
        text.replace('-', "")
    } else {
        text.to_owned()
    };
    let is_whole = digits.len() == 32 && digits.bytes().all(|b| b.is_ascii_hexdigit());
    is_whole.then(|| u128::from_str_radix(&digits, 16).ok())?
}

impl<A: App> Kind<A> for SomePlayers {
    type Value = PlayerNames;

    fn parse(&self, text: &str, _: &dyn Caller<A>) -> Result<PlayerNames, Fault> {
        let mut players = PlayerNames::default();
        let mut start = 0;
        for name in text.split(',') {
            let at = start..start + name.len();
            start = at.end + 1;
            if name == EVERYONE && self.0 == Everyone::Yes {
                players.everyone = true;
                continue;
            }
            if name.is_empty() || name == EVERYONE || name.contains(char::is_whitespace) {
                return Err(Fault::new(at, Message::new("common.not-player")));
            }
            if players.names.len() == self.1 {
                let what = Message::new("common.too-many-players").arg(self.1);
                return Err(Fault::new(at, what));
            }
            let id = uuid(name).map(Typed::Id);
            players
                .names
                .push(id.unwrap_or_else(|| Typed::Name(name.to_owned())));
        }
        Ok(players)
    }

    fn suggest(&self, caller: &dyn Caller<A>, offers: &mut Offers<'_>) {
        let start = offers.typed.rfind(',').map_or(0, |at| at + 1);
        let before = offers.typed.get(..start).unwrap_or_default();
        let named: Vec<String> = before.split(',').map(str::to_lowercase).collect();
        if named.len() > self.1 {
            return;
        }
        offers.from(start);
        let is_new = |name: &str| !named.contains(&name.to_lowercase());
        for player in caller.players() {
            if is_new(&player.name) {
                offers.add(&player.name);
            }
        }
        if self.0 == Everyone::Yes && is_new(EVERYONE) {
            offers.add(EVERYONE);
        }
    }

    fn explain(&self) -> Message {
        Message::new(match self {
            Self(Everyone::Yes, _) => "common.kind.players-everyone",
            Self(Everyone::No, 1) => "common.kind.known-player",
            Self(Everyone::No, _) => "common.kind.players",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::Required;
    use super::super::bare::Bare;
    use super::super::spec::{Command, Commands};
    use super::*;
    use crate::arguments;
    use crate::testing::{English, Somebody, check_random_lines, complete_line, type_line};

    const KIND: SomePlayers = SomePlayers(Everyone::Yes, 3);

    arguments! {
        struct Input for Bare {
            guests: PlayerNames = Required(KIND),
        }
    }

    const INVITE: Command<Bare> = Command::new(&["invite"], "zoo.invite", |given, call| {
        let guests = Input::read(given)?.guests;
        guests.look_up(call.caller(), |guests, _| {
            let shown = guests.known.iter().map(|player| {
                Message::join([Message::text(format!(" {}:", player.id)), player.shown()])
            });
            let shown: Vec<_> = shown.collect();
            Ok(Message::join(
                [Message::text(guests.everyone.to_string())]
                    .into_iter()
                    .chain(shown),
            )
            .into())
        })
    })
    .takes(Input::PARAMS);

    const COMMANDS: Commands<Bare> = &[&[&INVITE]];

    fn typed(line: &str) -> Vec<String> {
        type_line(COMMANDS, line, &Somebody::player(""), &English::default()).lines
    }

    #[test]
    fn players_are_found_whether_or_not_they_are_in_the_game() {
        assert_eq!(typed("/invite ben"), ["false 2:Ben"]);
        assert_eq!(typed("/invite Cleo,Ben,cleo"), ["false 3:Cleo 2:Ben"]);
        assert_eq!(typed("/invite *,Ben"), ["true 2:Ben"]);
        let id = "00000000-0000-0000-0000-000000000003";
        assert_eq!(typed(&format!("/invite {id}")), ["false 3:Cleo"]);
        assert_eq!(
            typed("/invite abcdef0100000000000000000000000f"),
            [format!(
                "false {}:unknown (abcdef01)",
                (0xabcd_ef01_u128 << 96) + 15
            )]
        );
    }

    #[test]
    fn one_unknown_name_stops_the_whole_command() {
        assert_eq!(
            typed("/invite Ben,Dora,Emil"),
            ["No player is called Dora, Emil."]
        );
        assert_eq!(typed("/invite Ben,,Cleo")[1], "/invite Ben, ← here,Cleo");
        assert_eq!(
            typed("/invite a,b,c,d")[..2],
            ["At most 3 players.", "/invite a,b,c,d ← here"]
        );
        let anna = Somebody::<Bare>::player("");
        assert!(SomePlayers(Everyone::No, 3).parse("Ben,*", &anna).is_err());
        assert!(
            SomePlayers(Everyone::No, 3)
                .parse("Ben Cleo", &anna)
                .is_err()
        );
    }

    #[test]
    fn who_is_in_the_game_is_offered_once() {
        let offered = |line: &str| complete_line(COMMANDS, line, &Somebody::player(""));
        assert_eq!(
            offered("/invite "),
            ["/invite Anna", "/invite Ben", "/invite *"]
        );
        assert_eq!(
            offered("/invite ben,"),
            ["/invite ben,Anna", "/invite ben,*"]
        );
        assert_eq!(offered("/invite a,b,c,"), Vec::<String>::new());
        check_random_lines(COMMANDS, &Somebody::player(""), &["Cleo", "*"]);
    }
}
