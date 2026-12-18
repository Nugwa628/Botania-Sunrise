//! The Terrestrial Agglomeration Plate (`TerrestrialAgglomerationPlateBlockEntity`): loose items on a platform, fed by sparks (s6.md §6; lane s6-plate).
use std::f64::consts::PI;
use std::sync::OnceLock;

use mod_api::{
    AnalogOutputEvent, BlockClick, BlockEntityPart, BlockEntityTickEvent,
    BlockEntityUpdateTagEvent, BlockPart, Compound, HasAnalogOutputEvent, Host, HostSide,
    InteractionResult, IsPathfindableEvent, ItemEntityRef, ItemStack, LevelHost, LevelRandomHost,
    LevelRef, PlayerRef, Registrar, RegistrationContext, ServerHost, SoundSource, StatType, Tag,
    TagKey, UseItemOnEvent,
};

use crate::content::particles::{WISP, WispData, math_random};
use crate::content::spark::{self, SparkAttachable};
use crate::mana::{ManaBlock, ManaReceiver};
use crate::module::BotaniaModule;
use crate::recipes::core::{self, TerraPlateRecipe};
use crate::state::{KEY_MANA, compound, key, read_bool, read_int};

/// `BotaniaBlocks.terraPlate`, the block, its item and its block entity type.
pub const ID: &str = "botania:terra_plate";
const TYPE: &str = "terra_plate";
const NAME: &str = "Terrestrial Agglomeration Plate";
const CRAFT_SOUND: &str = "botania:terrasteel_craft";
const BASE_TAG: &str = "botania:terra_plate_base";
const LAPIS_TAG: &str = "c:storage_blocks/lapis";

/// The port saves what the last tick saw, which bursts, sparks, comparators and clients read without the items.
pub const KEY_MANA_TO_GET: &str = "manaToGet";
pub const KEY_RECIPE: &str = "recipe";
pub const KEY_PLATFORM: &str = "platform";

/// `receiveMana(-1000)` on every tick the plate cannot craft.
const DECAY: i32 = 1000;
/// `flattenStacks` gives up past this many items.
const MAX_ITEMS: usize = 64;
/// The pickup delay of an input dropped by hand.
const DROP_DELAY: i32 = 40;

static BASE: OnceLock<TagKey> = OnceLock::new();
static LAPIS: OnceLock<TagKey> = OnceLock::new();

pub static BLOCK: ManaBlock = ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt)));

/// The plate's saved data: upstream's `mana`, and the recipe and platform of the last tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedPlate {
    pub mana: i32,
    /// The cost of the recipe the items match; 0 while none does.
    pub mana_to_get: i32,
    pub recipe: Option<String>,
    pub platform: bool,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedPlate {
    let recipe = match nbt.get(&key(KEY_RECIPE)) {
        Some(Tag::String(id)) => Some(id.to_string_lossy()).filter(|id| !id.is_empty()),
        _ => None,
    };
    SavedPlate {
        mana: read_int(nbt, KEY_MANA).max(0),
        mana_to_get: read_int(nbt, KEY_MANA_TO_GET).max(0),
        recipe,
        platform: read_bool(nbt, KEY_PLATFORM, false),
    }
}

impl SavedPlate {
    /// Every saved field, which is also what clients get for the renderer.
    #[must_use]
    pub fn fields(&self) -> Vec<(&'static str, Tag)> {
        let recipe = self.recipe.as_deref().unwrap_or("");
        vec![
            (KEY_MANA, Tag::Int(self.mana)),
            (KEY_MANA_TO_GET, Tag::Int(self.mana_to_get)),
            (KEY_RECIPE, Tag::String(recipe.into())),
            (KEY_PLATFORM, Tag::Byte(i8::from(self.platform))),
        ]
    }

    /// `isActive`: the items match a recipe, whatever the platform.
    #[must_use]
    pub fn active(&self) -> bool {
        self.mana_to_get > 0
    }

    /// `getAvailableSpaceForMana`.
    #[must_use]
    pub fn space(&self) -> i32 {
        (self.mana_to_get - self.mana).max(0)
    }

    /// `getCompletion`: 0 without a recipe.
    #[must_use]
    pub fn completion(&self) -> f32 {
        if self.active() {
            self.mana as f32 / self.mana_to_get as f32
        } else {
            0.0
        }
    }

    /// `getComparatorLevel`: the completion in fifteenths, at least 1 while any mana is held.
    #[must_use]
    pub fn comparator(&self) -> i32 {
        let level = (f64::from(self.completion()) * 15.0) as i32;
        if self.mana > 0 { level.max(1) } else { level }
    }

    /// `serverTick`'s mana rule for the matched recipe's id and cost: no recipe or no platform drains the plate.
    #[must_use]
    pub fn observed(&self, recipe: Option<(&str, i32)>, platform: bool) -> Self {
        let mut next = Self {
            mana: self.mana,
            mana_to_get: recipe.map_or(0, |(_, mana)| mana),
            recipe: recipe.map(|(id, _)| id.to_owned()),
            platform,
        };
        if recipe.is_none() || !platform {
            next.receive(-DECAY);
        }
        next
    }

    /// The plate a craft leaves: empty, and idle until new items are seen.
    #[must_use]
    pub fn crafted(&self) -> Self {
        Self {
            platform: self.platform,
            ..Self::default()
        }
    }
}

impl ManaReceiver for SavedPlate {
    fn current_mana(&self) -> i32 {
        self.mana
    }

    fn capacity(&self) -> i32 {
        self.mana_to_get
    }

    /// Gains stop at the recipe's cost; draining works with no recipe, so an abandoned plate empties.
    fn receive(&mut self, mana: i32) -> i32 {
        let before = self.mana;
        let ceiling = self.mana_to_get.max(before);
        self.mana = before.saturating_add(mana).clamp(0, ceiling);
        self.mana - before
    }

    fn can_receive_from_bursts(&self) -> bool {
        self.active()
    }

    /// s6.md §9.1 item 6.
    fn readout(&self, pos: [i32; 3], time: i64) -> String {
        format!(
            "{NAME} at {pos:?}: {}/{} mana, platform {}, recipe {}, comparator {}, t={time}",
            self.mana,
            self.mana_to_get,
            self.platform,
            self.recipe.as_deref().unwrap_or("none"),
            self.comparator()
        )
    }
}

/// What a platform position needs: the `terra_plate_base` tag or a block of lapis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformCell {
    Base,
    Lapis,
}

/// `MULTIBLOCK` one below `pos`: `RLR / L0L / RLR`, with R and 0 the base.
pub fn platform_holds(pos: [i32; 3], holds: impl Fn([i32; 3], PlatformCell) -> bool) -> bool {
    let [x, y, z] = pos;
    (-1..=1).all(|dx| {
        (-1..=1).all(|dz| {
            let cell = if (dx + dz) % 2 == 0 {
                PlatformCell::Base
            } else {
                PlatformCell::Lapis
            };
            holds([x + dx, y - 1, z + dz], cell)
        })
    })
}

fn platform_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    platform_holds(pos, |at, cell| {
        let tag = match cell {
            PlatformCell::Base => BASE.get(),
            PlatformCell::Lapis => LAPIS.get(),
        };
        tag.is_some_and(|tag| {
            level
                .block_state(host, at)
                .is_some_and(|state| state.is_in_tag(host.tags(), tag.typed()) == Some(true))
        })
    })
}

/// `flattenStacks`: one entry per item lying on the plate, and nothing at all past 64.
pub fn flatten<T: Clone>(stacks: impl IntoIterator<Item = (T, u32)>) -> Vec<T> {
    let mut singles = Vec::new();
    for (item, count) in stacks {
        let count = count as usize;
        if count > MAX_ITEMS - singles.len() {
            return Vec::new();
        }
        singles.extend(std::iter::repeat_n(item, count));
    }
    singles
}

/// The item entities in the plate's own cell, and their stacks flattened to single items.
fn items_on(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
) -> (Vec<ItemEntityRef>, Vec<ItemStack>) {
    let min = pos.map(f64::from);
    let items = core::thrown_items(host, level, min, min.map(|c| c + 1.0));
    let singles = flatten(items.iter().filter_map(|item| {
        let mut one = item.with_stack(host, |stack| stack.project()).flatten()?;
        let count = one.count();
        one.set_count(1).ok()?;
        Some((one, count))
    }));
    (items, singles)
}

/// One wisp of the charging effect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChargeWisp {
    pub data: WispData,
    pub at: [f64; 3],
    pub motion: [f64; 3],
}

/// `EffectType.TERRA_PLATE`: three wisps spiralling in as the plate fills, and a burst when it is full.
pub fn charge_wisps(
    pos: [i32; 3],
    completion: f32,
    mut random: impl FnMut() -> f64,
) -> Vec<ChargeWisp> {
    const SPIRALS: usize = 3;
    const STEP: f64 = 120.0;
    let [x, y, z] = pos.map(f64::from);
    let ticks = (100.0 * f64::from(completion)) as i32;
    let mut degrees = f64::from(ticks * 5) - STEP;
    let radius = (f64::from(ticks - 100) / 10.0).sin() * 2.0;
    let rise = (degrees * PI / 180.0 * 0.55).sin();
    let progress = ticks as f32 / 100.0;
    let wisp = |size, max_age_mul, at, motion| ChargeWisp {
        data: WispData {
            max_age_mul,
            ..WispData::new(size, 0.0, progress, 1.0 - progress)
        },
        at,
        motion,
    };
    let mut wisps = Vec::new();
    for _ in 0..SPIRALS {
        let angle = degrees * PI / 180.0;
        let at = [
            x + angle.sin() * radius + 0.5,
            y + 0.25 + radius.abs() * 0.7,
            z + angle.cos() * radius + 0.5,
        ];
        degrees += STEP;
        let fall = [0.0, f64::from((-rise * 0.05) as f32), 0.0];
        wisps.push(wisp(0.85, 0.25, at, fall));
        let size = random() as f32 * 0.1 + 0.1;
        let drift = std::array::from_fn(|_| f64::from((random() - 0.5) as f32 * 0.05));
        wisps.push(wisp(size, 0.9, at, drift));
        if ticks == 100 {
            for _ in 0..15 {
                let size = random() as f32 * 0.15 + 0.15;
                let burst = std::array::from_fn(|_| f64::from((random() - 0.5) as f32 * 0.125));
                wisps.push(wisp(size, 1.0, [x + 0.5, y + 0.5, z + 0.5], burst));
            }
        }
    }
    wisps
}

fn send_charge_wisps(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], completion: f32) {
    let Some(particle) = WISP.get() else {
        return;
    };
    for wisp in charge_wisps(pos, completion, math_random) {
        // A zero count sends one particle moving along `spread` times `speed`.
        level.send_particles(
            host,
            &particle.options(wisp.data),
            None,
            wisp.at,
            wisp.motion,
            1.0,
            0,
        );
    }
}

/// `getCraftingPlayer`: the thrower of the youngest item a player threw.
fn crafter(host: &dyn ServerHost, items: &[ItemEntityRef]) -> Option<PlayerRef> {
    items
        .iter()
        .filter_map(|item| {
            let player = item
                .owner(host)
                .and_then(|owner| host.living(owner))
                .and_then(|living| living.player(host))?;
            Some((item.age(host)?, player))
        })
        .min_by_key(|(age, _)| *age)
        .map(|(_, player)| player)
}

/// The result at `y + 0.2` with no motion, every input consumed, the sound and the thrower's credit.
fn craft(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    recipe: &TerraPlateRecipe,
    items: &[ItemEntityRef],
) -> bool {
    let player = crafter(&*host, items);
    let [x, y, z] = pos.map(f64::from);
    let at = [x + 0.5, y + 0.2, z + 0.5];
    let output = recipe.output.clone();
    let spawned = level.spawn_item_with_motion(host, at[0], at[1], at[2], output, [0.0; 3], 0);
    if !matches!(spawned, Ok(Some(_))) {
        return false;
    }
    for item in items {
        let _ = item.set_stack(host, None);
    }
    level.play_sound(host, CRAFT_SOUND, at, SoundSource::Blocks, 1.0, 1.0, None);
    if let Some(player) = player {
        let _ = player.award_recipes(host, &[recipe.id.as_str()]);
        if let Some(id) = recipe.output.item().id(&*host).map(str::to_owned) {
            let count = i32::try_from(recipe.output.count()).unwrap_or(i32::MAX);
            player.award_stat(host, StatType::Crafted, &id, count);
        }
    }
    true
}

/// Write a tick's changes, telling comparators and clients.
fn store(event: &mut BlockEntityTickEvent<'_>, before: &SavedPlate, after: &SavedPlate) {
    if before == after {
        return;
    }
    let Some(handle) = event.subject.with_view(|mut view| {
        for (name, tag) in after.fields() {
            view.set_nbt(key(name), Some(tag));
        }
        view.handle()
    }) else {
        return;
    };
    let host = event.subject.host();
    let _ = handle.set_changed(host);
    let _ = handle.sync(host);
}

fn plate_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<SavedPlate> {
    if !BLOCK.is_at(host, level, pos) {
        return None;
    }
    let nbt = host.block_entity(level, pos)?.data(host)?;
    Some(read(&nbt))
}

struct PlatePart;

#[mod_api::sunrise_part]
impl BlockPart for PlatePart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for PlatePart {
    /// `serverTick`.
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, before)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), read(view.nbt())))
        else {
            return;
        };
        let host = event.subject.host();
        let (items, singles) = items_on(&*host, level, pos);
        let recipes = core::terra_plate();
        let recipe = recipes
            .iter()
            .find(|recipe| recipe.matches(&*host, &singles));
        let platform = platform_at(&*host, level, pos);
        let plate = before.observed(
            recipe.map(|recipe| (recipe.id.as_str(), recipe.mana)),
            platform,
        );
        // Stored first: a spark asked to feed the plate reads this tick's recipe.
        store(event, &before, &plate);
        let Some(recipe) = recipe.filter(|_| platform) else {
            return;
        };
        let host = event.subject.host();
        if let Some(own) = spark::attached_spark(&*host, level, pos) {
            spark::register_with_pool_sparks(host, level, own);
        }
        if plate.mana > 0 {
            send_charge_wisps(host, level, pos, plate.completion());
        }
        if plate.mana >= recipe.mana && craft(host, level, pos, recipe, &items) {
            store(event, &plate, &plate.crafted());
        }
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(compound(read(event.entity.nbt()).fields()))
    }
}

/// `PlateBlock.use`: one of a held recipe input goes onto the plate.
fn drop_input(host: &mut dyn ServerHost, click: &BlockClick<'_>, held: &ItemStack) {
    let Some(player) = host.player(click.player) else {
        return;
    };
    let Some(level) = player.level(&*host) else {
        return;
    };
    let mut one = held.clone();
    if one.set_count(1).is_err() {
        return;
    }
    let [x, y, z] = click.pos.map(|c| f64::from(c) + 0.5);
    let spawned = level.spawn_item_with_motion(host, x, y, z, one, [0.0; 3], DROP_DELAY);
    if !matches!(spawned, Ok(Some(_))) {
        return;
    }
    // Upstream splits the held stack in creative too.
    if let Some(living) = player.body(&*host).and_then(|b| host.living(b.entity())) {
        let _ = living.set_hand_item(host, click.hand, held.clone().shrink(1));
    }
}

struct PlateBlockPart;

#[mod_api::sunrise_part]
impl BlockPart for PlateBlockPart {
    fn has_analog_output(&self, _: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {
        event.output = true;
    }

    fn analog_output(&self, level: &mut dyn LevelRandomHost, event: &mut AnalogOutputEvent) {
        let pos = event.pos;
        event.output = level
            .block_entity([pos.x, pos.y, pos.z])
            .and_then(|entity| level.block_entity_data(entity))
            .map_or(0, |nbt| read(&nbt).comparator());
    }

    fn use_item_on(
        &self,
        host: HostSide,
        event: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        let held = event.click.stack?;
        let recipes = core::terra_plate();
        let used = |host: &dyn Host| recipes.iter().any(|recipe| recipe.uses(host, held));
        match host {
            HostSide::Server(host) => {
                if !used(&*host) {
                    return None;
                }
                drop_input(host, event.click, held);
            }
            HostSide::Client(host) => {
                if !used(&*host) {
                    return None;
                }
            }
        }
        Some(InteractionResult::Success)
    }

    fn is_pathfindable(&self, _: &dyn Host, event: &mut IsPathfindableEvent) {
        event.pathfindable = false;
    }
}

struct PlateSpark;

impl SparkAttachable for PlateSpark {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCK.is_at(host, level, pos)
    }

    fn incoming_done(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        !plate_at(host, level, pos).is_some_and(|plate| plate.active())
    }

    fn available_space(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> i32 {
        plate_at(host, level, pos).map_or(0, |plate| plate.space())
    }
}

pub struct TerraPlateModule;

impl BotaniaModule for TerraPlateModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn spark_attachable(&self) -> Option<&'static dyn SparkAttachable> {
        Some(&PlateSpark)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let _ = BASE.set(r.tag_key(BASE_TAG));
        let _ = LAPIS.set(r.tag_key(LAPIS_TAG));
        let ty = r.block_entity_type(TYPE).blocks(&[ID]).build();
        let _ = r.block_entity_part(&ty, PlatePart);
        let block = r.block_key(ID);
        r.block_part(block, PlateBlockPart);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::mana::takes_burst;

    const RECIPE: &str = "botania:terra_plate/terrasteel_ingot";
    const COST: i32 = 500_000;

    fn plate(mana: i32) -> SavedPlate {
        SavedPlate {
            mana,
            mana_to_get: COST,
            recipe: Some(RECIPE.to_owned()),
            platform: true,
        }
    }

    fn platform() -> HashMap<[i32; 3], PlatformCell> {
        use PlatformCell::{Base, Lapis};
        let rows = [
            [Base, Lapis, Base],
            [Lapis, Base, Lapis],
            [Base, Lapis, Base],
        ];
        let mut blocks = HashMap::new();
        for (x, row) in rows.into_iter().enumerate() {
            for (z, cell) in row.into_iter().enumerate() {
                blocks.insert([x as i32 + 9, 63, z as i32 - 6], cell);
            }
        }
        blocks
    }

    fn holds(blocks: &HashMap<[i32; 3], PlatformCell>) -> bool {
        platform_holds([10, 64, -5], |at, cell| blocks.get(&at) == Some(&cell))
    }

    #[test]
    fn the_platform_is_a_checkerboard_of_base_and_lapis_below_the_plate() {
        assert!(holds(&platform()));
    }

    #[test]
    fn every_platform_position_is_needed_with_its_own_block() {
        let whole = platform();
        assert_eq!(whole.len(), 9);
        for (&at, &cell) in &whole {
            let mut missing = whole.clone();
            missing.remove(&at);
            assert!(!holds(&missing), "without {at:?}");
            let mut swapped = whole.clone();
            let other = match cell {
                PlatformCell::Base => PlatformCell::Lapis,
                PlatformCell::Lapis => PlatformCell::Base,
            };
            swapped.insert(at, other);
            assert!(!holds(&swapped), "{other:?} at {at:?}");
        }
    }

    #[test]
    fn stacks_flatten_to_single_items_up_to_sixty_four() {
        assert_eq!(flatten([("a", 2), ("b", 1)]), ["a", "a", "b"]);
        assert_eq!(flatten([("a", 63), ("b", 1)]).len(), 64);
        assert!(flatten([("a", 64), ("b", 1)]).is_empty());
        assert!(flatten([("a", 65)]).is_empty());
        assert!(flatten::<&str>([]).is_empty());
    }

    #[test]
    fn scenario_a_a_spark_fills_the_plate_in_five_hundred_ticks() {
        let mut state = SavedPlate::default().observed(Some((RECIPE, COST)), true);
        let mut ticks = 0;
        while state.mana < state.mana_to_get {
            assert_eq!(state.receive(state.space().min(1000)), 1000);
            state = state.observed(Some((RECIPE, COST)), true);
            ticks += 1;
        }
        assert_eq!(ticks, 500);
        assert_eq!(state.mana, COST);
        assert_eq!(state.space(), 0);
        assert!(state.is_full());
    }

    #[test]
    fn gains_stop_at_the_cost() {
        let mut state = plate(COST - 10);
        assert_eq!(state.receive(160), 10);
        assert_eq!(state.receive(160), 0);
        assert_eq!(state.receive(i32::MAX), 0);
        assert!(!takes_burst(&state));
    }

    #[test]
    fn an_idle_plate_is_full_and_takes_no_burst_or_spark() {
        let mut idle = SavedPlate::default();
        assert!(!idle.active());
        assert!(idle.is_full());
        assert!(!idle.can_receive_from_bursts());
        assert_eq!(idle.space(), 0);
        assert_eq!(idle.receive(1000), 0);
        assert!(takes_burst(&plate(0)));
    }

    #[test]
    fn scenario_r_a_removed_input_drains_a_thousand_a_tick_to_nothing() {
        let mut state = plate(2_500).observed(None, true);
        assert_eq!(state.mana, 1_500);
        assert!(!state.active());
        state = state.observed(None, true);
        assert_eq!(state.mana, 500);
        state = state.observed(None, true);
        assert_eq!(state.mana, 0);
        assert_eq!(state.observed(None, true).mana, 0);
    }

    #[test]
    fn a_broken_platform_drains_though_the_items_still_match() {
        let state = plate(3_000).observed(Some((RECIPE, COST)), false);
        assert_eq!(state.mana, 2_000);
        assert!(state.active());
        assert!(state.can_receive_from_bursts());
        assert_eq!(state.recipe.as_deref(), Some(RECIPE));
    }

    #[test]
    fn a_craft_leaves_an_empty_idle_plate() {
        let after = plate(COST).crafted();
        assert_eq!(
            after,
            SavedPlate {
                platform: true,
                ..SavedPlate::default()
            }
        );
        assert_eq!(after.space(), 0);
    }

    #[test]
    fn the_comparator_reads_fifteenths_and_at_least_one_with_mana() {
        assert_eq!(plate(0).comparator(), 0);
        assert_eq!(plate(1).comparator(), 1);
        assert_eq!(plate(33_333).comparator(), 1);
        assert_eq!(plate(66_667).comparator(), 2);
        assert_eq!(plate(250_000).comparator(), 7);
        assert_eq!(plate(COST - 1).comparator(), 14);
        assert_eq!(plate(COST).comparator(), 15);
        assert_eq!(plate(250_000).observed(None, true).comparator(), 1);
        assert_eq!(SavedPlate::default().comparator(), 0);
    }

    #[test]
    fn the_saved_fields_round_trip_and_an_empty_compound_is_idle() {
        for state in [plate(1234), plate(0).crafted(), SavedPlate::default()] {
            assert_eq!(read(&compound(state.fields())), state);
        }
        assert_eq!(read(&Compound::new()), SavedPlate::default());
        let nbt = compound(plate(7).fields());
        assert_eq!(nbt.get(&key("mana")), Some(&Tag::Int(7)));
    }

    #[test]
    fn a_merged_mana_write_keeps_the_recipe() {
        let mut nbt = compound(plate(0).fields());
        nbt.insert(key(KEY_MANA), Tag::Int(160));
        assert_eq!(BLOCK.load(&nbt).current_mana(), 160);
        assert_eq!(BLOCK.load(&nbt).capacity(), COST);
    }

    #[test]
    fn the_readout_has_the_harness_format() {
        assert_eq!(
            plate(250_000).readout([1, 64, -3], 90),
            "Terrestrial Agglomeration Plate at [1, 64, -3]: 250000/500000 mana, platform true, recipe botania:terra_plate/terrasteel_ingot, comparator 7, t=90"
        );
        assert_eq!(
            BLOCK.load(&Compound::new()).readout([0, 64, 0], 7),
            "Terrestrial Agglomeration Plate at [0, 64, 0]: 0/0 mana, platform false, recipe none, comparator 0, t=7"
        );
    }

    #[test]
    fn three_wisps_circle_while_charging_and_burst_when_full() {
        let half = charge_wisps([0, 64, 0], 0.5, || 0.5);
        assert_eq!(half.len(), 6);
        assert_eq!((half[0].data.g, half[0].data.b), (0.5, 0.5));
        assert_eq!(half[0].data.size, 0.85);
        assert_eq!(half[1].motion, [0.0; 3]);
        let full = charge_wisps([0, 64, 0], 1.0, || 0.5);
        assert_eq!(full.len(), 6 + 45);
        assert_eq!((full[0].data.g, full[0].data.b), (1.0, 0.0));
        assert_eq!(full[0].at, [0.5, 64.25, 0.5]);
        assert_eq!(full[2].at, [0.5, 64.5, 0.5]);
        let lives: Vec<f32> = full[..3].iter().map(|w| w.data.max_age_mul).collect();
        assert_eq!(lives, [0.25, 0.9, 1.0]);
    }

    #[test]
    fn the_plate_takes_sparks_and_is_not_a_pool() {
        let attachable = TerraPlateModule.spark_attachable().expect("attachable");
        assert!(!attachable.is_pool());
        assert_eq!(
            TerraPlateModule.mana_block().map(|block| block.id),
            Some(ID)
        );
    }
}
