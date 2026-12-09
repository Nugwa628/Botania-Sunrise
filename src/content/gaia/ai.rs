//! The Gaia Guardian tick, mob waves, teleport, block smash and arena rules (docs/slices/s10.md §2.3, §2.6; lane s10-guardian-ai).
use std::collections::HashMap;
use std::ops::ControlFlow;
use std::sync::{Mutex, OnceLock, PoisonError};

use mod_api::{
    ActiveEffect, BlockKey, EntityRef, EntityTickPostEvent, EntityTypeKey, EquipmentSlot, Flow,
    HostBlockStates, HostSide, Identifier, ItemStack, LevelRef, LivingRef, ParticleKey,
    ParticleOptions, PlayerRef, PlayerToggleFlightEvent, RandomSource, Registrar,
    RegistrationContext, ServerHost, SoundSource, SpawnReason, TagKey,
};

use super::guardian;
use crate::content::pixie::{self, PixieSpawn};
use crate::module::BotaniaModule;

/// `GG.getPlayersAround`'s reach about the beacon centre, on every axis.
const PLAYER_REACH: f64 = 15.0;
/// `GG.ARENA_RANGE`: a player this far from the beacon centre is pulled back.
const ARENA_RANGE: f64 = 12.0;
const SPAWN_TICKS: i32 = 160;
/// `GG.MOB_SPAWN_TICKS`: the wave phase's whole length, and the value before it starts.
const MOB_SPAWN_TICKS: i32 = 900;
const MOB_SPAWN_START_TICKS: i32 = 20;
const MOB_SPAWN_END_TICKS: i32 = 80;
/// The first wave's delay after the rise (`GG:747–892`'s literal 40).
const FIRST_WAVE_DELAY: i32 = 40;
const WAVE_TIME: i32 = 80;
/// `Math.random() - 0.05`'s offset on a missile's spawn point.
const MISSILE_JITTER: f64 = 0.05;
const MISSILE_LIFT: f64 = 2.4;
const PIXIE_DAMAGE: f32 = 8.0;
const PIXIE_LIFT: f64 = 2.0;
/// A player's width, which `GG` adds half of beside the player's feet.
const PLAYER_WIDTH: f64 = 0.6;
const GAIA_PIXIE: u8 = 1;
const TELEPORT_TRIES: i32 = 50;
const TELEPORT_PARTICLES: usize = 128;
const TELEPORT_DAMAGE: f32 = 6.0;
const TELEPORT_HIT_MARGIN: f64 = 0.25;
const FIRE_RESISTANCE_TICKS: i32 = 600;
const BUFF_TICKS: i32 = 160;
const NOT_SAFE: &str = "not_safe";

const BLACKLIST: &str = "botania:gaia_break_blacklist";
const ELEMENTIUM_SWORD: &str = "botania:elementium_sword";
const SOUND_TELEPORT: &str = "botania:gaia_teleport";
const PORTAL: &str = "minecraft:portal";
const FIRE_RESISTANCE: &str = "minecraft:fire_resistance";
const MOB_ATTACK: &str = "minecraft:mob_attack";

static TYPE: OnceLock<EntityTypeKey> = OnceLock::new();
static BLACKLIST_TAG: OnceLock<TagKey> = OnceLock::new();
static PORTAL_PARTICLE: OnceLock<ParticleKey> = OnceLock::new();
static STORE: Mutex<Option<HashMap<EntityRef, State>>> = Mutex::new(None);

/// The Guardian's saved fields this lane reads and writes (§2.0); s10-integrate points it at `guardian::GuardianState`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub invul_time: i32,
    pub aggro: bool,
    pub source: [i32; 3],
    pub mob_spawn_ticks: i32,
    pub hard_mode: bool,
    pub player_count: i32,
    pub tp_delay: i32,
    pub spawn_pixies: bool,
    pub spawn_landmines: bool,
}

// s10-integrate: replace both with `guardian::state` / `guardian::set_state`.
fn load(entity: EntityRef) -> Option<State> {
    let store = STORE.lock().unwrap_or_else(PoisonError::into_inner);
    store.as_ref()?.get(&entity).cloned()
}

fn save(entity: EntityRef, state: State) {
    let mut store = STORE.lock().unwrap_or_else(PoisonError::into_inner);
    store.get_or_insert_with(HashMap::new).insert(entity, state);
}

/// What the tick does to the world, in order (`GG:747–892`).
#[derive(Clone, Debug, PartialEq)]
enum Act {
    Heal(f32),
    FreezeY,
    ZeroVelocity,
    Rise,
    SpawnMobs,
    Missiles(i32),
    Teleport { landmines: i32, pixies: bool },
}

/// The live numbers `plan` reads.
#[derive(Clone, Copy, Debug)]
struct Env {
    health: f32,
    max_health: f32,
    tick: i32,
}

fn dying(env: Env) -> bool {
    f64::from(env.health / env.max_health) < 0.2
}

/// One tick of the Guardian's state machine, after the player pass (§2.3 steps 5–8).
fn plan(state: &mut State, env: Env) -> Vec<Act> {
    let mut acts = Vec::new();
    let mut missile = state.hard_mode && env.tick % 15 < 4;
    if state.invul_time > 0 && state.mob_spawn_ticks == MOB_SPAWN_TICKS {
        acts.push(Act::Heal(
            env.health + (env.max_health - 1.0) / SPAWN_TICKS as f32,
        ));
        state.invul_time -= 1;
        acts.push(Act::FreezeY);
        return acts;
    }
    if !state.aggro {
        state.tp_delay = 30;
        state.aggro = true;
        return acts;
    }
    let dying = dying(env);
    if dying && state.mob_spawn_ticks > 0 {
        acts.push(Act::ZeroVelocity);
        let t = MOB_SPAWN_TICKS - state.mob_spawn_ticks;
        if t < MOB_SPAWN_START_TICKS {
            acts.push(Act::Rise);
            state.invul_time += 1;
        }
        let waving = t > FIRST_WAVE_DELAY
            && state.mob_spawn_ticks > MOB_SPAWN_END_TICKS
            && state.mob_spawn_ticks % WAVE_TIME == 0;
        if waving {
            acts.push(Act::SpawnMobs);
            if state.hard_mode && env.tick % 3 < 2 {
                acts.push(Act::Missiles(state.player_count));
                missile = false;
            }
        }
        state.mob_spawn_ticks -= 1;
        state.tp_delay = 10;
    } else if state.tp_delay > 0 {
        if state.invul_time > 0 {
            state.invul_time -= 1;
        }
        state.tp_delay -= 1;
        if state.tp_delay == 0 && env.health > 0.0 {
            let landmines = match (state.spawn_landmines, dying && state.hard_mode) {
                (false, _) => 0,
                (true, true) => 7,
                (true, false) => 6,
            };
            acts.push(Act::Teleport {
                landmines,
                pixies: state.spawn_pixies,
            });
            state.tp_delay = match (state.hard_mode, dying) {
                (true, true) => 35,
                (true, false) => 45,
                (false, true) => 40,
                (false, false) => 60,
            };
            state.spawn_landmines = true;
            state.spawn_pixies = false;
        }
    } else {
        state.tp_delay = 30;
    }
    if missile {
        acts.push(Act::Missiles(1));
    }
    acts
}

/// A mob `spawnMobs` puts beside a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wave {
    Zombie,
    Witch,
    Skeleton,
    WitherSkeleton,
    /// A swarm of Gaia pixies, no mob.
    Pixies,
}

impl Wave {
    const fn kind(self) -> Option<&'static str> {
        match self {
            Self::Zombie => Some("minecraft:zombie"),
            Self::Witch => Some("minecraft:witch"),
            Self::Skeleton => Some("minecraft:skeleton"),
            Self::WitherSkeleton => Some("minecraft:wither_skeleton"),
            Self::Pixies => None,
        }
    }
}

/// `spawnMobs` for one player: `3 + rand(2)` picks of `rand(3)`, with the loop bound redrawn each pass as Java does.
fn wave_for_player(random: &mut dyn RandomSource, hard: bool) -> Vec<Wave> {
    let mut picks = Vec::new();
    let mut i = 0;
    while i < 3 + random.next_int_bound(2) {
        picks.push(match random.next_int_bound(3) {
            0 if random.next_int_bound(if hard { 3 } else { 12 }) == 0 => Wave::Witch,
            0 => Wave::Zombie,
            1 if random.next_int_bound(8) == 0 => Wave::WitherSkeleton,
            1 => Wave::Skeleton,
            _ => Wave::Pixies,
        });
        i += 1;
    }
    picks
}

/// A Java `for (i = 0; i < start + draw(); i++)` count: the bound is drawn again at every test.
fn redrawn_count(
    random: &mut dyn RandomSource,
    start: i32,
    mut draw: impl FnMut(&mut dyn RandomSource) -> i32,
) -> i32 {
    let mut count = 0;
    while count < start + draw(random) {
        count += 1;
    }
    count
}

/// Gaia pixies per player of the wave's swarm: `1 + rand(hard ? 8 : 5)`.
fn swarm_size(random: &mut dyn RandomSource, hard: bool) -> i32 {
    redrawn_count(random, 1, |random| {
        random.next_int_bound(if hard { 8 } else { 5 })
    })
}

/// Gaia pixies per player after a teleport: `rand(hard ? 6 : 3)` once the Guardian was hurt, else 1.
fn teleport_pixies(random: &mut dyn RandomSource, random_count: bool, hard: bool) -> i32 {
    if random_count {
        redrawn_count(random, 0, |random| {
            random.next_int_bound(if hard { 6 } else { 3 })
        })
    } else {
        1
    }
}

/// `teleportRandomly`'s target: up to 50 tries within 12 of the source, else just above the beacon.
fn teleport_target(random: &mut dyn RandomSource, source: [i32; 3]) -> [f64; 3] {
    let [sx, sy, sz] = source.map(f64::from);
    let (mut x, mut z);
    let mut tries = 0;
    loop {
        x = sx + (random.next_double() - 0.5) * 12.0;
        z = sz + (random.next_double() - 0.5) * 12.0;
        tries += 1;
        if tries >= TELEPORT_TRIES || distance([x, sy, z], [sx, sy, sz]) <= 12.0 {
            break;
        }
    }
    if tries == TELEPORT_TRIES {
        [sx + 0.5, sy + 1.6, sz + 0.5]
    } else {
        [x, sy, z]
    }
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    distance_squared(a, b).sqrt()
}

fn distance_squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|axis| (a[axis] - b[axis]).powi(2)).sum()
}

/// `AABB.clip(from, to).isPresent()`: the segment meets the box (slab test).
fn segment_meets_box(min: [f64; 3], max: [f64; 3], from: [f64; 3], to: [f64; 3]) -> bool {
    let (mut near, mut far) = (0.0_f64, 1.0_f64);
    for axis in 0..3 {
        let delta = to[axis] - from[axis];
        if delta.abs() < 1.0e-7 {
            if from[axis] < min[axis] || from[axis] > max[axis] {
                return false;
            }
            continue;
        }
        let (a, b) = (
            (min[axis] - from[axis]) / delta,
            (max[axis] - from[axis]) / delta,
        );
        near = near.max(a.min(b));
        far = far.min(a.max(b));
        if near > far {
            return false;
        }
    }
    true
}

/// The whole-step block cells `teleportRandomly` smashes along the path, `Mth.floor` of each lerp.
fn smash_path(from: [f64; 3], to: [f64; 3]) -> Vec<[i32; 3]> {
    let length = distance(from, to) as i32;
    if length < 2 {
        return Vec::new();
    }
    (0..length)
        .map(|i| {
            let f = f64::from(i) / f64::from(length - 1);
            std::array::from_fn(|axis| (from[axis] + (to[axis] - from[axis]) * f).floor() as i32)
        })
        .collect()
}

/// `smashBlocksAround`'s filter for one block: breakable, unlisted, at or above the beacon and off the pylon columns.
fn smashable(source: [i32; 3], pos: [i32; 3], unbreakable: bool, blacklisted: bool) -> bool {
    let pylon_column = (pos[0] - source[0]).abs() == 4 && (pos[2] - source[2]).abs() == 4;
    !unbreakable && !blacklisted && pos[1] >= source[1] && !pylon_column
}

/// The box `getPlayersAround` searches: the beacon centre ± 15.
fn arena_box(source: [i32; 3]) -> ([f64; 3], [f64; 3]) {
    let centre = source.map(|c| f64::from(c) + 0.5);
    (
        centre.map(|c| c - PLAYER_REACH),
        centre.map(|c| c + PLAYER_REACH),
    )
}

/// `keepInsideArena`: the push back toward the beacon centre, or none while inside the range.
fn pull_back(source: [i32; 3], at: [f64; 3]) -> Option<[f64; 3]> {
    let centre = source.map(|c| f64::from(c) + 0.5);
    if distance(at, centre) < ARENA_RANGE {
        return None;
    }
    let to = [centre[0] - at[0], centre[1] - at[1], centre[2] - at[2]];
    let length = distance_squared(to, [0.0; 3]).sqrt();
    Some([to[0] / length, 0.2, to[2] / length])
}

/// `clearPotions`: a short ambient effect that is not harmful is a beacon buff.
fn is_beacon_buff(duration: i32, ambient: bool, harmful: bool) -> bool {
    duration < BUFF_TICKS && ambient && !harmful
}

fn players_around(host: &dyn ServerHost, level: LevelRef, source: [i32; 3]) -> Vec<PlayerRef> {
    let (min, max) = arena_box(source);
    let mut found = Vec::new();
    let _ = level.visit_entities_in(host, min, max, &mut |entity| {
        if let Some(player) = LivingRef::new(entity).player(host) {
            found.push(player);
        }
        ControlFlow::Continue(())
    });
    found
}

fn is_guardian_entity(host: &dyn ServerHost, entity: EntityRef) -> bool {
    TYPE.get().is_some_and(|ty| entity.kind(host) == Some(*ty))
}

/// Every live Guardian of `level` with its state.
fn live_guardians(host: &dyn ServerHost, level: LevelRef) -> Vec<(EntityRef, State)> {
    let mut found = Vec::new();
    let _ = level.visit_all_entities(host, &mut |entity| {
        if is_guardian_entity(host, entity)
            && entity.is_alive(host) == Some(true)
            && let Some(state) = load(entity)
        {
            found.push((entity, state));
        }
        ControlFlow::Continue(())
    });
    found
}

/// Whether `player` stands among the players of a live Guardian's arena (`SleepingHandler`).
fn in_live_arena(host: &dyn ServerHost, player: PlayerRef) -> bool {
    let Some(level) = player.level(host) else {
        return false;
    };
    live_guardians(host, level)
        .iter()
        .any(|(_, state)| players_around(host, level, state.source).contains(&player))
}

fn random_unit(host: &mut dyn ServerHost, level: LevelRef) -> f64 {
    level
        .with_random(host, |random| random.next_double())
        .unwrap_or(0.0)
}

fn bound(host: &mut dyn ServerHost, level: LevelRef, limit: i32) -> i32 {
    level
        .with_random(host, |random| random.next_int_bound(limit))
        .unwrap_or(0)
}

/// `smashBlocksAround(x, y, z, r)` over dx, dz in [−r, r] and dy in [−r, r + 1].
fn smash_blocks_around(
    host: &mut dyn ServerHost,
    level: LevelRef,
    source: [i32; 3],
    at: [i32; 3],
    radius: i32,
) {
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            for dy in -radius..=radius + 1 {
                let pos = [at[0] + dx, at[1] + dy, at[2] + dz];
                smash_one(host, level, source, pos);
            }
        }
    }
}

fn smash_one(host: &mut dyn ServerHost, level: LevelRef, source: [i32; 3], pos: [i32; 3]) {
    let Some(state) = level.block_state(&*host, pos) else {
        return;
    };
    let states = host.block_states();
    if states.is_air(state) == Some(true) {
        return;
    }
    let unbreakable = states.destroy_speed(state).is_none_or(|speed| speed < 0.0);
    let blacklisted = match BLACKLIST_TAG.get() {
        Some(tag) => {
            host.tags()
                .block_in_tag(state.block(), tag.typed::<BlockKey>())
                == Some(true)
        }
        None => false,
    };
    if smashable(source, pos, unbreakable, blacklisted) {
        let _ = level.destroy_block(host, pos, true, None, None, false);
    }
}

fn clear_potions(host: &mut dyn ServerHost, player: PlayerRef) {
    let living = LivingRef::new(player.entity());
    let mut buffs = Vec::new();
    let _ = living.visit_effects(&*host, &mut |effect| {
        let harmful = effect.id.category(&*host) == Some(mod_api::EffectCategory::Harmful);
        if is_beacon_buff(effect.duration, effect.ambient, harmful) {
            buffs.push(effect.id);
        }
        ControlFlow::Continue(())
    });
    for id in buffs {
        living.remove_effect(host, id);
    }
}

fn keep_inside_arena(host: &mut dyn ServerHost, source: [i32; 3], player: PlayerRef) {
    let entity = player.entity();
    let Some(at) = entity.position(&*host) else {
        return;
    };
    if let Some(velocity) = pull_back(source, at)
        && entity.set_delta_movement(host, velocity).is_ok()
    {
        let _ = entity.sync_velocity(host);
    }
}

fn clear_flight(host: &mut dyn ServerHost, player: PlayerRef) {
    let Some(mut abilities) = player.abilities(&*host) else {
        return;
    };
    if abilities.may_fly == abilities.instabuild {
        return;
    }
    abilities.may_fly = abilities.instabuild;
    if !abilities.may_fly {
        abilities.flying = false;
    }
    player.set_abilities(host, abilities);
}

fn feet(host: &dyn ServerHost, player: PlayerRef) -> Option<[f64; 3]> {
    player.entity().position(host)
}

/// A Gaia pixie beside `player` aimed at `target`, summoned by the Guardian.
fn spawn_pixie(
    host: &mut dyn ServerHost,
    level: LevelRef,
    guardian: EntityRef,
    player: PlayerRef,
    target: PlayerRef,
) {
    let Some([x, y, z]) = feet(&*host, player) else {
        return;
    };
    let summoner = guardian.uuid(host);
    let spawn = PixieSpawn {
        at: [
            x + PLAYER_WIDTH / 2.0,
            y + PIXIE_LIFT,
            z + PLAYER_WIDTH / 2.0,
        ],
        target: Some(target.entity()),
        summoner,
        damage: PIXIE_DAMAGE,
        effect: None,
    };
    let _ = pixie::spawn_typed(host, level, spawn, GAIA_PIXIE);
}

fn pick_player(host: &mut dyn ServerHost, level: LevelRef, players: &[PlayerRef]) -> PlayerRef {
    players[bound(host, level, players.len() as i32) as usize]
}

/// `spawnMobs` (`GG:696–743`).
fn spawn_mobs(
    host: &mut dyn ServerHost,
    level: LevelRef,
    guardian: EntityRef,
    state: &State,
    players: &[PlayerRef],
) {
    for &player in players {
        let Some([px, py, pz]) = feet(&*host, player) else {
            continue;
        };
        let picks = level
            .with_random(host, |random| wave_for_player(random, state.hard_mode))
            .unwrap_or_default();
        for pick in picks {
            match pick {
                Wave::Pixies => {
                    let swarm = level
                        .with_random(host, |random| swarm_size(random, state.hard_mode))
                        .unwrap_or(0);
                    for _ in 0..swarm {
                        let target = pick_player(host, level, players);
                        spawn_pixie(host, level, guardian, player, target);
                    }
                }
                mob => spawn_mob(
                    host,
                    level,
                    state,
                    mob,
                    [px.floor(), py.floor(), pz.floor()],
                ),
            }
        }
    }
}

fn spawn_mob(host: &mut dyn ServerHost, level: LevelRef, state: &State, mob: Wave, at: [f64; 3]) {
    let Some(kind) = mob.kind() else {
        return;
    };
    let x = at[0] + 0.5 + random_unit(host, level) * 6.0 - 3.0;
    let z = at[2] + 0.5 + random_unit(host, level) * 6.0 - 3.0;
    let Some(entity) = level.spawn_mob(host, kind, [x, at[1] - 1.0, z], SpawnReason::MobSummoned)
    else {
        return;
    };
    if entity.fire_immune(&*host) == Some(false)
        && let Some(effect) = host.effect_key(FIRE_RESISTANCE)
    {
        let instance = ActiveEffect::new(effect, FIRE_RESISTANCE_TICKS, 0, false, true, true);
        LivingRef::new(entity).add_effect(host, &instance);
    }
    if state.hard_mode
        && mob == Wave::WitherSkeleton
        && let Some(sword) = Identifier::parse(ELEMENTIUM_SWORD)
            .ok()
            .and_then(|id| host.item_key(&id))
    {
        let _ = LivingRef::new(entity).set_equipment(
            host,
            EquipmentSlot::MainHand,
            Some(ItemStack::of(sword)),
        );
    }
}

/// `spawnMissile`: an evil missile above the Guardian, with Java's `Math.random() - 0.05` offsets.
fn spawn_missile(host: &mut dyn ServerHost, level: LevelRef, guardian: EntityRef) {
    let Some([x, y, z]) = guardian.position(&*host) else {
        return;
    };
    let mut jitter = || random_unit(host, level) - MISSILE_JITTER;
    let at = [x + jitter(), y + MISSILE_LIFT + jitter(), z + jitter()];
    let _ = super::missile::spawn(host, level, guardian, at, true);
}

fn spawn_landmines(
    host: &mut dyn ServerHost,
    level: LevelRef,
    guardian: EntityRef,
    state: &State,
    players: &[PlayerRef],
    count: i32,
) {
    for _ in 0..count {
        let x = f64::from(state.source[0] - 10 + bound(host, level, 20)) + 0.5;
        let player = pick_player(host, level, players);
        let y = feet(&*host, player).map_or(f64::from(state.source[1]), |at| at[1].trunc());
        let z = f64::from(state.source[2] - 10 + bound(host, level, 20)) + 0.5;
        let _ = super::landmine::spawn(host, level, guardian, [x, y, z]);
    }
}

/// `teleportRandomly` (`GG:934–`): move, sound, particles, a hit on players in the way and a smashed path.
fn teleport_randomly(
    host: &mut dyn ServerHost,
    level: LevelRef,
    guardian: EntityRef,
    state: &State,
) {
    let (Some(old), Some([width, height])) =
        (guardian.position(&*host), guardian.dimensions(&*host))
    else {
        return;
    };
    let target = level
        .with_random(host, |random| teleport_target(random, state.source))
        .unwrap_or(old);
    let [x, mut y, z] = target;
    let below = [x.floor() as i32, (y - 1.0).floor() as i32, z.floor() as i32];
    let cell = [
        f64::from(below[0]) + 0.001,
        f64::from(below[1]) + 0.001,
        f64::from(below[2]) + 0.001,
        f64::from(below[0]) + 0.999,
        f64::from(below[1]) + 0.999,
        f64::from(below[2]) + 0.999,
    ];
    if level.has_collisions(&*host, cell) == Some(false) {
        y -= 1.0;
    }
    let new = [x, y, z];
    level.play_sound(
        host,
        SOUND_TELEPORT,
        old,
        SoundSource::Hostile,
        1.0,
        1.0,
        None,
    );
    guardian.teleport_to(host, new, None);
    level.play_sound(
        host,
        SOUND_TELEPORT,
        new,
        SoundSource::Hostile,
        1.0,
        1.0,
        None,
    );
    portal_trail(host, level, old, new, [width, height]);
    let lift = height / 2.0;
    let (from, to) = (
        [old[0], old[1] + lift, old[2]],
        [new[0], new[1] + lift, new[2]],
    );
    if distance_squared(from, to) > 1.0 {
        for player in players_around(&*host, level, state.source) {
            let Some([[ax, ay, az], [bx, by, bz]]) = player.entity().bounding_box(&*host) else {
                continue;
            };
            let m = TELEPORT_HIT_MARGIN;
            if segment_meets_box([ax - m, ay - m, az - m], [bx + m, by + m, bz + m], from, to) {
                player.entity().hurt(
                    host,
                    MOB_ATTACK,
                    TELEPORT_DAMAGE,
                    Some(guardian),
                    Some(guardian),
                );
            }
        }
    }
    for cell in smash_path(from, to) {
        smash_blocks_around(host, level, state.source, cell, 1);
    }
}

fn portal_trail(
    host: &mut dyn ServerHost,
    level: LevelRef,
    old: [f64; 3],
    new: [f64; 3],
    [width, height]: [f64; 2],
) {
    let Some(portal) = PORTAL_PARTICLE.get() else {
        return;
    };
    let positions: Vec<[f64; 3]> = (0..TELEPORT_PARTICLES)
        .map(|i| {
            let f = i as f64 / (TELEPORT_PARTICLES - 1) as f64;
            let spread = |host: &mut dyn ServerHost, scale: f64| random_unit(host, level) * scale;
            let jitter = [
                (spread(host, 1.0) - 0.5) * width * 2.0,
                spread(host, height),
                (spread(host, 1.0) - 0.5) * width * 2.0,
            ];
            std::array::from_fn(|axis| old[axis] + (new[axis] - old[axis]) * f + jitter[axis])
        })
        .collect();
    let options = ParticleOptions::simple(*portal);
    let _ = level.send_particles_batch(host, &options, None, &positions, [0.0; 3], 0.0, 0);
}

fn apply(
    host: &mut dyn ServerHost,
    level: LevelRef,
    guardian: EntityRef,
    state: &State,
    players: &[PlayerRef],
    act: &Act,
) {
    match *act {
        Act::Heal(health) => {
            LivingRef::new(guardian).set_health(host, health);
        }
        Act::FreezeY => {
            if let Some([x, _, z]) = guardian.delta_movement(&*host) {
                set_velocity(host, guardian, [x, 0.0, z]);
            }
        }
        Act::ZeroVelocity => set_velocity(host, guardian, [0.0; 3]),
        Act::Rise => set_velocity(host, guardian, [0.0, 0.2, 0.0]),
        Act::SpawnMobs => spawn_mobs(host, level, guardian, state, players),
        Act::Missiles(count) => {
            for _ in 0..count {
                spawn_missile(host, level, guardian);
            }
        }
        Act::Teleport { landmines, pixies } => {
            teleport_randomly(host, level, guardian, state);
            spawn_landmines(host, level, guardian, state, players, landmines);
            for &player in players {
                let count = level
                    .with_random(host, |random| {
                        teleport_pixies(random, pixies, state.hard_mode)
                    })
                    .unwrap_or(0);
                for _ in 0..count {
                    let target = pick_player(host, level, players);
                    spawn_pixie(host, level, guardian, player, target);
                }
            }
        }
    }
}

fn set_velocity(host: &mut dyn ServerHost, entity: EntityRef, velocity: [f64; 3]) {
    if entity.set_delta_movement(host, velocity).is_ok() {
        let _ = entity.sync_velocity(host);
    }
}

/// `GG.aiStep` on the server (`GG:747–892`).
fn tick(host: &mut dyn ServerHost, guardian: EntityRef) {
    let (Some(mut state), Some(level)) = (load(guardian), guardian.level(&*host)) else {
        return;
    };
    let living = LivingRef::new(guardian);
    if level.difficulty(&*host) == Some("peaceful") {
        guardian.discard(host);
        return;
    }
    guardian.stop_riding(host);
    let at = guardian.block_position(&*host);
    if let Some(at) = at {
        smash_blocks_around(host, level, state.source, at, 1);
    }
    let players = players_around(&*host, level, state.source);
    if players.is_empty() {
        let mut anyone = false;
        let _ = level.visit_online_players(&*host, &mut |_| {
            anyone = true;
            ControlFlow::Break(())
        });
        if anyone {
            guardian.discard(host);
        }
        return;
    }
    for &player in &players {
        let sleeper = LivingRef::new(player.entity());
        if sleeper.is_sleeping(&*host) == Some(true) {
            sleeper.stop_sleeping(host);
        }
        clear_potions(host, player);
        keep_inside_arena(host, state.source, player);
        clear_flight(host, player);
    }
    let (Some(health), Some(max_health), Some(tick)) = (
        living.health(&*host),
        living.max_health(&*host),
        guardian.tick_count(&*host),
    ) else {
        return;
    };
    if health <= 0.0 || guardian.is_alive(&*host) != Some(true) {
        return;
    }
    let env = Env {
        health,
        max_health,
        tick,
    };
    let acts = plan(&mut state, env);
    save(guardian, state.clone());
    for act in &acts {
        apply(host, level, guardian, &state, &players, act);
    }
}

pub struct AiModule;

impl BotaniaModule for AiModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = TYPE.set(r.entity_type_key(guardian::ID));
        let _ = BLACKLIST_TAG.set(r.tag_key(BLACKLIST));
        let _ = PORTAL_PARTICLE.set(r.particle_key(PORTAL));
    }

    fn entity_tick_post(&self, host: HostSide<'_>, event: &mut EntityTickPostEvent<'_>) {
        let HostSide::Server(host) = host else {
            return;
        };
        if event.kind != guardian::ID {
            return;
        }
        if let Some(entity) = host.entity(event.entity) {
            tick(host, entity);
        }
    }

    fn can_player_sleep(
        &self,
        host: &mut dyn ServerHost,
        event: &mut mod_api::CanPlayerSleepEvent<'_>,
    ) {
        if let Some(player) = host.player(event.player)
            && in_live_arena(&*host, player)
        {
            *event.problem = Some(NOT_SAFE.to_owned());
        }
    }

    fn player_toggle_flight(
        &self,
        host: &mut dyn ServerHost,
        event: &mut PlayerToggleFlightEvent<'_>,
    ) -> Flow {
        let Some(player) = host.player(event.player) else {
            return Flow::Continue;
        };
        if event.flying
            && player.is_creative(&*host) == Some(false)
            && in_live_arena(&*host, player)
        {
            return Flow::Cancel;
        }
        Flow::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A random source that answers `next_int_bound` from a script, then 0, and `next_double` as 0.5.
    struct Script(Vec<i32>);

    impl RandomSource for Script {
        fn next_int(&mut self) -> i32 {
            0
        }
        fn next_int_bound(&mut self, _: i32) -> i32 {
            if self.0.is_empty() {
                0
            } else {
                self.0.remove(0)
            }
        }
        fn next_long(&mut self) -> i64 {
            0
        }
        fn next_boolean(&mut self) -> bool {
            false
        }
        fn next_float(&mut self) -> f32 {
            0.5
        }
        fn next_double(&mut self) -> f64 {
            if self.0.is_empty() {
                0.5
            } else {
                f64::from(self.0.remove(0)) / 100.0
            }
        }
        fn next_gaussian(&mut self) -> f64 {
            0.0
        }
    }

    fn state() -> State {
        State {
            invul_time: 0,
            aggro: true,
            source: [100, 64, 100],
            mob_spawn_ticks: MOB_SPAWN_TICKS,
            hard_mode: false,
            player_count: 1,
            tp_delay: 30,
            spawn_pixies: false,
            spawn_landmines: false,
        }
    }

    fn env(health: f32, tick: i32) -> Env {
        Env {
            health,
            max_health: 320.0,
            tick,
        }
    }

    #[test]
    fn spawn_phase_rises_health_and_counts_invulnerability_down() {
        let mut s = State {
            invul_time: 160,
            aggro: false,
            ..state()
        };
        let acts = plan(&mut s, env(1.0, 3));
        assert_eq!(acts, vec![Act::Heal(1.0 + 319.0 / 160.0), Act::FreezeY]);
        assert_eq!(s.invul_time, 159);
        assert!(!s.aggro);
    }

    #[test]
    fn spawn_phase_never_fires_a_missile() {
        let mut s = State {
            invul_time: 100,
            hard_mode: true,
            ..state()
        };
        let acts = plan(&mut s, env(100.0, 0));
        assert!(!acts.iter().any(|act| matches!(act, Act::Missiles(_))));
    }

    #[test]
    fn spawn_phase_ends_when_invulnerability_runs_out() {
        let mut s = State {
            invul_time: 1,
            ..state()
        };
        plan(&mut s, env(320.0, 5));
        assert_eq!(s.invul_time, 0);
        let acts = plan(&mut s, env(320.0, 6));
        assert!(!acts.contains(&Act::FreezeY));
    }

    #[test]
    fn the_first_aggro_tick_sets_a_delay_of_30() {
        let mut s = State {
            aggro: false,
            tp_delay: 0,
            ..state()
        };
        assert!(plan(&mut s, env(320.0, 1)).is_empty());
        assert!(s.aggro);
        assert_eq!(s.tp_delay, 30);
    }

    #[test]
    fn an_idle_delay_counts_down_without_acting() {
        let mut s = State {
            tp_delay: 10,
            invul_time: 3,
            mob_spawn_ticks: 500,
            ..state()
        };
        assert!(plan(&mut s, env(320.0, 50)).is_empty());
        assert_eq!((s.tp_delay, s.invul_time), (9, 2));
    }

    #[test]
    fn a_zero_delay_resets_to_30() {
        let mut s = State {
            tp_delay: 0,
            ..state()
        };
        assert!(plan(&mut s, env(320.0, 50)).is_empty());
        assert_eq!(s.tp_delay, 30);
    }

    #[test]
    fn the_teleport_fires_when_the_delay_reaches_zero() {
        let mut s = State {
            tp_delay: 1,
            spawn_pixies: true,
            spawn_landmines: true,
            ..state()
        };
        let acts = plan(&mut s, env(320.0, 50));
        assert_eq!(
            acts,
            vec![Act::Teleport {
                landmines: 6,
                pixies: true
            }]
        );
        assert_eq!(
            (s.tp_delay, s.spawn_landmines, s.spawn_pixies),
            (60, true, false)
        );
    }

    #[test]
    fn the_first_teleport_has_no_landmines() {
        let mut s = State {
            tp_delay: 1,
            ..state()
        };
        let acts = plan(&mut s, env(320.0, 50));
        assert_eq!(
            acts,
            vec![Act::Teleport {
                landmines: 0,
                pixies: false
            }]
        );
        assert!(s.spawn_landmines);
    }

    #[test]
    fn no_teleport_for_a_dead_guardian() {
        let mut s = State {
            tp_delay: 1,
            mob_spawn_ticks: 0,
            ..state()
        };
        assert!(plan(&mut s, env(0.0, 50)).is_empty());
        assert_eq!(s.tp_delay, 0);
    }

    #[test]
    fn teleport_delays_by_mode_and_phase() {
        for (hard, health, delay) in [
            (false, 320.0, 60),
            (false, 10.0, 40),
            (true, 320.0, 45),
            (true, 10.0, 35),
        ] {
            let mut s = State {
                tp_delay: 1,
                hard_mode: hard,
                mob_spawn_ticks: 0,
                ..state()
            };
            plan(&mut s, env(health, 50));
            assert_eq!(s.tp_delay, delay, "hard {hard}, health {health}");
        }
    }

    #[test]
    fn hard_mode_dying_teleport_spawns_seven_landmines() {
        let mut s = State {
            tp_delay: 1,
            hard_mode: true,
            mob_spawn_ticks: 0,
            spawn_landmines: true,
            ..state()
        };
        let acts = plan(&mut s, env(10.0, 50));
        assert!(acts.contains(&Act::Teleport {
            landmines: 7,
            pixies: false
        }));
    }

    #[test]
    fn easy_dying_teleport_spawns_six_landmines() {
        let mut s = State {
            tp_delay: 1,
            mob_spawn_ticks: 0,
            spawn_landmines: true,
            ..state()
        };
        let acts = plan(&mut s, env(10.0, 50));
        assert!(acts.contains(&Act::Teleport {
            landmines: 6,
            pixies: false
        }));
    }

    #[test]
    fn dying_is_below_a_fifth_of_the_maximum() {
        assert!(dying(env(63.9, 0)));
        assert!(!dying(env(64.0, 0)));
    }

    #[test]
    fn the_dying_phase_rises_for_twenty_ticks_and_adds_invulnerability() {
        let mut s = State {
            mob_spawn_ticks: 900,
            ..state()
        };
        let acts = plan(&mut s, env(10.0, 50));
        assert_eq!(acts, vec![Act::ZeroVelocity, Act::Rise]);
        assert_eq!((s.invul_time, s.mob_spawn_ticks, s.tp_delay), (1, 899, 10));
    }

    #[test]
    fn the_rise_stops_after_twenty_ticks() {
        let mut s = State {
            mob_spawn_ticks: 880,
            ..state()
        };
        let acts = plan(&mut s, env(10.0, 50));
        assert_eq!(acts, vec![Act::ZeroVelocity]);
        assert_eq!(s.invul_time, 0);
    }

    #[test]
    fn waves_come_every_eighty_ticks_after_forty() {
        let spawned = (1..=MOB_SPAWN_TICKS)
            .filter(|&ticks| {
                let mut s = State {
                    mob_spawn_ticks: ticks,
                    ..state()
                };
                plan(&mut s, env(10.0, 50)).contains(&Act::SpawnMobs)
            })
            .collect::<Vec<_>>();
        assert_eq!(spawned, vec![160, 240, 320, 400, 480, 560, 640, 720, 800]);
    }

    #[test]
    fn hard_waves_add_missiles_per_player_on_two_of_three_ticks() {
        let mut s = State {
            mob_spawn_ticks: 800,
            hard_mode: true,
            player_count: 3,
            ..state()
        };
        let acts = plan(&mut s, env(10.0, 49));
        assert_eq!(
            acts,
            vec![Act::ZeroVelocity, Act::SpawnMobs, Act::Missiles(3)]
        );
        let mut s = State {
            mob_spawn_ticks: 800,
            hard_mode: true,
            player_count: 3,
            ..state()
        };
        let acts = plan(&mut s, env(10.0, 50));
        assert_eq!(acts, vec![Act::ZeroVelocity, Act::SpawnMobs]);
    }

    #[test]
    fn a_hard_wave_missile_replaces_the_tail_missile() {
        let mut s = State {
            mob_spawn_ticks: 800,
            hard_mode: true,
            ..state()
        };
        let acts = plan(&mut s, env(10.0, 15));
        assert_eq!(
            acts.iter()
                .filter(|a| matches!(a, Act::Missiles(_)))
                .count(),
            1
        );
    }

    #[test]
    fn hard_mode_fires_a_missile_on_the_first_four_ticks_of_fifteen() {
        for tick in 0..30 {
            let mut s = State {
                hard_mode: true,
                ..state()
            };
            let fired = plan(&mut s, env(320.0, tick)).contains(&Act::Missiles(1));
            assert_eq!(fired, tick % 15 < 4, "tick {tick}");
        }
    }

    #[test]
    fn easy_mode_never_fires_a_missile() {
        for tick in 0..30 {
            let mut s = state();
            assert!(plan(&mut s, env(320.0, tick)).is_empty());
        }
    }

    #[test]
    fn a_wave_without_waves_left_falls_back_to_the_teleport_clock() {
        let mut s = State {
            mob_spawn_ticks: 0,
            tp_delay: 5,
            ..state()
        };
        plan(&mut s, env(10.0, 50));
        assert_eq!(s.tp_delay, 4);
    }

    #[test]
    fn a_wave_has_three_or_four_picks() {
        // 3 + rand(2): the bound is redrawn at each test, so the script feeds 0 (bound 3), pick, ...
        let picks = wave_for_player(&mut Script(vec![0, 0, 5, 0, 5, 0, 5, 0, 5]), false);
        assert_eq!(picks.len(), 3);
        let picks = wave_for_player(&mut Script(vec![1, 0, 5, 1, 5, 1, 5, 1, 5, 1]), false);
        assert_eq!(picks.len(), 4);
    }

    #[test]
    fn pick_zero_is_a_zombie_or_a_rare_witch() {
        assert_eq!(
            wave_for_player(&mut Script(vec![0, 0, 1, 0, 0, 0, 1, 0, 0]), false)[0],
            Wave::Zombie
        );
        assert_eq!(
            wave_for_player(&mut Script(vec![0, 0, 0, 0, 0]), false)[0],
            Wave::Witch
        );
    }

    #[test]
    fn pick_one_is_a_skeleton_or_a_rare_wither_skeleton() {
        assert_eq!(
            wave_for_player(&mut Script(vec![0, 1, 1]), false)[0],
            Wave::Skeleton
        );
        assert_eq!(
            wave_for_player(&mut Script(vec![0, 1, 0]), false)[0],
            Wave::WitherSkeleton
        );
    }

    #[test]
    fn pick_two_is_a_pixie_swarm() {
        assert_eq!(
            wave_for_player(&mut Script(vec![0, 2]), false)[0],
            Wave::Pixies
        );
    }

    #[test]
    fn hard_mode_makes_witches_likelier() {
        let mut witch_rolls = 0;
        for roll in 0..12 {
            if wave_for_player(&mut Script(vec![0, 0, roll]), true)[0] == Wave::Witch {
                witch_rolls += 1;
            }
        }
        assert_eq!(witch_rolls, 1);
        let mut witch_rolls = 0;
        for roll in 0..12 {
            if wave_for_player(&mut Script(vec![0, 0, roll]), false)[0] == Wave::Witch {
                witch_rolls += 1;
            }
        }
        assert_eq!(witch_rolls, 1);
    }

    #[test]
    fn only_real_mobs_have_a_kind() {
        assert_eq!(Wave::Zombie.kind(), Some("minecraft:zombie"));
        assert_eq!(Wave::Witch.kind(), Some("minecraft:witch"));
        assert_eq!(Wave::Skeleton.kind(), Some("minecraft:skeleton"));
        assert_eq!(
            Wave::WitherSkeleton.kind(),
            Some("minecraft:wither_skeleton")
        );
        assert_eq!(Wave::Pixies.kind(), None);
    }

    #[test]
    fn a_swarm_is_one_plus_the_redrawn_bound() {
        // the bound is drawn at each loop test: 2 then 1 then 0 gives 1 + (passes while i < 1 + draw)
        assert_eq!(swarm_size(&mut Script(vec![2, 2, 2, 0]), false), 3);
        assert_eq!(swarm_size(&mut Script(vec![0]), true), 1);
    }

    #[test]
    fn teleport_pixies_is_one_unless_the_guardian_was_hurt() {
        assert_eq!(teleport_pixies(&mut Script(vec![5]), false, false), 1);
        assert_eq!(teleport_pixies(&mut Script(vec![2, 2, 0]), true, false), 2);
        assert_eq!(teleport_pixies(&mut Script(vec![0]), true, true), 0);
    }

    #[test]
    fn the_teleport_target_stays_within_twelve_of_the_source() {
        for seed in 0..40 {
            let mut random = mod_api::LegacyRandomSource::new(seed);
            let [x, y, z] = teleport_target(&mut random, [100, 64, 100]);
            assert!(distance([x, y, z], [100.0, 64.0, 100.0]) <= 12.0 + 1e-9);
        }
    }

    #[test]
    fn the_teleport_keeps_the_source_height_on_a_hit() {
        let mut random = Script(vec![50, 50]);
        assert_eq!(
            teleport_target(&mut random, [10, 70, -20]),
            [10.0, 70.0, -20.0]
        );
    }

    #[test]
    fn the_first_try_lands_within_six_of_the_source_on_each_axis() {
        // the 12 block limit is never exceeded by a 12 wide square, so the fallback is never taken
        let mut random = Script(vec![99, 0]);
        let [x, _, z] = teleport_target(&mut random, [0, 64, 0]);
        assert!((x - 5.88).abs() < 1e-9 && (z + 6.0).abs() < 1e-9);
    }

    #[test]
    fn a_segment_through_a_box_meets_it() {
        let (min, max) = ([0.0; 3], [1.0; 3]);
        assert!(segment_meets_box(
            min,
            max,
            [-1.0, 0.5, 0.5],
            [2.0, 0.5, 0.5]
        ));
        assert!(!segment_meets_box(
            min,
            max,
            [-1.0, 2.0, 0.5],
            [2.0, 2.0, 0.5]
        ));
        assert!(!segment_meets_box(
            min,
            max,
            [-2.0, 0.5, 0.5],
            [-1.0, 0.5, 0.5]
        ));
        assert!(segment_meets_box(
            min,
            max,
            [0.5, 0.5, 0.5],
            [0.5, 0.5, 0.5]
        ));
    }

    #[test]
    fn a_diagonal_segment_can_miss_a_box_corner() {
        assert!(!segment_meets_box(
            [0.0; 3],
            [1.0; 3],
            [-1.0, 2.0, 0.5],
            [2.0, 1.1, 0.5]
        ));
        assert!(segment_meets_box(
            [0.0; 3],
            [1.0; 3],
            [-1.0, 2.0, 0.5],
            [2.0, -1.0, 0.5]
        ));
    }

    #[test]
    fn a_short_path_smashes_nothing_extra() {
        assert!(smash_path([0.0; 3], [1.5, 0.0, 0.0]).is_empty());
    }

    #[test]
    fn a_long_path_smashes_each_whole_step_from_start_to_end() {
        let steps = smash_path([0.5, 5.0, 0.5], [4.5, 5.0, 0.5]);
        assert_eq!(steps.first(), Some(&[0, 5, 0]));
        assert_eq!(steps.last(), Some(&[4, 5, 0]));
        assert_eq!(steps.len(), 4);
    }

    #[test]
    fn a_path_of_exactly_two_blocks_has_two_cells() {
        let steps = smash_path([0.0; 3], [2.0, 0.0, 0.0]);
        assert_eq!(steps, vec![[0, 0, 0], [2, 0, 0]]);
    }

    #[test]
    fn smash_keeps_blacklisted_unbreakable_and_low_blocks() {
        let source = [0, 64, 0];
        assert!(smashable(source, [1, 64, 1], false, false));
        assert!(!smashable(source, [1, 64, 1], true, false));
        assert!(!smashable(source, [1, 64, 1], false, true));
        assert!(!smashable(source, [1, 63, 1], false, false));
    }

    #[test]
    fn smash_keeps_the_pylon_columns() {
        let source = [10, 64, 10];
        for (dx, dz) in [(4, 4), (-4, 4), (4, -4), (-4, -4)] {
            assert!(!smashable(source, [10 + dx, 70, 10 + dz], false, false));
        }
        assert!(smashable(source, [14, 70, 10], false, false));
        assert!(smashable(source, [14, 70, 15], false, false));
    }

    #[test]
    fn the_player_box_is_fifteen_around_the_beacon_centre() {
        let (min, max) = arena_box([10, 64, -10]);
        assert_eq!(min, [-4.5, 49.5, -24.5]);
        assert_eq!(max, [25.5, 79.5, 5.5]);
    }

    #[test]
    fn a_player_inside_twelve_is_not_pulled() {
        assert_eq!(pull_back([0, 64, 0], [3.5, 64.5, 0.5]), None);
        assert_eq!(pull_back([0, 64, 0], [0.5, 64.5, 11.4]), None);
    }

    #[test]
    fn a_player_at_twelve_is_pulled_toward_the_centre() {
        let v = pull_back([0, 64, 0], [12.5, 64.5, 0.5]).unwrap();
        assert!((v[0] + 1.0).abs() < 1e-9 && v[1] == 0.2 && v[2].abs() < 1e-9);
    }

    #[test]
    fn the_pull_ignores_height_in_its_direction_but_not_the_range() {
        let v = pull_back([0, 64, 0], [0.5, 80.5, 0.5]).unwrap();
        assert_eq!((v[0], v[1]), (0.0, 0.2));
    }

    #[test]
    fn the_pull_is_normalised_in_the_plane_of_the_3d_direction() {
        let v = pull_back([0, 0, 0], [6.5, 11.5, 6.5]).unwrap();
        let norm = 6.0 / (6.0_f64 * 6.0 * 2.0 + 11.0 * 11.0).sqrt();
        assert!((v[0] + norm).abs() < 1e-9 && (v[2] + norm).abs() < 1e-9);
    }

    #[test]
    fn a_beacon_buff_is_short_ambient_and_harmless() {
        assert!(is_beacon_buff(159, true, false));
        assert!(!is_beacon_buff(160, true, false));
        assert!(!is_beacon_buff(100, false, false));
        assert!(!is_beacon_buff(100, true, true));
    }

    #[test]
    fn distance_is_euclidean() {
        assert_eq!(distance([0.0; 3], [3.0, 4.0, 0.0]), 5.0);
        assert_eq!(distance_squared([1.0, 1.0, 1.0], [2.0, 2.0, 2.0]), 3.0);
    }
}
