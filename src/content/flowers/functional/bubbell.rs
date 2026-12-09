//! Bubbell and `botania:fake_air` (`BubbellBlockEntity`, `FakeAirBlock`; s9.md §3.2): a growing dome without water.
use std::sync::{LazyLock, OnceLock};

use mod_api::{
    self, BlockKey, BlockPart, BlockUpdateFlags, CanPlaceLiquidEvent, ClientHost, Compound,
    DrawContext, Flow, Host, LevelHost, LevelRef, LevelSide, LevelWriteHost, NeighborChangedEvent,
    PlaceLiquidEvent, RandomTickEvent, Registrar, RegistrationContext, ServerHost, Tag,
    TickBlockEvent,
};

use super::FunctionalBlock;
use crate::client::hud::WandHudBlock;
use crate::content::flowers::{
    self, BindTarget, FunctionalFlower, flower_readout,
    variant::{self, Variant},
};
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;
use crate::state::{self, KEY_MANA, compound, key, read_int};

const FLOWER: &str = "bubbell";
pub const FAKE_AIR_ID: &str = "botania:fake_air";
const FAKE_AIR_TYPE: &str = "fake_air";
const WATER: &str = "minecraft:water";
const AIR: &str = "minecraft:air";

const MAX_MANA: i32 = 2000;
const COLOUR: u32 = 0x0D_CF89;
const COST: i32 = 4;
const RANGE: i32 = 12;
const RANGE_PETITE: i32 = 6;
const START_RANGE: i32 = 2;
const GROW_PERIOD: i32 = 10;
const SYNC_PERIOD: i32 = 200;
/// `FakeAirBlock.neighborChanged` schedules its check this far ahead.
const RECHECK_DELAY: i32 = 4;
/// A fake air that may not stay leaves water one time in this many, else air.
const WATER_ODDS: i32 = 10;

const KEY_RANGE: &str = "range";
const KEY_FLOWER: [&str; 3] = ["flowerX", "flowerY", "flowerZ"];

/// One flower block per `variant::ids` entry, the petites with their shorter reach.
static BLOCKS: LazyLock<Vec<FunctionalBlock>> = LazyLock::new(|| {
    variant::ids(FLOWER, true)
        .iter()
        .map(|id| {
            let kind = variant_of(id);
            let act: super::Act = if kind.is_petite() {
                dry::<RANGE_PETITE>
            } else {
                dry::<RANGE>
            };
            FunctionalBlock::new(id, name(kind), COLOUR, MAX_MANA, false, act)
        })
        .collect()
});

static WATER_KEY: OnceLock<BlockKey> = OnceLock::new();
static FAKE_AIR_KEY: OnceLock<BlockKey> = OnceLock::new();

fn variant_of(id: &str) -> Variant {
    variant::variant_of(id).map_or(Variant::Normal, |(_, kind)| kind)
}

const fn name(kind: Variant) -> &'static str {
    match kind {
        Variant::Normal => "Bubbell",
        Variant::Floating => "Floating Bubbell",
        Variant::Petite => "Bubbell Petite",
        Variant::FloatingPetite => "Floating Bubbell Petite",
    }
}

fn block_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<&'static FunctionalBlock> {
    BLOCKS
        .iter()
        .find(|block| BindableBlock::is_at(*block, host, level, pos))
}

/// The saved `range`; a flower that never grew has none and reaches two.
fn read_range(nbt: &Compound) -> i32 {
    match nbt.get(&key(KEY_RANGE)) {
        Some(Tag::Int(range)) => *range,
        _ => START_RANGE,
    }
}

/// `tickFlower`'s upkeep: the range to clear this tick, or `None` with too little mana.
fn pulse(flower: &mut FunctionalFlower, range: i32, max: i32) -> Option<i32> {
    if flower.mana <= COST {
        return None;
    }
    flower.add_mana(-COST);
    let grows = flower.ticks_existed.cast_signed() % GROW_PERIOD == 0 && range < max;
    Some(range + i32::from(grows))
}

/// The cells strictly closer to `centre` than `range`, x fastest, then y, then z.
fn sphere(centre: [i32; 3], range: i32) -> impl Iterator<Item = [i32; 3]> {
    (-range..=range)
        .flat_map(move |z| {
            (-range..=range).flat_map(move |y| (-range..=range).map(move |x| [x, y, z]))
        })
        .filter(move |[x, y, z]| x * x + y * y + z * z < range * range)
        .map(move |offset| state::add(centre, offset))
}

fn flower_fields(flower: [i32; 3]) -> Vec<(&'static str, Tag)> {
    KEY_FLOWER.into_iter().zip(flower.map(Tag::Int)).collect()
}

fn read_flower(nbt: &Compound) -> Option<[i32; 3]> {
    let mut out = [0; 3];
    for (slot, name) in out.iter_mut().zip(KEY_FLOWER) {
        let Some(Tag::Int(value)) = nbt.get(&key(name)) else {
            return None;
        };
        *slot = *value;
    }
    Some(out)
}

/// `BubbellBlockEntity.tickFlower` for a flower reaching `MAX` at most; every water block in reach turns to fake air.
fn dry<const MAX: i32>(
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    let sync = flower.ticks_existed.cast_signed() % SYNC_PERIOD == 0;
    let saved = host
        .block_entity(level, pos)
        .and_then(|entity| entity.data(&*host))
        .map_or(START_RANGE, |nbt| read_range(&nbt));
    let Some(range) = pulse(flower, saved, MAX) else {
        return sync;
    };
    if range != saved {
        state::merge_data(
            host,
            level,
            pos,
            compound(vec![(KEY_RANGE, Tag::Int(range))]),
        );
    }
    let (Some(water), Some(fake)) = (WATER_KEY.get(), host.block_state_id(FAKE_AIR_ID)) else {
        return sync;
    };
    for cell in sphere(pos, range) {
        if level.block(&*host, cell).as_ref() == Some(water)
            && level.set_block(host, cell, fake, BlockUpdateFlags::CLIENTS) == Ok(true)
        {
            state::merge_data(host, level, cell, compound(flower_fields(pos)));
        }
    }
    sync
}

/// `isValidBubbell`; an unloaded flower can't be judged, so the air waits for a later tick.
fn flower_holds(level: &dyn LevelHost, at: [i32; 3]) -> bool {
    if !level.is_loaded(at) {
        return true;
    }
    let is_bubbell = level
        .block_state(at)
        .and_then(|found| level.state_block(found))
        .is_some_and(|found| variant::ids(FLOWER, true).contains(&found));
    is_bubbell
        && level
            .block_entity(at)
            .and_then(|entity| level.block_entity_data(entity))
            .is_some_and(|nbt| read_int(&nbt, KEY_MANA) > COST)
}

/// `FakeAirBlock.shouldRemove`.
fn should_remove(level: &dyn LevelHost, pos: [i32; 3]) -> bool {
    level
        .block_entity(pos)
        .and_then(|entity| level.block_entity_data(entity))
        .and_then(|nbt| read_flower(&nbt))
        .is_none_or(|flower| !flower_holds(level, flower))
}

/// `FakeAirBlock.tick`, which random ticks run too.
fn collapse(level: &mut dyn LevelWriteHost, pos: [i32; 3]) {
    if !should_remove(level, pos) {
        return;
    }
    let Some(roll) = level.with_random(|random| random.next_int_bound(WATER_ODDS)) else {
        return;
    };
    let left = if roll == 0 { WATER } else { AIR };
    if let Some(left) = level.block_state_id(left) {
        level.set_block(
            pos,
            left,
            BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS,
        );
    }
}

/// One wand binding and HUD over the four flower blocks.
struct Bubbells;

impl BindableBlock for Bubbells {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        block_at(host, level, pos).is_some()
    }

    fn can_select(&self, _: &dyn Host, _: LevelRef, _: [i32; 3], _: u128) -> bool {
        true
    }

    fn bind_to(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        target: [i32; 3],
    ) -> bool {
        flowers::bind_to(host, level, pos, BindTarget::Pool, target)
    }
}

impl WandHudBlock for Bubbells {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        block_at(host, level, pos).is_some()
    }

    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        if let Some(block) = block_at(host, level, pos) {
            block.draw(host, draw, level, pos, data);
        }
    }
}

fn line(kind: Variant, pos: [i32; 3], flower: &FunctionalFlower, range: i32, time: i64) -> String {
    flower_readout(
        name(kind),
        pos,
        flower.mana,
        MAX_MANA,
        flower.binding,
        &format!("range {range}"),
        time,
    )
}

pub struct BubbellModule;

impl BotaniaModule for BubbellModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&Bubbells)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&Bubbells)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let (id, _) = variant::ids(FLOWER, true)
            .iter()
            .zip(BLOCKS.iter())
            .find(|(_, block)| BindableBlock::is_at(*block, host, level, pos))?;
        let nbt = host.block_entity(level, pos)?.data(host)?;
        Some(line(
            variant_of(id),
            pos,
            &FunctionalFlower::read(&nbt, MAX_MANA),
            read_range(&nbt),
            level.game_time(host).unwrap_or(0),
        ))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCKS.iter().for_each(|block| block.register(r));
        let _ = WATER_KEY.set(r.block_key(WATER));
        let fake_air = r.block_key(FAKE_AIR_ID);
        let _ = FAKE_AIR_KEY.set(fake_air);
        let _ = r
            .block_entity_type(FAKE_AIR_TYPE)
            .blocks(&[FAKE_AIR_ID])
            .build();
        r.block_part(fake_air, FakeAirPart);
    }
}

/// `FakeAirBlock`: air that no fluid enters and that lasts only while its Bubbell has mana.
struct FakeAirPart;

#[mod_api::sunrise_part]
impl BlockPart for FakeAirPart {
    fn can_place_liquid(&self, _: LevelSide, _: &mut CanPlaceLiquidEvent) -> Option<bool> {
        Some(false)
    }

    fn place_liquid(&self, _: &mut dyn LevelWriteHost, _: &mut PlaceLiquidEvent) -> Option<bool> {
        Some(false)
    }

    fn neighbor_changed(&self, level: &mut dyn LevelWriteHost, event: &mut NeighborChangedEvent) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        if let Some(block) = FAKE_AIR_KEY.get()
            && should_remove(level, pos)
        {
            level.schedule_block_tick(pos, *block, RECHECK_DELAY);
        }
    }

    fn tick_block(&self, level: &mut dyn LevelWriteHost, event: &mut TickBlockEvent) -> Flow {
        collapse(level, [event.pos.x, event.pos.y, event.pos.z]);
        Flow::Cancel
    }

    fn random_tick(&self, level: &mut dyn LevelWriteHost, event: &mut RandomTickEvent) -> Flow {
        collapse(level, [event.pos.x, event.pos.y, event.pos.z]);
        Flow::Cancel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flower(mana: i32, ticks_existed: u32) -> FunctionalFlower {
        FunctionalFlower {
            mana,
            max_mana: MAX_MANA,
            binding: None,
            ticks_existed,
            redstone_signal: 0,
        }
    }

    #[test]
    fn a_tick_costs_four_and_needs_more_than_four() {
        let mut dry = flower(4, 10);
        assert_eq!(pulse(&mut dry, 2, RANGE), None);
        assert_eq!(dry.mana, 4);
        let mut wet = flower(5, 11);
        assert_eq!(pulse(&mut wet, 2, RANGE), Some(2));
        assert_eq!(wet.mana, 1);
    }

    #[test]
    fn the_range_grows_every_ten_ticks_to_its_maximum() {
        assert_eq!(pulse(&mut flower(100, 10), 2, RANGE), Some(3));
        assert_eq!(pulse(&mut flower(100, 19), 3, RANGE), Some(3));
        assert_eq!(pulse(&mut flower(100, 20), 11, RANGE), Some(12));
        assert_eq!(pulse(&mut flower(100, 20), 12, RANGE), Some(12));
        assert_eq!(pulse(&mut flower(100, 20), 6, RANGE_PETITE), Some(6));
    }

    #[test]
    fn the_sphere_holds_the_cells_strictly_inside_the_range() {
        let cells: Vec<_> = sphere([10, 64, -3], 2).collect();
        assert_eq!(cells.len(), 27);
        assert!(cells.contains(&[11, 65, -2]));
        assert!(!cells.contains(&[12, 64, -3]));
        assert_eq!(cells[0], [9, 63, -4]);
        assert_eq!(cells[1], [10, 63, -4]);
        assert!(sphere([0, 0, 0], 12).all(|[x, y, z]| x * x + y * y + z * z < 144));
    }

    #[test]
    fn a_flower_that_never_grew_reaches_two() {
        assert_eq!(read_range(&Compound::new()), 2);
        assert_eq!(read_range(&compound(vec![(KEY_RANGE, Tag::Int(9))])), 9);
    }

    #[test]
    fn fake_air_remembers_its_flower_under_upstreams_keys() {
        let saved = compound(flower_fields([3, -4, 5]));
        assert_eq!(read_int(&saved, "flowerX"), 3);
        assert_eq!(read_int(&saved, "flowerY"), -4);
        assert_eq!(read_int(&saved, "flowerZ"), 5);
        assert_eq!(read_flower(&saved), Some([3, -4, 5]));
        assert_eq!(read_flower(&Compound::new()), None);
    }

    #[test]
    fn the_four_blocks_are_named_and_sized_by_variant() {
        let names: Vec<_> = variant::ids(FLOWER, true)
            .iter()
            .map(|id| name(variant_of(id)))
            .collect();
        assert_eq!(
            names,
            [
                "Bubbell",
                "Floating Bubbell",
                "Bubbell Petite",
                "Floating Bubbell Petite"
            ]
        );
        assert_eq!(BLOCKS.len(), 4);
    }

    #[test]
    fn the_readout_adds_the_range() {
        assert_eq!(
            line(Variant::Petite, [1, 64, -3], &flower(40, 7), 6, 99),
            "Bubbell Petite at [1, 64, -3]: 40/2000 mana, binding none, range 6, t=99"
        );
    }
}
