//! What something costs, in items or money, and money that is on its way.
//!
//! Items and what they are for can be kept in one place, the player's own data. Money lies with
//! another plugin, which saves it whenever it wants, so the [`Ledger`] writes each payment down
//! before the money moves, and once more when what it was for is safe. `soulkit-server` does both
//! for players: `soulkit_server::Till`.
//!
//! ```
//! use soulkit::price::{Bank, Ledger, Payment, Unpaid};
//! # use std::sync::Mutex;
//! # struct Purse(Mutex<f64>);
//! # impl Bank for Purse {
//! #     fn balance(&self, _: u128) -> Option<f64> { Some(*self.0.lock().unwrap()) }
//! #     fn pay(&self, from: Option<u128>, _: Option<u128>, amount: f64) -> Result<(), Unpaid> {
//! #         *self.0.lock().unwrap() -= if from.is_some() { amount } else { -amount };
//! #         Ok(())
//! #     }
//! # }
//! # let folder = soulkit::testing::folder("price-example");
//! # let (anna, now_ms, bank) = (1, 1_800_000_000_000, Purse(Mutex::new(100.0)));
//! let (ledger, _) = Ledger::open(&folder)?;
//! let fee = Payment::new(30.0, "into the zoo").from(anna);
//! let number = ledger.pay(&bank, now_ms, fee).unwrap();
//! assert_eq!(bank.balance(anna), Some(70.0));
//! // The gate does not open. Otherwise it would be `done`, as soon as that is on the disk.
//! ledger.back(&bank, number).unwrap();
//! assert_eq!(bank.balance(anna), Some(100.0));
//! # Ok::<(), std::io::Error>(())
//! ```

mod chain;
mod ledger;
#[cfg(test)]
mod tests;

pub use ledger::{FILE, Ledger, OPEN};

use crate::message::{Message, Tone};

/// What something costs.
#[derive(Clone, Debug, PartialEq)]
pub enum Price {
    /// So many of an item, by its id. Only ordinary ones count, without a name, enchantments or
    /// anything else of their own.
    Items {
        /// Which, such as `minecraft:diamond`.
        item: String,
        /// How many.
        count: u32,
    },
    /// Money, in the currency the plugin that keeps it takes by default.
    Money(f64),
}

/// Money that goes from somebody to somebody for something.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Payment {
    /// Who pays; `None` if the server does.
    pub from: Option<u128>,
    /// Who gets it; `None` if nobody does.
    pub to: Option<u128>,
    /// How much.
    pub amount: f64,
    /// What it is for, so that the plugin can tell after a crash whether that took place, and an
    /// admin knows what it was.
    pub what: String,
    /// Whether what it is for is kept in the data of the player who pays. `soulkit-server` settles
    /// such a payment itself.
    pub is_with_player: bool,
}

impl Payment {
    /// So much for something.
    pub fn new(amount: f64, what: impl Into<String>) -> Self {
        Self {
            from: None,
            to: None,
            amount,
            what: what.into(),
            is_with_player: false,
        }
    }

    /// A player pays.
    #[must_use]
    pub const fn from(mut self, player: u128) -> Self {
        self.from = Some(player);
        self
    }

    /// A player gets it.
    #[must_use]
    pub const fn to(mut self, player: u128) -> Self {
        self.to = Some(player);
        self
    }

    /// The players by side: who pays, who gets it.
    const fn players(&self) -> [Option<u128>; 2] {
        [self.from, self.to]
    }
}

/// Why nothing was paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Unpaid {
    /// Whoever pays has too little.
    Poor,
    /// No plugin keeps money.
    NoEconomy,
    /// The payment cannot be written down, and without that no money moves.
    NotNoted,
    /// It did not work for another reason.
    Failed,
}

impl Unpaid {
    /// What a player is told; `cost` is the price as they read it.
    pub fn message(self, cost: Message) -> Message {
        let line = match self {
            Self::Poor => Message::new("common.price.poor").arg(cost),
            Self::NoEconomy => Message::new("common.price.no-economy").arg(cost),
            Self::NotNoted => Message::new("common.price.not-noted"),
            Self::Failed => Message::new("common.price.failed"),
        };
        line.tone(Tone::Error)
    }
}

/// Whoever keeps the players' money. It is never called while the [`Ledger`] holds a lock.
pub trait Bank {
    /// What a player has; `None` if nobody can say.
    fn balance(&self, player: u128) -> Option<f64>;

    /// Moves money. Without `from` or `to` the server pays or gets it.
    fn pay(&self, from: Option<u128>, to: Option<u128>, amount: f64) -> Result<(), Unpaid>;
}

/// Takes `count` things from stacks of these sizes, the first ones first: which stacks change, and
/// how many stay in each. `None` if there are too few.
///
/// ```
/// use soulkit::price::take;
///
/// assert_eq!(take(&[0, 5, 64, 9], 10), Some(vec![(1, 0), (2, 59)]));
/// assert_eq!(take(&[3, 3], 7), None);
/// ```
pub fn take(stacks: &[u32], count: u32) -> Option<Vec<(usize, u32)>> {
    let (mut open, mut changed) = (count, Vec::new());
    for (at, &size) in stacks.iter().enumerate() {
        let taken = size.min(open);
        if taken > 0 {
            changed.push((at, size - taken));
            open -= taken;
        }
    }
    (open == 0).then_some(changed)
}
