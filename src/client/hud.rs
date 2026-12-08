//! The wand HUD layer `botania:wand_hud` (`HUDHandler`; s4.md §2; lane s4-wand).
use mod_api::{
    ClientHost, Compound, CrosshairTarget, DrawContext, EntityRef, EntityTypeKey,
    GuiLayerPlacement, Hand, Host, HudMode, ItemStack, LevelRef, RegisterGuiLayersEvent,
    RegistrationContext, Text,
};

use crate::client::spreader_render;
use crate::content::flowers;
use crate::content::spreader::{self, SpreaderVariant};
use crate::content::wand::holds_wand;
use crate::mana::hud as bars;
use crate::module::BotaniaModule;
use crate::runtime::SPREADER_CAPACITY;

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

/// An entity with a wand HUD, drawn when the crosshair targets it.
pub trait WandHudEntity: Sync {
    fn is(&self, kind: EntityTypeKey) -> bool;

    /// Draw the readout for `entity` in `level`.
    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        entity: EntityRef,
    );
}

/// The block with a wand HUD at `pos`, among all registered modules.
#[must_use]
pub fn hud_at(
    host: &dyn ClientHost,
    level: LevelRef,
    pos: [i32; 3],
) -> Option<&'static dyn WandHudBlock> {
    crate::modules()
        .filter_map(|module| module.wand_hud())
        .find(|block| block.is_at(host, level, pos))
}

/// The entity wand HUD for `kind`, among all registered modules.
#[must_use]
pub fn hud_for_entity(kind: EntityTypeKey) -> Option<&'static dyn WandHudEntity> {
    crate::modules()
        .filter_map(|module| module.wand_hud_entity())
        .find(|entity| entity.is(kind))
}

/// `HUDHandler:112–127`: shown with the HUD on, a wand in either hand and the crosshair on a HUD target.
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
    let Some(level) = player.level(host) else {
        return;
    };
    match host.crosshair_target() {
        Some(CrosshairTarget::Block { pos, .. }) => {
            let pos = [pos.x, pos.y, pos.z];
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
        Some(CrosshairTarget::Entity { entity, .. }) => {
            let Some(kind) = entity.kind(host) else {
                return;
            };
            let Some(hud) = hud_for_entity(kind) else {
                return;
            };
            hud.draw(host, draw, level, entity);
        }
        _ => {}
    }
}

/// `ManaSpreaderBlock$Variant.hudColor` (s5.md §5.1).
#[must_use]
pub const fn spreader_colour(variant: SpreaderVariant) -> u32 {
    match variant {
        SpreaderVariant::Mana => 0x00_FF00,
        SpreaderVariant::Redstone => 0xFF_0000,
    }
}

/// The spreader HUD's box and rows (`ManaSpreaderBlockEntity$WandHud:91–143`); rows are offsets from the GUI centre's y.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpreaderLayout {
    pub width: i32,
    pub height: i32,
    pub receiver_y: Option<i32>,
    pub lens_y: Option<i32>,
}

impl SpreaderLayout {
    /// The widths are `itemWithNameWidth` of the lens and the receiver; a row with none is left out. The receiver row comes first, the lens under it.
    #[must_use]
    pub fn of(name_width: i32, lens_width: Option<i32>, receiver_width: Option<i32>) -> Self {
        let width = 4 + [
            102,
            name_width,
            lens_width.unwrap_or(0),
            receiver_width.unwrap_or(0),
        ]
        .into_iter()
        .max()
        .unwrap_or(102);
        let height = 22
            + if lens_width.is_some() { 18 } else { 0 }
            + if receiver_width.is_some() { 18 } else { 0 };
        let receiver_y = receiver_width.map(|_| 30);
        let lens_y = lens_width.map(|_| if receiver_width.is_some() { 48 } else { 30 });
        Self {
            width,
            height,
            receiver_y,
            lens_y,
        }
    }

    /// The box `[x0, y0, x1, y1]` around a GUI centred at `[cx, cy]` (`renderHUDBox`'s arguments).
    #[must_use]
    pub const fn rect(self, [cx, cy]: [i32; 2]) -> [i32; 4] {
        [
            cx - self.width / 2,
            cy + 8,
            cx + self.width / 2,
            cy + 8 + self.height,
        ]
    }
}

/// Whether the block at `pos` is a spreader of any variant, for `WandHudBlock::is_at`.
#[must_use]
pub fn is_spreader_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    level
        .block(host, pos)
        .and_then(|block| block.id(host))
        .and_then(SpreaderVariant::from_block_id)
        .is_some()
}

/// `renderItemWithNameCentered` for a stack: the icon and its name, centred on the GUI, at `y`, the name in `rgb`.
fn stack_with_name_centered(
    draw: &mut dyn DrawContext,
    stack: &ItemStack,
    name: &Text,
    y: i32,
    rgb: u32,
) {
    let [cx, _] = bars::centre(draw);
    let x = cx - bars::item_with_name_width(draw, name) / 2;
    bars::text(draw, name, [x + 20, y + 4], rgb);
    draw.item_stack(stack, [x as f32, y as f32], 16.0);
}

/// `ManaSpreaderBlockEntity$WandHud.renderHUD` (`SpreaderBE:549–570`): the variant's name and bar, the receiver's icon and name, then the lens's.
pub fn draw_spreader(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    level: LevelRef,
    pos: [i32; 3],
    data: &Compound,
) {
    if data
        .get(&crate::state::key(crate::state::KEY_MANA))
        .is_none()
    {
        return;
    }
    let variant = level
        .block(host, pos)
        .and_then(|block| block.id(host))
        .and_then(SpreaderVariant::from_block_id)
        .unwrap_or_default();
    let colour = spreader_colour(variant);
    let id = match variant {
        SpreaderVariant::Mana => spreader::ID,
        SpreaderVariant::Redstone => spreader::REDSTONE_ID,
    };
    let name = bars::block_name(id);
    let receiver = flowers::read_pos(data, spreader::KEY_RECEIVER).and_then(|at| {
        let block = level.block(host, at)?;
        let item = host.block_item(block)?;
        Some((item, bars::block_name(block.id(host)?)))
    });
    let lens = spreader_render::lens_stack(host, data).and_then(|stack| {
        let name = host.hover_name(&stack).ok()?;
        Some((stack, name))
    });
    let layout = SpreaderLayout::of(
        bars::width(draw, &name),
        lens.as_ref()
            .map(|(_, name)| bars::item_with_name_width(draw, name)),
        receiver
            .as_ref()
            .map(|(_, name)| bars::item_with_name_width(draw, name)),
    );
    let centre = bars::centre(draw);
    bars::hud_box(draw, layout.rect(centre));
    let mana = spreader::read(data).spreader.mana;
    bars::simple_mana_hud(draw, colour, mana, SPREADER_CAPACITY, &name);
    let cy = centre[1];
    if let (Some((item, name)), Some(y)) = (receiver, layout.receiver_y) {
        bars::item_with_name_centered(draw, item, &name, cy + y, colour);
    }
    if let (Some((stack, name)), Some(y)) = (lens, layout.lens_y) {
        stack_with_name_centered(draw, &stack, &name, cy + y, colour);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_variant_has_its_hud_colour() {
        assert_eq!(spreader_colour(SpreaderVariant::Mana), 0x00FF00);
        assert_eq!(spreader_colour(SpreaderVariant::Redstone), 0xFF0000);
    }

    #[test]
    fn a_bare_spreader_hud_is_the_bar_alone() {
        let layout = SpreaderLayout::of(60, None, None);
        assert_eq!((layout.width, layout.height), (106, 22));
        assert_eq!((layout.receiver_y, layout.lens_y), (None, None));
    }

    #[test]
    fn the_lens_row_takes_the_first_slot_without_a_receiver() {
        let layout = SpreaderLayout::of(60, Some(80), None);
        assert_eq!((layout.width, layout.height), (106, 40));
        assert_eq!((layout.receiver_y, layout.lens_y), (None, Some(30)));
    }

    #[test]
    fn the_lens_row_sits_under_the_receiver_row() {
        let layout = SpreaderLayout::of(60, Some(80), Some(70));
        assert_eq!(layout.height, 58);
        assert_eq!((layout.receiver_y, layout.lens_y), (Some(30), Some(48)));
    }

    #[test]
    fn the_box_widens_to_the_widest_row() {
        assert_eq!(SpreaderLayout::of(60, Some(140), Some(90)).width, 144);
        assert_eq!(SpreaderLayout::of(150, None, Some(90)).width, 154);
    }

    #[test]
    fn the_box_is_centred_under_the_crosshair() {
        let layout = SpreaderLayout::of(60, Some(80), Some(70));
        assert_eq!(layout.rect([200, 100]), [147, 108, 253, 166]);
    }
}
