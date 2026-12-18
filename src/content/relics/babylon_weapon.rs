//! The Babylon weapon entity spawned by the Key of the King's Law (docs/slices/s10.md §3.3; lane s10-king-key).
use std::ops::ControlFlow;
use std::sync::{Mutex, OnceLock, PoisonError};

use mod_api::{
    AttachmentCodec, AttachmentDescriptor, AttachmentError, AttachmentSyncCodec, ClipBlock,
    ClipFluid, ClipOutcome, CodecContext, CollisionContext, Compound, EntityPart, EntityRef,
    EntitySpawn, EntityTypeKey, ExplosionInteraction, ExplosionSettings, GeneralEntityCategory,
    GeneralEntityTickEvent, GeneralSavePolicy, Hand, Holder, Host, ItemKey, LevelRef, LivingRef,
    PlayerRef, Registrar, ServerHost, SoundSource, SpawnBody, Tag,
};

use crate::client::babylon_render::{self, Look};
use crate::content::particles::{self, WispData};
use crate::content::relics::{king_key, relic};
use crate::state::{compound, key, read_bool, read_float, read_int};

pub const ID: &str = "botania:babylon_weapon";
pub const STATE_ID: &str = "botania:babylon_weapon_state";
pub const KEY_EXPLOSION: &str = "botania:key_explosion";
pub const SPAWN_SOUND: &str = "botania:babylon_spawn";
pub const ATTACK_SOUND: &str = "botania:babylon_attack";
const PLAYER_ATTACK: &str = "minecraft:player_attack";

/// `BabylonWeaponEntity`: `KeyOfTheKingsLawItem.WEAPON_TYPES` models to pick from.
pub const VARIETIES: i32 = king_key::WEAPON_TYPES;
/// The ray from the owner's eyes that picks the target (`ToolCommons.raytraceFromEntity(player, 64, true)`).
pub const REACH: f64 = 64.0;
/// Blocks per tick once launched.
pub const ATTACK_SPEED: f64 = 2.0;
pub const DAMAGE: f32 = 20.0;
pub const EXPLOSION_POWER: f32 = 3.0;
/// A weapon that has flown this long past its delay is discarded.
pub const LIFETIME: i32 = 200;
/// The swept box is grown by this much on every side before it looks for living entities.
const SWEEP_MARGIN: f64 = 2.0;
/// `ProjectileUtil.getEntityHitResult`'s grow of an entity's box.
const HIT_MARGIN: f64 = 0.3;
/// Upstream is `sized(0, 0)`; the engine never draws an entity with a zero box (checked in game), so give it one.
const BOX_SIZE: f64 = 1.0;
const CHARGE_SOUND_ODDS: i32 = 20;
const WISP_SIZE: f32 = 0.3;
/// `hurtTime` runs 10 to 0 while the damage cooldown runs 20 to 10, so one reads the other.
const HURT_TIME_COOLDOWN: i32 = 10;

const KEY_CHARGING: &str = "charging";
const KEY_VARIETY: &str = "variety";
const KEY_CHARGE_TICKS: &str = "chargeTicks";
const KEY_LIVE_TICKS: &str = "liveTicks";
const KEY_DELAY: &str = "delay";
const KEY_ROTATION: &str = "rotation";
const KEY_OWNER: &str = "Owner";

/// The weapon's saved fields; the first six are `SynchedEntityData` upstream and reach the client.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WeaponState {
    pub owner: Option<u128>,
    pub charging: bool,
    pub variety: i32,
    pub charge_ticks: i32,
    pub live_ticks: i32,
    pub delay: i32,
    pub rotation: f32,
}

impl WeaponState {
    fn fields(&self) -> Compound {
        let mut nbt = compound(vec![
            (KEY_CHARGING, Tag::Byte(i8::from(self.charging))),
            (KEY_VARIETY, Tag::Int(self.variety)),
            (KEY_CHARGE_TICKS, Tag::Int(self.charge_ticks)),
            (KEY_LIVE_TICKS, Tag::Int(self.live_ticks)),
            (KEY_DELAY, Tag::Int(self.delay)),
            (KEY_ROTATION, Tag::Float(self.rotation.to_bits())),
        ]);
        if let Some(owner) = self.owner {
            let formatted = relic::format_uuid(owner);
            nbt.insert(key(KEY_OWNER), Tag::String(formatted.as_str().into()));
        }
        nbt
    }

    fn read(nbt: &Compound) -> Self {
        let owner = match nbt.get(&key(KEY_OWNER)) {
            Some(Tag::String(raw)) => relic::parse_uuid(&raw.to_string_lossy()),
            _ => None,
        };
        Self {
            owner,
            charging: read_bool(nbt, KEY_CHARGING, false),
            variety: read_int(nbt, KEY_VARIETY),
            charge_ticks: read_int(nbt, KEY_CHARGE_TICKS),
            live_ticks: read_int(nbt, KEY_LIVE_TICKS),
            delay: read_int(nbt, KEY_DELAY),
            rotation: read_float(nbt, KEY_ROTATION),
        }
    }

    const fn look(&self) -> Look {
        Look {
            variety: self.variety,
            charge_ticks: self.charge_ticks,
            live_ticks: self.live_ticks,
            delay: self.delay,
            rotation: self.rotation,
        }
    }
}

/// What a weapon does with its velocity this tick (`BabylonWeaponEntity.tick`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The owner still charges the key: hover, count charge ticks.
    Charging,
    /// Released, waiting out its own delay.
    Waiting,
    /// The tick the delay runs out: pick a target and go.
    Launch,
    /// On its way.
    Flying,
}

#[must_use]
pub const fn phase(charging: bool, live_ticks: i32, delay: i32) -> Phase {
    if charging && live_ticks == 0 {
        Phase::Charging
    } else if live_ticks < delay {
        Phase::Waiting
    } else if live_ticks == delay {
        Phase::Launch
    } else {
        Phase::Flying
    }
}

/// Whether the weapon has flown past its time (`liveTicks > 200 + delay`).
#[must_use]
pub const fn expired(live_ticks: i32, delay: i32) -> bool {
    live_ticks > LIFETIME + delay
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// `Vec3.normalize` then `scale`; a vector shorter than 1e-5 stays at rest as `Vec3.normalize` does.
fn normalized_scaled(v: [f64; 3], by: f64) -> [f64; 3] {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if length < 1.0e-5 {
        return [0.0; 3];
    }
    v.map(|c| c / length * by)
}

/// Where the weapon aims: the block the ray hit, centred, else 64 blocks along the look from the owner's feet.
#[must_use]
pub fn target_point(block: Option<[i32; 3]>, look: [f64; 3], feet: [f64; 3]) -> [f64; 3] {
    block.map_or_else(
        || add(look.map(|c| c * REACH), feet),
        |pos| pos.map(|c| f64::from(c) + 0.5),
    )
}

/// The launch velocity: from the weapon's centre towards `target`, two blocks a tick.
#[must_use]
pub fn launch_velocity(target: [f64; 3], centre: [f64; 3]) -> [f64; 3] {
    normalized_scaled(sub(target, centre), ATTACK_SPEED)
}

/// The box the weapon swept last tick, grown by two (`AABB(pos, xOld).inflate(2)`).
#[must_use]
pub fn sweep_box(pos: [f64; 3], previous: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let min = std::array::from_fn(|i| pos[i].min(previous[i]) - SWEEP_MARGIN);
    let max = std::array::from_fn(|i| pos[i].max(previous[i]) + SWEEP_MARGIN);
    (min, max)
}

/// Where the weapon was a tick ago: a flying weapon moved by its velocity, any other has not moved.
#[must_use]
pub fn previous_position(pos: [f64; 3], velocity: [f64; 3], phase: Phase) -> [f64; 3] {
    if phase == Phase::Flying {
        sub(pos, velocity)
    } else {
        pos
    }
}

static TYPE: OnceLock<EntityTypeKey> = OnceLock::new();
static STATE: OnceLock<mod_api::AttachmentKey<WeaponState>> = OnceLock::new();
static KING_KEY: OnceLock<ItemKey> = OnceLock::new();

#[must_use]
pub fn is_weapon(host: &dyn Host, entity: EntityRef) -> bool {
    TYPE.get().is_some_and(|ty| entity.kind(host) == Some(*ty))
}

fn encode(state: &WeaponState, _: &CodecContext) -> Result<Option<Compound>, AttachmentError> {
    Ok(Some(state.fields()))
}

fn decode(nbt: &Compound, _: &CodecContext) -> Result<WeaponState, AttachmentError> {
    Ok(WeaponState::read(nbt))
}

fn encode_sync(
    state: &WeaponState,
    _: &CodecContext,
    _: bool,
) -> Result<Option<Compound>, AttachmentError> {
    Ok(Some(state.fields()))
}

/// Spawn a weapon for `owner` at `at` (`KeyOfTheKingsLawItem.onUseTick`'s `new BabylonWeaponEntity`).
pub fn spawn(
    host: &mut dyn ServerHost,
    level: LevelRef,
    owner: PlayerRef,
    at: [f64; 3],
    yaw: f32,
    state: WeaponState,
) -> Option<EntityRef> {
    let key = STATE.get()?;
    let mut spawn = EntitySpawn::new(SpawnBody::General);
    spawn.rotation = Some([yaw, 0.0]);
    let owner_entity = owner.body(&*host)?.entity();
    spawn.owner = Some(owner_entity);
    let entity = level.spawn_entity(host, ID, at, &spawn)?;
    let state = WeaponState {
        owner: Some(owner.uuid()),
        ..state
    };
    if key
        .set(host, Holder::Entity(entity.id().get()), state)
        .is_err()
    {
        entity.discard(host);
        return None;
    }
    Some(entity)
}

/// `PlayerHelper.getFirstHeldItem(owner, king_key)` then `KeyOfTheKingsLawItem.isCharging`.
fn owner_is_charging(host: &dyn Host, owner: PlayerRef) -> bool {
    let Some(item) = KING_KEY.get() else {
        return false;
    };
    let Some(body) = owner.body(host) else {
        return false;
    };
    let living = LivingRef::new(body.entity());
    [Hand::Main, Hand::Off]
        .into_iter()
        .find_map(|hand| {
            living.with_hand_item(host, hand, |view| {
                (view.item() == *item).then(|| king_key::read_charging(&view))
            })?
        })
        .unwrap_or(false)
}

/// The nearest thing the weapon flies into this tick; `None` when the way is clear.
fn hit_ahead(
    host: &dyn Host,
    level: LevelRef,
    weapon: EntityRef,
    owner: EntityRef,
    from: [f64; 3],
    to: [f64; 3],
) -> bool {
    let block = matches!(
        level.clip(
            host,
            from,
            to,
            ClipBlock::Collider,
            ClipFluid::None,
            CollisionContext::Entity(weapon),
        ),
        Ok(ClipOutcome::Hit(hit)) if !hit.miss
    );
    if block {
        return true;
    }
    let mut accept = |entity: EntityRef| {
        entity != owner
            && entity.is_alive(host) == Some(true)
            && entity.spectator(host) != Some(true)
            && host.item_entity(entity).is_none()
            && !is_weapon(host, entity)
    };
    matches!(
        level.ray_trace_nearest_entity(host, from, to, HIT_MARGIN, Some(weapon), &mut accept),
        Ok(Some(_))
    )
}

/// The living entities in `min..max` the weapon may strike: not the owner, not recently hurt.
fn victims(
    host: &dyn Host,
    level: LevelRef,
    owner: EntityRef,
    bounds: ([f64; 3], [f64; 3]),
) -> Vec<EntityRef> {
    let mut found = Vec::new();
    let _ = level.visit_entities_in(host, bounds.0, bounds.1, &mut |entity| {
        if entity != owner
            && entity.is_alive(host) == Some(true)
            && host.living(entity).is_some()
            && entity.damage_cooldown_time(host).unwrap_or(0) <= HURT_TIME_COOLDOWN
        {
            found.push(entity);
        }
        ControlFlow::Continue(())
    });
    found
}

/// Weapons to retire at the end of the tick: the engine flushes pending removals when a part explodes, which shortens the general-entity list under its own walk.
static RETIRING: Mutex<Vec<(u32, Option<[f64; 3]>)>> = Mutex::new(Vec::new());

/// `explodeAndDie` (blast at a point) or a plain discard (`None`), run by [`flush`].
fn retire(weapon: EntityRef, blast: Option<[f64; 3]>) {
    RETIRING
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((weapon.id().get(), blast));
}

/// Run the queued retirements: `explodeAndDie` (power 3, no block damage, damage type `botania:key_explosion`) or a discard.
pub fn flush(host: &mut dyn ServerHost) {
    let queue = std::mem::take(&mut *RETIRING.lock().unwrap_or_else(PoisonError::into_inner));
    for (id, blast) in queue {
        let Some(weapon) = host.entity(id) else {
            continue;
        };
        if let (Some(at), Some(level)) = (blast, weapon.level(&*host)) {
            let settings = ExplosionSettings {
                damage_type: Some(KEY_EXPLOSION.to_owned()),
                ..ExplosionSettings::default()
            };
            let _ = level.explode(
                host,
                Some(weapon),
                at,
                EXPLOSION_POWER,
                false,
                ExplosionInteraction::None,
                settings,
            );
        }
        weapon.discard(host);
    }
}

/// `base + level.random.nextFloat() * 3`: the pitch of every weapon sound.
pub fn random_pitch(host: &mut dyn ServerHost, level: LevelRef, base: f32) -> f32 {
    base + level
        .with_random(host, |random| random.next_float())
        .unwrap_or(0.0)
        * 3.0
}

fn wisp(host: &mut dyn ServerHost, level: LevelRef, at: [f64; 3]) {
    if let Some(wisp) = particles::WISP.get() {
        let options = wisp.options(WispData::new(WISP_SIZE, 1.0, 1.0, 0.0));
        level.send_particles(host, &options, None, at, [0.0; 3], 0.0, 0);
    }
}

struct WeaponPart;

#[mod_api::sunrise_part]
impl EntityPart for WeaponPart {
    fn general_entity_tick(&self, event: &mut GeneralEntityTickEvent<'_>) {
        let Some(key) = STATE.get() else {
            return;
        };
        let subject = &mut event.subject;
        let Some((weapon, pos, velocity)) =
            subject.with_view(|view| (view.handle(), view.position(), view.delta_movement()))
        else {
            return;
        };
        let host = subject.host();
        let Some(level) = weapon.level(&*host) else {
            return;
        };
        let holder = Holder::Entity(weapon.id().get());
        let Ok(mut state) = key.get(host, holder, WeaponState::clone) else {
            retire(weapon, None);
            return;
        };
        let owner = state
            .owner
            .and_then(|uuid| host.player(uuid))
            .and_then(|owner| {
                let body = owner.body(&*host)?;
                (body.entity().is_alive(&*host) == Some(true)).then_some((owner, body.entity()))
            });
        let Some((owner, owner_entity)) = owner else {
            retire(weapon, None);
            return;
        };
        let charging_now = owner_is_charging(&*host, owner);
        if state.charging != charging_now {
            state.charging = charging_now;
        }
        let step = phase(state.charging, state.live_ticks, state.delay);
        let centre = pos; // upstream's box is 0 high, so its centre is the position
        let mut motion = velocity;
        match step {
            Phase::Charging => {
                motion = [0.0; 3];
                state.charge_ticks += 1;
                let chime = level
                    .with_random(host, |random| random.next_int_bound(CHARGE_SOUND_ODDS))
                    == Some(0);
                if chime {
                    let pitch = random_pitch(host, level, 1.0);
                    level.play_sound(
                        host,
                        SPAWN_SOUND,
                        pos,
                        SoundSource::Players,
                        0.1,
                        pitch,
                        None,
                    );
                }
            }
            Phase::Waiting => motion = [0.0; 3],
            Phase::Launch => {
                let look = owner_entity.view_vector(&*host).unwrap_or([0.0, 0.0, 1.0]);
                let feet = owner_entity.position(&*host).unwrap_or(pos);
                let block = owner_entity
                    .pick(&*host, REACH, true)
                    .filter(|hit| !hit.miss)
                    .map(|hit| hit.block);
                motion = launch_velocity(target_point(block, look, feet), centre);
                let pitch = random_pitch(host, level, 0.1);
                level.play_sound(
                    host,
                    ATTACK_SOUND,
                    pos,
                    SoundSource::Players,
                    2.0,
                    pitch,
                    None,
                );
            }
            Phase::Flying => {}
        }
        if step != Phase::Charging {
            state.live_ticks += 1;
            let previous = previous_position(pos, velocity, step);
            if let Some(victim) =
                victims(&*host, level, owner_entity, sweep_box(pos, previous)).first()
            {
                let _ = victim.hurt(
                    host,
                    PLAYER_ATTACK,
                    DAMAGE,
                    Some(owner_entity),
                    Some(owner_entity),
                );
                let _ = key.set(host, holder, state);
                retire(weapon, Some(pos));
                return;
            }
        }
        let next = add(pos, motion);
        if motion != [0.0; 3] && hit_ahead(&*host, level, weapon, owner_entity, pos, next) {
            let _ = key.set(host, holder, state);
            retire(weapon, Some(pos));
            return;
        }
        let flying_on = state.live_ticks > state.delay;
        let expired = expired(state.live_ticks, state.delay);
        let _ = key.set(host, holder, state);
        if expired {
            retire(weapon, None);
            return;
        }
        if motion != [0.0; 3] {
            let _ = weapon.set_pos(host, next);
        }
        subject.with_view(|mut view| view.set_delta_movement(motion));
        if flying_on {
            wisp(subject.host(), level, next);
        }
    }
}

/// Register the entity type, its state and tick part, and the king key lookup its owner check needs.
pub fn register(r: &mut dyn Registrar) {
    if let Ok(ty) = r.declare_general_entity(
        "babylon_weapon",
        GeneralEntityCategory::Misc,
        BOX_SIZE,
        BOX_SIZE,
        None,
        GeneralSavePolicy::Save,
        false,
        false,
        true,
        None,
        6,
        10,
        1,
        &[],
    ) {
        let _ = TYPE.set(ty);
    }
    let descriptor = AttachmentDescriptor::new(STATE_ID, WeaponState::default)
        .serialize(AttachmentCodec::new(encode, decode))
        .sync(AttachmentSyncCodec::new(encode_sync, decode_sync));
    if let Ok(state) = r.register_attachment_type(descriptor) {
        babylon_render::bind_look(state.clone(), WeaponState::look);
        let _ = STATE.set(state);
    }
    let _ = KING_KEY.set(r.item_key(king_key::ID));
    r.entity_part(ID, WeaponPart);
}

fn decode_sync(nbt: &Compound, _: &CodecContext) -> Result<WeaponState, AttachmentError> {
    Ok(WeaponState::read(nbt))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNER: u128 = 0x0123_4567_89ab_cdef_fedc_ba98_7654_3210;

    fn weapon() -> WeaponState {
        WeaponState {
            owner: Some(OWNER),
            charging: true,
            variety: 7,
            charge_ticks: 41,
            live_ticks: 3,
            delay: 12,
            rotation: -135.5,
        }
    }

    #[test]
    fn the_state_round_trips_through_its_saved_keys() {
        let state = weapon();
        assert_eq!(WeaponState::read(&state.fields()), state);
        let ownerless = WeaponState {
            owner: None,
            ..state
        };
        assert_eq!(WeaponState::read(&ownerless.fields()), ownerless);
    }

    #[test]
    fn the_saved_keys_are_upstream_s() {
        let nbt = weapon().fields();
        for name in [
            "charging",
            "variety",
            "chargeTicks",
            "liveTicks",
            "delay",
            "rotation",
            "Owner",
        ] {
            assert!(nbt.get(&key(name)).is_some(), "{name}");
        }
        assert_eq!(
            nbt.get(&key("Owner")),
            Some(&Tag::String("01234567-89ab-cdef-fedc-ba9876543210".into()))
        );
    }

    #[test]
    fn an_unreadable_save_loads_as_a_resting_weapon() {
        let loaded = WeaponState::read(&Compound::new());
        assert_eq!(loaded, WeaponState::default());
        let bad_owner = compound(vec![(KEY_OWNER, Tag::String("garbage".into()))]);
        assert_eq!(WeaponState::read(&bad_owner).owner, None);
    }

    #[test]
    fn the_client_look_carries_only_what_the_renderer_draws() {
        assert_eq!(
            weapon().look(),
            Look {
                variety: 7,
                charge_ticks: 41,
                live_ticks: 3,
                delay: 12,
                rotation: -135.5,
            }
        );
    }

    #[test]
    fn a_charging_weapon_that_has_not_flown_hovers() {
        assert_eq!(phase(true, 0, 0), Phase::Charging);
        assert_eq!(phase(true, 0, 19), Phase::Charging);
    }

    #[test]
    fn a_released_weapon_waits_its_delay_then_launches_once() {
        assert_eq!(phase(false, 0, 0), Phase::Launch);
        assert_eq!(phase(false, 0, 3), Phase::Waiting);
        assert_eq!(phase(false, 2, 3), Phase::Waiting);
        assert_eq!(phase(false, 3, 3), Phase::Launch);
        assert_eq!(phase(false, 4, 3), Phase::Flying);
        assert_eq!(phase(false, 150, 3), Phase::Flying);
    }

    #[test]
    fn a_weapon_that_started_flying_ignores_a_key_charged_again() {
        assert_eq!(phase(true, 1, 0), Phase::Flying);
        assert_eq!(phase(true, 2, 5), Phase::Waiting);
        assert_eq!(phase(true, 5, 5), Phase::Launch);
    }

    #[test]
    fn a_weapon_lives_two_hundred_ticks_past_its_delay() {
        assert!(!expired(200, 0));
        assert!(expired(201, 0));
        assert!(!expired(215, 15));
        assert!(expired(216, 15));
        assert!(!expired(0, 19));
    }

    #[test]
    fn the_target_is_the_hit_block_s_centre_or_sixty_four_blocks_out() {
        assert_eq!(
            target_point(Some([3, 64, -7]), [0.0, 0.0, 1.0], [9.0, 9.0, 9.0]),
            [3.5, 64.5, -6.5]
        );
        assert_eq!(
            target_point(None, [0.0, 0.5, 0.5], [10.0, 64.0, -2.0]),
            [10.0, 96.0, 30.0]
        );
    }

    #[test]
    fn the_launch_velocity_is_two_blocks_a_tick_towards_the_target() {
        let velocity = launch_velocity([10.0, 5.0, 0.0], [0.0, 5.0, 0.0]);
        assert_eq!(velocity, [2.0, 0.0, 0.0]);
        let diagonal = launch_velocity([3.0, 4.0, 0.0], [0.0, 0.0, 0.0]);
        assert!((diagonal[0] - 1.2).abs() < 1e-12 && (diagonal[1] - 1.6).abs() < 1e-12);
        let speed = diagonal.iter().map(|c| c * c).sum::<f64>().sqrt();
        assert!((speed - ATTACK_SPEED).abs() < 1e-12);
    }

    #[test]
    fn a_target_on_top_of_the_weapon_gives_no_velocity() {
        assert_eq!(launch_velocity([1.0, 2.0, 3.0], [1.0, 2.0, 3.0]), [0.0; 3]);
        assert_eq!(
            launch_velocity([1.000_001, 2.0, 3.0], [1.0, 2.0, 3.0]),
            [0.0; 3]
        );
    }

    #[test]
    fn the_sweep_box_spans_both_positions_and_grows_by_two() {
        let (min, max) = sweep_box([4.0, 70.0, 1.0], [2.0, 72.0, 1.0]);
        assert_eq!(min, [0.0, 68.0, -1.0]);
        assert_eq!(max, [6.0, 74.0, 3.0]);
        let (min, max) = sweep_box([1.0, 1.0, 1.0], [1.0, 1.0, 1.0]);
        assert_eq!((min, max), ([-1.0; 3], [3.0; 3]));
    }

    #[test]
    fn only_a_flying_weapon_has_moved_since_last_tick() {
        let pos = [10.0, 20.0, 30.0];
        let velocity = [2.0, 0.0, -2.0];
        assert_eq!(
            previous_position(pos, velocity, Phase::Flying),
            [8.0, 20.0, 32.0]
        );
        for phase in [Phase::Charging, Phase::Waiting, Phase::Launch] {
            assert_eq!(previous_position(pos, velocity, phase), pos);
        }
    }

    #[test]
    fn the_constants_match_upstream() {
        assert_eq!(VARIETIES, 12);
        assert_eq!(DAMAGE, 20.0);
        assert_eq!(EXPLOSION_POWER, 3.0);
        assert_eq!(REACH, 64.0);
        assert_eq!(ID, "botania:babylon_weapon");
        assert_eq!(KEY_EXPLOSION, "botania:key_explosion");
    }
}
