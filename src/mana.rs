//! The mana traits every mana block implements, and the block-id lookup bursts and commands use.
use std::sync::OnceLock;

use mod_api::{BlockKey, Compound, Host, LevelRef, Registrar};

/// A block's mana as its saved compound holds it (upstream's `ManaReceiver`).
pub trait ManaReceiver {
    fn current_mana(&self) -> i32;

    fn capacity(&self) -> i32;

    /// Add `mana` (a negative amount drains), clamped to `0..=capacity`; answers the change.
    fn receive(&mut self, mana: i32) -> i32;

    fn is_full(&self) -> bool {
        self.current_mana() >= self.capacity()
    }

    /// `canReceiveManaFromBursts`: whether a spreader's burst may land here.
    fn can_receive_from_bursts(&self) -> bool {
        false
    }

    /// `/botania info`'s line, at `pos` and game time `time`.
    fn readout(&self, pos: [i32; 3], time: i64) -> String;
}

/// A receiver mana may also be drawn from (upstream's `ManaPool`).
pub trait ManaProvider: ManaReceiver {
    /// Take up to `max` mana out; answers what was taken.
    fn extract(&mut self, max: i32) -> i32;
}

/// A mana block type: its block id, its English name and how its saved compound reads.
pub struct ManaBlock {
    pub id: &'static str,
    pub name: &'static str,
    load: fn(&Compound) -> Box<dyn ManaReceiver>,
    key: OnceLock<BlockKey>,
}

impl ManaBlock {
    #[must_use]
    pub const fn new(
        id: &'static str,
        name: &'static str,
        load: fn(&Compound) -> Box<dyn ManaReceiver>,
    ) -> Self {
        Self {
            id,
            name,
            load,
            key: OnceLock::new(),
        }
    }

    /// Resolve the block's key; registration runs before any lookup.
    pub fn register(&self, r: &mut dyn Registrar) {
        let _ = self.key.set(r.block_key(self.id));
    }

    /// Whether `pos` holds this block, by key so a hot tick allocates nothing.
    #[must_use]
    pub fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        level
            .block(host, pos)
            .is_some_and(|found| self.key.get() == Some(&found))
    }

    #[must_use]
    pub fn load(&self, nbt: &Compound) -> Box<dyn ManaReceiver> {
        (self.load)(nbt)
    }
}

/// The mana block at `pos`, among the content modules' [`ManaBlock`]s, with its saved mana.
#[must_use]
pub fn block_at(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
) -> Option<(&'static ManaBlock, Box<dyn ManaReceiver>)> {
    let found = level.block(host, pos)?;
    let block = crate::content::MODULES
        .iter()
        .filter_map(|module| module.mana_block())
        .find(|block| block.key.get() == Some(&found))?;
    let nbt = host.block_entity(level, pos)?.data(host)?;
    Some((block, block.load(&nbt)))
}

/// The burst receiver at `pos`: a mana block that takes mana from bursts.
#[must_use]
pub fn receiver_at(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
) -> Option<Box<dyn ManaReceiver>> {
    block_at(host, level, pos)
        .map(|(_, receiver)| receiver)
        .filter(|receiver| receiver.can_receive_from_bursts())
}

#[cfg(test)]
mod tests {
    use mod_api::Tag;

    use crate::content::{endoflame, pool, spreader};
    use crate::runtime::{Endoflame, Pool, Spreader};
    use crate::state::{KEY_MANA, compound, mana_field};

    #[test]
    fn an_empty_compound_is_a_fresh_block() {
        let empty = compound(Vec::new());
        assert_eq!(endoflame::read(&empty), Endoflame::new());
        assert_eq!(spreader::read(&empty).spreader, Spreader::new());
        assert_eq!(pool::read(&empty), Pool::new());
        // A spreader nobody aimed fires west, upstream's (0, 0) rotation.
        assert_eq!(spreader::read(&empty).aim(), [-1, 0, 0]);
    }

    #[test]
    fn reads_clamp_to_capacity_and_refuse_negatives() {
        let nbt = compound(vec![
            (KEY_MANA, Tag::Int(5_000_000)),
            (endoflame::KEY_BURN_TIME, Tag::Int(-4)),
        ]);
        assert_eq!(endoflame::read(&nbt).mana, 300);
        assert_eq!(endoflame::read(&nbt).burn_time, 0);
        assert_eq!(spreader::read(&nbt).spreader.mana, 1000);
        assert_eq!(pool::read(&nbt).mana, 1_000_000);
        assert_eq!(pool::read(&mana_field(-1)).mana, 0);
    }

    #[test]
    fn readouts_have_the_harness_format() {
        let pos = [1, 64, -3];
        let flower = compound(endoflame::fields(&Endoflame {
            mana: 12,
            burn_time: 800,
            age: 0,
        }));
        assert_eq!(
            endoflame::BLOCK.load(&flower).readout(pos, 7),
            "Endoflame at [1, 64, -3]: 12/300 mana, burn 800 ticks, t=7"
        );
        let mut aimed = compound(spreader::fields(&Spreader {
            mana: 40,
            can_shoot: false,
            ticks_left: 9,
            payload: 160,
            arrival: 160,
        }));
        for (name, tag) in spreader::aim_fields([0, 0, 1]).iter() {
            aimed.insert(name.clone(), tag.clone());
        }
        assert_eq!(
            spreader::BLOCK.load(&aimed).readout(pos, 7),
            "Mana Spreader at [1, 64, -3]: 40/1000 mana, aim [0, 0, 1], in flight true, ticks left 9, arrival 160, t=7"
        );
        assert_eq!(
            pool::BLOCK.load(&mana_field(320)).readout(pos, 7),
            "Mana Pool at [1, 64, -3]: 320/1000000 mana, t=7"
        );
    }
}
