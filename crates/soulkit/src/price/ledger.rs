//! Payments under way, on the disk.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};

use super::chain::{Step, possible};
use super::{Bank, Payment, Unpaid};
use crate::files::{self, Problem};
use crate::message::Message;
use crate::uuid;

/// The file with the payments under way.
pub const FILE: &str = "payments.log";
/// The file with those nobody can decide about. Nothing is ever deleted there.
pub const OPEN: &str = "payments-open.log";
/// From how many bytes on the file is written anew with nothing but what is open.
const FULL: usize = 1 << 20;

/// The payments under way. All of it touches files, so only off the tick.
///
/// A payment has a number, and stays in the file until it is [`done`](Self::done) or
/// [`back`](Self::back). Whoever opens the ledger calls [`resolve`](Self::resolve) before anybody
/// can spend money, and then decides about each payment in [`pending`](Self::pending): did what it
/// was for take place? The number helps if it is saved together with that.
#[derive(Debug)]
pub struct Ledger {
    folder: PathBuf,
    state: Mutex<State>,
}

#[derive(Debug)]
struct State {
    path: PathBuf,
    /// `None` if it has to be written anew first.
    file: Option<File>,
    bytes: usize,
    full: usize,
    last_number: u64,
    last_seq: u64,
    entries: BTreeMap<u64, Entry>,
}

/// A payment, and what has happened to the money.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    payment: Payment,
    /// Whether the money of each side has moved, before `moves`.
    base: [bool; 2],
    /// What has happened since, in its order. After a start nobody knows which of it was saved.
    moves: Vec<Move>,
    is_known: bool,
    is_old: bool,
    /// It only stays because it explains the balance of somebody with another open payment.
    has_ended: bool,
}

/// The money of one side moves, or moves back.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Move {
    seq: u64,
    side: usize,
    /// Whether it has moved afterwards.
    to: bool,
    before: f64,
}

impl Entry {
    const fn new(payment: Payment) -> Self {
        Self {
            payment,
            base: [false; 2],
            moves: Vec::new(),
            is_known: true,
            is_old: false,
            has_ended: false,
        }
    }

    /// Whether the money of each side has moved, if everything has taken place.
    fn moved(&self) -> [bool; 2] {
        let mut moved = self.base;
        for one in &self.moves {
            moved[one.side] = one.to;
        }
        moved
    }

    /// What a move changes in the balance of its side.
    fn by(&self, side: usize, to: bool) -> f64 {
        if (side == 1) == to {
            self.payment.amount
        } else {
            -self.payment.amount
        }
    }

    fn has_player(&self, player: u128) -> bool {
        self.payment.players().contains(&Some(player))
    }

    /// How it stands, as a line of the file.
    fn line(&self, number: u64) -> String {
        let moves = self.moves.iter();
        let moves = moves.map(|one| json!([one.seq, one.side, one.to, one.before]));
        let line = json!({
            "number": number,
            "what": self.payment.what,
            "amount": self.payment.amount,
            "from": self.payment.from.map(uuid::write),
            "to": self.payment.to.map(uuid::write),
            "with-player": self.payment.is_with_player,
            "moved": self.base,
            "moves": moves.collect::<Vec<_>>(),
            "ended": self.has_ended,
        });
        format!("{line}\n")
    }

    /// A line of the file: the number, and the payment unless the line ends it.
    fn read(line: &str) -> Option<(u64, Option<Self>)> {
        let line: Value = serde_json::from_str(line).ok()?;
        let number = line["number"].as_u64()?;
        if line.get("what").is_none() {
            return Some((number, None));
        }
        let player = |key: &str| match &line[key] {
            Value::Null => Some(None),
            id => uuid::read(id.as_str()?).map(Some),
        };
        let payment = Payment {
            from: player("from")?,
            to: player("to")?,
            amount: line["amount"].as_f64()?,
            what: line["what"].as_str()?.to_owned(),
            is_with_player: line["with-player"].as_bool()?,
        };
        let moves = line["moves"].as_array()?.iter().map(|one| {
            Some(Move {
                seq: one[0].as_u64()?,
                side: one[1]
                    .as_u64()
                    .and_then(|side| usize::try_from(side).ok())?,
                to: one[2].as_bool()?,
                before: one[3].as_f64()?,
            })
        });
        let moves = moves.collect::<Option<Vec<_>>>()?;
        if moves.iter().any(|one| one.side > 1) {
            return None;
        }
        let entry = Self {
            payment,
            base: [line["moved"][0].as_bool()?, line["moved"][1].as_bool()?],
            is_known: moves.is_empty(),
            moves,
            is_old: true,
            has_ended: line["ended"].as_bool()?,
        };
        Some((number, Some(entry)))
    }
}

impl Ledger {
    /// Opens the file in the plugin's folder, with what was under way when the server stopped. A
    /// damaged file is put aside; what can be read of it counts.
    pub fn open(folder: &Path) -> io::Result<(Self, Vec<Problem>)> {
        fs::create_dir_all(folder)?;
        let path = folder.join(FILE);
        let text = match fs::read(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error),
        };
        let mut state = State {
            path,
            file: None,
            bytes: 0,
            full: FULL,
            last_number: 0,
            last_seq: 0,
            entries: BTreeMap::new(),
        };
        let text = String::from_utf8_lossy(&text);
        let mut damaged = None;
        for (at, line) in text.split_inclusive('\n').enumerate() {
            // The crash has torn it, so no money has moved for it yet.
            let Some(line) = line.strip_suffix('\n') else {
                break;
            };
            let Some((number, entry)) = Entry::read(line) else {
                damaged.get_or_insert(at + 1);
                continue;
            };
            state.last_number = state.last_number.max(number);
            match entry {
                Some(entry) => {
                    let last = entry.moves.iter().map(|one| one.seq).max();
                    state.last_seq = state.last_seq.max(last.unwrap_or(0));
                    state.entries.insert(number, entry);
                }
                None => {
                    state.entries.remove(&number);
                }
            }
        }
        let mut problems = Vec::new();
        if let Some(line) = damaged {
            let aside = files::put_aside(&state.path)?;
            let name = aside.file_name().unwrap_or_default().to_string_lossy();
            let what = Message::new("common.price.damaged").arg(name.into_owned());
            problems.push(Problem {
                line: Some(line),
                ..Problem::of(FILE, what)
            });
            state.write(&[])?;
        }
        let ledger = Self {
            folder: folder.to_owned(),
            state: Mutex::new(state),
        };
        Ok((ledger, problems))
    }

    /// Finds out from the balances which money had moved when the server stopped. Belongs to the
    /// start, before anybody can spend any; without open payments it asks nobody. Answers with
    /// those it cannot decide, because the balance has changed in another way as well: they are in
    /// [`OPEN`] now, for an admin. One whose balance nobody knows today waits for the next call.
    pub fn resolve(&self, bank: &dyn Bank) -> io::Result<Vec<(u64, Payment)>> {
        let players: BTreeSet<u128> = {
            let state = self.lock();
            let unknown = state.entries.values().filter(|entry| !entry.is_known);
            let players = unknown.flat_map(|entry| entry.payment.players());
            players.flatten().collect()
        };
        if players.is_empty() {
            return Ok(Vec::new());
        }
        let balances: BTreeMap<u128, f64> = players
            .into_iter()
            .filter_map(|player| Some((player, balance(bank, player)?)))
            .collect();
        let mut state = self.lock();
        let (mut changes, mut unclear) = (Vec::new(), Vec::new());
        for (&number, entry) in &state.entries {
            if entry.is_known {
                continue;
            }
            let mut base = entry.base;
            let mut is_clear = true;
            let mut is_answered = true;
            for (side, player) in entry.payment.players().into_iter().enumerate() {
                let Some(player) = player else { continue };
                if !entry.moves.iter().any(|one| one.side == side) {
                    continue;
                }
                let Some(&balance) = balances.get(&player) else {
                    is_answered = false;
                    continue;
                };
                let mut found = state.found(player, balance, (number, side)).into_iter();
                match (found.next(), found.next()) {
                    (Some(moved), None) => base[side] = moved,
                    _ => is_clear = false,
                }
            }
            if !is_answered {
                continue;
            }
            if entry.has_ended {
                changes.push((number, None));
            } else if is_clear {
                let entry = Entry {
                    base,
                    moves: Vec::new(),
                    is_known: true,
                    ..entry.clone()
                };
                changes.push((number, Some(entry)));
            } else {
                unclear.push((number, entry.payment.clone()));
                changes.push((number, None));
            }
        }
        for (number, _) in &unclear {
            self.set_aside(&state, *number)?;
        }
        state.write(&changes)?;
        Ok(unclear)
    }

    /// The payments from before the start nobody has decided about yet. [`resolve`](Self::resolve)
    /// comes first.
    pub fn pending(&self) -> Vec<(u64, Payment)> {
        let state = self.lock();
        let old = state.entries.iter();
        let old = old.filter(|(_, entry)| entry.is_old && entry.is_known && !entry.has_ended);
        old.map(|(&number, entry)| (number, entry.payment.clone()))
            .collect()
    }

    /// Writes down that somebody will get money as soon as something has taken place, and answers
    /// with the number. [`done`](Self::done) then pays it. `now_ms` is the time in milliseconds
    /// since 1970; numbers begin with it and are never used again.
    pub fn begin(&self, now_ms: u64, payment: Payment) -> Result<u64, Unpaid> {
        if !is_amount(payment.amount) {
            return Err(Unpaid::Failed);
        }
        let mut state = self.lock();
        let number = state.next_number(now_ms);
        let written = state.write(&[(number, Some(Entry::new(payment)))]);
        written.map_err(|_| Unpaid::NotNoted)?;
        Ok(number)
    }

    /// Writes a payment down and moves the money. What it is for may take place then, and once that
    /// is on the disk, the payment is [`done`](Self::done); if nothing comes of it, it goes
    /// [`back`](Self::back). See [`begin`](Self::begin) for `now_ms`.
    pub fn pay(&self, bank: &dyn Bank, now_ms: u64, payment: Payment) -> Result<u64, Unpaid> {
        if !is_amount(payment.amount) {
            return Err(Unpaid::Failed);
        }
        if let Some(from) = payment.from {
            let has = balance(bank, from).ok_or(Unpaid::Failed)?;
            if has < payment.amount {
                return Err(Unpaid::Poor);
            }
        }
        let number = self.lock().next_number(now_ms);
        let paid = self.bring(bank, number, Entry::new(payment), [true; 2]);
        if paid.is_err() {
            // Usually nothing has moved, and this only ends it.
            self.back(bank, number)?;
        }
        paid.map(|()| number)
    }

    /// What the payment is for has taken place and is on the disk. Whoever has not got their money
    /// yet gets it now; nobody is charged any more. If that fails, the payment stays open. An
    /// unknown number is none that is open.
    pub fn done(&self, bank: &dyn Bank, number: u64) -> Result<(), Unpaid> {
        let Some(entry) = self.entry(number) else {
            return Ok(());
        };
        let has_paid = entry.moved()[0];
        self.bring(bank, number, entry, [has_paid, true])?;
        self.end(number)
    }

    /// Nothing has come of what the payment is for: the money goes back. If that fails, such as
    /// because whoever got it has spent it, the payment stays open.
    pub fn back(&self, bank: &dyn Bank, number: u64) -> Result<(), Unpaid> {
        let Some(entry) = self.entry(number) else {
            return Ok(());
        };
        self.bring(bank, number, entry, [false; 2])?;
        self.end(number)
    }

    /// Moves what has not moved as wanted. Before it does, that is on the disk.
    fn bring(
        &self,
        bank: &dyn Bank,
        number: u64,
        mut entry: Entry,
        wanted: [bool; 2],
    ) -> Result<(), Unpaid> {
        let moved = entry.moved();
        let (mut giver, mut taker) = (None, None);
        let mut moves = Vec::new();
        for (side, player) in entry.payment.players().into_iter().enumerate() {
            let Some(player) = player.filter(|_| moved[side] != wanted[side]) else {
                continue;
            };
            let before = balance(bank, player).ok_or(Unpaid::Failed)?;
            let to = wanted[side];
            if entry.by(side, to) < 0.0 {
                giver = Some(player);
            } else {
                taker = Some(player);
            }
            moves.push((player, before, side, to));
        }
        if moves.is_empty() {
            return Ok(());
        }
        let first = entry.moves.len();
        {
            let mut state = self.lock();
            for &(_, before, side, to) in &moves {
                state.last_seq += 1;
                let seq = state.last_seq;
                entry.moves.push(Move {
                    seq,
                    side,
                    to,
                    before,
                });
            }
            let written = state.write(&[(number, Some(entry.clone()))]);
            written.map_err(|_| Unpaid::NotNoted)?;
        }
        let Err(why) = bank.pay(giver, taker, entry.payment.amount) else {
            return Ok(());
        };
        // It says no, but only the balances tell what has happened.
        let mut has_happened = Vec::new();
        for (at, &(player, before, side, to)) in moves.iter().enumerate() {
            let step = Step {
                seq: 0,
                before,
                by: entry.by(side, to),
                is_certain: false,
            };
            let now = balance(bank, player);
            let found = now.map_or(Vec::new(), |now| possible(&[step], now));
            match (found.as_slice(), why) {
                ([1], _) => has_happened.push(entry.moves[first + at]),
                ([0], _) | (_, Unpaid::Poor) => {}
                _ => {
                    let mut state = self.lock();
                    // If this fails, it stays open and is looked at again after the next start.
                    let is_aside = self.set_aside(&state, number).is_ok();
                    if is_aside {
                        let _ = state.write(&[(number, None)]);
                    }
                    return Err(Unpaid::Failed);
                }
            }
        }
        let is_whole = has_happened.len() == moves.len();
        entry.moves.truncate(first);
        entry.moves.extend(has_happened);
        // If this fails, the next line writes the whole file, and until then the balance tells.
        let _ = self.lock().write(&[(number, Some(entry))]);
        if is_whole { Ok(()) } else { Err(why) }
    }

    /// The payment is over. It stays as an explanation while somebody in it has another open one.
    fn end(&self, number: u64) -> Result<(), Unpaid> {
        let mut state = self.lock();
        if let Some(entry) = state.entries.get_mut(&number) {
            entry.has_ended = true;
        }
        let entries = state.entries.iter();
        let over = entries.filter(|(_, entry)| entry.has_ended && !state.explains(entry));
        let mut changes: Vec<_> = over.map(|(&over, _)| (over, None)).collect();
        if let Some(entry) = state.entries.get(&number)
            && state.explains(entry)
        {
            changes.push((number, Some(entry.clone())));
        }
        let written = state.write(&changes);
        written.map_err(|_| Unpaid::NotNoted)
    }

    fn entry(&self, number: u64) -> Option<Entry> {
        let state = self.lock();
        let entry = state.entries.get(&number);
        entry.filter(|entry| !entry.has_ended).cloned()
    }

    /// Keeps a payment for an admin.
    fn set_aside(&self, state: &State, number: u64) -> io::Result<()> {
        let Some(entry) = state.entries.get(&number) else {
            return Ok(());
        };
        let path = self.folder.join(OPEN);
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        file.write_all(entry.line(number).as_bytes())?;
        file.sync_all()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    /// Whether a payment that is over still explains the balance of somebody with an open one: its
    /// money was the last of theirs that is known to be saved.
    fn explains(&self, entry: &Entry) -> bool {
        let last = |entry: &Entry, player: u128| {
            let moves = entry.moves.iter();
            let own = moves.filter(|one| entry.payment.players()[one.side] == Some(player));
            own.map(|one| one.seq).max()
        };
        let mut players = entry.payment.players().into_iter().flatten();
        players.any(|player| {
            let (over, open): (Vec<_>, Vec<_>) = self
                .entries
                .values()
                .filter(|entry| entry.has_player(player))
                .partition(|entry| entry.has_ended);
            let latest = over.into_iter().filter_map(|entry| last(entry, player));
            let latest = latest.max();
            !open.is_empty() && latest.is_some() && last(entry, player) == latest
        })
    }

    fn next_number(&mut self, now_ms: u64) -> u64 {
        self.last_number = now_ms.max(self.last_number + 1);
        self.last_number
    }

    /// Whether the money of one side of a payment had moved, with this balance today: both answers
    /// if it can be either, none if it cannot be told.
    fn found(&self, player: u128, balance: f64, one: (u64, usize)) -> BTreeSet<bool> {
        let mut steps = Vec::new();
        for (&number, entry) in self.entries.iter().filter(|(_, entry)| !entry.is_known) {
            for step in &entry.moves {
                if entry.payment.players()[step.side] == Some(player) {
                    let by = entry.by(step.side, step.to);
                    let (seq, before) = (step.seq, step.before);
                    let is_certain = entry.has_ended;
                    let step_of = (number, step.side, step.to);
                    let step = Step {
                        seq,
                        before,
                        by,
                        is_certain,
                    };
                    steps.push((step, step_of));
                }
            }
        }
        steps.sort_by_key(|(step, _)| step.seq);
        let base = self.entries.get(&one.0).is_some_and(|e| e.base[one.1]);
        let only: Vec<_> = steps.iter().map(|(step, _)| *step).collect();
        let counts = possible(&only, balance).into_iter();
        let moved = counts.map(|count| {
            let before = steps.iter().take(count);
            let mut own = before.filter(|(_, (number, side, _))| (*number, *side) == one);
            own.next_back().map_or(base, |(_, (_, _, to))| *to)
        });
        moved.collect()
    }

    /// Writes how payments stand now; `None` for one that is over. Afterwards it is on the disk.
    /// If it fails, they stand as before, but those that are over are gone; the next call writes
    /// the whole file.
    fn write(&mut self, changes: &[(u64, Option<Entry>)]) -> io::Result<()> {
        let lines = changes.iter().map(|(number, entry)| match entry {
            Some(entry) => entry.line(*number),
            None => format!("{}\n", json!({ "number": number })),
        });
        let text: String = lines.collect();
        let former = self.entries.clone();
        for (number, entry) in changes {
            match entry {
                Some(entry) => self.entries.insert(*number, entry.clone()),
                None => self.entries.remove(number),
            };
        }
        let has_room = self.bytes + text.len() <= self.full;
        let written = match self.file.take() {
            Some(mut file) if has_room => file
                .write_all(text.as_bytes())
                .and_then(|()| file.sync_data())
                .map(|()| {
                    self.bytes += text.len();
                    self.file = Some(file);
                }),
            _ => self.write_all(),
        };
        if written.is_err() {
            for (number, _) in changes.iter().filter(|(_, entry)| entry.is_some()) {
                match former.get(number) {
                    Some(entry) => self.entries.insert(*number, entry.clone()),
                    None => self.entries.remove(number),
                };
            }
        }
        written
    }

    fn write_all(&mut self) -> io::Result<()> {
        // The last number used stays, so that none comes twice.
        let last = format!("{}\n", json!({ "number": self.last_number }));
        let entries = self.entries.iter();
        let lines = entries.map(|(&number, entry)| entry.line(number));
        let text: String = std::iter::once(last).chain(lines).collect();
        files::write(&self.path, text.as_bytes())?;
        self.file = Some(OpenOptions::new().append(true).open(&self.path)?);
        self.bytes = text.len();
        self.full = FULL.max(2 * self.bytes);
        Ok(())
    }
}

fn is_amount(amount: f64) -> bool {
    amount.is_finite() && amount > 0.0
}

fn balance(bank: &dyn Bank, player: u128) -> Option<f64> {
    bank.balance(player).filter(|balance| balance.is_finite())
}
