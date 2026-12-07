//! The burst's renderer: draws no model, and feeds the wisp trail (`ManaBurstEntity.particles`) once per client tick.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use mod_api::{
    BlockEntityDrawContext, ClientHost, ClientTickPostEvent, EntityRenderState, EntityRenderer,
    RegisterEntityRenderersEvent, RegistrationContext,
};

use crate::client::fx::{self, WISP};
use crate::content::burst::{self, BurstState};
use crate::module::BotaniaModule;
use crate::runtime;

/// A track not seen for this many client ticks is dropped; one seen again after it starts a fresh trail.
const TRACK_TICKS: u64 = 20;

/// Two client ticks apart at most, a burst's last emitted point is where this tick's trail walks back to.
const JOIN_TICKS: u64 = 2;

/// What the trail did, summed over its client ticks; `/botania trail` shows it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TrailStats {
    /// Client ticks the trail ran.
    pub ticks: u64,
    /// Renderer calls for a burst (once per burst per frame in view).
    pub frames: u64,
    /// Renderer calls whose synced attachment snapshot was missing or stale.
    pub stale: u64,
    /// Bursts the tick emitted for, once per tick each.
    pub bursts: u64,
    /// Bursts skipped for want of their synced state.
    pub no_state: u64,
    /// Bursts skipped for want of their synced trail seed.
    pub no_seed: u64,
    /// Wisps submitted, and those the client refused.
    pub wisps: u64,
    pub refused: u64,
}

impl TrailStats {
    fn add(&mut self, other: &Self) {
        self.ticks += other.ticks;
        self.frames += other.frames;
        self.stale += other.stale;
        self.bursts += other.bursts;
        self.no_state += other.no_state;
        self.no_seed += other.no_seed;
        self.wisps += other.wisps;
        self.refused += other.refused;
    }
}

/// The latest frame's view of one burst: where it was drawn, at which partial tick, its facing and synced fields.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sighting {
    position: [f64; 3],
    partial: f32,
    yaw: f32,
    pitch: f32,
    state: Option<BurstState>,
    seed: Option<i32>,
}

/// Where a burst's last emitted trail ended: the drawn point it came from, the tick end it stood for, and when.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Track {
    seen: [f64; 3],
    now: [f64; 3],
    tick: u64,
}

#[derive(Default)]
struct TrailState {
    stats: TrailStats,
    sightings: HashMap<u32, Sighting>,
    tracks: HashMap<u32, Track>,
    tick: u64,
}

static TRAIL: LazyLock<Mutex<TrailState>> = LazyLock::new(Mutex::default);

fn trail_state() -> MutexGuard<'static, TrailState> {
    TRAIL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The trail's totals so far in this process (a single-player game shares it with its server).
#[must_use]
pub fn trail_stats() -> TrailStats {
    trail_state().stats
}

/// A burst's velocity from its facing, as its server tick derives it (`runtime::aim_away_from`).
fn velocity(yaw: f32, pitch: f32) -> [f64; 3] {
    runtime::burst_velocity(runtime::aim_away_from(yaw, pitch))
}

/// The burst's tick end and start (`getX`, `xo`) from a frame at `partial`; one drawn where it was last has not moved.
fn tick_ends(
    seen: [f64; 3],
    partial: f32,
    velocity: [f64; 3],
    last: Option<Track>,
) -> ([f64; 3], [f64; 3]) {
    if let Some(last) = last
        && last.seen == seen
    {
        return (last.now, last.now);
    }
    let rest = f64::from(1.0 - partial.clamp(0.0, 1.0));
    let now: [f64; 3] = std::array::from_fn(|i| seen[i] + velocity[i] * rest);
    let previous = last.map_or_else(|| std::array::from_fn(|i| now[i] - velocity[i]), |l| l.now);
    (now, previous)
}

/// The renderer: draws nothing (upstream's `NoopRenderer`) and notes the burst for the next client tick's trail.
struct BurstTrailRenderer;

impl EntityRenderer for BurstTrailRenderer {
    fn submit(
        &self,
        entity: &EntityRenderState,
        _: &mut dyn BlockEntityDrawContext,
    ) -> Result<(), String> {
        let attachments = entity.attachments.as_ref();
        let state = burst::STATE
            .get()
            .zip(attachments)
            .map(|(key, a)| a.get(key).map(|s| s.copied()));
        let seed = burst::TRAIL_SEED
            .get()
            .zip(attachments)
            .map(|(key, a)| a.get(key).map(|s| s.copied()));
        let stale = !matches!((&state, &seed), (Some(Ok(_)), Some(Ok(_))));
        let sighting = Sighting {
            position: entity.position,
            partial: entity.partial,
            yaw: entity.yaw,
            pitch: entity.pitch,
            state: state.and_then(Result::ok).flatten(),
            seed: seed.and_then(Result::ok).flatten(),
        };
        let mut trail = trail_state();
        trail.stats.frames += 1;
        trail.stats.stale += u64::from(stale);
        trail.sightings.insert(entity.id, sighting);
        Ok(())
    }
}

/// One client tick: the trail of every burst a frame saw since the last tick, then forget tracks gone quiet.
fn emit_trails(host: &mut dyn ClientHost) {
    let Some(wisp) = WISP.get().copied() else {
        return;
    };
    let (sightings, tracks, tick) = {
        let mut trail = trail_state();
        trail.tick += 1;
        let tick = trail.tick;
        trail.tracks.retain(|_, t| tick - t.tick <= TRACK_TICKS);
        (
            std::mem::take(&mut trail.sightings),
            trail.tracks.clone(),
            tick,
        )
    };
    let mut stats = TrailStats {
        ticks: 1,
        ..TrailStats::default()
    };
    let mut ended = Vec::new();
    for (id, s) in sightings {
        stats.bursts += 1;
        let Some(state) = s.state.filter(|s| s.starting_mana > 0) else {
            stats.no_state += 1;
            continue;
        };
        let Some(seed) = s.seed else {
            stats.no_seed += 1;
            continue;
        };
        let v = velocity(s.yaw, s.pitch);
        let last = tracks
            .get(&id)
            .copied()
            .filter(|t| tick - t.tick <= JOIN_TICKS);
        let (now, previous) = tick_ends(s.position, s.partial, v, last);
        for w in fx::trail(now, previous, v, &state, seed, fx::math_random) {
            if host.add_particle(&wisp.options(w.data), w.at, w.motion) {
                stats.wisps += 1;
            } else {
                stats.refused += 1;
            }
        }
        ended.push((
            id,
            Track {
                seen: s.position,
                now,
                tick,
            },
        ));
    }
    let mut trail = trail_state();
    trail.tracks.extend(ended);
    trail.stats.add(&stats);
}

pub struct BurstFxModule;

impl BotaniaModule for BurstFxModule {
    fn register_entity_renderers(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterEntityRenderersEvent<'_>,
    ) {
        event
            .renderers
            .register(burst::KIND.to_owned(), Arc::new(BurstTrailRenderer));
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        emit_trails(host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EAST: [f64; 3] = [0.2, 0.0, 0.0];

    #[test]
    fn a_burst_flying_east_faces_minus_90_and_moves_0_2_a_tick() {
        let close = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
        assert!(close(velocity(-90.0, 0.0), EAST));
        assert!(close(velocity(0.0, -90.0), [0.0, 0.2, 0.0]));
    }

    #[test]
    fn a_first_sighting_walks_back_one_tick_from_the_tick_end() {
        let (now, previous) = tick_ends([10.05, 64.0, 0.5], 0.25, EAST, None);
        assert!((now[0] - 10.2).abs() < 1e-9);
        assert!((previous[0] - 10.0).abs() < 1e-9);
        assert_eq!((now[1], now[2]), (64.0, 0.5));
    }

    #[test]
    fn a_later_sighting_joins_the_last_trail_end() {
        let last = Track {
            seen: [10.05, 64.0, 0.5],
            now: [10.2, 64.0, 0.5],
            tick: 7,
        };
        let (now, previous) = tick_ends([10.3, 64.0, 0.5], 0.5, EAST, Some(last));
        assert!((now[0] - 10.4).abs() < 1e-9);
        assert_eq!(previous, last.now);
    }

    #[test]
    fn a_burst_drawn_where_it_was_has_not_moved() {
        let last = Track {
            seen: [10.05, 64.0, 0.5],
            now: [10.2, 64.0, 0.5],
            tick: 7,
        };
        assert_eq!(
            tick_ends(last.seen, 0.9, EAST, Some(last)),
            (last.now, last.now)
        );
    }

    #[test]
    fn trail_stats_add_every_counter() {
        let one = TrailStats {
            ticks: 1,
            frames: 2,
            stale: 3,
            bursts: 4,
            no_state: 5,
            no_seed: 6,
            wisps: 7,
            refused: 8,
        };
        let mut total = one;
        total.add(&one);
        assert_eq!(
            total,
            TrailStats {
                ticks: 2,
                frames: 4,
                stale: 6,
                bursts: 8,
                no_state: 10,
                no_seed: 12,
                wisps: 14,
                refused: 16,
            }
        );
    }
}
