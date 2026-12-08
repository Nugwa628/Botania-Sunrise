//! The Mana Enchanter (`botania:enchanter`; s6.md §5; lane s6-enchanter).
use mod_api::{Host, LevelRef, PlayerRef, ServerHost};

use crate::module::BotaniaModule;

pub struct EnchanterModule;

impl BotaniaModule for EnchanterModule {}

/// Read-only pattern check for client-side wand use on a lapis block.
#[must_use]
pub fn can_form(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    let _ = (host, level, pos);
    false
}

/// Attempt to form a Mana Enchanter from the lapis block at `pos` (`Wand:189–216`).
#[must_use]
pub fn try_form(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    player: PlayerRef,
) -> bool {
    let _ = (host, level, pos, player);
    false
}
