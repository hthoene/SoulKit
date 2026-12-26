//! The commands, one file each, and the argument type they share.

use soulkit::command::{Call, Caller, Commands, Failure, Fault, Group, Kind, Offers};
use soulkit::message::Message;

use crate::{Command, Warps};

soulkit::area! { Command: confirm, delay, delwarp, favourite, give, invite, setwarp, warp, warps }

/// All commands of the plugin.
pub const ALL: Commands<Warps> = &[COMMANDS];

/// Commands about one warp: `/editwarp home delay 3s`.
const EDIT: Group<Warps> = Group::new(&["editwarp"]);

/// The warp named in front of a command, or the one the sender stands on.
fn chosen(named: Option<String>, call: &Call<'_, Warps>) -> Result<String, Failure> {
    if let Some(name) = named {
        return Ok(name);
    }
    let (world, at) = (call.world(None)?, call.position()?);
    let places = call.own().places();
    let here = places.0.iter().find(|(_, place)| place.is_in(&world, at));
    let here = here.map(|(name, _)| name.clone());
    here.ok_or_else(|| Message::new("no-warp-here").into())
}

/// The name of a warp.
#[derive(Clone, Copy, Debug)]
struct WarpName;

impl Kind<Warps> for WarpName {
    type Value = String;

    fn parse(&self, text: &str, caller: &dyn Caller<Warps>) -> Result<String, Fault> {
        if caller.own().places().0.contains_key(text) {
            Ok(text.to_owned())
        } else {
            Err(Fault::all(text, Message::new("no-warp")))
        }
    }

    fn suggest(&self, caller: &dyn Caller<Warps>, offers: &mut Offers<'_>) {
        let places = caller.own().places();
        places.0.keys().for_each(|name| offers.add(name));
    }

    fn explain(&self) -> Message {
        Message::new("kind.warp")
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use soulkit::testing::{
        English, Reference, Somebody, agree, check_commands, check_languages, check_random_lines,
        check_settings, complete_line, folder, type_line,
    };

    use super::*;
    use crate::state::{Settings, State};

    fn anna(test: &str) -> Somebody<Warps> {
        let (state, problems) = State::open(&folder(test));
        assert_eq!(problems, []);
        Somebody::player(Arc::new(state))
    }

    fn english() -> English {
        English::read("warps", concat!(env!("CARGO_MANIFEST_DIR"), "/lang"))
    }

    #[test]
    fn warps_are_set_listed_and_deleted() {
        let anna = anna("warps");
        let (english, typed) = (english(), |line: &str| {
            type_line(ALL, line, &anna, &english())
        });
        assert_eq!(typed("/setwarp home").lines, ["home is a warp now."]);
        assert_eq!(anna.own.places().0["home"].at, [10.5, 64.0, -4.5]);
        assert_eq!(complete_line(ALL, "/warp h", &anna), ["/warp home"]);
        assert!(typed("/warp home").effect.is_some());
        assert_eq!(typed("/warps").lines[1], "1 warp: home");
        assert_eq!(typed("/delwarp home").lines[0], "Delete the warp home?");
        assert_eq!(typed("/editwarp confirm").lines, ["The warp home is gone."]);
        let answer = type_line(ALL, "/warp home", &anna, &english).lines;
        assert_eq!(
            answer[..2],
            ["There is no warp with this name.", "/warp home ← here"]
        );
    }

    #[test]
    fn warps_are_there_again_and_damaged_files_are_kept() {
        let folder = folder("warps-saved");
        let anna = Somebody::player(Arc::new(State::open(&folder).0));
        type_line(ALL, "/setwarp home", &anna, &english());
        anna.own.warps.finish();
        let (state, problems) = State::open(&folder);
        assert_eq!((state.places().0.len(), problems), (1, vec![]));

        std::fs::write(folder.join("warps.json"), "{").unwrap();
        let (state, problems) = State::open(&folder);
        // The console has said what is wrong with it.
        assert_eq!((state.places().0.len(), problems), (0, vec![]));
        assert!(folder.join("warps.json.damaged").exists());
    }

    #[test]
    fn a_warp_has_a_delay_guests_and_an_owner() {
        let folder = folder("warps-edit");
        let anna = Somebody::player(Arc::new(State::open(&folder).0));
        let (english, typed) = (english(), |line: &str| {
            type_line(ALL, line, &anna, &english()).lines
        });
        typed("/setwarp home");
        assert_eq!(
            typed("/editwarp home set delay 3s"),
            ["Travelling to home takes 3 s now."]
        );
        let settings = std::fs::read_to_string(folder.join("config.toml")).unwrap();
        assert!(settings.contains("[warps.home]\n"), "{settings}");
        assert_eq!(
            anna.own
                .settings
                .get()
                .warps
                .get_or_base("home")
                .delay_seconds,
            3
        );

        // Anna stands on it.
        assert_eq!(
            typed("/editwarp invite Ben,Cleo"),
            ["Only you, Ben, Cleo can travel to home now."]
        );
        let admits = |player| anna.own.places().0["home"].admits(player);
        assert_eq!([1, 2, 3, 4].map(admits), [true, true, true, false]);
        assert_eq!(
            typed("/editwarp invite Ben,Dora"),
            ["No player is called Dora."]
        );

        let asked = typed("/editwarp home give Ben");
        assert_eq!(asked[1], "Do you want to have the warp home?");
        assert_eq!(
            agree(ALL, &anna, &english).lines,
            ["home belongs to Ben now."]
        );
        assert_eq!([1, 2].map(admits), [false, true]);
        assert_eq!(typed("/warp home"), ["You are not invited to home."]);
        assert_eq!(
            typed("/editwarp invite *"),
            ["Everybody can travel to home now."]
        );
        assert!(admits(4));
    }

    #[test]
    fn a_favourite_is_remembered_for_players_in_the_game_and_others() {
        let folder = folder("warps-favourite");
        let anna = Somebody::player(Arc::new(State::open(&folder).0));
        let typed = |line: &str| type_line(ALL, line, &anna, &english());
        typed("/setwarp home");
        // Anna has come, Cleo is not in the game.
        let travellers = anna.own.travellers.records();
        travellers.join(1);
        travellers.load(1).unwrap();
        let nothing = typed("/warp").lines;
        assert_eq!(
            nothing[0],
            "You have no favourite warp. Type /warp <warp> with its name."
        );
        assert_eq!(
            typed("/editwarp home favourite Anna,Cleo").lines,
            ["/warp takes 2 players to home now."]
        );
        assert!(typed("/warp").effect.is_some());
        assert_eq!(travellers.count(), 1);

        anna.own.travellers.finish();
        let again = State::open(&folder).0;
        for player in [1, 3] {
            let traveller = again.travellers.get_any(player).unwrap();
            assert_eq!(traveller.favourite.as_deref(), Some("home"));
        }
    }

    #[test]
    fn a_reload_needs_its_own_permission() {
        let anna = anna("warps-reload");
        let done = type_line(ALL, "/warps reload", &anna, &english()).lines;
        assert_eq!(done, ["Settings and texts are up to date."]);
        let anna = anna.without("warps.reload");
        let refused = type_line(ALL, "/warps reload", &anna, &english()).lines;
        assert_eq!(refused, ["Unknown command."]);
    }

    #[test]
    fn descriptions_texts_and_settings_are_complete() {
        let anna = anna("warps-check");
        let source = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        check_commands(ALL, &anna, &english(), source);
        check_random_lines(ALL, &anna, &["home", "reload", "Cleo"]);
        check_settings::<Settings>();
        check_languages(concat!(env!("CARGO_MANIFEST_DIR"), "/lang"));
    }

    #[test]
    fn the_reference_is_up_to_date() {
        let folder = env!("CARGO_MANIFEST_DIR");
        let english = english();
        let mut page = Reference::new("Warps", "Everything the example offers.", &english);
        page.section("Commands", "");
        page.commands(COMMANDS.iter().copied());
        page.section("Permissions", "");
        let reload = ("warps.reload", "Reading settings and texts again.");
        page.permissions(ALL, &[reload], "warps", format!("{folder}/src"));
        page.section("Settings", "They are in `plugins/warps/config.toml`.");
        page.settings::<Settings>();
        page.check(format!("{folder}/reference.md"));
    }
}
