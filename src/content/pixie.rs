//! The Pixie entity, its spawn queue and the pixie-spawn-chance handler (docs/slices/s8.md §4; lane s8-pixie).
use std::f64::consts::PI;
use std::sync::{Mutex, OnceLock, PoisonError};

use mod_api::{
    ActiveEffect, AttachmentDescriptor, AttachmentError, AttachmentKey, AttachmentSyncCodec,
    AttributeTooltip, CodecContext, Compound, EntityPart, EntityRef, EntitySpawn, EntityTypeKey,
    EntityUuid, GeneralEntityCategory, GeneralEntityHurtEvent, GeneralEntityTickEvent,
    GeneralSavePolicy, Hand, HitHost, Holder, ItemKey, LevelRef, LevelTickPostEvent,
    LivingDamagePostEvent, LivingRef, MoveCause, Registrar, RegistrationContext, Sentiment,
    ServerHost, SpawnBody, Tag,
};

use crate::content::armor::{self, ArmorSet};
use crate::content::particles::{self, SparkleData};
use crate::module::BotaniaModule;
use crate::state::{compound, read_int};

pub const ID: &str = "botania:pixie";
/// The attachment a client reads for the renderer: `type` only (`PixieState::pixie_type`).
pub const STATE_ID: &str = "botania:pixie_state";
/// `PixieHandler.PIXIE_SPAWN_CHANCE`.
pub const SPAWN_CHANCE: &str = "botania:pixie_spawn_chance";

const KEY_TYPE: &str = "type";
const SWORD_ID: &str = "botania:elementium_sword";
/// `Pixie.baseTick`: a pixie older than this many ticks vanishes.
const MAX_AGE: u32 = 200;
/// `Pixie` max health (row 8P4).
const MAX_HEALTH: f32 = 2.0;
/// `PixieHandler.onDamageTaken`: 4, plus 2 with an elementium sword held.
const BASE_DAMAGE: f32 = 4.0;
const SWORD_BONUS: f32 = 2.0;
/// Where `PixieHandler` puts a pixie above the player it guards.
const SPAWN_HEIGHT: f64 = 2.0;
/// `Pixie.customServerAiStep`: a pixie this close to its target strikes.
const REACH: f64 = 1.0;
const HOSTILE_SPEED: f64 = 0.45;
const GAIA_SPEED: f64 = 0.1;
/// `PixieHandler.effectSuppliers` (blindness, wither, slowness, weakness), each at amplifier 0.
const SET_EFFECTS: [(&str, i32); 4] = [
    ("minecraft:blindness", 40),
    ("minecraft:wither", 50),
    ("minecraft:slowness", 40),
    ("minecraft:weakness", 40),
];

/// Parameters for spawning a pixie (`s8.md` §4.3).
#[derive(Clone, Debug, PartialEq)]
pub struct PixieSpawn {
    pub at: [f64; 3],
    pub target: Option<EntityRef>,
    pub summoner: Option<u128>,
    pub damage: f32,
    pub effect: Option<(String, i32, i32)>,
}

/// `botania:pixie_state`: the pixie's own data; only `pixie_type` reaches the client.
#[derive(Clone, Debug, PartialEq)]
pub struct PixieState {
    /// `PIXIE_TYPE`: 0 normal, 1 Gaia (Slice 10).
    pub pixie_type: u8,
    pub target: Option<EntityRef>,
    pub summoner: Option<u128>,
    pub damage: f32,
    pub effect: Option<(String, i32, i32)>,
    pub health: f32,
    pub age: u32,
}

impl Default for PixieState {
    fn default() -> Self {
        Self {
            pixie_type: 0,
            target: None,
            summoner: None,
            damage: 0.0,
            effect: None,
            health: MAX_HEALTH,
            age: 0,
        }
    }
}

impl PixieState {
    #[cfg(test)]
    fn of(spawn: &PixieSpawn) -> Self {
        Self::of_typed(spawn, 0)
    }

    fn of_typed(spawn: &PixieSpawn, pixie_type: u8) -> Self {
        Self {
            pixie_type,
            target: spawn.target,
            summoner: spawn.summoner,
            damage: spawn.damage,
            effect: spawn.effect.clone(),
            ..Self::default()
        }
    }

    const fn speed(&self) -> f64 {
        if self.pixie_type == 1 {
            GAIA_SPEED
        } else {
            HOSTILE_SPEED
        }
    }
}

/// A player hurt by a living attacker, waiting for `level_tick_post` to put a pixie beside them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PlayerHit {
    player: EntityRef,
    attacker: EntityRef,
    sword: bool,
}

static TYPE: OnceLock<EntityTypeKey> = OnceLock::new();
static STATE: OnceLock<AttachmentKey<PixieState>> = OnceLock::new();
static SWORD: OnceLock<ItemKey> = OnceLock::new();
static QUEUE: Mutex<Vec<PlayerHit>> = Mutex::new(Vec::new());

/// `botania:pixie_state`, once registered: the key a renderer reads the synced `type` through.
#[must_use]
pub fn state_key() -> Option<&'static AttachmentKey<PixieState>> {
    STATE.get()
}

/// Spawn a normal (type 0) pixie immediately in `level`; answers the entity.
pub fn spawn(host: &mut dyn ServerHost, level: LevelRef, spawn: PixieSpawn) -> Option<EntityRef> {
    spawn_typed(host, level, spawn, 0)
}

/// Spawn a pixie with an explicit `pixie_type` (`0` = player/normal, `1` = Gaia Guardian).
pub fn spawn_typed(
    host: &mut dyn ServerHost,
    level: LevelRef,
    spawn: PixieSpawn,
    pixie_type: u8,
) -> Option<EntityRef> {
    let state = STATE.get()?;
    let entity = level.spawn_entity(host, ID, spawn.at, &EntitySpawn::new(SpawnBody::General))?;
    if state
        .set(
            host,
            Holder::Entity(entity.id().get()),
            PixieState::of_typed(&spawn, pixie_type),
        )
        .is_err()
    {
        entity.discard(host);
        return None;
    }
    Some(entity)
}

/// Takes the entries `level_of` places in `here`, oldest first; one it places nowhere is dropped.
fn drain_level<T, K: PartialEq>(
    queue: &mut Vec<T>,
    here: &K,
    level_of: impl Fn(&T) -> Option<K>,
) -> Vec<T> {
    let mut ready = Vec::new();
    for entry in std::mem::take(queue) {
        match level_of(&entry) {
            Some(level) if level == *here => ready.push(entry),
            Some(_) => queue.push(entry),
            None => {}
        }
    }
    ready
}

/// What a pixie does this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Vanish,
    Strike,
    Fly { motion: [f64; 3] },
}

/// The target a pixie sees: whether it lives, and the point it flies at.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Quarry {
    alive: bool,
    aim: [f64; 3],
}

/// `Pixie.customServerAiStep`: motion is the offset divided by its *squared* length times the speed.
fn approach(from: [f64; 3], aim: [f64; 3], speed: f64) -> ([f64; 3], f64) {
    let offset = [aim[0] - from[0], aim[1] - from[1], aim[2] - from[2]];
    let squared: f64 = offset.iter().map(|d| d * d).sum();
    if squared <= 0.0 {
        return ([0.0; 3], 0.0);
    }
    (offset.map(|d| d / squared * speed), squared.sqrt())
}

/// `Pixie.baseTick` then `customServerAiStep`, for a pixie whose age already counts this tick.
fn plan(state: &PixieState, from: [f64; 3], quarry: Option<Quarry>) -> Step {
    let Some(quarry) = quarry.filter(|q| q.alive) else {
        return Step::Vanish;
    };
    if state.age > MAX_AGE {
        return Step::Vanish;
    }
    let (motion, distance) = approach(from, quarry.aim, state.speed());
    if distance < REACH {
        Step::Strike
    } else {
        Step::Fly { motion }
    }
}

/// The yaw `Pixie` faces along its motion (`-atan2(vx, vz)` in degrees).
fn yaw_of(motion: [f64; 3]) -> f32 {
    (-motion[0].atan2(motion[2]) * 180.0 / PI) as f32
}

/// `PixieHandler.onDamageTaken`'s draw: `Math.random() < chance`.
fn rolls_pixie(chance: f64, draw: f64) -> bool {
    draw < chance
}

fn pixie_damage(sword: bool) -> f32 {
    if sword {
        BASE_DAMAGE + SWORD_BONUS
    } else {
        BASE_DAMAGE
    }
}

fn set_effect(index: i32) -> Option<(String, i32, i32)> {
    let (id, ticks) = *SET_EFFECTS.get(usize::try_from(index).ok()?)?;
    Some((id.to_owned(), ticks, 0))
}

/// `Pixie.isInvulnerableTo`: a normal pixie shrugs off its summoner, a Gaia pixie any non-player.
fn refuses(pixie_type: u8, from_summoner: bool, from_player: bool) -> bool {
    match pixie_type {
        0 => from_summoner,
        1 => !from_player,
        _ => false,
    }
}

/// The `type` the renderer reads; everything else stays on the server.
fn encode_sync(
    state: &PixieState,
    _: &CodecContext,
    _: bool,
) -> Result<Option<Compound>, AttachmentError> {
    Ok(Some(compound(vec![(
        KEY_TYPE,
        Tag::Int(i32::from(state.pixie_type)),
    )])))
}

fn decode_sync(nbt: &Compound, _: &CodecContext) -> Result<PixieState, AttachmentError> {
    Ok(PixieState {
        pixie_type: u8::try_from(read_int(nbt, KEY_TYPE)).unwrap_or(0),
        ..PixieState::default()
    })
}

/// `PixieEntity.baseTick`'s client sparkles, as the server sends them.
fn sparkle_burst(
    host: &mut dyn ServerHost,
    level: LevelRef,
    at: [f64; 3],
    pixie_type: u8,
    removal: bool,
) {
    let Some(sparkle) = particles::SPARKLE.get() else {
        return;
    };
    let gaia = pixie_type == 1;
    let (count, size, lifetime) = if removal { (12, 1.0, 5) } else { (4, 0.1, 12) };
    let [r, g, b] = if gaia && !removal {
        [0.1, 0.025, 0.09]
    } else {
        [1.0, 0.25, 0.9]
    };
    for _ in 0..count {
        let size = size + particles::math_random() as f32 * 0.25;
        let jitter = |base: f64| base + (particles::math_random() - 0.5) * 0.25;
        let at = [jitter(at[0]), jitter(at[1] + 0.5), jitter(at[2])];
        let options = sparkle.options(SparkleData {
            size,
            r,
            g,
            b,
            m: lifetime,
        });
        level.send_particles(host, &options, None, at, [0.0; 3], 0.0, 0);
    }
}

/// `Entity.remove` on a normal pixie: twelve sparkles, then the entity is gone.
fn vanish(
    host: &mut dyn ServerHost,
    level: LevelRef,
    entity: EntityRef,
    at: [f64; 3],
    pixie_type: u8,
) {
    if pixie_type == 0 {
        sparkle_burst(host, level, at, pixie_type, true);
    }
    entity.discard(host);
}

/// The target as a pixie sees it: the point `Pixie.customServerAiStep` flies at (x and z plus half the width).
fn quarry_of(host: &dyn ServerHost, target: EntityRef) -> Quarry {
    let alive = target.is_alive(host) == Some(true);
    match target.position(host).zip(target.dimensions(host)) {
        Some((at, [width, height])) if alive => Quarry {
            alive,
            aim: [
                at[0] + width / 2.0,
                at[1] + height / 2.0,
                at[2] + width / 2.0,
            ],
        },
        _ => Quarry {
            alive: false,
            aim: [0.0; 3],
        },
    }
}

fn is_player(host: &dyn ServerHost, entity: EntityRef) -> bool {
    LivingRef::new(entity).player(host).is_some()
}

/// `Pixie.customServerAiStep`'s strike: hurt the target for `damage`, add the effect unless it is a player.
fn strike(
    host: &mut dyn ServerHost,
    level: LevelRef,
    state: &PixieState,
    pixie: EntityRef,
    target: EntityRef,
) {
    let summoner = state
        .summoner
        .and_then(|uuid| level.entity_by_uuid(&*host, EntityUuid(uuid)));
    let (damage_type, source) = match summoner {
        Some(summoner) if is_player(&*host, summoner) => ("minecraft:player_attack", summoner),
        Some(summoner) => ("minecraft:mob_attack", summoner),
        None => ("minecraft:mob_attack", pixie),
    };
    target.hurt(host, damage_type, state.damage, Some(source), Some(source));
    if let Some((id, ticks, amplifier)) = &state.effect
        && !is_player(&*host, target)
        && let Some(effect) = host.effect_key(id)
    {
        let instance = ActiveEffect::new(effect, *ticks, *amplifier, false, true, true);
        LivingRef::new(target).add_effect(host, &instance);
    }
}

/// The pixie `PixieHandler` puts beside a hurt player, with the effect the full set adds.
fn spawn_for_hit(host: &mut dyn ServerHost, level: LevelRef, hit: PlayerHit) {
    let (Some(player), Some(at)) = (
        LivingRef::new(hit.player).player(&*host),
        hit.player.position(&*host),
    ) else {
        return;
    };
    let Some(uuid) = hit.player.uuid(host) else {
        return;
    };
    let worn = armor::pieces_worn(&*host, player, ArmorSet::Elementium);
    let effect = if worn == 4 {
        level
            .with_random(host, |random| {
                random.next_int_bound(SET_EFFECTS.len() as i32)
            })
            .and_then(set_effect)
    } else {
        None
    };
    spawn(
        host,
        level,
        PixieSpawn {
            at: [at[0], at[1] + SPAWN_HEIGHT, at[2]],
            target: Some(hit.attacker),
            summoner: Some(uuid),
            damage: pixie_damage(hit.sword),
            effect,
        },
    );
}

/// `PixieHandler.onDamageTaken`: a player hurt by a living attacker queues a pixie with the chance they carry.
fn on_player_hurt(level: &mut dyn HitHost) {
    let (hit, chance) = {
        let Some(victim) = level.victim() else {
            return;
        };
        let Some(Holder::Player(_)) = victim.holder() else {
            return;
        };
        let Some(attacker) = level.causing() else {
            return;
        };
        let chance = victim.attribute_value(SPAWN_CHANCE).unwrap_or(0.0);
        if chance <= 0.0 {
            return;
        }
        let sword = SWORD.get().is_some_and(|sword| {
            [Hand::Main, Hand::Off].into_iter().any(|hand| {
                victim.with_hand_item(hand, |stack| stack.item() == *sword) == Some(true)
            })
        });
        let hit = PlayerHit {
            player: victim.entity(),
            attacker: attacker.entity(),
            sword,
        };
        (hit, chance)
    };
    if level.with_random(|random| rolls_pixie(chance, random.next_double())) == Some(true) {
        QUEUE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(hit);
    }
}

struct PixiePart;

#[mod_api::sunrise_part]
impl EntityPart for PixiePart {
    /// `Pixie.baseTick` and `customServerAiStep`; the sparkles are the server's (no client tick for general entities).
    fn general_entity_tick(&self, event: &mut GeneralEntityTickEvent<'_>) {
        let Some(key) = STATE.get() else {
            return;
        };
        let subject = &mut event.subject;
        let Some((entity, pos, rotation)) =
            subject.with_view(|view| (view.handle(), view.position(), view.rotation()))
        else {
            return;
        };
        let host = subject.host();
        let Some(level) = entity.level(&*host) else {
            return;
        };
        let holder = Holder::Entity(entity.id().get());
        let Ok(mut state) = key.get(host, holder, PixieState::clone) else {
            entity.discard(host);
            return;
        };
        state.age += 1;
        sparkle_burst(host, level, pos, state.pixie_type, false);
        let quarry = state.target.map(|target| quarry_of(&*host, target));
        match plan(&state, pos, quarry) {
            Step::Vanish => vanish(host, level, entity, pos, state.pixie_type),
            Step::Strike => {
                if let Some(target) = state.target {
                    strike(host, level, &state, entity, target);
                }
                vanish(host, level, entity, pos, state.pixie_type);
            }
            Step::Fly { motion } => {
                let _ = key.set(host, holder, state);
                let _ = entity.move_by(host, motion, MoveCause::SelfMovement);
                subject.with_view(|mut view| {
                    view.set_delta_movement(motion);
                    view.set_rotation(yaw_of(motion), rotation[1]);
                });
            }
        }
    }

    /// `Pixie.isInvulnerableTo`, then `FlyingMob`'s health; the engine gives a general entity neither (row 8P4).
    fn general_entity_hurt(&self, event: &mut GeneralEntityHurtEvent<'_>) {
        let Some(key) = STATE.get() else {
            return;
        };
        let (causing, amount) = (event.source.causing, event.amount);
        let subject = &mut event.subject;
        let Some((entity, pos)) = subject.with_view(|view| (view.handle(), view.position())) else {
            return;
        };
        let host = subject.host();
        let Some(level) = entity.level(&*host) else {
            return;
        };
        let holder = Holder::Entity(entity.id().get());
        let Ok(mut state) = key.get(host, holder, PixieState::clone) else {
            return;
        };
        let cause = u32::try_from(causing)
            .ok()
            .filter(|id| *id != 0)
            .and_then(|id| host.entity(id));
        let summoner = state
            .summoner
            .and_then(|uuid| level.entity_by_uuid(&*host, EntityUuid(uuid)));
        let from_summoner = cause.is_some() && cause == summoner;
        let from_player = cause.is_some_and(|cause| is_player(&*host, cause));
        if refuses(state.pixie_type, from_summoner, from_player) {
            return;
        }
        event.accepted = true;
        state.health -= amount;
        if state.health <= 0.0 {
            vanish(host, level, entity, pos, state.pixie_type);
        } else {
            let _ = key.set(host, holder, state);
        }
    }
}

pub struct PixieModule;

impl BotaniaModule for PixieModule {
    /// `BotaniaEntities.PIXIE`: `sized(1, 1)`, tracking range 3 chunks, update interval 6; saves nothing (every pixie dies within 200 ticks).
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        if let Ok(ty) = r.declare_general_entity(
            "pixie",
            GeneralEntityCategory::Misc,
            1.0,
            1.0,
            None,
            GeneralSavePolicy::NoSave,
            true,
            true,
            false,
            None,
            3,
            6,
            1,
            &[],
        ) {
            let _ = TYPE.set(ty);
        }
        let descriptor = AttachmentDescriptor::new(STATE_ID, PixieState::default)
            .sync(AttachmentSyncCodec::new(encode_sync, decode_sync));
        if let Ok(state) = r.register_attachment_type(descriptor) {
            let _ = STATE.set(state);
        }
        // `PixieHandler.PIXIE_SPAWN_CHANCE`: a `RangedAttribute(…, 0, 0, 1)` every player carries.
        let _ = r.declare_attribute(
            "pixie_spawn_chance",
            0.0,
            0.0,
            1.0,
            false,
            Sentiment::Positive,
            AttributeTooltip::default(),
        );
        let _ =
            r.modify_entity_attributes("minecraft:player", vec![(SPAWN_CHANCE.to_owned(), None)]);
        let _ = SWORD.set(r.item_key(SWORD_ID));
        r.entity_part(ID, PixiePart);
    }

    fn living_damage_post(&self, level: &mut dyn HitHost, _: &mut LivingDamagePostEvent<'_>) {
        on_player_hurt(level);
    }

    fn level_tick_post(&self, host: &mut dyn ServerHost, event: &mut LevelTickPostEvent) {
        let queued = {
            let mut queue = QUEUE.lock().unwrap_or_else(PoisonError::into_inner);
            drain_level(&mut queue, &event.level.dimension(), |hit| {
                hit.player.level(&*host).map(|level| level.dimension())
            })
        };
        for hit in queued {
            spawn_for_hit(host, event.level, hit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flying(age: u32) -> PixieState {
        PixieState {
            age,
            ..PixieState::default()
        }
    }

    fn quarry(aim: [f64; 3]) -> Option<Quarry> {
        Some(Quarry { alive: true, aim })
    }

    #[test]
    fn a_new_pixie_has_two_health_and_no_target() {
        let state = PixieState::default();
        assert_eq!(state.health, 2.0);
        assert_eq!(state.pixie_type, 0);
        assert_eq!(state.target, None);
        assert_eq!(state.age, 0);
    }

    #[test]
    fn the_spawn_carries_its_parameters_into_the_state() {
        let spawn = PixieSpawn {
            at: [1.0, 2.0, 3.0],
            target: None,
            summoner: Some(7),
            damage: 6.0,
            effect: Some(("minecraft:wither".to_owned(), 50, 0)),
        };
        let state = PixieState::of(&spawn);
        assert_eq!(state.summoner, Some(7));
        assert_eq!(state.damage, 6.0);
        assert_eq!(state.effect, spawn.effect);
        assert_eq!(state.health, 2.0);
        assert_eq!(state.age, 0);
    }

    #[test]
    fn motion_is_the_offset_over_its_squared_length_times_the_speed() {
        let (motion, distance) = approach([0.0; 3], [4.0, 0.0, 0.0], 0.45);
        assert_eq!(distance, 4.0);
        assert!((motion[0] - 0.45 / 4.0).abs() < 1e-12);
        assert_eq!(motion[1], 0.0);
        let (near, _) = approach([0.0; 3], [1.0, 0.0, 0.0], 0.45);
        assert!((near[0] - 0.45).abs() < 1e-12);
    }

    #[test]
    fn a_pixie_on_its_target_does_not_divide_by_zero() {
        let (motion, distance) = approach([1.0, 2.0, 3.0], [1.0, 2.0, 3.0], 0.45);
        assert_eq!(motion, [0.0; 3]);
        assert_eq!(distance, 0.0);
    }

    #[test]
    fn a_pixie_flies_until_it_is_within_one_block_then_strikes() {
        let far = plan(&flying(1), [0.0; 3], quarry([5.0, 0.0, 0.0]));
        assert!(matches!(far, Step::Fly { motion } if motion[0] > 0.0));
        assert_eq!(
            plan(&flying(1), [0.0; 3], quarry([0.99, 0.0, 0.0])),
            Step::Strike
        );
        assert!(matches!(
            plan(&flying(1), [0.0; 3], quarry([1.0, 0.0, 0.0])),
            Step::Fly { .. }
        ));
    }

    #[test]
    fn a_pixie_vanishes_without_a_live_target_or_after_two_hundred_ticks() {
        assert_eq!(plan(&flying(1), [0.0; 3], None), Step::Vanish);
        let dead = Some(Quarry {
            alive: false,
            aim: [5.0, 0.0, 0.0],
        });
        assert_eq!(plan(&flying(1), [0.0; 3], dead), Step::Vanish);
        assert!(matches!(
            plan(&flying(200), [0.0; 3], quarry([5.0, 0.0, 0.0])),
            Step::Fly { .. }
        ));
        assert_eq!(
            plan(&flying(201), [0.0; 3], quarry([5.0, 0.0, 0.0])),
            Step::Vanish
        );
    }

    #[test]
    fn a_gaia_pixie_flies_slower() {
        let gaia = PixieState {
            pixie_type: 1,
            age: 1,
            ..PixieState::default()
        };
        let step = plan(&gaia, [0.0; 3], quarry([1.0, 0.0, 0.0]));
        assert!(matches!(step, Step::Fly { motion } if (motion[0] - 0.1).abs() < 1e-12));
    }

    #[test]
    fn the_yaw_follows_the_motion_as_upstream_computes_it() {
        assert!((yaw_of([0.0, 0.0, 1.0])).abs() < 1e-4);
        assert!((yaw_of([1.0, 0.0, 0.0]) + 90.0).abs() < 1e-4);
        assert!((yaw_of([-1.0, 0.0, 0.0]) - 90.0).abs() < 1e-4);
    }

    #[test]
    fn the_draw_must_land_below_the_chance() {
        assert!(rolls_pixie(0.5, 0.49));
        assert!(!rolls_pixie(0.5, 0.5));
        assert!(!rolls_pixie(0.0, 0.0));
        assert!(rolls_pixie(1.0, 0.999));
    }

    #[test]
    fn a_sword_adds_two_damage() {
        assert_eq!(pixie_damage(false), 4.0);
        assert_eq!(pixie_damage(true), 6.0);
    }

    #[test]
    fn the_set_effects_are_upstreams_four_in_order() {
        assert_eq!(
            set_effect(0),
            Some(("minecraft:blindness".to_owned(), 40, 0))
        );
        assert_eq!(set_effect(1), Some(("minecraft:wither".to_owned(), 50, 0)));
        assert_eq!(
            set_effect(2),
            Some(("minecraft:slowness".to_owned(), 40, 0))
        );
        assert_eq!(
            set_effect(3),
            Some(("minecraft:weakness".to_owned(), 40, 0))
        );
        assert_eq!(set_effect(4), None);
        assert_eq!(set_effect(-1), None);
    }

    #[test]
    fn a_normal_pixie_refuses_only_its_summoner_and_a_gaia_pixie_any_non_player() {
        assert!(refuses(0, true, true));
        assert!(!refuses(0, false, false));
        assert!(!refuses(0, false, true));
        assert!(refuses(1, false, false));
        assert!(!refuses(1, false, true));
        assert!(!refuses(1, true, true));
    }

    #[test]
    fn the_spawn_chance_is_named_under_the_engines_attribute_key() {
        let lang: mod_api::serde_json::Value =
            mod_api::serde_json::from_str(include_str!("../../assets/botania/lang/en_us.json"))
                .expect("the shipped lang file");
        assert_eq!(
            lang[format!("attribute.name.{SPAWN_CHANCE}")],
            "Pixie Spawn Chance"
        );
    }

    #[test]
    fn draining_takes_one_levels_entries_in_order_and_drops_the_levelless() {
        let level_of = |entry: &(i32, char)| (entry.0 > 0).then_some(entry.0);
        let mut queue = vec![(1, 'a'), (2, 'b'), (1, 'c'), (0, 'd'), (2, 'e')];
        assert_eq!(
            drain_level(&mut queue, &1, level_of),
            vec![(1, 'a'), (1, 'c')]
        );
        assert_eq!(queue, vec![(2, 'b'), (2, 'e')]);
        assert_eq!(drain_level(&mut queue, &9, level_of), Vec::new());
        assert_eq!(queue, vec![(2, 'b'), (2, 'e')]);
    }
}
