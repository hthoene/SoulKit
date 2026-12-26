//! What can be done.

/// Everything a player or a thing can do that a plugin may want to answer differently.
///
/// An action is as fine as the finest plugin needs it and never says what permits it. Plugins
/// decide with one `match` over all of them, without an arm for the rest: with a new action none
/// of them compiles until it says what the action means there. That is why this enum is not
/// `#[non_exhaustive]`, and why a new one is a breaking change.
///
/// Which blocks belong to an action stands in the [`catalog`](crate::catalog).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// Breaking a block, or taking a fluid away with a bucket.
    Break,
    /// Placing a block, or emptying a bucket.
    Place,
    /// Making one double chest of a new chest and the one beside it, asked at the latter.
    JoinChest,
    /// Breaking one half of a double chest, asked at the other half, which stays.
    SplitChest,
    /// Lighting a fire, a campfire or a portal with flint and steel or a fire charge.
    Light,
    /// Lighting TNT by hand, also inside a sulfur cube.
    LightTnt,
    /// Bone meal on a plant, which grows.
    Fertilize,
    /// Bone meal on the ground, on which something grows.
    FertilizeGround,
    /// Making another block of one with the item in the hand: tilling, stripping, making a path or
    /// mud, waxing and scraping copper.
    Rework,
    /// Shearing a beehive, a pumpkin or the end of a vine.
    ShearBlock,
    /// Using a door, gate, trapdoor, button, lever, bell or enchanting table, or reading a book on
    /// a lectern.
    Operate,
    /// Using a crafting table, a loom and the like: it changes nothing there.
    UseWorkstation,
    /// Opening an ender chest, which shows everybody their own things.
    OpenEnderChest,
    /// Opening a block, a boat or an animal that holds items, putting something in or taking it out.
    OpenContainer,
    /// Using an anvil, which wears out.
    UseAnvil,
    /// Turning a repeater or comparator, touching a dragon egg, eating a cake, filling or
    /// emptying a flower pot.
    AdjustBlock,
    /// Putting out a candle with the hand.
    PutOutCandle,
    /// Lighting a candle.
    LightCandle,
    /// Putting out a campfire with a shovel.
    PutOutCampfire,
    /// Writing on a sign.
    EditSign,
    /// Dyeing or waxing a sign.
    DyeSign,
    /// Putting a book on a lectern.
    PutBook,
    /// Taking the book from a lectern.
    TakeBook,
    /// Emptying a bucket into a cauldron.
    FillCauldron,
    /// Filling a bucket from a cauldron.
    EmptyCauldron,
    /// Putting something into a composter.
    FillComposter,
    /// Putting an eye into the frame of an end portal.
    FillPortalFrame,
    /// Turning a copper golem's statue.
    TurnStatue,
    /// Sleeping in a bed, also where it explodes.
    Sleep,
    /// Charging or using a respawn anchor, also where it explodes.
    UseAnchor,
    /// Any other use of a block that reacts to it: a note block, a beacon, berries.
    UseBlock,
    /// Taking a copy of a block with its contents in creative mode.
    CopyBlock,
    /// Stepping on a pressure plate.
    PressPlate,
    /// Walking through a tripwire.
    CrossTripwire,
    /// Setting off a sculk sensor or shrieker by stepping on it.
    SetOffSensor,
    /// Tilting a big dripleaf.
    TiltDripleaf,
    /// Making redstone ore glow.
    LightOre,
    /// Trampling farmland, turtle eggs or sniffer eggs, cracking brittle ice.
    Trample,
    /// Somebody who burns goes out in a cauldron or in powder snow, which is gone then.
    PutOutSelf,
    /// Letting a being out of a spawn egg.
    SpawnBeing,
    /// The same with the egg aimed at water or lava.
    SpawnInFluid,
    /// Any use of a being that no other action names: feeding, shearing, dyeing, leashing it.
    UseBeing,
    /// Trading.
    Trade,
    /// Lighting a creeper.
    LightCreeper,
    /// Giving something to an allay.
    GiveToAllay,
    /// Getting on or into a being or vehicle.
    Mount,
    /// Opening a minecart that holds items.
    OpenMinecart,
    /// Clicking an invisible being that is there to be clicked.
    UseInteraction,
    /// Dressing or undressing an armour stand.
    ChangeArmorStand,
    /// Turning the item in a frame.
    TurnFrame,
    /// Putting an item into a frame or taking it out.
    ChangeFrame,
    /// Taking a lead off the knot on a fence.
    UseKnot,
    /// Breaking a frame, a painting, a knot or a cushion.
    BreakHanging,
    /// Placing a frame, a painting, a knot, an armour stand, an end crystal or a cushion.
    PlaceThing,
    /// Placing a boat or minecart.
    PlaceVehicle,
    /// Taking up an item or an arrow, also by an allay or another being.
    PickUp,
    /// Dropping an item.
    Drop,
    /// Casting a fishing rod, asked where the player is, and catching something with it, asked where
    /// the bobber is. Pulling a being is asked as hurting it.
    Fish,
    /// A piston moves a block or breaks it; asked for its old and its new place.
    PushBlock,
    /// A hopper, dropper or crafter puts something into a container or takes it out.
    MoveItem,
    /// A hopper takes up an item that lies around.
    TakeItem,
    /// A copper golem puts something into a container or takes it out.
    CarryItem,
    /// A jukebox swaps its disc for one in the chest above it; asked at the chest.
    SwapDisc,
    /// A sponge soaks up water; asked for each block of it.
    SoakUp,
    /// A falling block becomes a block again.
    Land,
    /// A wind charge bursts.
    BurstWind,
    /// Water flows somewhere, also where it washes a block away.
    FlowWater,
    /// Lava flows somewhere.
    FlowLava,
    /// A dragon egg jumps somewhere, because somebody has touched it.
    JumpEgg,
    /// Lava becomes stone, cobblestone, obsidian or basalt.
    HardenLava,
    /// Concrete powder hardens in water.
    HardenConcrete,
    /// Fire spreads.
    SpreadFire,
    /// Fire burns a block away.
    Burn,
    /// Lava lights a fire.
    LightByLava,
    /// Lightning lights a fire.
    LightByLightning,
    /// A sapling, mushroom or fungus becomes a tree.
    GrowTree,
    /// Crops, stems, sugar cane, cactus, bamboo, berries, cocoa, nether wart or chorus grow.
    GrowCrop,
    /// Kelp grows.
    GrowKelp,
    /// Vines of all kinds grow.
    GrowVine,
    /// Dripstone, icicles or amethyst grow.
    GrowRock,
    /// Grass spreads.
    SpreadGrass,
    /// Mycelium spreads.
    SpreadMycelium,
    /// Mushrooms spread.
    SpreadMushroom,
    /// Sculk spreads, or something grows from it.
    SpreadSculk,
    /// Snow settles.
    SettleSnow,
    /// Snow melts.
    MeltSnow,
    /// Water freezes.
    FreezeWater,
    /// Ice melts.
    MeltIce,
    /// Water freezes under somebody's enchanted boots.
    FreezeUnderfoot,
    /// Such ice melts.
    MeltFrostedIce,
    /// A snow golem leaves snow behind.
    TrailSnow,
    /// Leaves without a tree decay.
    DecayLeaves,
    /// Copper weathers.
    WeatherCopper,
    /// Coral dies without water.
    DryCoral,
    /// Farmland becomes dirt because it is dry.
    DryFarmland,
    /// Farmland becomes wetter or drier.
    MoistenFarmland,
    /// An explosion destroys blocks, wind moves them. `from` is its centre, where it can be refused
    /// as a whole. A candle that wind puts out is asked on its own, with
    /// [`What::Block`](crate::What::Block).
    Explode(Blast),
    /// An explosion hurts a being. `from` is its centre. Hurting this being is asked as well.
    HurtByBlast(Blast),
    /// An explosion pushes a player it does not hurt: one in creative mode, or with wind. `from` is
    /// its centre. Asked instead of [`HurtByBlast`](Self::HurtByBlast); if another player is behind
    /// it, hurting them is asked as well.
    PushByBlast(Blast),
    /// Hurting a player, asked where they are.
    HurtPlayer,
    /// The same with an explosion that is not wind.
    BlowUpPlayer,
    /// The smash of a mace pushes a being beside the one it hits. Where something has a say in it,
    /// hurting this being is asked; everywhere else it is pushed.
    PushWithMace,
    /// The same as [`HurtPlayer`](Self::HurtPlayer), asked where the attacker is.
    HurtPlayerFrom,
    /// Hurting a peaceful being that belongs to nobody.
    HurtAnimal,
    /// Hurting a being somebody has tamed.
    HurtTamed,
    /// Hurting a villager or a wandering trader.
    HurtVillager,
    /// Hurting a monster or a bat.
    HurtMonster,
    /// Hitting an armour stand.
    HurtArmorStand,
    /// Hitting an end crystal, which explodes.
    HurtCrystal,
    /// Hitting a boat or minecart, also without breaking it.
    HurtVehicle,
    /// A being that is no player hurts one, also with an arrow or by exploding.
    MobHurtsPlayer,
    /// A firework hurts a being. Hurting this being is asked as well.
    HurtByFirework,
    /// A splash or lingering potion bursts. Whom it harms is asked as hurting them.
    SplashPotion,
    /// A being appears.
    Appear(Origin),
    /// A being breaks a block.
    MobBreaks(Mob),
    /// A being puts a block somewhere.
    MobPlaces(Mob),
    /// A being makes another block of one.
    MobChanges(Mob),
    /// Somebody who dies with the effect "weaving" leaves cobwebs behind.
    LeaveCobwebs,
    /// Something that is no player destroys a thing or takes what it holds.
    DestroyThing(Thing),
    /// Something shot or thrown changes a block.
    Shoot(Shot),
    /// Somebody who comes through a portal makes a new one.
    MakePortal,
    /// Fire in a frame becomes a nether portal; asked for its blocks. Without permission the fire
    /// stays. Lighting the fire is asked before.
    LightPortal,
    /// Somebody or something is in a portal, which is about to take them away. Asked again as long
    /// as they stay in it.
    EnterPortal(Gate),
    /// An empty boat or minecart rolls from one block to the next.
    RollVehicle,
    /// Pushing a boat or minecart by walking into it.
    PushVehicle,
}

/// Portals that lead to another place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gate {
    /// A nether portal.
    Nether,
    /// An end portal.
    End,
    /// An end gateway.
    Gateway,
}

/// What explodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Blast {
    /// A creeper.
    Creeper,
    /// TNT, also in a minecart or in a sulfur cube.
    Tnt,
    /// The fireball of a ghast.
    Fireball,
    /// The skull of a wither.
    WitherSkull,
    /// A wither itself.
    Wither,
    /// An ender dragon.
    Dragon,
    /// The wind charge of a breeze.
    Breeze,
    /// The wind charge of a player or dispenser.
    WindCharge,
    /// A gust that comes from no wind charge and breaks nothing, such as that of an enchanted mace.
    Gust,
    /// An end crystal.
    Crystal,
    /// Everything else, such as a bed or a respawn anchor.
    Other,
}

/// How a being comes into the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    /// By itself, or in any way that has no name here.
    Nature,
    /// From a spawner.
    Spawner,
    /// Somebody lets it out of an egg or a bucket.
    Egg,
    /// A dispenser does.
    Dispenser,
    /// Its parents had it.
    Breeding,
    /// A command or another plugin.
    Plugin,
    /// Anyhow, but it is tame already.
    Tame,
}

/// Beings that change blocks, as far as they are told apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mob {
    /// An enderman.
    Enderman,
    /// A ravager.
    Ravager,
    /// A wither.
    Wither,
    /// Whoever breaks a door.
    DoorBreaker,
    /// Any other: a sheep eats grass, a silverfish hides.
    Other,
}

/// Things that hang or stand somewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Thing {
    /// A frame, or what is in it.
    Frame,
    /// A painting.
    Painting,
    /// An armour stand.
    ArmorStand,
}

/// What a shot does to a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shot {
    /// Sets it off: a target, a bell, a button.
    Operates,
    /// Breaks it: a pot, a chorus flower, dripstone.
    Breaks,
    /// Lights it: a candle, a campfire.
    Lights,
}

impl Action {
    /// Whether it happens to players without their doing much for it, so that they are not told
    /// when it is refused.
    pub const fn is_silent(self) -> bool {
        matches!(
            self,
            Self::PressPlate
                | Self::CrossTripwire
                | Self::SetOffSensor
                | Self::TiltDripleaf
                | Self::LightOre
                | Self::Trample
                | Self::Explode(_)
                | Self::HurtByBlast(_)
                | Self::PushByBlast(_)
                | Self::MobHurtsPlayer
                | Self::Appear(_)
                | Self::MobBreaks(_)
                | Self::MobPlaces(_)
                | Self::MobChanges(_)
                | Self::LeaveCobwebs
                | Self::DestroyThing(_)
                | Self::RollVehicle
                | Self::PushVehicle
                | Self::PutOutSelf
                | Self::PickUp
        )
    }
}
