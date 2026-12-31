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
//! moves, with a number of its own if that plugin takes one. What it was for is noted in the
//! player's data, and the payment is over once both are on the disk.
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
use soulkit::price::{Bank, FILE, Ledger, OPEN, Once, Payment, PaymentState, Price, Unpaid, take};
use soulshale_plugin::abi::item_stack;
use soulshale_plugin::event::{EconomyPaymentsSaved, PlayerJoin, PlayerRespawn, PlayersSaved};
use soulshale_plugin::nbt::{Compound, Nbt};
use soulshale_plugin::services::{self, Economy, Outcome, Refusal};
use soulshale_plugin::{
    Ctx, DataHolder as _, ErrorCode, ItemStack, Key, Load, Mode, OfflinePlayer, Owner, Player,
    Result, Uuid, error, raw, scheduler,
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
/// Between two looks at whether a player is on the disk, where the server does not tell.
const LOOK_TICKS: u64 = 15 * 20;
/// Between two questions to an economy that has not told whether a payment is on the disk. Nothing
/// depends on the answer but how long the payment stays in the file.
const ASK_TICKS: u64 = 5 * 60 * 20;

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
    /// Payments in money that wait until their purpose is on the disk.
    waiting: Vec<Waiting>,
    /// The last save of the players that the server has told us about.
    saved: u64,
    /// The payments from before the start that are settled or under way to it.
    settled: BTreeSet<u64>,
    is_looking: bool,
    is_asking: bool,
    last_number: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Waiting {
    number: u64,
    player: u128,
    /// The save that has it on the disk. `None` if the server cannot say, so that we look.
    save: Option<u64>,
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

    /// Follows who comes, since they may get something back, and what the economy has saved. Belongs
    /// into `load`, also in a plugin that only uses [`pay`](Self::pay) and [`begin`](Self::begin):
    /// without it their payments stay in the file until the economy is asked.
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
        let shared = Arc::clone(&self.0);
        let saved = load.on::<PlayersSaved>().handle(move |_, _, event| {
            shared.saved(event.upto());
            Ok(())
        });
        if_told(saved.map(drop))?;
        let shared = Arc::clone(&self.0);
        let saved = load
            .on::<EconomyPaymentsSaved>()
            .handle(move |_, _, event| {
                shared.payments_saved(event.economy(), event.payments());
                Ok(())
            });
        if_told(saved.map(drop))
    }

    /// Settles what was under way when the server stopped. Belongs into `enable`, before anybody
    /// can spend money. What nobody can decide is named on the console and kept in
    /// `payments-open.log`. The plugin with the money may start after this one, so what is still
    /// open is asked about once more with the first tick.
    pub fn enable(&self) {
        if self.0.settle(false) {
            let shared = Arc::clone(&self.0);
            let later = scheduler::run_on(Owner::Global, 1, move |_| {
                scheduler::run_async(move || {
                    shared.settle(true);
                })?;
                Ok(())
            });
            if let Err(e) = later {
                error!("the payments that were open wait for the next start: {e}");
            }
        }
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
        match price {
            Price::Items { item, count } => Message::join([
                Message::count(*count),
                Message::text(" "),
                Message::item(item.as_str()),
            ]),
            Price::Money(amount) => Message::text(shown(*amount)),
        }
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
    /// payment. Only off the tick, as all that follows. The plugin saves this number together with
    /// what it is for. As soon as that is on the disk, it calls [`done`](Self::done), and if nothing
    /// comes of it [`back`](Self::back). After a start it decides about each in
    /// [`pending`](Self::pending): `done` if it finds the number in its file, else `back`.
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
        self.0.ledger()?.done(&Purses, number)?;
        self.0.ask_soon();
        Ok(())
    }

    /// Nothing has come of what a payment is for: the money goes back. If that fails, it stays
    /// [pending](Self::pending) after the next start.
    pub fn back(&self, number: u64) -> std::result::Result<(), Unpaid> {
        self.0.ledger()?.back(&Purses, number)?;
        self.0.ask_soon();
        Ok(())
    }

    /// The plugin's own payments that were open when the server stopped. Those whose economy
    /// started after this plugin are there only after the first tick, so ask in a task of
    /// [`enable`](Self::enable) two ticks later.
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

    fn give_back(self: &Arc<Self>, number: u64) {
        let back = |ledger: &Ledger| ledger.back(&Purses, number);
        if let Err(why) = self.ledger().and_then(back) {
            error!(
                "payment {number} does not go back, which is tried again at the next start: {why:?}"
            );
        }
        self.ask_soon();
    }

    /// Notes with the player that they have got what they paid for, and waits until it is saved.
    fn money_done(self: &Arc<Self>, player: u128, number: u64) {
        self.wait_for(player, number);
        let shared = Arc::clone(self);
        // If they have left, what they have got was saved with them.
        let noted = scheduler::run_on(owner(player), 0, move |ctx| {
            let entity = ctx.entity(Uuid::from_u128(player));
            let mut paid: Vec<i64> = entity.get_data(PAID)?.unwrap_or_default();
            {
                let state = shared.state();
                paid.retain(|paid| state.waiting.iter().any(|one| signed(one.number) == *paid));
            }
            paid.push(signed(number));
            entity.put_data(PAID, paid)?;
            shared.save_soon(player, number);
            Ok(())
        });
        if noted.is_err() {
            // The plugin stops, and it is settled at the next start.
            self.state().waiting.retain(|one| one.number != number);
        }
    }

    /// Asks the server to save a player who has a payment noted, and to tell when it has.
    fn save_soon(self: &Arc<Self>, player: u128, number: u64) {
        // Without an answer, as from an older server, we look ourselves.
        let Ok(save) = Player::new(Uuid::from_u128(player)).save_soon() else {
            return;
        };
        let is_saved = {
            let mut state = self.state();
            let one = state.waiting.iter_mut().find(|one| one.number == number);
            if let Some(one) = one {
                one.save = Some(save);
            }
            // The event may have been quicker.
            state.saved >= save
        };
        if is_saved {
            self.saved(save);
        }
    }

    /// Every save up to this one is on the disk.
    fn saved(self: &Arc<Self>, upto: u64) {
        let is_ready = {
            let mut state = self.state();
            state.saved = state.saved.max(upto);
            let upto = state.saved;
            let is_ready = |one: &Waiting| one.save.is_some_and(|save| save <= upto);
            state.waiting.iter().any(is_ready)
        };
        if is_ready {
            let shared = Arc::clone(self);
            // If the plugin stops, it is settled at the next start.
            let _ = scheduler::run_async(move || shared.end_saved());
        }
    }

    /// Ends the payments whose purpose the server has saved.
    fn end_saved(self: &Arc<Self>) {
        let safe: Vec<_> = {
            let mut state = self.state();
            let upto = state.saved;
            let is_safe = |one: &mut Waiting| one.save.is_some_and(|save| save <= upto);
            state.waiting.extract_if(.., is_safe).collect()
        };
        for one in safe {
            self.end(one.number);
        }
        self.ask_soon();
    }

    /// An economy has payments on the disk, ours or those of other plugins. Runs in the tick.
    fn payments_saved(self: &Arc<Self>, economy: &str, ids: &[Uuid]) {
        let ids = ids.iter().map(|id| id.to_u128());
        let ledger = self.ledger.as_ref();
        if ledger.is_some_and(|ledger| ledger.saved(economy, ids)) {
            let shared = Arc::clone(self);
            // If the plugin stops, the next start asks.
            let _ = scheduler::run_async(move || {
                if let Err(why) = shared.ledger().and_then(Ledger::strike) {
                    error!("the end of saved payments is not written to {FILE}: {why:?}");
                }
            });
        }
    }

    /// The purpose of a payment is on the disk.
    fn end(&self, number: u64) {
        let done = |ledger: &Ledger| ledger.done(&Purses, number);
        if let Err(why) = self.ledger().and_then(done) {
            error!("the end of payment {number} is not written to {FILE}: {why:?}");
        }
    }

    fn wait_for(self: &Arc<Self>, player: u128, number: u64) {
        self.state().waiting.push(Waiting {
            number,
            player,
            save: None,
        });
        self.look_soon();
    }

    /// Looks from now on, until no player waits any more whom the server does not tell about.
    fn look_soon(self: &Arc<Self>) {
        if std::mem::replace(&mut self.state().is_looking, true) {
            return;
        }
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
        let mut waiting = {
            let mut state = self.state();
            // Whoever comes from now on starts the next look.
            state.is_looking = false;
            state.waiting.clone()
        };
        // The server tells about the others.
        waiting.retain(|one| one.save.is_none());
        if waiting.is_empty() {
            return;
        }
        let is_safe = |one: &Waiting| {
            let (number, player) = (one.number, one.player);
            let id = OfflinePlayer::of(Uuid::from_u128(player));
            let is_gone = id.online().is_ok_and(|online| online.is_none());
            // First what was saved, then whether that is on the disk.
            (is_noted(self.id, player, number).unwrap_or(false) || is_gone)
                && id.data_on_disk().unwrap_or(false)
        };
        let safe: Vec<_> = waiting.into_iter().filter(is_safe).collect();
        for one in &safe {
            self.end(one.number);
        }
        let is_left = {
            let mut state = self.state();
            let is_safe = |one: &Waiting| safe.iter().any(|safe| safe.number == one.number);
            state.waiting.retain(|one| !is_safe(one));
            state.waiting.iter().any(|one| one.save.is_none())
        };
        if is_left {
            self.look_soon();
        }
        self.ask_soon();
    }

    /// Asks the economy now and then, until it has saved all payments that are over: not every one
    /// tells. Those it tells about are gone by then.
    fn ask_soon(self: &Arc<Self>) {
        if std::mem::replace(&mut self.state().is_asking, true) {
            return;
        }
        let shared = Arc::clone(self);
        let task = scheduler::run_on(Owner::Background, ASK_TICKS, move |_| {
            // Whatever ends from now on starts the next question.
            shared.state().is_asking = false;
            let ledger = shared.ledger.as_ref();
            if ledger.is_some_and(|ledger| ledger.look(&Purses)) {
                shared.ask_soon();
            }
            Ok(())
        });
        if task.is_err() {
            self.state().is_asking = false;
        }
    }

    /// Settles what was open when the server stopped, or the plugin was loaded anew. Answers
    /// whether to ask once more after the start; the `last` time it says what still waits.
    fn settle(self: &Arc<Self>, last: bool) -> bool {
        let Some(ledger) = &self.ledger else {
            return false;
        };
        // Without an economy it waits for a start with one.
        if !Economy::available() && !last {
            return true;
        }
        let mut is_open = false;
        match ledger.resolve(&Purses) {
            Ok(found) => {
                is_open = !found.waiting.is_empty();
                let unclear = found.unclear.iter();
                let unclear = unclear.map(|(_, payment)| unclear_line(payment));
                let waiting = found.waiting.iter().filter(|_| last);
                let waiting = waiting.map(|(_, payment, economy)| waiting_line(payment, economy));
                let lines: Vec<_> = unclear.chain(waiting).collect();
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
            if !self.state().settled.insert(number) {
                continue;
            }
            let Some(player) = payment.from.filter(|_| payment.is_with_player) else {
                continue;
            };
            let id = OfflinePlayer::of(Uuid::from_u128(player));
            if id.online().is_ok_and(|online| online.is_some()) {
                self.settle_online(player, number);
                continue;
            }
            match is_noted(self.id, player, number) {
                Ok(true) => self.end(number),
                Ok(false) => self.give_back(number),
                Err(e) => {
                    trouble::note("reading a player's data", &e);
                    error!("payment {number} stays open, as the player's data cannot be read: {e}");
                }
            }
        }
        self.ask_soon();
        is_open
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
                shared.save_soon(player, number);
            } else {
                shared.money_back(number);
            }
            Ok(())
        });
    }
}

/// An older server does not tell: then we look ourselves.
fn if_told(listening: Result<()>) -> Result<()> {
    match listening {
        Err(e) if e.code() == ErrorCode::Unsupported => Ok(()),
        listening => listening,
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
        let [from, to] = accounts(from, to);
        let outcome = match (from, to) {
            (Some(from), Some(to)) => Economy::transfer(from, to, CURRENCY, amount),
            (Some(from), None) => Economy::withdraw(from, CURRENCY, amount),
            (None, Some(to)) => Economy::deposit(to, CURRENCY, amount),
            (None, None) => return Ok(()),
        };
        refused(&outcome.map_err(|e| failed(&e))?).map_or(Ok(()), Err)
    }

    fn economy(&self, from: Option<u128>, to: Option<u128>) -> Option<String> {
        let economy = Economy::plugin().ok()?;
        let kind = [from.is_some(), to.is_some()];
        let without = WITHOUT_NUMBERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let takes_none = without
            .iter()
            .any(|(id, one)| *id == economy && *one == kind);
        (!takes_none).then_some(economy)
    }

    fn pay_once(
        &self,
        economy: &str,
        id: u128,
        (from, to): (Option<u128>, Option<u128>),
        amount: f64,
    ) -> Once {
        let id = Uuid::from_u128(id);
        let kind = [from.is_some(), to.is_some()];
        let outcome = match accounts(from, to) {
            [Some(from), Some(to)] => {
                Economy::transfer_once(economy, id, from, to, CURRENCY, amount)
            }
            [Some(from), None] => Economy::withdraw_once(economy, id, from, CURRENCY, amount),
            [None, Some(to)] => Economy::deposit_once(economy, id, to, CURRENCY, amount),
            [None, None] => return Once::Paid,
        };
        match outcome {
            Ok(outcome) => match refused(&outcome) {
                Some(_) if outcome.refused == Some(Refusal::AlreadyDone) => Once::Paid,
                Some(why) => Once::Refused(why),
                None => Once::Paid,
            },
            Err(e) => match e.code() {
                ErrorCode::Unsupported => {
                    let without = WITHOUT_NUMBERS.lock();
                    let mut without = without.unwrap_or_else(PoisonError::into_inner);
                    without.push((economy.to_owned(), kind));
                    Once::Unsupported
                }
                // The server says for these that nothing was paid.
                ErrorCode::NotFound
                | ErrorCode::InvalidArgument
                | ErrorCode::Busy
                | ErrorCode::Disabled => Once::Refused(failed(&e)),
                _ => {
                    failed(&e);
                    Once::Unclear
                }
            },
        }
    }

    fn state(&self, economy: &str, id: u128) -> PaymentState {
        match Economy::payment(economy, Uuid::from_u128(id)) {
            Ok(services::PaymentState::Saved) => PaymentState::Saved,
            Ok(services::PaymentState::Pending) => PaymentState::Pending,
            Ok(services::PaymentState::No) => PaymentState::No,
            Ok(services::PaymentState::Unknown) | Err(_) => PaymentState::Unknown,
        }
    }
}

/// The economies, by the id of their plugin, that take no payments of a kind with a number: of one
/// that somebody pays and of one that somebody gets. So each is asked only once.
static WITHOUT_NUMBERS: Mutex<Vec<(String, [bool; 2])>> = Mutex::new(Vec::new());

/// The accounts of a payment. Whoever gets money has one afterwards.
fn accounts(from: Option<u128>, to: Option<u128>) -> [Option<Uuid>; 2] {
    let [from, to] = [from, to].map(|player| player.map(Uuid::from_u128));
    if let Some(to) = to
        && !Economy::has_account(to).unwrap_or(true)
    {
        // If this fails, so does the payment.
        let _ = Economy::create_account(to);
    }
    [from, to]
}

fn refused(outcome: &Outcome) -> Option<Unpaid> {
    outcome.refused.map(|why| match why {
        Refusal::InsufficientFunds => Unpaid::Poor,
        _ => Unpaid::Failed,
    })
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
    described(Message::new("common.price.unclear"), payment).arg(OPEN)
}

fn waiting_line(payment: &Payment, economy: &str) -> Message {
    described(Message::new("common.price.waiting").arg(economy), payment)
}

fn described(line: Message, payment: &Payment) -> Message {
    let name = |player: Option<u128>| match player {
        None => Message::new("common.price.nobody"),
        Some(id) => Message::text(who::name(id).unwrap_or_else(|| soulkit::uuid::write(id))),
    };
    line.arg(shown(payment.amount))
        .arg(name(payment.from))
        .arg(name(payment.to))
        .arg(payment.what.as_str())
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
