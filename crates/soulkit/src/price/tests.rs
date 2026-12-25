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

/// An economy: the balances of Anna and Ben, after each change. A crash gives back any of those
/// since the last one that is safe.
struct Economy {
    states: Mutex<Vec<[f64; 2]>>,
    safe: Cell<usize>,
    /// Steps until the server is killed.
    left: Cell<u32>,
    refuses: Cell<Option<Unpaid>>,
}

impl Economy {
    fn new(balances: [f64; 2], left: u32) -> Self {
        Self {
            states: Mutex::new(vec![balances]),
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

    fn states(&self) -> Vec<[f64; 2]> {
        self.states.lock().unwrap().clone()
    }

    fn now(&self) -> [f64; 2] {
        *self.states().last().unwrap()
    }

    fn change(&self, player: Option<u128>, by: f64) {
        let Some(player) = player else { return };
        let mut now = self.now();
        now[usize::from(player == BEN)] += by;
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
    assert_eq!(ledger.resolve(bank).unwrap(), []);
    for (number, _) in ledger.pending() {
        if has_happened {
            ledger.done(bank, number).unwrap();
        } else {
            ledger.back(bank, number).unwrap();
        }
        bank.save();
    }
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

/// How the first life goes on after the payment.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Deed {
    TakesPlace,
    Fails,
}

/// One payment, with the server killed at any step and once more at any step after the start.
/// Answers how often it was killed.
fn killed_everywhere(name: &str, payment: &Payment, deed: Deed) -> u32 {
    let folder = folder(name);
    let (first, second, third) = (folder.join("1"), folder.join("2"), folder.join("3"));
    let mut kills = 0;
    for left in 0.. {
        copy(&folder.join("none"), &first);
        let bank = Economy::new([100.0, 100.0], left);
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
            bank.save();
        });
        for &saved in &bank.states()[bank.safe.get()..] {
            for left in 0.. {
                copy(&first, &second);
                let bank = Economy::new(saved, left);
                let is_through = live(|| settle(&second, &bank, is_saved.get())).is_some();
                for &saved in &bank.states()[bank.safe.get()..] {
                    copy(&second, &third);
                    let bank = Economy::new(saved, u32::MAX);
                    settle(&third, &bank, is_saved.get());
                    let [anna, ben] = bank.now();
                    let case = format!("{payment:?}, {deed:?}, {left} steps, {saved:?}");
                    if is_saved.get() {
                        let is_right = |player, now: f64, paid: f64| match player {
                            None => (now - 100.0).abs() < 0.001,
                            // The economy may have forgotten a payment: nobody is charged again.
                            Some(_) if paid < 0.0 => (90.0..=100.0).contains(&now),
                            Some(_) => (now - 100.0 - paid).abs() < 0.001,
                        };
                        assert!(is_right(payment.from, anna, -10.0), "{case}: {anna}");
                        assert!(is_right(payment.to, ben, 10.0), "{case}: {ben}");
                    } else {
                        assert_eq!([anna, ben], [100.0, 100.0], "{case}");
                    }
                    assert!(!third.join(OPEN).exists(), "{case}");
                    assert_eq!(opened(&third).pending(), [], "{case}");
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
    let mut kills = 0;
    for (name, payment) in [("fee", fee), ("sale", sale), ("reward", reward)] {
        for deed in [Deed::TakesPlace, Deed::Fails] {
            kills += killed_everywhere(&format!("price-{name}-{deed:?}"), &payment, deed);
        }
    }
    assert!(kills > 40, "{kills}");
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
        let bank = Economy::new(states[at], u32::MAX);
        let ledger = opened(&path);
        // Money that has gone and come back can leave the same balance twice.
        if !ledger.resolve(&bank).unwrap().is_empty() {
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
    assert_eq!(ledger.resolve(&bank).unwrap(), [(number, fee)]);
    assert_eq!((ledger.pending(), bank.now()[0]), (vec![], 73.0));
    let kept = fs::read_to_string(folder.join(OPEN)).unwrap();
    assert!(
        kept.contains("a fee") && kept.lines().count() == 1,
        "{kept}"
    );
    let ledger = opened(&folder);
    assert_eq!(ledger.resolve(&bank).unwrap(), []);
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
        assert_eq!(ledger.resolve(&bank).unwrap(), []);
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
    assert_eq!(opened(&folder).resolve(&bank).unwrap(), []);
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
    assert_eq!(opened(&folder).resolve(&bank).unwrap(), []);
}
