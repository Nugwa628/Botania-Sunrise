//! The six Ancient Wills attached to a Terrasteel helmet (docs/slices/s10.md §7.4; lane s10-wills).
use mod_api::ItemStackView;

use crate::module::BotaniaModule;

/// `/botania info` readout for a Terrasteel helmet's attached Ancient Wills.
#[must_use]
pub fn readout(stack: &ItemStackView<'_>) -> String {
    let _ = stack;
    "Terrasteel Helmet: wills none".to_owned()
}

pub struct WillsModule;

impl BotaniaModule for WillsModule {}
