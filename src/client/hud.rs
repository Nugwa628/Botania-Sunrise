//! The wand HUD layer `botania:wand_hud` (`HUDHandler`; s4.md §2; lane s4-wand).
use mod_api::{
    ClientHost, Compound, CrosshairTarget, DrawContext, GuiLayerPlacement, Hand, HudMode, LevelRef,
    RegisterGuiLayersEvent, RegistrationContext,
};

use crate::content::wand::holds_wand;
use crate::module::BotaniaModule;

/// The layer's id.
pub const LAYER: &str = "botania:wand_hud";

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

/// `HUDHandler:112–127`: shown with the HUD on, a wand in either hand and the crosshair on a block with a wand HUD.
fn draw_wand_hud(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    if host.hud_mode() != HudMode::AllVisible {
        return;
    }
    let Some(player) = host.local_player() else {
        return;
    };
    if ![Hand::Main, Hand::Off]
        .into_iter()
        .any(|hand| holds_wand(host, player, hand))
    {
        return;
    }
    let Some(CrosshairTarget::Block { pos, .. }) = host.crosshair_target() else {
        return;
    };
    let pos = [pos.x, pos.y, pos.z];
    let Some(level) = player.level(host) else {
        return;
    };
    let Some(block) = hud_at(host, level, pos) else {
        return;
    };
    // Until the block entity's first update tag arrives there is nothing to draw (engine checks §6).
    let Some(data) = host
        .block_entity(level, pos)
        .and_then(|entity| entity.data(host))
    else {
        return;
    };
    block.draw(host, draw, level, pos, &data);
}

/// Registers the layer and draws the looked-at block's HUD.
pub struct HudModule;

impl BotaniaModule for HudModule {
    fn register_gui_layers(&self, _: &RegistrationContext, event: &mut RegisterGuiLayersEvent<'_>) {
        event.layers.register(
            LAYER.to_owned(),
            GuiLayerPlacement::Above("minecraft:hotbar".to_owned()),
            Box::new(draw_wand_hud),
        );
    }
}
