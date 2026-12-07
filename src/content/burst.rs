//! The mana burst (`ManaBurstEntity`): a general entity flying from a spreader to the first receiver its path hits.
use std::sync::OnceLock;

use mod_api::{AttachmentKey, Compound, EntityRef, LevelRef, ServerHost, Tag};

use crate::module::BotaniaModule;
use crate::state::{key, read_bool, read_float, read_int};

/// `BotaniaEntities.MANA_BURST`.
pub const KIND: &str = "botania:mana_burst";

/// Upstream's `TAG_*` keys, plus the port's float loss accumulator.
pub const KEY_MANA: &str = "mana";
pub const KEY_STARTING_MANA: &str = "startingMana";
pub const KEY_MIN_MANA_LOSS: &str = "minManaLoss";
pub const KEY_MANA_LOSS_TICK: &str = "manaLossTick";
pub const KEY_ACCUMULATED_LOSS: &str = "accumulatedLoss";
pub const KEY_TICKS_EXISTED: &str = "ticksExisted";
pub const KEY_COLOR: &str = "color";
pub const KEY_SPREADER: [&str; 3] = ["spreaderX", "spreaderY", "spreaderZ"];
pub const KEY_LEFT_SOURCE: &str = "leftSource";
pub const KEY_LAST_COLLISION: [&str; 3] = ["lastCollisionX", "lastCollisionY", "lastCollisionZ"];

/// The burst's own state (`botania:burst_state`); position and velocity are the entity's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BurstState {
    pub mana: i32,
    pub starting_mana: i32,
    pub min_mana_loss: i32,
    pub loss_per_tick: f32,
    pub accumulated_loss: f32,
    pub ticks_existed: i32,
    pub color: u32,
    pub source: [i32; 3],
    pub left_source: bool,
    pub last_collision: Option<[i32; 3]>,
}

impl BurstState {
    #[must_use]
    pub fn fields(&self) -> Compound {
        let mut nbt = Compound::new();
        let mut put = |name: &str, tag: Tag| {
            nbt.insert(key(name), tag);
        };
        put(KEY_MANA, Tag::Int(self.mana));
        put(KEY_STARTING_MANA, Tag::Int(self.starting_mana));
        put(KEY_MIN_MANA_LOSS, Tag::Int(self.min_mana_loss));
        put(KEY_MANA_LOSS_TICK, Tag::Float(self.loss_per_tick.to_bits()));
        put(
            KEY_ACCUMULATED_LOSS,
            Tag::Float(self.accumulated_loss.to_bits()),
        );
        put(KEY_TICKS_EXISTED, Tag::Int(self.ticks_existed));
        put(KEY_COLOR, Tag::Int(self.color.cast_signed()));
        for (name, value) in KEY_SPREADER.iter().zip(self.source) {
            put(name, Tag::Int(value));
        }
        put(KEY_LEFT_SOURCE, Tag::Byte(i8::from(self.left_source)));
        if let Some(at) = self.last_collision {
            for (name, value) in KEY_LAST_COLLISION.iter().zip(at) {
                put(name, Tag::Int(value));
            }
        }
        nbt
    }

    #[must_use]
    pub fn read(nbt: &Compound) -> Self {
        let has_collision = KEY_LAST_COLLISION
            .iter()
            .all(|name| matches!(nbt.get(&key(name)), Some(Tag::Int(_))));
        Self {
            mana: read_int(nbt, KEY_MANA),
            starting_mana: read_int(nbt, KEY_STARTING_MANA),
            min_mana_loss: read_int(nbt, KEY_MIN_MANA_LOSS),
            loss_per_tick: read_float(nbt, KEY_MANA_LOSS_TICK),
            accumulated_loss: read_float(nbt, KEY_ACCUMULATED_LOSS),
            ticks_existed: read_int(nbt, KEY_TICKS_EXISTED),
            color: read_int(nbt, KEY_COLOR).cast_unsigned(),
            source: KEY_SPREADER.map(|name| read_int(nbt, name)),
            left_source: read_bool(nbt, KEY_LEFT_SOURCE, false),
            last_collision: has_collision
                .then(|| KEY_LAST_COLLISION.map(|name| read_int(nbt, name))),
        }
    }
}

/// `botania:burst_state`, once registered.
pub static STATE: OnceLock<AttachmentKey<BurstState>> = OnceLock::new();

/// Spawn a burst from the spreader at `spreader_pos` along `aim`; answers the entity and its UUID.
pub fn spawn(
    host: &mut dyn ServerHost,
    level: LevelRef,
    spreader_pos: [i32; 3],
    aim: [i32; 3],
) -> Option<(EntityRef, u128)> {
    let _ = (host, level, spreader_pos, aim);
    None
}

pub struct BurstModule;

impl BotaniaModule for BurstModule {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_burst_state_round_trips_through_its_keys() {
        let mut state = BurstState {
            mana: 148,
            starting_mana: 160,
            min_mana_loss: 60,
            loss_per_tick: 4.0,
            accumulated_loss: 0.5,
            ticks_existed: 62,
            color: 0x20FF20,
            source: [3, 64, -7],
            left_source: true,
            last_collision: Some([10, 64, -7]),
        };
        assert_eq!(BurstState::read(&state.fields()), state);
        state.last_collision = None;
        assert_eq!(BurstState::read(&state.fields()), state);
    }
}
