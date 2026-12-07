//! The mana spreader (`ManaSpreaderBlockEntity`): fires 160-mana bursts at the receiver its traced burst would reach.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockPart, BlockState,
    Compound, EntityUuid, Host, ItemKey, ItemPart, LevelRandomHost, LevelRef, OnBlockPlacedByEvent,
    PreRemoveSideEffectsEvent, Registrar, RegistrationContext, ServerHost, SoundSource, Tag,
};

use crate::content::{burst, pool};
use crate::mana::{self, ManaBlock, ManaReceiver};
use crate::module::BotaniaModule;
use crate::runtime::{
    self, BurstLock, SPREADER_CAPACITY, Spreader, Watchdog, aim_away_from, aim_direction,
};
use crate::state::{self, KEY_MANA, compound, key, non_negative, read_bool, read_float, read_int};

/// `BotaniaBlocks.MANA_SPREADER`, the block and its item.
pub const ID: &str = "botania:mana_spreader";
const TYPE: &str = "mana_spreader";
const NAME: &str = "Mana Spreader";

/// Upstream's saved keys.
pub const KEY_ROTATION_X: &str = "rotationX";
pub const KEY_ROTATION_Y: &str = "rotationY";
pub const KEY_CAN_SHOOT: &str = "canShootBurst";
pub const KEY_BURST_UUID: &str = "burstUuid";
pub const KEY_PINGBACK_TICKS: &str = "pingbackTicks";
pub const KEY_LAST_PINGBACK: [&str; 3] = ["lastPingbackX", "lastPingbackY", "lastPingbackZ"];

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
        "{NAME} at {pos:?}: {}/{SPREADER_CAPACITY} mana, aim {:?}, in flight {}, receiver {receiver}, t={time}",
        saved.spreader.mana,
        saved.aim(),
        !saved.spreader.can_shoot,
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

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let item = r.item_key(ID);
        let _ = ITEM.set(item);
        let ty = r.block_entity_type(TYPE).blocks(&[ID]).build();
        let _ = r.block_entity_part(&ty, SpreaderPart);
        r.item_part(item, SpreaderPlacementPart);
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
        if spreader.ready_to_fire(room)
            && let Some((_, uuid)) = burst::spawn(host, level, pos, aim)
        {
            spreader.fire(&mut lock, uuid, runtime::burst_origin(pos));
            play_fire_sound(host, level, pos);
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
    }

    /// The aim, for the client's renderer; placement and `/botania aim` sync after writing it.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let nbt = event.entity.nbt();
        Some(rotation_fields(
            read_float(nbt, KEY_ROTATION_X),
            read_float(nbt, KEY_ROTATION_Y),
        ))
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
            "Mana Spreader at [30000000, 5, 1]: 0/1000 mana, aim [0, 0, 1], in flight false, receiver none, t=3"
        );
    }
}
