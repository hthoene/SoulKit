//! Payments under way, on the disk.

use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::hash::BuildHasher as _;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::chain::{Step, possible};
use super::{Bank, Once, Payment, PaymentState, Unpaid};
use crate::files::{self, Problem};
use crate::message::Message;
use crate::uuid;

/// The file with the payments under way.
pub const FILE: &str = "payments.log";
/// The file with those nobody can decide about. Nothing is ever deleted there.
pub const OPEN: &str = "payments-open.log";
/// From how many bytes on the file is written anew with nothing but what is open.
const FULL: usize = 1 << 20;
/// Economies keep the numbers of payments for so long at least.
const KEPT_MS: u64 = 30 * 24 * 60 * 60 * 1000;

/// The payments under way. All of it touches files, so only off the tick.
///
/// A payment has a number, and stays in the file until it is [`done`](Self::done) or
/// [`back`](Self::back). Whoever opens the ledger calls [`resolve`](Self::resolve) before anybody
/// can spend money, and then decides about each payment in [`pending`](Self::pending): did what it
/// was for take place? The number helps if it is saved together with that.
///
/// Where the [`Bank`] takes payments with a number, each move of money gets one of its own, which is
/// on the disk before the money moves, and a payment that is over stays in the file until all of
/// them are [saved](PaymentState::Saved): the economy tells it ([`saved`](Self::saved)), or is asked
/// ([`look`](Self::look)).
#[derive(Debug)]
pub struct Ledger {
    folder: PathBuf,
    state: Mutex<State>,
    numbers: Arc<Numbers>,
}

/// The numbers of all moves in the file. Its lock is never held while something is written, so that
/// the tick can take it.
#[derive(Debug, Default)]
struct Numbers(Mutex<BTreeMap<u128, Number>>);

#[derive(Debug)]
struct Number {
    economy: String,
    /// The economy has told that it is on the disk.
    is_saved: bool,
}

impl Numbers {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<u128, Number>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has those of these payments, and what was told about them.
    fn follow(&self, entries: &BTreeMap<u64, Entry>) {
        let mut numbers = self.lock();
        let mut former = std::mem::take(&mut *numbers);
        for (economy, id) in entries.values().flat_map(Entry::ids) {
            // Both sides of a payment between two players have the same one.
            numbers.entry(id).or_insert_with(|| {
                let known = former.remove(&id).filter(|one| one.economy == economy);
                known.unwrap_or_else(|| Number {
                    economy: economy.to_owned(),
                    is_saved: false,
                })
            });
        }
    }

    fn is_saved(&self, id: u128) -> bool {
        self.lock().get(&id).is_some_and(|one| one.is_saved)
    }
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
    numbers: Arc<Numbers>,
}

/// A payment, and what has happened to the money.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    payment: Payment,
    /// Whether the money of each side has moved, before `moves`.
    base: [bool; 2],
    /// What has happened since, in its order. After a start nobody knows which of it was saved.
    moves: Vec<Move>,
    /// The plugin that knows the numbers of the moves.
    economy: Option<String>,
    /// Decided: so the money of each side is to stay, and that is not saved yet.
    wanted: Option<[bool; 2]>,
    /// Whoever pays had paid, and the crash has undone it for certain.
    is_lost: bool,
    origin: Origin,
    /// It only stays because it explains the balance of somebody with another open payment.
    has_ended: bool,
}

/// Whether a payment is one of today.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Origin {
    /// Nothing has come between, so all of its moves have taken place.
    New,
    /// Nobody knows which of its moves have.
    Unknown,
    /// It was unknown, and its moves are those that have.
    FoundOut,
}

/// The money of one side moves, or moves back.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Move {
    seq: u64,
    side: usize,
    /// Whether it has moved afterwards.
    to: bool,
    before: f64,
    /// Its number at the plugin with the money. Both sides of one payment there share it.
    id: Option<u128>,
}

/// What [`Ledger::resolve`] could not find out.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Resolved {
    /// Nobody will ever know what became of these: they are in [`OPEN`] now, for an admin.
    pub unclear: Vec<(u64, Payment)>,
    /// These wait, as the economy with this id does not say what became of them.
    pub waiting: Vec<(u64, Payment, String)>,
}

impl Entry {
    const fn new(payment: Payment) -> Self {
        Self {
            payment,
            base: [false; 2],
            moves: Vec::new(),
            economy: None,
            wanted: None,
            is_lost: false,
            origin: Origin::New,
            has_ended: false,
        }
    }

    fn is_unknown(&self) -> bool {
        self.origin == Origin::Unknown
    }

    /// Whether it only waits until the money is saved, which is where it is to stay.
    fn is_over(&self) -> bool {
        !self.is_unknown() && !self.has_ended && self.wanted == Some(self.moved())
    }

    /// The numbers of its moves, with the plugin that knows them.
    fn ids(&self) -> impl Iterator<Item = (&str, u128)> {
        let economy = self.economy.as_deref();
        let ids = self.moves.iter().filter_map(|one| one.id);
        economy
            .into_iter()
            .flat_map(move |economy| ids.clone().map(move |id| (economy, id)))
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
        let moves = moves.map(|one| {
            json!([
                one.seq,
                one.side,
                one.to,
                one.before,
                one.id.map(uuid::write)
            ])
        });
        let line = json!({
            "number": number,
            "what": self.payment.what,
            "amount": self.payment.amount,
            "from": self.payment.from.map(uuid::write),
            "to": self.payment.to.map(uuid::write),
            "with-player": self.payment.is_with_player,
            "moved": self.base,
            "moves": moves.collect::<Vec<_>>(),
            "economy": self.economy,
            "wanted": self.wanted,
            "lost": self.is_lost,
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
                // Earlier versions wrote none.
                id: match &one[4] {
                    Value::Null => None,
                    id => Some(uuid::read(id.as_str()?)?),
                },
            })
        });
        let moves = moves.collect::<Option<Vec<_>>>()?;
        if moves.iter().any(|one| one.side > 1) {
            return None;
        }
        let wanted = match &line["wanted"] {
            Value::Null => None,
            wanted => Some([wanted[0].as_bool()?, wanted[1].as_bool()?]),
        };
        let entry = Self {
            payment,
            economy: line["economy"].as_str().map(str::to_owned),
            wanted,
            // Earlier versions wrote none.
            is_lost: line["lost"].as_bool().unwrap_or(false),
            base: [line["moved"][0].as_bool()?, line["moved"][1].as_bool()?],
            origin: if moves.is_empty() {
                Origin::FoundOut
            } else {
                Origin::Unknown
            },
            moves,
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
            numbers: Arc::default(),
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
        state.numbers.follow(&state.entries);
        let ledger = Self {
            folder: folder.to_owned(),
            numbers: Arc::clone(&state.numbers),
            state: Mutex::new(state),
        };
        Ok((ledger, problems))
    }

    /// Finds out which money had moved when the server stopped: from the economy where payments have
    /// numbers, from the balances otherwise. Belongs to the start, before anybody can spend any;
    /// without open payments it asks nobody. A payment nobody can say anything about today waits
    /// for the next call. One that was decided before the crash and is not as it was then is put
    /// right here.
    pub fn resolve(&self, bank: &dyn Bank) -> io::Result<Resolved> {
        let unknown: Vec<Entry> = {
            let state = self.lock();
            let unknown = state.entries.values().filter(|entry| entry.is_unknown());
            unknown.cloned().collect()
        };
        // Without the lock, as everywhere a bank is asked.
        let states: BTreeMap<u128, Told> = unknown
            .iter()
            .flat_map(Entry::ids)
            .map(|(economy, id)| (id, Told::of(bank.state(economy, id), id)))
            .collect();
        let by_balance = unknown
            .iter()
            .filter(|entry| entry.moves.iter().any(|one| one.id.is_none()));
        let players: BTreeSet<u128> = by_balance
            .flat_map(|entry| entry.payment.players())
            .flatten()
            .collect();
        let balances: BTreeMap<u128, f64> = players
            .into_iter()
            .filter_map(|player| Some((player, balance(bank, player)?)))
            .collect();
        let mut state = self.lock();
        let (mut changes, mut found) = (Vec::new(), Resolved::default());
        for (&number, entry) in &state.entries {
            if !entry.is_unknown() {
                continue;
            }
            match state.resolved(number, entry, &states, &balances) {
                Found::Entry(entry) => changes.push((number, entry)),
                Found::Unclear => {
                    found.unclear.push((number, entry.payment.clone()));
                    changes.push((number, None));
                }
                Found::NotSaid if entry.economy.is_some() => {
                    let economy = entry.economy.clone().unwrap_or_default();
                    let one = (number, entry.payment.clone(), economy);
                    found.waiting.push(one);
                }
                Found::NotSaid => {}
            }
        }
        for (number, _) in &found.unclear {
            self.set_aside(&state, *number)?;
        }
        if !changes.is_empty() {
            state.write(&changes)?;
        }
        let decided: Vec<_> = state
            .entries
            .iter()
            .filter(|(_, entry)| entry.origin == Origin::FoundOut && !entry.has_ended)
            .filter_map(|(&number, entry)| Some((number, entry.clone(), entry.wanted?)))
            .collect();
        drop(state);
        for (number, entry, wanted) in decided {
            // If it fails, the next start tries again.
            let _ = self.settle(bank, number, entry, wanted);
        }
        Ok(found)
    }

    /// The payments from before the start nobody has decided about yet. [`resolve`](Self::resolve)
    /// comes first.
    pub fn pending(&self) -> Vec<(u64, Payment)> {
        let state = self.lock();
        let old = state.entries.iter();
        let old = old.filter(|(_, entry)| {
            entry.origin == Origin::FoundOut && !entry.has_ended && entry.wanted.is_none()
        });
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
    /// yet gets it now. Nobody is charged any more, except whoever had paid with a number and has
    /// their money back through a crash. If that fails, the payment stays open. An unknown number is
    /// none that is open.
    pub fn done(&self, bank: &dyn Bank, number: u64) -> Result<(), Unpaid> {
        let Some(entry) = self.entry(number) else {
            return Ok(());
        };
        let has_paid = entry.moved()[0] || entry.is_lost;
        self.settle(bank, number, entry, [has_paid, true])
    }

    /// Nothing has come of what the payment is for: the money goes back. If that fails, such as
    /// because whoever got it has spent it, the payment stays open.
    pub fn back(&self, bank: &dyn Bank, number: u64) -> Result<(), Unpaid> {
        let Some(entry) = self.entry(number) else {
            return Ok(());
        };
        self.settle(bank, number, entry, [false; 2])
    }

    /// The economy with this id tells that payments with these numbers are on the disk. Answers
    /// whether one of them is from here: then call [`strike`](Self::strike), off the tick. This
    /// itself touches no file and never waits for one. It may come at any time once a number is
    /// written down, also before the payment has returned.
    pub fn saved(&self, economy: &str, ids: impl IntoIterator<Item = u128>) -> bool {
        let mut numbers = self.numbers.lock();
        let mut is_ours = false;
        if numbers.is_empty() {
            return is_ours;
        }
        for id in ids {
            if let Some(one) = numbers.get_mut(&id).filter(|one| one.economy == economy) {
                one.is_saved = true;
                is_ours = true;
            }
        }
        is_ours
    }

    /// Forgets the payments that are over and that the economy has told to be
    /// [`saved`](Self::saved). It asks nobody.
    pub fn strike(&self) -> Result<(), Unpaid> {
        let saved = |entry: &Entry| entry.ids().all(|(_, id)| self.numbers.is_saved(id));
        let over: Vec<_> = {
            let state = self.lock();
            let over = state.entries.iter();
            let over = over.filter(|(_, entry)| entry.is_over() && saved(entry));
            over.map(|(&number, _)| number).collect()
        };
        self.end(&over)
    }

    /// Asks the economy about the payments that are over, and forgets those it has saved. Answers
    /// whether there are more it has still to save: then look again later, but rarely, as most
    /// economies [tell](Self::saved).
    pub fn look(&self, bank: &dyn Bank) -> bool {
        let over: Vec<_> = {
            let state = self.lock();
            let over = state.entries.iter();
            let over = over.filter(|(_, entry)| entry.is_over());
            over.map(|(&number, entry)| (number, entry.clone()))
                .collect()
        };
        let (mut saved, mut goes_on) = (Vec::new(), false);
        for (number, entry) in over {
            let states = entry
                .ids()
                .map(|(economy, id)| self.state(bank, economy, id));
            match states.max_by_key(|state| *state as u8) {
                None | Some(PaymentState::Saved) => saved.push(number),
                Some(PaymentState::Pending) => goes_on = true,
                // The economy is gone or has lost it: the next start puts it right.
                Some(PaymentState::No | PaymentState::Unknown) => {}
            }
        }
        // If it cannot be written, the next start looks again.
        let _ = self.end(&saved);
        goes_on
    }

    /// What the economy has told about a payment, or says now.
    fn state(&self, bank: &dyn Bank, economy: &str, id: u128) -> PaymentState {
        if self.numbers.is_saved(id) {
            return PaymentState::Saved;
        }
        let state = bank.state(economy, id);
        if state == PaymentState::Saved {
            // It tells each only once, and has perhaps told this one before the start.
            self.saved(economy, [id]);
        }
        state
    }

    /// Brings the money where it is to stay and ends the payment, once that is saved.
    fn settle(
        &self,
        bank: &dyn Bank,
        number: u64,
        entry: Entry,
        wanted: [bool; 2],
    ) -> Result<(), Unpaid> {
        let had = entry.moved();
        let mut brought = self.bring(bank, number, entry, wanted);
        if brought == Err(Unpaid::Poor) && wanted[0] && !had[0] {
            // They have spent what the crash had given back. Whoever sold something gets their money.
            let Some(entry) = self.entry(number) else {
                return Ok(());
            };
            brought = self.bring(bank, number, entry, [false, true]);
        }
        brought?;
        let entry = self.entry(number);
        let Some(mut entry) = entry.filter(|entry| entry.ids().next().is_some()) else {
            return self.end(&[number]);
        };
        // All are asked, as each answer counts for later.
        let open = entry
            .ids()
            .filter(|(economy, id)| self.state(bank, economy, *id) != PaymentState::Saved);
        if open.count() == 0 {
            return self.end(&[number]);
        }
        entry.wanted = Some(entry.moved());
        entry.is_lost = false;
        let written = self.lock().write(&[(number, Some(entry))]);
        written.map_err(|_| Unpaid::NotNoted)?;
        // It may have been told since it was asked, when this was not over yet.
        self.strike()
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
        let amount = entry.payment.amount;
        // Only the plugin that has the money of a payment can give it back.
        let economy = entry.economy.clone().or_else(|| bank.economy(giver, taker));
        let mut id = economy.is_some().then(new_id);
        entry.economy.clone_from(&economy);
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
                    id,
                });
            }
            let written = state.write(&[(number, Some(entry.clone()))]);
            written.map_err(|_| Unpaid::NotNoted)?;
        }
        if let (Some(economy), Some(once)) = (economy, id) {
            let mut paid = bank.pay_once(&economy, once, (giver, taker), amount);
            if paid == Once::Unclear {
                paid = match bank.state(&economy, once) {
                    PaymentState::Saved | PaymentState::Pending => Once::Paid,
                    PaymentState::No => Once::Refused(Unpaid::Failed),
                    PaymentState::Unknown => Once::Unclear,
                };
            }
            match paid {
                Once::Paid => return Ok(()),
                Once::Refused(why) => {
                    entry.moves.truncate(first);
                    // If this fails, the next line writes the whole file, and the number tells.
                    let _ = self.lock().write(&[(number, Some(entry))]);
                    return Err(why);
                }
                Once::Unclear => {
                    // Nothing is repeated: the next start asks again.
                    if let Some(entry) = self.lock().entries.get_mut(&number) {
                        entry.origin = Origin::Unknown;
                    }
                    return Err(Unpaid::Failed);
                }
                Once::Unsupported => {
                    id = None;
                    entry.moves[first..].iter_mut().for_each(|one| one.id = id);
                    if entry.ids().next().is_none() {
                        entry.economy = None;
                    }
                    let written = self.lock().write(&[(number, Some(entry.clone()))]);
                    written.map_err(|_| Unpaid::NotNoted)?;
                }
            }
        }
        let Err(why) = bank.pay(giver, taker, amount) else {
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

    /// The payments are over. One stays as an explanation while somebody in it has another open one.
    fn end(&self, numbers: &[u64]) -> Result<(), Unpaid> {
        if numbers.is_empty() {
            return Ok(());
        }
        let mut state = self.lock();
        for number in numbers {
            if let Some(entry) = state.entries.get_mut(number) {
                entry.has_ended = true;
            }
        }
        let ended = state.entries.iter().filter(|(_, entry)| entry.has_ended);
        let changes: Vec<_> = ended
            .filter_map(|(number, entry)| {
                let stays = state.explains(entry);
                let is_new = numbers.contains(number);
                (!stays || is_new).then(|| (*number, stays.then(|| entry.clone())))
            })
            .collect();
        let written = state.write(&changes);
        written.map_err(|_| Unpaid::NotNoted)
    }

    fn entry(&self, number: u64) -> Option<Entry> {
        let state = self.lock();
        let entry = state.entries.get(&number);
        entry
            .filter(|entry| !entry.is_unknown() && !entry.has_ended)
            .cloned()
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

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.lock().entries.is_empty()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What an economy says about a number, as far as it can be trusted.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Told {
    Made,
    No,
    /// Perhaps the economy is there at the next start.
    NotNow,
    Never,
}

impl Told {
    fn of(state: PaymentState, id: u128) -> Self {
        let is_forgotten = || now_ms().saturating_sub(made_at(id)) > KEPT_MS;
        match state {
            PaymentState::Saved | PaymentState::Pending => Self::Made,
            _ if is_forgotten() => Self::Never,
            PaymentState::No => Self::No,
            PaymentState::Unknown => Self::NotNow,
        }
    }
}

/// What came out about a payment after a start.
enum Found {
    /// How it stands; `None` if it is over.
    Entry(Option<Entry>),
    /// Nobody will ever know.
    Unclear,
    /// Nobody says today.
    NotSaid,
}

impl State {
    /// How a payment stands, by what the economies say about numbers and by balances.
    fn resolved(
        &self,
        number: u64,
        entry: &Entry,
        states: &BTreeMap<u128, Told>,
        balances: &BTreeMap<u128, f64>,
    ) -> Found {
        let told = |one: &Move| one.id.and_then(|id| states.get(&id).copied());
        if entry
            .moves
            .iter()
            .any(|one| told(one) == Some(Told::NotNow))
        {
            return Found::NotSaid;
        }
        if entry.moves.iter().any(|one| told(one) == Some(Told::Never)) {
            return Found::Unclear;
        }
        let mut now = Entry {
            origin: Origin::FoundOut,
            ..entry.clone()
        };
        now.moves.retain(|one| told(one) != Some(Told::No));
        let (mut is_clear, mut is_answered) = (true, true);
        for (side, player) in entry.payment.players().into_iter().enumerate() {
            let Some(player) = player else { continue };
            if !now
                .moves
                .iter()
                .any(|one| one.side == side && one.id.is_none())
            {
                continue;
            }
            let Some(&balance) = balances.get(&player) else {
                is_answered = false;
                continue;
            };
            let found = self.found(player, balance, (number, side), states);
            let mut found = found.into_iter();
            match (found.next(), found.next()) {
                (Some(moved), None) => {
                    now.base[side] = moved;
                    now.moves.retain(|one| one.side != side);
                }
                _ => is_clear = false,
            }
        }
        if !is_answered {
            return Found::NotSaid;
        }
        if entry.has_ended {
            return Found::Entry(None);
        }
        if !is_clear {
            return Found::Unclear;
        }
        let was_numbered = entry.moves.iter().any(|one| told(one) == Some(Told::No));
        now.is_lost = (entry.is_lost || was_numbered && entry.moved()[0]) && !now.moved()[0];
        Found::Entry(Some(now))
    }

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
    fn found(
        &self,
        player: u128,
        balance: f64,
        one: (u64, usize),
        states: &BTreeMap<u128, Told>,
    ) -> BTreeSet<bool> {
        let mut steps = Vec::new();
        for (&number, entry) in self.entries.iter().filter(|(_, entry)| entry.is_unknown()) {
            for step in &entry.moves {
                let told = step.id.and_then(|id| states.get(&id));
                if told == Some(&Told::No) {
                    continue;
                }
                if entry.payment.players()[step.side] == Some(player) {
                    let by = entry.by(step.side, step.to);
                    let (seq, before) = (step.seq, step.before);
                    let is_certain = entry.has_ended || told == Some(&Told::Made);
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
        self.numbers.follow(&self.entries);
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

fn now_ms() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(0))
}

/// A UUID that begins with the time in milliseconds (version 7); the rest is random.
fn new_id() -> u128 {
    let half = || u128::from(RandomState::new().hash_one(()));
    let random = half() << 64 | half();
    let version = 0x7 << 76 | 0b10 << 62;
    let free = !(0xf << 76 | 0b11 << 62) & ((1 << 80) - 1);
    u128::from(now_ms()) << 80 | random & free | version
}

/// When a number was made, in milliseconds since 1970.
fn made_at(id: u128) -> u64 {
    u64::try_from(id >> 80).unwrap_or(u64::MAX)
}
