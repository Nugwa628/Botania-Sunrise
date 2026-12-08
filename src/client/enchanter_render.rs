//! The Mana Enchanter renderer and wand HUD (s6.md §5.5; lane s6-enchanter-client).
use std::collections::BTreeMap;
use std::sync::RwLock;

use mod_api::{
    self, BlockEntityDataReceivedEvent, BlockEntityPart, BlockEntityRenderBoundingBoxEvent,
    BlockEntitySubmitEvent, BlockPart, ClientHost, ClientReloadHost, ClientResourcesReloadedEvent,
    ClientSetupContext, ClientSetupEvent, Compound, DrawContext, Identifier, ItemDisplayContext,
    ItemStack, LevelRef, ModelRef, Registrar, RegistrationContext, StandaloneModelsEvent, Tag,
};

use crate::client::altar_hud;
use crate::client::hud::WandHudBlock;
use crate::mana::hud as bars;
use crate::module::BotaniaModule;
use crate::state::{KEY_MANA, key, read_int};

const ID: &str = "botania:enchanter";
/// A one-block flat quad of `block/enchanter_overlay` with tint index 0, from the content manifest.
const OVERLAY_MODEL: &str = "botania:block/enchanter_overlay";

const KEY_MANA_REQUIRED: &str = "manaRequired";
const KEY_STAGE: &str = "stage";
const KEY_STAGE_TICKS: &str = "stageTicks";
const KEY_STAGE3_END_TICKS: &str = "stage3EndTicks";
const KEY_ITEM: &str = "item";

/// The overlay's side in blocks, centred on the enchanter.
const OVERLAY_SIZE: f32 = 5.0;
const OVERLAY_HEIGHT: f32 = 0.001;
/// The overlay's reach: a turned 5×5 square goes 2.5·√2 from the block's centre.
const BOUNDS: [f32; 6] = [-3.1, -1.0, -3.1, 4.1, 2.0, 4.1];
/// `ItemEntityRenderer` lifts a dropped item by a quarter of its ground scale, 0.5 for tools and armour.
const GROUND_LIFT: f64 = 0.25 * 0.5;

static OVERLAY: RwLock<Option<ModelRef>> = RwLock::new(None);
/// The game time each enchanter's data last arrived: only the server ticks `stageTicks`, so the client counts on from here.
static RECEIVED: RwLock<BTreeMap<[i32; 3], i64>> = RwLock::new(BTreeMap::new());

/// `ManaEnchanterBlockEntity$State`, saved as its ordinal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Idle,
    GatherEnchants,
    GatherMana,
    DoEnchant,
    Reset,
}

impl Stage {
    #[must_use]
    pub const fn from_ordinal(ordinal: i32) -> Self {
        match ordinal {
            1 => Self::GatherEnchants,
            2 => Self::GatherMana,
            3 => Self::DoEnchant,
            4 => Self::Reset,
            _ => Self::Idle,
        }
    }
}

/// What the client reads of the update tag, the item apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Synced {
    pub stage: Stage,
    pub stage_ticks: i32,
    pub stage3_end_ticks: i32,
    pub mana: i32,
    pub mana_required: i32,
}

impl Synced {
    #[must_use]
    pub fn read(data: &Compound) -> Self {
        Self {
            stage: Stage::from_ordinal(read_int(data, KEY_STAGE)),
            stage_ticks: read_int(data, KEY_STAGE_TICKS),
            stage3_end_ticks: read_int(data, KEY_STAGE3_END_TICKS),
            mana: read_int(data, KEY_MANA),
            mana_required: read_int(data, KEY_MANA_REQUIRED),
        }
    }

    /// `stageTicks` at game time `now`, for data that arrived at `received`.
    #[must_use]
    pub fn advanced(self, received: Option<i64>, now: i64) -> Self {
        let elapsed = received.map_or(0, |at| now.saturating_sub(at).max(0));
        let elapsed = i32::try_from(elapsed).unwrap_or(i32::MAX);
        Self {
            stage_ticks: self.stage_ticks.saturating_add(elapsed),
            ..self
        }
    }

    /// The HUD's pie, shown only once the mana cost is known (`Ench$WandHud`).
    #[must_use]
    pub fn progress(self) -> Option<f32> {
        (self.mana_required > 0).then(|| self.mana as f32 / self.mana_required as f32)
    }
}

/// How the floor overlay is drawn this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overlay {
    pub alpha: f32,
    pub rise: f32,
    pub scale: f32,
    /// About +y; upstream turns it about the pose's −y.
    pub degrees: f32,
}

impl Overlay {
    /// `ManaEnchanterBlockEntityRenderer.render` at animation time `time`; `None` when it is invisible.
    #[must_use]
    pub fn of(synced: Synced, partial: f32, time: f64) -> Option<Self> {
        let fade = match synced.stage {
            Stage::GatherMana => synced.stage_ticks.min(20) as f32 / 20.0,
            Stage::DoEnchant => 1.0,
            Stage::Reset => 20_i32.saturating_sub(synced.stage_ticks) as f32 / 20.0,
            Stage::Idle | Stage::GatherEnchants => 0.0,
        };
        let alpha = (((time / 8.0).sin() + 1.0) / 5.0 + 0.4) as f32 * fade;
        if alpha <= 0.0 {
            return None;
        }
        if !matches!(synced.stage, Stage::DoEnchant | Stage::Reset) {
            return Some(Self {
                alpha,
                rise: 0.0,
                scale: 1.0,
                degrees: 0.0,
            });
        }
        let ticks = synced.stage_ticks.saturating_add(synced.stage3_end_ticks) as f32 + partial;
        let scale = if ticks < 10.0 {
            1.0
        } else {
            1.0 - (ticks - 10.0).min(20.0) / 20.0 * 0.75
        };
        Some(Self {
            alpha,
            rise: ticks.min(20.0) / 20.0 * 1.15,
            scale,
            degrees: -ticks * 2.0,
        })
    }

    /// The model's `0xAARRGGBB` tint.
    #[must_use]
    pub fn argb(self) -> u32 {
        ((self.alpha.min(1.0) * 255.0) as u32) << 24 | 0x00FF_FFFF
    }
}

/// Where the item floats and its turn about +y at animation time `time`: a dropped item above `(0.5, 1.25, 0.5)`.
#[must_use]
pub fn item_pose(time: f64) -> ([f32; 3], f32) {
    let bob = (time / 10.0).sin() * 0.1 + 0.1;
    let height = 1.25 + bob + GROUND_LIFT;
    let degrees = (time / 20.0).to_degrees() % 360.0;
    ([0.5, height as f32, 0.5], degrees as f32)
}

/// The HUD's box `[x0, y0, x1, y1]` and the item's top left, right of the crosshair at `[cx, cy]`.
#[must_use]
pub const fn hud_layout([cx, cy]: [i32; 2]) -> ([i32; 4], [i32; 2]) {
    let (x, y) = (cx + 8, cy - 12);
    ([x, y, x + 24, y + 24], [x + 4, y + 4])
}

fn item(host: &dyn ClientHost, data: &Compound) -> Option<ItemStack> {
    match data.get(&key(KEY_ITEM)) {
        Some(Tag::Compound(item)) => ItemStack::from_nbt(host, item),
        _ => None,
    }
}

fn resolve_overlay(host: &dyn ClientReloadHost) {
    let model = Identifier::parse(OVERLAY_MODEL)
        .ok()
        .and_then(|id| host.render_assets().model(&id).ok());
    if let Ok(mut overlay) = OVERLAY.write() {
        *overlay = model;
    }
}

pub struct EnchanterRenderModule;

impl BotaniaModule for EnchanterRenderModule {
    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&EnchanterHud)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let ty = r.block_entity_type_key(ID);
        let _ = r.block_entity_part(&ty, EnchanterRenderPart);
    }

    fn standalone_models(&self, _: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        event.register_model(OVERLAY_MODEL);
    }

    fn client_setup(&self, cx: &mut dyn ClientSetupContext, _: &mut ClientSetupEvent) {
        resolve_overlay(cx);
    }

    fn client_resources_reloaded(
        &self,
        cx: &dyn ClientReloadHost,
        _: &mut ClientResourcesReloadedEvent,
    ) {
        resolve_overlay(cx);
    }
}

struct EnchanterRenderPart;

#[mod_api::sunrise_part]
impl BlockPart for EnchanterRenderPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for EnchanterRenderPart {
    fn block_entity_data_received(&self, event: &mut BlockEntityDataReceivedEvent<'_>) {
        let Some((pos, level)) = event
            .subject
            .with_view(|view| (view.position(), view.level()))
        else {
            return;
        };
        let Some(now) = level.game_time(event.subject.host()) else {
            return;
        };
        if let Ok(mut received) = RECEIVED.write() {
            received.insert(pos, now);
        }
    }

    fn block_entity_render_bounding_box(
        &self,
        _: &dyn ClientHost,
        event: &mut BlockEntityRenderBoundingBoxEvent<'_>,
    ) {
        *event.bounds = BOUNDS;
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let data = event.entity.nbt();
        let stack = item(host, data);
        let received = RECEIVED
            .read()
            .ok()
            .and_then(|received| received.get(&event.pos).copied());
        let draw = &mut *event.draw;
        let synced = Synced::read(data).advanced(received, draw.game_time());
        let time = draw.animation_time();
        if let Some(stack) = stack {
            let (at, degrees) = item_pose(time);
            draw.push();
            draw.translate(at);
            draw.rotate_about([0.0, 1.0, 0.0], degrees, [0.0; 3]);
            let _ = draw.item(&stack, ItemDisplayContext::Ground, None, 0);
            draw.pop();
        }
        let Some(overlay) = Overlay::of(synced, draw.partial(), time) else {
            return;
        };
        let Some(model) = OVERLAY.read().ok().and_then(|model| *model) else {
            return;
        };
        let side = OVERLAY_SIZE * overlay.scale;
        draw.push();
        draw.translate([0.5, OVERLAY_HEIGHT + overlay.rise, 0.5]);
        draw.rotate_about([0.0, 1.0, 0.0], overlay.degrees, [0.0; 3]);
        draw.scale([side, 1.0, side]);
        draw.translate([-0.5, 0.0, -0.5]);
        draw.unlit(true);
        let _ = draw.model(model, overlay.argb());
        draw.unlit(false);
        draw.pop();
    }
}

struct EnchanterHud;

impl WandHudBlock for EnchanterHud {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        level.block(host, pos).and_then(|block| block.id(host)) == Some(ID)
    }

    /// The item under a pie of `mana / manaRequired`; the GUI has no stencil, so the pie is not cut to the item's shape.
    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        _: [i32; 3],
        data: &Compound,
    ) {
        let (Some(progress), Some(stack)) = (Synced::read(data).progress(), item(host, data))
        else {
            return;
        };
        let (rect, [x, y]) = hud_layout(bars::centre(draw));
        bars::hud_box(draw, rect);
        let at = [x as f32, y as f32];
        let time = level.game_time(host).unwrap_or(0) as f32;
        let fan = altar_hud::pie([at[0] + 8.0, at[1] + 8.0], progress, time);
        let _ = draw.draw_gui(&mut |canvas| {
            canvas.item(&stack, at, 0)?;
            canvas.triangles(&fan)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::compound;

    fn synced(stage: Stage, stage_ticks: i32, stage3_end_ticks: i32) -> Synced {
        Synced {
            stage,
            stage_ticks,
            stage3_end_ticks,
            ..Synced::default()
        }
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn the_update_tag_reads_by_upstreams_keys() {
        let data = compound(vec![
            ("stage", Tag::Int(2)),
            ("stageTicks", Tag::Int(7)),
            ("stage3EndTicks", Tag::Int(3)),
            ("mana", Tag::Int(100)),
            ("manaRequired", Tag::Int(24_937)),
        ]);
        assert_eq!(
            Synced::read(&data),
            Synced {
                stage: Stage::GatherMana,
                stage_ticks: 7,
                stage3_end_ticks: 3,
                mana: 100,
                mana_required: 24_937,
            }
        );
        assert_eq!(Synced::read(&Compound::new()), Synced::default());
    }

    #[test]
    fn stages_follow_their_ordinals() {
        let stages: Vec<Stage> = (0..5).map(Stage::from_ordinal).collect();
        assert_eq!(
            stages,
            [
                Stage::Idle,
                Stage::GatherEnchants,
                Stage::GatherMana,
                Stage::DoEnchant,
                Stage::Reset,
            ]
        );
    }

    #[test]
    fn stage_ticks_count_on_from_the_last_packet() {
        let data = synced(Stage::DoEnchant, 5, 0);
        assert_eq!(data.advanced(Some(1000), 1030).stage_ticks, 35);
        assert_eq!(data.advanced(Some(1000), 990).stage_ticks, 5);
        assert_eq!(data.advanced(None, 1030).stage_ticks, 5);
    }

    #[test]
    fn the_pie_needs_a_known_cost() {
        let mut data = synced(Stage::GatherMana, 0, 0);
        data.mana_required = -1;
        assert_eq!(data.progress(), None);
        data.mana_required = 0;
        assert_eq!(data.progress(), None);
        data.mana_required = 200;
        data.mana = 50;
        assert_eq!(data.progress(), Some(0.25));
    }

    #[test]
    fn the_overlay_is_hidden_until_mana_is_gathered() {
        for stage in [Stage::Idle, Stage::GatherEnchants] {
            assert_eq!(Overlay::of(synced(stage, 50, 0), 0.0, 0.0), None);
        }
        assert_eq!(Overlay::of(synced(Stage::GatherMana, 0, 0), 0.0, 0.0), None);
        assert_eq!(Overlay::of(synced(Stage::Reset, 20, 100), 0.0, 0.0), None);
        assert_eq!(Overlay::of(synced(Stage::Reset, 25, 100), 0.0, 0.0), None);
    }

    #[test]
    fn the_overlay_fades_in_flat_while_gathering() {
        let half = Overlay::of(synced(Stage::GatherMana, 10, 0), 0.5, 0.0).unwrap();
        assert!(near(half.alpha, 0.3), "{half:?}");
        assert_eq!((half.rise, half.scale, half.degrees), (0.0, 1.0, 0.0));
        let full = Overlay::of(synced(Stage::GatherMana, 400, 0), 0.0, 0.0).unwrap();
        assert!(near(full.alpha, 0.6), "{full:?}");
    }

    #[test]
    fn the_overlay_pulses_between_two_and_four_fifths() {
        let at = |time: f64| {
            Overlay::of(synced(Stage::DoEnchant, 0, 0), 0.0, time)
                .unwrap()
                .alpha
        };
        assert!(near(at(4.0 * std::f64::consts::PI), 0.8));
        assert!(near(at(12.0 * std::f64::consts::PI), 0.4));
    }

    #[test]
    fn the_overlay_rises_shrinks_and_turns_while_enchanting() {
        let start = Overlay::of(synced(Stage::DoEnchant, 5, 0), 0.0, 0.0).unwrap();
        assert!(near(start.rise, 0.2875), "{start:?}");
        assert_eq!((start.scale, start.degrees), (1.0, -10.0));
        let middle = Overlay::of(synced(Stage::DoEnchant, 20, 0), 0.0, 0.0).unwrap();
        assert!(
            near(middle.rise, 1.15) && near(middle.scale, 0.625),
            "{middle:?}"
        );
        let reset = Overlay::of(synced(Stage::Reset, 10, 100), 0.0, 0.0).unwrap();
        assert!(
            near(reset.scale, 0.25) && near(reset.alpha, 0.3),
            "{reset:?}"
        );
        assert_eq!(reset.degrees, -220.0);
    }

    #[test]
    fn the_tint_carries_only_the_alpha() {
        let overlay = Overlay {
            alpha: 0.6,
            rise: 0.0,
            scale: 1.0,
            degrees: 0.0,
        };
        assert_eq!(overlay.argb(), 0x99FF_FFFF);
    }

    #[test]
    fn the_item_bobs_and_spins_above_the_block() {
        let (at, degrees) = item_pose(0.0);
        assert_eq!(at, [0.5, 1.475, 0.5]);
        assert_eq!(degrees, 0.0);
        let (top, _) = item_pose(5.0 * std::f64::consts::PI);
        assert!(near(top[1], 1.575), "{top:?}");
        let (_, quarter) = item_pose(10.0 * std::f64::consts::PI);
        assert!(near(quarter, 90.0), "{quarter}");
    }

    #[test]
    fn the_hud_box_sits_right_of_the_crosshair() {
        assert_eq!(hud_layout([200, 100]), ([208, 88, 232, 112], [212, 92]));
    }

    #[test]
    fn the_bounds_hold_the_turned_overlay() {
        let reach = OVERLAY_SIZE / 2.0 * std::f32::consts::SQRT_2;
        assert!(BOUNDS[0] <= 0.5 - reach && BOUNDS[3] >= 0.5 + reach);
        assert!(BOUNDS[2] <= 0.5 - reach && BOUNDS[5] >= 0.5 + reach);
    }
}
