//! Gaia Guardian entity renderer using the viewer's skin (docs/slices/s10.md §8; lane s10-guardian-render).
use std::f32::consts::PI;
use std::sync::{Arc, Mutex, PoisonError};

use mod_api::{
    BlockEntityDrawContext, ClientHost, ClientPlayerSkin, ClientTickPostEvent, EntityRenderState,
    EntityRenderer, LivingRenderState, ModelPart, RegisterEntityRenderersEvent,
    RegistrationContext,
};

use crate::module::BotaniaModule;

/// The Guardian's entity type (`botania:doppleganger`).
const ENTITY: &str = "botania:doppleganger";
const WIDE_LAYER: &str = "minecraft:player#main";
const SLIM_LAYER: &str = "minecraft:player_slim#main";
/// `LivingEntityRenderer`'s drop from the model's origin to its feet, in blocks.
const MODEL_ORIGIN_Y: f32 = 1.501;
/// Stands in for upstream's `doppleganger` shader tint (G4, row 10X2): a flat (0.6, 0.2, 0.15) multiply.
const TINT: u32 = 0x99_33_26;
/// The leg and arm swing constants of `HumanoidModel.setupAnim`.
const WALK_FREQUENCY: f32 = 0.6662;
const LEG_SWING: f32 = 1.4;
const ARM_SWING: f32 = 1.0;

/// Parts that copy the pose of the part they overlay (the 64 by 64 skin's second layer).
const OVERLAYS: [(&str, &str); 6] = [
    ("hat", "head"),
    ("jacket", "body"),
    ("left_sleeve", "left_arm"),
    ("right_sleeve", "right_arm"),
    ("left_pants", "left_leg"),
    ("right_pants", "right_leg"),
];

/// The skin the Guardian wears: the viewer's.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Skin {
    texture: String,
    slim: bool,
}

/// What the client tick last read; the renderer has no host.
struct View {
    skin: Skin,
    model: ModelPart,
}

static VIEW: Mutex<Option<View>> = Mutex::new(None);

/// The skin of `uuid` in the Tab list's skins, or `None` if the list does not hold it.
fn skin_of(skins: &[ClientPlayerSkin], uuid: u128) -> Option<Skin> {
    skins
        .iter()
        .find(|entry| entry.uuid == uuid)
        .map(|entry| Skin {
            texture: entry.skin.clone(),
            slim: entry.slim,
        })
}

/// The stock Steve or Alex sprite, for a skin the atlas does not hold.
fn default_texture(slim: bool) -> &'static str {
    if slim {
        "entity/player/slim/alex"
    } else {
        "entity/player/wide/steve"
    }
}

fn layer_name(slim: bool) -> &'static str {
    if slim { SLIM_LAYER } else { WIDE_LAYER }
}

/// `HumanoidModel.setupAnim`'s walk cycle as `[right_arm, left_arm, right_leg, left_leg]` x rotations in radians.
fn walk_swing(position: f32, speed: f32) -> [f32; 4] {
    let phase = position * WALK_FREQUENCY;
    [
        (phase + PI).cos() * 2.0 * speed * 0.5 * ARM_SWING,
        phase.cos() * 2.0 * speed * 0.5 * ARM_SWING,
        phase.cos() * LEG_SWING * speed,
        (phase + PI).cos() * LEG_SWING * speed,
    ]
}

/// `LivingEntityRenderer.setupRotations`' fall: the roll in degrees for `death_time` ticks since death.
fn death_roll(death_time: f32) -> f32 {
    if death_time <= 0.0 {
        return 0.0;
    }
    let fall = ((death_time - 1.0).max(0.0) / 20.0 * 1.6).sqrt().min(1.0);
    fall * 90.0
}

fn set_x(model: &mut ModelPart, name: &str, x_rot: f32) {
    if let Some(part) = model.get_child_mut(name) {
        part.x_rot = x_rot;
    }
}

/// Poses the head, arms and legs, then copies each onto its overlay.
fn pose(model: &mut ModelPart, living: &LivingRenderState) {
    let [right_arm, left_arm, right_leg, left_leg] =
        walk_swing(living.walk_animation_pos, living.walk_animation_speed);
    for (name, x_rot) in [
        ("right_arm", right_arm),
        ("left_arm", left_arm),
        ("right_leg", right_leg),
        ("left_leg", left_leg),
    ] {
        set_x(model, name, x_rot);
    }
    if let Some(head) = model.get_child_mut("head") {
        head.x_rot = living.x_rot.to_radians();
        head.y_rot = living.y_rot.to_radians();
    }
    for (overlay, base) in OVERLAYS {
        let Some(base) = model.get_child(base) else {
            continue;
        };
        let (rotation, position) = (
            [base.x_rot, base.y_rot, base.z_rot],
            [base.x, base.y, base.z],
        );
        if let Some(part) = model.get_child_mut(overlay) {
            part.set_rotation(rotation[0], rotation[1], rotation[2]);
            part.set_pos(position[0], position[1], position[2]);
        }
    }
}

struct GuardianRenderer;

impl GuardianRenderer {
    fn draw(
        view: &View,
        entity: &EntityRenderState,
        living: &LivingRenderState,
        draw: &mut dyn BlockEntityDrawContext,
    ) -> Result<(), String> {
        let mut model = view.model.clone();
        pose(&mut model, living);
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], 180.0 - living.body_rot, [0.0; 3]);
        let roll = death_roll(living.death_time);
        if roll != 0.0 {
            draw.rotate_about([0.0, 0.0, 1.0], roll, [0.0, entity.size[1] * 0.5, 0.0]);
        }
        draw.scale([-living.scale, -living.scale, living.scale]);
        draw.translate([0.0, -MODEL_ORIGIN_Y, 0.0]);
        let drawn = draw.model_part(&model, &view.skin.texture, TINT)
            || draw.model_part(&model, default_texture(view.skin.slim), TINT);
        draw.pop();
        if drawn {
            Ok(())
        } else {
            Err(format!(
                "neither the skin {} nor the stock skin is in the atlas",
                view.skin.texture
            ))
        }
    }
}

impl EntityRenderer for GuardianRenderer {
    fn submit(
        &self,
        entity: &EntityRenderState,
        draw: &mut dyn BlockEntityDrawContext,
    ) -> Result<(), String> {
        let living = entity.living.ok_or("the Guardian has no living frame")?;
        let guard = VIEW.lock().unwrap_or_else(PoisonError::into_inner);
        let view = guard
            .as_ref()
            .ok_or("the viewer's skin has not been read yet")?;
        Self::draw(view, entity, &living, draw)
    }
}

/// Reads the local player's skin, and bakes the matching player layer when its width changes.
fn refresh(host: &dyn ClientHost) {
    let Some(player) = host.local_player() else {
        return;
    };
    let Some(skins) = host.client_session().client_player_skins() else {
        return;
    };
    let Some(skin) = skin_of(&skins.entries, player.uuid()) else {
        return;
    };
    let mut view = VIEW.lock().unwrap_or_else(PoisonError::into_inner);
    let rebake = view.as_ref().is_none_or(|held| held.skin.slim != skin.slim);
    if rebake {
        let baked = host
            .bake_layer(layer_name(skin.slim))
            .or_else(|| host.bake_layer(WIDE_LAYER));
        *view = baked.map(|model| View { skin, model });
    } else if let Some(held) = view.as_mut() {
        held.skin = skin;
    }
}

pub struct GuardianRenderModule;

impl BotaniaModule for GuardianRenderModule {
    fn register_entity_renderers(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterEntityRenderersEvent<'_>,
    ) {
        event
            .renderers
            .register(ENTITY.to_owned(), Arc::new(GuardianRenderer));
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        refresh(&*host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries() -> Vec<ClientPlayerSkin> {
        vec![
            ClientPlayerSkin::new(1, "skins/abc".into(), false),
            ClientPlayerSkin::new(2, "entity/player/slim/alex".into(), true),
        ]
    }

    #[test]
    fn the_viewer_s_skin_is_found_by_uuid() {
        let skin = skin_of(&entries(), 2).expect("skin");
        assert_eq!(skin.texture, "entity/player/slim/alex");
        assert!(skin.slim);
        let wide = skin_of(&entries(), 1).expect("skin");
        assert_eq!((wide.texture.as_str(), wide.slim), ("skins/abc", false));
    }

    #[test]
    fn an_unlisted_viewer_has_no_skin() {
        assert_eq!(skin_of(&entries(), 3), None);
        assert_eq!(skin_of(&[], 1), None);
    }

    #[test]
    fn the_stock_fallback_matches_the_arm_width() {
        assert_eq!(default_texture(false), "entity/player/wide/steve");
        assert_eq!(default_texture(true), "entity/player/slim/alex");
        assert_eq!(layer_name(false), "minecraft:player#main");
        assert_eq!(layer_name(true), "minecraft:player_slim#main");
    }

    #[test]
    fn standing_still_swings_nothing() {
        assert_eq!(walk_swing(3.0, 0.0), [0.0; 4]);
    }

    #[test]
    fn arms_and_legs_swing_opposite_each_other() {
        let [right_arm, left_arm, right_leg, left_leg] = walk_swing(0.0, 1.0);
        assert!((left_arm - 1.0).abs() < 1e-6 && (right_arm + 1.0).abs() < 1e-6);
        assert!((right_leg - 1.4).abs() < 1e-6 && (left_leg + 1.4).abs() < 1e-6);
        assert!(left_arm * right_leg > 0.0 && right_arm * left_leg > 0.0);
    }

    #[test]
    fn the_fall_is_zero_alive_and_ninety_degrees_by_the_end() {
        assert_eq!(death_roll(0.0), 0.0);
        assert_eq!(death_roll(1.0), 0.0);
        assert!(death_roll(5.0) > 0.0 && death_roll(5.0) < 90.0);
        assert_eq!(death_roll(20.0), 90.0);
        assert_eq!(death_roll(400.0), 90.0);
    }

    #[test]
    fn the_tint_is_the_spec_s_flat_multiply() {
        let channel = |shift: u32| f32::from((TINT >> shift & 0xFF) as u8) / 255.0;
        assert!((channel(16) - 0.6).abs() < 0.01);
        assert!((channel(8) - 0.2).abs() < 0.01);
        assert!((channel(0) - 0.15).abs() < 0.01);
    }
}
