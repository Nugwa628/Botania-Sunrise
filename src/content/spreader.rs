//! The mana spreader (`ManaSpreaderBlockEntity`): fires 160-mana bursts at the receiver its traced burst would reach.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockHit, BlockPart,
    BlockShapeKind, BlockState, ClientHost, Compound, DrawContext, EntityUuid, Host, ItemKey,
    ItemPart, LevelRandomHost, LevelRef, OnBlockPlacedByEvent, PreRemoveSideEffectsEvent,
    Registrar, RegistrationContext, ServerHost, SoundSource, Tag,
};

use crate::client::hud::WandHudBlock;
use crate::content::lens::{self, BurstProps, LensKind};
use crate::content::wand::{BindableBlock, WandableBlock};
use crate::content::{burst, flowers, pool};
use crate::mana::{self, ManaBlock, ManaReceiver, hud};
use crate::module::BotaniaModule;
use crate::runtime::{
    self, BurstLock, SPREADER_CAPACITY, Spreader, Watchdog, aim_away_from, aim_direction,
};
use crate::state::{self, KEY_MANA, compound, key, non_negative, read_bool, read_float, read_int};

/// `BotaniaBlocks.MANA_SPREADER`, the block and its item.
pub const ID: &str = "botania:mana_spreader";
pub const REDSTONE_ID: &str = "botania:redstone_spreader";
const TYPE: &str = "mana_spreader";
const NAME: &str = "Mana Spreader";

/// `ManaSpreaderBlock$Variant` (s5.md §5.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpreaderVariant {
    #[default]
    Mana,
    Redstone,
}

impl SpreaderVariant {
    #[must_use]
    pub fn from_block_id(id: &str) -> Option<Self> {
        match id {
            ID => Some(Self::Mana),
            REDSTONE_ID => Some(Self::Redstone),
            _ => None,
        }
    }

    #[must_use]
    pub fn at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Self {
        level
            .block(host, pos)
            .and_then(|block| block.id(host))
            .and_then(Self::from_block_id)
            .unwrap_or_default()
    }
}

/// Base burst properties for `variant` (`ManaSpreaderBlock$Variant`; s5.md §5.1).
#[must_use]
pub fn variant_props(variant: SpreaderVariant) -> BurstProps {
    match variant {
        SpreaderVariant::Mana => BurstProps {
            mana: runtime::SPREADER_BURST_MANA,
            pre_loss: i32::try_from(runtime::BURST_PRE_LOSS_TICKS).unwrap_or(i32::MAX),
            loss: runtime::BURST_LOSS_PER_TICK as f32,
            gravity: 0.0,
            motion: 1.0,
            color: runtime::BURST_COLOR,
        },
        SpreaderVariant::Redstone => BurstProps {
            mana: runtime::SPREADER_BURST_MANA,
            pre_loss: i32::try_from(runtime::BURST_PRE_LOSS_TICKS).unwrap_or(i32::MAX),
            loss: runtime::BURST_LOSS_PER_TICK as f32,
            gravity: 0.0,
            motion: 1.0,
            color: 0x00FF_2020,
        },
    }
}

/// The lens currently installed in the spreader at `pos` (stub `None` until lane s5-spreader lands).
#[must_use]
pub fn lens_in(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<LensKind> {
    let _ = (host, level, pos);
    None
}

/// Upstream's saved keys.
pub const KEY_ROTATION_X: &str = "rotationX";
pub const KEY_ROTATION_Y: &str = "rotationY";
pub const KEY_CAN_SHOOT: &str = "canShootBurst";
pub const KEY_BURST_UUID: &str = "burstUuid";
pub const KEY_PINGBACK_TICKS: &str = "pingbackTicks";
pub const KEY_LAST_PINGBACK: [&str; 3] = ["lastPingbackX", "lastPingbackY", "lastPingbackZ"];

/// The wand HUD's update-tag key: the traced receiver as `[x, y, z]`, `[]` for none (not upstream's; it traces client-side).
pub const KEY_RECEIVER: &str = "receiver";

/// `ManaSpreaderBlock.Variant.MANA.hudColor`.
const HUD_COLOUR: u32 = 0x00_FF00;

/// Slice 1's simulated flight; an old save's burst in flight is delivered once, then the keys go.
pub const KEY_TICKS_LEFT: &str = "ticksLeft";
pub const KEY_PAYLOAD: &str = "payload";
pub const KEY_ARRIVAL: &str = "arrival";
const LEGACY_KEYS: [&str; 3] = [KEY_TICKS_LEFT, KEY_PAYLOAD, KEY_ARRIVAL];

/// `botania:spreader_fire` (`BotaniaSounds.spreaderFire`).
const FIRE_SOUND: &str = "botania:spreader_fire";

pub static BLOCK: ManaBlock = ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt)));

static ITEM: OnceLock<ItemKey> = OnceLock::new();

/// The spreader item's key, once registered.
#[must_use]
pub fn item() -> Option<ItemKey> {
    ITEM.get().copied()
}

/// A saved spreader: its mana and `canShootBurst` ([`Spreader`]), its firing lock and upstream's aim degree pair.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SavedSpreader {
    pub spreader: Spreader,
    pub lock: BurstLock,
    pub rotation_x: f32,
    pub rotation_y: f32,
}

impl SavedSpreader {
    /// The axis the spreader fires along.
    #[must_use]
    pub fn aim(&self) -> [i32; 3] {
        aim_direction(self.rotation_x, self.rotation_y)
    }
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedSpreader {
    SavedSpreader {
        spreader: Spreader {
            mana: read_int(nbt, KEY_MANA).clamp(0, SPREADER_CAPACITY),
            can_shoot: read_bool(nbt, KEY_CAN_SHOOT, true),
            ticks_left: non_negative(read_int(nbt, KEY_TICKS_LEFT)),
            payload: read_int(nbt, KEY_PAYLOAD).max(0),
            arrival: read_int(nbt, KEY_ARRIVAL).max(0),
        },
        lock: BurstLock {
            burst: read_uuid(nbt, KEY_BURST_UUID),
            pingback_ticks: read_int(nbt, KEY_PINGBACK_TICKS),
            last_pingback: KEY_LAST_PINGBACK.map(|name| read_double(nbt, name)),
        },
        rotation_x: read_float(nbt, KEY_ROTATION_X),
        rotation_y: read_float(nbt, KEY_ROTATION_Y),
    }
}

/// The mana and `canShootBurst`; only placement and `/botania aim` write the aim ([`aim_fields`]).
#[must_use]
pub fn fields(spreader: &Spreader) -> Vec<(&'static str, Tag)> {
    vec![
        (KEY_MANA, Tag::Int(spreader.mana)),
        (KEY_CAN_SHOOT, Tag::Byte(i8::from(spreader.can_shoot))),
    ]
}

/// The firing lock's saved keys (`burstUuid` as vanilla's four-int UUID array).
#[must_use]
pub fn lock_fields(lock: &BurstLock) -> Vec<(&'static str, Tag)> {
    let mut fields = vec![(KEY_PINGBACK_TICKS, Tag::Int(lock.pingback_ticks))];
    for (name, value) in KEY_LAST_PINGBACK.iter().zip(lock.last_pingback) {
        fields.push((name, Tag::Double(value.to_bits())));
    }
    if let Some(uuid) = lock.burst {
        fields.push((KEY_BURST_UUID, Tag::IntArray(uuid_ints(uuid).to_vec())));
    }
    fields
}

/// `UUIDUtil.uuidToIntArray`: most significant int first.
#[must_use]
pub fn uuid_ints(uuid: u128) -> [i32; 4] {
    [96, 64, 32, 0].map(|shift| (uuid >> shift) as u32 as i32)
}

fn read_uuid(nbt: &Compound, name: &str) -> Option<u128> {
    match nbt.get(&key(name)) {
        Some(Tag::IntArray(ints)) if ints.len() == 4 => Some(ints.iter().fold(0, |uuid, int| {
            (uuid << 32) | u128::from(int.cast_unsigned())
        })),
        _ => None,
    }
}

fn read_double(nbt: &Compound, name: &str) -> f64 {
    match nbt.get(&key(name)) {
        Some(Tag::Double(bits)) => f64::from_bits(*bits),
        _ => 0.0,
    }
}

/// The aim as upstream saves it (`rotationX`, `rotationY`), for an axis.
#[must_use]
pub fn aim_fields(aim: [i32; 3]) -> Compound {
    let (rotation_x, rotation_y) = runtime::rotation_for_aim(aim);
    rotation_fields(rotation_x, rotation_y)
}

fn rotation_fields(rotation_x: f32, rotation_y: f32) -> Compound {
    let mut data = Compound::new();
    data.insert(key(KEY_ROTATION_X), Tag::Float(rotation_x.to_bits()));
    data.insert(key(KEY_ROTATION_Y), Tag::Float(rotation_y.to_bits()));
    data
}

/// Turn the spreader at `pos` to `aim` and send the new aim to clients (the renderer reads it).
pub fn set_aim(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], aim: [i32; 3]) -> bool {
    let changed = state::merge_data(host, level, pos, aim_fields(aim));
    if let Some(entity) = host.block_entity(level, pos) {
        let _ = entity.sync(host);
    }
    changed
}

/// `ManaCollector.receiveMana` from a flower: up to `offer` into the spreader at `pos`, saved and synced; answers what it took.
pub fn fill(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], offer: i32) -> i32 {
    let Some(entity) = host.block_entity(level, pos) else {
        return 0;
    };
    let Some(nbt) = entity.data(&*host) else {
        return 0;
    };
    let mut spreader = read(&nbt).spreader;
    let moved = spreader.receive(offer.min(spreader.room()));
    if moved > 0 && state::merge_data(host, level, pos, state::mana_field(spreader.mana)) {
        let _ = entity.sync(host);
        return moved;
    }
    0
}

/// `Vec3.normalize`: the zero vector below a length of `1.0E-4`.
fn normalize(v: [f64; 3]) -> [f64; 3] {
    let length = dot(v, v).sqrt();
    if length < 1.0e-4 {
        [0.0; 3]
    } else {
        v.map(|c| c / length)
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `MathHelper.angleBetween`: radians between the normalised vectors, the cosine clamped to `[-1, 1]`.
fn angle_between(a: [f64; 3], b: [f64; 3]) -> f64 {
    dot(normalize(a), normalize(b)).clamp(-1.0, 1.0).acos()
}

/// `bindTo`'s aim (`SpreaderBE:643–668`): `rotationX` / `rotationY` from the spreader at `pos` to the centre of `bounds` (world `[min, max]`).
#[must_use]
pub fn bind_rotation(pos: [i32; 3], bounds: [[f64; 3]; 2]) -> (f32, f32) {
    let [min, max] = bounds;
    let target: [f64; 3] = std::array::from_fn(|i| min[i] + (max[i] - min[i]) / 2.0);
    let this = pos.map(|c| f64::from(c) + 0.5);
    let diff: [f64; 3] = std::array::from_fn(|i| target[i] - this[i]);
    let mut angle =
        angle_between([0.0, 1.0, 0.0], [diff[0], diff[2], 0.0]) / std::f64::consts::PI * 180.0;
    if target[0] < this[0] {
        angle = -angle;
    }
    let rotation_x = angle as f32 + 90.0;
    let mut angle = angle_between(diff, [diff[0], 0.0, diff[2]]) * 180.0 / std::f64::consts::PI;
    if target[1] < this[1] {
        angle = -angle;
    }
    (rotation_x, angle as f32)
}

/// `onUsedByWand`'s face aim (`SpreaderBE:383–414`): from the clicked `point` through the centre; a top or bottom face keeps `rotation_x`.
#[must_use]
pub fn face_rotation(pos: [i32; 3], hit: &BlockHit, rotation_x: f32) -> (f32, f32) {
    let [hx, hy, hz]: [f64; 3] = std::array::from_fn(|i| hit.point[i] - f64::from(pos[i]) - 0.5);
    let mut rotation_x = rotation_x;
    if hit.face[1] == 0 {
        let flat = [hx, 0.0, hz];
        let west = [-0.5, 0.0, 0.0];
        let cos = dot(flat, west) / (dot(west, west).sqrt() * dot(flat, flat).sqrt());
        rotation_x = (cos.acos() * 180.0 / std::f64::consts::PI) as f32 + 180.0;
        if hz < 0.0 {
            rotation_x = 360.0 - rotation_x;
        }
    }
    (rotation_x, -((hy * 180.0) as f32))
}

/// The world bounds of the outline at `pos` (`VoxelShape.bounds().move(pos)`), the whole block when it has none.
fn shape_bounds(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> [[f64; 3]; 2] {
    let origin = pos.map(f64::from);
    let mut bounds: Option<[[f64; 3]; 2]> = None;
    if let Some(state) = level.block_state(host, pos) {
        let _ = level.visit_block_shape(host, state, pos, BlockShapeKind::Outline, &mut |b| {
            let (lo, hi) = ([b[0], b[1], b[2]], [b[3], b[4], b[5]]);
            bounds = Some(bounds.map_or([lo, hi], |[min, max]| {
                [
                    std::array::from_fn(|i| min[i].min(lo[i])),
                    std::array::from_fn(|i| max[i].max(hi[i])),
                ]
            }));
            std::ops::ControlFlow::Continue(())
        });
    }
    let [min, max] = bounds.unwrap_or([[0.0; 3], [1.0; 3]]);
    [
        std::array::from_fn(|i| origin[i] + min[i]),
        std::array::from_fn(|i| origin[i] + max[i]),
    ]
}

/// Save a new aim on the spreader at `pos`, mark it changed and send it to clients.
fn set_rotation(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], (x, y): (f32, f32)) {
    state::merge_data(host, level, pos, rotation_fields(x, y));
    if let Some(entity) = host.block_entity(level, pos) {
        let _ = entity.sync(host);
    }
}

/// The receiver as the HUD's update tag carries it.
fn receiver_tag(receiver: Option<[i32; 3]>) -> Tag {
    Tag::IntArray(receiver.map_or_else(Vec::new, |at| at.to_vec()))
}

/// `/botania info`'s spreader line; `receiver` is the traced target, if any.
#[must_use]
pub fn readout_line(
    saved: &SavedSpreader,
    pos: [i32; 3],
    receiver: Option<[i32; 3]>,
    time: i64,
) -> String {
    let receiver = receiver.map_or_else(|| "none".to_owned(), |at| format!("{at:?}"));
    format!(
        "{NAME} at {pos:?}: {}/{SPREADER_CAPACITY} mana, aim {:?}, in flight {}, receiver {receiver}, rotation [{:?}, {:?}], t={time}",
        saved.spreader.mana,
        saved.aim(),
        !saved.spreader.can_shoot,
        saved.rotation_x,
        saved.rotation_y,
    )
}

/// `/botania aim`'s six axis words.
#[must_use]
pub fn axis_from_name(name: &str) -> Option<[i32; 3]> {
    match name {
        "north" => Some([0, 0, -1]),
        "south" => Some([0, 0, 1]),
        "east" => Some([1, 0, 0]),
        "west" => Some([-1, 0, 0]),
        "up" => Some([0, 1, 0]),
        "down" => Some([0, -1, 0]),
        _ => None,
    }
}

impl ManaReceiver for SavedSpreader {
    fn current_mana(&self) -> i32 {
        self.spreader.mana
    }

    fn capacity(&self) -> i32 {
        SPREADER_CAPACITY
    }

    fn receive(&mut self, mana: i32) -> i32 {
        self.spreader.receive(mana)
    }

    /// `canReceiveManaFromBursts`: a spreader takes bursts, so spreaders chain.
    fn can_receive_from_bursts(&self) -> bool {
        true
    }

    fn readout(&self, pos: [i32; 3], time: i64) -> String {
        readout_line(self, pos, cached_receiver(pos), time)
    }
}

pub struct SpreaderModule;

impl BotaniaModule for SpreaderModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&SpreaderWand)
    }

    fn wandable(&self) -> Option<&'static dyn WandableBlock> {
        Some(&SpreaderWand)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&SpreaderWand)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let item = r.item_key(ID);
        let _ = ITEM.set(item);
        let ty = r.block_entity_type(TYPE).blocks(&[ID]).build();
        let _ = r.block_entity_part(&ty, SpreaderPart);
        r.item_part(item, SpreaderPlacementPart);
    }
}

/// The spreader's wand side: `WandBindable`, `Wandable` and `ManaSpreaderBlockEntity$WandHud`.
struct SpreaderWand;

impl BindableBlock for SpreaderWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCK.is_at(host, level, pos)
    }

    /// `SpreaderBE:638`: always.
    fn can_select(&self, _: &dyn Host, _: LevelRef, _: [i32; 3], _: u128) -> bool {
        true
    }

    /// `bindTo`: aim at the target's shape centre; no range limit, always true. The burst still flies the snapped axis (4X4).
    fn bind_to(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        target: [i32; 3],
    ) -> bool {
        let rotation = bind_rotation(pos, shape_bounds(&*host, level, target));
        set_rotation(host, level, pos, rotation);
        true
    }
}

impl WandableBlock for SpreaderWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCK.is_at(host, level, pos)
    }

    /// `onUsedByWand`: no player fails; a plain click resyncs; a sneak click aims through the clicked point (the click's hit stands in for `doRayTrace`).
    fn on_used_by_wand(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        player: Option<u128>,
        sneaking: bool,
        hit: BlockHit,
    ) -> bool {
        if player.is_none() {
            return false;
        }
        if !sneaking {
            if let Some(entity) = host.block_entity(level, pos) {
                let _ = entity.sync(host);
            }
            return true;
        }
        let Some(nbt) = host
            .block_entity(level, pos)
            .and_then(|entity| entity.data(&*host))
        else {
            return true;
        };
        let rotation = face_rotation(pos, &hit, read(&nbt).rotation_x);
        set_rotation(host, level, pos, rotation);
        true
    }
}

impl WandHudBlock for SpreaderWand {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCK.is_at(host, level, pos)
    }

    /// `ManaSpreaderBlockEntity$WandHud.renderHUD` (`SpreaderBE:549–570`); no lens in this slice.
    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        _: [i32; 3],
        data: &Compound,
    ) {
        if data.get(&key(KEY_MANA)).is_none() {
            return;
        }
        let name = hud::block_name(ID);
        let receiver = flowers::read_pos(data, KEY_RECEIVER).and_then(|at| {
            let block = level.block(host, at)?;
            let item = host.block_item(block)?;
            Some((item, hud::block_name(block.id(host)?)))
        });
        let receiver_width = receiver
            .as_ref()
            .map_or(0, |(_, name)| hud::item_with_name_width(draw, name));
        let width = 4 + 102.max(hud::width(draw, &name)).max(receiver_width);
        let height = 22 + if receiver.is_some() { 18 } else { 0 };
        let [cx, cy] = hud::centre(draw);
        hud::hud_box(
            draw,
            [cx - width / 2, cy + 8, cx + width / 2, cy + 8 + height],
        );
        let mana = read(data).spreader.mana;
        hud::simple_mana_hud(draw, HUD_COLOUR, mana, SPREADER_CAPACITY, &name);
        if let Some((item, name)) = receiver {
            hud::item_with_name_centered(draw, item, &name, cy + 30, HUD_COLOUR);
        }
    }
}

/// `commonTick` + `tryShootBurst`: pull from adjacent pools, keep the lock, fire at the traced receiver.
struct SpreaderPart;

#[mod_api::sunrise_part]
impl BlockPart for SpreaderPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for SpreaderPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, saved, legacy)) = event.subject.with_view(|view| {
            let nbt = view.nbt();
            let legacy = LEGACY_KEYS.iter().any(|name| nbt.get(&key(name)).is_some());
            (view.level(), view.position(), read(nbt), legacy)
        }) else {
            return;
        };
        let host = event.subject.host();
        let (mut spreader, mut lock) = (saved.spreader, saved.lock);
        let aim = saved.aim();
        let before = cached_receiver_in(level, pos);
        let receiver = traced_receiver(host, level, pos, aim);
        let pulled = pool::pull_adjacent(host, level, pos, receiver, spreader.room());
        spreader.receive(pulled);
        if legacy {
            migrate_slice1_flight(host, level, &mut spreader, receiver);
        }
        if let Watchdog::Search(at) = spreader.watchdog(&mut lock) {
            let found = lock
                .burst
                .and_then(|uuid| find_burst(&*host, level, at, uuid));
            spreader.watchdog_found(&mut lock, found);
        }
        let room = receiver
            .and_then(|at| mana::receiver_at(&*host, level, at))
            .is_some_and(|target| !target.is_full());
        if spreader.ready_to_fire(room) {
            let mut props = variant_props(SpreaderVariant::at(&*host, level, pos));
            let lens = lens_in(&*host, level, pos);
            if let Some(kind) = lens {
                lens::apply(kind, &mut props);
            }
            if let Some((_, uuid)) = burst::spawn_with_props(host, level, pos, aim, props, lens) {
                spreader.fire(&mut lock, uuid, runtime::burst_origin(pos));
                play_fire_sound(host, level, pos);
            }
        }
        let mut out = fields(&spreader);
        out.extend(lock_fields(&lock));
        state::write_back(event, out);
        if legacy {
            event.subject.with_view(|mut view| {
                for name in LEGACY_KEYS {
                    view.set_nbt(key(name), None);
                }
            });
        }
        // Upstream's `setChanged` dispatches to clients; the HUD reads the mana and the receiver.
        let shown = (spreader.mana, spreader.can_shoot, receiver);
        if shown != (saved.spreader.mana, saved.spreader.can_shoot, before)
            && let Some(handle) = event.subject.with_view(|view| view.handle())
        {
            let _ = handle.sync(event.subject.host());
        }
    }

    /// The aim for the renderer, and the mana and receiver for the wand HUD.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let nbt = event.entity.nbt();
        let mut tag = rotation_fields(
            read_float(nbt, KEY_ROTATION_X),
            read_float(nbt, KEY_ROTATION_Y),
        );
        tag.insert(key(KEY_MANA), Tag::Int(read(nbt).spreader.mana));
        tag.insert(key(KEY_RECEIVER), receiver_tag(cached_receiver(event.pos)));
        Some(tag)
    }

    /// The broken spreader's trace goes with it, so a spreader placed there later traces afresh.
    fn pre_remove_side_effects(
        &self,
        level: &mut dyn LevelRandomHost,
        event: &mut PreRemoveSideEffectsEvent<'_>,
    ) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let dimension = level.dimension();
        let mut traces = TRACES.lock().unwrap_or_else(PoisonError::into_inner);
        // A view with no dimension clears `pos` in every level: the cache only ever retraces.
        forget_trace(&mut traces, pos, |at| {
            dimension.is_none_or(|d| at.dimension() == d)
        });
    }
}

/// A slice-1 save's simulated burst in flight lands its `arrival` once, on the traced receiver.
fn migrate_slice1_flight(
    host: &mut dyn ServerHost,
    level: LevelRef,
    spreader: &mut Spreader,
    receiver: Option<[i32; 3]>,
) {
    if !spreader.can_shoot
        && spreader.arrival > 0
        && let Some(at) = receiver
    {
        burst::deliver(host, level, at, spreader.arrival);
    }
    spreader.can_shoot = true;
    spreader.ticks_left = 0;
    spreader.payload = 0;
    spreader.arrival = 0;
}

/// `ManaSpreaderBlockEntity`'s `lastTentativeBurst`: the trace, kept until a cell it crossed changes.
struct CachedTrace {
    aim: [i32; 3],
    receiver: Option<[i32; 3]>,
    valid: bool,
    cells: Vec<([i32; 3], Option<BlockState>)>,
}

type TraceCache<L = LevelRef> = HashMap<(L, [i32; 3]), CachedTrace>;

static TRACES: LazyLock<Mutex<TraceCache>> = LazyLock::new(Mutex::default);

/// Drop the trace of the spreader at `pos` in each level `in_level` accepts.
fn forget_trace<L>(traces: &mut TraceCache<L>, pos: [i32; 3], in_level: impl Fn(&L) -> bool) {
    traces.retain(|(level, at), _| *at != pos || !in_level(level));
}

/// `checkForReceiver`: the receiver a burst fired now would land in, re-traced only when its path changed.
fn traced_receiver(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
    aim: [i32; 3],
) -> Option<[i32; 3]> {
    let mut traces = TRACES.lock().unwrap_or_else(PoisonError::into_inner);
    let fresh = traces.get(&(level, pos)).is_some_and(|cached| {
        cached.aim == aim
            && cached
                .cells
                .iter()
                .all(|(cell, state)| level.block_state(host, *cell) == *state)
    });
    if !fresh {
        let trace = runtime::trace_burst(
            &mut burst::LiveLevel {
                host,
                level,
                burst: None,
            },
            pos,
            aim,
        );
        let cells = trace
            .cells
            .iter()
            .map(|&cell| (cell, level.block_state(host, cell)))
            .collect();
        traces.insert(
            (level, pos),
            CachedTrace {
                aim,
                receiver: trace.receiver,
                valid: trace.valid,
                cells,
            },
        );
    }
    traces
        .get(&(level, pos))
        .filter(|cached| cached.valid)
        .and_then(|cached| cached.receiver)
}

/// The receiver of the cached trace of the spreader at `pos` in `level`.
fn cached_receiver_in(level: LevelRef, pos: [i32; 3]) -> Option<[i32; 3]> {
    let traces = TRACES.lock().unwrap_or_else(PoisonError::into_inner);
    traces
        .get(&(level, pos))
        .filter(|cached| cached.valid)
        .and_then(|cached| cached.receiver)
}

/// The receiver `/botania info` shows: the cached trace of the spreader at `pos` (the readout has no level).
fn cached_receiver(pos: [i32; 3]) -> Option<[i32; 3]> {
    let traces = TRACES.lock().unwrap_or_else(PoisonError::into_inner);
    traces
        .iter()
        .find(|((_, at), cached)| *at == pos && cached.valid)
        .and_then(|(_, cached)| cached.receiver)
}

/// Upstream's `PINGBACK_EXPIRED_SEARCH_DISTANCE`: the watchdog looks this far from the last ping on each axis.
const PINGBACK_SEARCH: f64 = 0.5;

/// Whether a zero-size burst at `burst` meets the watchdog's box around `at` (`AABB.inflate(0.5)`, strict as `intersects`).
fn in_pingback_box(at: [f64; 3], burst: [f64; 3]) -> bool {
    at.iter()
        .zip(burst)
        .all(|(a, b)| (b - a).abs() < PINGBACK_SEARCH)
}

/// The watchdog's search (`SpreaderBE:194–212`) by the level's UUID index: its burst, still accessible, in the box.
fn find_burst(
    host: &dyn ServerHost,
    level: LevelRef,
    at: [f64; 3],
    uuid: u128,
) -> Option<[f64; 3]> {
    let entity = level.entity_by_uuid(host, EntityUuid(uuid))?;
    if !burst::is_burst(host, entity) {
        return None;
    }
    entity
        .position(host)
        .filter(|pos| in_pingback_box(at, *pos))
}

/// The fire sound (`SpreaderBE:447–448`): blocks, volume 0.05, pitch 0.7–1.0.
fn play_fire_sound(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let pitch = 0.7
        + 0.3
            * level
                .with_random(host, |random| random.next_float())
                .unwrap_or(0.5);
    let centre = pos.map(|c| f64::from(c) + 0.5);
    level.play_sound(
        host,
        FIRE_SOUND,
        centre,
        SoundSource::Blocks,
        0.05,
        pitch,
        None,
    );
}

/// The burst's ping (`Burst:175–176`): its spreader at `pos`, if loaded and still waiting for `burst`, stays locked.
pub fn ping(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], burst: u128, at: [f64; 3]) {
    update_lock(host, level, pos, |spreader, lock| {
        spreader.pingback(lock, burst, at)
    });
}

/// The burst's `remove` (`Burst:615–638`): its spreader at `pos`, if loaded and waiting for `burst`, may fire again.
pub fn release(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], burst: u128) {
    update_lock(host, level, pos, |spreader, lock| {
        spreader.release(lock, burst)
    });
}

fn update_lock(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    change: impl FnOnce(&mut Spreader, &mut BurstLock) -> bool,
) {
    if !level.is_loaded(&*host, pos) || !BLOCK.is_at(&*host, level, pos) {
        return;
    }
    let Some(nbt) = host
        .block_entity(level, pos)
        .and_then(|entity| entity.data(&*host))
    else {
        return;
    };
    let mut saved = read(&nbt);
    if change(&mut saved.spreader, &mut saved.lock) {
        let mut data = lock_fields(&saved.lock);
        data.push((KEY_CAN_SHOOT, Tag::Byte(i8::from(saved.spreader.can_shoot))));
        state::merge_data(host, level, pos, compound(data));
    }
}

/// `ManaSpreaderBlock.setPlacedBy`: the spreader fires the way its placer looked.
struct SpreaderPlacementPart;

#[mod_api::sunrise_part]
impl ItemPart for SpreaderPlacementPart {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        if !BLOCK.is_at(&*host, event.level, event.pos) {
            return;
        }
        let Some(placer) = event.placer else {
            return;
        };
        let [yaw, pitch] = placer.entity().rotation(&*host).unwrap_or([0.0, 0.0]);
        set_aim(host, event.level, event.pos, aim_away_from(yaw, pitch));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_firing_lock_survives_a_save() {
        let mut spreader = Spreader {
            mana: 200,
            ..Spreader::new()
        };
        let mut lock = BurstLock::default();
        let uuid = 0x0123_4567_89AB_CDEF_FEDC_BA98_7654_3210;
        spreader.fire(&mut lock, uuid, runtime::burst_origin([3, 64, -7]));
        let mut nbt = compound(fields(&spreader));
        for (name, tag) in lock_fields(&lock) {
            nbt.insert(key(name), tag);
        }
        for (name, tag) in aim_fields([1, 0, 0]).iter() {
            nbt.insert(name.clone(), tag.clone());
        }
        let saved = read(&nbt);
        assert_eq!(saved.spreader, spreader);
        assert_eq!(saved.lock, lock);
        assert_eq!(saved.lock.last_pingback, [3.5, 64.499_023_437_5, -6.5]);
        assert_eq!(saved.aim(), [1, 0, 0]);
        assert_eq!(
            uuid_ints(uuid),
            [
                0x0123_4567,
                0x89AB_CDEFu32 as i32,
                0xFEDC_BA98u32 as i32,
                0x7654_3210
            ]
        );
    }

    #[test]
    fn a_slice_one_flight_reads_for_its_one_delivery_and_is_no_longer_written() {
        let old = compound(vec![
            (KEY_MANA, Tag::Int(40)),
            (KEY_CAN_SHOOT, Tag::Byte(0)),
            (KEY_TICKS_LEFT, Tag::Int(9)),
            (KEY_PAYLOAD, Tag::Int(160)),
            (KEY_ARRIVAL, Tag::Int(136)),
        ]);
        let saved = read(&old);
        assert!(!saved.spreader.can_shoot);
        assert_eq!(saved.spreader.arrival, 136);
        assert_eq!(saved.lock, BurstLock::default());
        let written = compound(fields(&saved.spreader));
        for name in LEGACY_KEYS {
            assert!(written.get(&key(name)).is_none(), "{name}");
        }
    }

    #[test]
    fn every_axis_round_trips_through_the_saved_aim() {
        for name in ["north", "south", "east", "west", "up", "down"] {
            let aim = axis_from_name(name).unwrap();
            let saved = read(&aim_fields(aim));
            assert_eq!(saved.aim(), aim, "{name}");
        }
        assert_eq!(axis_from_name("sideways"), None);
    }

    #[test]
    fn the_watchdog_box_holds_a_frozen_burst_at_its_last_ping_and_nothing_half_a_block_off() {
        let at = runtime::burst_origin([302, 100, 8]);
        assert!(in_pingback_box(at, at));
        assert!(in_pingback_box(at, [at[0] + 0.49, at[1] - 0.49, at[2]]));
        assert!(!in_pingback_box(at, [at[0] + 0.5, at[1], at[2]]));
        assert!(!in_pingback_box(at, [at[0], at[1], at[2] - 0.75]));
    }

    #[test]
    fn breaking_a_spreader_forgets_only_its_own_trace() {
        let cached = || CachedTrace {
            aim: [1, 0, 0],
            receiver: Some([5, 64, 0]),
            valid: true,
            cells: Vec::new(),
        };
        let mut traces: TraceCache<u8> = HashMap::new();
        for key in [(0, [0, 64, 0]), (1, [0, 64, 0]), (0, [3, 64, 0])] {
            traces.insert(key, cached());
        }
        forget_trace(&mut traces, [0, 64, 0], |level| *level == 0);
        let mut left: Vec<_> = traces.into_keys().collect();
        left.sort_unstable();
        assert_eq!(left, [(0, [3, 64, 0]), (1, [0, 64, 0])]);
    }

    #[test]
    fn a_spreader_receives_bursts() {
        let saved = read(&Compound::new());
        assert!(saved.can_receive_from_bursts());
        assert!(BLOCK.load(&Compound::new()).can_receive_from_bursts());
    }

    #[test]
    fn a_spreader_never_traced_shows_no_receiver() {
        let saved = read(&aim_fields([0, 0, 1]));
        assert_eq!(
            saved.readout([30_000_000, 5, 1], 3),
            "Mana Spreader at [30000000, 5, 1]: 0/1000 mana, aim [0, 0, 1], in flight false, receiver none, rotation [90.0, 0.0], t=3"
        );
    }

    fn block_at(pos: [i32; 3]) -> [[f64; 3]; 2] {
        [pos.map(f64::from), pos.map(|c| f64::from(c) + 1.0)]
    }

    #[test]
    fn bind_to_aims_each_axis_as_placement_does() {
        let at = [10, 64, -5];
        for name in ["north", "south", "east", "west", "up", "down"] {
            let aim = axis_from_name(name).unwrap();
            let target = state::add(at, aim.map(|c| c * 7));
            let (x, y) = bind_rotation(at, block_at(target));
            assert_eq!(aim_direction(x, y), aim, "{name}");
            if aim[1] == 0 {
                assert_eq!((x, y), runtime::rotation_for_aim(aim), "{name}");
            }
        }
        // Straight up: the flat vector normalises to zero, so acos(0) gives 90 for both angles.
        assert_eq!(bind_rotation(at, block_at([10, 70, -5])), (180.0, 90.0));
        assert_eq!(bind_rotation(at, block_at([10, 60, -5])), (180.0, -90.0));
    }

    #[test]
    fn bind_to_takes_the_angle_to_the_shape_centre() {
        let (x, y) = bind_rotation([0, 64, 0], block_at([3, 64, 3]));
        assert!((x - 135.0).abs() < 1e-4, "{x}");
        assert_eq!(y, 0.0);
        let (x, y) = bind_rotation([0, 64, 0], block_at([-3, 64, 3]));
        assert!((x - 45.0).abs() < 1e-4, "{x}");
        assert_eq!(y, 0.0);
        // A slab's centre (y + 0.25) a block up and four east: atan(0.75 / 4).
        let slab = [[4.0, 65.0, 0.0], [5.0, 65.5, 1.0]];
        let (x, y) = bind_rotation([0, 64, 0], slab);
        assert_eq!(x, 180.0);
        assert!(
            (f64::from(y) - (0.75f64 / 4.0).atan().to_degrees()).abs() < 1e-4,
            "{y}"
        );
    }

    #[test]
    fn the_face_aim_follows_the_jar() {
        let pos = [0, 64, 0];
        let east = BlockHit::new([1.0, 64.5, 0.5], [1, 0, 0], false);
        assert_eq!(face_rotation(pos, &east, 7.0), (360.0, -0.0));
        let south = BlockHit::new([0.5, 64.5, 1.0], [0, 0, 1], false);
        assert_eq!(face_rotation(pos, &south, 7.0), (270.0, -0.0));
        let north = BlockHit::new([0.5, 64.5, 0.0], [0, 0, -1], false);
        assert_eq!(face_rotation(pos, &north, 7.0), (90.0, -0.0));
        let west = BlockHit::new([0.0, 64.5, 0.5], [-1, 0, 0], false);
        assert_eq!(face_rotation(pos, &west, 7.0), (180.0, -0.0));
        // The top face keeps rotationX and gives -90: the spreader fires down (scenario J).
        let top = BlockHit::new([0.5, 65.0, 0.5], [0, 1, 0], false);
        assert_eq!(face_rotation(pos, &top, 7.0), (7.0, -90.0));
        let low = BlockHit::new([1.0, 64.25, 0.5], [1, 0, 0], false);
        assert_eq!(face_rotation(pos, &low, 0.0).1, 45.0);
    }

    #[test]
    fn the_receiver_tag_round_trips_and_clears() {
        let mut nbt = Compound::new();
        nbt.insert(key(KEY_RECEIVER), receiver_tag(Some([1, -2, 3])));
        assert_eq!(flowers::read_pos(&nbt, KEY_RECEIVER), Some([1, -2, 3]));
        nbt.insert(key(KEY_RECEIVER), receiver_tag(None));
        assert_eq!(flowers::read_pos(&nbt, KEY_RECEIVER), None);
    }

    #[test]
    fn spreader_variants_and_base_props_match_spec() {
        assert_eq!(
            SpreaderVariant::from_block_id(ID),
            Some(SpreaderVariant::Mana)
        );
        assert_eq!(
            SpreaderVariant::from_block_id(REDSTONE_ID),
            Some(SpreaderVariant::Redstone)
        );
        assert_eq!(SpreaderVariant::from_block_id("minecraft:stone"), None);
        let mana = variant_props(SpreaderVariant::Mana);
        assert_eq!(
            (
                mana.mana,
                mana.pre_loss,
                mana.loss,
                mana.gravity,
                mana.motion,
                mana.color
            ),
            (160, 60, 4.0, 0.0, 1.0, 0x0020_FF20)
        );
        let redstone = variant_props(SpreaderVariant::Redstone);
        assert_eq!(redstone.color, 0x00FF_2020);
        assert_eq!(redstone.mana, 160);
    }
}
