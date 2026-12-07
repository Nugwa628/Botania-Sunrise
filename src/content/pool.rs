//! The mana pool (`ManaPoolBlockEntity`): receives bursts, infuses thrown items and answers a click.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use mod_api::{
    AnalogOutputEvent, BlockEntityPart, BlockEntityTickEvent, BlockPart, Compound, Flow,
    GameEventContext, Hand, HasAnalogOutputEvent, HostSide, InteractionResult, ItemEntityRef,
    LegacyRandomSource, LevelHost, LevelRandomHost, LevelRef, RandomSource, Registrar,
    RegistrationContext, RightClickBlockEvent, ServerHost, SoundSource, StatType, Tag, Text,
    TransactionError,
};

use crate::client::fx::{SPARKLE, SparkleData};
use crate::mana::{ManaBlock, ManaProvider, ManaReceiver};
use crate::module::BotaniaModule;
use crate::recipes::core::{self, InfusionRecipe, Machine};
use crate::recipes::infusion;
use crate::runtime::{POOL_CAPACITY, Pool};
use crate::state::{self, KEY_MANA, key, mana_field, read_int};

/// `BotaniaBlocks.MANA_POOL`.
pub const ID: &str = "botania:mana_pool";
const TYPE: &str = "mana_pool";
const NAME: &str = "Mana Pool";

pub static BLOCK: ManaBlock = ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt)));

#[must_use]
pub fn read(nbt: &Compound) -> Pool {
    Pool {
        mana: read_int(nbt, KEY_MANA).clamp(0, POOL_CAPACITY),
    }
}

impl ManaReceiver for Pool {
    fn current_mana(&self) -> i32 {
        self.mana
    }

    fn capacity(&self) -> i32 {
        POOL_CAPACITY
    }

    fn receive(&mut self, mana: i32) -> i32 {
        Pool::receive(self, mana)
    }

    fn can_receive_from_bursts(&self) -> bool {
        true
    }

    fn readout(&self, pos: [i32; 3], time: i64) -> String {
        format!(
            "{NAME} at {pos:?}: {}/{POOL_CAPACITY} mana, t={time}",
            self.mana
        )
    }
}

impl ManaProvider for Pool {
    fn extract(&mut self, max: i32) -> i32 {
        let taken = max.clamp(0, self.mana);
        self.mana -= taken;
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
        if taken > 0 && state::merge_data(host, level, at, mana_field(pool.mana)) {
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
            .map_or(0, |nbt| comparator_level(read(&nbt).mana, POOL_CAPACITY));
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

/// Per pool, the game time from which `craftingEffect` may play its sound again; upstream keeps `soundTicks` unsaved too.
type QuietTimes = HashMap<(LevelRef, [i32; 3]), i64>;

static SOUND_QUIET_UNTIL: LazyLock<Mutex<QuietTimes>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// The sparkles' `Math.random()`, a stream of its own as in `client::fx`, so the level's streams stay untouched.
static MATH_RANDOM: LazyLock<Mutex<LegacyRandomSource>> = LazyLock::new(|| {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    Mutex::new(LegacyRandomSource::new(nanos as i64))
});

fn math_random() -> f64 {
    MATH_RANDOM.lock().map_or(0.5, |mut rng| rng.next_double())
}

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

/// `collideEntityItem` (`PoolBE:168–202`) for one thrown `item`, up to the spawn: pick the recipe, pay its mana from
/// `pool` and take one item from the stack. The caller writes `pool` back and spawns the output in the same transaction.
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

/// Why an infusion's transaction rolled back.
enum Refused {
    NoPool,
    NoOutput,
}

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
            .with_view(|view| read(view.nbt()))
            .ok_or(Refused::NoPool)?;
        let Some(recipe) = infuse(scope.host(), level, pos, &mut pool, item, recipes) else {
            return Ok::<_, Refused>(None);
        };
        let handle = scope
            .with_view(|mut view| {
                view.set_nbt(key(KEY_MANA), Some(Tag::Int(pool.mana)));
                view.handle()
            })
            .ok_or(Refused::NoPool)?;
        let _ = handle.set_changed(scope.host());
        let output = core::spawn_output(
            scope.host(),
            level,
            pos,
            recipe.output.clone(),
            Machine::Infusion,
        )
        .ok_or(Refused::NoOutput)?;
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

/// Upstream reaches `collideEntityItem` through `ManaPoolBlock.entityInside` (`PoolBlock:184–185`). The port scans the
/// pool's cell from a block-entity tick instead: an `entity_inside` callback is lent only the swept entity, so it can
/// neither spawn the output, flag it, nor write the pool's mana in one transaction (s3.md §4.1, route a).
struct PoolInfusionPart;

#[mod_api::sunrise_part]
impl BlockPart for PoolInfusionPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for PoolInfusionPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let recipes = core::infusion();
        if recipes.is_empty() {
            return;
        }
        let Some((level, pos)) = event
            .subject
            .with_view(|view| (view.level(), view.position()))
        else {
            return;
        };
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
}

pub struct PoolModule;

impl BotaniaModule for PoolModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    /// A block entity of its own type that saves its mana and ticks infusion; the block answers comparators.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let ty = r.block_entity_type(TYPE).blocks(&[ID]).build();
        let _ = r.block_entity_part(&ty, PoolInfusionPart);
        let key = r.block_key(ID);
        r.block_part(key, PoolComparatorPart);
    }

    /// An empty-hand click shows the pool's mana on the action bar (upstream reads it with a wand).
    fn right_click_block(&self, host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
        let HostSide::Server(host) = host else {
            return Flow::Continue;
        };
        // The main hand only: an empty main hand also fires an off-hand click, which must not answer twice.
        if event.click.hand != Hand::Main
            || event.click.stack.is_some_and(|stack| stack.count() > 0)
        {
            return Flow::Continue;
        }
        let Some(player) = host.player(event.click.player) else {
            return Flow::Continue;
        };
        let Some(level) = player.level(&*host) else {
            return Flow::Continue;
        };
        let pos = event.click.pos;
        if !BLOCK.is_at(&*host, level, pos) {
            return Flow::Continue;
        }
        let Some(nbt) = host
            .block_entity(level, pos)
            .and_then(|entity| entity.data(&*host))
        else {
            return Flow::Continue;
        };
        let line = Text::translate(
            "botania.mana_pool.readout",
            vec![
                Text::literal(read(&nbt).mana.to_string()),
                Text::literal(POOL_CAPACITY.to_string()),
            ],
        );
        let _ = player.action_bar(host, line);
        // Claimed: the default `Pass` would go on to the item and the other hand.
        *event.cancellation_result = InteractionResult::Success;
        Flow::Cancel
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
        let mut pool = Pool { mana: 300 };
        assert_eq!(pool.extract(200), 200);
        assert_eq!(pool.mana, 100);
        assert_eq!(pool.extract(200), 100);
        assert_eq!(pool.mana, 0);
        assert_eq!(pool.extract(-5), 0);
    }
}
