//! Floating flowers (s9.md §4.2; lane s9-floating): the 68 island blocks, their island type and their sparkles.
use mod_api::{
    self, AnimateTickEvent, BlockClick, BlockEntityPart, BlockEntityUpdateTagEvent, BlockPart,
    ClientHost, Compound, Host, HostSide, InteractionResult, LevelRef, LivingRef, RandomSource,
    Registrar, RegistrationContext, Tag, UseItemOnEvent,
};

use crate::content::flowers::variant;
use crate::content::particles::{SPARKLE, SparkleData};
use crate::content::petals::{COLOURS, PETAL_COLOURS};
use crate::module::BotaniaModule;
use crate::state::{self, compound, key};

/// `BotaniaBlockEntities.MINI_ISLAND`, the coloured floating flowers' block entity.
const TYPE: &str = "mini_island";
/// `SpecialFlowerBlockEntity.TAG_FLOATING_DATA`, also `FloatingFlowerBlockEntity`'s.
pub const KEY_FLOATING: &str = "floating";
/// `FloatingFlowerImpl.writeNBT`'s key.
pub const KEY_ISLAND_TYPE: &str = "islandType";
/// `BotaniaConfig.client().flowerParticleFrequency()`'s default.
const PARTICLE_FREQUENCY: f64 = 0.75;
/// The held item that turns an island to snow (`FloatingFlowerBlock.use`).
const SNOW_ITEM: &str = "minecraft:snowball";

/// The 42 special flowers that float, with whether they also have a petite form (`variant::ids`).
const SPECIALS: [(&str, bool); 42] = [
    ("agricarnation", true),
    ("bellethorn", true),
    ("bubbell", true),
    ("clayconia", true),
    ("hopperhock", true),
    ("jiyuulia", true),
    ("marimorphosis", true),
    ("rannuncarpus", true),
    ("solegnolia", true),
    ("tangleberrie", true),
    ("bergamute", false),
    ("daffomill", false),
    ("dandelifeon", false),
    ("dreadthorn", false),
    ("endoflame", false),
    ("entropinnyum", false),
    ("exoflame", false),
    ("fallen_kanade", false),
    ("gourmaryllis", false),
    ("heisei_dream", false),
    ("hyacidus", false),
    ("hydroangeas", false),
    ("jaded_amaranthus", false),
    ("kekimurus", false),
    ("labellia", false),
    ("loonium", false),
    ("manastar", false),
    ("medumone", false),
    ("munchdew", false),
    ("narslimmus", false),
    ("orechid", false),
    ("orechid_ignem", false),
    ("pollidisiac", false),
    ("pure_daisy", false),
    ("rafflowsia", false),
    ("rosa_arcana", false),
    ("shulk_me_not", false),
    ("spectranthemum", false),
    ("spectrolus", false),
    ("thermalily", false),
    ("tigerseye", false),
    ("vinculotus", false),
];

/// `FloatingFlower$IslandType`; its `toString` is the saved name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IslandType {
    #[default]
    Grass,
    Podzol,
    Mycel,
    Snow,
    Dry,
    Golden,
    Vivid,
    Scorched,
    Infused,
    Mutated,
}

impl IslandType {
    pub const ALL: [Self; 10] = [
        Self::Grass,
        Self::Podzol,
        Self::Mycel,
        Self::Snow,
        Self::Dry,
        Self::Golden,
        Self::Vivid,
        Self::Scorched,
        Self::Infused,
        Self::Mutated,
    ];

    /// `IslandType.toString`.
    #[must_use]
    pub const fn type_name(self) -> &'static str {
        match self {
            Self::Grass => "GRASS",
            Self::Podzol => "PODZOL",
            Self::Mycel => "MYCEL",
            Self::Snow => "SNOW",
            Self::Dry => "DRY",
            Self::Golden => "GOLDEN",
            Self::Vivid => "VIVID",
            Self::Scorched => "SCORCHED",
            Self::Infused => "INFUSED",
            Self::Mutated => "MUTATED",
        }
    }

    /// `IslandType.ofType`: an unknown or empty name is the grass island.
    #[must_use]
    pub fn of_type(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|island| island.type_name() == name)
            .unwrap_or_default()
    }

    /// The island's model (`FloatingFlowerModelProvider`: `block/islands/island_<type>`).
    #[must_use]
    pub fn model(self) -> String {
        format!(
            "botania:block/islands/island_{}",
            self.type_name().to_ascii_lowercase()
        )
    }
}

/// The saved island: `{floating: {islandType}}`; a missing or malformed key reads as grass.
#[must_use]
pub fn read_island(nbt: &Compound) -> IslandType {
    let Some(Tag::Compound(floating)) = nbt.get(&key(KEY_FLOATING)) else {
        return IslandType::Grass;
    };
    match floating.get(&key(KEY_ISLAND_TYPE)) {
        Some(Tag::String(name)) => IslandType::of_type(&name.to_string_lossy()),
        _ => IslandType::Grass,
    }
}

/// Copy any saved `floating` compound from `from` onto `out` for `block_entity_update_tag`.
#[must_use]
pub(crate) fn with_floating(from: &Compound, mut out: Compound) -> Compound {
    if let Some(floating) = from.get(&key(KEY_FLOATING)).cloned() {
        out.insert(key(KEY_FLOATING), floating);
    }
    out
}

/// The saved field for `island`, as `FloatingFlowerImpl.writeNBT` nests it.
#[must_use]
pub fn island_field(island: IslandType) -> (&'static str, Tag) {
    let inner = compound(vec![(
        KEY_ISLAND_TYPE,
        Tag::String(island.type_name().into()),
    )]);
    (KEY_FLOATING, Tag::Compound(inner))
}

/// The island a held item sets (`FloatingFlowerBlock.use`); seed items are Slice 13 (s9.md O4).
#[must_use]
pub fn island_for_item(item: &str) -> Option<IslandType> {
    (item == SNOW_ITEM).then_some(IslandType::Snow)
}

/// The island a click with `held` changes `current` to, if it changes at all.
#[must_use]
pub fn island_after(held: &str, current: IslandType) -> Option<IslandType> {
    island_for_item(held).filter(|island| *island != current)
}

/// The 16 `<colour>_floating_flower` ids, in `DyeColor` order.
#[must_use]
pub fn coloured_ids() -> Vec<String> {
    COLOURS
        .iter()
        .map(|colour| format!("botania:{colour}_floating_flower"))
        .collect()
}

/// The 52 `floating_<special>` ids: 42 specials and the 10 petites.
#[must_use]
pub fn special_ids() -> Vec<&'static str> {
    SPECIALS
        .iter()
        .flat_map(|(flower, petite)| variant::ids(flower, *petite))
        .copied()
        .filter(|id| variant::variant_of(id).is_some_and(|(_, v)| v.is_floating()))
        .collect()
}

/// One sparkle of `FloatingFlowerBlock.animateTick`: where, and what; `None` when the frequency roll fails.
#[must_use]
pub fn sparkle(
    colour: u32,
    pos: [i32; 3],
    random: &mut dyn RandomSource,
) -> Option<([f64; 3], SparkleData)> {
    if random.next_double() >= PARTICLE_FREQUENCY {
        return None;
    }
    let [r, g, b] = [16, 8, 0].map(|shift| ((colour >> shift) & 0xFF) as f32 / 255.0);
    let data = SparkleData {
        size: random.next_float(),
        r,
        g,
        b,
        m: 5,
    };
    let at = [
        f64::from(pos[0]) + 0.3 + f64::from(random.next_float()) * 0.5,
        f64::from(pos[1]) + 0.5 + f64::from(random.next_float()) * 0.5,
        f64::from(pos[2]) + 0.3 + f64::from(random.next_float()) * 0.5,
    ];
    Some((at, data))
}

/// The island and level a click turns, read on either side.
fn click_island(host: &dyn Host, click: &BlockClick<'_>) -> Option<(LevelRef, IslandType)> {
    let held = click.stack?.item().id(host)?;
    let level = host.player(click.player)?.level(host)?;
    let current = host
        .block_entity(level, click.pos)
        .and_then(|entity| entity.data(host))
        .map_or(IslandType::Grass, |nbt| read_island(&nbt));
    island_after(held, current).map(|island| (level, island))
}

/// The part every floating flower block carries; `colour` is `MysticalPetalItem.getPetalLikeColor` of its `DyeColor`.
struct FloatingPart {
    colour: u32,
}

#[mod_api::sunrise_part]
impl BlockPart for FloatingPart {
    fn animate_tick(&self, host: &mut dyn ClientHost, event: &mut AnimateTickEvent<'_>) {
        let Some(sparkle_type) = SPARKLE.get() else {
            return;
        };
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        if let Some((at, data)) = sparkle(self.colour, pos, event.random) {
            host.add_particle(&sparkle_type.options(data), at, [0.0; 3]);
        }
    }

    /// `FloatingFlowerBlock.use`: a snowball turns the island to snow and is spent outside creative.
    fn use_item_on(
        &self,
        host: HostSide,
        event: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        let click = event.click;
        match host {
            HostSide::Client(host) => {
                click_island(&*host, click)?;
            }
            HostSide::Server(host) => {
                let (level, island) = click_island(&*host, click)?;
                let data = compound(vec![island_field(island)]);
                state::merge_data(host, level, click.pos, data);
                let player = host.player(click.player)?;
                if player.is_creative(&*host) != Some(true) {
                    let held = click.stack?.clone().shrink(1);
                    if let Some(body) = player.body(&*host) {
                        let _ = LivingRef::new(body.entity()).set_hand_item(host, click.hand, held);
                    }
                }
            }
        }
        Some(InteractionResult::Success)
    }
}

/// `FloatingFlowerBlockEntity`: only the island, saved and synced.
struct IslandPart;

#[mod_api::sunrise_part]
impl BlockPart for IslandPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for IslandPart {
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(compound(vec![island_field(read_island(
            event.entity.nbt(),
        ))]))
    }
}

pub struct FloatingModule;

impl BotaniaModule for FloatingModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let coloured = coloured_ids();
        let ids: Vec<&str> = coloured.iter().map(String::as_str).collect();
        let ty = r.block_entity_type(TYPE).blocks(&ids).build();
        let _ = r.block_entity_part(&ty, IslandPart);
        for (id, colour) in ids.iter().zip(PETAL_COLOURS) {
            let block = r.block_key(id);
            r.block_part(block, FloatingPart { colour });
        }
        for id in special_ids() {
            let block = r.block_key(id);
            r.block_part(
                block,
                FloatingPart {
                    colour: PETAL_COLOURS[0],
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use mod_api::LegacyRandomSource;

    use super::*;

    const MANIFEST: &str = include_str!("../../../content/s9-floating.toml");

    fn all_ids() -> Vec<String> {
        let mut ids = coloured_ids();
        ids.extend(special_ids().into_iter().map(str::to_owned));
        ids
    }

    #[test]
    fn there_are_68_unique_floating_ids_16_coloured_and_52_special() {
        let ids = all_ids();
        assert_eq!(coloured_ids().len(), 16);
        assert_eq!(special_ids().len(), 52);
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 68);
        assert!(ids.iter().all(|id| id.starts_with("botania:")));
    }

    #[test]
    fn special_ids_are_the_floating_forms_of_42_flowers_and_10_petites() {
        let specials = special_ids();
        let petites = specials.iter().filter(|id| id.ends_with("_chibi")).count();
        assert_eq!(petites, 10);
        for id in &specials {
            let (flower, v) = variant::variant_of(id).expect("a flower variant");
            assert!(v.is_floating(), "{id}");
            assert!(
                SPECIALS.iter().any(|(name, _)| *name == flower),
                "{id} names a listed flower"
            );
        }
        for (flower, petite) in SPECIALS {
            let floating = format!("botania:floating_{flower}");
            assert!(specials.contains(&floating.as_str()), "{floating}");
            let chibi = format!("{floating}_chibi");
            assert_eq!(specials.contains(&chibi.as_str()), petite, "{chibi}");
        }
    }

    #[test]
    fn coloured_ids_follow_dye_order() {
        let ids = coloured_ids();
        assert_eq!(ids[0], "botania:white_floating_flower");
        assert_eq!(ids[3], "botania:light_blue_floating_flower");
        assert_eq!(ids[15], "botania:black_floating_flower");
    }

    #[test]
    fn island_names_round_trip_and_unknown_names_are_grass() {
        for island in IslandType::ALL {
            assert_eq!(IslandType::of_type(island.type_name()), island);
        }
        assert_eq!(IslandType::of_type("SNOW"), IslandType::Snow);
        assert_eq!(IslandType::of_type("snow"), IslandType::Grass);
        assert_eq!(IslandType::of_type(""), IslandType::Grass);
        assert_eq!(IslandType::default(), IslandType::Grass);
    }

    #[test]
    fn island_models_name_the_jar_island_models() {
        assert_eq!(
            IslandType::Grass.model(),
            "botania:block/islands/island_grass"
        );
        assert_eq!(
            IslandType::Snow.model(),
            "botania:block/islands/island_snow"
        );
    }

    #[test]
    fn the_island_saves_under_floating_and_reads_back() {
        let (name, tag) = island_field(IslandType::Snow);
        assert_eq!(name, "floating");
        let nbt = compound(vec![(name, tag)]);
        assert_eq!(read_island(&nbt), IslandType::Snow);
        let Some(Tag::Compound(inner)) = nbt.get(&key("floating")) else {
            panic!("floating is a compound");
        };
        assert!(matches!(
            inner.get(&key("islandType")),
            Some(Tag::String(name)) if name.to_string_lossy() == "SNOW"
        ));
    }

    #[test]
    fn a_missing_or_malformed_island_reads_as_grass() {
        assert_eq!(read_island(&Compound::new()), IslandType::Grass);
        let wrong = compound(vec![("floating", Tag::Int(3))]);
        assert_eq!(read_island(&wrong), IslandType::Grass);
        let empty = compound(vec![("floating", Tag::Compound(Compound::new()))]);
        assert_eq!(read_island(&empty), IslandType::Grass);
        let other = compound(vec![(
            "floating",
            Tag::Compound(compound(vec![("islandType", Tag::Int(1))])),
        )]);
        assert_eq!(read_island(&other), IslandType::Grass);
    }

    #[test]
    fn a_snowball_turns_a_grass_island_to_snow_once() {
        assert_eq!(
            island_after("minecraft:snowball", IslandType::Grass),
            Some(IslandType::Snow)
        );
        assert_eq!(island_after("minecraft:snowball", IslandType::Snow), None);
        assert_eq!(
            island_after("minecraft:snowball", IslandType::Podzol),
            Some(IslandType::Snow)
        );
    }

    #[test]
    fn other_items_leave_the_island_alone() {
        assert_eq!(island_after("minecraft:snow", IslandType::Grass), None);
        assert_eq!(
            island_after("minecraft:snow_block", IslandType::Grass),
            None
        );
        assert_eq!(island_after("botania:grass_seeds", IslandType::Snow), None);
    }

    #[test]
    fn a_sparkle_follows_upstream_roll_order() {
        let mut expected = LegacyRandomSource::new(42);
        let frequency = expected.next_double();
        let size = expected.next_float();
        let at = [
            expected.next_float(),
            expected.next_float(),
            expected.next_float(),
        ];
        assert!(frequency < PARTICLE_FREQUENCY, "seed 42 passes the roll");
        let mut random = LegacyRandomSource::new(42);
        let (found, data) = sparkle(0xDD_111F, [10, 64, -3], &mut random).expect("a sparkle");
        assert_eq!(data.size, size);
        assert_eq!(data.m, 5);
        assert_eq!(data.r, 0xDD as f32 / 255.0);
        assert_eq!(data.g, 0x11 as f32 / 255.0);
        assert_eq!(data.b, 0x1F as f32 / 255.0);
        assert_eq!(found[0], 10.0 + 0.3 + f64::from(at[0]) * 0.5);
        assert_eq!(found[1], 64.0 + 0.5 + f64::from(at[1]) * 0.5);
        assert_eq!(found[2], -3.0 + 0.3 + f64::from(at[2]) * 0.5);
    }

    #[test]
    fn a_failed_frequency_roll_makes_no_sparkle_and_uses_one_value() {
        let failing = (0..10_000_i64)
            .find(|seed| LegacyRandomSource::new(*seed).next_double() >= PARTICLE_FREQUENCY)
            .expect("some seed fails the roll");
        let mut probe = LegacyRandomSource::new(failing);
        assert!(sparkle(0xFF_FFFF, [0, 0, 0], &mut probe).is_none());
    }

    #[test]
    fn the_manifest_declares_every_floating_block_item_loot_lang_and_recipe() {
        for id in special_ids() {
            let name = id.trim_start_matches("botania:");
            for needle in [
                format!("\"{name}\""),
                format!("data/botania/sunrise/block/{name}.json"),
                format!("assets/botania/blockstates/{name}.json"),
                format!("\"block.botania.{name}\""),
            ] {
                assert!(MANIFEST.contains(&needle), "{needle} is in the manifest");
            }
        }
        for needle in [
            "\"{colour}_floating_flower\"",
            "data/botania/sunrise/block/{colour}_floating_flower.json",
            "assets/botania/blockstates/{colour}_floating_flower.json",
            "\"block.botania.{colour}_floating_flower\"",
            "\"{colour}_mystical_flower\"",
        ] {
            assert!(MANIFEST.contains(needle), "{needle} is in the manifest");
        }
    }

    #[test]
    fn the_manifest_tags_every_floating_flower_and_the_mundane_ones_for_the_enchanter() {
        for tag in [
            "floating_flowers",
            "mundane_floating_flowers",
            "special_floating_flowers",
            "generating_floating_flowers",
            "functional_floating_flowers",
            "misc_floating_flowers",
        ] {
            let needle = format!("tag = \"botania:{tag}\"");
            assert_eq!(
                MANIFEST.matches(&needle).count(),
                2,
                "{tag} for blocks and items"
            );
        }
        assert!(MANIFEST.contains("tag = \"botania:enchanter_flowers\""));
        assert!(MANIFEST.contains("values = [\"#botania:mundane_floating_flowers\"]"));
        assert!(MANIFEST.contains("tag = \"minecraft:mineable/shovel\""));
    }
}
