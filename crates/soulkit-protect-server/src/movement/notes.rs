//! The earlier game modes on the disk, a file for each player, so that a crash loses none.
//!
//! A file is written before another game mode is set. When the earlier one has gone back, the
//! file says so and stays until the server has saved the player for certain: until then a crash
//! would bring them back as they were inside.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::{fs, io};

use soulkit::files;
use soulkit_protect::effect::Note;
use soulkit_server::sdk::scheduler::run_on;
use soulkit_server::sdk::{Owner, debug, error, warn};

use super::walks::{Walks, lock};

/// Ticks after which the server has saved everybody online. It does so every five minutes.
const SAVED: u64 = 12_000;
/// Ticks after which it has saved somebody who has left.
const SAVED_LEFT: u64 = 200;

#[derive(Debug)]
pub(super) struct Notes {
    folder: PathBuf,
    /// What is or should be in the files.
    files: Mutex<HashMap<u128, Noted>>,
    /// Locked as long as somebody writes, so never by whoever owns a world.
    disk: Mutex<()>,
}

#[derive(Clone, Copy, Debug)]
struct Noted {
    note: Note,
    /// It is from before the start, and nobody has looked at it yet.
    is_waiting: bool,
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
                error!("{}: {error}", self.folder.display());
                return;
            }
        };
        let mut notes = HashMap::new();
        for file in folder.flatten() {
            let name = file.file_name();
            let Some(player) = name.to_str().and_then(player_of) else {
                continue;
            };
            let path = file.path();
            let text = match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(error) => {
                    error!("{}: {error}", path.display());
                    continue;
                }
            };
            if let Some(note) = Note::read(&text) {
                let is_waiting = true;
                notes.insert(player, Noted { note, is_waiting });
            } else {
                warn!("{}: no game mode can be read here", path.display());
            }
        }
        *lock(&self.files) = notes;
    }

    /// Whether a note from before the start waits for this player.
    pub(super) fn waits_for(&self, player: u128) -> bool {
        lock(&self.files)
            .get(&player)
            .is_some_and(|noted| noted.is_waiting)
    }

    /// The note from before the start, once.
    pub(super) fn take(&self, player: u128) -> Option<Note> {
        let mut notes = lock(&self.files);
        let noted = notes.get_mut(&player).filter(|noted| noted.is_waiting)?;
        noted.is_waiting = false;
        Some(noted.note)
    }

    /// This is to be in the file.
    pub(super) fn put(&self, player: u128, note: Note) {
        let is_waiting = false;
        lock(&self.files).insert(player, Noted { note, is_waiting });
    }

    /// Writes the file of a player. Touches files.
    pub(super) fn write(&self, player: u128) {
        let _disk = lock(&self.disk);
        let Some(noted) = lock(&self.files).get(&player).copied() else {
            return;
        };
        let path = self.path(player);
        if let Err(error) = files::write(&path, noted.note.to_text().as_bytes()) {
            error!(
                "{}: {error}. After a crash this player would keep the game mode of the place they are at",
                path.display()
            );
        }
    }

    /// The same for everybody.
    pub(super) fn write_all(&self) {
        let players: Vec<u128> = lock(&self.files).keys().copied().collect();
        for player in players {
            self.write(player);
        }
    }

    /// Deletes the file of a player whose earlier game mode has gone back. Touches files.
    fn forget(&self, player: u128) {
        let _disk = lock(&self.disk);
        {
            let mut notes = lock(&self.files);
            let is_over = |noted: &Noted| noted.note.is_over && !noted.is_waiting;
            if !notes.get(&player).is_some_and(is_over) {
                return;
            }
            notes.remove(&player);
        }
        let path = self.path(player);
        match fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                error!("{}: {error}", path.display());
            }
            _ => {}
        }
    }

    /// The earlier game mode has gone back: writes that down, and deletes the file later.
    pub(super) fn over_soon(walks: &Walks, player: u128) {
        later(walks, 0, move |notes| notes.write(player));
        later(walks, SAVED, move |notes| notes.forget(player));
    }

    /// The player leaves, and the server saves them: deletes the file a little later.
    pub(super) fn saved_soon(walks: &Walks, player: u128) {
        if lock(&walks.notes().files).contains_key(&player) {
            later(walks, SAVED_LEFT, move |notes| notes.forget(player));
        }
    }
}

/// Does it in the background. If that fails, the file stays, which the next start sorts out.
fn later(walks: &Walks, ticks: u64, what: impl FnOnce(&Notes) + Send + 'static) {
    let walks = walks.clone();
    let started = run_on(Owner::Background, ticks, move |_| {
        what(walks.notes());
        Ok(())
    });
    if let Err(error) = started {
        debug!("a file of a game mode stays: {error}");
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
    use soulkit_protect::effect::GameMode;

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
        let mut note = Note {
            earlier: GameMode::Survival,
            set: GameMode::Creative,
            is_over: false,
        };
        let notes = start();
        notes.put(ANNA, note);
        notes.write(ANNA);
        notes.forget(ANNA);
        assert!(
            folder
                .join("01234567-89ab-cdef-0123-456789abcdef.toml")
                .exists()
        );

        let notes = start();
        assert!(notes.waits_for(ANNA));
        assert_eq!((notes.take(ANNA), notes.take(ANNA)), (Some(note), None));
        note.is_over = true;
        notes.put(ANNA, note);
        notes.write_all();
        assert_eq!(start().take(ANNA), Some(note));
        notes.forget(ANNA);
        assert_eq!(start().take(ANNA), None);
    }
}
