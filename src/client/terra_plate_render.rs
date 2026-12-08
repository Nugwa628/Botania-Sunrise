//! The plate's block-entity renderer (`TerrestrialAgglomerationPlateBlockEntityRenderer`): the glowing runes while it charges (s6.md §6.3; lane s6-plate).
use std::sync::RwLock;

use mod_api::{
    self, BlockEntityPart, BlockEntitySubmitEvent, BlockPart, ClientHost, ClientReloadHost,
    ClientResourcesReloadedEvent, ClientSetupContext, ClientSetupEvent, Identifier, ModelRef,
    Registrar, RegistrationContext, StandaloneModelsEvent, TerrainModelOptions, TerrainShade,
};

use crate::content::terra_plate;
use crate::module::BotaniaModule;

/// A flat 16×16 face of `block/terra_plate_overlay`, authored in `content/s6-plate.toml`.
pub const MODEL: &str = "botania:block/terra_plate_overlay";

/// Just above the plate's 3-pixel top.
const HEIGHT: f32 = 0.1885;
const FULL_BRIGHT: u32 = 0x00F0_00F0;

static OVERLAY: RwLock<Option<ModelRef>> = RwLock::new(None);

fn resolve_overlay(host: &dyn ClientReloadHost) {
    let model = Identifier::parse(MODEL)
        .ok()
        .and_then(|id| host.render_assets().model(&id).ok());
    if let Ok(mut overlay) = OVERLAY.write() {
        *overlay = model;
    }
}

fn overlay() -> Option<ModelRef> {
    OVERLAY.read().ok().and_then(|overlay| *overlay)
}

/// The overlay's `0xAARRGGBB` at `time` client ticks: a pulse from 0.6 to 1, faded in over the first tenth of a craft.
#[must_use]
pub fn overlay_argb(completion: f32, time: f64) -> u32 {
    let fade = (completion / 0.1).clamp(0.0, 1.0);
    let alpha = (((time / 8.0).sin() + 1.0) / 5.0 + 0.6) as f32 * fade;
    ((alpha * 255.0) as u32).min(255) << 24 | 0x00FF_FFFF
}

pub struct TerraPlateRenderModule;

impl BotaniaModule for TerraPlateRenderModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let ty = r.block_entity_type_key(terra_plate::ID);
        let _ = r.block_entity_part(&ty, PlateRenderPart);
    }

    fn standalone_models(&self, _: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        event.register_model(MODEL);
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

struct PlateRenderPart;

#[mod_api::sunrise_part]
impl BlockPart for PlateRenderPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for PlateRenderPart {
    fn block_entity_submit(&self, _: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let completion = terra_plate::read(event.entity.nbt()).completion();
        if completion <= 0.0 {
            return;
        }
        let Some(model) = overlay() else {
            return;
        };
        let draw = &mut *event.draw;
        // Only `terrain_model` blends a faded standalone model.
        let mut options = TerrainModelOptions::default();
        options.shade = TerrainShade::Off;
        options.color = overlay_argb(completion, draw.animation_time());
        draw.push();
        draw.set_light(FULL_BRIGHT);
        draw.translate([0.0, HEIGHT, 0.0]);
        let _ = draw.terrain_model(model, options);
        draw.pop();
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    fn alpha(completion: f32, time: f64) -> u32 {
        overlay_argb(completion, time) >> 24
    }

    #[test]
    fn the_glow_pulses_between_six_tenths_and_full() {
        assert_eq!(alpha(1.0, 0.0), 204);
        assert!(alpha(1.0, 4.0 * PI) >= 254);
        assert_eq!(alpha(1.0, 12.0 * PI), 153);
        assert_eq!(overlay_argb(1.0, 0.0) & 0x00FF_FFFF, 0x00FF_FFFF);
    }

    #[test]
    fn the_glow_fades_in_over_the_first_tenth() {
        assert_eq!(alpha(0.0, 0.0), 0);
        assert_eq!(alpha(0.05, 0.0), 102);
        assert_eq!(alpha(0.1, 0.0), alpha(0.9, 0.0));
    }
}
