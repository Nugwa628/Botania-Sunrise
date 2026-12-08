//! The mana pool (`ManaPoolBlockEntity`): receives bursts, infuses thrown items and toggles `outputting` under the wand.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use mod_api::{
    AnalogOutputEvent, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockHit,
    BlockPart, ClientHost, Compound, DrawContext, GameEventContext, HasAnalogOutputEvent, Host,
    ItemEntityRef, LevelHost, LevelRandomHost, LevelRef, PreRemoveSideEffectsEvent, Registrar,
    RegistrationContext, ServerHost, SoundSource, StatType, Tag, TransactionError,
};

use crate::client::hud::WandHudBlock;
use crate::content::particles::{SPARKLE, SparkleData, math_random};
use crate::content::wand::WandableBlock;
use crate::mana::{ManaBlock, ManaProvider, ManaReceiver, hud};
use crate::module::BotaniaModule;
use crate::recipes::core::{self, InfusionRecipe, Machine};
use crate::recipes::infusion;
use crate::runtime::{POOL_CAPACITY, Pool};
use crate::state::{self, KEY_MANA, compound, key, mana_field, read_bool, read_int};

/// `BotaniaBlocks.MANA_POOL`.
pub const ID: &str = "botania:mana_pool";
const TYPE: &str = "mana_pool";
const NAME: &str = "Mana Pool";

/// Upstream's saved key (`PoolBE:17`).
pub const KEY_OUTPUTTING: &str = "outputting";

/// `ManaPoolBlockEntity$WandHud`'s colour.
const HUD_COLOUR: u32 = 0x00_95FF;

pub static BLOCK: ManaBlock = ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt)));

/// A saved pool: its mana ([`Pool`]) and whether it is outputting (the wand's toggle).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SavedPool {
    pub pool: Pool,
    pub outputting: bool,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedPool {
    SavedPool {
        pool: Pool {
            mana: read_int(nbt, KEY_MANA).clamp(0, POOL_CAPACITY),
        },
        outputting: read_bool(nbt, KEY_OUTPUTTING, false),
    }
}

/// The fields [`read`] reads, which are also what clients get.
#[must_use]
pub fn fields(saved: &SavedPool) -> Vec<(&'static str, Tag)> {
    vec![
        (KEY_MANA, Tag::Int(saved.pool.mana)),
        (KEY_OUTPUTTING, Tag::Byte(i8::from(saved.outputting))),
    ]
}

impl ManaReceiver for SavedPool {
    fn current_mana(&self) -> i32 {
        self.pool.mana
    }

    fn capacity(&self) -> i32 {
        POOL_CAPACITY
    }

    fn receive(&mut self, mana: i32) -> i32 {
        self.pool.receive(mana)
    }

    fn can_receive_from_bursts(&self) -> bool {
        true
    }

    fn readout(&self, pos: [i32; 3], time: i64) -> String {
        format!(
            "{NAME} at {pos:?}: {}/{POOL_CAPACITY} mana, outputting {}, t={time}",
            self.pool.mana, self.outputting
        )
    }
}

impl ManaProvider for SavedPool {
    fn extract(&mut self, max: i32) -> i32 {
        let taken = max.clamp(0, self.pool.mana);
        self.pool.mana -= taken;
        taken
    }
}

/// `Direction.values()` order: down, up, north, south, west, east.
const NEIGHBOURS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

/// The blocks beside `pos` a spreader may pull from, in upstream's order, without its `receiver`.
fn pull_candidates(pos: [i32; 3], receiver: Option<[i32; 3]>) -> impl Iterator<Item = [i32; 3]> {
    NEIGHBOURS
        .into_iter()
        .map(move |offset| state::add(pos, offset))
        .filter(move |at| Some(*at) != receiver)
}

/// `commonTick`'s pull: take up to `room` from the pools beside the spreader at `pos`, skipping `receiver`.
pub fn pull_adjacent(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    receiver: Option<[i32; 3]>,
    room: i32,
) -> i32 {
    let mut pulled = 0;
    for at in pull_candidates(pos, receiver) {
        if pulled >= room {
            break;
        }
        if !BLOCK.is_at(&*host, level, at) {
            continue;
        }
        let Some(nbt) = host
            .block_entity(level, at)
            .and_then(|entity| entity.data(&*host))
        else {
            continue;
        };
        let mut pool = read(&nbt);
        let taken = pool.extract(room - pulled);
        // The caller writes the spreader's side, so count only what left the pool.
        if taken > 0 && state::merge_data(host, level, at, mana_field(pool.pool.mana)) {
            pulled += taken;
        }
    }
    pulled
}

/// `ManaPoolBlockEntity.calculateComparatorLevel` (`ManaPoolBlockEntity:142–146`, read from the jar).
#[must_use]
pub fn comparator_level(mana: i32, capacity: i32) -> i32 {
    let level = (f64::from(mana) / f64::from(capacity) * 15.0) as i32;
    if mana > 0 { level.max(1) } else { level }
}

/// `ManaPoolBlock.hasAnalogOutputSignal` / `getAnalogOutputSignal` (`ManaPoolBlock:201`, `:206–208`).
struct PoolComparatorPart;

#[mod_api::sunrise_part]
impl BlockPart for PoolComparatorPart {
    fn has_analog_output(&self, _: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {
        event.output = true;
    }

    fn analog_output(&self, level: &mut dyn LevelRandomHost, event: &mut AnalogOutputEvent) {
        let pos = event.pos;
        event.output = level
            .block_entity([pos.x, pos.y, pos.z])
            .and_then(|entity| level.block_entity_data(entity))
            .map_or(0, |nbt| {
                comparator_level(read(&nbt).pool.mana, POOL_CAPACITY)
            });
    }
}

/// `BotaniaSounds.manaPoolCraft`.
const CRAFT_SOUND: &str = "botania:mana_pool_craft";
/// `GameEvent.f_223702_`, `BLOCK_ACTIVATE` in the 1.20.1 Mojang mappings, sent by `craftingEffect` (`PoolBE:215`).
const CRAFT_GAME_EVENT: &str = "minecraft:block_activate";
/// `craftingEffect` sets `soundTicks = 6` (`PoolBE:212`) and `serverTick` counts it down by one a tick (`PoolBE:357–358`).
const CRAFT_SOUND_TICKS: i64 = 6;
/// Block event 0 (`PoolBE:221–233`): 25 sparkles on the client.
const CRAFT_SPARKLES: usize = 25;

type QuietTimes = HashMap<(LevelRef, [i32; 3]), i64>;

/// Per pool, the game time from which `craftingEffect` may play its sound again; upstream keeps `soundTicks` unsaved too.
static SOUND_QUIET_UNTIL: LazyLock<Mutex<QuietTimes>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Whether the craft sound plays now, starting its quiet time if so; finished quiet times are dropped.
fn sound_ready<K: Eq + std::hash::Hash>(quiet: &mut HashMap<K, i64>, at: K, now: i64) -> bool {
    quiet.retain(|_, until| *until > now);
    if quiet.contains_key(&at) {
        return false;
    }
    quiet.insert(at, now + CRAFT_SOUND_TICKS);
    true
}

/// One block-event-0 sparkle (`PoolBE:224–229`): random size and colour, `m` 10, at the pool's centre ± 0.2, y + 0.75.
fn craft_sparkle(pos: [i32; 3], mut random: impl FnMut() -> f64) -> ([f64; 3], SparkleData) {
    let (r, g, b) = (random() as f32, random() as f32, random() as f32);
    let size = random() as f32;
    let [x, y, z] = pos.map(f64::from);
    let x = x + 0.5 + random() * 0.4 - 0.2;
    let z = z + 0.5 + random() * 0.4 - 0.2;
    (
        [x, y + 0.75, z],
        SparkleData {
            size,
            r,
            g,
            b,
            m: 10,
        },
    )
}

/// `craftingEffect(true)` (`PoolBE:210–216`): the sound unless still quiet, the game event, and the sparkles sent from the server.
fn crafting_effect(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let centre = pos.map(|c| f64::from(c) + 0.5);
    let now = level.game_time(&*host).unwrap_or(0);
    let ready = sound_ready(
        &mut SOUND_QUIET_UNTIL
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
        (level, pos),
        now,
    );
    if ready {
        level.play_sound(
            host,
            CRAFT_SOUND,
            centre,
            SoundSource::Blocks,
            1.0,
            1.0,
            None,
        );
    }
    level.game_event(host, CRAFT_GAME_EVENT, centre, GameEventContext::default());
    let Some(sparkle) = SPARKLE.get() else {
        return;
    };
    for _ in 0..CRAFT_SPARKLES {
        let (at, data) = craft_sparkle(pos, math_random);
        level.send_particles(host, &sparkle.options(data), None, at, [0.0; 3], 0.0, 0);
    }
}

/// `collideEntityItem` (`PoolBE:168–202`) up to the spawn: pick `item`'s recipe, pay from `pool`, take one item; the caller writes and spawns.
pub fn infuse<'a>(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    pool: &mut Pool,
    item: ItemEntityRef,
    recipes: &'a [InfusionRecipe],
) -> Option<&'a InfusionRecipe> {
    if core::flags(host, item).infusion_spawned {
        return None;
    }
    let stack = item.with_stack(&*host, |stack| stack.project()).flatten()?;
    let below = level.block_state(&*host, state::add(pos, [0, -1, 0]));
    let recipe = infusion::find(&*host, recipes, &stack, below)?;
    if pool.mana < recipe.mana {
        return None;
    }
    // EntityHelper.shrinkItem; the following `setOnGround(false)` (`m_6853_`) has no setter here.
    if !item.set_stack(host, stack.shrink(1)).unwrap_or(false) {
        return None;
    }
    pool.receive(-recipe.mana);
    Some(recipe)
}

/// What a committed infusion leaves to do outside the transaction.
struct Infused<'a> {
    item: ItemEntityRef,
    recipe: &'a InfusionRecipe,
}

/// Why an infusion's transaction rolled back: the pool's view is gone, or the output did not spawn.
struct Refused;

/// One thrown item's infusion: [`infuse`], the pool's mana write (which notifies comparators) and the output, atomically.
fn infuse_one<'a>(
    event: &mut BlockEntityTickEvent<'_>,
    level: LevelRef,
    pos: [i32; 3],
    item: ItemEntityRef,
    recipes: &'a [InfusionRecipe],
) -> Option<Infused<'a>> {
    let mut spawned = None;
    let outcome = event.subject.transaction(|scope, _| {
        let mut pool = scope
            .with_view(|view| read(view.nbt()).pool)
            .ok_or(Refused)?;
        let Some(recipe) = infuse(scope.host(), level, pos, &mut pool, item, recipes) else {
            return Ok::<_, Refused>(None);
        };
        let handle = scope
            .with_view(|mut view| {
                view.set_nbt(key(KEY_MANA), Some(Tag::Int(pool.mana)));
                view.handle()
            })
            .ok_or(Refused)?;
        let _ = handle.set_changed(scope.host());
        let output = core::spawn_output(
            scope.host(),
            level,
            pos,
            recipe.output.clone(),
            Machine::Infusion,
        )
        .ok_or(Refused)?;
        spawned = Some(output);
        Ok(Some(Infused { item, recipe }))
    });
    match outcome {
        Ok(done) => done,
        Err(TransactionError::CommitRefused) => {
            // A spawn is outside the item journal, so a refused commit must take the output back itself.
            if let Some(output) = spawned {
                output.entity().discard(event.subject.host());
            }
            None
        }
        Err(_) => None,
    }
}

/// `ItemStack.onCraftedBy` for the thrower (`PoolBE:197`): the vanilla crafted-item statistic.
fn count_crafted(host: &mut dyn ServerHost, item: ItemEntityRef, recipe: &InfusionRecipe) {
    let player = item
        .owner(&*host)
        .and_then(|owner| host.living(owner))
        .and_then(|living| living.player(&*host));
    let id = recipe.output.item().id(&*host).map(str::to_owned);
    if let (Some(player), Some(id)) = (player, id) {
        let count = i32::try_from(recipe.output.count()).unwrap_or(i32::MAX);
        player.award_stat(host, StatType::Crafted, &id, count);
    }
}

/// `serverTick`'s dispatch (`PoolBE:361–363`): every 10 game ticks, and only when the mana changed since the last send.
const SYNC_PERIOD: i64 = 10;

type SentMana = HashMap<(LevelRef, [i32; 3]), i32>;

/// Per pool, the mana its last periodic sync carried; unsaved, as upstream's `sendPacket` flag.
static SENT_MANA: LazyLock<Mutex<SentMana>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Whether the pool at `at` syncs now, recording `mana` as sent if so.
fn sync_due<K: Eq + std::hash::Hash>(
    sent: &mut HashMap<K, i32>,
    at: K,
    mana: i32,
    now: i64,
) -> bool {
    if now % SYNC_PERIOD != 0 || sent.get(&at) == Some(&mana) {
        return false;
    }
    sent.insert(at, mana);
    true
}

/// The pool's tick: the periodic sync, then infusion over its cell, not upstream's `entityInside` (`PoolBlock:184–185`): that callback's view cannot spawn, flag or write mana (s3.md §4.1, route a).
struct PoolPart;

#[mod_api::sunrise_part]
impl BlockPart for PoolPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for PoolPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, mana, handle)) = event.subject.with_view(|view| {
            let mana = read(view.nbt()).pool.mana;
            (view.level(), view.position(), mana, view.handle())
        }) else {
            return;
        };
        let now = level.game_time(&*event.subject.host()).unwrap_or(0);
        let due = sync_due(
            &mut SENT_MANA.lock().unwrap_or_else(PoisonError::into_inner),
            (level, pos),
            mana,
            now,
        );
        if due {
            let _ = handle.sync(event.subject.host());
        }
        let recipes = core::infusion();
        if recipes.is_empty() {
            return;
        }
        let [x, y, z] = pos.map(f64::from);
        let items = core::thrown_items(
            &*event.subject.host(),
            level,
            [x, y, z],
            [x + 1.0, y + 1.0, z + 1.0],
        );
        for item in items {
            let Some(done) = infuse_one(event, level, pos, item, &recipes) else {
                continue;
            };
            let host = event.subject.host();
            core::award(host, done.item, &done.recipe.id);
            count_crafted(host, done.item, done.recipe);
            crafting_effect(host, level, pos);
        }
    }

    /// `writePacketNBT`: the mana and `outputting`, for the wand HUD.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(compound(fields(&read(event.entity.nbt()))))
    }

    /// A pool placed here later syncs afresh.
    fn pre_remove_side_effects(
        &self,
        level: &mut dyn LevelRandomHost,
        event: &mut PreRemoveSideEffectsEvent<'_>,
    ) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let dimension = level.dimension();
        SENT_MANA
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(at_level, at), _| {
                *at != pos || dimension.is_some_and(|d| at_level.dimension() != d)
            });
    }
}

pub struct PoolModule;

impl BotaniaModule for PoolModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn wandable(&self) -> Option<&'static dyn WandableBlock> {
        Some(&PoolWand)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&PoolWand)
    }

    /// A block entity of its own type that saves its mana, syncs and ticks infusion; the block answers comparators.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let ty = r.block_entity_type(TYPE).blocks(&[ID]).build();
        let _ = r.block_entity_part(&ty, PoolPart);
        let key = r.block_key(ID);
        r.block_part(key, PoolComparatorPart);
    }
}

/// The pool's wand side: `Wandable` and `ManaPoolBlockEntity$WandHud`.
struct PoolWand;

impl WandableBlock for PoolWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCK.is_at(host, level, pos)
    }

    /// `onUsedByWand` (`PoolBE:513–517`): no player or sneaking toggles `outputting` and syncs; always true.
    fn on_used_by_wand(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        player: Option<u128>,
        sneaking: bool,
        _: BlockHit,
    ) -> bool {
        if player.is_some() && !sneaking {
            return true;
        }
        let Some(entity) = host.block_entity(level, pos) else {
            return true;
        };
        let Some(nbt) = entity.data(&*host) else {
            return true;
        };
        let outputting = !read(&nbt).outputting;
        let toggle = compound(vec![(KEY_OUTPUTTING, Tag::Byte(i8::from(outputting)))]);
        if state::merge_data(host, level, pos, toggle) {
            let _ = entity.sync(host);
        }
        true
    }
}

impl WandHudBlock for PoolWand {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCK.is_at(host, level, pos)
    }

    /// `ManaPoolBlockEntity$WandHud.renderHUD` (`PoolBE:529–556`): box, simple HUD, the `outputting` arrow and the pool's icon; the mana tablet is slice 7.
    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        if data.get(&key(KEY_MANA)).is_none() {
            return;
        }
        let saved = read(data);
        let name = hud::block_name(ID);
        let [cx, cy] = hud::centre(draw);
        let width = 102.max(hud::width(draw, &name)) + 4;
        hud::hud_box(draw, [cx - width / 2, cy + 8, cx + width / 2, cy + 48]);
        hud::simple_mana_hud(draw, HUD_COLOUR, saved.pool.mana, POOL_CAPACITY, &name);
        let u = if saved.outputting { 22 } else { 0 };
        hud::blit(draw, [cx - 11, cy + 30], [u, 38], [22, 15], 0xFFFF_FFFF);
        if let Some(item) = level
            .block(host, pos)
            .and_then(|block| host.block_item(block))
        {
            draw.item(item, [(cx + 15) as f32, (cy + 30) as f32], 16.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparator_reads_empty_any_half_and_full() {
        assert_eq!(comparator_level(0, POOL_CAPACITY), 0);
        assert_eq!(comparator_level(1, POOL_CAPACITY), 1);
        assert_eq!(comparator_level(POOL_CAPACITY / 2, POOL_CAPACITY), 7);
        assert_eq!(comparator_level(POOL_CAPACITY - 1, POOL_CAPACITY), 14);
        assert_eq!(comparator_level(POOL_CAPACITY, POOL_CAPACITY), 15);
    }

    #[test]
    fn pull_visits_down_up_north_south_west_east() {
        let order: Vec<_> = pull_candidates([0, 64, 0], None).collect();
        assert_eq!(
            order,
            [
                [0, 63, 0],
                [0, 65, 0],
                [0, 64, -1],
                [0, 64, 1],
                [-1, 64, 0],
                [1, 64, 0]
            ]
        );
    }

    #[test]
    fn pull_skips_the_receiver() {
        let order: Vec<_> = pull_candidates([0, 64, 0], Some([0, 64, 1])).collect();
        assert_eq!(order.len(), 5);
        assert!(!order.contains(&[0, 64, 1]));
    }

    #[test]
    fn craft_sound_is_quiet_for_six_ticks() {
        let (here, there) = ([0, 64, 0], [5, 64, 0]);
        let mut quiet = HashMap::new();
        assert!(sound_ready(&mut quiet, here, 100));
        assert!(sound_ready(&mut quiet, there, 101));
        for now in 101..106 {
            assert!(!sound_ready(&mut quiet, here, now), "{now}");
        }
        assert!(sound_ready(&mut quiet, here, 106));
        assert!(!sound_ready(&mut quiet, there, 106));
        assert!(sound_ready(&mut quiet, there, 107));
    }

    #[test]
    fn craft_sparkles_stay_over_the_pool() {
        let mut draws = [0.25, 0.5, 0.75, 0.9, 0.0, 1.0].into_iter();
        let (at, data) = craft_sparkle([10, 64, -3], || draws.next().unwrap());
        let expected = [10.3, 64.75, -2.3];
        assert!(
            at.iter().zip(expected).all(|(a, e)| (a - e).abs() < 1e-9),
            "{at:?}"
        );
        assert_eq!(
            data,
            SparkleData {
                size: 0.9,
                r: 0.25,
                g: 0.5,
                b: 0.75,
                m: 10
            }
        );
    }

    #[test]
    fn extract_clamps_to_room_and_to_the_pool() {
        let mut pool = SavedPool {
            pool: Pool { mana: 300 },
            outputting: false,
        };
        assert_eq!(pool.extract(200), 200);
        assert_eq!(pool.pool.mana, 100);
        assert_eq!(pool.extract(200), 100);
        assert_eq!(pool.pool.mana, 0);
        assert_eq!(pool.extract(-5), 0);
    }

    #[test]
    fn outputting_round_trips_and_defaults_off() {
        assert!(!read(&mana_field(5)).outputting);
        for outputting in [false, true] {
            let saved = SavedPool {
                pool: Pool { mana: 4242 },
                outputting,
            };
            assert_eq!(read(&compound(fields(&saved))), saved);
        }
    }

    #[test]
    fn the_readout_shows_outputting() {
        let saved = SavedPool {
            pool: Pool { mana: 320 },
            outputting: true,
        };
        assert_eq!(
            saved.readout([1, 64, -3], 7),
            "Mana Pool at [1, 64, -3]: 320/1000000 mana, outputting true, t=7"
        );
    }

    #[test]
    fn a_pool_syncs_every_ten_ticks_and_only_after_a_change() {
        let mut sent = HashMap::new();
        assert!(!sync_due(&mut sent, 0, 5, 9));
        assert!(sync_due(&mut sent, 0, 5, 10));
        assert!(!sync_due(&mut sent, 0, 5, 20));
        assert!(!sync_due(&mut sent, 0, 6, 25));
        assert!(sync_due(&mut sent, 0, 6, 30));
        assert!(sync_due(&mut sent, 1, 6, 30));
    }
}
