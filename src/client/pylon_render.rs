//! The Mana Pylon's block-entity renderer (`PylonBlockEntityRenderer`): a turning ring and a bobbing, counter-turning crystal (s6.md §4; lane s6-pylon).
use std::sync::RwLock;

use mod_api::{
    self, BlockEntityPart, BlockEntitySubmitEvent, BlockPart, ClientHost, ClientReloadHost,
    ClientResourcesReloadedEvent, ClientSetupContext, ClientSetupEvent, Identifier,
    LegacyRandomSource, ModelRef, RandomSource, Registrar, RegistrationContext,
    StandaloneModelsEvent,
};

use crate::content::pylon;
use crate::module::BotaniaModule;

/// `ManaPylonModel`'s four plates (`platef`, `plateb`, `platel`, `plater`).
pub const RING_MODEL: &str = "botania:block/mana_pylon_ring";
/// `ManaPylonModel`'s four shards (`shardlf`, `shardrf`, `shardlb`, `shardrb`).
pub const CRYSTAL_MODEL: &str = "botania:block/mana_pylon_crystal";

const CENTRE: [f32; 3] = [0.5; 3];
const UP: [f32; 3] = [0.0, 1.0, 0.0];
const WHITE: u32 = 0xFFFF_FFFF;

/// How far the ring and the crystal have come at one `PylonBlockEntityRenderer.render` time, in the block's own frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    /// Degrees about up; upstream turns `rotateY(1.5 t)` in a frame flipped over, so it is clockwise seen from above.
    pub ring_turn: f32,
    /// Blocks: `sin(t / 20) / 17.5` in the flipped frame, so down when it is positive.
    pub crystal_lift: f32,
    /// Degrees about up: `rotateY(-t)` in the flipped frame.
    pub crystal_turn: f32,
}

/// `Vec3i.hashCode`.
#[must_use]
pub fn block_hash(pos: [i32; 3]) -> i32 {
    pos[1]
        .wrapping_add(pos[2].wrapping_mul(31))
        .wrapping_mul(31)
        .wrapping_add(pos[0])
}

/// `new Random(pos.hashCode()).nextInt(360)`: where in its turn this pylon starts.
#[must_use]
pub fn phase(pos: [i32; 3]) -> i32 {
    LegacyRandomSource::new(i64::from(block_hash(pos))).next_int_bound(360)
}

/// The motion at `time` client ticks since the pylon's own `phase` was added (`worldTime`).
#[must_use]
pub fn motion(time: f64) -> Motion {
    Motion {
        ring_turn: -((time * 1.5) % 360.0) as f32,
        crystal_lift: -((time / 20.0).sin() / 17.5) as f32,
        crystal_turn: (time % 360.0) as f32,
    }
}

/// The models the renderer draws, resolved for the current resources; a slot is `None` until `client_setup` or when it failed to bake.
#[derive(Clone, Copy, Default)]
struct Models {
    ring: Option<ModelRef>,
    crystal: Option<ModelRef>,
}

static MODELS: RwLock<Option<Models>> = RwLock::new(None);

fn resolve_models(host: &dyn ClientReloadHost) {
    let resolve = |id: &str| {
        Identifier::parse(id)
            .ok()
            .and_then(|id| host.render_assets().model(&id).ok())
    };
    let models = Models {
        ring: resolve(RING_MODEL),
        crystal: resolve(CRYSTAL_MODEL),
    };
    if let Ok(mut current) = MODELS.write() {
        *current = Some(models);
    }
}

fn models() -> Models {
    MODELS
        .read()
        .ok()
        .and_then(|models| *models)
        .unwrap_or_default()
}

pub struct PylonRenderModule;

impl BotaniaModule for PylonRenderModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let ty = r.block_entity_type_key(pylon::ID);
        let _ = r.block_entity_part(&ty, PylonRenderPart);
    }

    fn standalone_models(&self, _: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        event.register_model(RING_MODEL);
        event.register_model(CRYSTAL_MODEL);
    }

    fn client_setup(&self, cx: &mut dyn ClientSetupContext, _: &mut ClientSetupEvent) {
        resolve_models(cx);
    }

    fn client_resources_reloaded(
        &self,
        cx: &dyn ClientReloadHost,
        _: &mut ClientResourcesReloadedEvent,
    ) {
        resolve_models(cx);
    }
}

struct PylonRenderPart;

#[mod_api::sunrise_part]
impl BlockPart for PylonRenderPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for PylonRenderPart {
    fn block_entity_submit(&self, _: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let models = models();
        let draw = &mut *event.draw;
        let motion = motion(draw.animation_time() + f64::from(phase(event.pos)));
        if let Some(ring) = models.ring {
            draw.push();
            draw.rotate_about(UP, motion.ring_turn, CENTRE);
            let _ = draw.model(ring, WHITE);
            draw.pop();
        }
        if let Some(crystal) = models.crystal {
            draw.push();
            draw.translate([0.0, motion.crystal_lift, 0.0]);
            draw.rotate_about(UP, motion.crystal_turn, CENTRE);
            let _ = draw.model(crystal, WHITE);
            draw.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The manifest authors a block model for each id the renderer registers, and the item model beside them.
    #[test]
    fn the_manifest_authors_what_the_renderer_draws() {
        let manifest = include_str!("../../content/s6-pylon.toml");
        for model in [RING_MODEL, CRYSTAL_MODEL] {
            let path = model.replace("botania:block/", "assets/botania/models/block/");
            assert!(
                manifest.contains(&format!("[authored.\"{path}.json\"]")),
                "{model}"
            );
        }
        assert!(manifest.contains("[authored.\"assets/botania/models/item/mana_pylon.json\"]"));
        assert!(manifest.contains("assets/botania/textures/block/pylon_mana.png"));
    }

    #[test]
    fn the_block_hash_is_javas() {
        // Values from `java.util.Random` / `Vec3i.hashCode` run on the same positions.
        assert_eq!(block_hash([0, 0, 0]), 0);
        assert_eq!(block_hash([1, 64, -2]), 63);
        assert_eq!(block_hash([-100, 70, 250]), 242_320);
        assert_eq!(block_hash([12345, -60, -9876]), -9_480_351);
        assert_eq!(block_hash([3, 4, 5]), 4932);
    }

    #[test]
    fn the_hash_wraps_like_an_int() {
        assert_eq!(
            block_hash([i32::MAX, i32::MAX, i32::MAX]),
            i32::MAX
                .wrapping_add(i32::MAX.wrapping_mul(31))
                .wrapping_mul(31)
                .wrapping_add(i32::MAX)
        );
    }

    #[test]
    fn the_phase_is_javas_random_over_the_hash() {
        assert_eq!(phase([0, 0, 0]), 240);
        assert_eq!(phase([1, 64, -2]), 209);
        assert_eq!(phase([-100, 70, 250]), 311);
        assert_eq!(phase([12345, -60, -9876]), 321);
        assert_eq!(phase([3, 4, 5]), 17);
    }

    #[test]
    fn every_phase_is_under_a_turn() {
        for x in -20..20 {
            for z in -20..20 {
                assert!((0..360).contains(&phase([x, 64, z])));
            }
        }
    }

    #[test]
    fn at_rest_nothing_has_moved() {
        assert_eq!(
            motion(0.0),
            Motion {
                ring_turn: 0.0,
                crystal_lift: 0.0,
                crystal_turn: 0.0
            }
        );
    }

    #[test]
    fn the_ring_turns_one_and_a_half_times_the_crystal_the_other_way() {
        let m = motion(100.0);
        assert_eq!(m.ring_turn, -150.0);
        assert_eq!(m.crystal_turn, 100.0);
        let m = motion(300.0);
        assert_eq!(m.ring_turn, -90.0, "450 wraps to 90");
        assert_eq!(m.crystal_turn, 300.0);
        assert_eq!(motion(370.0).crystal_turn, 10.0);
    }

    #[test]
    fn the_crystal_bobs_a_seventeenth_and_a_half_of_a_block_each_way() {
        let down = motion(10.0 * std::f64::consts::PI).crystal_lift;
        assert!((down + 1.0 / 17.5).abs() < 1e-6, "{down}");
        let up = motion(30.0 * std::f64::consts::PI).crystal_lift;
        assert!((up - 1.0 / 17.5).abs() < 1e-6, "{up}");
        assert!(motion(1.0e6).crystal_lift.abs() <= 1.0 / 17.5 + 1e-6);
    }

    #[test]
    fn the_models_are_the_ones_the_part_registers() {
        assert_eq!(RING_MODEL, "botania:block/mana_pylon_ring");
        assert_eq!(CRYSTAL_MODEL, "botania:block/mana_pylon_crystal");
        assert_eq!(pylon::ID, "botania:mana_pylon");
    }
}
