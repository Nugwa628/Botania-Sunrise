//! The mana pool (`ManaPoolBlockEntity`): it has no tick, receives bursts and answers a click.
use mod_api::{
    AnalogOutputEvent, BlockPart, Compound, Flow, Hand, HasAnalogOutputEvent, HostSide,
    InteractionResult, LevelHost, LevelRandomHost, LevelRef, Registrar, RegistrationContext,
    RightClickBlockEvent, ServerHost, Text,
};

use crate::mana::{ManaBlock, ManaProvider, ManaReceiver};
use crate::module::BotaniaModule;
use crate::runtime::{POOL_CAPACITY, Pool};
use crate::state::{self, KEY_MANA, mana_field, read_int};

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

pub struct PoolModule;

impl BotaniaModule for PoolModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    /// A block entity of its own type, with no Part, so it saves its mana; the block answers comparators.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let _ = r.block_entity_type(TYPE).blocks(&[ID]).build();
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
    fn extract_clamps_to_room_and_to_the_pool() {
        let mut pool = Pool { mana: 300 };
        assert_eq!(pool.extract(200), 200);
        assert_eq!(pool.mana, 100);
        assert_eq!(pool.extract(200), 100);
        assert_eq!(pool.mana, 0);
        assert_eq!(pool.extract(-5), 0);
    }
}
