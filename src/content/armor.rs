//! Manasteel and Manaweave armour (docs/slices/s7.md §8; seam stub for lane s7-armor).
use mod_api::{Host, PlayerRef};

use crate::module::BotaniaModule;

/// Armour set mana discount contributed by `slot` (seam stub; s7-armor implements helmet set bonuses).
#[must_use]
pub fn discount(host: &dyn Host, player: PlayerRef, slot: i32) -> f32 {
    let _ = (host, player, slot);
    0.0
}

pub struct ArmorModule;

impl BotaniaModule for ArmorModule {}
