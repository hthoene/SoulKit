//! What players had before a place changed it, on the disk, a file for each player, so that a crash
//! loses nothing.
//!
//! A file is written before anything else is set. When the earlier value has gone back, the file
//! says so and stays until the server has saved the player for certain: until then a crash would
//! bring them back as they were inside.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::{fs, io};

use soulkit::files;
use soulkit_protect::effect::Note;
use soulkit_server::sdk::scheduler::run_on;
use soulkit_server::sdk::{Owner, debug, error, warn};
use soulkit_server::trouble;

use super::walks::{Walks, lock};

/// Ticks after which the server has saved everybody online. It does so every five minutes.
const SAVED: u64 = 12_000;
/// Ticks after which it has saved somebody who has left.
const SAVED_LEFT: u64 = 200;

#[derive(Debug)]
pub(super) struct Notes {
    folder: PathBuf,
    /// What is or should be in the files.
    files: Mutex<Files>,
    /// Locked as long as somebody writes, so never by whoever owns a world.
    disk: Mutex<()>,
}

#[derive(Debug, Default)]
struct Files {
    players: HashMap<u128, File>,
    /// Counts what is noted.
    number: u64,
}

#[derive(Clone, Debug, Default)]
struct File {
    notes: Vec<Noted>,
    /// They are from before the start, and nobody has looked at them yet.
    is_waiting: bool,
}

#[derive(Clone, Debug)]
struct Noted {
    note: Note,
    /// Which one it is, counted over all players.
    number: u64,
    /// The tick from which on an earlier status effect runs out; `None` before the player is back.
    since: Option<u64>,
}

impl Notes {
    pub(super) fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            files: Mutex::default(),
            disk: Mutex::new(()),
        }
    }

    fn path(&self, player: u128) -> PathBuf {
        self.folder.join(file_name(player))
    }

    /// Reads all files. They are few: those of players who were somewhere special when the
    /// server stopped.
    pub(super) fn read(&self) {
        let folder = match fs::read_dir(&self.folder) {
            Ok(folder) => folder,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return,
            Err(error) => {
                trouble::note("reading what players get back", &error);
                error!("{}: {error}", self.folder.display());
                return;
            }
        };
        let mut players = HashMap::new();
        for file in folder.flatten() {
            let name = file.file_name();
            let Some(player) = name.to_str().and_then(player_of) else {
                continue;
            };
            let path = file.path();
            let text = match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(error) => {
                    trouble::note("reading or deleting what a player gets back", &error);
                    error!("{}: {error}", path.display());
                    continue;
                }
            };
            let Some(notes) = Note::read(&text) else {
                warn!("{}: nothing to give back can be read here", path.display());
                continue;
            };
            let notes = notes.into_iter().map(|note| Noted {
                note,
                number: 0,
                since: None,
            });
            let file = File {
                notes: notes.collect(),
                is_waiting: true,
            };
            players.insert(player, file);
        }
        lock(&self.files).players = players;
    }

    /// Whether notes from before the start wait for this player.
    pub(super) fn waits_for(&self, player: u128) -> bool {
        let files = lock(&self.files);
        files
            .players
            .get(&player)
            .is_some_and(|file| file.is_waiting)
    }

    /// The notes from before the start, once.
    pub(super) fn take(&self, player: u128) -> Option<Vec<Note>> {
        let mut files = lock(&self.files);
        let file = files.players.get_mut(&player);
        let file = file.filter(|file| file.is_waiting)?;
        file.is_waiting = false;
        Some(file.notes.iter().map(|noted| noted.note.clone()).collect())
    }

    /// These are to be in the file from this tick on, in place of those about the same.
    pub(super) fn put(&self, player: u128, new: Vec<Note>, now: u64) {
        let mut files = lock(&self.files);
        files.number += 1;
        let (number, since) = (files.number, Some(now));
        let file = files.players.entry(player).or_default();
        file.is_waiting = false;
        for note in new {
            file.notes.retain(|noted| noted.note.kind != note.kind);
            file.notes.push(Noted {
                note,
                number,
                since,
            });
        }
    }

    /// Writes the file of a player as it is in this tick. Touches files.
    pub(super) fn write(&self, player: u128, now: u64) {
        let _disk = lock(&self.disk);
        self.write_alone(player, now);
    }

    /// The same for whoever has locked the disk.
    fn write_alone(&self, player: u128, now: u64) {
        let Some(file) = lock(&self.files).players.get(&player).cloned() else {
            return;
        };
        let notes: Vec<Note> = file.notes.into_iter().map(|noted| noted.at(now)).collect();
        let path = self.path(player);
        if let Err(error) = files::write(&path, Note::to_text(&notes).as_bytes()) {
            trouble::note("saving what a player gets back", &error);
            error!(
                "{}: {error}. After a crash this player would keep what the place they are at has set",
                path.display()
            );
        }
    }

    /// The same for everybody.
    pub(super) fn write_all(&self, now: u64) {
        let players: Vec<u128> = lock(&self.files).players.keys().copied().collect();
        for player in players {
            self.write(player, now);
        }
    }

    /// The number of what was noted last.
    fn last(&self) -> u64 {
        lock(&self.files).number
    }

    /// Takes out what had gone back to a player when this number was the last, and deletes the
    /// file if nothing else is in there. Touches files.
    fn forget(&self, player: u128, last: u64, now: u64) {
        let _disk = lock(&self.disk);
        let mut files = lock(&self.files);
        let Some(file) = files
            .players
            .get_mut(&player)
            .filter(|file| !file.is_waiting)
        else {
            return;
        };
        let before = file.notes.len();
        file.notes
            .retain(|noted| !noted.note.is_over || noted.number > last);
        let (is_empty, is_same) = (file.notes.is_empty(), file.notes.len() == before);
        if is_empty {
            files.players.remove(&player);
        }
        drop(files);
        if !is_empty {
            if !is_same {
                self.write_alone(player, now);
            }
            return;
        }
        let path = self.path(player);
        match fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                trouble::note("reading or deleting what a player gets back", &error);
                error!("{}: {error}", path.display());
            }
            _ => {}
        }
    }

    /// Something earlier has gone back: writes that down, and forgets it later.
    pub(super) fn over_soon(walks: &Walks, player: u128) {
        let last = walks.notes().last();
        later(walks, 0, move |notes, now| notes.write(player, now));
        later(walks, SAVED, move |notes, now| {
            notes.forget(player, last, now);
        });
    }

    /// The player leaves, and the server saves them: forgets what has gone back a little later.
    pub(super) fn saved_soon(walks: &Walks, player: u128) {
        let notes = walks.notes();
        if lock(&notes.files).players.contains_key(&player) {
            let last = notes.last();
            later(walks, SAVED_LEFT, move |notes, now| {
                notes.forget(player, last, now);
            });
        }
    }
}

impl Noted {
    fn at(self, now: u64) -> Note {
        let passed = self.since.map_or(0, |since| now.saturating_sub(since));
        Note {
            earlier: self.note.earlier.after(passed),
            ..self.note
        }
    }
}

/// Does it in the background. If that fails, the file stays, which the next start sorts out.
fn later(walks: &Walks, ticks: u64, what: impl FnOnce(&Notes, u64) + Send + 'static) {
    let walks = walks.clone();
    let started = run_on(Owner::Background, ticks, move |_| {
        what(walks.notes(), walks.now());
        Ok(())
    });
    if let Err(error) = started {
        debug!("a file of what a player gets back stays: {error}");
    }
}

/// `<uuid>.toml`.
fn file_name(player: u128) -> String {
    let hex = format!("{player:032x}");
    let mut name = String::with_capacity(41);
    for (index, digit) in hex.chars().enumerate() {
        if matches!(index, 8 | 12 | 16 | 20) {
            name.push('-');
        }
        name.push(digit);
    }
    name + ".toml"
}

fn player_of(file: &str) -> Option<u128> {
    let hex = file.strip_suffix(".toml")?.replace('-', "");
    (hex.len() == 32).then(|| u128::from_str_radix(&hex, 16).ok())?
}

#[cfg(test)]
mod tests {
    use soulkit_protect::effect::{GameMode, Kind, Layer, Value};

    use super::*;

    #[test]
    fn a_note_outlasts_a_crash_until_the_player_is_saved() {
        const ANNA: u128 = 0x0123_4567_89ab_cdef_0123_4567_89ab_cdef;
        let folder = soulkit::testing::folder("notes").join("players");
        let start = || {
            let notes = Notes::new(folder.clone());
            notes.read();
            notes
        };
        let mode = |is_over| Note {
            kind: Kind::Mode,
            earlier: Value::Mode(GameMode::Survival),
            set: Value::Mode(GameMode::Creative),
            is_over,
        };
        let speed = |ticks| Note {
            kind: Kind::Status("minecraft:speed".into()),
            earlier: Value::Status(vec![Layer {
                level: 1,
                ticks: Some(ticks),
                flags: 0,
            }]),
            set: Value::Status(Vec::new()),
            is_over: false,
        };
        let notes = start();
        notes.put(ANNA, vec![mode(false), speed(100)], 10);
        notes.write(ANNA, 10);
        notes.forget(ANNA, notes.last(), 10);
        let file = folder.join("01234567-89ab-cdef-0123-456789abcdef.toml");
        assert!(file.exists());

        let notes = start();
        assert!(notes.waits_for(ANNA));
        let taken = (notes.take(ANNA), notes.take(ANNA));
        assert_eq!(taken, (Some(vec![mode(false), speed(100)]), None));
        // One of them goes back, the other one stays, and its time runs on.
        let last = notes.last();
        notes.put(ANNA, vec![mode(true)], 20);
        notes.put(ANNA, vec![speed(80)], 20);
        notes.write_all(50);
        assert_eq!(start().take(ANNA), Some(vec![mode(true), speed(50)]));
        notes.forget(ANNA, last, 50);
        assert_eq!(start().take(ANNA).unwrap().len(), 2, "it was noted later");
        notes.forget(ANNA, notes.last(), 60);
        assert_eq!(start().take(ANNA), Some(vec![speed(40)]));
        let mut over = speed(40);
        over.is_over = true;
        notes.put(ANNA, vec![over], 60);
        notes.forget(ANNA, notes.last(), 60);
        assert!(!file.exists());
    }
}
