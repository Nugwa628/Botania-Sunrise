//! The mana spreader (`ManaSpreaderBlockEntity`): fires 160-mana bursts at the receiver its traced burst would reach.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};

use mod_api::{
    self, BlockClick, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockHit,
    BlockPart, BlockShapeKind, BlockState, BlockUpdateFlags, ClientHost, Compound, DrawContext,
    EntityUuid, Hand, Host, HostBlockStates, HostSide, Identifier, InteractionResult, ItemKey,
    ItemPart, ItemStack, LevelRandomHost, LevelRef, LivingRef, OnBlockPlacedByEvent, PlayerRef,
    PreRemoveSideEffectsEvent, Registrar, RegistrationContext, ServerHost, SoundSource, Tag,
    UseItemOnEvent, UseWithoutItemEvent,
};

use crate::client::hud::{self as client_hud, WandHudBlock};
use crate::content::lens::{self, BurstProps, LensKind};
use crate::content::wand::{self, BindableBlock, WandableBlock};
use crate::content::{burst, pool};
use crate::mana::{self, ManaBlock, ManaReceiver};
use crate::module::BotaniaModule;
use crate::runtime::{
    self, BurstLock, SPREADER_CAPACITY, Spreader, Watchdog, aim_away_from, aim_direction,
};
use crate::state::{self, KEY_MANA, compound, key, non_negative, read_bool, read_float, read_int};

/// `BotaniaBlocks.MANA_SPREADER`, the block and its item.
pub const ID: &str = "botania:mana_spreader";
/// `BotaniaBlocks.REDSTONE_SPREADER` ("Pulse Mana Spreader").
pub const REDSTONE_ID: &str = "botania:redstone_spreader";
/// `BotaniaBlocks.ELVEN_SPREADER` ("Elven Mana Spreader").
pub const ELVEN_ID: &str = "botania:elven_spreader";
/// `BotaniaBlocks.GAIA_SPREADER` ("Gaia Mana Spreader").
pub const GAIA_ID: &str = "botania:gaia_spreader";
const TYPE: &str = "mana_spreader";
const NAME: &str = "Mana Spreader";
const REDSTONE_NAME: &str = "Pulse Mana Spreader";
const ELVEN_NAME: &str = "Elven Mana Spreader";
const GAIA_NAME: &str = "Gaia Mana Spreader";
/// `ManaSpreaderBlock$Variant.GAIA.manaCapacity`.
pub const GAIA_CAPACITY: i32 = 6_400;

/// `ManaSpreaderBlock$Variant` (s5.md §5.1, s8.md §3.2, s10.md §4.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpreaderVariant {
    #[default]
    Mana,
    Redstone,
    Elven,
    Gaia,
}

impl SpreaderVariant {
    #[must_use]
    pub fn from_block_id(id: &str) -> Option<Self> {
        match id {
            ID => Some(Self::Mana),
            REDSTONE_ID => Some(Self::Redstone),
            ELVEN_ID => Some(Self::Elven),
            GAIA_ID => Some(Self::Gaia),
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

    /// `ManaSpreaderBlock$Variant.manaCapacity`.
    #[must_use]
    pub const fn capacity(self) -> i32 {
        match self {
            Self::Mana | Self::Redstone | Self::Elven => SPREADER_CAPACITY,
            Self::Gaia => GAIA_CAPACITY,
        }
    }

    /// The `variant` word `/botania info` prints.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Mana => "mana",
            Self::Redstone => "redstone",
            Self::Elven => "elven",
            Self::Gaia => "gaia",
        }
    }

    /// The block's id.
    #[must_use]
    pub const fn block_id(self) -> &'static str {
        match self {
            Self::Mana => ID,
            Self::Redstone => REDSTONE_ID,
            Self::Elven => ELVEN_ID,
            Self::Gaia => GAIA_ID,
        }
    }

    /// The block's English name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Mana => NAME,
            Self::Redstone => REDSTONE_NAME,
            Self::Elven => ELVEN_NAME,
            Self::Gaia => GAIA_NAME,
        }
    }

    /// `ManaSpreaderBlock$Variant.hudColor`.
    #[must_use]
    pub const fn hud_colour(self) -> u32 {
        match self {
            Self::Mana | Self::Gaia => 0x00_FF00,
            Self::Redstone => 0xFF_0000,
            Self::Elven => 0xFF_00AE,
        }
    }
}

/// Base burst properties for `variant` (`ManaSpreaderBlock$Variant`; s5.md §5.1, s8.md §3.2, s10.md §4.1).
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
        SpreaderVariant::Elven => BurstProps {
            mana: 240,
            pre_loss: 80,
            loss: 4.0,
            gravity: 0.0,
            motion: 1.25,
            color: 0x00FF_45C4,
        },
        SpreaderVariant::Gaia => BurstProps {
            mana: 640,
            pre_loss: 120,
            loss: 20.0,
            gravity: 0.0,
            motion: 2.0,
            color: 0x0020_FF20,
        },
    }
}

/// `getBurst`'s properties (`SpreaderBE:494–503`): the variant's, then the lens's.
#[must_use]
pub fn burst_props(variant: SpreaderVariant, lens: Option<LensKind>) -> BurstProps {
    let mut props = variant_props(variant);
    if let Some(kind) = lens {
        lens::apply(kind, &mut props);
    }
    props
}

/// The lens installed in the spreader at `pos`, read from its saved slot.
#[must_use]
pub fn lens_in(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<LensKind> {
    let nbt = host.block_entity(level, pos)?.data(host)?;
    lens_in_nbt(&nbt)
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

/// `SimpleInventoryBlockEntity`'s `ContainerHelper` list and its entries' slot byte; the lens is slot 0.
pub const KEY_ITEMS: &str = "Items";
pub const KEY_SLOT: &str = "Slot";
/// `paddingColor`: a `DyeColor` id, -1 for none (`SpreaderBE:681–`).
pub const KEY_PADDING_COLOR: &str = "paddingColor";
/// `BotaniaStateProperties.HAS_SCAFFOLDING`.
pub const HAS_SCAFFOLDING: &str = "has_scaffolding";

/// Slice 1's simulated flight; an old save's burst in flight is delivered once, then the keys go.
pub const KEY_TICKS_LEFT: &str = "ticksLeft";
pub const KEY_PAYLOAD: &str = "payload";
pub const KEY_ARRIVAL: &str = "arrival";
const LEGACY_KEYS: [&str; 3] = [KEY_TICKS_LEFT, KEY_PAYLOAD, KEY_ARRIVAL];

/// `botania:spreader_fire` (`BotaniaSounds.spreaderFire`).
const FIRE_SOUND: &str = "botania:spreader_fire";

/// The mana spreader; it answers for the pulse and elven spreaders too ([`ManaBlock::with_sibling`]).
pub static BLOCK: ManaBlock = ManaBlock::new(ID, NAME, |nbt| {
    Box::new(SpreaderBlock::new(read(nbt), SpreaderVariant::Mana))
})
.with_sibling(&REDSTONE_BLOCK);

static REDSTONE_BLOCK: ManaBlock = ManaBlock::new(REDSTONE_ID, REDSTONE_NAME, |nbt| {
    Box::new(SpreaderBlock::new(read(nbt), SpreaderVariant::Redstone))
})
.with_sibling(&ELVEN_BLOCK);

static ELVEN_BLOCK: ManaBlock = ManaBlock::new(ELVEN_ID, ELVEN_NAME, |nbt| {
    Box::new(SpreaderBlock::new(
        read_for(nbt, SpreaderVariant::Elven),
        SpreaderVariant::Elven,
    ))
})
.with_sibling(&GAIA_BLOCK);

static GAIA_BLOCK: ManaBlock = ManaBlock::new(GAIA_ID, GAIA_NAME, |nbt| {
    Box::new(SpreaderBlock::new(
        read_for(nbt, SpreaderVariant::Gaia),
        SpreaderVariant::Gaia,
    ))
});

static ITEM: OnceLock<ItemKey> = OnceLock::new();

/// The mana spreader item's key, once registered.
#[must_use]
pub fn item() -> Option<ItemKey> {
    ITEM.get().copied()
}

/// A saved spreader: its mana and `canShootBurst` ([`Spreader`]), its firing lock, upstream's aim degree pair, its lens and its padding.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SavedSpreader {
    pub spreader: Spreader,
    pub lock: BurstLock,
    pub rotation_x: f32,
    pub rotation_y: f32,
    pub lens: Option<LensKind>,
    /// The `DyeColor` id of the wool padding.
    pub padding: Option<u8>,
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
    read_for(nbt, SpreaderVariant::Mana)
}

#[must_use]
pub fn read_for(nbt: &Compound, variant: SpreaderVariant) -> SavedSpreader {
    let capacity = variant.capacity();
    SavedSpreader {
        spreader: Spreader {
            mana: read_int(nbt, KEY_MANA).clamp(0, capacity),
            capacity,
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
        lens: lens_in_nbt(nbt),
        padding: read_padding(nbt),
    }
}

/// The saved lens slot (`ContainerHelper.saveAllItems`: the entry whose `Slot` is 0).
fn lens_slot(nbt: &Compound) -> Option<&Compound> {
    let Some(Tag::List(entries)) = nbt.get(&key(KEY_ITEMS)) else {
        return None;
    };
    entries.iter().find_map(|entry| match entry {
        Tag::Compound(item) if matches!(item.get(&key(KEY_SLOT)), Some(Tag::Byte(0))) => Some(item),
        _ => None,
    })
}

fn lens_in_nbt(nbt: &Compound) -> Option<LensKind> {
    match lens_slot(nbt)?.get(&key("id"))? {
        Tag::String(id) => lens::from_item(&id.to_string_lossy()),
        _ => None,
    }
}

/// `paddingColor` (`readPacketNBT`: -1 is none).
fn read_padding(nbt: &Compound) -> Option<u8> {
    let Some(Tag::Int(colour)) = nbt.get(&key(KEY_PADDING_COLOR)) else {
        return None;
    };
    u8::try_from(*colour)
        .ok()
        .filter(|colour| usize::from(*colour) < WOOL_COLOURS.len())
}

/// The lens slot's save: the stack in slot 0, or an empty list.
#[must_use]
pub fn items_tag(lens: Option<Compound>) -> Tag {
    Tag::List(
        lens.into_iter()
            .map(|mut item| {
                item.insert(key(KEY_SLOT), Tag::Byte(0));
                Tag::Compound(item)
            })
            .collect(),
    )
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
    let variant = SpreaderVariant::at(&*host, level, pos);
    let mut spreader = read_for(&nbt, variant).spreader;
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
    variant: SpreaderVariant,
    pos: [i32; 3],
    receiver: Option<[i32; 3]>,
    time: i64,
) -> String {
    let receiver = receiver.map_or_else(|| "none".to_owned(), |at| format!("{at:?}"));
    let lens = saved.lens.map_or("none", LensKind::item_id);
    format!(
        "{} at {pos:?}: {}/{} mana, aim {:?}, in flight {}, receiver {receiver}, rotation [{:?}, {:?}], variant {}, lens {lens}, t={time}",
        variant.name(),
        saved.spreader.mana,
        variant.capacity(),
        saved.aim(),
        !saved.spreader.can_shoot,
        saved.rotation_x,
        saved.rotation_y,
        variant.word(),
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

/// A saved spreader as a mana block: it knows which variant's block it was read from.
pub struct SpreaderBlock {
    pub saved: SavedSpreader,
    pub variant: SpreaderVariant,
}

impl SpreaderBlock {
    #[must_use]
    pub const fn new(saved: SavedSpreader, variant: SpreaderVariant) -> Self {
        Self { saved, variant }
    }
}

impl ManaReceiver for SpreaderBlock {
    fn current_mana(&self) -> i32 {
        self.saved.spreader.mana
    }

    fn capacity(&self) -> i32 {
        self.variant.capacity()
    }

    fn receive(&mut self, mana: i32) -> i32 {
        self.saved.spreader.receive(mana)
    }

    /// `canReceiveManaFromBursts`: a spreader takes bursts, so spreaders chain.
    fn can_receive_from_bursts(&self) -> bool {
        true
    }

    fn readout(&self, pos: [i32; 3], time: i64) -> String {
        readout_line(&self.saved, self.variant, pos, cached_receiver(pos), time)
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
        let ty = r
            .block_entity_type(TYPE)
            .blocks(&[ID, REDSTONE_ID, ELVEN_ID, GAIA_ID])
            .build();
        let _ = r.block_entity_part(&ty, SpreaderPart);
        r.item_part(item, SpreaderPlacementPart);
        for extra in [REDSTONE_ID, ELVEN_ID, GAIA_ID] {
            let key = r.item_key(extra);
            r.item_part(key, SpreaderPlacementPart);
        }
        for block in [ID, REDSTONE_ID, ELVEN_ID, GAIA_ID] {
            let key = r.block_key(block);
            r.block_part(key, SpreaderUsePart);
        }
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
        client_hud::is_spreader_at(host, level, pos)
    }

    /// `ManaSpreaderBlockEntity$WandHud.renderHUD` (`SpreaderBE:549–570`): the variant's colour, the traced receiver, then the lens.
    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        client_hud::draw_spreader(host, draw, level, pos, data);
    }
}

/// `commonTick` + `tryShootBurst`: pull from adjacent pools, keep the lock, fire at the traced receiver.
struct SpreaderPart;

#[mod_api::sunrise_part]
impl BlockPart for SpreaderPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for SpreaderPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, nbt, legacy)) = event.subject.with_view(|view| {
            let nbt = view.nbt();
            let legacy = LEGACY_KEYS.iter().any(|name| nbt.get(&key(name)).is_some());
            (view.level(), view.position(), nbt.clone(), legacy)
        }) else {
            return;
        };
        let host = event.subject.host();
        let variant = SpreaderVariant::at(&*host, level, pos);
        let saved = read_for(&nbt, variant);
        let (mut spreader, mut lock) = (saved.spreader, saved.lock);
        let aim = saved.aim();
        let before = cached_receiver_in(level, pos);
        let traced = traced_receiver(host, level, pos, aim, variant, saved.lens);
        let receiver = traced.receiver;
        // A pulse spreader pulls from the pool it is aimed at too (`SpreaderBE:172`).
        let skipped = receiver.filter(|_| variant != SpreaderVariant::Redstone);
        let pulled = pool::pull_adjacent(host, level, pos, skipped, spreader.room());
        spreader.receive(pulled);
        let powered = level.has_neighbor_signal(&*host, pos);
        let powered_last = swap_powered(level, pos, powered);
        if legacy {
            migrate_slice1_flight(host, level, &mut spreader, receiver);
        }
        if let Watchdog::Search(at) = spreader.watchdog(&mut lock) {
            let found = lock
                .burst
                .and_then(|uuid| find_burst(&*host, level, at, uuid));
            spreader.watchdog_found(&mut lock, found);
        }
        let props = burst_props(variant, saved.lens);
        if shoots(variant, powered, powered_last) {
            let target = receiver
                .and_then(|at| mana::block_at(&*host, level, at))
                .map(|(_, receiver)| receiver);
            let gate = fire_gate(variant, traced.valid, target.as_deref());
            if spreader.ready_to_fire(props.mana, gate)
                && let Some((_, uuid)) =
                    burst::spawn_with_props(host, level, pos, aim, props, saved.lens)
            {
                spreader.fire(&mut lock, uuid, runtime::burst_origin(pos), props.mana);
                play_fire_sound(host, level, pos, saved.padding.is_some());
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
        tag.insert(key(KEY_MANA), Tag::Int(read_int(nbt, KEY_MANA).max(0)));
        tag.insert(key(KEY_RECEIVER), receiver_tag(cached_receiver(event.pos)));
        // The renderer and the wand HUD draw the lens and padding; the click is predicted from them.
        tag.insert(
            key(KEY_ITEMS),
            items_tag(lens_slot(nbt).map(|item| {
                let mut item = item.clone();
                item.remove(&key(KEY_SLOT));
                item
            })),
        );
        tag.insert(
            key(KEY_PADDING_COLOR),
            Tag::Int(read_padding(nbt).map_or(-1, i32::from)),
        );
        Some(tag)
    }

    /// The broken spreader's trace and last signal go with it, so a spreader placed there later starts afresh.
    fn pre_remove_side_effects(
        &self,
        level: &mut dyn LevelRandomHost,
        event: &mut PreRemoveSideEffectsEvent<'_>,
    ) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let dimension = level.dimension();
        let in_level = |at: &LevelRef| dimension.is_none_or(|d| at.dimension() == d);
        // A view with no dimension clears `pos` in every level: the cache only ever retraces.
        forget(
            &mut TRACES.lock().unwrap_or_else(PoisonError::into_inner),
            pos,
            in_level,
        );
        forget(
            &mut POWERED.lock().unwrap_or_else(PoisonError::into_inner),
            pos,
            in_level,
        );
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

/// `commonTick`'s `shouldShoot` (`SpreaderBE:223–225`): a mana spreader while unpowered, a pulse spreader on a rising edge.
#[must_use]
pub fn shoots(variant: SpreaderVariant, powered: bool, powered_last_tick: bool) -> bool {
    match variant {
        SpreaderVariant::Mana | SpreaderVariant::Elven | SpreaderVariant::Gaia => !powered,
        SpreaderVariant::Redstone => powered && !powered_last_tick,
    }
}

/// `tryShootBurst`'s receiver gate (`SpreaderBE:437–440`): a pulse spreader needs only a valid trace; a mana spreader needs
/// a receiver that takes bursts now and has room, judged when it fires, not when it was traced.
#[must_use]
pub fn fire_gate(
    variant: SpreaderVariant,
    trace_valid: bool,
    target: Option<&dyn ManaReceiver>,
) -> bool {
    match variant {
        SpreaderVariant::Mana | SpreaderVariant::Elven | SpreaderVariant::Gaia => {
            target.is_some_and(mana::takes_burst)
        }
        SpreaderVariant::Redstone => trace_valid,
    }
}

/// `ManaSpreaderBlockEntity`'s `lastTentativeBurst`: the trace, kept until a cell it crossed changes.
struct CachedTrace {
    aim: [i32; 3],
    variant: SpreaderVariant,
    lens: Option<LensKind>,
    receiver: Option<[i32; 3]>,
    valid: bool,
    cells: Vec<([i32; 3], Option<BlockState>)>,
}

/// Per-spreader state upstream keeps in fields and never saves, keyed by level and position.
type PerSpreader<V, L = LevelRef> = HashMap<(L, [i32; 3]), V>;

static TRACES: LazyLock<Mutex<PerSpreader<CachedTrace>>> = LazyLock::new(Mutex::default);

/// `poweredLastTick`: not saved, so a powered pulse spreader fires once after a reload, as upstream's does.
static POWERED: LazyLock<Mutex<PerSpreader<bool>>> = LazyLock::new(Mutex::default);

/// Drop what is kept for the spreader at `pos` in each level `in_level` accepts.
fn forget<V, L>(kept: &mut PerSpreader<V, L>, pos: [i32; 3], in_level: impl Fn(&L) -> bool) {
    kept.retain(|(level, at), _| *at != pos || !in_level(level));
}

/// Record this tick's `powered` and answer last tick's (`false` for a spreader not seen yet).
fn swap_powered(level: LevelRef, pos: [i32; 3], powered: bool) -> bool {
    let mut kept = POWERED.lock().unwrap_or_else(PoisonError::into_inner);
    kept.insert((level, pos), powered).unwrap_or(false)
}

/// What a trace found: the receiver, and whether the path stayed in loaded columns (`invalidTentativeBurst`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Traced {
    receiver: Option<[i32; 3]>,
    valid: bool,
}

/// `checkForReceiver`: the receiver a burst fired now would land in, re-traced only when its path changed.
fn traced_receiver(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
    aim: [i32; 3],
    variant: SpreaderVariant,
    lens: Option<LensKind>,
) -> Traced {
    let mut traces = TRACES.lock().unwrap_or_else(PoisonError::into_inner);
    let fresh = traces.get(&(level, pos)).is_some_and(|cached| {
        cached.aim == aim
            && cached.variant == variant
            && cached.lens == lens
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
            &burst_props(variant, lens),
            lens,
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
                variant,
                lens,
                receiver: trace.receiver,
                valid: trace.valid,
                cells,
            },
        );
    }
    traces.get(&(level, pos)).map_or(
        Traced {
            receiver: None,
            valid: false,
        },
        |cached| Traced {
            receiver: cached.receiver.filter(|_| cached.valid),
            valid: cached.valid,
        },
    )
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

/// The fire sound (`SpreaderBE:447–448`): blocks, volume 0.05 (a fifth of that under padding), pitch 0.7–1.0.
fn play_fire_sound(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], padded: bool) {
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
        if padded { 0.05 * 0.2 } else { 0.05 },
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
        let [yaw, pitch] = placer
            .body(&*host)
            .and_then(|b| b.entity().rotation(&*host))
            .unwrap_or([0.0, 0.0]);
        set_aim(host, event.level, event.pos, aim_away_from(yaw, pitch));
    }
}

/// `DyeColor` names in id order: the 16 wool blocks a spreader takes as padding.
const WOOL_COLOURS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

const SCAFFOLDING: &str = "minecraft:scaffolding";

fn wool_id(colour: u8) -> String {
    format!("minecraft:{}_wool", WOOL_COLOURS[usize::from(colour)])
}

/// The `DyeColor` id of a wool block item (`ColorHelper.getWoolColor`).
fn wool_colour(id: &str) -> Option<u8> {
    let name = id.strip_prefix("minecraft:")?.strip_suffix("_wool")?;
    WOOL_COLOURS
        .iter()
        .position(|colour| *colour == name)
        .and_then(|colour| u8::try_from(colour).ok())
}

/// What the player holds, as `ManaSpreaderBlock.use` tells it apart (`SpreaderBlock:148–236`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    Empty,
    Wand,
    /// A lens; `in_slot` when it is the same stack as the installed one.
    Lens {
        in_slot: bool,
    },
    /// Wool of a `DyeColor`; `is_padding` when it matches the padding.
    Wool {
        colour: u8,
        is_padding: bool,
    },
    Scaffolding,
    Other,
}

/// One right-click's outcome, each with the sound it plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Click {
    AddLens,
    Cover(u8),
    Scaffold,
    UnScaffold,
    RemoveLens,
    Uncover,
}

impl Click {
    /// `BotaniaSounds.spreaderAddLens` and its five siblings.
    const fn sound(self) -> &'static str {
        match self {
            Self::AddLens => "botania:spreader_add_lens",
            Self::Cover(_) => "botania:spreader_cover",
            Self::Scaffold => "botania:spreader_scaffold",
            Self::UnScaffold => "botania:spreader_un_scaffold",
            Self::RemoveLens => "botania:spreader_remove_lens",
            Self::Uncover => "botania:spreader_uncover",
        }
    }
}

/// The spreader's contents a click reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Contents {
    has_lens: bool,
    padding: Option<u8>,
    scaffolded: bool,
}

/// `ManaSpreaderBlock.use`'s branch order: add (a different lens, different wool, scaffolding where there is none), take the
/// scaffolding off by sneaking, take the lens out, take the padding off; a wand and anything else pass.
fn decide(held: Held, main_hand_empty: bool, sneaking: bool, contents: Contents) -> Option<Click> {
    let add = match held {
        Held::Lens { in_slot: false } => Some(Click::AddLens),
        Held::Wool {
            colour,
            is_padding: false,
        } => Some(Click::Cover(colour)),
        Held::Scaffolding if !contents.scaffolded => Some(Click::Scaffold),
        _ => None,
    };
    if held == Held::Wand {
        None
    } else if add.is_some() {
        add
    } else if contents.scaffolded && sneaking {
        Some(Click::UnScaffold)
    } else if contents.has_lens && (main_hand_empty || held == (Held::Lens { in_slot: true })) {
        Some(Click::RemoveLens)
    } else if contents.padding.is_some()
        && (main_hand_empty
            || matches!(
                held,
                Held::Wool {
                    is_padding: true,
                    ..
                }
            ))
    {
        Some(Click::Uncover)
    } else {
        None
    }
}

/// Whether two stacks are `ItemStack.isSameItemSameTags`.
fn same_stack(a: &ItemStack, b: &ItemStack) -> bool {
    a.same_item(b) && a.same_components(b)
}

fn classify(
    host: &dyn Host,
    player: PlayerRef,
    click: &BlockClick<'_>,
    slot: Option<&ItemStack>,
    padding: Option<u8>,
) -> Held {
    let Some(stack) = click.stack else {
        return Held::Empty;
    };
    if wand::holds_wand(host, player, click.hand) {
        return Held::Wand;
    }
    let id = stack.item().id(host).unwrap_or_default();
    if lens::from_item(id).is_some() {
        Held::Lens {
            in_slot: slot.is_some_and(|slot| same_stack(stack, slot)),
        }
    } else if let Some(colour) = wool_colour(id) {
        Held::Wool {
            colour,
            is_padding: padding == Some(colour),
        }
    } else if id == SCAFFOLDING {
        Held::Scaffolding
    } else {
        Held::Other
    }
}

/// The click's plan on either side: the lens stack in the slot, and what to do.
fn plan(
    host: &dyn Host,
    level: LevelRef,
    state: BlockState,
    click: &BlockClick<'_>,
    player: PlayerRef,
) -> Option<(Click, Option<ItemStack>)> {
    let nbt = host.block_entity(level, click.pos)?.data(host)?;
    let slot = lens_slot(&nbt).and_then(|item| {
        let mut item = item.clone();
        item.remove(&key(KEY_SLOT));
        ItemStack::from_nbt(host, &item)
    });
    let padding = read_padding(&nbt);
    let states = host.block_states();
    let scaffolded = state.property(&states, HAS_SCAFFOLDING).ok().flatten() == Some("true");
    let held = classify(host, player, click, slot.as_ref(), padding);
    let entity = player.body(host)?.entity();
    let main_hand_empty = LivingRef::new(entity)
        .with_hand_item(host, Hand::Main, |_| ())
        .is_none();
    let sneaking = entity.is_shift_key_down(host) == Some(true);
    let contents = Contents {
        has_lens: slot.is_some(),
        padding,
        scaffolded,
    };
    decide(held, main_hand_empty, sneaking, contents).map(|click| (click, slot))
}

/// `ManaSpreaderBlock.use`: lens, padding and scaffolding clicks.
struct SpreaderUsePart;

#[mod_api::sunrise_part]
impl BlockPart for SpreaderUsePart {
    fn use_item_on(
        &self,
        host: HostSide,
        event: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        click(host, event.state, event.click)
    }

    fn use_without_item(
        &self,
        host: HostSide,
        event: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        click(host, event.state, event.click)
    }
}

/// Both hooks decide from the held stack alone, so a click that reaches both is answered once.
fn click(host: HostSide, state: BlockState, click: &BlockClick<'_>) -> Option<InteractionResult> {
    match host {
        HostSide::Client(host) => {
            let player = host.player(click.player)?;
            let level = player.level(&*host)?;
            plan(&*host, level, state, click, player)?;
            Some(InteractionResult::Success)
        }
        HostSide::Server(host) => {
            let player = host.player(click.player)?;
            let level = player.level(&*host)?;
            let (action, slot) = plan(&*host, level, state, click, player)?;
            act(host, level, state, click, player, action, slot);
            Some(InteractionResult::Success)
        }
    }
}

/// Carry out `action` (`SpreaderBlock:176–234`) and tell the clients.
fn act(
    host: &mut dyn ServerHost,
    level: LevelRef,
    state: BlockState,
    click: &BlockClick<'_>,
    player: PlayerRef,
    action: Click,
    slot: Option<ItemStack>,
) {
    let pos = click.pos;
    let creative = player.is_creative(&*host) == Some(true);
    let held = click.stack.cloned();
    let living = player.body(&*host).map(|b| LivingRef::new(b.entity()));
    let shrink_held = |host: &mut dyn ServerHost| {
        if let Some(living) = living {
            let _ = living.set_hand_item(
                host,
                click.hand,
                held.clone().and_then(|stack| stack.shrink(1)),
            );
        }
    };
    let give_back = |host: &mut dyn ServerHost, stack: ItemStack| {
        let _ = player.give_stack(host, stack);
    };
    let mut data = Compound::new();
    match action {
        Click::AddLens => {
            let Some(mut lens) = held.clone() else {
                return;
            };
            let _ = lens.set_count(1);
            shrink_held(host);
            if let Some(old) = slot {
                give_back(host, old);
            }
            data.insert(key(KEY_ITEMS), items_tag(lens.to_nbt(&*host)));
        }
        Click::Cover(colour) => {
            // Upstream shrinks the wool in creative too.
            shrink_held(host);
            if let Some(old) = read_padding_of(&*host, level, pos)
                && let Some(wool) = stack_of(&*host, &wool_id(old))
            {
                give_back(host, wool);
            }
            data.insert(key(KEY_PADDING_COLOR), Tag::Int(i32::from(colour)));
        }
        Click::Scaffold => {
            if !set_scaffolding(host, level, pos, true) {
                return;
            }
            if !creative {
                shrink_held(host);
            }
        }
        Click::UnScaffold => {
            if !creative && let Some(scaffolding) = stack_of(&*host, SCAFFOLDING) {
                give_back(host, scaffolding);
            }
            if !set_scaffolding(host, level, pos, false) {
                return;
            }
        }
        Click::RemoveLens => {
            if let Some(old) = slot {
                give_back(host, old);
            }
            data.insert(key(KEY_ITEMS), items_tag(None));
        }
        Click::Uncover => {
            if let Some(old) = read_padding_of(&*host, level, pos)
                && let Some(wool) = stack_of(&*host, &wool_id(old))
            {
                give_back(host, wool);
            }
            data.insert(key(KEY_PADDING_COLOR), Tag::Int(-1));
        }
    }
    if !data.is_empty() {
        state::merge_data(host, level, pos, data);
        if let Some(entity) = host.block_entity(level, pos) {
            let _ = entity.sync(host);
        }
    }
    let _ = state;
    let at = pos.map(|c| f64::from(c) + 0.5);
    level.play_sound(
        host,
        action.sound(),
        at,
        SoundSource::Blocks,
        1.0,
        1.0,
        None,
    );
}

fn read_padding_of(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<u8> {
    read_padding(&host.block_entity(level, pos)?.data(host)?)
}

fn stack_of(host: &dyn Host, id: &str) -> Option<ItemStack> {
    Some(ItemStack::of(host.item_key(&Identifier::parse(id).ok()?)?))
}

/// `BlockState.setValue(HAS_SCAFFOLDING, …)` through `Level.setBlockAndUpdate`.
fn set_scaffolding(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], on: bool) -> bool {
    let value = if on { "true" } else { "false" };
    let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS;
    level.set_block_property(host, pos, HAS_SCAFFOLDING, value, flags) == Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::flowers;

    #[test]
    fn the_firing_lock_survives_a_save() {
        let mut spreader = Spreader {
            mana: 200,
            ..Spreader::new()
        };
        let mut lock = BurstLock::default();
        let uuid = 0x0123_4567_89AB_CDEF_FEDC_BA98_7654_3210;
        spreader.fire(&mut lock, uuid, runtime::burst_origin([3, 64, -7]), 160);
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
            variant: SpreaderVariant::Mana,
            lens: None,
            receiver: Some([5, 64, 0]),
            valid: true,
            cells: Vec::new(),
        };
        let mut traces: PerSpreader<CachedTrace, u8> = HashMap::new();
        for key in [(0, [0, 64, 0]), (1, [0, 64, 0]), (0, [3, 64, 0])] {
            traces.insert(key, cached());
        }
        forget(&mut traces, [0, 64, 0], |level| *level == 0);
        let mut left: Vec<_> = traces.into_keys().collect();
        left.sort_unstable();
        assert_eq!(left, [(0, [3, 64, 0]), (1, [0, 64, 0])]);
    }

    #[test]
    fn a_spreader_receives_bursts() {
        assert!(BLOCK.load(&Compound::new()).can_receive_from_bursts());
    }

    #[test]
    fn a_spreader_never_traced_shows_no_receiver() {
        let saved = read(&aim_fields([0, 0, 1]));
        assert_eq!(
            readout_line(&saved, SpreaderVariant::Mana, [30_000_000, 5, 1], None, 3),
            "Mana Spreader at [30000000, 5, 1]: 0/1000 mana, aim [0, 0, 1], in flight false, receiver none, rotation [90.0, 0.0], variant mana, lens none, t=3"
        );
    }

    const BARE: Contents = Contents {
        has_lens: false,
        padding: None,
        scaffolded: false,
    };

    #[test]
    fn a_pulse_spreader_fires_on_a_rising_edge_and_a_mana_spreader_pauses_on_signal() {
        use SpreaderVariant::{Mana, Redstone};
        assert!(shoots(Mana, false, false));
        assert!(shoots(Mana, false, true));
        assert!(!shoots(Mana, true, false));
        assert!(shoots(Redstone, true, false));
        assert!(!shoots(Redstone, true, true));
        assert!(!shoots(Redstone, false, true));
        assert!(!shoots(Redstone, false, false));
    }

    #[test]
    fn the_fire_gate_wants_a_taking_receiver_for_mana_and_only_a_valid_trace_for_a_pulse() {
        use SpreaderVariant::{Mana, Redstone};
        let spreader = SpreaderBlock::new(read(&Compound::new()), Mana);
        assert!(fire_gate(Mana, true, Some(&spreader)));
        assert!(!fire_gate(Mana, true, None));
        assert!(fire_gate(Redstone, true, None));
        assert!(!fire_gate(Redstone, false, Some(&spreader)));
    }

    #[test]
    fn the_lens_and_padding_read_from_the_saved_slot() {
        let mut lens = Compound::new();
        lens.insert(key("id"), Tag::String("botania:lens_bounce".into()));
        lens.insert(key("count"), Tag::Int(1));
        let mut nbt = Compound::new();
        nbt.insert(key(KEY_ITEMS), items_tag(Some(lens)));
        nbt.insert(key(KEY_PADDING_COLOR), Tag::Int(14));
        let saved = read(&nbt);
        assert_eq!(saved.lens, Some(LensKind::Bounce));
        assert_eq!(saved.padding, Some(14));
        let bare = read(&Compound::new());
        assert_eq!((bare.lens, bare.padding), (None, None));
        nbt.insert(key(KEY_ITEMS), items_tag(None));
        nbt.insert(key(KEY_PADDING_COLOR), Tag::Int(-1));
        let saved = read(&nbt);
        assert_eq!((saved.lens, saved.padding), (None, None));
    }

    #[test]
    fn a_redstone_spreader_reads_its_variant_and_lens_in_the_info_line() {
        let mut lens = Compound::new();
        lens.insert(key("id"), Tag::String("botania:lens_speed".into()));
        let mut nbt = aim_fields([1, 0, 0]);
        nbt.insert(key(KEY_ITEMS), items_tag(Some(lens)));
        let line = readout_line(&read(&nbt), SpreaderVariant::Redstone, [0, 64, 0], None, 1);
        assert!(
            line.ends_with("variant redstone, lens botania:lens_speed, t=1"),
            "{line}"
        );
        assert!(line.starts_with("Pulse Mana Spreader at"), "{line}");
    }

    #[test]
    fn wool_ids_map_to_dye_colours_both_ways() {
        for colour in 0..16u8 {
            assert_eq!(wool_colour(&wool_id(colour)), Some(colour));
        }
        assert_eq!(wool_id(0), "minecraft:white_wool");
        assert_eq!(wool_id(8), "minecraft:light_gray_wool");
        assert_eq!(wool_colour("minecraft:white_carpet"), None);
        assert_eq!(wool_colour("botania:white_wool"), None);
    }

    #[test]
    fn a_new_lens_goes_in_and_the_same_lens_or_an_empty_hand_takes_it_out() {
        let lensed = Contents {
            has_lens: true,
            ..BARE
        };
        let lens = |in_slot| Held::Lens { in_slot };
        assert_eq!(
            decide(lens(false), false, false, BARE),
            Some(Click::AddLens)
        );
        assert_eq!(
            decide(lens(false), false, false, lensed),
            Some(Click::AddLens)
        );
        assert_eq!(
            decide(lens(true), false, false, lensed),
            Some(Click::RemoveLens)
        );
        assert_eq!(
            decide(Held::Empty, true, false, lensed),
            Some(Click::RemoveLens)
        );
        assert_eq!(decide(Held::Empty, true, false, BARE), None);
        assert_eq!(decide(lens(true), false, false, BARE), None);
    }

    #[test]
    fn a_wand_and_other_items_never_change_the_spreader() {
        let full = Contents {
            has_lens: true,
            padding: Some(3),
            scaffolded: true,
        };
        assert_eq!(decide(Held::Wand, false, true, full), None);
        assert_eq!(decide(Held::Other, false, false, full), None);
        assert_eq!(
            decide(Held::Other, false, true, full),
            Some(Click::UnScaffold)
        );
    }

    #[test]
    fn wool_pads_other_wool_swaps_and_the_same_wool_or_an_empty_hand_uncovers() {
        let padded = Contents {
            padding: Some(2),
            ..BARE
        };
        let wool = |colour, is_padding| Held::Wool { colour, is_padding };
        assert_eq!(
            decide(wool(5, false), false, false, BARE),
            Some(Click::Cover(5))
        );
        assert_eq!(
            decide(wool(5, false), false, false, padded),
            Some(Click::Cover(5))
        );
        assert_eq!(
            decide(wool(2, true), false, false, padded),
            Some(Click::Uncover)
        );
        assert_eq!(
            decide(Held::Empty, true, false, padded),
            Some(Click::Uncover)
        );
        assert_eq!(decide(wool(2, true), false, false, BARE), None);
    }

    #[test]
    fn scaffolding_goes_on_once_and_sneaking_takes_it_off_in_upstream_click_order() {
        let scaffolded = Contents {
            scaffolded: true,
            ..BARE
        };
        assert_eq!(
            decide(Held::Scaffolding, false, false, BARE),
            Some(Click::Scaffold)
        );
        assert_eq!(
            decide(Held::Scaffolding, false, true, scaffolded),
            Some(Click::UnScaffold)
        );
        assert_eq!(decide(Held::Scaffolding, false, false, scaffolded), None);
        // Taking the scaffolding off outranks removing the lens and the padding.
        let all = Contents {
            has_lens: true,
            padding: Some(1),
            scaffolded: true,
        };
        assert_eq!(
            decide(Held::Empty, true, true, all),
            Some(Click::UnScaffold)
        );
        assert_eq!(
            decide(Held::Empty, true, false, all),
            Some(Click::RemoveLens)
        );
    }

    #[test]
    fn each_click_plays_its_own_sound() {
        let all = [
            Click::AddLens,
            Click::Cover(0),
            Click::Scaffold,
            Click::UnScaffold,
            Click::RemoveLens,
            Click::Uncover,
        ];
        let mut sounds: Vec<_> = all.iter().map(|click| click.sound()).collect();
        sounds.sort_unstable();
        sounds.dedup();
        assert_eq!(sounds.len(), 6);
        assert!(
            sounds
                .iter()
                .all(|sound| sound.starts_with("botania:spreader_"))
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

    #[test]
    fn the_elven_spreader_is_a_variant_of_its_block() {
        assert_eq!(ELVEN_ID, "botania:elven_spreader");
        let elven = SpreaderVariant::Elven;
        assert_eq!(SpreaderVariant::from_block_id(ELVEN_ID), Some(elven));
        assert_eq!(elven.block_id(), ELVEN_ID);
        assert_eq!(elven.name(), "Elven Mana Spreader");
        assert_eq!(elven.word(), "elven");
        assert_eq!(elven.hud_colour(), 16_711_854);
        for variant in [SpreaderVariant::Mana, SpreaderVariant::Redstone, elven] {
            assert_eq!(
                SpreaderVariant::from_block_id(variant.block_id()),
                Some(variant)
            );
        }
    }

    #[test]
    fn the_elven_burst_is_240_mana_at_motion_one_and_a_quarter() {
        let elven = variant_props(SpreaderVariant::Elven);
        assert_eq!(elven.mana, 240);
        assert_eq!(elven.pre_loss, 80);
        assert_eq!(elven.loss, 4.0);
        assert_eq!(elven.gravity, 0.0);
        assert_eq!(elven.motion, 1.25);
        assert_eq!(elven.color, 16_729_540);
        assert_eq!(elven.color, 0xFF_45C4);
    }

    #[test]
    fn lenses_scale_the_elven_burst_from_its_own_base() {
        assert_eq!(
            burst_props(SpreaderVariant::Elven, None),
            variant_props(SpreaderVariant::Elven)
        );
        let velocity = burst_props(SpreaderVariant::Elven, Some(LensKind::Velocity));
        assert_eq!((velocity.mana, velocity.pre_loss), (180, 26));
        assert_eq!((velocity.loss, velocity.motion), (8.0, 2.5));
        let potency = burst_props(SpreaderVariant::Elven, Some(LensKind::Potency));
        assert_eq!(potency.mana, 480);
        assert_eq!((potency.loss, potency.motion), (8.0, 1.0625));
        let efficiency = burst_props(SpreaderVariant::Elven, Some(LensKind::Efficiency));
        assert_eq!((efficiency.loss, efficiency.pre_loss), (0.8, 88));
        let resistance = burst_props(SpreaderVariant::Elven, Some(LensKind::Resistance));
        assert_eq!((resistance.pre_loss, resistance.motion), (180, 1.0));
    }

    #[test]
    fn an_elven_spreader_gates_like_a_mana_spreader() {
        use SpreaderVariant::{Elven, Mana};
        for (powered, last) in [(false, false), (false, true), (true, false), (true, true)] {
            assert_eq!(
                shoots(Elven, powered, last),
                shoots(Mana, powered, last),
                "{powered} {last}"
            );
        }
        let spreader = SpreaderBlock::new(read(&Compound::new()), Elven);
        assert!(fire_gate(Elven, true, Some(&spreader)));
        assert!(!fire_gate(Elven, true, None));
    }

    #[test]
    fn all_three_spreaders_share_the_one_block_entity_type_and_capacity() {
        assert_eq!(TYPE, "mana_spreader");
        assert_eq!(runtime::SPREADER_CAPACITY, 1000);
        let nbt = compound(vec![(KEY_MANA, Tag::Int(5_000))]);
        assert_eq!(
            read(&nbt).spreader.mana,
            1000,
            "the elven capacity is 1 000"
        );
    }

    #[test]
    fn an_elven_spreader_reads_its_variant_in_the_info_line() {
        let nbt = aim_fields([0, 1, 0]);
        let line = readout_line(&read(&nbt), SpreaderVariant::Elven, [0, 64, 0], None, 1);
        assert!(line.starts_with("Elven Mana Spreader at"), "{line}");
        assert!(line.ends_with("variant elven, lens none, t=1"), "{line}");
    }

    #[test]
    fn the_gaia_spreader_is_a_variant_of_its_block() {
        assert_eq!(GAIA_ID, "botania:gaia_spreader");
        let gaia = SpreaderVariant::Gaia;
        assert_eq!(SpreaderVariant::from_block_id(GAIA_ID), Some(gaia));
        assert_eq!(gaia.block_id(), GAIA_ID);
        assert_eq!(gaia.name(), "Gaia Mana Spreader");
        assert_eq!(gaia.word(), "gaia");
        assert_eq!(gaia.hud_colour(), 0x00_FF00);
        assert_eq!(gaia.capacity(), 6_400);
    }

    #[test]
    fn the_gaia_burst_is_640_mana_at_motion_two() {
        let gaia = variant_props(SpreaderVariant::Gaia);
        assert_eq!((gaia.mana, gaia.pre_loss), (640, 120));
        assert_eq!((gaia.loss, gaia.gravity, gaia.motion), (20.0, 0.0, 2.0));
        assert_eq!(gaia.color, 0x20_FF20);
    }

    #[test]
    fn lenses_scale_the_gaia_burst_from_its_own_base() {
        assert_eq!(
            burst_props(SpreaderVariant::Gaia, None),
            variant_props(SpreaderVariant::Gaia)
        );
        let velocity = burst_props(SpreaderVariant::Gaia, Some(LensKind::Velocity));
        assert_eq!(velocity.motion, 4.0);
        let potency = burst_props(SpreaderVariant::Gaia, Some(LensKind::Potency));
        assert_eq!(potency.mana, 1_280);
    }

    #[test]
    fn a_gaia_spreader_gates_like_a_mana_spreader() {
        use SpreaderVariant::{Gaia, Mana};
        for (powered, last) in [(false, false), (false, true), (true, false), (true, true)] {
            assert_eq!(
                shoots(Gaia, powered, last),
                shoots(Mana, powered, last),
                "{powered} {last}"
            );
        }
        let spreader = SpreaderBlock::new(read(&Compound::new()), Gaia);
        assert!(fire_gate(Gaia, true, Some(&spreader)));
        assert!(!fire_gate(Gaia, true, None));
    }

    #[test]
    fn the_gaia_spreader_holds_6400_mana_and_the_others_1000() {
        assert_eq!(runtime::SPREADER_CAPACITY, 1000);
        let nbt = compound(vec![(KEY_MANA, Tag::Int(9_000))]);
        assert_eq!(read_for(&nbt, SpreaderVariant::Gaia).spreader.mana, 6_400);
        assert_eq!(
            read_for(&nbt, SpreaderVariant::Gaia).spreader.capacity,
            6_400
        );
        assert_eq!(read_for(&nbt, SpreaderVariant::Elven).spreader.mana, 1_000);
        assert_eq!(read(&nbt).spreader.mana, 1_000);
    }

    #[test]
    fn a_gaia_spreader_reads_its_variant_in_the_info_line() {
        let nbt = aim_fields([0, 1, 0]);
        let line = readout_line(
            &read_for(&nbt, SpreaderVariant::Gaia),
            SpreaderVariant::Gaia,
            [0, 64, 0],
            None,
            1,
        );
        assert!(line.starts_with("Gaia Mana Spreader at"), "{line}");
        assert!(line.ends_with("variant gaia, lens none, t=1"), "{line}");
    }
}
