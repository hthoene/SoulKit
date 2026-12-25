//! Players pay with items or money, and get back what comes to nothing, also after a crash.
//!
//! ```no_run
//! use soulkit::command::Sender;
//! use soulkit::price::Price;
//! use soulkit_server::sdk::{self, data_dir, prelude::*};
//! use soulkit_server::{Texts, Till};
//! use std::sync::Arc;
//!
//! struct Ferry(Till);
//!
//! impl Plugin for Ferry {
//!     fn load(load: &mut Load<Self>) -> Result<Self> {
//!         let texts = Arc::new(Texts::new("ferry"));
//!         let till = Till::open("ferry", &texts, &data_dir()?);
//!         till.load(load)?;
//!         load.on::<event::PlayerBedLeave>().handle(move |ferry, _, event| {
//!             let (player, till, texts) = (event.player(), ferry.0.clone(), Arc::clone(&texts));
//!             let to = event.player().to_u128();
//!             let price = Price::Items { item: "minecraft:emerald".into(), count: 3 };
//!             let cost = till.shown(&price);
//!             ferry.0.charge(to, &price, "over the river", move |paid| match paid {
//!                 // What they have paid for has to be in their own data: where they are, what
//!                 // they carry.
//!                 Ok(paid) if Player::new(player).position().is_ok() => paid.done(),
//!                 Ok(paid) => paid.back(),
//!                 Err(why) => texts.send(Sender::Player(to), vec![why.message(cost)]),
//!             });
//!             Ok(())
//!         })?;
//!         Ok(Self(till))
//!     }
//!     fn enable(&mut self, _: &Ctx<'_>) -> Result<()> {
//!         self.0.enable();
//!         Ok(())
//!     }
//! }
//!
//! sdk::export_plugin!(Ferry);
//! # fn main() {}
//! ```
//!
//! **Items** leave the inventory and are noted in the player's own data in one go. The server saves
//! both together, so after a crash they are either still there or noted, and what is noted goes
//! back. **Money** lies with another plugin: the [`Ledger`] writes each payment down before it
//! moves. What it was for is noted in the player's data, and the payment is over once that is on
//! the disk.
//!
//! For what is not kept in the player's data, such as a plot that is bought, there are
//! [`Till::pay`] and what belongs to it.

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use soulkit::command::Sender;
use soulkit::message::Message;
use soulkit::price::{Bank, FILE, Ledger, OPEN, Payment, Price, Unpaid, take};
use soulshale_plugin::abi::item_stack;
use soulshale_plugin::event::{PlayerJoin, PlayerRespawn};
use soulshale_plugin::nbt::{Compound, Nbt};
use soulshale_plugin::services::{Economy, Refusal};
use soulshale_plugin::{
    Ctx, DataHolder as _, ItemStack, Key, Load, Mode, OfflinePlayer, Owner, Result, Uuid, error,
    raw, scheduler,
};

use crate::{Texts, trouble, who};

/// The currency the plugin with the money takes by default.
const CURRENCY: &str = "";
/// The items a player has paid with while nobody knows what comes of it: `[number, item, count]`
/// for each payment, as JSON.
const HELD: &str = "price-held";
/// The numbers of the payments whose purpose is in the player's data.
const PAID: &str = "price-paid";
/// The key of plugins' values in a player's saved data.
const VALUES: &str = "BukkitValues";
/// The slots of an inventory without the armour: what a player pays from, and the other hand.
const SLOTS: u32 = 36;
const OTHER_HAND: &str = "weapon.offhand";
/// Between two looks at whether something is on the disk.
const LOOK_TICKS: u64 = 15 * 20;

/// Takes prices, and gives back what was paid for nothing. Clones share it.
#[derive(Clone)]
pub struct Till(Arc<Shared>);

struct Shared {
    id: &'static str,
    texts: Arc<Texts>,
    /// `None` if the file cannot be opened: then nobody pays with money.
    ledger: Option<Ledger>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Payments in items nobody has decided about yet.
    under_way: BTreeSet<u64>,
    /// Those that are done, but still noted with a player.
    over: BTreeSet<u64>,
    /// Payments in money that wait until their purpose is on the disk, with who has paid.
    waiting: Vec<(u64, u128)>,
    is_looking: bool,
    last_number: u64,
}

impl fmt::Debug for Till {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Till")
            .field("id", &self.0.id)
            .field("ledger", &self.0.ledger)
            .finish_non_exhaustive()
    }
}

/// A price somebody has paid, for something that is about to take place. Dropped, it goes
/// [`back`](Self::back).
#[must_use = "dropped, it goes back"]
pub struct Paid {
    till: Till,
    player: u128,
    number: u64,
    is_money: bool,
    is_open: bool,
}

impl fmt::Debug for Paid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Paid")
            .field("player", &self.player)
            .field("number", &self.number)
            .field("is_money", &self.is_money)
            .finish_non_exhaustive()
    }
}

impl Paid {
    /// What they have paid for has taken place, and is in the player's own data: where they are,
    /// what they carry. From any thread. If the server crashes before that is saved, they have paid
    /// nothing after the start.
    pub fn done(mut self) {
        self.is_open = false;
        if self.is_money {
            self.till.0.money_done(self.player, self.number);
        } else {
            self.till.0.items_done(self.player, self.number);
        }
    }

    /// Nothing has come of it, so they get it back. From any thread. Somebody who has left or died
    /// gets items when they are there again.
    pub fn back(self) {}
}

impl Drop for Paid {
    fn drop(&mut self) {
        if !self.is_open {
            return;
        }
        if self.is_money {
            self.till.0.money_back(self.number);
        } else {
            self.till.0.items_back(self.player, self.number);
        }
    }
}

impl Till {
    /// Opens the ledger in the plugin's folder. Touches files, so it belongs into `load`.
    pub fn open(id: &'static str, texts: &Arc<Texts>, folder: &Path) -> Self {
        let ledger = match Ledger::open(folder) {
            Ok((ledger, problems)) => {
                texts.log(&problems);
                Some(ledger)
            }
            Err(e) => {
                trouble::note("opening the payments", &e);
                error!("{FILE} cannot be opened, so nobody can pay with money: {e}");
                None
            }
        };
        Self(Arc::new(Shared {
            id,
            texts: Arc::clone(texts),
            ledger,
            state: Mutex::default(),
        }))
    }

    /// Follows who comes, since they may get something back. Belongs into `load`.
    pub fn load<P: Send + 'static, M: Mode<P>>(&self, load: &mut Load<P, M>) -> Result<()> {
        let shared = Arc::clone(&self.0);
        load.on::<PlayerJoin>().handle(move |_, _, event| {
            shared.look_after(event.player());
            Ok(())
        })?;
        let shared = Arc::clone(&self.0);
        load.on::<PlayerRespawn>().handle(move |_, _, event| {
            shared.look_after(event.player());
            Ok(())
        })?;
        Ok(())
    }

    /// Settles what was under way when the server stopped. Belongs into `enable`, before anybody
    /// can spend money. What nobody can decide is named on the console and kept in
    /// `payments-open.log`.
    pub fn enable(&self) {
        self.0.settle();
        for player in who::online() {
            self.0.look_after(Uuid::from_u128(player.id));
        }
    }

    /// Whether a player has enough for a price. Runs where the player is.
    pub fn check(&self, ctx: &Ctx<'_>, player: u128, price: &Price) -> Result<(), Unpaid> {
        match price {
            Price::Items { item, count } => {
                let slots = Slots::read(ctx, player, item).map_err(|e| failed(&e))?;
                let taken = take(&slots.counts(), *count);
                taken.map(drop).ok_or(Unpaid::Poor)
            }
            Price::Money(amount) => {
                if !Economy::available() {
                    return Err(Unpaid::NoEconomy);
                }
                let has = Purses.balance(player).ok_or(Unpaid::Failed)?;
                (has >= *amount).then_some(()).ok_or(Unpaid::Poor)
            }
        }
    }

    /// A price as players read it: `5 emerald`, or as the plugin with the money writes it.
    pub fn shown(&self, price: &Price) -> Message {
        Message::text(match price {
            Price::Items { item, count } => {
                let name = item.strip_prefix("minecraft:").unwrap_or(item);
                format!("{count} {}", name.replace('_', " "))
            }
            Price::Money(amount) => shown(*amount),
        })
    }

    /// Takes a price from a player, for something that will be in their own data, and goes on with
    /// what came of it: for items where the player is, for money in the background. From any
    /// thread. `what` says what it is for, for an admin. If the player is not there any more,
    /// nothing is taken and `then` is dropped.
    pub fn charge(
        &self,
        player: u128,
        price: &Price,
        what: &str,
        then: impl FnOnce(std::result::Result<Paid, Unpaid>) + Send + 'static,
    ) {
        let till = self.clone();
        let paid = move |number, is_money| Paid {
            till,
            player,
            number,
            is_money,
            is_open: true,
        };
        let shared = Arc::clone(&self.0);
        let begun = match price {
            Price::Items { item, count } => {
                let (item, count) = (item.clone(), *count);
                scheduler::run_on(owner(player), 0, move |ctx| {
                    let number = shared.take(ctx, player, &item, count);
                    then(number.map(|number| paid(number, false)));
                    Ok(())
                })
            }
            Price::Money(amount) => {
                let mut payment = Payment::new(*amount, what).from(player);
                payment.is_with_player = true;
                scheduler::run_async(move || {
                    let number = shared.pay(payment);
                    then(number.map(|number| paid(number, true)));
                })
            }
        };
        // `then` is dropped with it, as for a player who has left.
        if let Err(e) = begun {
            failed(&e);
        }
    }

    /// Takes money for something the plugin keeps itself, and answers with the number of the
    /// payment. Only off the tick, as all that follows. As soon as what it is for is on the disk,
    /// the plugin calls [`done`](Self::done), and if nothing comes of it [`back`](Self::back).
    /// After a start it decides about each in [`pending`](Self::pending).
    pub fn pay(&self, payment: Payment) -> std::result::Result<u64, Unpaid> {
        self.0.pay(payment)
    }

    /// Writes down money somebody will get once something has taken place;
    /// [`done`](Self::done) then pays it.
    pub fn begin(&self, payment: Payment) -> std::result::Result<u64, Unpaid> {
        self.0.ledger()?.begin(now_ms(), payment)
    }

    /// What a payment is for is on the disk. Whoever has not got their money yet gets it now.
    pub fn done(&self, number: u64) -> std::result::Result<(), Unpaid> {
        self.0.ledger()?.done(&Purses, number)
    }

    /// Nothing has come of what a payment is for: the money goes back. If that fails, it stays
    /// [pending](Self::pending) after the next start.
    pub fn back(&self, number: u64) -> std::result::Result<(), Unpaid> {
        self.0.ledger()?.back(&Purses, number)
    }

    /// The plugin's own payments that were open when the server stopped. After
    /// [`enable`](Self::enable).
    pub fn pending(&self) -> Vec<(u64, Payment)> {
        let ledger = self.0.ledger.as_ref();
        let mut pending = ledger.map_or(Vec::new(), Ledger::pending);
        pending.retain(|(_, payment)| !payment.is_with_player);
        pending
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ledger(&self) -> std::result::Result<&Ledger, Unpaid> {
        self.ledger.as_ref().ok_or(Unpaid::NotNoted)
    }

    // Items.

    /// Takes items and notes them with the player, in one callback, so that no save comes between.
    fn take(
        &self,
        ctx: &Ctx<'_>,
        player: u128,
        item: &str,
        count: u32,
    ) -> std::result::Result<u64, Unpaid> {
        let failed = |e| failed(&e);
        let slots = Slots::read(ctx, player, item).map_err(failed)?;
        let taken = take(&slots.counts(), count).ok_or(Unpaid::Poor)?;
        let held = held(ctx, player).map_err(failed)?;
        let number = {
            let mut state = self.state();
            state.last_number = now_ms().max(state.last_number + 1);
            state.last_number
        };
        let mut more = held.clone();
        more.push(Held {
            number,
            item: item.to_owned(),
            count,
        });
        hold(ctx, player, &more).map_err(failed)?;
        for (done, &(at, left)) in taken.iter().enumerate() {
            let Err(e) = slots.set(ctx, at, left) else {
                continue;
            };
            // As it was before; the server has just taken the same slots.
            for &(at, _) in &taken[..done] {
                let was = slots.found.get(at).map_or(0, |(_, count)| *count);
                let _ = slots.set(ctx, at, was).map_err(failed);
            }
            let _ = hold(ctx, player, &held).map_err(failed);
            return Err(failed(e));
        }
        self.state().under_way.insert(number);
        Ok(number)
    }

    fn items_done(self: &Arc<Self>, player: u128, number: u64) {
        {
            let mut state = self.state();
            state.under_way.remove(&number);
            // Somebody who has left has it noted still, and shall not get it back.
            state.over.insert(number);
        }
        self.look_after(Uuid::from_u128(player));
    }

    fn items_back(self: &Arc<Self>, player: u128, number: u64) {
        self.state().under_way.remove(&number);
        self.look_after(Uuid::from_u128(player));
    }

    /// Settles what is noted with a player, as soon as they are there.
    fn look_after(self: &Arc<Self>, player: Uuid) {
        let shared = Arc::clone(self);
        // If they are gone or the plugin stops, it stays noted until they come again.
        let _ = scheduler::run_on(Owner::of_entity(player), 0, move |ctx| {
            shared.settle_items(ctx, player.to_u128())
        });
    }

    /// Gives back all items a player has paid with for nothing.
    fn settle_items(&self, ctx: &Ctx<'_>, player: u128) -> Result<()> {
        let held = held(ctx, player)?;
        if held.is_empty() {
            return Ok(());
        }
        let id = Uuid::from_u128(player);
        let is_alive = ctx.player(id).health()? > 0.0;
        let (mut stay, mut back, mut over) = (Vec::new(), Vec::new(), Vec::new());
        {
            let state = self.state();
            for one in held {
                if state.over.contains(&one.number) {
                    over.push(one.number);
                } else if state.under_way.contains(&one.number) || !is_alive {
                    stay.push(one);
                } else {
                    back.push(one);
                }
            }
        }
        if back.is_empty() && over.is_empty() {
            return Ok(());
        }
        hold(ctx, player, &stay)?;
        self.state().over.retain(|number| !over.contains(number));
        let mut result = Ok(());
        for one in back {
            if let Err(e) = give(ctx, id, &one.item, one.count) {
                result = Err(e);
                stay.push(one);
            }
        }
        if result.is_err() {
            hold(ctx, player, &stay)?;
        }
        result
    }

    // Money.

    fn pay(&self, payment: Payment) -> std::result::Result<u64, Unpaid> {
        if !Economy::available() {
            return Err(Unpaid::NoEconomy);
        }
        self.ledger()?.pay(&Purses, now_ms(), payment)
    }

    fn money_back(self: &Arc<Self>, number: u64) {
        let shared = Arc::clone(self);
        // If the plugin stops, it is settled at the next start.
        let _ = scheduler::run_async(move || shared.give_back(number));
    }

    fn give_back(&self, number: u64) {
        let back = |ledger: &Ledger| ledger.back(&Purses, number);
        if let Err(why) = self.ledger().and_then(back) {
            error!(
                "payment {number} does not go back, which is tried again at the next start: {why:?}"
            );
        }
    }

    /// Notes with the player that they have got what they paid for, and waits until it is saved.
    fn money_done(self: &Arc<Self>, player: u128, number: u64) {
        let shared = Arc::clone(self);
        // If they have left, what they have got was saved with them.
        let noted = scheduler::run_on(owner(player), 0, move |ctx| {
            let entity = ctx.entity(Uuid::from_u128(player));
            let mut paid: Vec<i64> = entity.get_data(PAID)?.unwrap_or_default();
            {
                let state = shared.state();
                paid.retain(|paid| state.waiting.iter().any(|(open, _)| signed(*open) == *paid));
            }
            paid.push(signed(number));
            entity.put_data(PAID, paid)
        });
        if noted.is_ok() {
            self.wait_for(player, number);
        }
    }

    fn wait_for(self: &Arc<Self>, player: u128, number: u64) {
        let is_first = {
            let mut state = self.state();
            state.waiting.push((number, player));
            !std::mem::replace(&mut state.is_looking, true)
        };
        if is_first {
            self.look_later();
        }
    }

    fn look_later(self: &Arc<Self>) {
        let shared = Arc::clone(self);
        let task = scheduler::run_on(Owner::Background, LOOK_TICKS, move |_| {
            shared.look();
            Ok(())
        });
        if task.is_err() {
            self.state().is_looking = false;
        }
    }

    /// Ends the payments whose purpose is on the disk.
    fn look(self: &Arc<Self>) {
        let waiting = self.state().waiting.clone();
        let is_safe = |&(number, player): &(u64, u128)| {
            let id = OfflinePlayer::of(Uuid::from_u128(player));
            let is_gone = id.online().is_ok_and(|online| online.is_none());
            // First what was saved, then whether that is on the disk.
            (is_noted(self.id, player, number).unwrap_or(false) || is_gone)
                && id.data_on_disk().unwrap_or(false)
        };
        let safe: Vec<_> = waiting.into_iter().filter(is_safe).collect();
        for &(number, _) in &safe {
            let done = |ledger: &Ledger| ledger.done(&Purses, number);
            if let Err(why) = self.ledger().and_then(done) {
                error!("the end of payment {number} is not written to {FILE}: {why:?}");
            }
        }
        let mut state = self.state();
        state.waiting.retain(|one| !safe.contains(one));
        state.is_looking = !state.waiting.is_empty();
        let goes_on = state.is_looking;
        drop(state);
        if goes_on {
            self.look_later();
        }
    }

    /// Settles what was open when the server stopped, or the plugin was loaded anew.
    fn settle(self: &Arc<Self>) {
        let Some(ledger) = &self.ledger else { return };
        // Without an economy it waits for a start with one.
        if !Economy::available() {
            return;
        }
        match ledger.resolve(&Purses) {
            Ok(unclear) => {
                let lines = unclear.iter().map(|(_, payment)| unclear_line(payment));
                let lines: Vec<_> = lines.collect();
                if !lines.is_empty() {
                    self.texts.send(Sender::Console, lines);
                }
            }
            Err(e) => {
                trouble::note("settling payments", &e);
                error!("the payments that were open cannot be settled: {e}");
            }
        }
        for (number, payment) in ledger.pending() {
            let Some(player) = payment.from.filter(|_| payment.is_with_player) else {
                continue;
            };
            let id = OfflinePlayer::of(Uuid::from_u128(player));
            if id.online().is_ok_and(|online| online.is_some()) {
                self.settle_online(player, number);
                continue;
            }
            match is_noted(self.id, player, number) {
                Ok(true) => {
                    if let Err(why) = ledger.done(&Purses, number) {
                        error!("the end of payment {number} is not written to {FILE}: {why:?}");
                    }
                }
                Ok(false) => self.give_back(number),
                Err(e) => {
                    trouble::note("reading a player's data", &e);
                    error!("payment {number} stays open, as the player's data cannot be read: {e}");
                }
            }
        }
    }

    /// The same for somebody who has stayed while the plugin was loaded anew.
    fn settle_online(self: &Arc<Self>, player: u128, number: u64) {
        let shared = Arc::clone(self);
        // If they leave now, it is settled at the next start.
        let _ = scheduler::run_on(owner(player), 0, move |ctx| {
            let entity = ctx.entity(Uuid::from_u128(player));
            let paid: Option<Vec<i64>> = entity.get_data(PAID)?;
            if paid.is_some_and(|paid| paid.contains(&signed(number))) {
                shared.wait_for(player, number);
            } else {
                shared.money_back(number);
            }
            Ok(())
        });
    }
}

/// The server's economy.
struct Purses;

impl Bank for Purses {
    fn balance(&self, player: u128) -> Option<f64> {
        Economy::balance(Uuid::from_u128(player), CURRENCY).ok()
    }

    fn pay(
        &self,
        from: Option<u128>,
        to: Option<u128>,
        amount: f64,
    ) -> std::result::Result<(), Unpaid> {
        let [from, to] = [from, to].map(|player| player.map(Uuid::from_u128));
        if let Some(to) = to
            && !Economy::has_account(to).unwrap_or(true)
        {
            // If this fails, so does the payment.
            let _ = Economy::create_account(to);
        }
        let outcome = match (from, to) {
            (Some(from), Some(to)) => Economy::transfer(from, to, CURRENCY, amount),
            (Some(from), None) => Economy::withdraw(from, CURRENCY, amount),
            (None, Some(to)) => Economy::deposit(to, CURRENCY, amount),
            (None, None) => return Ok(()),
        };
        match outcome.map_err(|e| failed(&e))?.refused {
            None => Ok(()),
            Some(Refusal::InsufficientFunds) => Err(Unpaid::Poor),
            Some(_) => Err(Unpaid::Failed),
        }
    }
}

/// Items noted with a player.
#[derive(Clone, Debug, PartialEq)]
struct Held {
    number: u64,
    item: String,
    count: u32,
}

fn read_held(text: &str) -> Option<Vec<Held>> {
    let list: Vec<(u64, String, u32)> = serde_json::from_str(text).ok()?;
    let held = list.into_iter().map(|(number, item, count)| Held {
        number,
        item,
        count,
    });
    Some(held.collect())
}

fn write_held(held: &[Held]) -> String {
    let list: Vec<_> = held
        .iter()
        .map(|one| (one.number, &one.item, one.count))
        .collect();
    serde_json::json!(list).to_string()
}

fn held(ctx: &Ctx<'_>, player: u128) -> Result<Vec<Held>> {
    let text: Option<String> = ctx.entity(Uuid::from_u128(player)).get_data(HELD)?;
    let Some(text) = text else {
        return Ok(Vec::new());
    };
    // Never overwritten: somebody would lose what is in it.
    let unread = || soulshale_plugin::Error::msg("the items noted with a player cannot be read");
    read_held(&text).ok_or_else(unread)
}

fn hold(ctx: &Ctx<'_>, player: u128, held: &[Held]) -> Result<()> {
    let entity = ctx.entity(Uuid::from_u128(player));
    if held.is_empty() {
        entity.remove_data(HELD)
    } else {
        entity.put_data(HELD, write_held(held))
    }
}

/// Gives a player items; what does not fit lies in front of them.
fn give(ctx: &Ctx<'_>, player: Uuid, item: &str, count: u32) -> Result<()> {
    let most = raw::data::item_type(Key::of(item)?.raw())?
        .max_stack_size
        .max(1);
    // All stacks are there before the first one is given.
    let mut stacks = Vec::new();
    let mut open = count;
    while open > 0 {
        let size = open.min(most);
        stacks.push(ItemStack::of(item, size)?);
        open -= size;
    }
    stacks
        .iter()
        .try_for_each(|stack| ctx.player(player).give(stack))
}

/// The slots a player pays from.
struct Slots {
    player: Uuid,
    item: String,
    /// Slot and count of the ordinary items of the kind.
    found: Vec<(String, u32)>,
}

impl Slots {
    fn read(ctx: &Ctx<'_>, player: u128, item: &str) -> Result<Self> {
        let player = Uuid::from_u128(player);
        let ordinary = ItemStack::of(item, 1)?;
        let inventory = (0..SLOTS).map(|slot| format!("container.{slot}"));
        let mut found = Vec::new();
        for slot in inventory.chain([OTHER_HAND.to_owned()]) {
            let stack = ctx.player(player).slot(&slot)?;
            if !stack.is_empty() && stack.same(&ordinary)? {
                found.push((slot, stack.count()?));
            }
        }
        Ok(Self {
            player,
            item: item.to_owned(),
            found,
        })
    }

    fn counts(&self) -> Vec<u32> {
        self.found.iter().map(|(_, count)| *count).collect()
    }

    /// Leaves so many in one of the slots found.
    fn set(&self, ctx: &Ctx<'_>, at: usize, count: u32) -> Result<()> {
        let Some((slot, _)) = self.found.get(at) else {
            return Ok(());
        };
        let stack = match count {
            0 => ItemStack::from_handle(item_stack::EMPTY),
            count => ItemStack::of(&self.item, count)?,
        };
        ctx.player(self.player).set_slot(slot, &stack)
    }
}

/// Whether the number of a payment is in what was saved of a player last. Reads a file.
fn is_noted(plugin: &str, player: u128, number: u64) -> Result<bool> {
    let saved = OfflinePlayer::of(Uuid::from_u128(player)).saved_data()?;
    let Some(saved) = saved else {
        return Ok(false);
    };
    Ok(has_number(&Compound::from_bytes(&saved)?, plugin, number))
}

fn has_number(saved: &Compound, plugin: &str, number: u64) -> bool {
    let Some(Nbt::Compound(values)) = saved.get(VALUES) else {
        return false;
    };
    let paid = values.get(&format!("{plugin}:{PAID}"));
    matches!(paid, Some(Nbt::LongArray(paid)) if paid.contains(&signed(number)))
}

/// A number as players' data have it. It counts milliseconds, so it always fits.
fn signed(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

fn owner(player: u128) -> Owner {
    Owner::of_entity(Uuid::from_u128(player))
}

fn shown(amount: f64) -> String {
    Economy::format(CURRENCY, amount).unwrap_or_else(|_| amount.to_string())
}

fn unclear_line(payment: &Payment) -> Message {
    let name = |player: Option<u128>| match player {
        None => Message::new("common.price.nobody"),
        Some(id) => Message::text(who::name(id).unwrap_or_else(|| soulkit::uuid::write(id))),
    };
    Message::new("common.price.unclear")
        .arg(shown(payment.amount))
        .arg(name(payment.from))
        .arg(name(payment.to))
        .arg(payment.what.as_str())
        .arg(OPEN)
}

fn now_ms() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(0))
}

fn failed(error: &soulshale_plugin::Error) -> Unpaid {
    trouble::note("taking a price", error);
    error!("a price cannot be taken: {error}");
    Unpaid::Failed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_noted_with_a_player_is_read_again() {
        let held = [("minecraft:diamond", 5), ("zoo:\"ticket\"", 64)];
        let held = held.map(|(item, count)| Held {
            number: 1_800_000_000_000,
            item: item.to_owned(),
            count,
        });
        assert_eq!(read_held(&write_held(&held)).unwrap(), held);
        assert_eq!(read_held("[]"), Some(Vec::new()));
        assert_eq!(read_held("[[1,2]]"), None);

        let paid = Compound::new().with("zoo:price-paid", Nbt::LongArray(vec![5, 7]));
        let saved = Compound::new().with(VALUES, paid);
        let saved = Compound::from_bytes(&saved.to_bytes()).unwrap();
        assert!(has_number(&saved, "zoo", 7) && !has_number(&saved, "zoo", 6));
        assert!(!has_number(&saved, "farm", 7) && !has_number(&Compound::new(), "zoo", 7));
    }
}
