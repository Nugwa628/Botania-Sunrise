//! Client-only burst particles: the wisp and sparkle providers for the types `content::particles` registers.
use mod_api::{
    CustomParticle, ParticleBlend, ParticleExtractView, ParticleLevelView, ParticleProvider,
    ParticleQuad, ParticleSpawn, ParticleTickView, ParticleView, QuadParticleRenderState,
    RegisterParticleProvidersEvent, RegistrationContext,
};

use crate::content::particles::{SPARKLE, SparkleData, WISP, WispData, math_random};
use crate::module::BotaniaModule;

const FULL_BRIGHT: u32 = 0x00F0_00F0;

/// Both upstream render types draw additively (src alpha, one), depth test on, depth write off.
fn submit(
    p: &dyn ParticleView,
    view: &ParticleExtractView,
    half_size: f32,
    light: u32,
    out: &mut dyn QuadParticleRenderState,
) {
    let (old, now, t) = (
        p.previous_position(),
        p.position(),
        f64::from(view.partial_tick),
    );
    let [r, g, b, a] = p.rgba().map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u32);
    let mut quad = ParticleQuad::default();
    quad.layer = ParticleBlend::Additive;
    quad.center = std::array::from_fn(|i| (old[i] + (now[i] - old[i]) * t - view.camera[i]) as f32);
    quad.rotation = view.rotation;
    quad.half_size = half_size;
    quad.frame = p.sprite_index() as u32;
    quad.color = a << 24 | r << 16 | g << 8 | b;
    quad.light_coords = light;
    out.add(quad);
}

/// `FXWisp`: grows to its full size at half its life, then shrinks; full bright.
struct Wisp {
    scale: f32,
    half_life: i32,
}

impl CustomParticle for Wisp {
    // FXWisp:86–99: no gravity, so the 0.98 drag every tick and no ground slowdown.
    fn tick(&mut self, p: &mut dyn ParticleTickView, _: &dyn ParticleLevelView) {
        if !p.advance_age() {
            return;
        }
        p.move_by(p.velocity());
        p.set_velocity(p.velocity().map(|c| c * 0.98));
    }

    // FXWisp:63–69: age over half the life, mirrored past 1, times half the spawn size.
    fn extract(
        &self,
        p: &dyn ParticleView,
        view: &ParticleExtractView,
        out: &mut dyn QuadParticleRenderState,
    ) {
        let mut agescale = p.age() as f32 / self.half_life.max(1) as f32;
        if agescale > 1.0 {
            agescale = 2.0 - agescale;
        }
        submit(p, view, self.scale * agescale * 0.5, FULL_BRIGHT, out);
    }
}

struct WispProvider;

impl ParticleProvider<WispData> for WispProvider {
    // FXWisp:37–58: alpha 0.375, size (0.5..1) × 2 × size, life 28 / (0.7..1) × maxAgeMul ticks, collides.
    fn create_particle(
        &self,
        spawn: &mut ParticleSpawn<'_, WispData>,
        p: &mut dyn ParticleTickView,
    ) -> Option<Box<dyn CustomParticle>> {
        let d = *spawn.options;
        let scale = (spawn.random.next_float() * 0.5 + 0.5) * 2.0 * d.size;
        let lifetime = (28.0 / (math_random() * 0.3 + 0.7) * f64::from(d.max_age_mul)) as i32;
        p.set_velocity(spawn.velocity);
        p.set_rgba([d.r, d.g, d.b, 0.375]);
        p.set_lifetime(lifetime);
        p.set_has_physics(true);
        p.set_sprite_index(0);
        Some(Box::new(Wisp {
            scale,
            half_life: lifetime / 2,
        }))
    }
}

/// `FXSparkle`: an animated star that shrinks over `3 × m` ticks and drifts to the nearest face of its block.
struct Sparkle {
    size: f32,
}

impl CustomParticle for Sparkle {
    // FXSparkle tick: sprite from age, then (no gravity) wiggle, move, 0.908 drag, 0.7 on the ground.
    fn tick(&mut self, p: &mut dyn ParticleTickView, _: &dyn ParticleLevelView) {
        p.set_sprite_from_age();
        if !p.advance_age() {
            return;
        }
        p.set_velocity(wiggle(p.position()));
        p.move_by(p.velocity());
        let [x, y, z] = p.velocity().map(|c| c * 0.908_000_001_907_348_6);
        let ground = if p.on_ground() {
            0.699_999_988_079_071
        } else {
            1.0
        };
        p.set_velocity([x * ground, y, z * ground]);
    }

    // FXSparkle getQuadSize: size × (lifetime − age + 1) / lifetime; ordinary level light.
    fn extract(
        &self,
        p: &dyn ParticleView,
        view: &ParticleExtractView,
        out: &mut dyn QuadParticleRenderState,
    ) {
        let life = p.lifetime().max(1);
        let half = self.size * (life - p.age() + 1) as f32 / life as f32;
        submit(p, view, half, view.light_coords, out);
    }
}

/// FXSparkle.wiggleAround: head for the nearest N/S/W/E/top face; upstream skips full-block neighbours (no such fact in the particle view at the pin).
fn wiggle(at: [f64; 3]) -> [f64; 3] {
    let rel = at.map(|c| c - c.floor());
    let faces = [
        (2, -1.0, rel[2]),
        (2, 1.0, 1.0 - rel[2]),
        (0, -1.0, rel[0]),
        (0, 1.0, 1.0 - rel[0]),
        (1, 1.0, 1.0 - rel[1]),
    ];
    let (mut axis, mut sign, mut best) = (1, 1.0, f64::MAX);
    for (a, s, d) in faces {
        if d < best {
            (axis, sign, best) = (a, s, d);
        }
    }
    let speed = f64::from(sign as f32 * (math_random() as f32 * 0.05 + 0.025));
    let side = || f64::from((math_random() as f32 - math_random() as f32) * 0.1);
    let (a, b) = (side(), side());
    match axis {
        0 => [speed, a, b],
        1 => [a, speed, b],
        _ => [a, b, speed],
    }
}

struct SparkleProvider;

impl ParticleProvider<SparkleData> for SparkleProvider {
    // FXSparkle constructor: no motion, alpha 0.75, size (0.5..1) × 0.2 × size, life 3 × m, collides.
    fn create_particle(
        &self,
        spawn: &mut ParticleSpawn<'_, SparkleData>,
        p: &mut dyn ParticleTickView,
    ) -> Option<Box<dyn CustomParticle>> {
        let d = *spawn.options;
        if d.m <= 0 {
            return None;
        }
        let size = (spawn.random.next_float() * 0.5 + 0.5) * 0.2 * d.size;
        p.set_velocity([0.0; 3]);
        p.set_rgba([d.r, d.g, d.b, 0.75]);
        p.set_lifetime(3 * d.m);
        p.set_has_physics(true);
        p.set_sprite_from_age();
        Some(Box::new(Sparkle { size }))
    }
}

pub struct FxModule;

impl BotaniaModule for FxModule {
    fn register_particle_providers(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterParticleProvidersEvent<'_>,
    ) {
        if let Some(ty) = WISP.get() {
            event.providers.register_sprite_set(*ty, |_| WispProvider);
        }
        if let Some(ty) = SPARKLE.get() {
            event
                .providers
                .register_sprite_set(*ty, |_| SparkleProvider);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wiggle_heads_for_the_nearest_face() {
        let v = wiggle([0.5, 0.95, 0.5]);
        assert!(v[1] >= 0.025 && v[1] <= 0.075);
        let v = wiggle([0.02, 0.5, 0.5]);
        assert!(v[0] <= -0.025 && v[0] >= -0.075);
        assert!(v[1].abs() <= 0.1 && v[2].abs() <= 0.1);
    }
}
