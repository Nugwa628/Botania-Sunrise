//! The homing magic missile entity (docs/slices/s10.md §3.2; lane s10-gaia-entities).
//!
//! The missile's wisp trail is the client lane's (`src/client/gaia_fx.rs`); the client reads `evil` from the synced state.
use std::ops::ControlFlow;
use std::sync::OnceLock;

use mod_api::{
    AttachmentCodec, AttachmentDescriptor, AttachmentError, AttachmentKey, AttachmentSyncCodec,
    CodecContext, Compound, EntityPart, EntityRef, EntitySpawn, EntityUuid, GeneralEntityCategory,
    GeneralEntityTickEvent, GeneralSavePolicy, Holder, Host, LevelRef, LivingRef, MobCategory,
    MoveCause, Registrar, RegistrationContext, ServerHost, SoundSource, SpawnBody, Tag,
};

use crate::content::relics::relic;
use crate::module::BotaniaModule;
use crate::state::{compound, key, read_bool, read_int};

pub const ID: &str = "botania:magic_missile";
/// The attachment holding the missile's flight; the client reads `evil` from it.
pub const STATE_ID: &str = "botania:magic_missile_state";

const KEY_TIME: &str = "time";
const KEY_LOCK_X: &str = "lockX";
const KEY_LOCK_Y: &str = "lockY";
const KEY_LOCK_Z: &str = "lockZ";
const KEY_EVIL: &str = "evil";
const KEY_TARGET: &str = "target";
const KEY_OWNER: &str = "owner";

/// `findTarget`'s search box is 12 blocks each way.
const RANGE: f64 = 12.0;
/// A missile older than this many ticks vanishes.
const MAX_TIME: i32 = 40;
/// Below this age the missile may only climb.
const CLIMB_TIME: i32 = 10;
/// The hit box is a cube of side 1 around the missile.
const HIT_RADIUS: f64 = 0.5;
/// An evil missile that flies to within this distance of its locked point vanishes.
const ARRIVAL: f64 = 1.0;
const EVIL_SPEED: f64 = 0.5;
const GOOD_SPEED: f64 = 0.6;
const EVIL_DAMAGE: f32 = 12.0;
const GOOD_DAMAGE: f32 = 7.0;
const SOUND: &str = "botania:missile";
const SOUND_VOLUME: f32 = 0.6;
/// `Vec3.normalize` answers zero below this length.
const NORMALISE_EPSILON: f64 = 1.0e-5;

/// `botania:magic_missile_state`: the missile's flight, saved with the entity.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MissileState {
    pub time: i32,
    /// Where an evil missile aims, fixed on its first step (`lockX/Y/Z`; the sentinel `lockY` is `None` here).
    pub lock: Option<[f64; 3]>,
    pub evil: bool,
    pub target: Option<u128>,
    pub owner: Option<u128>,
}

static STATE: OnceLock<AttachmentKey<MissileState>> = OnceLock::new();

/// Whether a missile is evil; on the client it reads the synced flag.
#[must_use]
pub fn is_evil(host: &mut dyn Host, entity: EntityRef) -> bool {
    STATE.get().is_some_and(|key| {
        key.get(host, Holder::Entity(entity.id().get()), |state| state.evil)
            .unwrap_or(false)
    })
}

/// What the missile's damage source is, from its owner (`getDamageSource`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Player,
    Mob,
    Magic,
}

impl Source {
    const fn of(owner_is_living: bool, owner_is_player: bool) -> Self {
        match (owner_is_living, owner_is_player) {
            (_, true) => Self::Player,
            (true, false) => Self::Mob,
            (false, false) => Self::Magic,
        }
    }

    const fn damage_type(self) -> &'static str {
        match self {
            Self::Player => "minecraft:player_attack",
            Self::Mob => "minecraft:mob_attack",
            Self::Magic => "minecraft:magic",
        }
    }

    /// A player or mob attack names its owner; plain magic names nobody.
    const fn names_owner(self) -> bool {
        !matches!(self, Self::Magic)
    }
}

fn source_of(host: &dyn ServerHost, owner: Option<EntityRef>) -> Source {
    match owner {
        Some(owner) => match host.living(owner) {
            Some(living) => Source::of(true, living.player(host).is_some()),
            None => Source::Magic,
        },
        None => Source::Magic,
    }
}

/// `isHostile`: players are hostile to each other only when the first can harm the second (then only itself),
/// otherwise anything is hostile that is a player.
const fn hostile_rule(harming_pair: Option<bool>, other_is_player: bool) -> bool {
    match harming_pair {
        Some(same) => same,
        None => other_is_player,
    }
}

/// `shouldTarget`: a mob hostile to the owner, else an untamed monster.
const fn should_target(hostile_mob: bool, tamed: bool, enemy: bool) -> bool {
    hostile_mob || (!tamed && enemy)
}

fn is_hostile(host: &dyn ServerHost, owner: Option<EntityRef>, other: EntityRef) -> bool {
    let other_player = LivingRef::new(other).player(host);
    let owner_player = owner.and_then(|owner| LivingRef::new(owner).player(host));
    let harming_pair = match (owner_player, other_player) {
        (Some(a), Some(b)) if a.can_harm(host, b) == Some(true) => Some(owner == Some(other)),
        _ => None,
    };
    hostile_rule(harming_pair, other_player.is_some())
}

/// `shouldTarget(owner, candidate)` for a living candidate.
fn wants(host: &dyn ServerHost, owner: Option<EntityRef>, candidate: EntityRef) -> bool {
    let Some(living) = host.living(candidate) else {
        return false;
    };
    let hostile_mob = host
        .mob(candidate)
        .and_then(|mob| mob.target(host))
        .is_some_and(|target| is_hostile(host, owner, target.entity()));
    let tamed = living.is_tamed(host) == Some(true);
    let enemy = candidate.classification(host) == Some(MobCategory::Monster);
    should_target(hostile_mob, tamed, enemy)
}

/// The search box around `at`.
fn search_box(at: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (at.map(|c| c - RANGE), at.map(|c| c + RANGE))
}

/// The entities `findTarget` may take: living, not invulnerable to the missile's damage, not a spectator,
/// and for an evil missile players only, for a good one those the owner may hurt.
fn candidates(
    host: &dyn ServerHost,
    level: LevelRef,
    at: [f64; 3],
    evil: bool,
    owner: Option<EntityRef>,
) -> Vec<EntityRef> {
    let damage_type = source_of(host, owner).damage_type();
    let (min, max) = search_box(at);
    let mut found = Vec::new();
    let _ = level.visit_entities_in(host, min, max, &mut |entity| {
        let Some(living) = host.living(entity) else {
            return ControlFlow::Continue(());
        };
        let player = living.player(host);
        let spectator = player.is_some_and(|player| player.is_spectator(host) == Some(true));
        let eligible = if evil {
            player.is_some()
        } else {
            wants(host, owner, entity)
        };
        if eligible && !spectator && entity.invulnerable_to_damage(host, damage_type) != Some(true)
        {
            found.push(entity);
        }
        ControlFlow::Continue(())
    });
    found
}

/// A random one of the candidates around `at`.
fn pick_target(
    host: &mut dyn ServerHost,
    level: LevelRef,
    at: [f64; 3],
    evil: bool,
    owner: Option<EntityRef>,
) -> Option<EntityRef> {
    let found = candidates(&*host, level, at, evil, owner);
    let bound = i32::try_from(found.len()).ok().filter(|n| *n > 0)?;
    let index = level.with_random(host, |random| random.next_int_bound(bound))?;
    found.get(usize::try_from(index).ok()?).copied()
}

/// Spawn a missile at `at` for `owner`. As upstream's Guardian does, a missile with nothing to hunt is never added.
pub fn spawn(
    host: &mut dyn ServerHost,
    level: LevelRef,
    owner: EntityRef,
    at: [f64; 3],
    evil: bool,
) -> Option<EntityRef> {
    let state = STATE.get()?;
    let target = pick_target(host, level, at, evil, Some(owner))?;
    let missile = MissileState {
        evil,
        target: target.uuid(host),
        owner: owner.uuid(host),
        ..MissileState::default()
    };
    let entity = level.spawn_entity(host, ID, at, &EntitySpawn::new(SpawnBody::General))?;
    if state
        .set(host, Holder::Entity(entity.id().get()), missile)
        .is_err()
    {
        entity.discard(host);
        return None;
    }
    let pitch = level
        .with_random(host, |random| random.next_float())
        .unwrap_or(0.0);
    level.play_sound(
        host,
        SOUND,
        at,
        SoundSource::Hostile,
        SOUND_VOLUME,
        0.8 + pitch * 0.2,
        None,
    );
    Some(entity)
}

const fn speed(evil: bool) -> f64 {
    if evil { EVIL_SPEED } else { GOOD_SPEED }
}

const fn damage(evil: bool) -> f32 {
    if evil { EVIL_DAMAGE } else { GOOD_DAMAGE }
}

/// `findTarget() == false || time > 40`: the missile has nothing to chase or has flown too long.
const fn expired(has_target: bool, time: i32) -> bool {
    !has_target || time > MAX_TIME
}

fn length(v: [f64; 3]) -> f64 {
    v.iter().map(|c| c * c).sum::<f64>().sqrt()
}

/// `Vec3.normalize`: a vector shorter than 1e-5 becomes zero.
fn normalise(v: [f64; 3]) -> [f64; 3] {
    let len = length(v);
    if len < NORMALISE_EPSILON {
        [0.0; 3]
    } else {
        v.map(|c| c / len)
    }
}

/// The velocity toward `aim`: the offset normalised times the speed; while young, never downward.
fn steer(from: [f64; 3], aim: [f64; 3], evil: bool, time: i32) -> [f64; 3] {
    let offset = [aim[0] - from[0], aim[1] - from[1], aim[2] - from[2]];
    let mut velocity = normalise(offset).map(|c| c * speed(evil));
    if time < CLIMB_TIME {
        velocity[1] = velocity[1].abs();
    }
    velocity
}

/// An evil missile that has closed to within a block of its locked point is spent.
fn arrived(evil: bool, distance: f64) -> bool {
    evil && distance < ARRIVAL
}

/// The cube around the missile that must touch the target.
fn hit_box(at: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (at.map(|c| c - HIT_RADIUS), at.map(|c| c + HIT_RADIUS))
}

/// An evil missile aims at where its target stood on its first step; a good one at the target's centre.
fn aim_of(state: &MissileState, target_feet: [f64; 3], target_centre: [f64; 3]) -> [f64; 3] {
    if state.evil {
        state.lock.unwrap_or(target_feet)
    } else {
        target_centre
    }
}

fn encode(state: &MissileState, _: &CodecContext) -> Result<Option<Compound>, AttachmentError> {
    let mut fields = vec![
        (KEY_TIME, Tag::Int(state.time)),
        (KEY_EVIL, Tag::Byte(i8::from(state.evil))),
    ];
    if let Some([x, y, z]) = state.lock {
        fields.push((KEY_LOCK_X, Tag::Double(x.to_bits())));
        fields.push((KEY_LOCK_Y, Tag::Double(y.to_bits())));
        fields.push((KEY_LOCK_Z, Tag::Double(z.to_bits())));
    }
    for (name, uuid) in [(KEY_TARGET, state.target), (KEY_OWNER, state.owner)] {
        if let Some(uuid) = uuid {
            fields.push((name, Tag::String(relic::format_uuid(uuid).as_str().into())));
        }
    }
    Ok(Some(compound(fields)))
}

fn read_double(nbt: &Compound, name: &str) -> Option<f64> {
    match nbt.get(&key(name)) {
        Some(Tag::Double(bits)) => Some(f64::from_bits(*bits)),
        _ => None,
    }
}

fn read_uuid(nbt: &Compound, name: &str) -> Option<u128> {
    match nbt.get(&key(name)) {
        Some(Tag::String(raw)) => relic::parse_uuid(&raw.to_string_lossy()),
        _ => None,
    }
}

fn decode(nbt: &Compound, _: &CodecContext) -> Result<MissileState, AttachmentError> {
    let lock = match (
        read_double(nbt, KEY_LOCK_X),
        read_double(nbt, KEY_LOCK_Y),
        read_double(nbt, KEY_LOCK_Z),
    ) {
        (Some(x), Some(y), Some(z)) => Some([x, y, z]),
        _ => None,
    };
    Ok(MissileState {
        time: read_int(nbt, KEY_TIME),
        lock,
        evil: read_bool(nbt, KEY_EVIL, false),
        target: read_uuid(nbt, KEY_TARGET),
        owner: read_uuid(nbt, KEY_OWNER),
    })
}

/// The client needs only the `evil` flag, for the trail's colour.
fn encode_sync(
    state: &MissileState,
    _: &CodecContext,
    _: bool,
) -> Result<Option<Compound>, AttachmentError> {
    Ok(Some(compound(vec![(
        KEY_EVIL,
        Tag::Byte(i8::from(state.evil)),
    )])))
}

fn decode_sync(nbt: &Compound, _: &CodecContext) -> Result<MissileState, AttachmentError> {
    Ok(MissileState {
        evil: read_bool(nbt, KEY_EVIL, false),
        ..MissileState::default()
    })
}

/// The living target `findTarget` keeps while it lives.
fn held_target(host: &dyn ServerHost, level: LevelRef, state: &MissileState) -> Option<EntityRef> {
    let target = level.entity_by_uuid(host, EntityUuid(state.target?))?;
    (host.living(target).is_some() && target.is_alive(host) == Some(true)).then_some(target)
}

/// `getEntitiesOfClass(LivingEntity, box).contains(target)`.
fn touches(host: &dyn ServerHost, level: LevelRef, at: [f64; 3], target: EntityRef) -> bool {
    let (min, max) = hit_box(at);
    let mut touched = false;
    let _ = level.visit_entities_in(host, min, max, &mut |entity| {
        if entity == target {
            touched = true;
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    touched
}

fn strike(host: &mut dyn ServerHost, level: LevelRef, state: &MissileState, target: EntityRef) {
    let owner = state
        .owner
        .and_then(|uuid| level.entity_by_uuid(&*host, EntityUuid(uuid)));
    let source = source_of(&*host, owner);
    let causing = owner.filter(|_| source.names_owner());
    target.hurt(
        host,
        source.damage_type(),
        damage(state.evil),
        causing,
        causing,
    );
}

struct MissilePart;

#[mod_api::sunrise_part]
impl EntityPart for MissilePart {
    /// `MagicMissileEntity.tick`: fly on last tick's velocity, then re-aim, strike and age.
    fn general_entity_tick(&self, event: &mut GeneralEntityTickEvent<'_>) {
        let Some(key) = STATE.get() else {
            return;
        };
        let subject = &mut event.subject;
        let Some((entity, delta)) =
            subject.with_view(|view| (view.handle(), view.delta_movement()))
        else {
            return;
        };
        let host = subject.host();
        let Some(level) = entity.level(&*host) else {
            return;
        };
        let holder = Holder::Entity(entity.id().get());
        let Ok(mut state) = key.get(host, holder, MissileState::clone) else {
            entity.discard(host);
            return;
        };
        let _ = entity.move_by(host, delta, MoveCause::SelfMovement);
        let Some(at) = entity.position(&*host) else {
            return;
        };
        let owner = state
            .owner
            .and_then(|uuid| level.entity_by_uuid(&*host, EntityUuid(uuid)));
        let target = match held_target(&*host, level, &state) {
            Some(target) => Some(target),
            None => {
                let found = pick_target(host, level, at, state.evil, owner);
                state.target = found.and_then(|found| found.uuid(host));
                found
            }
        };
        let Some(target) = target.filter(|_| !expired(true, state.time)) else {
            entity.discard(host);
            return;
        };
        let (Some(feet), Some([_, height])) = (target.position(&*host), target.dimensions(&*host))
        else {
            entity.discard(host);
            return;
        };
        let centre = [feet[0], feet[1] + height / 2.0, feet[2]];
        state.lock.get_or_insert(feet);
        let aim = aim_of(&state, feet, centre);
        let velocity = steer(at, aim, state.evil, state.time);
        subject.with_view(|mut view| view.set_delta_movement(velocity));
        let host = subject.host();
        let spent = arrived(
            state.evil,
            length([aim[0] - at[0], aim[1] - at[1], aim[2] - at[2]]),
        );
        if touches(&*host, level, at, target) {
            strike(host, level, &state, target);
            entity.discard(host);
            return;
        }
        if spent {
            entity.discard(host);
            return;
        }
        state.time += 1;
        let _ = key.set(host, holder, state);
    }
}

pub struct MissileModule;

impl BotaniaModule for MissileModule {
    /// `BotaniaEntities.MAGIC_MISSILE`: `sized(0, 0)`, tracking range 4, update interval 2; saves its flight.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = r.declare_general_entity(
            "magic_missile",
            GeneralEntityCategory::Misc,
            0.0,
            0.0,
            None,
            GeneralSavePolicy::Save,
            true,
            false,
            false,
            None,
            4,
            2,
            1,
            &[],
        );
        let descriptor = AttachmentDescriptor::new(STATE_ID, MissileState::default)
            .serialize(AttachmentCodec::new(encode, decode))
            .sync(AttachmentSyncCodec::new(encode_sync, decode_sync));
        if let Ok(state) = r.register_attachment_type(descriptor) {
            let _ = STATE.set(state);
        }
        r.entity_part(ID, MissilePart);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-12)
    }

    fn context() -> CodecContext {
        CodecContext::default()
    }

    #[test]
    fn a_good_missile_flies_at_point_six_and_an_evil_one_at_point_five() {
        assert_eq!(speed(false), 0.6);
        assert_eq!(speed(true), 0.5);
        let velocity = steer([0.0; 3], [3.0, 0.0, 4.0], false, 20);
        assert!(near(velocity, [0.36, 0.0, 0.48]));
        let evil = steer([0.0; 3], [3.0, 0.0, 4.0], true, 20);
        assert!(near(evil, [0.3, 0.0, 0.4]));
    }

    #[test]
    fn the_speed_is_the_same_whatever_the_distance() {
        for distance in [0.5, 3.0, 12.0] {
            let v = steer([0.0; 3], [0.0, 0.0, distance], false, 20);
            assert!((length(v) - 0.6).abs() < 1e-12);
        }
    }

    #[test]
    fn a_young_missile_never_dives() {
        let v = steer([0.0, 10.0, 0.0], [0.0, 0.0, 5.0], false, 9);
        assert!(v[1] > 0.0);
        assert!((length(v) - 0.6).abs() < 1e-12);
        let old = steer([0.0, 10.0, 0.0], [0.0, 0.0, 5.0], false, 10);
        assert!(old[1] < 0.0);
    }

    #[test]
    fn a_missile_on_its_aim_does_not_divide_by_zero() {
        assert_eq!(steer([1.0, 2.0, 3.0], [1.0, 2.0, 3.0], true, 30), [0.0; 3]);
        assert_eq!(normalise([1.0e-6, 0.0, 0.0]), [0.0; 3]);
        assert!(near(normalise([2.0e-5, 0.0, 0.0]), [1.0, 0.0, 0.0]));
    }

    #[test]
    fn damage_is_twelve_for_evil_and_seven_for_good() {
        assert_eq!(damage(true), 12.0);
        assert_eq!(damage(false), 7.0);
    }

    #[test]
    fn a_missile_with_no_target_or_past_forty_ticks_expires() {
        assert!(expired(false, 0));
        assert!(!expired(true, 0));
        assert!(!expired(true, 40));
        assert!(expired(true, 41));
    }

    #[test]
    fn the_hit_box_is_a_unit_cube_around_the_missile() {
        let (min, max) = hit_box([1.0, 2.0, 3.0]);
        assert_eq!(min, [0.5, 1.5, 2.5]);
        assert_eq!(max, [1.5, 2.5, 3.5]);
    }

    #[test]
    fn the_search_box_reaches_twelve_each_way() {
        let (min, max) = search_box([0.0, 64.0, 0.0]);
        assert_eq!(min, [-12.0, 52.0, -12.0]);
        assert_eq!(max, [12.0, 76.0, 12.0]);
    }

    #[test]
    fn only_an_evil_missile_is_spent_by_arriving() {
        assert!(arrived(true, 0.99));
        assert!(!arrived(true, 1.0));
        assert!(!arrived(false, 0.0));
    }

    #[test]
    fn an_evil_missile_aims_at_its_lock_and_a_good_one_at_the_centre() {
        let feet = [1.0, 0.0, 1.0];
        let centre = [1.0, 0.9, 1.0];
        let mut evil = MissileState {
            evil: true,
            lock: Some([5.0, 5.0, 5.0]),
            ..MissileState::default()
        };
        assert_eq!(aim_of(&evil, feet, centre), [5.0, 5.0, 5.0]);
        evil.lock = None;
        assert_eq!(aim_of(&evil, feet, centre), feet);
        assert_eq!(aim_of(&MissileState::default(), feet, centre), centre);
    }

    #[test]
    fn the_damage_source_follows_the_owner() {
        assert_eq!(Source::of(true, true), Source::Player);
        assert_eq!(Source::of(true, false), Source::Mob);
        assert_eq!(Source::of(false, false), Source::Magic);
        assert_eq!(Source::Player.damage_type(), "minecraft:player_attack");
        assert_eq!(Source::Mob.damage_type(), "minecraft:mob_attack");
        assert_eq!(Source::Magic.damage_type(), "minecraft:magic");
        assert!(Source::Player.names_owner());
        assert!(Source::Mob.names_owner());
        assert!(!Source::Magic.names_owner());
    }

    #[test]
    fn a_player_who_may_harm_another_is_hostile_only_to_themselves() {
        assert!(hostile_rule(Some(true), true));
        assert!(!hostile_rule(Some(false), true));
        assert!(hostile_rule(None, true));
        assert!(!hostile_rule(None, false));
    }

    #[test]
    fn a_good_missile_takes_hostile_mobs_and_untamed_monsters_only() {
        assert!(should_target(true, false, false));
        assert!(should_target(true, true, false));
        assert!(should_target(false, false, true));
        assert!(!should_target(false, true, true));
        assert!(!should_target(false, false, false));
    }

    #[test]
    fn the_saved_flight_round_trips() {
        let state = MissileState {
            time: 17,
            lock: Some([1.5, -2.25, 3.0]),
            evil: true,
            target: Some(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef),
            owner: Some(42),
        };
        let nbt = encode(&state, &context()).unwrap().unwrap();
        assert_eq!(decode(&nbt, &context()).unwrap(), state);
    }

    #[test]
    fn an_unlocked_missile_saves_no_lock_and_reads_back_unlocked() {
        let state = MissileState {
            time: 3,
            ..MissileState::default()
        };
        let nbt = encode(&state, &context()).unwrap().unwrap();
        assert!(nbt.get(&key(KEY_LOCK_Y)).is_none());
        assert!(nbt.get(&key(KEY_TARGET)).is_none());
        assert_eq!(decode(&nbt, &context()).unwrap(), state);
    }

    #[test]
    fn the_save_uses_upstreams_field_names() {
        let state = MissileState {
            lock: Some([0.0; 3]),
            ..MissileState::default()
        };
        let nbt = encode(&state, &context()).unwrap().unwrap();
        for name in ["time", "lockX", "lockY", "lockZ", "evil"] {
            assert!(nbt.get(&key(name)).is_some(), "{name}");
        }
    }

    #[test]
    fn a_save_without_fields_reads_as_a_fresh_missile() {
        assert_eq!(
            decode(&Compound::new(), &context()).unwrap(),
            MissileState::default()
        );
    }

    #[test]
    fn the_client_reads_only_the_evil_flag() {
        let state = MissileState {
            time: 9,
            evil: true,
            target: Some(1),
            owner: Some(2),
            lock: Some([1.0; 3]),
        };
        let nbt = encode_sync(&state, &context(), false).unwrap().unwrap();
        assert_eq!(
            decode_sync(&nbt, &context()).unwrap(),
            MissileState {
                evil: true,
                ..MissileState::default()
            }
        );
    }

    #[test]
    fn the_sound_is_the_missile_under_the_mods_namespace() {
        assert_eq!(SOUND, "botania:missile");
        assert_eq!(ID, "botania:magic_missile");
        assert!(STATE_ID.starts_with("botania:"));
    }
}
