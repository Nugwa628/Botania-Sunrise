//! Mana Tablet, Mana Mirror, Bands of Mana and Bands of Aura (docs/slices/s7.md §4; seam stub for lane s7-mana-items).
use crate::mana_item::ManaItem;
use crate::module::BotaniaModule;

/// All registered mana items; populated by lane s7-mana-items.
pub const ALL: &[&dyn ManaItem] = &[];

pub struct ManaItemsModule;

impl BotaniaModule for ManaItemsModule {}
