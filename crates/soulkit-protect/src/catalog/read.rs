//! From the lists to numbers of one server.

use std::collections::{HashMap, HashSet};

use soulkit::pos::BlockPos;

use super::blocks::{self, Class, Halves, property};
use super::dispensed::{self, Dispensed, Step};
use super::machines::Machines;
use super::nature;
use super::{Harm, Held, Kind, Life, Machine, beings, harm, held};
use crate::{Action, Blast, BlockState, Mob};

const BLOCKS: &str = "minecraft:block";
const ITEMS: &str = "minecraft:item";
const BEINGS: &str = "minecraft:entity_type";
const DAMAGE: &str = "minecraft:damage_type";
const NAMESPACE: &str = "minecraft:";

/// What the catalog wants to know of a server.
pub trait Source {
    /// All block states in the order of their numbers, written as in `minecraft:oak_log[axis=y]`.
    fn states(&self) -> impl Iterator<Item = String>;
    /// All names in a registry such as `minecraft:item`.
    fn names(&self, registry: &str) -> Vec<String>;
    /// The names in a tag; `None` if there is no such tag.
    fn tag(&self, registry: &str, tag: &str) -> Option<Vec<String>>;
    /// The number items, beings and kinds of damage of this name have in events.
    fn key(&self, name: &str) -> Option<u32>;
    /// What the game says this type of being is.
    fn life(&self, being: &str) -> Life;
}

/// What is known about the blocks, items and beings of a server.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    /// By the number of the state.
    classes: Box<[Class]>,
    /// The numbers of rows of [`nature::ROWS`], beginning with one, by the number of the state.
    natures: Box<[u8]>,
    machines: Machines,
    held: HashMap<u32, Held>,
    dispensed: HashMap<u32, Dispensed>,
    kinds: HashMap<u32, Kind>,
    harms: HashMap<u32, Harm>,
    blasts: HashMap<u32, Blast>,
    mobs: HashMap<u32, Mob>,
    /// The kinds of damage explosions do.
    explodes: HashSet<u32>,
    firework: Option<u32>,
    water: BlockState,
    lava: BlockState,
}

impl Catalog {
    /// Reads what a server knows. Answers as well which names and tags of the lists it does not.
    pub fn new(source: &impl Source) -> (Self, Vec<&'static str>) {
        let mut unknown = Vec::new();
        let (held, kinds) = (
            numbers(source, ITEMS, held::ROWS, &mut unknown),
            numbers(source, BEINGS, beings::ROWS, &mut unknown),
        );
        let mut harms = numbers(source, BEINGS, harm::HARM, &mut unknown);
        for being in source.names(BEINGS) {
            if let Some(number) = source.key(&being) {
                let by_life = || Harm::of(source.life(&being));
                harms.entry(number).or_insert_with(by_life);
            }
        }
        let mut catalog = Self {
            held,
            dispensed: numbers(source, ITEMS, dispensed::ROWS, &mut unknown),
            kinds,
            harms,
            blasts: numbers(source, BEINGS, harm::BLASTS, &mut unknown),
            mobs: numbers(source, BEINGS, harm::MOBS, &mut unknown),
            explodes: {
                let rows = [((), &[harm::EXPLODES][..])];
                numbers(source, DAMAGE, &rows, &mut unknown)
                    .into_keys()
                    .collect()
            },
            firework: source.key(&format!("{NAMESPACE}{}", harm::FIREWORK)),
            ..Self::default()
        };
        let known = Blocks::read(source, &mut unknown);
        let (mut classes, mut natures) = (Vec::new(), Vec::new());
        // The states of a block follow each other.
        let mut name = String::new();
        let mut block = Block::default();
        for (state, number) in source.states().zip(0..) {
            let (this, properties) = state.split_once('[').unwrap_or((&state, ""));
            if this != name {
                this.clone_into(&mut name);
                block = known.block(this);
            }
            if property(properties, "level") == Some("0") {
                match this.strip_prefix(NAMESPACE) {
                    Some("water") => catalog.water = BlockState(number),
                    Some("lava") => catalog.lava = BlockState(number),
                    _ => {}
                }
            }
            catalog.machines.read(BlockState(number), this, properties);
            natures.push(block.nature);
            classes.push(block.class(properties));
        }
        (catalog.classes, catalog.natures) = (classes.into(), natures.into());
        (catalog, unknown)
    }

    /// What is in a hand, by the number of the item.
    pub fn held(&self, item: u32) -> Held {
        self.held.get(&item).copied().unwrap_or(Held::Other)
    }

    /// What kind of being this is, by the number of its type.
    pub fn kind(&self, being: u32) -> Kind {
        self.kinds.get(&being).copied().unwrap_or(Kind::Other)
    }

    /// What hurting this being is, by the number of its type.
    #[inline]
    pub fn harm(&self, being: u32) -> Harm {
        self.harms.get(&being).copied().unwrap_or_default()
    }

    /// What it is that explodes when this being does, by the number of its type.
    #[inline]
    pub fn blast(&self, being: u32) -> Blast {
        self.blasts.get(&being).copied().unwrap_or(Blast::Other)
    }

    /// Whether an explosion does this kind of damage, by its number.
    #[inline]
    pub fn is_blast(&self, damage: u32) -> bool {
        self.explodes.contains(&damage)
    }

    /// Whether this being is a rocket, by the number of its type.
    #[inline]
    pub fn is_firework(&self, being: u32) -> bool {
        self.firework == Some(being)
    }

    /// Which being it is that changes a block, by the number of its type. `block` is the block it
    /// was, written as in `minecraft:oak_door[half=lower]`.
    pub fn mob(&self, being: u32, block: &str) -> Mob {
        let known = self.mobs.get(&being).copied();
        known.unwrap_or(if harm::is_door(block) {
            Mob::DoorBreaker
        } else {
            Mob::Other
        })
    }

    /// The fluid in a bucket, also in one with something alive in it.
    pub fn fluid(&self, bucket: Held) -> BlockState {
        match bucket {
            Held::Lava => self.lava,
            _ => self.water,
        }
    }

    /// Whether it is a block that a click opens to put something in.
    pub fn is_container(&self, block: BlockState) -> bool {
        let class = self.class(block);
        class.clicked(Held::Nothing, || false) == Some(Action::OpenContainer)
    }

    /// Whether it is a candle, also one on a cake.
    pub fn is_candle(&self, block: BlockState) -> bool {
        let clicked = |held| self.class(block).clicked(held, || false);
        clicked(Held::Nothing) == Some(Action::PutOutCandle)
            || clicked(Held::Lighter) == Some(Action::LightCandle)
    }

    /// Whether it is still water or lava.
    pub fn is_fluid(&self, block: BlockState) -> bool {
        block == self.water || block == self.lava
    }

    /// What a right click on a block is; `None` if it does not react. `sneaks` says whether the
    /// player sneaks with something in one of the hands: then the block is not used, only the
    /// item. It is asked only where it matters.
    ///
    /// Items that bring something new into the world, such as blocks and boats, have events of
    /// their own. Spawn eggs have one only when the being is there.
    pub fn clicked(
        &self,
        block: BlockState,
        held: Held,
        sneaks: impl FnOnce() -> bool,
    ) -> Option<Action> {
        self.class(block).clicked(held, sneaks)
    }

    /// What using a block is if nobody knows what is in the hand: what an empty hand does, or else
    /// any item, or else stepping on it without harm to it. `None` if it reacts to none of them.
    pub fn used(&self, block: BlockState) -> Option<Action> {
        let class = self.class(block);
        let clicked = |held| class.clicked(held, || false);
        let stepped = || class.stepped().filter(|&action| action != Action::Trample);
        clicked(Held::Nothing)
            .or_else(|| clicked(Held::Other))
            .or_else(stepped)
    }

    /// What a left click on a block is before it breaks; `None` if nothing happens then.
    #[inline]
    pub fn hit(&self, block: BlockState) -> Option<Action> {
        self.class(block).hit()
    }

    /// What stepping on a block or into it is; `None` if that does nothing.
    #[inline]
    pub fn stepped(&self, block: BlockState) -> Option<Action> {
        self.class(block).stepped()
    }

    /// What bone meal on this block is.
    #[inline]
    pub fn fertilized(&self, block: BlockState) -> Action {
        if self.class(block).is_ground() {
            Action::FertilizeGround
        } else {
            Action::Fertilize
        }
    }

    /// Where a block is that lies here: both halves of a door, a bed, a tall plant, a double chest.
    #[inline]
    pub fn halves(&self, block: BlockState, at: BlockPos) -> Halves {
        self.class(block).halves(at)
    }

    /// What it is when this block comes into being or grows by itself; `None` if nobody has to
    /// be asked for it.
    #[inline]
    pub fn appears(&self, block: BlockState) -> Option<Action> {
        self.nature(block)?.appears
    }

    /// What it is when this block fades, melts or dries.
    #[inline]
    pub fn vanishes(&self, block: BlockState) -> Option<Action> {
        self.nature(block)?.vanishes
    }

    /// What it is when this block flows or jumps somewhere; `None` if it does not.
    #[inline]
    pub fn flows(&self, block: BlockState) -> Option<Action> {
        self.nature(block)?.flows
    }

    /// Whether something falls through it: air and fluids.
    #[inline]
    pub fn is_passable(&self, block: BlockState) -> bool {
        self.nature(block).is_some_and(|row| row.is_passable)
    }

    /// The hopper, dispenser and so on in this state, and the step to the block in front of it.
    #[inline]
    pub fn machine(&self, block: BlockState) -> Option<(Machine, [i32; 3])> {
        self.machines.get(block)
    }

    /// What a dispenser does with an item, given by its number, at a block; `None` if the item is
    /// dropped or shot.
    pub fn dispensed(&self, item: u32, block: BlockState) -> Option<Action> {
        self.does(*self.dispensed.get(&item)?, block)
    }

    /// The same for an item that says itself what a dispenser does with it: all steps in
    /// `behavior`, the component `minecraft:dispense_behavior` or an entry of the registry of this
    /// name, written out.
    pub fn dispensed_by(
        &self,
        behavior: &str,
        item: u32,
        block: BlockState,
    ) -> impl Iterator<Item = Action> {
        dispensed::steps(behavior).filter_map(move |step| match step {
            // What was shot is asked where it hits, unless it bursts.
            Step::Shoots => self
                .dispensed(item, block)
                .filter(|&action| action == Action::BurstWind),
            Step::Is(dispensed) => self.does(dispensed, block),
        })
    }

    fn does(&self, dispensed: Dispensed, block: BlockState) -> Option<Action> {
        match dispensed {
            Dispensed::Does(action) => Some(action),
            Dispensed::Uses(held, action) => self
                .clicked(block, held, || false)
                .filter(|&click| click == action),
            Dispensed::Changes(action) => (!self.is_passable(block)).then_some(action),
        }
    }

    #[inline]
    fn nature(&self, BlockState(state): BlockState) -> Option<&'static nature::Row> {
        let row = *self.natures.get(state as usize)?;
        nature::ROWS.get(usize::from(row).checked_sub(1)?)
    }

    #[inline]
    fn class(&self, BlockState(state): BlockState) -> Class {
        let class = self.classes.get(state as usize);
        class.copied().unwrap_or_default()
    }
}

/// The blocks of all lists by name.
struct Blocks {
    names: HashSet<String>,
    /// The rows of a block, each with the property it needs, in their order.
    rows: HashMap<String, Vec<(usize, &'static str)>>,
    /// What does not depend on a row.
    others: HashMap<String, Class>,
    natures: HashMap<String, u8>,
}

/// What holds for all states of a block.
#[derive(Default)]
struct Block<'a> {
    rows: &'a [(usize, &'static str)],
    other: Class,
    nature: u8,
}

impl Blocks {
    fn read(source: &impl Source, unknown: &mut Vec<&'static str>) -> Self {
        let names: HashSet<_> = source.names(BLOCKS).into_iter().collect();
        let mut find = |pattern| find(source, BLOCKS, pattern, &names, unknown);
        let mut rows: HashMap<_, Vec<_>> = HashMap::new();
        for (row, number) in blocks::ROWS.iter().zip(1..) {
            for &pattern in row.blocks {
                let (pattern, needs) = pattern.split_once('[').unwrap_or((pattern, ""));
                for block in find(pattern) {
                    let needs = needs.trim_end_matches(']');
                    rows.entry(block).or_default().push((number, needs));
                }
            }
        }
        let mut others: HashMap<_, Class> = HashMap::new();
        for &(held, patterns) in blocks::WORKED {
            for block in patterns.iter().flat_map(|&pattern| find(pattern)) {
                let class = others.entry(block).or_default();
                *class = class.worked_with(held);
            }
        }
        for block in blocks::GROUND.iter().flat_map(|&pattern| find(pattern)) {
            let class = others.entry(block).or_default();
            *class = class.ground();
        }
        let mut natures = HashMap::new();
        for (row, number) in nature::ROWS.iter().zip(1..) {
            for block in row.blocks.iter().flat_map(|&pattern| find(pattern)) {
                natures.entry(block).or_insert(number);
            }
        }
        Self {
            names,
            rows,
            others,
            natures,
        }
    }

    fn block(&self, name: &str) -> Block<'_> {
        let is_known = |name: &str| self.names.contains(&format!("{NAMESPACE}{name}"));
        let by_name = name.strip_prefix(NAMESPACE);
        let by_name = by_name.map(|name| blocks::by_name(name, is_known));
        let other = self.others.get(name).copied().unwrap_or_default();
        Block {
            rows: self.rows.get(name).map_or(&[], Vec::as_slice),
            other: other.with(by_name.unwrap_or_default()),
            nature: self.natures.get(name).copied().unwrap_or_default(),
        }
    }
}

impl Block<'_> {
    fn class(&self, properties: &str) -> Class {
        let is_so = |needs: &str| {
            let need = needs.split_once('=');
            need.is_none_or(|(name, value)| property(properties, name) == Some(value))
        };
        let row = self.rows.iter().find(|(_, needs)| is_so(needs));
        Class::new(row.map_or(0, |row| row.0), properties).with(self.other)
    }
}

/// The numbers of items or beings with what their row says.
fn numbers<T: Copy>(
    source: &impl Source,
    registry: &str,
    rows: &[(T, &[&'static str])],
    unknown: &mut Vec<&'static str>,
) -> HashMap<u32, T> {
    let names = source.names(registry).into_iter().collect();
    let mut numbers = HashMap::new();
    for &(value, patterns) in rows {
        for &pattern in patterns {
            for name in find(source, registry, pattern, &names, unknown) {
                if let Some(number) = source.key(&name) {
                    numbers.entry(number).or_insert(value);
                }
            }
        }
    }
    numbers
}

/// What a name means, a tag after `#`, an ending after `*` or a beginning before it. Notes what is
/// unknown.
fn find(
    source: &impl Source,
    registry: &str,
    pattern: &'static str,
    names: &HashSet<String>,
    unknown: &mut Vec<&'static str>,
) -> Vec<String> {
    let found = if let Some(tag) = pattern.strip_prefix('#') {
        source.tag(registry, &format!("{NAMESPACE}{tag}"))
    } else if let Some(ending) = pattern.strip_prefix('*') {
        let fits = |name: &&String| name.starts_with(NAMESPACE) && name.ends_with(ending);
        Some(names.iter().filter(fits).cloned().collect())
    } else if let Some(beginning) = pattern.strip_suffix('*') {
        let beginning = format!("{NAMESPACE}{beginning}");
        let fits = |name: &&String| name.starts_with(&beginning);
        Some(names.iter().filter(fits).cloned().collect())
    } else {
        let name = format!("{NAMESPACE}{pattern}");
        names.contains(&name).then(|| vec![name])
    };
    found.filter(|found| !found.is_empty()).unwrap_or_else(|| {
        unknown.push(pattern);
        Vec::new()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Action as A;

    /// A server with a few of everything. The names stand in for the real tags.
    struct Few(Vec<&'static str>);

    const TAGS: [(&str, &[&str]); 11] = [
        ("air", &["air"]),
        ("doors", &["oak_door", "copper_door"]),
        ("beds", &["red_bed"]),
        ("pressure_plates", &["stone_pressure_plate"]),
        ("campfires", &["campfire"]),
        ("candles", &["candle"]),
        ("candle_cakes", &["candle_cake"]),
        ("cauldrons", &["cauldron"]),
        ("turns_into_farmland", &["dirt"]),
        ("dirt", &["dirt"]),
        ("axes", &["iron_axe"]),
    ];
    const ITEMS_AND_BEINGS: [&str; 6] = [
        "iron_axe",
        "cow_spawn_egg",
        "pig",
        "oak_chest_boat",
        "chest_minecart",
        "glowstone",
    ];

    impl Source for Few {
        fn states(&self) -> impl Iterator<Item = String> {
            self.0.iter().map(|state| format!("minecraft:{state}"))
        }

        fn names(&self, registry: &str) -> Vec<String> {
            if registry != BLOCKS {
                return ITEMS_AND_BEINGS
                    .map(|name| format!("minecraft:{name}"))
                    .into();
            }
            let name = |state: String| state.split('[').next().unwrap_or_default().to_owned();
            self.states().map(name).collect()
        }

        fn tag(&self, _: &str, tag: &str) -> Option<Vec<String>> {
            let (_, names) = TAGS
                .iter()
                .find(|(name, _)| tag.ends_with(&format!(":{name}")))?;
            Some(
                names
                    .iter()
                    .map(|name| format!("minecraft:{name}"))
                    .collect(),
            )
        }

        fn key(&self, name: &str) -> Option<u32> {
            let mut all = ITEMS_AND_BEINGS.iter().zip(0..);
            all.find(|(one, _)| name.ends_with(*one))
                .map(|(_, number)| number)
        }

        fn life(&self, being: &str) -> Life {
            match being {
                "minecraft:pig" => Life::Creature,
                _ => Life::Nothing,
            }
        }
    }

    /// What a click on a single state is, standing and sneaking.
    fn clicks(state: &'static str, held: Held) -> [Option<Action>; 2] {
        // The other blocks are there for their names only.
        let catalog = Catalog::new(&Few(vec![state, "stripped_oak_log", "waxed_copper_door"])).0;
        [false, true].map(|sneaks| catalog.clicked(BlockState(0), held, || sneaks))
    }

    #[test]
    fn a_click_depends_on_block_hand_and_sneaking() {
        for (state, held, standing, sneaking) in [
            ("stone", Held::Axe, None, None),
            ("chest", Held::Nothing, Some(A::OpenContainer), None),
            ("chest", Held::Other, Some(A::OpenContainer), None),
            (
                "oak_log[axis=y]",
                Held::Axe,
                Some(A::Rework),
                Some(A::Rework),
            ),
            ("oak_log[axis=y]", Held::Hoe, None, None),
            ("dirt", Held::Hoe, Some(A::Rework), Some(A::Rework)),
            ("dirt", Held::Potion, None, None),
            (
                "copper_door[half=lower]",
                Held::Wax,
                Some(A::Operate),
                Some(A::Rework),
            ),
            (
                "exposed_copper",
                Held::Axe,
                Some(A::Rework),
                Some(A::Rework),
            ),
            ("composter[level=3]", Held::Nothing, None, None),
            (
                "composter[level=3]",
                Held::Other,
                Some(A::FillComposter),
                None,
            ),
            ("composter[level=8]", Held::Other, Some(A::UseBlock), None),
            ("campfire[lit=true]", Held::Lighter, Some(A::UseBlock), None),
            (
                "campfire[lit=false]",
                Held::Lighter,
                Some(A::Light),
                Some(A::Light),
            ),
            (
                "cauldron",
                Held::Water,
                Some(A::FillCauldron),
                Some(A::FillCauldron),
            ),
            (
                "chest",
                Held::SpawnEgg,
                Some(A::OpenContainer),
                Some(A::SpawnBeing),
            ),
            (
                "stone",
                Held::SpawnEgg,
                Some(A::SpawnBeing),
                Some(A::SpawnBeing),
            ),
            ("lectern[has_book=true]", Held::Book, Some(A::Operate), None),
            (
                "lectern[has_book=false]",
                Held::Book,
                Some(A::PutBook),
                Some(A::PutBook),
            ),
        ] {
            assert_eq!(
                clicks(state, held),
                [standing, sneaking],
                "{state} with {held:?}"
            );
        }
    }

    #[test]
    fn hits_steps_and_bone_meal() {
        let states = [
            "dragon_egg",
            "stone_pressure_plate",
            "chest",
            "dirt",
            "water[level=0]",
            "lava[level=0]",
            "lava[level=1]",
        ];
        let catalog = Catalog::new(&Few(states.into())).0;
        let [egg, plate, chest, dirt] = [0, 1, 2, 3].map(BlockState);
        assert!(catalog.is_container(chest) && !catalog.is_container(dirt));
        assert_eq!(catalog.hit(egg), Some(Action::AdjustBlock));
        assert_eq!((catalog.hit(chest), catalog.stepped(chest)), (None, None));
        assert_eq!(catalog.stepped(plate), Some(Action::PressPlate));
        assert_eq!(catalog.clicked(plate, Held::Nothing, || false), None);
        let used = [egg, plate, chest, dirt].map(|state| catalog.used(state));
        let expected = [A::AdjustBlock, A::PressPlate, A::OpenContainer].map(Some);
        assert_eq!(used, [expected[0], expected[1], expected[2], None]);
        assert_eq!(catalog.fertilized(dirt), Action::FertilizeGround);
        assert_eq!(catalog.fertilized(chest), Action::Fertilize);
        assert_eq!(catalog.fluid(Held::Lava), BlockState(5));
        assert_eq!(catalog.fluid(Held::Other), BlockState(4));
        let fluids = [3, 4, 5, 6].map(|state| catalog.is_fluid(BlockState(state)));
        assert_eq!(fluids, [false, true, true, false]);
    }

    #[test]
    fn candles_are_known() {
        let states = [
            "candle[candles=1,lit=true]",
            "candle_cake[lit=true]",
            "campfire[lit=false]",
            "cake[bites=0]",
        ];
        let catalog = Catalog::new(&Few(states.into())).0;
        let seen = [0, 1, 2, 3].map(|state| catalog.is_candle(BlockState(state)));
        assert_eq!(seen, [true, true, false, false]);
    }

    #[test]
    fn nature_is_told_apart_by_the_block() {
        let states = [
            "air",
            "water[level=3]",
            "lava[level=0]",
            "stone",
            "farmland[moisture=0]",
            "exposed_copper",
            "ice",
            "cobweb",
        ];
        let catalog = Catalog::new(&Few(states.into())).0;
        let of = |number| {
            let block = BlockState(number);
            let changes = (catalog.appears(block), catalog.vanishes(block));
            (changes, catalog.flows(block), catalog.is_passable(block))
        };
        assert_eq!(of(0), ((None, None), None, true));
        assert_eq!(of(1), ((None, None), Some(A::FlowWater), true));
        assert_eq!(of(2), ((None, None), Some(A::FlowLava), true));
        assert_eq!(of(3), ((Some(A::HardenLava), None), None, false));
        assert_eq!(of(4), ((None, Some(A::DryFarmland)), None, false));
        assert_eq!(of(5), ((Some(A::WeatherCopper), None), None, false));
        let ice = (Some(A::FreezeWater), Some(A::MeltIce));
        assert_eq!(of(6), (ice, None, false));
        assert_eq!(of(7), ((Some(A::LeaveCobwebs), None), None, false));
        assert_eq!(of(8), ((None, None), None, false));
    }

    #[test]
    fn machines_know_their_front() {
        let catalog = Catalog::new(&Few(vec![
            "stone",
            "crafter[crafting=false,orientation=down_east,triggered=false]",
            "hopper[enabled=true,facing=west]",
            "jukebox[has_record=false]",
        ]))
        .0;
        let [stone, crafter, hopper, jukebox] =
            [0, 1, 2, 3].map(|state| catalog.machine(BlockState(state)));
        assert_eq!(stone, None);
        assert_eq!(crafter, Some((Machine::Crafter, [0, -1, 0])));
        assert_eq!(hopper, Some((Machine::Hopper, [-1, 0, 0])));
        assert_eq!(jukebox, Some((Machine::Jukebox, [0, 1, 0])));
    }

    #[test]
    fn a_dispenser_uses_some_items_only_on_their_blocks() {
        let catalog = Catalog::new(&Few(vec!["stone", "respawn_anchor[charges=0]"])).0;
        let does = |item, state| catalog.dispensed(item, BlockState(state));
        assert_eq!([does(0, 0), does(1, 0)], [None, Some(A::SpawnBeing)]);
        assert_eq!([does(5, 0), does(5, 1)], [None, Some(A::UseAnchor)]);
    }

    #[test]
    fn an_item_can_say_what_a_dispenser_does_with_it() {
        let catalog = Catalog::new(&Few(vec!["stone", "air"])).0;
        let does = |behavior, state| -> Vec<_> {
            let all = catalog.dispensed_by(behavior, 0, BlockState(state));
            all.collect()
        };
        let component = r#"[{type:"minecraft:place_block"},{type: "drop_item"}]"#;
        assert_eq!(does(component, 1), [A::Place]);
        let entry = r#"[ { "type": "minecraft:ignite" }, { "type": "minecraft:transform_block",
            "transformer": [ { "type": "minecraft:uniform" } ] } ]"#;
        assert_eq!(does(entry, 0), [A::Light, A::Rework]);
        assert_eq!(does(entry, 1), [A::Light]);
        assert_eq!(does(r#""minecraft:place_boat""#, 1), []);
        assert_eq!(does(r#"[{type:"shoot_projectile"}]"#, 0), []);
    }

    #[test]
    fn items_and_beings_have_numbers() {
        let catalog = Catalog::new(&Few(vec!["stone"])).0;
        assert_eq!(
            [0, 1, 9].map(|item| catalog.held(item)),
            [Held::Axe, Held::SpawnEgg, Held::Other]
        );
        let kinds = [2, 3, 4, 9].map(|being| catalog.kind(being));
        assert_eq!(
            kinds,
            [
                Kind::Saddled,
                Kind::ChestBoat,
                Kind::ChestMinecart,
                Kind::Other
            ]
        );
        let harms = [0, 2, 4, 9].map(|being| catalog.harm(being));
        assert_eq!(
            harms,
            [Harm::Nothing, Harm::Animal, Harm::Vehicle, Harm::Nothing]
        );
    }

    #[test]
    fn other_halves() {
        let other = |state| {
            let catalog = Catalog::new(&Few(vec![state])).0;
            let halves = catalog.halves(BlockState(0), BlockPos::new(0, 0, 0));
            halves.as_slice().get(1).map(|at| [at.x, at.y, at.z])
        };
        for (state, side) in [
            ("oak_door[facing=east,half=lower,open=true]", [0, 1, 0]),
            ("sunflower[half=upper]", [0, -1, 0]),
            ("red_bed[facing=south,occupied=false,part=foot]", [0, 0, 1]),
            ("red_bed[facing=south,occupied=false,part=head]", [0, 0, -1]),
            ("chest[facing=north,type=left,waterlogged=false]", [1, 0, 0]),
            (
                "chest[facing=north,type=right,waterlogged=false]",
                [-1, 0, 0],
            ),
            ("chest[facing=west,type=left,waterlogged=false]", [0, 0, -1]),
        ] {
            assert_eq!(other(state), Some(side), "{state}");
        }
        for state in [
            "stone",
            "chest[facing=north,type=single,waterlogged=false]",
            "oak_slab[type=bottom,waterlogged=true]",
            "oak_stairs[facing=north,half=top,shape=straight]",
            "piston_head[facing=north,short=false,type=normal]",
        ] {
            assert_eq!(other(state), None, "{state}");
        }
    }

    #[test]
    fn what_the_server_does_not_know_is_named() {
        let (_, unknown) = Catalog::new(&Few(vec!["chest"]));
        for name in ["#buttons", "lever", "shears", "#boat"] {
            assert!(unknown.contains(&name), "{name}");
        }
        assert!(!unknown.contains(&"chest") && !unknown.contains(&"*_spawn_egg"));
    }

    #[test]
    fn a_state_from_nowhere_is_nothing_special() {
        let catalog = Catalog::default();
        let at = BlockPos::new(1, 2, 3);
        assert_eq!(
            catalog.clicked(BlockState(u32::MAX), Held::Axe, || false),
            None
        );
        assert_eq!(catalog.halves(BlockState(7), at).as_slice(), [at]);
    }
}
