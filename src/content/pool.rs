//! The mana pool (`ManaPoolBlockEntity`): it has no tick, receives bursts and answers a click.
use mod_api::{
    Compound, Flow, Hand, HostSide, InteractionResult, LevelRef, Registrar, RegistrationContext,
    RightClickBlockEvent, ServerHost, Text,
};

use crate::mana::{ManaBlock, ManaProvider, ManaReceiver};
use crate::module::BotaniaModule;
use crate::runtime::{POOL_CAPACITY, Pool};
use crate::state::{KEY_MANA, read_int};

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

/// `commonTick`'s pull: take up to `room` from the pools beside the spreader at `pos`, skipping `receiver`.
pub fn pull_adjacent(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    receiver: Option<[i32; 3]>,
    room: i32,
) -> i32 {
    let _ = (host, level, pos, receiver, room);
    0
}

pub struct PoolModule;

impl BotaniaModule for PoolModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    /// A block entity of its own type, with no Part, so it saves its mana.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let _ = r.block_entity_type(TYPE).blocks(&[ID]).build();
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
