//! Exoflame (`ExoflameBlockEntity`): keeps the furnaces around it lit and cooking 1.5× faster (one extra cook tick every second tick; s9.md §3.4; lane s9-items).
use std::sync::OnceLock;

use mod_api::{
    BlockUpdateFlags, ClientHost, Compound, DrawContext, Host, HostBlockStates, Identifier,
    ItemStack, LevelRef, RecipeInput, Registrar, RegistrationContext, ServerHost, Tag,
};

use super::{Act, FunctionalBlock};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::FunctionalFlower;
use crate::content::flowers::variant::{self, Variant};
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;
use crate::state::{self, compound, key, read_int};

/// `BotaniaFlowerBlocks.EXOFLAME`.
pub const ID: &str = "botania:exoflame";
const FLOWER: &str = "exoflame";
const NAME: &str = "Exoflame";
const FLOATING_NAME: &str = "Floating Exoflame";
/// `ExoflameBlockEntity.getColor`.
const COLOUR: u32 = 0x66_1600;
/// `ExoflameBlockEntity.getMaxMana`, and the cost of one burn boost.
const MAX_MANA: i32 = 300;
const COST: i32 = 300;
/// The box around the flower (`Exo:40–48`): `±RANGE` across, `±RANGE_Y` up and down.
const RANGE: i32 = 5;
const RANGE_Y: i32 = 2;
/// What `boostBurnTime` adds to the furnace's lit time.
const BURN_BOOST: i32 = 200;
/// A furnace this close to going out is refuelled (`getBurnTime() < 2`).
const REFUEL_BELOW: i32 = 2;

/// The 26.3 furnace keys the port reads and writes.
const KEY_LIT_TIME: &str = "lit_time_remaining";
const KEY_COOK_PROGRESS: &str = "cooking_time_spent";
const KEY_COOK_TOTAL: &str = "cooking_total_time";
const KEY_ITEMS: &str = "Items";
const KEY_SLOT: &str = "Slot";
const INPUT_SLOT: i64 = 0;
const OUTPUT_SLOT: i64 = 2;

static BLOCKS: Variants =
    Variants::new(FLOWER, [NAME, FLOATING_NAME], COLOUR, MAX_MANA, false, fuel);

/// A functional flower's ground and floating blocks behind one wand binding, HUD and readout.
pub(super) struct Variants {
    flower: &'static str,
    names: [&'static str; 2],
    colour: u32,
    max_mana: i32,
    accepts_redstone: bool,
    act: Act,
    blocks: OnceLock<Vec<FunctionalBlock>>,
}

impl Variants {
    pub(super) const fn new(
        flower: &'static str,
        names: [&'static str; 2],
        colour: u32,
        max_mana: i32,
        accepts_redstone: bool,
        act: Act,
    ) -> Self {
        Self {
            flower,
            names,
            colour,
            max_mana,
            accepts_redstone,
            act,
            blocks: OnceLock::new(),
        }
    }

    /// One block per id `variant::ids` gives, ground first; each name comes from the id's variant.
    fn blocks(&self) -> &[FunctionalBlock] {
        self.blocks.get_or_init(|| {
            variant::ids(self.flower, false)
                .iter()
                .map(|id| {
                    let floating = variant::variant_of(id)
                        .is_some_and(|(_, variant)| variant == Variant::Floating);
                    let name = self.names[usize::from(floating)];
                    FunctionalBlock::new(
                        id,
                        name,
                        self.colour,
                        self.max_mana,
                        self.accepts_redstone,
                        self.act,
                    )
                })
                .collect()
        })
    }

    pub(super) fn register(&'static self, r: &mut dyn Registrar) {
        self.blocks().iter().for_each(|block| block.register(r));
    }

    pub(super) fn readout(
        &self,
        host: &dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
    ) -> Option<String> {
        self.blocks()
            .iter()
            .find_map(|block| block.readout(host, level, pos))
    }

    fn at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<&FunctionalBlock> {
        self.blocks()
            .iter()
            .find(|block| BindableBlock::is_at(*block, host, level, pos))
    }
}

impl BindableBlock for Variants {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        self.at(host, level, pos).is_some()
    }

    fn can_select(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3], player: u128) -> bool {
        self.at(host, level, pos)
            .is_some_and(|block| block.can_select(host, level, pos, player))
    }

    fn bind_to(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        target: [i32; 3],
    ) -> bool {
        self.at(&*host, level, pos)
            .is_some_and(|block| block.bind_to(host, level, pos, target))
    }
}

impl WandHudBlock for Variants {
    fn is_at(&self, host: &dyn mod_api::ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        self.blocks()
            .iter()
            .any(|block| WandHudBlock::is_at(block, host, level, pos))
    }

    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        if let Some(block) = self
            .blocks()
            .iter()
            .find(|block| WandHudBlock::is_at(*block, host, level, pos))
        {
            block.draw(host, draw, level, pos, data);
        }
    }
}

pub struct ExoflameModule;

impl BotaniaModule for ExoflameModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&BLOCKS)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&BLOCKS)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        BLOCKS.readout(host, level, pos)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCKS.register(r);
    }
}

/// The three machines `findExoflameHeatable` wraps, with the recipe type each cooks by.
#[must_use]
fn recipe_type(block_entity: &str) -> Option<&'static str> {
    match block_entity {
        "minecraft:furnace" => Some("minecraft:smelting"),
        "minecraft:blast_furnace" => Some("minecraft:blasting"),
        "minecraft:smoker" => Some("minecraft:smoking"),
        _ => None,
    }
}

/// A furnace's saved clock: the three ints the boosts read (`AbstractFurnaceBlockEntityAccessor`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FurnaceClock {
    lit_time: i32,
    cook_progress: i32,
    cook_total: i32,
}

impl FurnaceClock {
    fn read(nbt: &Compound) -> Self {
        Self {
            lit_time: read_int(nbt, KEY_LIT_TIME),
            cook_progress: read_int(nbt, KEY_COOK_PROGRESS),
            cook_total: read_int(nbt, KEY_COOK_TOTAL),
        }
    }

    /// `getBurnTime() < 2` (`Exo:52`).
    const fn wants_fuel(self) -> bool {
        self.lit_time < REFUEL_BELOW
    }

    /// `boostBurnTime` (`ExoflameFurnaceHandler:61–`): the lit block state only when the fire was out, then `+200`.
    const fn boosted_lit_time(self) -> i32 {
        self.lit_time.saturating_add(BURN_BOOST)
    }

    const fn needs_lit_state(self) -> bool {
        self.lit_time == 0
    }

    /// `boostCookTime`: one tick further, never to the finishing tick.
    fn boosted_progress(self) -> i32 {
        (self.cook_total - 1).min(self.cook_progress.saturating_add(1))
    }
}

/// `canFurnaceBurn`'s output test: an empty slot, or the same item with room under its stack limit.
#[must_use]
const fn output_has_room(held: Option<(bool, u32)>, item_max: u32) -> bool {
    match held {
        None => true,
        Some((same_item, count)) => same_item && count < item_max,
    }
}

/// The stack in `slot` of a furnace's saved `Items`.
fn slot_stack(host: &dyn Host, nbt: &Compound, slot: i64) -> Option<ItemStack> {
    let Some(Tag::List(items)) = nbt.get(&key(KEY_ITEMS)) else {
        return None;
    };
    items.iter().find_map(|entry| {
        let Tag::Compound(entry) = entry else {
            return None;
        };
        let at = entry.get(&key(KEY_SLOT)).and_then(state::whole_number)?;
        (at == slot)
            .then(|| ItemStack::from_nbt(host, entry))
            .flatten()
    })
}

/// `ExoflameFurnaceHandler.canSmelt`: an input the machine's recipe cooks, into an output slot with room.
fn can_smelt(host: &dyn Host, level: LevelRef, recipe_type: &str, nbt: &Compound) -> bool {
    let Some(input) = slot_stack(host, nbt, INPUT_SLOT) else {
        return false;
    };
    let Ok(recipe_type) = Identifier::parse(recipe_type) else {
        return false;
    };
    let Ok(Some(found)) = level.recipe_for(host, &recipe_type, &RecipeInput::Single(input)) else {
        return false;
    };
    let held =
        slot_stack(host, nbt, OUTPUT_SLOT).map(|out| (out.same_item(&found.output), out.count()));
    let item_max = host.max_stack_size(found.output.item()).unwrap_or(64);
    output_has_room(held, item_max)
}

/// The cells `BlockPos.betweenClosed(-5, -2, -5 … +5, +2, +5)` visits: x fastest, then y, then z.
fn cells([x, y, z]: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    (-RANGE..=RANGE).flat_map(move |dz| {
        (-RANGE_Y..=RANGE_Y)
            .flat_map(move |dy| (-RANGE..=RANGE).map(move |dx| [x + dx, y + dy, z + dz]))
    })
}

/// A furnace the flower may boost: its entity, recipe type and saved data.
struct Furnace {
    pos: [i32; 3],
    recipe_type: &'static str,
    nbt: Compound,
}

impl Furnace {
    fn at(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<Self> {
        let entity = host.block_entity(level, pos)?;
        let kind = entity.kind(host)?;
        let recipe_type = recipe_type(kind.id(host)?)?;
        Some(Self {
            pos,
            recipe_type,
            nbt: entity.data(host)?,
        })
    }

    /// `boostBurnTime`: the block's `lit` when the fire was out, then `litTime += 200`.
    fn refuel(&self, host: &mut dyn ServerHost, level: LevelRef) {
        let clock = FurnaceClock::read(&self.nbt);
        if clock.needs_lit_state() {
            let lit = level
                .block_state(&*host, self.pos)
                .and_then(|state| state.with(&host.block_states(), "lit", "true").ok());
            if let Some(lit) = lit {
                let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS;
                let _ = level.set_block(host, self.pos, lit, flags);
            }
        }
        let boost = compound(vec![(KEY_LIT_TIME, Tag::Int(clock.boosted_lit_time()))]);
        state::merge_data(host, level, self.pos, boost);
    }

    /// `boostCookTime`.
    fn speed_up(&self, host: &mut dyn ServerHost, level: LevelRef) {
        let progress = FurnaceClock::read(&self.nbt).boosted_progress();
        let boost = compound(vec![(KEY_COOK_PROGRESS, Tag::Int(progress))]);
        state::merge_data(host, level, self.pos, boost);
    }
}

/// `ExoflameBlockEntity.tickFlower` (`Exo:32–67`): every furnace in the box that can smelt, while the flower holds the mana.
fn fuel(
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    if flower.mana <= 2 {
        return false;
    }
    let mut did = false;
    for cell in cells(pos) {
        let Some(furnace) = Furnace::at(&*host, level, cell) else {
            continue;
        };
        if !can_smelt(&*host, level, furnace.recipe_type, &furnace.nbt) || flower.mana < COST {
            continue;
        }
        if FurnaceClock::read(&furnace.nbt).wants_fuel() {
            furnace.refuel(host, level);
            flower.add_mana(-COST);
            did = true;
        }
        if flower.ticks_existed.cast_signed() % 2 == 0 {
            furnace.speed_up(host, level);
        }
        if flower.mana <= 0 {
            break;
        }
    }
    did
}

#[cfg(test)]
mod tests {
    use super::*;

    fn furnace(lit: i32, progress: i32, total: i32) -> Compound {
        compound(vec![
            (KEY_LIT_TIME, Tag::Int(lit)),
            (KEY_COOK_PROGRESS, Tag::Int(progress)),
            (KEY_COOK_TOTAL, Tag::Int(total)),
        ])
    }

    #[test]
    fn the_flower_registers_its_ground_and_floating_ids() {
        assert_eq!(
            variant::ids(FLOWER, false),
            &["botania:exoflame", "botania:floating_exoflame"]
        );
        assert_eq!(ID, variant::ids(FLOWER, false)[0]);
        let named: Vec<_> = BLOCKS
            .blocks()
            .iter()
            .map(|block| (block.id, block.name, block.max_mana))
            .collect();
        assert_eq!(
            named,
            [
                ("botania:exoflame", "Exoflame", 300),
                ("botania:floating_exoflame", "Floating Exoflame", 300)
            ]
        );
    }

    #[test]
    fn a_floating_id_is_the_floating_variant() {
        assert_eq!(
            variant::variant_of("botania:floating_exoflame"),
            Some((FLOWER, Variant::Floating))
        );
        assert_eq!(
            variant::effective_pos([3, 70, -4], Variant::Floating),
            [3, 70, -4]
        );
    }

    #[test]
    fn the_constants_are_the_jar_s() {
        assert_eq!((MAX_MANA, COST, RANGE, RANGE_Y), (300, 300, 5, 2));
        assert_eq!(COLOUR, 6_690_304);
        assert_eq!(BURN_BOOST, 200);
    }

    #[test]
    fn the_box_is_eleven_by_five_by_eleven_around_the_flower() {
        let all: Vec<_> = cells([10, 64, 20]).collect();
        assert_eq!(all.len(), 11 * 5 * 11);
        assert_eq!(all.first(), Some(&[5, 62, 15]));
        assert_eq!(all.last(), Some(&[15, 66, 25]));
        assert!(all.contains(&[10, 64, 20]));
    }

    #[test]
    fn the_box_runs_x_then_y_then_z() {
        let all: Vec<_> = cells([0, 0, 0]).take(2).collect();
        assert_eq!(all, [[-5, -2, -5], [-4, -2, -5]]);
        assert_eq!(cells([0, 0, 0]).nth(11), Some([-5, -1, -5]));
        assert_eq!(cells([0, 0, 0]).nth(55), Some([-5, -2, -4]));
    }

    #[test]
    fn a_furnace_is_refuelled_only_below_two_ticks() {
        assert!(FurnaceClock::read(&furnace(0, 0, 200)).wants_fuel());
        assert!(FurnaceClock::read(&furnace(1, 0, 200)).wants_fuel());
        assert!(!FurnaceClock::read(&furnace(2, 0, 200)).wants_fuel());
        assert!(!FurnaceClock::read(&furnace(1500, 0, 200)).wants_fuel());
    }

    #[test]
    fn a_boost_adds_two_hundred_ticks_and_lights_only_a_cold_furnace() {
        let cold = FurnaceClock::read(&furnace(0, 0, 200));
        assert!(cold.needs_lit_state());
        assert_eq!(cold.boosted_lit_time(), 200);
        let dying = FurnaceClock::read(&furnace(1, 0, 200));
        assert!(!dying.needs_lit_state());
        assert_eq!(dying.boosted_lit_time(), 201);
    }

    #[test]
    fn cooking_advances_one_tick_and_stops_one_short_of_done() {
        assert_eq!(
            FurnaceClock::read(&furnace(9, 10, 200)).boosted_progress(),
            11
        );
        assert_eq!(
            FurnaceClock::read(&furnace(9, 198, 200)).boosted_progress(),
            199
        );
        assert_eq!(
            FurnaceClock::read(&furnace(9, 199, 200)).boosted_progress(),
            199
        );
        assert_eq!(FurnaceClock::read(&furnace(9, 0, 0)).boosted_progress(), -1);
    }

    #[test]
    fn the_clock_reads_the_26_3_keys_and_defaults_to_zero() {
        assert_eq!(
            FurnaceClock::read(&furnace(7, 8, 9)),
            FurnaceClock {
                lit_time: 7,
                cook_progress: 8,
                cook_total: 9
            }
        );
        assert_eq!(
            FurnaceClock::read(&Compound::new()),
            FurnaceClock {
                lit_time: 0,
                cook_progress: 0,
                cook_total: 0
            }
        );
    }

    #[test]
    fn the_three_furnaces_cook_by_their_own_recipe_type() {
        assert_eq!(recipe_type("minecraft:furnace"), Some("minecraft:smelting"));
        assert_eq!(
            recipe_type("minecraft:blast_furnace"),
            Some("minecraft:blasting")
        );
        assert_eq!(recipe_type("minecraft:smoker"), Some("minecraft:smoking"));
        assert_eq!(recipe_type("minecraft:hopper"), None);
        assert_eq!(recipe_type("botania:exoflame"), None);
    }

    #[test]
    fn the_output_slot_needs_room_for_the_result() {
        assert!(output_has_room(None, 64));
        assert!(output_has_room(Some((true, 63)), 64));
        assert!(!output_has_room(Some((true, 64)), 64));
        assert!(!output_has_room(Some((false, 1)), 64));
        assert!(!output_has_room(Some((true, 16)), 16));
        assert!(output_has_room(Some((true, 15)), 16));
    }
}
