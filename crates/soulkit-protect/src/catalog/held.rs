//! What is in a hand, as far as blocks and beings react to it.

/// What somebody holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Held {
    /// An empty hand.
    Nothing,
    /// An item without a meaning of its own here.
    Other,
    /// Flint and steel, a fire charge.
    Lighter,
    /// Strips, scrapes and unwaxes.
    Axe,
    /// Tills.
    Hoe,
    /// Makes paths and puts out campfires.
    Shovel,
    /// Shears.
    Shears,
    /// Honeycomb, which waxes.
    Wax,
    /// Dyes and inks.
    Dye,
    /// A brush.
    Brush,
    /// A book that fits on a lectern.
    Book,
    /// An eye of ender.
    Eye,
    /// A bottle of a drinkable potion. Only water does something to a block.
    Potion,
    /// An empty bottle.
    Bottle,
    /// An empty bucket.
    Bucket,
    /// A bucket of water without anything alive in it.
    Water,
    /// A bucket of lava.
    Lava,
    /// A bucket of powder snow.
    PowderSnow,
    /// An egg a being comes out of at once.
    SpawnEgg,
    /// A cushion, which is placed as a being.
    Cushion,
    /// A saddle or a harness, which is put on a being that has none.
    Gear,
    /// A lead or a name tag, which a being gets instead of being mounted.
    Tag,
}

/// The items of each kind. If one is in several, the first one counts.
pub(super) const ROWS: &[(Held, &[&str])] = &[
    (Held::Lighter, &["#creeper_igniters"]),
    (Held::Axe, &["#axes"]),
    (Held::Hoe, &["#hoes"]),
    (Held::Shovel, &["#shovels"]),
    (Held::Shears, &["shears"]),
    (Held::Wax, &["honeycomb"]),
    (Held::Dye, &["#dyes", "ink_sac", "glow_ink_sac"]),
    (Held::Brush, &["brush"]),
    (Held::Book, &["#lectern_books"]),
    (Held::Eye, &["ender_eye"]),
    (Held::Potion, &["potion"]),
    (Held::Bottle, &["glass_bottle"]),
    (Held::Bucket, &["bucket"]),
    (Held::Water, &["water_bucket"]),
    (Held::Lava, &["lava_bucket"]),
    (Held::PowderSnow, &["powder_snow_bucket"]),
    (Held::SpawnEgg, &["*_spawn_egg"]),
    (Held::Cushion, &["#cushions"]),
    (Held::Gear, &["saddle", "#harnesses"]),
    (Held::Tag, &["lead", "name_tag"]),
];
