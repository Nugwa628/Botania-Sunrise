//! The spreader's block-entity renderer (`ManaSpreaderBlockEntityRenderer`): body turned to the aim, spinning core.
use std::sync::RwLock;

use mod_api::{
    self, BlockEntityPart, BlockEntitySubmitEvent, BlockPart, ClientHost, ClientReloadHost,
    ClientResourcesReloadedEvent, ClientSetupContext, ClientSetupEvent, Identifier, ModelRef,
    Registrar, RegistrationContext, StandaloneModelsEvent,
};

use crate::content::spreader::{self, KEY_ROTATION_X, KEY_ROTATION_Y};
use crate::module::BotaniaModule;
use crate::state::read_float;

/// `botania:block/mana_spreader_core`, the 5..11 cube drawn inside the body (`SpreaderBER.getCoreModel`).
pub const CORE_MODEL: &str = "botania:block/mana_spreader_core";

const CENTRE: [f32; 3] = [0.5; 3];
const UP: [f32; 3] = [0.0, 1.0, 0.0];
const EAST: [f32; 3] = [1.0, 0.0, 0.0];
const WHITE: u32 = 0xFFFF_FFFF;

/// The core model resolved for the current resources; `None` until `client_setup` or when it failed to bake.
static CORE: RwLock<Option<ModelRef>> = RwLock::new(None);

/// The core's turn in degrees and its lift in blocks at `time` client ticks (`SpreaderBER:53`, `:69–78`).
#[must_use]
pub fn core_motion(time: f64) -> (f32, f32) {
    let spin = (time % 360.0) as f32;
    let bob = (time / 20.0).sin() as f32 * 0.05;
    (spin, bob)
}

fn resolve_core(host: &dyn ClientReloadHost) {
    let model = Identifier::parse(CORE_MODEL)
        .ok()
        .and_then(|id| host.render_assets().model(&id).ok());
    if let Ok(mut core) = CORE.write() {
        *core = model;
    }
}

fn core() -> Option<ModelRef> {
    CORE.read().ok().and_then(|core| *core)
}

pub struct SpreaderRenderModule;

impl BotaniaModule for SpreaderRenderModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let ty = r.block_entity_type_key(spreader::ID);
        let _ = r.block_entity_part(&ty, SpreaderRenderPart);
    }

    fn standalone_models(&self, _: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        event.register_model(CORE_MODEL);
    }

    fn client_setup(&self, cx: &mut dyn ClientSetupContext, _: &mut ClientSetupEvent) {
        resolve_core(cx);
    }

    fn client_resources_reloaded(
        &self,
        cx: &dyn ClientReloadHost,
        _: &mut ClientResourcesReloadedEvent,
    ) {
        resolve_core(cx);
    }
}

struct SpreaderRenderPart;

#[mod_api::sunrise_part]
impl BlockPart for SpreaderRenderPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for SpreaderRenderPart {
    fn block_entity_submit(&self, _: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let nbt = event.entity.nbt();
        let (rotation_x, rotation_y) = (
            read_float(nbt, KEY_ROTATION_X),
            read_float(nbt, KEY_ROTATION_Y),
        );
        let draw = &mut *event.draw;
        draw.rotate_about(UP, rotation_x + 90.0, CENTRE);
        draw.rotate_about(EAST, rotation_y, CENTRE);
        draw.block(event.state);

        let Some(core) = core() else {
            return;
        };
        let (spin, bob) = core_motion(draw.animation_time());
        draw.push();
        draw.rotate_about(UP, spin, CENTRE);
        draw.translate([0.0, bob, 0.0]);
        let _ = draw.model(core, WHITE);
        draw.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::core_motion;

    #[test]
    fn core_turns_a_degree_a_tick_and_wraps() {
        assert_eq!(core_motion(0.0).0, 0.0);
        assert_eq!(core_motion(45.5).0, 45.5);
        assert_eq!(core_motion(370.0).0, 10.0);
    }

    #[test]
    fn core_bobs_a_twentieth_of_a_block() {
        assert_eq!(core_motion(0.0).1, 0.0);
        let top = core_motion(10.0 * std::f64::consts::PI).1;
        assert!((top - 0.05).abs() < 1e-6, "{top}");
        let bottom = core_motion(30.0 * std::f64::consts::PI).1;
        assert!((bottom + 0.05).abs() < 1e-6, "{bottom}");
    }
}
