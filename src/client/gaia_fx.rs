//! Gaia Guardian client particles, arena ring and boss music (docs/slices/s10.md §2.5, §8; lane s10-gaia-client).
use std::ops::ControlFlow;
use std::sync::{Mutex, PoisonError};

use mod_api::{
    ClientHost, ClientTickPostEvent, EntityRef, Host, LevelRef, Music, MusicEvent, ParticleOptions,
};

use crate::content::gaia::{Arena, guardian, landmine, missile};
use crate::content::particles::{SPARKLE, SparkleData, WISP, WispData, math_random};
use crate::module::BotaniaModule;

/// `GaiaGuardianEntity.ARENA_RANGE`: the ring's radius.
const RING_RADIUS: f64 = 12.0;
/// `getPlayersAround`: the player box is the source's centre plus or minus this on every axis.
const PLAYER_BOX: f64 = 15.0;
/// How far from the local player a Guardian, mine or missile is looked for each tick.
const SCAN: f64 = 48.0;
/// `GaiaGuardianEntity.PYLON_LOCATIONS`.
const PYLONS: [[i32; 3]; 4] = [[4, 1, 4], [4, 1, -4], [-4, 1, 4], [-4, 1, -4]];
/// The pylon channel shows while the spawn phase's `invulTime` is above this.
const CHANNEL_MIN_INVUL: i32 = 10;
/// The Guardian is the zombie's 1.95 tall (§2.1), so `fromEntityCenter` is half of it above its feet.
const GUARDIAN_HALF_HEIGHT: f64 = 0.975;
/// `MagicLandmineEntity`'s width is 5, so its wisps spread over half of it either side.
const MINE_HALF_WIDTH: f64 = 2.5;
const MINE_BURST_TICK: i32 = 55;
/// `MagicMissileEntity`'s trail step.
const TRAIL_STEP: f64 = 0.05;

const MUSIC_NORMAL: &str = "botania:music.gaia1";
const MUSIC_HARD: &str = "botania:music.gaia2";

/// One particle a tick adds: `Level.addParticle(options, at, velocity)`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fx<T> {
    data: T,
    at: [f64; 3],
    velocity: [f64; 3],
}

type Wisp = Fx<WispData>;
type Sparkle = Fx<SparkleData>;

/// `(float) (Math.random() - 0.5) * scale`.
fn spread(random: f64, scale: f32) -> f64 {
    f64::from((random - 0.5) as f32 * scale)
}

fn wisp(size: f32, [r, g, b]: [f32; 3], at: [f64; 3], velocity: [f64; 3]) -> Wisp {
    Fx {
        data: WispData::new(size, r, g, b),
        at,
        velocity,
    }
}

/// `GaiaGuardianEntity.particles` first loop: every 8 degrees a wisp on the arena's edge.
fn ring(source: [i32; 3], mut random: impl FnMut() -> f64) -> Vec<Wisp> {
    (0..360)
        .step_by(8)
        .map(|degrees| {
            let angle = f64::from(degrees as f32 * std::f32::consts::PI / 180.0);
            let at = [
                f64::from(source[0]) + 0.5 - angle.cos() * RING_RADIUS,
                f64::from(source[1]) + 0.5,
                f64::from(source[2]) + 0.5 - angle.sin() * RING_RADIUS,
            ];
            let velocity = [
                spread(random(), 0.15),
                spread(random(), 0.35),
                spread(random(), 0.15),
            ];
            wisp(0.5, [0.6, 0.0, 0.2], at, velocity)
        })
        .collect()
}

/// `GaiaGuardianEntity.particles` second loop: while it spawns, each pylon's wisps circle and flow into the Guardian.
fn channel(
    source: [i32; 3],
    centre: [f64; 3],
    tick: i32,
    mut random: impl FnMut() -> f64,
) -> Vec<Wisp> {
    let angle = f64::from(tick) / 5.0;
    let mut wisps = Vec::with_capacity(PYLONS.len() * 2);
    for offset in PYLONS {
        let pylon: [i32; 3] = std::array::from_fn(|i| source[i] + offset[i]);
        let radius = f64::from(0.75_f32 + random() as f32 * 0.05);
        let at = [
            f64::from(pylon[0]) + 0.5 + angle.cos() * radius,
            f64::from(pylon[1]),
            f64::from(pylon[2]) + 0.5 + angle.sin() * radius,
        ];
        let flow: [f64; 3] =
            std::array::from_fn(|i| f64::from(((centre[i] - at[i]) * 0.04) as f32));
        let colour = [
            0.7 + random() as f32 * 0.3,
            random() as f32 * 0.3,
            0.7 + random() as f32 * 0.3,
        ];
        let rise = f64::from(0.075_f32 + random() as f32 * 0.015);
        let size = 0.25 + random() as f32 * 0.1;
        wisps.push(wisp(size, colour, at, [0.0, rise, 0.0]));
        wisps.push(wisp(0.4, colour, at, flow));
    }
    wisps
}

/// `MagicLandmineEntity.tick`: six violet wisps rise over its footprint.
fn mine_idle(at: [f64; 3], mut random: impl FnMut() -> f64) -> Vec<Wisp> {
    (0..6)
        .map(|_| {
            let x = at[0] - MINE_HALF_WIDTH + random() * MINE_HALF_WIDTH * 2.0;
            let z = at[2] - MINE_HALF_WIDTH + random() * MINE_HALF_WIDTH * 2.0;
            wisp(0.4, [0.2, 0.0, 0.2], [x, at[1], z], [0.0, 0.015, 0.0])
        })
        .collect()
}

/// `MagicLandmineEntity.tick` once it has stood 55 ticks: 25 green wisps burst a block above it.
fn mine_burst(at: [f64; 3], mut random: impl FnMut() -> f64) -> Vec<Wisp> {
    (0..25)
        .map(|_| {
            let velocity = std::array::from_fn(|_| spread(random(), 0.35));
            wisp(0.5, [0.2, 0.4, 0.2], [at[0], at[1] + 1.0, at[2]], velocity)
        })
        .collect()
}

/// `MagicMissileEntity.tick`: a sparkle every 0.05 blocks from last tick's place to this one, and a jittered extra at random.
fn trail(
    previous: [f64; 3],
    now: [f64; 3],
    evil: bool,
    mut random: impl FnMut() -> f64,
) -> Vec<Sparkle> {
    let delta: [f64; 3] = std::array::from_fn(|i| now[i] - previous[i]);
    let length = delta.iter().map(|c| c * c).sum::<f64>().sqrt();
    // Vec3.normalize answers zero below 1.0E-5, which makes the count NaN and the loop empty.
    if length < 1.0e-5 {
        return Vec::new();
    }
    let step = delta.map(|c| c / length * TRAIL_STEP);
    let count = (length / TRAIL_STEP) as i32;
    let green = if evil { 0.0 } else { 0.4 };
    let data = SparkleData {
        size: 0.8,
        r: 1.0,
        g: green,
        b: 1.0,
        m: 2,
    };
    let mut at = previous;
    let mut sparkles = Vec::new();
    for _ in 0..count {
        sparkles.push(Fx {
            data,
            at,
            velocity: [0.0; 3],
        });
        if (random() * f64::from(count)) as i32 <= 1 {
            let jittered = std::array::from_fn(|i| at[i] + (random() - 0.5) * 0.4);
            sparkles.push(Fx {
                data,
                at: jittered,
                velocity: [0.0; 3],
            });
        }
        at = std::array::from_fn(|i| at[i] + step[i]);
    }
    sparkles
}

/// `DopplegangerMusic`: Guardian I plays `gaia1`, hard mode `gaia2`.
fn track(hard: bool) -> &'static str {
    if hard { MUSIC_HARD } else { MUSIC_NORMAL }
}

/// Whether `at` is in `getPlayersAround`'s box for `arena`.
fn in_player_box(arena: Arena, at: [f64; 3]) -> bool {
    arena
        .source
        .iter()
        .zip(at)
        .all(|(&source, c)| (c - (f64::from(source) + 0.5)).abs() <= PLAYER_BOX)
}

enum Thing {
    Guardian { arena: Arena, invul: i32 },
    Mine,
    Missile { evil: bool },
}

/// The arenas the last tick's scan found; `music` has no mutable host to read the synced state with.
static ARENAS: Mutex<Vec<Arena>> = Mutex::new(Vec::new());

fn classify(host: &mut dyn Host, entity: EntityRef) -> Option<Thing> {
    if guardian::is_guardian(&*host, entity) {
        let state = guardian::state(host, entity)?;
        return Some(Thing::Guardian {
            arena: state.arena(),
            invul: state.invul_time,
        });
    }
    let kind = entity.kind(&*host)?;
    let name = kind.id(&*host)?;
    match &*name {
        landmine::ID => Some(Thing::Mine),
        missile::ID => Some(Thing::Missile {
            evil: missile::is_evil(host, entity),
        }),
        _ => None,
    }
}

/// Every Guardian, mine and missile within [`SCAN`] of `around`.
fn scan(host: &mut dyn Host, level: LevelRef, around: [f64; 3]) -> Vec<(EntityRef, Thing)> {
    let min = around.map(|c| c - SCAN);
    let max = around.map(|c| c + SCAN);
    let mut entities = Vec::new();
    let _ = level.visit_entities_in(&*host, min, max, &mut |entity| {
        entities.push(entity);
        ControlFlow::Continue(())
    });
    entities
        .into_iter()
        .filter_map(|entity| classify(host, entity).map(|thing| (entity, thing)))
        .collect()
}

fn local(host: &dyn ClientHost) -> Option<(LevelRef, [f64; 3])> {
    let player = host.local_player()?;
    let level = player.level(host)?;
    Some((level, player.body(host)?.entity().position(host)?))
}

fn add_wisps(host: &mut dyn ClientHost, wisps: Vec<Wisp>) {
    let Some(kind) = WISP.get() else { return };
    for fx in wisps {
        host.add_particle(&kind.options(fx.data), fx.at, fx.velocity);
    }
}

fn add_sparkles(host: &mut dyn ClientHost, sparkles: Vec<Sparkle>) {
    let Some(kind) = SPARKLE.get() else { return };
    for fx in sparkles {
        let options: ParticleOptions = kind.options(fx.data);
        host.add_particle(&options, fx.at, fx.velocity);
    }
}

pub struct GaiaFxModule;

impl BotaniaModule for GaiaFxModule {
    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        let Some((level, at)) = local(host) else {
            return;
        };
        let things = scan(host, level, at);
        *ARENAS.lock().unwrap_or_else(PoisonError::into_inner) = things
            .iter()
            .filter_map(|(_, thing)| match thing {
                Thing::Guardian { arena, .. } => Some(*arena),
                _ => None,
            })
            .collect();
        for (entity, thing) in things {
            let Some(position) = entity.position(host) else {
                continue;
            };
            match thing {
                Thing::Guardian { arena, invul } => {
                    add_wisps(host, ring(arena.source, math_random));
                    if invul > CHANNEL_MIN_INVUL {
                        let tick = entity.tick_count(host).unwrap_or(0);
                        let centre = [
                            position[0],
                            position[1] + GUARDIAN_HALF_HEIGHT - 0.2,
                            position[2],
                        ];
                        add_wisps(host, channel(arena.source, centre, tick, math_random));
                    }
                }
                Thing::Mine => {
                    add_wisps(host, mine_idle(position, math_random));
                    if entity.tick_count(host).unwrap_or(0) >= MINE_BURST_TICK {
                        add_wisps(host, mine_burst(position, math_random));
                    }
                }
                Thing::Missile { evil } => {
                    let previous = entity.previous_position(host).unwrap_or(position);
                    add_sparkles(host, trail(previous, position, evil, math_random));
                }
            }
        }
    }

    fn music(&self, host: &dyn ClientHost, event: &mut MusicEvent<'_>) {
        let Some((_, at)) = local(host) else {
            return;
        };
        let arena = ARENAS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .copied()
            .find(|arena| in_player_box(*arena, at));
        if let Some(arena) = arena {
            *event.music = Some(Music::new(track(arena.hard), 0, 0, true));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counter() -> impl FnMut() -> f64 {
        let mut n = 0.0_f64;
        move || {
            n = (n + 0.137) % 1.0;
            n
        }
    }

    #[test]
    fn the_ring_has_45_wisps_on_the_edge() {
        let wisps = ring([10, 64, -20], counter());
        assert_eq!(wisps.len(), 45);
        for w in &wisps {
            let (dx, dz) = (w.at[0] - 10.5, w.at[2] + 19.5);
            assert!((dx.hypot(dz) - RING_RADIUS).abs() < 1e-6);
            assert_eq!(w.at[1], 64.5);
            assert_eq!(
                (w.data.size, w.data.r, w.data.g, w.data.b),
                (0.5, 0.6, 0.0, 0.2)
            );
        }
        // 0 degrees is the -x edge, 90 the -z edge.
        assert!((wisps[0].at[0] - (10.5 - RING_RADIUS)).abs() < 1e-6);
        assert!((wisps[0].at[2] + 19.5).abs() < 1e-6);
    }

    #[test]
    fn ring_motion_spreads_in_the_jar_ranges() {
        for w in ring([0, 0, 0], counter()) {
            assert!(w.velocity[0].abs() <= 0.075 && w.velocity[2].abs() <= 0.075);
            assert!(w.velocity[1].abs() <= 0.175);
        }
    }

    #[test]
    fn the_channel_flows_from_each_pylon_to_the_guardian() {
        let centre = [0.5, 66.0, 0.5];
        let wisps = channel([0, 64, 0], centre, 20, counter());
        assert_eq!(wisps.len(), 8);
        for pair in wisps.chunks(2) {
            let [rise, flow] = pair else { panic!() };
            assert_eq!(rise.at, flow.at);
            assert_eq!(rise.velocity[0], 0.0);
            assert!((0.075..=0.09).contains(&rise.velocity[1]));
            assert_eq!(flow.data.size, 0.4);
            assert_eq!(
                (rise.data.r, rise.data.g, rise.data.b),
                (flow.data.r, flow.data.g, flow.data.b)
            );
            for (axis, &c) in centre.iter().enumerate() {
                let want = (c - flow.at[axis]) * 0.04;
                assert!((flow.velocity[axis] - want).abs() < 1e-6);
            }
            let (dx, dz) = (rise.at[0] - 0.5, rise.at[2] - 0.5);
            assert!((4.0 * 2f64.sqrt() - 1.0..=4.0 * 2f64.sqrt() + 1.0).contains(&dx.hypot(dz)));
            assert_eq!(rise.at[1], 65.0);
        }
    }

    #[test]
    fn the_mine_idles_with_six_violet_wisps_over_its_footprint() {
        let wisps = mine_idle([100.0, 64.0, 100.0], counter());
        assert_eq!(wisps.len(), 6);
        for w in wisps {
            assert!((97.5..=102.5).contains(&w.at[0]) && (97.5..=102.5).contains(&w.at[2]));
            assert_eq!(w.at[1], 64.0);
            assert_eq!(w.velocity, [0.0, 0.015, 0.0]);
            assert_eq!(
                (w.data.size, w.data.r, w.data.g, w.data.b),
                (0.4, 0.2, 0.0, 0.2)
            );
        }
    }

    #[test]
    fn the_mine_bursts_with_25_green_wisps_above_it() {
        let wisps = mine_burst([1.0, 2.0, 3.0], counter());
        assert_eq!(wisps.len(), 25);
        for w in wisps {
            assert_eq!(w.at, [1.0, 3.0, 3.0]);
            assert!(w.velocity.iter().all(|v| v.abs() <= 0.175));
            assert_eq!(
                (w.data.size, w.data.r, w.data.g, w.data.b),
                (0.5, 0.2, 0.4, 0.2)
            );
        }
    }

    #[test]
    fn the_trail_steps_every_twentieth_of_a_block() {
        let sparkles = trail([0.0; 3], [1.0, 0.0, 0.0], false, || 0.99);
        assert_eq!(sparkles.len(), 20);
        for (i, s) in sparkles.iter().enumerate() {
            assert!((s.at[0] - i as f64 * 0.05).abs() < 1e-9);
            assert_eq!(
                (s.data.size, s.data.r, s.data.g, s.data.b, s.data.m),
                (0.8, 1.0, 0.4, 1.0, 2)
            );
        }
    }

    #[test]
    fn the_trail_adds_a_jittered_sparkle_when_the_roll_is_low() {
        let sparkles = trail([0.0; 3], [1.0, 0.0, 0.0], false, || 0.0);
        assert_eq!(sparkles.len(), 40);
        assert!((sparkles[1].at[0] + 0.2).abs() < 1e-9);
    }

    #[test]
    fn an_evil_trail_is_magenta_and_a_still_missile_leaves_none() {
        let sparkles = trail([0.0; 3], [0.0, 0.5, 0.0], true, || 0.99);
        assert!(sparkles.iter().all(|s| s.data.g == 0.0));
        assert!(trail([1.0; 3], [1.0; 3], false, || 0.5).is_empty());
    }

    #[test]
    fn hard_mode_plays_the_second_track() {
        assert_eq!(track(false), "botania:music.gaia1");
        assert_eq!(track(true), "botania:music.gaia2");
    }

    #[test]
    fn the_player_box_is_the_sources_centre_plus_or_minus_fifteen() {
        let arena = Arena {
            source: [0, 64, 0],
            hard: false,
        };
        assert!(in_player_box(arena, [15.5, 64.0, -14.5]));
        assert!(!in_player_box(arena, [15.6, 64.0, 0.0]));
        assert!(!in_player_box(arena, [0.0, 80.0, 0.0]));
    }

    #[test]
    fn pylon_offsets_match_the_ritual() {
        assert_eq!(PYLONS.len(), 4);
        assert!(
            PYLONS
                .iter()
                .all(|p| p[0].abs() == 4 && p[1] == 1 && p[2].abs() == 4)
        );
    }
}
