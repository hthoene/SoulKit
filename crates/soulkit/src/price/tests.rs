//! Payments with a server that is killed at every step, once and twice, and an economy that has
//! saved any of its states.

use std::cell::Cell;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::Path;
use std::sync::Mutex;

use super::*;
use crate::testing::{Rng, folder};

const ANNA: u128 = 1;
const BEN: u128 = 2;
const NOW: u64 = 1_800_000_000_000;

/// The server is gone.
struct Killed;

/// The balances of Anna and Ben, and the numbers of the payments that were made.
type Books = ([f64; 2], Vec<u128>);

/// An economy: its books after each change. A crash gives back any of those since the last one that
/// is safe.
struct Economy {
    states: Mutex<Vec<Books>>,
    /// Whether it takes payments with a number, and what it says to one first.
    numbered: Option<Once>,
    safe: Cell<usize>,
    /// Steps until the server is killed.
    left: Cell<u32>,
    refuses: Cell<Option<Unpaid>>,
}

impl Economy {
    fn new(balances: [f64; 2], left: u32) -> Self {
        Self::with((balances, Vec::new()), left, None)
    }

    fn with(books: Books, left: u32, numbered: Option<Once>) -> Self {
        Self {
            states: Mutex::new(vec![books]),
            numbered,
            safe: Cell::new(0),
            left: Cell::new(left),
            refuses: Cell::new(None),
        }
    }

    fn step(&self) {
        let Some(left) = self.left.get().checked_sub(1) else {
            resume_unwind(Box::new(Killed));
        };
        self.left.set(left);
    }

    fn states(&self) -> Vec<Books> {
        self.states.lock().unwrap().clone()
    }

    fn now(&self) -> [f64; 2] {
        self.states().last().unwrap().0
    }

    fn change(&self, player: Option<u128>, by: f64) {
        let Some(player) = player else { return };
        let mut now = self.states().pop().unwrap();
        now.0[usize::from(player == BEN)] += by;
        self.states.lock().unwrap().push(now);
        self.step();
    }

    /// All of it is saved, as it is by the time a payment ends.
    fn save(&self) {
        self.safe.set(self.states().len() - 1);
    }
}

impl Bank for Economy {
    fn balance(&self, player: u128) -> Option<f64> {
        Some(self.now()[usize::from(player == BEN)])
    }

    fn pay(&self, from: Option<u128>, to: Option<u128>, amount: f64) -> Result<(), Unpaid> {
        self.step();
        if let Some(why) = self.refuses.get() {
            return Err(why);
        }
        if from.is_some_and(|from| self.balance(from) < Some(amount)) {
            return Err(Unpaid::Poor);
        }
        self.change(from, -amount);
        self.change(to, amount);
        Ok(())
    }

    fn economy(&self, _: Option<u128>, _: Option<u128>) -> Option<String> {
        self.numbered.map(|_| "bank".to_owned())
    }

    fn pay_once(
        &self,
        economy: &str,
        id: u128,
        (from, to): (Option<u128>, Option<u128>),
        amount: f64,
    ) -> Once {
        self.step();
        let numbered = self.numbered.unwrap();
        let (mut now, mut made) = self.states().pop().unwrap();
        assert!(economy == "bank" && !made.contains(&id));
        if matches!(numbered, Once::Unsupported | Once::Refused(_)) {
            return numbered;
        }
        for (player, by) in [(from, -amount), (to, amount)] {
            let Some(player) = player else { continue };
            now[usize::from(player == BEN)] += by;
        }
        if now[0] < 0.0 || now[1] < 0.0 {
            return Once::Refused(Unpaid::Poor);
        }
        made.push(id);
        self.states.lock().unwrap().push((now, made));
        self.step();
        numbered
    }

    fn state(&self, _: &str, id: u128) -> PaymentState {
        let states = self.states();
        let is_made = |(_, made): &Books| made.contains(&id);
        if is_made(&states[self.safe.get()]) {
            PaymentState::Saved
        } else if is_made(states.last().unwrap()) {
            PaymentState::Pending
        } else {
            PaymentState::No
        }
    }
}

/// Runs a life of the server; `None` if it was killed.
fn live<T>(life: impl FnOnce() -> T) -> Option<T> {
    match catch_unwind(AssertUnwindSafe(life)) {
        Ok(ended) => Some(ended),
        Err(why) if why.is::<Killed>() => None,
        Err(why) => resume_unwind(why),
    }
}

fn opened(folder: &Path) -> Ledger {
    let (ledger, problems) = Ledger::open(folder).unwrap();
    assert_eq!(problems, []);
    ledger
}

/// What the plugin does after a start.
fn settle(folder: &Path, bank: &Economy, has_happened: bool) {
    let ledger = opened(folder);
    assert_eq!(ledger.resolve(bank).unwrap(), Resolved::default());
    for (number, _) in ledger.pending() {
        if has_happened {
            ledger.done(bank, number).unwrap();
        } else {
            ledger.back(bank, number).unwrap();
        }
        if payment_ends_saved(bank.numbered) {
            bank.save();
        }
    }
    let goes_on = ledger.look(bank);
    assert!(!payment_ends_saved(bank.numbered) || !goes_on);
}

/// What a crash can leave of a folder with the ledger.
fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for file in [FILE, OPEN] {
        match fs::read(from.join(file)) {
            Ok(content) => fs::write(to.join(file), content).unwrap(),
            Err(_) => drop(fs::remove_file(to.join(file))),
        }
    }
}

/// Without numbers the economy has to have saved by the time a payment ends.
fn payment_ends_saved(numbered: Option<Once>) -> bool {
    matches!(numbered, None | Some(Once::Unsupported))
}

/// How the first life goes on after the payment.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Deed {
    TakesPlace,
    Fails,
}

/// One payment, with the server killed at any step and once more at any step after the start.
/// Answers how often it was killed.
fn killed_everywhere(name: &str, payment: &Payment, deed: Deed, numbered: Option<Once>) -> u32 {
    let folder = folder(name);
    let (first, second, third) = (folder.join("1"), folder.join("2"), folder.join("3"));
    let mut kills = 0;
    for left in 0.. {
        copy(&folder.join("none"), &first);
        let bank = Economy::with(([100.0; 2], Vec::new()), left, numbered);
        let is_saved = Cell::new(false);
        let whole = live(|| {
            let ledger = opened(&first);
            let is_paid_before = payment.from.is_some();
            let number = if is_paid_before {
                ledger.pay(&bank, NOW, payment.clone()).unwrap()
            } else {
                ledger.begin(NOW, payment.clone()).unwrap()
            };
            bank.step();
            if deed == Deed::TakesPlace {
                is_saved.set(true);
                bank.step();
                ledger.done(&bank, number).unwrap();
            } else {
                ledger.back(&bank, number).unwrap();
            }
            if payment_ends_saved(numbered) {
                bank.save();
            }
        });
        for saved in &bank.states()[bank.safe.get()..] {
            for left in 0.. {
                copy(&first, &second);
                let bank = Economy::with(saved.clone(), left, numbered);
                let is_through = live(|| settle(&second, &bank, is_saved.get())).is_some();
                for saved in &bank.states()[bank.safe.get()..] {
                    copy(&second, &third);
                    let bank = Economy::with(saved.clone(), u32::MAX, numbered);
                    settle(&third, &bank, is_saved.get());
                    let [anna, ben] = bank.now();
                    let case = format!("{payment:?}, {deed:?}, {left} steps, {saved:?}");
                    if is_saved.get() {
                        let is_right = |player, now: f64, paid: f64| match player {
                            None => (now - 100.0).abs() < 0.001,
                            // The economy may have forgotten a payment: nobody is charged again.
                            Some(_) if paid < 0.0 && payment_ends_saved(numbered) => {
                                (90.0..=100.0).contains(&now)
                            }
                            Some(_) => (now - 100.0 - paid).abs() < 0.001,
                        };
                        assert!(is_right(payment.from, anna, -10.0), "{case}: {anna}");
                        assert!(is_right(payment.to, ben, 10.0), "{case}: {ben}");
                    } else {
                        assert_eq!([anna, ben], [100.0, 100.0], "{case}");
                    }
                    assert!(!third.join(OPEN).exists(), "{case}");
                    assert_eq!(opened(&third).pending(), [], "{case}");
                    // Once the economy has saved, nothing stays.
                    bank.save();
                    let ledger = opened(&third);
                    assert_eq!(ledger.resolve(&bank).unwrap(), Resolved::default());
                    assert!(!ledger.look(&bank) && ledger.is_empty(), "{case}");
                }
                if is_through {
                    break;
                }
                kills += 1;
            }
        }
        if whole.is_some() {
            break;
        }
        kills += 1;
    }
    kills
}

#[test]
fn nobody_pays_twice_or_loses_anything_wherever_the_server_is_killed() {
    let fee = Payment::new(10.0, "a fee").from(ANNA);
    let sale = Payment::new(10.0, "a sale").from(ANNA).to(BEN);
    let reward = Payment::new(10.0, "a reward").to(BEN);
    let economies = [
        None,
        Some(Once::Paid),
        Some(Once::Unclear),
        Some(Once::Unsupported),
    ];
    let mut kills = 0;
    for (name, payment) in [("fee", fee), ("sale", sale), ("reward", reward)] {
        for deed in [Deed::TakesPlace, Deed::Fails] {
            for (at, numbered) in economies.into_iter().enumerate() {
                let name = format!("price-{name}-{deed:?}-{at}");
                kills += killed_everywhere(&name, &payment, deed, numbered);
            }
        }
    }
    assert!(kills > 160, "{kills}");
}

#[test]
fn many_payments_of_one_player_are_told_apart_after_a_crash() {
    let folder = folder("price-many");
    let path = folder.join("now");
    let mut unclear = 0;
    for seed in 0..200 {
        let mut rng = Rng::new(seed);
        copy(&folder.join("none"), &path);
        let bank = Economy::new([100.0, 100.0], rng.below(25));
        // What has been bought and is on the disk.
        let bought = Mutex::new(Vec::new());
        live(|| {
            let ledger = opened(&path);
            let mut open = Vec::new();
            loop {
                let one = rng.pick(&open).copied();
                match (rng.below(4), one) {
                    (0, Some(number)) => {
                        open.retain(|open| *open != number);
                        ledger.back(&bank, number).unwrap();
                        bank.save();
                    }
                    (1, Some(number)) => {
                        open.retain(|open| *open != number);
                        bought.lock().unwrap().push(number);
                        bank.step();
                        ledger.done(&bank, number).unwrap();
                        bank.save();
                    }
                    _ if bank.now()[0] >= 10.0 => {
                        let payment = Payment::new(10.0, "a ride").from(ANNA);
                        open.push(ledger.pay(&bank, NOW, payment).unwrap());
                    }
                    _ => bank.step(),
                }
            }
        });
        let bought = bought.into_inner().unwrap();
        let states = bank.states();
        let from = bank.safe.get();
        let at = from + rng.below(u32::try_from(states.len() - from).unwrap()) as usize;
        let bank = Economy::with(states[at].clone(), u32::MAX, None);
        let ledger = opened(&path);
        // Money that has gone and come back can leave the same balance twice.
        if !ledger.resolve(&bank).unwrap().unclear.is_empty() {
            unclear += 1;
            continue;
        }
        for (number, _) in ledger.pending() {
            let is_bought = bought.contains(&number);
            let settle = if is_bought {
                Ledger::done
            } else {
                Ledger::back
            };
            settle(&ledger, &bank, number).unwrap();
        }
        let price: f64 = bought.iter().map(|_| 10.0).sum();
        let has = bank.now()[0];
        assert!((100.0 - price..=100.0).contains(&has), "seed {seed}: {has}");
        assert_eq!(ledger.pending(), []);
    }
    assert!(unclear < 20, "{unclear}");
}

#[test]
fn what_nobody_can_decide_is_kept_for_an_admin() {
    let folder = folder("price-unclear");
    let bank = Economy::new([100.0, 100.0], u32::MAX);
    let ledger = opened(&folder);
    let fee = Payment::new(10.0, "a fee").from(ANNA);
    let number = ledger.pay(&bank, NOW, fee.clone()).unwrap();
    assert_eq!(ledger.pending(), []);
    // Anna has spent something elsewhere as well, and the economy has saved it.
    let bank = Economy::new([73.0, 100.0], u32::MAX);
    let ledger = opened(&folder);
    assert_eq!(ledger.resolve(&bank).unwrap().unclear, [(number, fee)]);
    assert_eq!((ledger.pending(), bank.now()[0]), (vec![], 73.0));
    let kept = fs::read_to_string(folder.join(OPEN)).unwrap();
    assert!(
        kept.contains("a fee") && kept.lines().count() == 1,
        "{kept}"
    );
    let ledger = opened(&folder);
    assert_eq!(ledger.resolve(&bank).unwrap(), Resolved::default());
}

#[test]
fn a_refused_payment_changes_nothing() {
    let folder = folder("price-refused");
    let bank = Economy::new([5.0, 100.0], u32::MAX);
    let ledger = opened(&folder);
    let sale = |amount| Payment::new(amount, "a sale").from(ANNA).to(BEN);
    assert_eq!(ledger.pay(&bank, NOW, sale(10.0)), Err(Unpaid::Poor));
    assert_eq!(ledger.pay(&bank, NOW, sale(f64::NAN)), Err(Unpaid::Failed));
    assert_eq!(ledger.pay(&bank, NOW, sale(-1.0)), Err(Unpaid::Failed));
    for why in [Unpaid::Poor, Unpaid::Failed] {
        bank.refuses.set(Some(why));
        assert_eq!(ledger.pay(&bank, NOW, sale(1.0)), Err(why));
    }
    bank.refuses.set(None);
    assert_eq!(bank.now(), [5.0, 100.0]);

    // Ben has spent it before it goes back: it stays open and can be tried again.
    let number = ledger.pay(&bank, NOW, sale(5.0)).unwrap();
    bank.change(Some(BEN), -105.0);
    assert_eq!(ledger.back(&bank, number), Err(Unpaid::Poor));
    bank.change(Some(BEN), 7.0);
    ledger.back(&bank, number).unwrap();
    assert_eq!(bank.now(), [5.0, 2.0]);
    // A number is never used again.
    assert!(ledger.pay(&bank, NOW, sale(1.0)).unwrap() > number);
}

#[test]
fn a_torn_line_counts_as_not_written() {
    let folder = folder("price-torn");
    let bank = Economy::new([100.0, 100.0], u32::MAX);
    let ledger = opened(&folder);
    let fee = |what: &str| Payment::new(10.0, what).from(ANNA);
    ledger.pay(&bank, NOW, fee("the first")).unwrap();
    let path = folder.join(FILE);
    let first = fs::read(&path).unwrap().len();
    ledger.pay(&bank, NOW, fee("the second")).unwrap();
    let whole = fs::read(&path).unwrap();
    for end in first..whole.len() {
        fs::write(&path, &whole[..end]).unwrap();
        let ledger = opened(&folder);
        let bank = Economy::new([90.0, 100.0], u32::MAX);
        assert_eq!(ledger.resolve(&bank).unwrap(), Resolved::default());
        assert_eq!(ledger.pending()[0].1, fee("the first"), "{end}");
        assert_eq!(ledger.pending().len(), 1, "{end}");
    }
    // Damage elsewhere is no crash of ours: what can be read counts, the file is kept.
    let mut damaged = b"nonsense\n".to_vec();
    damaged.extend(&whole);
    fs::write(&path, damaged).unwrap();
    let (ledger, problems) = Ledger::open(&folder).unwrap();
    assert_eq!((problems.len(), problems[0].line), (1, Some(1)));
    ledger.resolve(&bank).unwrap();
    assert_eq!(ledger.pending().len(), 2);
    assert_eq!(opened(&folder).resolve(&bank).unwrap(), Resolved::default());
}

#[test]
fn the_file_does_not_grow_without_end() {
    let folder = folder("price-long");
    let bank = Economy::new([100.0, 100.0], u32::MAX);
    let ledger = opened(&folder);
    let fee = |what: String| Payment::new(10.0, what).from(ANNA);
    let stays = ledger.pay(&bank, NOW, fee("stays".to_owned())).unwrap();
    for _ in 0..30 {
        let long = fee("x".repeat(100_000));
        let number = ledger.pay(&bank, NOW, long).unwrap();
        ledger.back(&bank, number).unwrap();
        let size = fs::metadata(folder.join(FILE)).unwrap().len();
        assert!(size < 3 << 20, "{size}");
    }
    ledger.back(&bank, stays).unwrap();
    assert_eq!(bank.now()[0], 100.0);
    assert_eq!(opened(&folder).resolve(&bank).unwrap(), Resolved::default());
}

/// An economy that does not know, or no longer.
struct Silent(PaymentState);

impl Bank for Silent {
    fn balance(&self, _: u128) -> Option<f64> {
        Some(100.0)
    }

    fn pay(&self, _: Option<u128>, _: Option<u128>, _: f64) -> Result<(), Unpaid> {
        panic!("nothing is repeated without a number");
    }

    fn economy(&self, _: Option<u128>, _: Option<u128>) -> Option<String> {
        Some("bank".to_owned())
    }

    fn pay_once(&self, _: &str, _: u128, _: (Option<u128>, Option<u128>), _: f64) -> Once {
        Once::Unclear
    }

    fn state(&self, _: &str, _: u128) -> PaymentState {
        self.0
    }
}

#[test]
fn what_the_economy_does_not_say_is_not_repeated() {
    let folder = folder("price-unknown");
    let fee = Payment::new(10.0, "a fee").from(ANNA);
    let unknown = Silent(PaymentState::Unknown);
    let ledger = opened(&folder);
    assert_eq!(ledger.pay(&unknown, NOW, fee.clone()), Err(Unpaid::Failed));

    // It waits, start after start.
    let ledger = opened(&folder);
    for _ in 0..2 {
        let found = ledger.resolve(&unknown).unwrap();
        let waiting = found.waiting.first().unwrap();
        assert_eq!((&waiting.1, waiting.2.as_str()), (&fee, "bank"));
        assert!(found.unclear.is_empty() && ledger.pending().is_empty());
    }

    // After so long an economy may have forgotten the number, so that its no says nothing.
    let path = folder.join(FILE);
    let text = fs::read_to_string(&path).unwrap();
    let line = text.lines().last().unwrap();
    let mut line: serde_json::Value = serde_json::from_str(line).unwrap();
    let id = line["moves"][0][4].as_str().unwrap().to_owned();
    let id = crate::uuid::read(&id).unwrap() - ((31 * 24 * 60 * 60 * 1000) << 80);
    line["moves"][0][4] = crate::uuid::write(id).into();
    fs::write(&path, format!("{line}\n")).unwrap();
    let no = Silent(PaymentState::No);
    assert_eq!(opened(&folder).resolve(&no).unwrap().unclear[0].1, fee);
    assert!(folder.join(OPEN).exists());
}

/// An economy that tells what it has saved, some of it while it is asked.
struct Telling<'a> {
    bank: &'a Economy,
    ledger: &'a Ledger,
    /// Saves, and tells, right after the next answer.
    is_quick: Cell<bool>,
    asked: Cell<u32>,
    /// So many payments it has told: each only once, and none from before a start.
    told: Cell<usize>,
}

impl<'a> Telling<'a> {
    fn new(bank: &'a Economy, ledger: &'a Ledger) -> Self {
        Self {
            bank,
            ledger,
            is_quick: Cell::new(false),
            asked: Cell::new(0),
            told: Cell::new(bank.states().pop().unwrap().1.len()),
        }
    }

    fn save(&self) -> bool {
        self.bank.save();
        let made = self.bank.states().pop().unwrap().1;
        let told = self.told.replace(made.len());
        self.ledger.saved("bank", made[told..].iter().copied())
    }
}

impl Bank for Telling<'_> {
    fn balance(&self, player: u128) -> Option<f64> {
        self.bank.balance(player)
    }

    fn pay(&self, from: Option<u128>, to: Option<u128>, amount: f64) -> Result<(), Unpaid> {
        self.bank.pay(from, to, amount)
    }

    fn economy(&self, from: Option<u128>, to: Option<u128>) -> Option<String> {
        self.bank.economy(from, to)
    }

    fn pay_once(
        &self,
        economy: &str,
        id: u128,
        accounts: (Option<u128>, Option<u128>),
        amount: f64,
    ) -> Once {
        let paid = self.bank.pay_once(economy, id, accounts, amount);
        if self.is_quick.take() {
            self.save();
        }
        paid
    }

    fn state(&self, economy: &str, id: u128) -> PaymentState {
        self.asked.set(self.asked.get() + 1);
        let state = self.bank.state(economy, id);
        if self.is_quick.take() {
            self.save();
        }
        state
    }
}

#[test]
fn a_payment_goes_as_soon_as_the_economy_tells_that_it_is_saved() {
    let folder = folder("price-told");
    let economy = Economy::with(([100.0; 2], Vec::new()), u32::MAX, Some(Once::Paid));
    let ledger = opened(&folder);
    let bank = Telling::new(&economy, &ledger);
    let pay = || {
        let fee = Payment::new(10.0, "a fee").from(ANNA);
        ledger.pay(&bank, NOW, fee).unwrap()
    };

    // Told after it is over: nobody is asked again.
    let number = pay();
    ledger.done(&bank, number).unwrap();
    assert_eq!(bank.asked.take(), 1);
    ledger.strike().unwrap();
    assert!(!ledger.is_empty() && bank.save());
    ledger.strike().unwrap();
    assert!(ledger.is_empty() && !bank.save() && bank.asked.get() == 0);

    // Told while it is still open: it stays until it is decided.
    let number = pay();
    assert!(bank.save());
    ledger.strike().unwrap();
    assert!(!ledger.is_empty());
    ledger.done(&bank, number).unwrap();
    assert!(ledger.is_empty() && bank.asked.get() == 0);

    // Told before the payment has returned, and just after the economy has said "not yet".
    bank.is_quick.set(true);
    let number = pay();
    ledger.done(&bank, number).unwrap();
    assert!(ledger.is_empty() && bank.asked.get() == 0);
    let number = pay();
    bank.is_quick.set(true);
    ledger.done(&bank, number).unwrap();
    assert!(ledger.is_empty() && bank.asked.take() == 1);

    // Paid and given back: both have to be saved.
    let number = pay();
    assert!(bank.save());
    ledger.back(&bank, number).unwrap();
    ledger.strike().unwrap();
    assert!(!ledger.is_empty() && bank.save());
    ledger.strike().unwrap();
    assert!(ledger.is_empty());
    assert_eq!(economy.now()[0], 60.0);

    // Never told: then asking helps.
    bank.asked.set(0);
    let number = pay();
    ledger.done(&bank, number).unwrap();
    assert!(ledger.look(&bank) && !ledger.is_empty());
    economy.save();
    assert!(!ledger.look(&bank) && ledger.is_empty());
    assert_eq!(bank.asked.get(), 3);
}

#[test]
fn what_is_told_about_other_payments_changes_nothing() {
    let folder = folder("price-told-others");
    let bank = Economy::with(([100.0; 2], Vec::new()), u32::MAX, Some(Once::Paid));
    let ledger = opened(&folder);
    let fee = Payment::new(10.0, "a fee").from(ANNA);
    let number = ledger.pay(&bank, NOW, fee).unwrap();
    ledger.done(&bank, number).unwrap();
    let id = bank.states().pop().unwrap().1[0];
    // A number of another plugin, and ours at another economy.
    assert!(!ledger.saved("bank", [id + 1]) && !ledger.saved("purses", [id]));
    ledger.strike().unwrap();
    assert!(!ledger.is_empty() && ledger.look(&bank));
    assert!(ledger.saved("bank", [id + 1, id]));
}

#[test]
fn an_economy_that_tells_loses_nothing_in_a_crash() {
    let folder = folder("price-told-crash");
    // Side by side, as most of the time goes to the disk.
    std::thread::scope(|scope| {
        for part in 0..4 {
            let path = folder.join(part.to_string());
            scope.spawn(move || told_with_crashes(&path, part * 75..(part + 1) * 75));
        }
    });
}

/// Payments of one player over several crashes, for each seed.
fn told_with_crashes(path: &Path, seeds: std::ops::Range<u64>) {
    for seed in seeds {
        let mut rng = Rng::new(seed);
        copy(&path.join("none"), path);
        // Enough for all of it: who has spent what a crash gave back is not charged again.
        let mut books = ([1000.0, 100.0], Vec::new());
        // What has been bought and is on the disk.
        let bought = Mutex::new(Vec::new());
        for _ in 0..3 {
            let bank = Economy::with(books, rng.below(40), Some(Once::Paid));
            live(|| {
                let ledger = opened(path);
                let telling = Telling::new(&bank, &ledger);
                assert_eq!(ledger.resolve(&telling).unwrap(), Resolved::default());
                for (number, _) in ledger.pending() {
                    let is_bought = bought.lock().unwrap().contains(&number);
                    let settle = if is_bought {
                        Ledger::done
                    } else {
                        Ledger::back
                    };
                    settle(&ledger, &telling, number).unwrap();
                }
                let mut open = Vec::new();
                loop {
                    telling.is_quick.set(rng.below(4) == 0);
                    let one = rng.pick(&open).copied();
                    match (rng.below(6), one) {
                        (0, Some(number)) => {
                            open.retain(|open| *open != number);
                            ledger.back(&telling, number).unwrap();
                        }
                        (1, Some(number)) => {
                            open.retain(|open| *open != number);
                            bought.lock().unwrap().push(number);
                            bank.step();
                            ledger.done(&telling, number).unwrap();
                        }
                        (2, _) => {
                            telling.save();
                            bank.step();
                            ledger.strike().unwrap();
                            // Nothing it has told is asked again.
                            telling.asked.set(0);
                            assert!(!ledger.look(&telling) && telling.asked.get() == 0);
                        }
                        // Not every economy tells each time.
                        (3, _) => bank.save(),
                        _ => {
                            let to = (rng.below(2) == 0).then_some(BEN);
                            let payment = Payment::new(10.0, "a ride").from(ANNA);
                            let payment = Payment { to, ..payment };
                            open.push(ledger.pay(&telling, NOW, payment).unwrap());
                        }
                    }
                }
            });
            let states = bank.states();
            let from = bank.safe.get();
            let left = u32::try_from(states.len() - from).unwrap();
            books = states[from + rng.below(left) as usize].clone();
        }
        let bank = Economy::with(books, u32::MAX, Some(Once::Paid));
        let ledger = opened(path);
        assert_eq!(ledger.resolve(&bank).unwrap(), Resolved::default());
        let bought = bought.into_inner().unwrap();
        for (number, _) in ledger.pending() {
            let settle = if bought.contains(&number) {
                Ledger::done
            } else {
                Ledger::back
            };
            settle(&ledger, &bank, number).unwrap();
        }
        let price: f64 = bought.iter().map(|_| 10.0).sum();
        assert_eq!(bank.now()[0], 1000.0 - price, "seed {seed}");
        bank.save();
        assert!(!ledger.look(&bank) && ledger.is_empty(), "seed {seed}");
    }
}

#[test]
fn what_cannot_be_put_right_after_a_crash_is_not_forgotten() {
    let folder = folder("price-retry");
    let bank = Economy::with(([100.0; 2], Vec::new()), u32::MAX, Some(Once::Paid));
    let ledger = opened(&folder);
    let reward = Payment::new(10.0, "a reward").to(BEN);
    let number = ledger.begin(NOW, reward).unwrap();
    ledger.done(&bank, number).unwrap();
    // The economy has lost it, and does not pay at the first start.
    let busy = Economy::with(
        ([100.0; 2], Vec::new()),
        u32::MAX,
        Some(Once::Refused(Unpaid::Failed)),
    );
    let ledger = opened(&folder);
    assert_eq!(ledger.resolve(&busy).unwrap(), Resolved::default());
    ledger.strike().unwrap();
    assert!(!ledger.look(&busy) && !ledger.is_empty());
    // At the next one it does.
    let bank = Economy::with(([100.0; 2], Vec::new()), u32::MAX, Some(Once::Paid));
    let ledger = opened(&folder);
    assert_eq!(ledger.resolve(&bank).unwrap(), Resolved::default());
    assert_eq!(bank.now(), [100.0, 110.0]);
}

#[test]
fn a_payment_undone_by_a_crash_is_made_again_after_a_second_one() {
    let folder = folder("price-lost");
    let books = ([100.0; 2], Vec::new());
    let paid = Some(Once::Paid);
    let ledger = opened(&folder);
    let fee = Payment::new(10.0, "a fee").from(ANNA);
    let first = Economy::with(books.clone(), u32::MAX, paid);
    let number = ledger.pay(&first, NOW, fee).unwrap();
    // The economy has lost it, and the server is killed again before anybody has decided.
    let bank = Economy::with(books, u32::MAX, paid);
    for _ in 0..2 {
        let ledger = opened(&folder);
        assert_eq!(ledger.resolve(&bank).unwrap(), Resolved::default());
        assert_eq!(ledger.pending().len(), 1);
    }
    let ledger = opened(&folder);
    ledger.done(&bank, number).unwrap();
    assert_eq!(bank.now()[0], 90.0);
}

#[test]
fn what_was_saved_before_a_crash_is_not_waited_for() {
    // From one player to another the same number stands with both sides.
    for (name, to) in [("alone", None), ("both", Some(BEN))] {
        let folder = folder(&format!("price-told-before-{name}"));
        let bank = Economy::with(([100.0; 2], Vec::new()), u32::MAX, Some(Once::Paid));
        let fee = Payment::new(10.0, "a fee").from(ANNA);
        let fee = Payment { to, ..fee };
        let number = opened(&folder).pay(&bank, NOW, fee).unwrap();
        bank.save();
        // After the start it goes back, and the economy only tells about that.
        let ledger = opened(&folder);
        assert_eq!(ledger.resolve(&bank).unwrap(), Resolved::default());
        ledger.back(&bank, number).unwrap();
        let made = bank.states().pop().unwrap().1;
        assert!(made.len() == 2 && ledger.saved("bank", [made[1]]));
        ledger.strike().unwrap();
        assert!(ledger.is_empty());
    }
}
