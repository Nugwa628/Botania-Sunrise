//! Babylon weapon entity renderer (docs/slices/s10.md §3.3, §8; lane s10-king-key).
use std::sync::{Arc, OnceLock};

use mod_api::{
    AttachmentError, AttachmentKey, BlockEntityDrawContext, CubeFace, EntityRenderAttachments,
    EntityRenderState, EntityRenderer, LegacyRandomSource, RandomSource,
    RegisterEntityRenderersEvent, RegistrationContext,
};

use crate::content::relics::babylon_weapon;
use crate::module::BotaniaModule;

/// The jar's `textures/item/gate_weapon_{0..11}.png`, one per `variety`.
const WEAPON_SPRITES: [&str; 12] = [
    "botania:item/gate_weapon_0",
    "botania:item/gate_weapon_1",
    "botania:item/gate_weapon_2",
    "botania:item/gate_weapon_3",
    "botania:item/gate_weapon_4",
    "botania:item/gate_weapon_5",
    "botania:item/gate_weapon_6",
    "botania:item/gate_weapon_7",
    "botania:item/gate_weapon_8",
    "botania:item/gate_weapon_9",
    "botania:item/gate_weapon_10",
    "botania:item/gate_weapon_11",
];

/// The jar's `textures/misc/babylon.png` (`RenderHelper.BABYLON_ICON`), copied under `textures/entity/` to be stitched.
pub const RUNE_SPRITE: &str = "botania:entity/babylon";

/// How far into the charge the rune is at full size, and the weapon at full brightness.
const CHARGE_FULL: f32 = 10.0;
/// Ticks of flight over which the rune shrinks away, as a fraction a tick.
const SHRINK_PER_TICK: f32 = 0.2;
const OPAQUE_WHITE: u32 = 0xFF_FFFF;

/// The synced fields the renderer reads (`BabylonWeaponEntity`'s data parameters).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub variety: i32,
    pub charge_ticks: i32,
    pub live_ticks: i32,
    pub delay: i32,
    pub rotation: f32,
}

type LookReader =
    dyn Fn(&EntityRenderAttachments) -> Result<Option<Look>, AttachmentError> + Send + Sync;

static READER: OnceLock<Box<LookReader>> = OnceLock::new();

/// The weapon's registration hands over its synced attachment here; without it no weapon draws.
pub fn bind_look<T: Send + Sync + 'static>(key: AttachmentKey<T>, look: fn(&T) -> Look) {
    let _ = READER.set(Box::new(move |attachments| {
        Ok(attachments.get(&key)?.map(look))
    }));
}

/// The poses of one frame, as `BabylonWeaponRenderer.render` computes them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// How charged the weapon is, 0 to 10.
    pub charge: f32,
    /// `charge / 10`: the rune's brightness.
    pub charge_mul: f32,
    /// The rune's size.
    pub scale: f32,
    /// The rune's lift off the weapon, in blocks.
    pub lift: f32,
    /// The rune's turn about its own axis, in degrees.
    pub spin: f32,
}

#[must_use]
pub fn frame(look: &Look, partial: f32, age: f32, seed: i64) -> Frame {
    let live = look.live_ticks;
    let charge = CHARGE_FULL.min(live.max(look.charge_ticks) as f32 + partial);
    let charge_mul = charge / CHARGE_FULL;
    let mut random = LegacyRandomSource::new(seed);
    let lift = -0.3 + random.next_float() * 0.1;
    let mut scale = charge_mul;
    if live > look.delay {
        scale -= 1.0_f32.min(((live - look.delay) as f32 + partial) * SHRINK_PER_TICK);
    }
    scale *= 2.0;
    let spin = charge * 9.0 + age * 0.5 + random.next_float() * 360.0;
    Frame {
        charge,
        charge_mul,
        scale,
        lift,
        spin,
    }
}

/// The rune's grey stands in for its alpha, which the sprite quad cannot take.
fn rune_tint(charge_mul: f32) -> u32 {
    let level = (charge_mul.clamp(0.0, 1.0) * 255.0).round() as u32;
    level << 16 | level << 8 | level
}

struct BabylonRenderer;

impl EntityRenderer for BabylonRenderer {
    fn submit(
        &self,
        entity: &EntityRenderState,
        draw: &mut dyn BlockEntityDrawContext,
    ) -> Result<(), String> {
        let read = READER.get().ok_or("no synced weapon state is bound")?;
        let Some(attachments) = &entity.attachments else {
            return Ok(());
        };
        let look = read(attachments)
            .map_err(|error| format!("babylon weapon state: {error:?}"))?
            .unwrap_or_default();
        let sprite = usize::try_from(look.variety)
            .ok()
            .and_then(|variety| WEAPON_SPRITES.get(variety))
            .ok_or_else(|| format!("no weapon sprite for variety {}", look.variety))?;
        let frame = frame(&look, entity.partial, entity.age, i64::from(entity.id));

        draw.unlit(true);
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], look.rotation, [0.0; 3]);

        draw.push();
        draw.translate([-0.75, 0.0, 1.0]);
        draw.scale([1.5; 3]);
        draw.rotate_about([0.0, 1.0, 0.0], 90.0, [0.0; 3]);
        draw.rotate_about([0.0, 0.0, 1.0], -45.0, [0.0; 3]);
        let face = Some(CubeFace::new(sprite));
        let weapon = draw.cube(
            [0.0, 0.0, 7.5],
            [16.0, 16.0, 8.5],
            [None, None, face, face, None, None],
            OPAQUE_WHITE,
        );
        draw.pop();

        draw.rotate_about([1.0, 0.0, 0.0], -90.0, [0.0; 3]);
        draw.translate([0.0, frame.lift, 0.0]);
        draw.scale([frame.scale; 3]);
        draw.rotate_about([0.0, 1.0, 0.0], frame.spin, [0.0; 3]);
        let rune = draw.quad(
            RUNE_SPRITE,
            [
                [-1.0, 0.0, -1.0],
                [-1.0, 0.0, 1.0],
                [1.0, 0.0, 1.0],
                [1.0, 0.0, -1.0],
            ],
            [0.0, 0.0, 16.0, 16.0],
            rune_tint(frame.charge_mul),
        );
        draw.pop();

        if weapon && rune {
            Ok(())
        } else {
            Err(format!(
                "the sprites {sprite} and {RUNE_SPRITE} are not both in the atlas"
            ))
        }
    }
}

pub struct BabylonRenderModule;

impl BotaniaModule for BabylonRenderModule {
    fn register_entity_renderers(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterEntityRenderersEvent<'_>,
    ) {
        event
            .renderers
            .register(babylon_weapon::ID.to_owned(), Arc::new(BabylonRenderer));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(live: i32, charge: i32, delay: i32) -> Look {
        Look {
            variety: 3,
            charge_ticks: charge,
            live_ticks: live,
            delay,
            rotation: 0.0,
        }
    }

    #[test]
    fn there_is_a_sprite_for_each_of_the_twelve_varieties() {
        assert_eq!(WEAPON_SPRITES.len(), 12);
        for (index, sprite) in WEAPON_SPRITES.iter().enumerate() {
            assert_eq!(*sprite, format!("botania:item/gate_weapon_{index}"));
        }
    }

    #[test]
    fn the_charge_grows_with_the_larger_of_charge_and_live_ticks_up_to_ten() {
        assert_eq!(frame(&look(0, 0, 0), 0.0, 0.0, 1).charge, 0.0);
        assert_eq!(frame(&look(0, 4, 0), 0.5, 0.0, 1).charge, 4.5);
        assert_eq!(frame(&look(6, 2, 9), 0.25, 0.0, 1).charge, 6.25);
        assert_eq!(frame(&look(0, 50, 0), 0.9, 0.0, 1).charge, 10.0);
    }

    #[test]
    fn the_rune_doubles_the_charge_while_the_weapon_waits() {
        let waiting = frame(&look(0, 5, 3), 0.0, 0.0, 1);
        assert_eq!(waiting.charge_mul, 0.5);
        assert_eq!(waiting.scale, 1.0);
        let full = frame(&look(2, 40, 3), 0.0, 0.0, 1);
        assert_eq!(full.scale, 2.0);
    }

    #[test]
    fn once_flying_the_rune_shrinks_a_fifth_a_tick_to_nothing() {
        let at = |live: i32, partial: f32| frame(&look(live, 40, 3), partial, 0.0, 1).scale;
        assert_eq!(at(3, 0.0), 2.0);
        assert!((at(4, 0.0) - 1.6).abs() < 1e-5);
        assert!((at(5, 0.5) - 1.0).abs() < 1e-5);
        assert_eq!(at(8, 0.0), 0.0);
        assert_eq!(at(30, 0.7), 0.0);
    }

    #[test]
    fn the_rune_lifts_a_little_below_the_weapon_with_its_own_jitter_per_entity() {
        let first = frame(&look(0, 0, 0), 0.0, 0.0, 41).lift;
        let second = frame(&look(0, 0, 0), 0.0, 0.0, 42).lift;
        for lift in [first, second] {
            assert!((-0.3..-0.2).contains(&lift), "{lift}");
        }
        assert_ne!(first, second);
        assert_eq!(first, frame(&look(5, 7, 1), 0.3, 99.0, 41).lift);
    }

    #[test]
    fn the_rune_spins_with_the_charge_and_the_entity_s_age() {
        let a = frame(&look(0, 0, 0), 0.0, 0.0, 7);
        let b = frame(&look(0, 4, 0), 0.0, 10.0, 7);
        assert!((b.spin - a.spin - (4.0 * 9.0 + 10.0 * 0.5)).abs() < 1e-3);
    }

    #[test]
    fn the_rune_stands_in_for_its_alpha_with_grey() {
        assert_eq!(rune_tint(0.0), 0x00_0000);
        assert_eq!(rune_tint(1.0), 0xFF_FFFF);
        assert_eq!(rune_tint(0.5), 0x80_8080);
        assert_eq!(rune_tint(3.0), 0xFF_FFFF);
    }
}
