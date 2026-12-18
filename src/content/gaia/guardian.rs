//! The Gaia Guardian entity body and state attachment (docs/slices/s10.md §2.0–2.1; lane s10-guardian-body).
use std::ops::ControlFlow;
use std::sync::OnceLock;

use mod_api::{
    AttachmentCodec, AttachmentDescriptor, AttachmentError, AttachmentKey, AttachmentSyncCodec,
    CodecContext, Compound, EntityPart, EntityRef, EntityTypeKey, EquipmentSlot, Flow, Goal,
    GoalContext, GoalFlags, Holder, Host, LivingRef, RegisterGoalsEvent, Registrar,
    RegistrationContext, ServerHost, Tag,
};

use super::Arena;
use crate::module::BotaniaModule;
use crate::state::{compound, read_bool, read_int};

pub const ID: &str = "botania:doppleganger";
const STATE_ID: &str = "botania:guardian_state";

pub const ARENA_RANGE: i32 = 12;
pub const ARENA_HEIGHT: i32 = 5;
pub const SPAWN_TICKS: i32 = 160;
pub const MAX_HP: f32 = 320.0;
pub const MOB_SPAWN_START: i32 = 20;
pub const MOB_SPAWN_END: i32 = 80;
pub const MOB_SPAWN_BASE: i32 = 800;
pub const MOB_SPAWN_TICKS: i32 = 900;
pub const WAVES: i32 = 10;
pub const WAVE_TIME: i32 = 80;
pub const DAMAGE_CAP: f32 = 32.0;

/// `LookAtPlayerGoal(Player, 18)`'s reach.
const LOOK_RANGE: f64 = 18.0;
/// `LookAtPlayerGoal`'s default per-tick start chance.
const LOOK_CHANCE: f32 = 0.02;
/// `FloatGoal.tick`'s jump chance in water.
const FLOAT_CHANCE: f32 = 0.8;

const KEY_INVUL: &str = "invulTime";
const KEY_AGGRO: &str = "aggro";
const KEY_SOURCE_X: &str = "sourceX";
const KEY_SOURCE_Y: &str = "sourceY";
/// Upstream's spelling (`GG` `addAdditionalSaveData`).
const KEY_SOURCE_Z: &str = "sourcesZ";
const KEY_MOB_SPAWN_TICKS: &str = "mobSpawnTicks";
const KEY_HARD: &str = "hardMode";
const KEY_PLAYER_COUNT: &str = "playerCount";

const SLOTS: [EquipmentSlot; 8] = [
    EquipmentSlot::MainHand,
    EquipmentSlot::OffHand,
    EquipmentSlot::Feet,
    EquipmentSlot::Legs,
    EquipmentSlot::Chest,
    EquipmentSlot::Head,
    EquipmentSlot::Body,
    EquipmentSlot::Saddle,
];

/// A Guardian's fight state. The first eight fields are `GG`'s saved keys; the rest live only while the entity is loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuardianState {
    pub invul_time: i32,
    pub aggro: bool,
    pub mob_spawn_ticks: i32,
    pub source: [i32; 3],
    pub hard_mode: bool,
    pub player_count: i32,
    pub tp_delay: i32,
    pub spawn_landmines: bool,
    pub spawn_pixies: bool,
    pub any_with_armor: bool,
    /// `playersWhoAttacked`, by UUID.
    pub attackers: Vec<u128>,
}

impl Default for GuardianState {
    fn default() -> Self {
        Self {
            invul_time: 0,
            aggro: false,
            mob_spawn_ticks: 0,
            source: [0; 3],
            hard_mode: false,
            player_count: 1,
            tp_delay: 0,
            spawn_landmines: false,
            spawn_pixies: false,
            any_with_armor: false,
            attackers: Vec::new(),
        }
    }
}

impl GuardianState {
    fn fields(&self) -> Compound {
        compound(vec![
            (KEY_INVUL, Tag::Int(self.invul_time)),
            (KEY_AGGRO, Tag::Byte(i8::from(self.aggro))),
            (KEY_MOB_SPAWN_TICKS, Tag::Int(self.mob_spawn_ticks)),
            (KEY_SOURCE_X, Tag::Int(self.source[0])),
            (KEY_SOURCE_Y, Tag::Int(self.source[1])),
            (KEY_SOURCE_Z, Tag::Int(self.source[2])),
            (KEY_HARD, Tag::Byte(i8::from(self.hard_mode))),
            (KEY_PLAYER_COUNT, Tag::Int(self.player_count)),
        ])
    }

    /// `readAdditionalSaveData`: a missing `playerCount` reads as 1, every other key as zero or false.
    fn read(nbt: &Compound) -> Self {
        let has_count = nbt.get(&crate::state::key(KEY_PLAYER_COUNT)).is_some();
        Self {
            invul_time: read_int(nbt, KEY_INVUL),
            aggro: read_bool(nbt, KEY_AGGRO, false),
            mob_spawn_ticks: read_int(nbt, KEY_MOB_SPAWN_TICKS),
            source: [
                read_int(nbt, KEY_SOURCE_X),
                read_int(nbt, KEY_SOURCE_Y),
                read_int(nbt, KEY_SOURCE_Z),
            ],
            hard_mode: read_bool(nbt, KEY_HARD, false),
            player_count: if has_count {
                read_int(nbt, KEY_PLAYER_COUNT)
            } else {
                1
            },
            ..Self::default()
        }
    }

    #[must_use]
    pub const fn arena(&self) -> Arena {
        Arena {
            source: self.source,
            hard: self.hard_mode,
        }
    }

    /// The `/botania info` line, without the entity's health.
    fn describe(&self, health: Option<(f32, f32)>) -> String {
        let [x, y, z] = self.source;
        let health = health.map_or_else(String::new, |(now, max)| {
            format!(", health {now:.1}/{max:.1}")
        });
        format!(
            "Gaia Guardian: invul {}, aggro {}, tpDelay {}, mobSpawnTicks {}, hardMode {}, playerCount {}, source [{x}, {y}, {z}]{health}, attackers {}",
            self.invul_time,
            self.aggro,
            self.tp_delay,
            self.mob_spawn_ticks,
            self.hard_mode,
            self.player_count,
            self.attackers.len(),
        )
    }
}

static TYPE: OnceLock<EntityTypeKey> = OnceLock::new();
static STATE: OnceLock<AttachmentKey<GuardianState>> = OnceLock::new();

/// `botania:guardian_state`, once registered.
#[must_use]
pub fn state_key() -> Option<&'static AttachmentKey<GuardianState>> {
    STATE.get()
}

fn encode(state: &GuardianState, _: &CodecContext) -> Result<Option<Compound>, AttachmentError> {
    Ok(Some(state.fields()))
}

fn decode(nbt: &Compound, _: &CodecContext) -> Result<GuardianState, AttachmentError> {
    Ok(GuardianState::read(nbt))
}

#[must_use]
pub fn is_guardian(host: &dyn Host, entity: EntityRef) -> bool {
    TYPE.get().is_some_and(|ty| entity.kind(host) == Some(*ty))
}

/// Whether `kind` is the Guardian's entity type, for hooks that carry no host.
#[must_use]
pub fn is_guardian_type(kind: Option<EntityTypeKey>) -> bool {
    kind.is_some() && TYPE.get().is_some_and(|ty| kind == Some(*ty))
}

/// A Guardian's state, `None` for any other entity.
#[must_use]
pub fn state(host: &mut dyn Host, entity: EntityRef) -> Option<GuardianState> {
    if !is_guardian(&*host, entity) {
        return None;
    }
    STATE
        .get()?
        .get(
            host,
            Holder::Entity(entity.id().get()),
            GuardianState::clone,
        )
        .ok()
}

/// Replace a Guardian's state; false for any other entity or when the write is refused.
pub fn set_state(host: &mut dyn ServerHost, entity: EntityRef, state: GuardianState) -> bool {
    if !is_guardian(&*host, entity) {
        return false;
    }
    STATE.get().is_some_and(|key| {
        key.set(host, Holder::Entity(entity.id().get()), state)
            .is_ok()
    })
}

/// A Guardian's arena anchor and mode; on the client it reads the synced state.
#[must_use]
pub fn arena_of(host: &mut dyn Host, entity: EntityRef) -> Option<Arena> {
    state(host, entity).map(|state| state.arena())
}

#[must_use]
pub fn readout(host: &mut dyn ServerHost, entity: EntityRef) -> Option<String> {
    let state = state(host, entity)?;
    let living = LivingRef::new(entity);
    let health = living.health(&*host).zip(living.max_health(&*host));
    Some(state.describe(health))
}

/// The client needs the spawn phase, the arena anchor and the mode.
fn encode_sync(
    state: &GuardianState,
    _: &CodecContext,
    _: bool,
) -> Result<Option<Compound>, AttachmentError> {
    Ok(Some(compound(vec![
        (KEY_INVUL, Tag::Int(state.invul_time)),
        (KEY_SOURCE_X, Tag::Int(state.source[0])),
        (KEY_SOURCE_Y, Tag::Int(state.source[1])),
        (KEY_SOURCE_Z, Tag::Int(state.source[2])),
        (KEY_HARD, Tag::Byte(i8::from(state.hard_mode))),
    ])))
}

fn decode_sync(nbt: &Compound, _: &CodecContext) -> Result<GuardianState, AttachmentError> {
    Ok(GuardianState {
        invul_time: read_int(nbt, KEY_INVUL),
        source: [
            read_int(nbt, KEY_SOURCE_X),
            read_int(nbt, KEY_SOURCE_Y),
            read_int(nbt, KEY_SOURCE_Z),
        ],
        hard_mode: read_bool(nbt, KEY_HARD, false),
        ..GuardianState::default()
    })
}

/// The goal that keeps the zombie's own goals from ever running (`FloatGoal` and `LookAtPlayerGoal(Player, 18)` inside).
struct GaiaHold {
    look_ticks: i32,
}

impl Goal for GaiaHold {
    fn flags(&self) -> GoalFlags {
        GoalFlags::MOVE
            .union(GoalFlags::LOOK)
            .union(GoalFlags::JUMP)
    }

    fn can_use(&mut self, _: &mut GoalContext<'_>) -> bool {
        true
    }

    fn is_interruptable(&self) -> bool {
        false
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, cx: &mut GoalContext<'_>) {
        let entity = cx.mob().entity();
        if entity.is_in_water(cx.host()) == Some(true) && cx.random().next_float() < FLOAT_CHANCE {
            cx.jump();
        }
        if self.look_ticks <= 0 && cx.random().next_float() < LOOK_CHANCE {
            self.look_ticks = 40 + cx.random().next_int_bound(40);
        }
        if self.look_ticks > 0 {
            self.look_ticks -= 1;
            if let Some(eye) = nearest_player_eye(cx.host(), entity) {
                cx.look_at(eye);
            } else {
                self.look_ticks = 0;
            }
        }
    }
}

/// The eye of the nearest player within [`LOOK_RANGE`] in the entity's level.
fn nearest_player_eye(host: &dyn Host, entity: EntityRef) -> Option<[f64; 3]> {
    let from = entity.position(host)?;
    let level = entity.level(host)?;
    let mut best: Option<(f64, [f64; 3])> = None;
    let _ = level.visit_online_players(host, &mut |player| {
        let Some(other) = player.body(host).map(mod_api::PlayerBodyRef::entity) else {
            return ControlFlow::Continue(());
        };
        if let (Some(at), Some(eye)) = (other.position(host), other.eye_position(host))
            && other.level(host) == Some(level)
        {
            let distance = distance_squared(from, at);
            if distance <= LOOK_RANGE * LOOK_RANGE && best.is_none_or(|(near, _)| distance < near) {
                best = Some((distance, eye));
            }
        }
        ControlFlow::Continue(())
    });
    best.map(|(_, eye)| eye)
}

fn distance_squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}

/// The target goal that clears any target, so the Guardian never chases through the zombie's own AI.
struct GaiaNoTarget;

impl Goal for GaiaNoTarget {
    fn flags(&self) -> GoalFlags {
        GoalFlags::TARGET
    }

    fn can_use(&mut self, _: &mut GoalContext<'_>) -> bool {
        true
    }

    fn is_interruptable(&self) -> bool {
        false
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn start(&mut self, cx: &mut GoalContext<'_>) {
        cx.set_target(None);
    }

    fn tick(&mut self, cx: &mut GoalContext<'_>) {
        cx.set_target(None);
    }
}

struct GuardianPart;

#[mod_api::sunrise_part]
impl EntityPart for GuardianPart {
    fn register_goals(&self, _: &mut dyn ServerHost, event: &mut RegisterGoalsEvent<'_, '_>) {
        event.goals.add_goal(0, GaiaHold { look_ticks: 0 });
        event.goals.add_target_goal(0, GaiaNoTarget);
    }
}

pub struct GuardianModule;

impl BotaniaModule for GuardianModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = TYPE.set(r.entity_type_key(ID));
        let descriptor = AttachmentDescriptor::new(STATE_ID, GuardianState::default)
            .serialize(AttachmentCodec::new(encode, decode))
            .sync(AttachmentSyncCodec::new(encode_sync, decode_sync));
        if let Ok(key) = r.register_attachment_type(descriptor) {
            let _ = STATE.set(key);
        }
        r.entity_part(ID, GuardianPart);
        // Declared here, not in the content file, so the set can carry armour: the hard mode's 15 needs the attribute to exist.
        let _ = r.declare_entity_attributes(
            "doppleganger",
            "minecraft:zombie",
            [
                ("minecraft:max_health", 320.0),
                ("minecraft:movement_speed", 0.4),
                ("minecraft:attack_damage", 0.0),
                ("minecraft:spawn_reinforcements", 0.0),
                ("minecraft:armor", 0.0),
            ]
            .map(|(name, base)| (name.to_owned(), base))
            .to_vec(),
        );
    }

    /// The join fix-ups run on every join, a load included: fire immunity is not saved, and the zombie template spawns babies and geared.
    fn entity_join_level(
        &self,
        host: &mut dyn ServerHost,
        event: &mut mod_api::EntityJoinLevelEvent<'_>,
    ) -> Flow {
        if event.kind != ID {
            return Flow::Continue;
        }
        let entity = event.subject;
        entity.set_fire_immunity(host, true);
        if let Some(mob) = host.mob(entity) {
            mob.set_baby(host, false);
            mob.set_can_pick_up_loot(host, false);
            mob.set_persistence_required(host);
        }
        let living = LivingRef::new(entity);
        for slot in SLOTS {
            let _ = living.set_equipment(host, slot, None);
        }
        Flow::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> GuardianState {
        GuardianState {
            invul_time: 160,
            aggro: true,
            mob_spawn_ticks: 123,
            source: [-4, 70, 9],
            hard_mode: true,
            player_count: 3,
            tp_delay: 7,
            spawn_landmines: true,
            spawn_pixies: true,
            any_with_armor: true,
            attackers: vec![1, 2],
        }
    }

    #[test]
    fn constants_match_the_jar() {
        assert_eq!((ARENA_RANGE, ARENA_HEIGHT, SPAWN_TICKS), (12, 5, 160));
        assert_eq!(MAX_HP, 320.0);
        assert_eq!((MOB_SPAWN_START, MOB_SPAWN_END), (20, 80));
        assert_eq!((MOB_SPAWN_BASE, MOB_SPAWN_TICKS), (800, 900));
        assert_eq!((WAVES, WAVE_TIME), (10, 80));
        assert_eq!(DAMAGE_CAP, 32.0);
    }

    #[test]
    fn a_new_guardian_has_one_player_and_nothing_else() {
        let state = GuardianState::default();
        assert_eq!(state.player_count, 1);
        assert_eq!(state.invul_time, 0);
        assert!(!state.aggro && !state.hard_mode);
        assert_eq!(state.source, [0; 3]);
        assert!(state.attackers.is_empty());
    }

    #[test]
    fn the_saved_keys_keep_upstreams_names_including_sources_z() {
        let nbt = sample().fields();
        for name in [
            "invulTime",
            "aggro",
            "mobSpawnTicks",
            "sourceX",
            "sourceY",
            "sourcesZ",
            "hardMode",
            "playerCount",
        ] {
            assert!(nbt.get(&crate::state::key(name)).is_some(), "{name}");
        }
        assert!(nbt.get(&crate::state::key("sourceZ")).is_none());
        assert_eq!(nbt.len(), 8);
    }

    #[test]
    fn saved_fields_round_trip_and_runtime_fields_reset() {
        let read = GuardianState::read(&sample().fields());
        let expected = GuardianState {
            tp_delay: 0,
            spawn_landmines: false,
            spawn_pixies: false,
            any_with_armor: false,
            attackers: Vec::new(),
            ..sample()
        };
        assert_eq!(read, expected);
    }

    #[test]
    fn a_save_without_a_player_count_reads_one() {
        let mut nbt = sample().fields();
        nbt.remove(&crate::state::key(KEY_PLAYER_COUNT));
        assert_eq!(GuardianState::read(&nbt).player_count, 1);
    }

    #[test]
    fn an_explicit_zero_player_count_is_kept() {
        let mut state = sample();
        state.player_count = 0;
        assert_eq!(GuardianState::read(&state.fields()).player_count, 0);
    }

    #[test]
    fn an_empty_save_reads_the_defaults() {
        assert_eq!(
            GuardianState::read(&Compound::new()),
            GuardianState::default()
        );
    }

    #[test]
    fn the_codec_round_trips_through_the_attachment_functions() {
        let cx = CodecContext::default();
        let nbt = encode(&sample(), &cx).unwrap().unwrap();
        assert_eq!(decode(&nbt, &cx).unwrap().source, [-4, 70, 9]);
    }

    #[test]
    fn the_arena_carries_the_source_and_the_mode() {
        assert_eq!(
            sample().arena(),
            Arena {
                source: [-4, 70, 9],
                hard: true
            }
        );
        assert!(!GuardianState::default().arena().hard);
    }

    #[test]
    fn the_readout_lists_every_field_the_spec_names() {
        let line = sample().describe(Some((160.0, 320.0)));
        for part in [
            "invul 160",
            "aggro true",
            "tpDelay 7",
            "mobSpawnTicks 123",
            "hardMode true",
            "playerCount 3",
            "source [-4, 70, 9]",
            "health 160.0/320.0",
            "attackers 2",
        ] {
            assert!(line.contains(part), "{part} in {line}");
        }
    }

    #[test]
    fn the_sync_carries_the_phase_the_anchor_and_the_mode() {
        let cx = CodecContext::default();
        let nbt = encode_sync(&sample(), &cx, false).unwrap().unwrap();
        let read = decode_sync(&nbt, &cx).unwrap();
        assert_eq!(
            (read.invul_time, read.source, read.hard_mode),
            (160, [-4, 70, 9], true)
        );
        assert!(!read.aggro && read.attackers.is_empty());
    }

    #[test]
    fn the_readout_omits_health_when_it_is_unreadable() {
        assert!(!GuardianState::default().describe(None).contains("health"));
    }

    #[test]
    fn the_hold_goal_claims_move_look_and_jump_and_cannot_be_interrupted() {
        let hold = GaiaHold { look_ticks: 0 };
        let flags = hold.flags();
        assert!(flags.contains(GoalFlags::MOVE));
        assert!(flags.contains(GoalFlags::LOOK));
        assert!(flags.contains(GoalFlags::JUMP));
        assert!(!flags.contains(GoalFlags::TARGET));
        assert!(!hold.is_interruptable());
    }

    #[test]
    fn the_no_target_goal_claims_only_target_and_cannot_be_interrupted() {
        assert_eq!(GaiaNoTarget.flags(), GoalFlags::TARGET);
        assert!(!GaiaNoTarget.is_interruptable());
    }

    #[test]
    fn the_distance_is_squared_euclidean() {
        assert_eq!(distance_squared([0.0; 3], [3.0, 4.0, 12.0]), 169.0);
    }
}
