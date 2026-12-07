//! Burst particles: the wisp trail (`ManaBurstEntity` client tick) and the impact wisps and sparkle.
use std::collections::HashMap;
use std::ops::ControlFlow;
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::{
    ClientHost, ClientTickPostEvent, Compound, CustomParticle, EntityRef, Holder, Host,
    LegacyRandomSource, LevelRef, ParticleBlend, ParticleExtractView, ParticleLevelView,
    ParticleMapCodec, ParticleProvider, ParticleQuad, ParticleRegistryView, ParticleSpawn,
    ParticleStreamCodec, ParticleTickView, ParticleType, ParticleView, QuadParticleRenderState,
    RandomSource, RegisterParticleProvidersEvent, Registrar, RegistrationContext, ServerHost, Tag,
};

use crate::content::burst::{self, BurstState};
use crate::module::BotaniaModule;
use crate::state::{compound, key};

/// `WispParticleData`'s options; `maxAgeMul` 1, `noClip` off, `gravity` 0 and `depthTest` on are fixed here.
#[derive(Debug, Clone, Copy, PartialEq, mod_api::Wire)]
pub struct WispData {
    pub size: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

/// `SparkleParticleData`'s options; `noClip`, `fake` and `corrupt` are always false here.
#[derive(Debug, Clone, Copy, PartialEq, mod_api::Wire)]
pub struct SparkleData {
    pub size: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub m: i32,
}

/// `botania:wisp`, once registered.
pub static WISP: OnceLock<ParticleType<WispData>> = OnceLock::new();

/// `botania:sparkle`, once registered.
pub static SPARKLE: OnceLock<ParticleType<SparkleData>> = OnceLock::new();

/// Upstream draws these from `Math.random()`, a stream of its own, so the port leaves the level streams alone too.
static MATH_RANDOM: LazyLock<Mutex<LegacyRandomSource>> = LazyLock::new(|| {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    Mutex::new(LegacyRandomSource::new(nanos as i64))
});

/// Each burst's trail seed by entity id, kept while the burst is in view.
static SEEDS: LazyLock<Mutex<HashMap<u32, i32>>> = LazyLock::new(Mutex::default);

/// How far from the local player the trail looks for bursts; unforced particles beyond 32 blocks are dropped anyway.
const TRAIL_RANGE: f64 = 64.0;
const FULL_BRIGHT: u32 = 0x00F0_00F0;

fn math_random() -> f64 {
    MATH_RANDOM.lock().map_or(0.5, |mut rng| rng.next_double())
}

/// `(float) (Math.random() - 0.5) * scale` on each axis.
fn jitter(scale: f32) -> [f64; 3] {
    std::array::from_fn(|_| f64::from((math_random() - 0.5) as f32 * scale))
}

fn rgb(color: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| ((color >> shift) & 0xFF) as f32 / 255.0)
}

/// The per-burst `new Random(uuid.getMostSignificantBits()).nextInt(9001)` (`Burst:431`).
#[must_use]
pub fn trail_seed(uuid_msb: i64) -> i32 {
    LegacyRandomSource::new(uuid_msb).next_int_bound(9001)
}

/// One wisp the trail adds: where, its options, its motion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrailWisp {
    pub at: [f64; 3],
    pub data: WispData,
    pub motion: [f64; 3],
}

/// `ManaBurstEntity.particles` (`Burst:382–450`) for a live burst with no lens and the subtle option off.
pub fn trail(
    now: [f64; 3],
    previous: [f64; 3],
    velocity: [f64; 3],
    state: &BurstState,
    seed: i32,
    mut random: impl FnMut() -> f64,
) -> Vec<TrailWisp> {
    const STEP: f64 = 0.095;
    let [or, og, ob] = rgb(state.color);
    let osize = state.mana as f32 / state.starting_mana as f32;
    let luminance = 0.2126 * f64::from(or) + 0.7152 * f64::from(og) + 0.0722 * f64::from(ob);
    let mut at = now;
    let diff = |at: [f64; 3]| -> [f64; 3] { std::array::from_fn(|i| previous[i] - at[i]) };
    let len = |v: [f64; 3]| v.iter().map(|c| c * c).sum::<f64>().sqrt();
    let first = diff(now);
    let norm = if len(first) < 1.0e-4 {
        [0.0; 3]
    } else {
        first.map(|c| c / len(first))
    };
    let motion = velocity.map(|c| f64::from(-c as f32 * 0.01));
    let mut wisps = Vec::new();
    let mut size;
    loop {
        let [mut r, mut g, mut b] = [or, og, ob];
        if luminance < 0.1 {
            [r, g, b] = [or, og, ob].map(|c| c + random() as f32 * 0.125);
        }
        size = osize + (random() as f32 - 0.5) * 0.065 + (f64::from(seed).sin() as f32) * 0.4;
        let data = WispData {
            size: 0.2 * size,
            r,
            g,
            b,
        };
        wisps.push(TrailWisp { at, data, motion });
        at = std::array::from_fn(|i| at[i] + norm[i] * STEP);
        if len(diff(at)) <= STEP {
            break;
        }
    }
    let end = WispData {
        size: 0.1 * size,
        r: or,
        g: og,
        b: ob,
    };
    let motion = std::array::from_fn(|_| f64::from((random() - 0.5) as f32 * 0.06));
    wisps.push(TrailWisp {
        at,
        data: end,
        motion,
    });
    wisps
}

/// A burst's impact effect at `at`, in its `color`, scaled by `size` (mana / starting mana); sent to tracking clients.
pub fn impact(host: &mut dyn ServerHost, level: LevelRef, at: [f64; 3], color: u32, size: f32) {
    let (Some(wisp), Some(sparkle)) = (WISP.get(), SPARKLE.get()) else {
        return;
    };
    let [r, g, b] = rgb(color);
    // Burst:468–471: four wisps of 0.15 × size; a zero count sends each one moving along `spread`.
    let wisp = wisp.options(WispData {
        size: 0.15 * size,
        r,
        g,
        b,
    });
    for _ in 0..4 {
        level.send_particles(host, &wisp, None, at, jitter(0.04), 1.0, 0);
    }
    // Burst:473–474: the sparkle's size is a flat 4 and its `m` 2, not scaled by the burst's mana.
    let sparkle = sparkle.options(SparkleData {
        size: 4.0,
        r,
        g,
        b,
        m: 2,
    });
    level.send_particles(host, &sparkle, None, at, [0.0; 3], 0.0, 0);
}

fn number(nbt: &Compound, name: &str) -> Result<f64, String> {
    match nbt.get(&key(name)) {
        Some(Tag::Float(bits)) => Ok(f64::from(f32::from_bits(*bits))),
        Some(Tag::Double(bits)) => Ok(f64::from_bits(*bits)),
        Some(Tag::Int(value)) => Ok(f64::from(*value)),
        _ => Err(format!("{name} is required")),
    }
}

fn float(nbt: &Compound, name: &str) -> Result<f32, String> {
    number(nbt, name).map(|value| value as f32)
}

fn wisp_codec() -> ParticleMapCodec<WispData> {
    ParticleMapCodec::new(
        |nbt, _: &ParticleRegistryView<'_>| {
            Ok(WispData {
                size: float(nbt, "size")?,
                r: float(nbt, "r")?,
                g: float(nbt, "g")?,
                b: float(nbt, "b")?,
            })
        },
        |d, _| {
            Ok(compound(vec![
                ("size", Tag::Float(d.size.to_bits())),
                ("r", Tag::Float(d.r.to_bits())),
                ("g", Tag::Float(d.g.to_bits())),
                ("b", Tag::Float(d.b.to_bits())),
            ]))
        },
    )
}

fn sparkle_codec() -> ParticleMapCodec<SparkleData> {
    ParticleMapCodec::new(
        |nbt, _: &ParticleRegistryView<'_>| {
            Ok(SparkleData {
                size: float(nbt, "size")?,
                r: float(nbt, "r")?,
                g: float(nbt, "g")?,
                b: float(nbt, "b")?,
                m: number(nbt, "m")? as i32,
            })
        },
        |d, _| {
            Ok(compound(vec![
                ("size", Tag::Float(d.size.to_bits())),
                ("r", Tag::Float(d.r.to_bits())),
                ("g", Tag::Float(d.g.to_bits())),
                ("b", Tag::Float(d.b.to_bits())),
                ("m", Tag::Int(d.m)),
            ]))
        },
    )
}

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
    // FXWisp:37–58: alpha 0.375, size (0.5..1) × 2 × size, life 28 / (0.7..1) ticks, collides.
    fn create_particle(
        &self,
        spawn: &mut ParticleSpawn<'_, WispData>,
        p: &mut dyn ParticleTickView,
    ) -> Option<Box<dyn CustomParticle>> {
        let d = *spawn.options;
        let scale = (spawn.random.next_float() * 0.5 + 0.5) * 2.0 * d.size;
        let lifetime = (28.0 / (math_random() * 0.3 + 0.7)) as i32;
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

fn is_burst(host: &dyn Host, entity: EntityRef) -> bool {
    entity
        .kind(host)
        .and_then(|kind| kind.id(host))
        .is_some_and(|id| id == burst::KIND)
}

/// The UUID's most significant half from the client replica's saved `UUID` (four ints, high first).
fn uuid_msb(host: &dyn ClientHost, entity: EntityRef) -> Option<i64> {
    match entity.client_nbt(host)?.get(&key("UUID")) {
        Some(Tag::IntArray(ints)) if ints.len() == 4 => {
            Some(i64::from(ints[0]) << 32 | i64::from(ints[1].cast_unsigned()))
        }
        _ => None,
    }
}

fn emit_trails(host: &mut dyn ClientHost, wisp: ParticleType<WispData>) {
    let Some(state_key) = burst::STATE.get() else {
        return;
    };
    let mut seeds = match SEEDS.lock() {
        Ok(seeds) => seeds,
        Err(poisoned) => poisoned.into_inner(),
    };
    let Some(player) = host.local_player().map(|p| p.entity()) else {
        seeds.clear();
        return;
    };
    let (Some(level), Some(centre)) = (player.level(&*host), player.position(&*host)) else {
        return;
    };
    let mut bursts = Vec::new();
    let reader: &dyn Host = &*host;
    let _ = level.visit_entities_in(
        reader,
        centre.map(|c| c - TRAIL_RANGE),
        centre.map(|c| c + TRAIL_RANGE),
        &mut |entity| {
            if is_burst(reader, entity) {
                bursts.push(entity);
            }
            ControlFlow::Continue(())
        },
    );
    seeds.retain(|id, _| bursts.iter().any(|b| b.id() == *id));
    for entity in bursts {
        let state = state_key.get_existing(
            &mut *host as &mut dyn Host,
            Holder::Entity(entity.id()),
            |s| s.copied(),
        );
        let Ok(Some(state)) = state else { continue };
        let (Some(now), Some(previous), Some(velocity)) = (
            entity.position(&*host),
            entity.previous_position(&*host),
            entity.delta_movement(&*host),
        ) else {
            continue;
        };
        if state.starting_mana <= 0 {
            continue;
        }
        let seed = match seeds.get(&entity.id()) {
            Some(seed) => *seed,
            None => {
                let Some(msb) = uuid_msb(&*host, entity) else {
                    continue;
                };
                *seeds.entry(entity.id()).or_insert(trail_seed(msb))
            }
        };
        for w in trail(now, previous, velocity, &state, seed, math_random) {
            host.add_particle(&wisp.options(w.data), w.at, w.motion);
        }
    }
}

pub struct FxModule;

impl BotaniaModule for FxModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = WISP.set(r.register_particle_type(
            "botania:wisp",
            false,
            wisp_codec(),
            ParticleStreamCodec::wire(),
        ));
        let _ = SPARKLE.set(r.register_particle_type(
            "botania:sparkle",
            false,
            sparkle_codec(),
            ParticleStreamCodec::wire(),
        ));
    }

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

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        if let Some(wisp) = WISP.get() {
            emit_trails(host, *wisp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(mana: i32) -> BurstState {
        BurstState {
            mana,
            starting_mana: 160,
            min_mana_loss: 60,
            loss_per_tick: 4.0,
            accumulated_loss: 0.0,
            ticks_existed: 10,
            color: 0x20FF20,
            source: [0, 64, 0],
            left_source: true,
            last_collision: None,
        }
    }

    #[test]
    fn the_seed_matches_java_util_random() {
        // java.util.Random(s).nextInt(9001) for these seeds, from a JDK.
        assert_eq!(trail_seed(0), 2964);
        assert_eq!(trail_seed(0x1234_5678_9abc_def0), 7335);
        assert_eq!(trail_seed(-1), 748);
    }

    #[test]
    fn a_trail_steps_back_every_0_095_blocks_then_adds_a_smaller_end_wisp() {
        let wisps = trail(
            [1.0, 0.0, 0.0],
            [0.5, 0.0, 0.0],
            [0.5, 0.0, 0.0],
            &state(160),
            0,
            || 0.5,
        );
        // 0.5 blocks: steps at 0, 0.095, ... 0.38 (|diff| 0.025 ends the walk), then the end wisp.
        assert_eq!(wisps.len(), 6);
        assert!((wisps[4].at[0] - 0.62).abs() < 1e-9);
        assert!((wisps[5].at[0] - 0.525).abs() < 1e-9);
        assert!((wisps[0].data.size - 0.2).abs() < 1e-6);
        assert!((wisps[5].data.size - 0.1).abs() < 1e-6);
        assert!((wisps[0].motion[0] + 0.005).abs() < 1e-6);
        assert_eq!(wisps[5].motion, [0.0; 3]);
        let [r, g, b] = rgb(0x20FF20);
        assert_eq!(
            (wisps[0].data.r, wisps[0].data.g, wisps[0].data.b),
            (r, g, b)
        );
    }

    #[test]
    fn a_still_burst_adds_one_step_and_the_end_wisp_and_dark_colours_are_lifted() {
        let mut dark = state(80);
        dark.color = 0x000000;
        let wisps = trail([0.0; 3], [0.0; 3], [0.0; 3], &dark, 0, || 1.0);
        assert_eq!(wisps.len(), 2);
        assert!((wisps[0].data.r - 0.125).abs() < 1e-6);
        assert!((wisps[0].data.size - 0.2 * (0.5 + 0.5 * 0.065)).abs() < 1e-6);
        assert_eq!(wisps[1].data.r, 0.0);
    }

    #[test]
    fn wiggle_heads_for_the_nearest_face() {
        let v = wiggle([0.5, 0.95, 0.5]);
        assert!(v[1] >= 0.025 && v[1] <= 0.075);
        let v = wiggle([0.02, 0.5, 0.5]);
        assert!(v[0] <= -0.025 && v[0] >= -0.075);
        assert!(v[1].abs() <= 0.1 && v[2].abs() <= 0.1);
    }
}
