//! The wand HUD layer `botania:wand_hud` (`HUDHandler`; s4.md §2; lane s4-wand).
use mod_api::{ClientHost, Compound, DrawContext, LevelRef};

use crate::module::BotaniaModule;

/// A block with a wand HUD, drawn from its client block entity's synced data.
pub trait WandHudBlock: Sync {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool;

    /// Draw the readout for the block at `pos` from `data`, its last update tag.
    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    );
}

/// The block with a wand HUD at `pos`, among the content modules'.
#[must_use]
pub fn hud_at(
    host: &dyn ClientHost,
    level: LevelRef,
    pos: [i32; 3],
) -> Option<&'static dyn WandHudBlock> {
    crate::content::MODULES
        .iter()
        .filter_map(|module| module.wand_hud())
        .find(|block| block.is_at(host, level, pos))
}

/// Registers the layer and draws the looked-at block's HUD. Stub: s4-wand.
pub struct HudModule;

impl BotaniaModule for HudModule {}
