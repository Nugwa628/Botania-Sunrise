//! The mana burst (`ManaBurstEntity`): a general entity flying from a spreader to the first receiver its path hits.
use std::sync::OnceLock;

use mod_api::{
    AttachmentCodec, AttachmentDescriptor, AttachmentError, AttachmentKey, BlockFace, BlockKey,
    ClipBlock, ClipError, ClipFluid, ClipOutcome, CodecContext, CollisionContext, Compound,
    EntityPart, EntityRef, EntitySpawn, EntityTypeKey, GeneralEntityCategory,
    GeneralEntityTickEvent, GeneralSavePolicy, Holder, Host, ItemStack, LevelRef, Registrar,
    RegistrationContext, ServerHost, SpawnBody, Tag, TagKey,
};

use crate::content::lens::{self, BurstProps, LensKind};
use crate::content::relics::relic;
use crate::content::{particles, spreader, terra_tools};
use crate::mana;
use crate::module::BotaniaModule;
use crate::runtime::{self, BlockClip, BurstStep, BurstWorld, Target};
use crate::state::{self, key, read_bool, read_float, read_int};

/// `BotaniaEntities.MANA_BURST`.
pub const KIND: &str = "botania:mana_burst";

/// Upstream's `TAG_*` keys, plus the port's float loss accumulator.
pub const KEY_MANA: &str = "mana";
pub const KEY_STARTING_MANA: &str = "startingMana";
pub const KEY_MIN_MANA_LOSS: &str = "minManaLoss";
pub const KEY_MANA_LOSS_TICK: &str = "manaLossTick";
pub const KEY_ACCUMULATED_LOSS: &str = "accumulatedLoss";
pub const KEY_TICKS_EXISTED: &str = "ticksExisted";
pub const KEY_COLOR: &str = "color";
pub const KEY_SPREADER: [&str; 3] = ["spreaderX", "spreaderY", "spreaderZ"];
pub const KEY_LEFT_SOURCE: &str = "leftSource";
pub const KEY_LAST_COLLISION: [&str; 3] = ["lastCollisionX", "lastCollisionY", "lastCollisionZ"];
pub const KEY_GRAVITY: &str = "gravity";
pub const KEY_LENS_STACK: &str = "lensStack";
/// The burst's velocity as three doubles (vanilla's `Motion`); absent in a slice-2 save.
pub const KEY_MOTION: &str = "motion";
/// Optional player-fired burst metadata keys (`botania:burst_meta`).
pub const KEY_THROWER: &str = "thrower";

/// Saved metadata for entity-fired bursts (such as the Terra Blade's `lensStack` and `thrower` UUID).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BurstMeta {
    pub lens_item: Option<String>,
    pub thrower: Option<u128>,
}

impl BurstMeta {
    #[must_use]
    pub fn fields(&self) -> Compound {
        let mut nbt = Compound::new();
        if let Some(ref id) = self.lens_item {
            nbt.insert(
                key(KEY_LENS_STACK),
                Tag::Compound(state::compound(vec![
                    ("id", Tag::String(id.as_str().into())),
                    ("count", Tag::Int(1)),
                ])),
            );
        }
        if let Some(uuid) = self.thrower {
            let formatted = relic::format_uuid(uuid);
            nbt.insert(key(KEY_THROWER), Tag::String(formatted.as_str().into()));
        }
        nbt
    }

    #[must_use]
    pub fn read(nbt: &Compound) -> Self {
        let lens_item = match nbt.get(&key(KEY_LENS_STACK)) {
            Some(Tag::Compound(stack)) => match stack.get(&key("id")) {
                Some(Tag::String(id)) => Some(id.to_string_lossy()),
                _ => None,
            },
            Some(Tag::String(id)) => Some(id.to_string_lossy()),
            _ => None,
        };
        let thrower = match nbt.get(&key(KEY_THROWER)) {
            Some(Tag::String(raw)) => relic::parse_uuid(&raw.to_string_lossy()),
            _ => None,
        };
        Self { lens_item, thrower }
    }
}

/// The burst's own state (`botania:burst_state`); position and velocity are the entity's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BurstState {
    pub mana: i32,
    pub starting_mana: i32,
    pub min_mana_loss: i32,
    pub loss_per_tick: f32,
    pub accumulated_loss: f32,
    pub ticks_existed: i32,
    pub color: u32,
    pub source: [i32; 3],
    pub left_source: bool,
    pub last_collision: Option<[i32; 3]>,
    pub gravity: f32,
    pub lens: Option<LensKind>,
    /// Blocks per tick; zero marks a slice-2 save, which flies on its facing.
    pub velocity: [f64; 3],
}

impl BurstState {
    #[must_use]
    pub fn fields(&self) -> Compound {
        let mut nbt = Compound::new();
        let mut put = |name: &str, tag: Tag| {
            nbt.insert(key(name), tag);
        };
        put(KEY_MANA, Tag::Int(self.mana));
        put(KEY_STARTING_MANA, Tag::Int(self.starting_mana));
        put(KEY_MIN_MANA_LOSS, Tag::Int(self.min_mana_loss));
        put(KEY_MANA_LOSS_TICK, Tag::Float(self.loss_per_tick.to_bits()));
        put(
            KEY_ACCUMULATED_LOSS,
            Tag::Float(self.accumulated_loss.to_bits()),
        );
        put(KEY_TICKS_EXISTED, Tag::Int(self.ticks_existed));
        put(KEY_COLOR, Tag::Int(self.color.cast_signed()));
        for (name, value) in KEY_SPREADER.iter().zip(self.source) {
            put(name, Tag::Int(value));
        }
        put(KEY_LEFT_SOURCE, Tag::Byte(i8::from(self.left_source)));
        if let Some(at) = self.last_collision {
            for (name, value) in KEY_LAST_COLLISION.iter().zip(at) {
                put(name, Tag::Int(value));
            }
        }
        put(KEY_GRAVITY, Tag::Float(self.gravity.to_bits()));
        if let Some(kind) = self.lens {
            put(
                KEY_LENS_STACK,
                Tag::Compound(state::compound(vec![
                    ("id", Tag::String(kind.item_id().into())),
                    ("count", Tag::Int(1)),
                ])),
            );
        }
        put(
            KEY_MOTION,
            Tag::List(
                self.velocity
                    .iter()
                    .map(|v| Tag::Double(v.to_bits()))
                    .collect(),
            ),
        );
        nbt
    }

    #[must_use]
    pub fn read(nbt: &Compound) -> Self {
        let has_collision = KEY_LAST_COLLISION
            .iter()
            .all(|name| matches!(nbt.get(&key(name)), Some(Tag::Int(_))));
        Self {
            mana: read_int(nbt, KEY_MANA),
            starting_mana: read_int(nbt, KEY_STARTING_MANA),
            min_mana_loss: read_int(nbt, KEY_MIN_MANA_LOSS),
            loss_per_tick: read_float(nbt, KEY_MANA_LOSS_TICK),
            accumulated_loss: read_float(nbt, KEY_ACCUMULATED_LOSS),
            ticks_existed: read_int(nbt, KEY_TICKS_EXISTED),
            color: read_int(nbt, KEY_COLOR).cast_unsigned(),
            source: KEY_SPREADER.map(|name| read_int(nbt, name)),
            left_source: read_bool(nbt, KEY_LEFT_SOURCE, false),
            last_collision: has_collision
                .then(|| KEY_LAST_COLLISION.map(|name| read_int(nbt, name))),
            gravity: read_float(nbt, KEY_GRAVITY),
            lens: read_lens(nbt),
            velocity: read_motion(nbt),
        }
    }
}

fn read_motion(nbt: &Compound) -> [f64; 3] {
    let Some(Tag::List(items)) = nbt.get(&key(KEY_MOTION)) else {
        return [0.0; 3];
    };
    match items.as_slice() {
        [Tag::Double(x), Tag::Double(y), Tag::Double(z)] => {
            [x, y, z].map(|bits| f64::from_bits(*bits))
        }
        _ => [0.0; 3],
    }
}

fn read_lens(nbt: &Compound) -> Option<LensKind> {
    match nbt.get(&key(KEY_LENS_STACK))? {
        Tag::Compound(stack) => match stack.get(&key("id"))? {
            Tag::String(id) => lens::from_item(&id.to_string_lossy()),
            _ => None,
        },
        Tag::String(id) => lens::from_item(&id.to_string_lossy()),
        _ => None,
    }
}

/// `botania:burst_state`, once registered.
static STATE: OnceLock<AttachmentKey<BurstState>> = OnceLock::new();
/// `botania:burst_meta`, once registered.
static META: OnceLock<AttachmentKey<BurstMeta>> = OnceLock::new();

static TYPE: OnceLock<EntityTypeKey> = OnceLock::new();
static LEAVES: OnceLock<TagKey> = OnceLock::new();

/// Spawn a burst from the spreader at `spreader_pos` along `aim`; answers the entity and its UUID.
pub fn spawn(
    host: &mut dyn ServerHost,
    level: LevelRef,
    spreader_pos: [i32; 3],
    aim: [i32; 3],
) -> Option<(EntityRef, u128)> {
    spawn_with_props(
        host,
        level,
        spreader_pos,
        aim,
        spreader::variant_props(spreader::SpreaderVariant::Mana),
        None,
    )
}

/// Spawn a burst with explicit [`BurstProps`] and optional [`LensKind`]; answers the entity and its UUID.
pub fn spawn_with_props(
    host: &mut dyn ServerHost,
    level: LevelRef,
    spreader_pos: [i32; 3],
    aim: [i32; 3],
    props: BurstProps,
    lens: Option<LensKind>,
) -> Option<(EntityRef, u128)> {
    let key = STATE.get()?;
    let state = runtime::burst_from_props(spreader_pos, aim, &props, lens);
    let mut spawn = EntitySpawn::new(SpawnBody::General);
    spawn.velocity = state.velocity;
    spawn.rotation = Some(runtime::burst_rotation(aim));
    let entity = level.spawn_entity(host, KIND, runtime::burst_origin(spreader_pos), &spawn)?;
    let holder = Holder::Entity(entity.id().get());
    let uuid = key
        .set(host, holder, state)
        .ok()
        .and_then(|()| entity.uuid(host));
    let Some(uuid) = uuid else {
        entity.discard(host);
        return None;
    };
    Some((entity, uuid))
}

/// Spawn a player/entity-fired burst (s10.md §1.2 seam 3), saving `lensStack` and `thrower` UUID.
pub fn spawn_from_entity(
    host: &mut dyn ServerHost,
    level: LevelRef,
    origin: [f64; 3],
    velocity: [f64; 3],
    props: BurstProps,
    lens_stack: Option<ItemStack>,
    thrower: EntityRef,
) -> Option<(EntityRef, u128)> {
    let key = STATE.get()?;
    let lens_item = lens_stack
        .as_ref()
        .and_then(|stack| stack.item().id(&*host).map(str::to_owned));
    let lens = lens_item.as_deref().and_then(lens::from_item);
    let state = BurstState {
        mana: props.mana,
        starting_mana: props.mana,
        min_mana_loss: props.pre_loss,
        loss_per_tick: props.loss,
        accumulated_loss: 0.0,
        ticks_existed: 0,
        color: props.color,
        source: [0, -1, 0],
        left_source: true,
        last_collision: None,
        gravity: props.gravity,
        lens,
        velocity,
    };
    let mut spawn = EntitySpawn::new(SpawnBody::General);
    spawn.velocity = velocity;
    let entity = level.spawn_entity(host, KIND, origin, &spawn)?;
    let holder = Holder::Entity(entity.id().get());
    let uuid = key
        .set(host, holder, state)
        .ok()
        .and_then(|()| entity.uuid(host));
    let Some(uuid) = uuid else {
        entity.discard(host);
        return None;
    };
    if let Some(meta_key) = META.get() {
        let meta = BurstMeta {
            lens_item,
            thrower: thrower.uuid(host),
        };
        let _ = meta_key.set(host, holder, meta);
    }
    Some((entity, uuid))
}

/// Read the thrower UUID saved on a player-fired burst, if any.
#[must_use]
pub fn thrower_of(host: &mut dyn Host, burst: EntityRef) -> Option<u128> {
    META.get()?
        .get_existing(host, Holder::Entity(burst.id().get()), |meta| {
            meta.and_then(|m| m.thrower)
        })
        .ok()
        .flatten()
}

/// Whether `entity` is a mana burst.
#[must_use]
pub fn is_burst(host: &dyn Host, entity: EntityRef) -> bool {
    TYPE.get().is_some_and(|ty| entity.kind(host) == Some(*ty))
}

fn encode(state: &BurstState, _: &CodecContext) -> Result<Option<Compound>, AttachmentError> {
    Ok(Some(state.fields()))
}

fn decode(nbt: &Compound, _: &CodecContext) -> Result<BurstState, AttachmentError> {
    Ok(BurstState::read(nbt))
}

fn encode_meta(meta: &BurstMeta, _: &CodecContext) -> Result<Option<Compound>, AttachmentError> {
    Ok(Some(meta.fields()))
}

fn decode_meta(nbt: &Compound, _: &CodecContext) -> Result<BurstMeta, AttachmentError> {
    Ok(BurstMeta::read(nbt))
}

pub struct BurstModule;

impl BotaniaModule for BurstModule {
    /// `BotaniaEntities.MANA_BURST` (`BotaniaEntities:29–34`): `sized(0, 0)`, `updateInterval(10)`, `clientTrackingRange(6)`.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        if let Ok(ty) = r.declare_general_entity(
            "mana_burst",
            GeneralEntityCategory::Misc,
            0.0,
            0.0,
            None,
            GeneralSavePolicy::Save,
            false,
            false,
            false,
            None,
            6,
            10,
            1,
            &[],
        ) {
            let _ = TYPE.set(ty);
        }
        let descriptor =
            AttachmentDescriptor::new("botania:burst_state", || runtime::new_burst([0; 3]))
                .serialize(AttachmentCodec::new(encode, decode));
        if let Ok(state) = r.register_attachment_type(descriptor) {
            let _ = STATE.set(state);
        }
        let meta_descriptor = AttachmentDescriptor::new("botania:burst_meta", BurstMeta::default)
            .serialize(AttachmentCodec::new(encode_meta, decode_meta));
        if let Ok(meta) = r.register_attachment_type(meta_descriptor) {
            let _ = META.set(meta);
        }
        let _ = LEAVES.set(r.tag_key("minecraft:leaves"));
        r.entity_part(KIND, BurstPart);
    }
}

/// The live level as a burst tick reads it; with no `burst`, as the spreader's trace reads it.
pub struct LiveLevel<'a> {
    pub host: &'a dyn Host,
    pub level: LevelRef,
    pub burst: Option<EntityRef>,
}

impl BurstWorld for LiveLevel<'_> {
    fn clip(&mut self, from: [f64; 3], to: [f64; 3]) -> BlockClip {
        let context = self
            .burst
            .map_or(CollisionContext::Empty, CollisionContext::Entity);
        block_clip(self.level.clip(
            self.host,
            from,
            to,
            ClipBlock::Collider,
            ClipFluid::None,
            context,
        ))
    }

    /// `Projectile.canHitEntity` with no owner: alive and not a spectator. Items and other bursts stand in for vanilla's unpickable kinds.
    fn hits_entity(&mut self, from: [f64; 3], to: [f64; 3]) -> bool {
        // Engine gap: the SDK has no `isPickable` query, so XP orbs and arrows count as hits and delay the landing by a tick.
        let Some(burst) = self.burst else {
            return false;
        };
        let host = self.host;
        let mut accept = |entity: EntityRef| {
            entity.is_alive(host) == Some(true)
                && entity.spectator(host) != Some(true)
                && host.item_entity(entity).is_none()
                && !is_burst(host, entity)
        };
        matches!(
            self.level
                .ray_trace_nearest_entity(host, from, to, 0.3, Some(burst), &mut accept),
            Ok(Some(_))
        )
    }

    fn is_leaves(&mut self, pos: [i32; 3]) -> bool {
        let Some(leaves) = LEAVES.get() else {
            return false;
        };
        self.level.block_state(self.host, pos).is_some_and(|state| {
            state.is_in_tag(self.host.tags(), leaves.typed::<BlockKey>()) == Some(true)
        })
    }

    fn target(&mut self, pos: [i32; 3]) -> Option<Target> {
        mana::burst_target_at(self.host, self.level, pos)
            .map(|takes| if takes { Target::Open } else { Target::Idle })
    }
}

/// A ray that could not run (stale level, non-finite ray) is a miss, so the burst flies on instead of holding forever.
fn block_clip(outcome: Result<ClipOutcome, ClipError>) -> BlockClip {
    match outcome {
        Ok(ClipOutcome::Hit(hit)) if !hit.miss => BlockClip::Hit {
            block: hit.block,
            location: hit.location,
            face: face_normal(hit.face),
        },
        Ok(ClipOutcome::Unloaded { .. }) => BlockClip::Unloaded,
        Ok(_) | Err(_) => BlockClip::Miss,
    }
}

/// The outward unit normal of a block face (`Direction.getNormal`).
fn face_normal(face: BlockFace) -> [i32; 3] {
    match face {
        BlockFace::Down => [0, -1, 0],
        BlockFace::Up => [0, 1, 0],
        BlockFace::North => [0, 0, -1],
        BlockFace::South => [0, 0, 1],
        BlockFace::West => [-1, 0, 0],
        BlockFace::East => [1, 0, 0],
        _ => [0; 3],
    }
}

/// `ManaBurstEntity.tick`: one [`runtime::burst_step`], then the writes it calls for.
struct BurstPart;

#[mod_api::sunrise_part]
impl EntityPart for BurstPart {
    fn general_entity_tick(&self, event: &mut GeneralEntityTickEvent<'_>) {
        let Some(key) = STATE.get() else {
            return;
        };
        let subject = &mut event.subject;
        let Some((entity, mut pos, [yaw, pitch], uuid)) = subject
            .with_view(|view| (view.handle(), view.position(), view.rotation(), view.uuid()))
        else {
            return;
        };
        let holder = Holder::Entity(entity.id().get());
        let host = subject.host();
        let Some(level) = entity.level(&*host) else {
            return;
        };
        let Ok(Some(mut state)) = key.get_existing(host, holder, |state| state.copied()) else {
            entity.discard(host);
            return;
        };
        // Fluids neither slow nor push a burst (`Burst:215`, `:220`): it flies on the velocity it carries.
        if state.velocity == [0.0; 3] {
            state.velocity = runtime::burst_velocity(runtime::aim_away_from(yaw, pitch));
        }
        let is_terra_sword = META
            .get()
            .and_then(|meta_key| {
                meta_key
                    .get_existing(host, holder, |meta| {
                        meta.and_then(|m| m.lens_item.as_deref()) == Some(terra_tools::sword::ID)
                    })
                    .ok()
            })
            .unwrap_or(false);
        if is_terra_sword && terra_tools::sword::update_burst(host, level, entity, &mut state) {
            entity.discard(host);
            return;
        }
        let (previous, velocity) = (pos, state.velocity);
        let step = runtime::burst_step(
            &mut LiveLevel {
                host: &*host,
                level,
                burst: Some(entity),
            },
            &mut pos,
            &mut state,
        );
        match step {
            BurstStep::Held => {
                particles::send_trail(
                    host,
                    level,
                    pos,
                    pos,
                    velocity,
                    &state,
                    particles::trail_seed_for(uuid),
                );
                subject.with_view(|mut view| view.set_delta_movement(velocity));
            }
            BurstStep::Flying => {
                let _ = entity.set_pos(host, pos);
                let _ = key.set(host, holder, state);
                spreader::ping(host, level, state.source, uuid, pos);
                particles::send_trail(
                    host,
                    level,
                    pos,
                    previous,
                    velocity,
                    &state,
                    particles::trail_seed_for(uuid),
                );
                subject.with_view(|mut view| view.set_delta_movement(state.velocity));
            }
            BurstStep::Spent => {
                spreader::release(host, level, state.source, uuid);
                entity.discard(host);
            }
            BurstStep::Landed { at, target, mana } => {
                let delivers = target == Some(Target::Open) && mana > 0;
                let _ = subject.transaction(|scope, _| {
                    let host = scope.host();
                    if delivers && !deliver(host, level, at, mana) {
                        return Err(());
                    }
                    spreader::release(host, level, state.source, uuid);
                    let size = state.mana as f32 / state.starting_mana.max(1) as f32;
                    particles::impact(host, level, pos, state.color, size);
                    if entity.discard(host) {
                        Ok(())
                    } else {
                        Err(())
                    }
                });
            }
        }
    }
}

/// `onReceiverImpact`: the receiver at `at` takes `mana`, clamped to its capacity (no full check at impact).
pub fn deliver(host: &mut dyn ServerHost, level: LevelRef, at: [i32; 3], mana: i32) -> bool {
    let Some(mut receiver) = mana::receiver_at(&*host, level, at) else {
        return false;
    };
    receiver.receive(mana);
    host.block_entity(level, at).is_some_and(|entity| {
        entity
            .merge_data(host, state::mana_field(receiver.current_mana()))
            .is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_burst_state_round_trips_through_its_keys() {
        let mut state = BurstState {
            mana: 148,
            starting_mana: 160,
            min_mana_loss: 60,
            loss_per_tick: 4.0,
            accumulated_loss: 0.5,
            ticks_existed: 62,
            color: 0x20FF20,
            source: [3, 64, -7],
            left_source: true,
            last_collision: Some([10, 64, -7]),
            gravity: 0.0015,
            lens: Some(LensKind::Gravity),
            velocity: [0.2, -0.0015, 0.0],
        };
        assert_eq!(BurstState::read(&state.fields()), state);
        state.last_collision = None;
        state.gravity = 0.0;
        state.lens = None;
        state.velocity = [0.0; 3];
        assert_eq!(BurstState::read(&state.fields()), state);
    }

    #[test]
    fn slice_two_burst_saves_default_gravity_and_lens() {
        let mut nbt = runtime::new_burst([1, 64, 2]).fields();
        nbt.remove(&key(KEY_GRAVITY));
        nbt.remove(&key(KEY_LENS_STACK));
        nbt.remove(&key(KEY_MOTION));
        let loaded = BurstState::read(&nbt);
        assert_eq!(loaded.gravity, 0.0);
        assert_eq!(loaded.lens, None);
        assert_eq!(loaded.velocity, [0.0; 3]);
    }

    #[test]
    fn a_face_normal_points_out_of_the_block() {
        assert_eq!(face_normal(BlockFace::East), [1, 0, 0]);
        assert_eq!(face_normal(BlockFace::Down), [0, -1, 0]);
        assert_eq!(face_normal(BlockFace::North), [0, 0, -1]);
    }

    #[test]
    fn a_ray_that_cannot_run_is_a_miss_and_only_an_unloaded_column_holds() {
        assert_eq!(block_clip(Err(ClipError::StaleLevel)), BlockClip::Miss);
        assert_eq!(block_clip(Err(ClipError::NonFiniteRay)), BlockClip::Miss);
        assert_eq!(block_clip(Ok(ClipOutcome::Miss)), BlockClip::Miss);
        assert_eq!(
            block_clip(Ok(ClipOutcome::Unloaded { at: [10, 64, 0] })),
            BlockClip::Unloaded
        );
    }
}
