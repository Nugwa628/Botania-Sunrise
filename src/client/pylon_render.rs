//! The pylons' block-entity renderer (`PylonBlockEntityRenderer`): a turning ring and a bobbing, counter-turning crystal (s6.md §4, s8.md §3.1).
use std::sync::RwLock;

use mod_api::{
    self, BlockEntityPart, BlockEntitySubmitEvent, BlockPart, ClientHost, ClientReloadHost,
    ClientResourcesReloadedEvent, ClientSetupContext, ClientSetupEvent, Identifier,
    LegacyRandomSource, ModelRef, RandomSource, Registrar, RegistrationContext,
    StandaloneModelsEvent,
};

use crate::content::pylon::{self, PylonVariant, block_hash};
use crate::module::BotaniaModule;

/// `ManaPylonModel`'s four plates (`platef`, `plateb`, `platel`, `plater`).
pub const RING_MODEL: &str = "botania:block/mana_pylon_ring";
/// `ManaPylonModel`'s four shards (`shardlf`, `shardrf`, `shardlb`, `shardrb`).
pub const CRYSTAL_MODEL: &str = "botania:block/mana_pylon_crystal";
/// `NaturaPylonModel`'s four wider plates.
pub const NATURA_RING_MODEL: &str = "botania:block/natura_pylon_ring";
/// `NaturaPylonModel`'s eight shards, a top and a bottom half of each.
pub const NATURA_CRYSTAL_MODEL: &str = "botania:block/natura_pylon_crystal";
/// `GaiaPylonModel`'s ring plates.
pub const GAIA_RING_MODEL: &str = "botania:block/gaia_pylon_ring";
/// `GaiaPylonModel`'s crystal shards.
pub const GAIA_CRYSTAL_MODEL: &str = "botania:block/gaia_pylon_crystal";

/// The ring and crystal model ids of `variant`.
#[must_use]
pub const fn model_ids(variant: PylonVariant) -> [&'static str; 2] {
    match variant {
        PylonVariant::Mana => [RING_MODEL, CRYSTAL_MODEL],
        PylonVariant::Natura => [NATURA_RING_MODEL, NATURA_CRYSTAL_MODEL],
        PylonVariant::Gaia => [GAIA_RING_MODEL, GAIA_CRYSTAL_MODEL],
    }
}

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

/// One variant's models; a slot is `None` until `client_setup` or when it failed to bake.
#[derive(Clone, Copy, Default)]
struct Models {
    ring: Option<ModelRef>,
    crystal: Option<ModelRef>,
}

/// In `PylonVariant::ALL` order.
static MODELS: RwLock<[Models; 3]> = RwLock::new(
    [Models {
        ring: None,
        crystal: None,
    }; 3],
);

fn resolve_models(host: &dyn ClientReloadHost) {
    let resolve = |id: &str| {
        Identifier::parse(id)
            .ok()
            .and_then(|id| host.render_assets().model(&id).ok())
    };
    let models = PylonVariant::ALL.map(|variant| {
        let [ring, crystal] = model_ids(variant).map(resolve);
        Models { ring, crystal }
    });
    if let Ok(mut current) = MODELS.write() {
        *current = models;
    }
}

fn models(variant: PylonVariant) -> Models {
    MODELS
        .read()
        .map(|models| models[variant as usize])
        .unwrap_or_default()
}

pub struct PylonRenderModule;

impl BotaniaModule for PylonRenderModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        // Both pylon blocks share the `botania:mana_pylon` block entity type.
        let ty = r.block_entity_type_key(pylon::ID);
        let _ = r.block_entity_part(&ty, PylonRenderPart);
    }

    fn standalone_models(&self, _: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        for model in PylonVariant::ALL.into_iter().flat_map(model_ids) {
            event.register_model(model);
        }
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
    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let Some(variant) = event
            .state
            .block()
            .id(host)
            .and_then(PylonVariant::from_block_id)
        else {
            return;
        };
        let models = models(variant);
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

    /// Each manifest authors a block model for each id the renderer registers, and the item model beside them.
    #[test]
    fn the_manifests_author_what_the_renderer_draws() {
        for (variant, texture, manifest) in [
            (
                PylonVariant::Mana,
                "assets/botania/textures/block/pylon_mana.png",
                include_str!("../../content/s6-pylon.toml"),
            ),
            (
                PylonVariant::Natura,
                "assets/botania/textures/block/pylon_natura.png",
                include_str!("../../content/s8-pylon.toml"),
            ),
            (
                PylonVariant::Gaia,
                "assets/botania/textures/block/pylon_gaia.png",
                include_str!("../../content/s10-pylon.toml"),
            ),
        ] {
            assert!(manifest.contains(texture), "{texture}");
            for model in model_ids(variant) {
                let path = model.replace("botania:block/", "assets/botania/models/block/");
                assert!(
                    manifest.contains(&format!("[authored.\"{path}.json\"]")),
                    "{model}"
                );
            }
            let name = variant.block_id().trim_start_matches("botania:");
            assert!(manifest.contains(&format!(
                "[authored.\"assets/botania/models/item/{name}.json\"]"
            )));
        }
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
    fn each_variant_draws_its_own_models() {
        assert_eq!(
            PylonVariant::ALL.map(model_ids),
            [
                [
                    "botania:block/mana_pylon_ring",
                    "botania:block/mana_pylon_crystal"
                ],
                [
                    "botania:block/natura_pylon_ring",
                    "botania:block/natura_pylon_crystal"
                ],
                [
                    "botania:block/gaia_pylon_ring",
                    "botania:block/gaia_pylon_crystal"
                ],
            ]
        );
        for (slot, variant) in PylonVariant::ALL.into_iter().enumerate() {
            assert_eq!(variant as usize, slot);
        }
    }
}
