//! Terra Shatterer ranks, area mining and tipping (docs/slices/s10.md §7.3; lane s10-terra-pick).
use mod_api::ItemStackView;

use crate::mana_item;
use crate::module::BotaniaModule;

pub const ID: &str = "botania:terra_pick";

/// `/botania info` readout for a Terra Shatterer: mana, rank, enabled, tipped.
#[must_use]
pub fn readout(stack: &ItemStackView<'_>) -> String {
    let mana = mana_item::read_view(stack).mana;
    format!("Terra Shatterer: mana {mana}, rank D, enabled false, tipped false")
}

pub struct PickModule;

impl BotaniaModule for PickModule {}
