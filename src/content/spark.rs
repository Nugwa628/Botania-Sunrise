//! The Spark (`botania:spark`): the entity, its item and augments, the transfer rules and the right-click (s6.md §1; lane s6-spark).
use std::sync::OnceLock;

use mod_api::{
    AttachmentCodec, AttachmentDescriptor, AttachmentError, AttachmentKey, AttachmentSyncCodec,
    CodecContext, Compound, Direction, DispenseItemEvent, Dispensed, EntityInteractEvent,
    EntityPart, EntityRef, EntitySpawn, EntityTypeKey, GeneralEntityCategory,
    GeneralEntityTickEvent, GeneralSavePolicy, Hand, Holder, Host, HostSide, InteractionResult,
    ItemKey, ItemPart, ItemPlace, ItemStack, LevelRef, LivingRef, PlayerRef, Registrar,
    RegistrationContext, ServerHost, SpawnBody, Tag, UseOnEvent,
};

use crate::client::spark_render::{self, SparkLook};
use crate::content::wand;
use crate::mana;
use crate::mana_item::{self, ManaData, ManaItem, Source};
use crate::module::BotaniaModule;
use crate::state::{self, read_bool, read_int};

/// `BotaniaEntities.SPARK`.
pub const KIND: &str = "botania:spark";
/// `BotaniaItems.spark`.
pub const ITEM: &str = "botania:spark";
/// `SparkUpgradeType` (but none) with the item of each augment.
pub const AUGMENTS: [(Upgrade, &str); 4] = [
    (Upgrade::Dispersive, "botania:spark_upgrade_dispersive"),
    (Upgrade::Dominant, "botania:spark_upgrade_dominant"),
    (Upgrade::Recessive, "botania:spark_upgrade_recessive"),
    (Upgrade::Isolated, "botania:spark_upgrade_isolated"),
];
/// The wand that removes sparks and augments and shows the network.
#[cfg(test)]
const WAND: &str = "botania:twig_wand";

/// `SparkHelper.SPARK_SCAN_RANGE`.
pub const SCAN_RANGE: f64 = 12.0;
/// The most a spark moves per tick, shared between its targets (`MSE:200–247`).
pub const TRANSFER_RATE: i32 = 1000;
/// `sized(0.2, 0.5)`.
const HEIGHT: f64 = 0.5;

/// Saved keys (`Spark:77–85`, `MSE:391–399`).
pub const KEY_NETWORK: &str = "network";
pub const KEY_UPGRADE: &str = "upgrade";
pub const KEY_INVIS: &str = "invis";

/// Spark augment type, with ordinals matching upstream `SparkUpgradeType`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Upgrade {
    #[default]
    None = 0,
    Dispersive = 1,
    Dominant = 2,
    Recessive = 3,
    Isolated = 4,
}

impl Upgrade {
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::Dispersive,
        Self::Dominant,
        Self::Recessive,
        Self::Isolated,
    ];

    #[must_use]
    pub const fn ordinal(self) -> i32 {
        self as i32
    }

    #[must_use]
    pub const fn from_ordinal(ordinal: i32) -> Option<Self> {
        match ordinal {
            0 => Some(Self::None),
            1 => Some(Self::Dispersive),
            2 => Some(Self::Dominant),
            3 => Some(Self::Recessive),
            4 => Some(Self::Isolated),
            _ => None,
        }
    }

    /// The lower-case name the readout prints.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Dispersive => "dispersive",
            Self::Dominant => "dominant",
            Self::Recessive => "recessive",
            Self::Isolated => "isolated",
        }
    }

    /// The augment item that sets this type; none for [`Self::None`].
    #[must_use]
    pub fn item_id(self) -> Option<&'static str> {
        AUGMENTS
            .iter()
            .find_map(|(upgrade, id)| (*upgrade == self).then_some(*id))
    }

    /// The type an augment item sets.
    #[must_use]
    pub fn of_item(id: &str) -> Option<Self> {
        AUGMENTS
            .iter()
            .find_map(|(upgrade, item)| (*item == id).then_some(*upgrade))
    }
}

/// A block that a Spark can attach above (pool, plate, enchanter).
pub trait SparkAttachable: Sync {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool;

    fn can_attach(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        let _ = (host, level, pos);
        true
    }

    fn incoming_done(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool;

    fn available_space(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> i32;

    fn is_pool(&self) -> bool {
        false
    }
}

/// The spark-attachable block at `pos`, among the content modules.
#[must_use]
pub fn attachable_at(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
) -> Option<&'static dyn SparkAttachable> {
    crate::content::MODULES
        .iter()
        .filter_map(|module| module.spark_attachable())
        .find(|attachable| attachable.is_at(host, level, pos))
}

/// The vanilla dye ids, in `DyeColor` order: a dye's index is a spark network.
const DYES: [&str; 16] = [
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

/// The network a dye item sets (`DyeItem.getDyeColor().getId()`).
#[must_use]
pub fn dye_network(item_id: &str) -> Option<i32> {
    let name = item_id.strip_prefix("minecraft:")?.strip_suffix("_dye")?;
    DYES.iter().position(|dye| *dye == name).map(|i| i as i32)
}

/// A network's dye name; an out-of-range network reads as white.
#[must_use]
pub fn network_name(network: i32) -> &'static str {
    DYES[usize::try_from(network)
        .ok()
        .filter(|i| *i < 16)
        .unwrap_or(0)]
}

/// One spark's data. The first three fields are saved and synced; the rest is rebuilt on the first tick.
#[derive(Clone, Debug, PartialEq)]
pub struct SparkState {
    pub network: i32,
    pub upgrade: Upgrade,
    pub invis: bool,
    pub first_tick: bool,
    pub receiver_was_full: bool,
    pub outgoing: Vec<EntityRef>,
    pub inbound: Vec<EntityRef>,
}

impl Default for SparkState {
    fn default() -> Self {
        Self {
            network: 0,
            upgrade: Upgrade::None,
            invis: false,
            first_tick: true,
            receiver_was_full: true,
            outgoing: Vec::new(),
            inbound: Vec::new(),
        }
    }
}

impl SparkState {
    #[must_use]
    pub fn new(network: i32) -> Self {
        Self {
            network: network.clamp(0, 15),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn fields(&self) -> Compound {
        state::compound(vec![
            (KEY_NETWORK, Tag::Int(self.network)),
            (KEY_UPGRADE, Tag::Int(self.upgrade.ordinal())),
            (KEY_INVIS, Tag::Byte(i8::from(self.invis))),
        ])
    }

    #[must_use]
    pub fn read(nbt: &Compound) -> Self {
        Self {
            network: read_int(nbt, KEY_NETWORK).clamp(0, 15),
            upgrade: Upgrade::from_ordinal(read_int(nbt, KEY_UPGRADE)).unwrap_or_default(),
            invis: read_bool(nbt, KEY_INVIS, false),
            ..Self::default()
        }
    }
}

/// What a spark knows of the receiver under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receiver {
    pub mana: i32,
    pub full: bool,
}

/// What a spark knows of another spark: its network and augment and what lies under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Peer {
    pub network: i32,
    pub upgrade: Upgrade,
    pub is_pool: bool,
    pub incoming_done: bool,
    pub receiver: Option<Receiver>,
}

/// A Recessive spark's targets: not Dominant, Recessive or Isolated (`MSE:272–279`).
#[must_use]
pub const fn recessive_target(theirs: Upgrade) -> bool {
    !matches!(
        theirs,
        Upgrade::Dominant | Upgrade::Recessive | Upgrade::Isolated
    )
}

/// A Dominant spark's sources: a plain spark on a pool (`MSE:281–288`).
#[must_use]
pub const fn dominant_source(theirs: Upgrade, is_pool: bool) -> bool {
    matches!(theirs, Upgrade::None) && is_pool
}

/// The outgoing filter (`MSE:413–430`) for `peer` against a spark of `network` with augment `mine`.
#[must_use]
pub fn keeps_outgoing(mine: Upgrade, network: i32, peer: Option<&Peer>) -> bool {
    let Some(peer) = peer else {
        return false;
    };
    peer.network == network
        && !peer.incoming_done
        && peer.receiver.is_some_and(|receiver| !receiver.full)
        && ((mine == Upgrade::None && peer.upgrade == Upgrade::Dominant)
            || (mine == Upgrade::Recessive
                && matches!(peer.upgrade, Upgrade::None | Upgrade::Dispersive))
            || !peer.is_pool)
}

/// The inbound filter (`MSE:432–452`); `own` is the receiver under this spark.
#[must_use]
pub fn keeps_inbound(
    mine: Upgrade,
    network: i32,
    own: Option<Receiver>,
    peer: Option<&Peer>,
) -> bool {
    let Some(peer) = peer else {
        return false;
    };
    peer.network == network
        && peer.receiver.is_some_and(|receiver| receiver.mana != 0)
        && own.is_some_and(|receiver| !receiver.full)
        && ((mine == Upgrade::Dominant && peer.upgrade == Upgrade::None) || !peer.is_pool)
}

/// The share each outgoing target is sent (`MSE:200–247`): `None` is a target the loop skips.
#[must_use]
pub fn split_outgoing(mana: i32, space: &[Option<i32>]) -> Vec<i32> {
    let len = i32::try_from(space.len()).unwrap_or(i32::MAX);
    let total = len.saturating_mul(TRANSFER_RATE).min(mana).max(0);
    let (mut spent, mut count) = (0, len);
    space
        .iter()
        .map(|space| {
            count -= 1;
            let Some(space) = space else {
                return 0;
            };
            let spend = (*space).min((total - spent) / (count + 1)).max(0);
            spent += spend;
            spend
        })
        .collect()
}

/// The share taken from each inbound source (`MSE:232–253`), sources sorted by mana ascending: `None` is skipped.
#[must_use]
pub fn split_inbound(room: i32, mana: &[Option<i32>]) -> Vec<i32> {
    let len = i32::try_from(mana.len()).unwrap_or(i32::MAX);
    let needed = len.saturating_mul(TRANSFER_RATE).min(room).max(0);
    let (mut received, mut count) = (0, len);
    mana.iter()
        .map(|mana| {
            count -= 1;
            let Some(mana) = mana else {
                return 0;
            };
            let gained = (*mana).min((needed - received) / (count + 1)).max(0);
            received += gained;
            gained
        })
        .collect()
}

/// The block a spark at `pos` is attached to: `floor(x), floor(y - 1), floor(z)`.
#[must_use]
pub fn attach_pos(pos: [f64; 3]) -> [i32; 3] {
    [
        pos[0].floor() as i32,
        (pos[1] - 1.0).floor() as i32,
        pos[2].floor() as i32,
    ]
}

/// Where a spark attached to `block` stands (`SparkItem:35–65`).
#[must_use]
pub fn spawn_pos(block: [i32; 3]) -> [f64; 3] {
    [
        f64::from(block[0]) + 0.5,
        f64::from(block[1]) + 1.25,
        f64::from(block[2]) + 0.5,
    ]
}

/// The centre a spark scans around: `(x, y + height / 2, z)`.
#[must_use]
pub fn scan_center(pos: [f64; 3]) -> [f64; 3] {
    [pos[0], pos[1] + HEIGHT / 2.0, pos[2]]
}

/// `/botania info`'s line for the spark above `attachable`.
#[must_use]
pub fn format_readout(attachable: [i32; 3], state: &SparkState) -> String {
    format!(
        "Spark above {attachable:?}: network {}, upgrade {}, outgoing {}, inbound {}, invis {}",
        network_name(state.network),
        state.upgrade.name(),
        state.outgoing.len(),
        state.inbound.len(),
        state.invis,
    )
}

static STATE: OnceLock<AttachmentKey<SparkState>> = OnceLock::new();
static TYPE: OnceLock<EntityTypeKey> = OnceLock::new();
static SPARK_ITEM: OnceLock<ItemKey> = OnceLock::new();
static AUGMENT_ITEMS: OnceLock<[ItemKey; 4]> = OnceLock::new();

fn encode(state: &SparkState, _: &CodecContext) -> Result<Option<Compound>, AttachmentError> {
    Ok(Some(state.fields()))
}

fn decode(nbt: &Compound, _: &CodecContext) -> Result<SparkState, AttachmentError> {
    Ok(SparkState::read(nbt))
}

fn encode_sync(
    state: &SparkState,
    _: &CodecContext,
    _: bool,
) -> Result<Option<Compound>, AttachmentError> {
    Ok(Some(state.fields()))
}

/// Whether `entity` is a spark.
#[must_use]
pub fn is_spark(host: &dyn Host, entity: EntityRef) -> bool {
    TYPE.get().is_some_and(|ty| entity.kind(host) == Some(*ty))
}

/// A spark's data (the synced copy on a client); `None` for anything but a spark.
pub fn state_of(host: &mut dyn Host, entity: EntityRef) -> Option<SparkState> {
    if !is_spark(host, entity) {
        return None;
    }
    STATE
        .get()?
        .get(host, Holder::Entity(entity.id().get()), SparkState::clone)
        .ok()
}

fn write_state(host: &mut dyn ServerHost, entity: EntityRef, value: SparkState) {
    if let Some(key) = STATE.get() {
        let _ = key.set(host, Holder::Entity(entity.id().get()), value);
    }
}

/// A spark's augment (`ManaSpark.getUpgrade`), for the Spark Tinkerer.
pub fn upgrade_of(host: &mut dyn Host, spark: EntityRef) -> Option<Upgrade> {
    state_of(host, spark).map(|state| state.upgrade)
}

/// The item stack of `upgrade`'s augment; none for [`Upgrade::None`].
#[must_use]
pub fn augment_stack(upgrade: Upgrade) -> Option<ItemStack> {
    let items = AUGMENT_ITEMS.get()?;
    let index = AUGMENTS.iter().position(|(kind, _)| *kind == upgrade)?;
    Some(ItemStack::of(items[index]))
}

/// A spark with where it stands.
#[derive(Clone, Copy, Debug)]
struct Spark {
    entity: EntityRef,
    level: LevelRef,
    pos: [f64; 3],
    block: [i32; 3],
}

impl Spark {
    fn locate(host: &dyn Host, entity: EntityRef) -> Option<Self> {
        let pos = entity.position(host)?;
        Some(Self {
            entity,
            level: entity.level(host)?,
            pos,
            block: attach_pos(pos),
        })
    }

    fn center(&self) -> [f64; 3] {
        scan_center(self.pos)
    }
}

fn receiver_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<Receiver> {
    mana::block_at(host, level, pos).map(|(_, receiver)| Receiver {
        mana: receiver.current_mana(),
        full: receiver.is_full(),
    })
}

/// `other` as `mine` sees it, or `None` when it is gone, not a spark or has nothing under it.
fn peer_of(host: &mut dyn Host, other: EntityRef) -> Option<(Spark, Peer)> {
    if other.is_alive(host) != Some(true) {
        return None;
    }
    let state = state_of(host, other)?;
    let spark = Spark::locate(host, other)?;
    let attachable = attachable_at(host, spark.level, spark.block)?;
    let is_pool = attachable.is_pool();
    let peer = Peer {
        network: state.network,
        upgrade: state.upgrade,
        is_pool,
        incoming_done: !is_pool && attachable.incoming_done(host, spark.level, spark.block),
        receiver: receiver_at(host, spark.level, spark.block),
    };
    Some((spark, peer))
}

/// `SparkHelper.getSparksAround`: the live sparks of `network` within the scan box about `center`.
fn sparks_around(
    host: &mut dyn Host,
    level: LevelRef,
    center: [f64; 3],
    network: i32,
) -> Vec<EntityRef> {
    let (min, max) = scan_box(center);
    let mut found = Vec::new();
    let _ = level.visit_entities_in(&*host, min, max, &mut |entity| {
        found.push(entity);
        std::ops::ControlFlow::Continue(())
    });
    found.retain(|entity| {
        entity.is_alive(&*host) == Some(true)
            && state_of(host, *entity).is_some_and(|state| state.network == network)
    });
    found
}

/// `SparkHelper.getSparkForBlock`: the one spark attached above `pos`.
#[must_use]
pub fn attached_spark(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<EntityRef> {
    let min = [f64::from(pos[0]), f64::from(pos[1] + 1), f64::from(pos[2])];
    let max = min.map(|c| c + 1.0);
    let mut found = Vec::new();
    let _ = level.visit_entities_in(host, min, max, &mut |entity| {
        if is_spark(host, entity) && entity.is_alive(host) == Some(true) {
            found.push(entity);
        }
        std::ops::ControlFlow::Continue(())
    });
    match found.as_slice() {
        [only] => Some(*only),
        _ => None,
    }
}

/// Drop out of `state`'s lists everything the filters no longer keep (`MSE:413–452`).
fn filter(host: &mut dyn ServerHost, me: &Spark, state: &mut SparkState) {
    let own = receiver_at(&*host, me.level, me.block);
    let (mine, network) = (state.upgrade, state.network);
    let keep = |host: &mut dyn ServerHost, list: &[EntityRef], outgoing: bool| {
        list.iter()
            .copied()
            .filter(|other| *other != me.entity)
            .filter(|other| {
                let peer = peer_of(host, *other).map(|(_, peer)| peer);
                if outgoing {
                    keeps_outgoing(mine, network, peer.as_ref())
                } else {
                    keeps_inbound(mine, network, own, peer.as_ref())
                }
            })
            .collect::<Vec<_>>()
    };
    let outgoing = keep(host, &state.outgoing, true);
    let inbound = keep(host, &state.inbound, false);
    state.outgoing = outgoing;
    state.inbound = inbound;
}

/// `updateTransfers` (`MSE:267–298`): rebuild this spark's lists for its augment, then filter.
fn update_transfers(host: &mut dyn ServerHost, me: &Spark, state: &mut SparkState) {
    state.outgoing.clear();
    state.inbound.clear();
    match state.upgrade {
        Upgrade::Recessive => {
            let mut targets = Vec::new();
            for other in sparks_around(host, me.level, me.center(), state.network) {
                if other != me.entity
                    && state_of(host, other).is_some_and(|s| recessive_target(s.upgrade))
                {
                    targets.push(other);
                }
            }
            shuffle(host, me.level, &mut targets);
            state.outgoing = targets;
        }
        Upgrade::Dominant => {
            for other in sparks_around(host, me.level, me.center(), state.network) {
                if other != me.entity
                    && peer_of(host, other)
                        .is_some_and(|(_, peer)| dominant_source(peer.upgrade, peer.is_pool))
                {
                    state.inbound.push(other);
                }
            }
        }
        _ => {}
    }
    filter(host, me, state);
}

/// `Collections.shuffle` with the level's stream.
fn shuffle(host: &mut dyn ServerHost, level: LevelRef, list: &mut [EntityRef]) {
    let _ = level.with_random(host, |random| {
        for i in (1..list.len()).rev() {
            let j = random.next_int_bound(i as i32 + 1) as usize;
            list.swap(i, j);
        }
    });
}

/// `updateTransfers` on a spark other than the one being ticked, saved.
fn refresh(host: &mut dyn ServerHost, other: EntityRef) {
    let (Some(me), Some(mut state)) = (Spark::locate(&*host, other), state_of(host, other)) else {
        return;
    };
    let before = state.clone();
    update_transfers(host, &me, &mut state);
    if state != before {
        write_state(host, other, state);
    }
}

/// `notifyOthers`: every other spark of `network` around `me` rebuilds its lists.
fn notify_others(host: &mut dyn ServerHost, me: &Spark, network: i32) {
    for other in sparks_around(host, me.level, me.center(), network) {
        if other != me.entity {
            refresh(host, other);
        }
    }
}

/// `registerTransfer`: `own` becomes a target of the pool spark `pool_spark`.
fn register_transfer(host: &mut dyn ServerHost, pool_spark: EntityRef, own: EntityRef) {
    let (Some(me), Some(mut state)) = (
        Spark::locate(&*host, pool_spark),
        state_of(host, pool_spark),
    ) else {
        return;
    };
    let before = state.clone();
    if !state.outgoing.contains(&own) {
        state.outgoing.push(own);
    }
    filter(host, &me, &mut state);
    if state != before {
        write_state(host, pool_spark, state);
    }
}

/// Register `own` as an outbound target on every same-network pool spark in range (`SparkHelper`, the plate and the enchanter).
pub fn register_with_pool_sparks(host: &mut dyn ServerHost, level: LevelRef, own: EntityRef) {
    let Some(network) = state_of(host, own).map(|state| state.network) else {
        return;
    };
    let Some(center) = own.position(&*host).map(scan_center) else {
        return;
    };
    for other in sparks_around(host, level, center, network) {
        if other != own && peer_of(host, other).is_some_and(|(_, peer)| peer.is_pool) {
            register_transfer(host, other, own);
        }
    }
}

/// `setUpgrade`: set the augment, rebuild this spark's lists and tell the network.
pub fn set_upgrade(host: &mut dyn ServerHost, level: LevelRef, spark: EntityRef, upgrade: Upgrade) {
    let (Some(me), Some(mut state)) = (Spark::locate(&*host, spark), state_of(host, spark)) else {
        return;
    };
    let me = Spark { level, ..me };
    state.upgrade = upgrade;
    update_transfers(host, &me, &mut state);
    let network = state.network;
    write_state(host, spark, state);
    notify_others(host, &me, network);
}

/// `setNetwork`: on a change, tell the old network, recolour, rebuild and tell the new one.
pub fn set_network(host: &mut dyn ServerHost, spark: EntityRef, network: i32) {
    let (Some(me), Some(mut state)) = (Spark::locate(&*host, spark), state_of(host, spark)) else {
        return;
    };
    let network = network.clamp(0, 15);
    if state.network == network {
        return;
    }
    notify_others(host, &me, state.network);
    state.network = network;
    update_transfers(host, &me, &mut state);
    write_state(host, spark, state);
    notify_others(host, &me, network);
}

/// `removeAndDrop` (`MSE:404–410`): the spark and its augment drop, the spark goes and the network is told.
fn drop_and_kill(host: &mut dyn ServerHost, me: &Spark, state: &SparkState) {
    if let Some(item) = SPARK_ITEM.get() {
        drop_item(host, me, ItemStack::of(*item));
    }
    if let Some(augment) = augment_stack(state.upgrade) {
        drop_item(host, me, augment);
    }
    me.entity.discard(host);
    notify_others(host, me, state.network);
}

fn drop_item(host: &mut dyn ServerHost, me: &Spark, stack: ItemStack) {
    let [x, y, z] = me.pos;
    let _ = me.level.spawn_item(host, x, y, z, stack, 10);
}

/// One tick of one spark (`MSE:91–253`).
fn tick_spark(host: &mut dyn ServerHost, me: &Spark) {
    if !me.level.is_loaded(&*host, me.block) {
        return;
    }
    let Some(mut state) = state_of(host, me.entity) else {
        return;
    };
    let before = state.clone();
    if attachable_at(&*host, me.level, me.block).is_none() {
        drop_and_kill(host, me, &state);
        return;
    }
    if state.first_tick {
        state.first_tick = false;
        update_transfers(host, me, &mut state);
    }
    if state.upgrade == Upgrade::Dispersive {
        disperse(host, me, state.network);
    }
    let own = receiver_at(&*host, me.level, me.block);
    let full = own.is_none_or(|receiver| receiver.full);
    match state.upgrade {
        Upgrade::Dominant => {
            if !full {
                update_transfers(host, me, &mut state);
            }
        }
        _ => {
            if state.receiver_was_full && !full {
                notify_others(host, me, state.network);
            }
        }
    }
    state.receiver_was_full = full;
    send_outgoing(host, me, &mut state);
    receive_inbound(host, me, &mut state);
    if state != before {
        write_state(host, me.entity, state);
    }
}

/// One carried mana item a Dispersive spark could charge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Carried {
    slot: i32,
    mana: i32,
    max: i32,
    accepts: bool,
}

/// The `ItemPlace::PlayerSlot` numbers a Dispersive spark scans: the main inventory, then the armour (no off hand).
fn dispersive_slots() -> impl Iterator<Item = i32> {
    (0..36).chain(mana_item::ARMOR_SLOTS)
}

/// The scan box about `center`, as `(min, max)`.
fn scan_box(center: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (
        center.map(|c| c - SCAN_RANGE),
        center.map(|c| c + SCAN_RANGE),
    )
}

/// `MSE:115–183` for one player: the first item in `carried` that accepts a spark and has room, and the mana it gets.
fn dispersive_grant(spark_mana: i32, carried: &[Carried]) -> Option<(i32, i32)> {
    carried
        .iter()
        .filter(|item| item.accepts)
        .map(|item| {
            let grant = spark_mana.min(TRANSFER_RATE.min(item.max - item.mana));
            (item.slot, grant)
        })
        .find(|(_, grant)| *grant > 0)
}

/// `item` in `slot` as a Dispersive spark sees it.
fn carried_entry(slot: i32, item: &dyn ManaItem, data: &ManaData, count: i32) -> Carried {
    Carried {
        slot,
        mana: item.mana(data, count),
        max: item.max_mana(data, count),
        accepts: item.can_receive_from(data, Source::Spark),
    }
}

/// Read what `player` carries in the Dispersive scan order.
fn carried_by(host: &dyn Host, player: PlayerRef) -> Vec<(Carried, &'static dyn ManaItem, i32)> {
    let slots: Vec<i32> = dispersive_slots().collect();
    player
        .with_inventory(host, |inventory| {
            slots
                .iter()
                .filter_map(|&slot| {
                    let vanilla = if slot >= 100 { slot - 100 + 36 } else { slot };
                    let stack = inventory.get(u32::try_from(vanilla).ok()?)?;
                    let id = stack.item().id(host)?;
                    let item = mana_item::mana_item(id)?;
                    let data = mana_item::read_view(&stack);
                    let count = i32::try_from(stack.count()).ok()?;
                    let carried = carried_entry(slot, item, &data, count);
                    Some((carried, item, count))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `MSE:115–183`: give a random player in range up to [`TRANSFER_RATE`] mana from this spark's pool into a carried mana item.
fn disperse(host: &mut dyn ServerHost, me: &Spark, network: i32) {
    let Some(own) = receiver_at(&*host, me.level, me.block) else {
        return;
    };
    if own.mana <= 0 {
        return;
    }
    let (min, max) = scan_box(me.center());
    let mut found = Vec::new();
    let _ = me.level.visit_entities_in(&*host, min, max, &mut |entity| {
        found.push(entity);
        std::ops::ControlFlow::Continue(())
    });
    found.retain(|entity| {
        entity.is_alive(&*host) == Some(true)
            && host
                .living(*entity)
                .and_then(|living| living.player(&*host))
                .is_some_and(|player| player.is_spectator(&*host) == Some(false))
    });
    shuffle(host, me.level, &mut found);
    for entity in found {
        let Some(player) = host.living(entity).and_then(|living| living.player(&*host)) else {
            continue;
        };
        let carried = carried_by(&*host, player);
        let list: Vec<Carried> = carried.iter().map(|(carried, _, _)| *carried).collect();
        let Some((slot, grant)) = dispersive_grant(own.mana, &list) else {
            continue;
        };
        let Some(&(_, item, count)) = carried.iter().find(|(carried, _, _)| carried.slot == slot)
        else {
            continue;
        };
        let place = ItemPlace::PlayerSlot {
            player: player.uuid(),
            slot,
        };
        if mana_item::edit(&place, host, |data| item.add_mana(data, count, grant)) {
            move_mana(host, me.level, me.block, -grant);
            if let Some(eye) = entity.eye_position(&*host) {
                spark_render::mana_flow(host, me.level, me.center(), eye, network);
            }
        }
        return;
    }
}

/// The receiver at `block` takes `change` mana (negative drains).
fn move_mana(host: &mut dyn ServerHost, level: LevelRef, block: [i32; 3], change: i32) {
    if change == 0 {
        return;
    }
    if let Some((_, mut receiver)) = mana::block_at(&*host, level, block) {
        receiver.receive(change);
        state::merge_data(
            host,
            level,
            block,
            state::mana_field(receiver.current_mana()),
        );
    }
}

/// `MSE:200–247`: share this spark's mana among its outgoing targets.
fn send_outgoing(host: &mut dyn ServerHost, me: &Spark, state: &mut SparkState) {
    if state.outgoing.is_empty() {
        return;
    }
    let Some(own) = receiver_at(&*host, me.level, me.block) else {
        return;
    };
    let peers: Vec<Option<(Spark, Peer)>> = state
        .outgoing
        .iter()
        .map(|other| peer_of(host, *other))
        .collect();
    let space: Vec<Option<i32>> = peers
        .iter()
        .map(|peer| {
            peer.as_ref()
                .filter(|(_, peer)| {
                    !peer.incoming_done && peer.receiver.is_some_and(|receiver| !receiver.full)
                })
                .and_then(|(spark, _)| {
                    attachable_at(&*host, spark.level, spark.block)
                        .map(|a| a.available_space(&*host, spark.level, spark.block))
                })
        })
        .collect();
    let spends = split_outgoing(own.mana, &space);
    let mut spent = 0;
    for (peer, spend) in peers.iter().zip(&spends) {
        let Some((spark, _)) = peer else {
            continue;
        };
        if *spend > 0 {
            move_mana(host, spark.level, spark.block, *spend);
            spent += spend;
            spark_render::mana_flow(host, me.level, me.center(), spark.center(), state.network);
        }
    }
    move_mana(host, me.level, me.block, -spent);
    if space.iter().any(Option::is_none) {
        filter(host, me, state);
    }
}

/// `MSE:232–253`: take mana from this spark's inbound sources, the emptiest first.
fn receive_inbound(host: &mut dyn ServerHost, me: &Spark, state: &mut SparkState) {
    if state.inbound.is_empty() {
        return;
    }
    let Some(attachable) = attachable_at(&*host, me.level, me.block) else {
        return;
    };
    let room = attachable.available_space(&*host, me.level, me.block);
    let mut peers: Vec<(Spark, Peer)> = Vec::new();
    for other in state.inbound.clone() {
        if let Some(found) = peer_of(host, other) {
            peers.push(found);
        }
    }
    peers.sort_by_key(|(_, peer)| peer.receiver.map_or(0, |receiver| receiver.mana));
    let mana: Vec<Option<i32>> = peers
        .iter()
        .map(|(_, peer)| peer.receiver.map(|receiver| receiver.mana))
        .collect();
    let gains = split_inbound(room, &mana);
    let mut received = 0;
    for ((spark, _), gain) in peers.iter().zip(&gains) {
        if *gain > 0 {
            move_mana(host, spark.level, spark.block, -*gain);
            received += gain;
            spark_render::mana_flow(host, me.level, spark.center(), me.center(), state.network);
        }
    }
    move_mana(host, me.level, me.block, received);
    if peers.len() != state.inbound.len() {
        filter(host, me, state);
    }
}

/// `SparkItem.useOn` and the dispenser: attach a spark above `block` if that holds nothing yet; answers whether it did.
fn attach(host: &mut dyn ServerHost, level: LevelRef, block: [i32; 3], network: i32) -> bool {
    if !can_attach_at(&*host, level, block) {
        return false;
    }
    let entity = level.spawn_entity(
        host,
        KIND,
        spawn_pos(block),
        &EntitySpawn::new(SpawnBody::General),
    );
    let Some(entity) = entity else {
        return false;
    };
    write_state(host, entity, SparkState::new(network));
    true
}

fn can_attach_at(host: &dyn Host, level: LevelRef, block: [i32; 3]) -> bool {
    attachable_at(host, level, block)
        .is_some_and(|attachable| attachable.can_attach(host, level, block))
        && attached_spark(host, level, block).is_none()
}

/// The dye in `player`'s off hand, as a network and the stack to shrink.
fn off_hand_dye(host: &dyn Host, player: PlayerRef) -> Option<i32> {
    LivingRef::new(player.body(host)?.entity())
        .with_hand_item(host, Hand::Off, |view| {
            view.item().id(host).and_then(dye_network)
        })
        .flatten()
}

/// Shrink the held stack in `hand` by one.
fn shrink_hand(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand, stack: &ItemStack) {
    if let Some(body) = player.body(&*host) {
        let _ = LivingRef::new(body.entity()).set_hand_item(host, hand, stack.clone().shrink(1));
    }
}

/// `SparkItem.useOn` (`SparkItem:35–65`) and `SparkDisp`.
struct SparkItemPart;

#[mod_api::sunrise_part]
impl ItemPart for SparkItemPart {
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(host) => {
                let level = host.player(event.player)?.level(&*host)?;
                can_attach_at(&*host, level, event.pos).then_some(InteractionResult::Success)
            }
            HostSide::Server(host) => {
                let player = host.player(event.player)?;
                let level = player.level(&*host)?;
                if !can_attach_at(&*host, level, event.pos) {
                    return None;
                }
                let network = off_hand_dye(&*host, player);
                if !attach(host, level, event.pos, network.unwrap_or(0)) {
                    return None;
                }
                if player.is_creative(&*host) != Some(true) {
                    shrink_hand(host, player, event.hand, event.stack);
                }
                if network.is_some() {
                    consume_off_hand_dye(host, player);
                }
                Some(InteractionResult::Success)
            }
        }
    }

    fn dispense_item(
        &self,
        host: &mut dyn ServerHost,
        event: &mut DispenseItemEvent<'_>,
    ) -> Option<Dispensed> {
        let level = host.level(event.dimension)?;
        let normal = Direction::normal(event.facing);
        let target = [
            event.pos[0] + normal[0],
            event.pos[1] + normal[1],
            event.pos[2] + normal[2],
        ];
        if attach(host, level, target, 0) {
            Some((event.stack.clone().shrink(1), 1000))
        } else {
            Some((Some(event.stack.clone()), 1001))
        }
    }
}

fn consume_off_hand_dye(host: &mut dyn ServerHost, player: PlayerRef) {
    let Some(body) = player.body(&*host) else {
        return;
    };
    let dye = LivingRef::new(body.entity())
        .with_hand_item(&*host, Hand::Off, |view| view.project())
        .flatten();
    if let Some(dye) = dye {
        shrink_hand(host, player, Hand::Off, &dye);
    }
}

/// What a click on a spark with `stack` does, from the spark's data: shared by both sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    /// The wand: sneaking removes the augment, then the spark.
    WandRemove,
    /// The wand, not sneaking: the network indicator.
    WandIndicate,
    /// An augment on a plain spark.
    Augment(Upgrade),
    /// A dye of another colour.
    Dye(i32),
    /// Nothing for this item.
    Nothing,
}

/// `MSE:339–386`: classify a click by the item id, whether the clicker sneaks and the spark's data.
#[must_use]
pub fn classify(item_id: &str, sneaking: bool, state: &SparkState) -> Click {
    if wand::is_wand(item_id) {
        return if sneaking {
            Click::WandRemove
        } else {
            Click::WandIndicate
        };
    }
    if let Some(upgrade) = Upgrade::of_item(item_id) {
        return if state.upgrade == Upgrade::None {
            Click::Augment(upgrade)
        } else {
            Click::Nothing
        };
    }
    match dye_network(item_id) {
        Some(network) if network != state.network => Click::Dye(network),
        _ => Click::Nothing,
    }
}

/// `entity_interact`: a right-click on a spark with the wand, an augment or a dye (`MSE:339–386`).
pub fn entity_interact(
    host: HostSide<'_>,
    event: &mut EntityInteractEvent<'_>,
) -> Option<InteractionResult> {
    if event.kind != KIND {
        return None;
    }
    let stack = event.stack?;
    let id = u32::try_from(event.entity).ok()?;
    match host {
        HostSide::Client(host) => {
            let entity = host.entity(id)?;
            let item = stack.item().id(&*host)?.to_owned();
            let state = state_of(host, entity)?;
            let sneaking = host
                .local_player()
                .is_some_and(|player| player.is_secondary_use_active(&*host) == Some(true));
            (classify(&item, sneaking, &state) != Click::Nothing)
                .then_some(InteractionResult::Success)
        }
        HostSide::Server(host) => {
            let entity = host.entity(id)?;
            let item = stack.item().id(&*host)?.to_owned();
            let state = state_of(host, entity)?;
            let player = host.players().acting_player();
            let sneaking =
                player.is_none_or(|player| player.is_secondary_use_active(&*host) == Some(true));
            let me = Spark::locate(&*host, entity)?;
            match classify(&item, sneaking, &state) {
                Click::WandRemove => {
                    if state.upgrade == Upgrade::None {
                        drop_and_kill(host, &me, &state);
                    } else {
                        if let Some(augment) = augment_stack(state.upgrade) {
                            drop_item(host, &me, augment);
                        }
                        set_upgrade(host, me.level, entity, Upgrade::None);
                    }
                }
                Click::WandIndicate => {
                    for other in sparks_around(host, me.level, me.center(), state.network) {
                        if let Some(there) =
                            Spark::locate(&*host, other).filter(|_| other != entity)
                        {
                            spark_render::network_indicator(
                                host,
                                me.level,
                                me.center(),
                                there.center(),
                            );
                        }
                    }
                }
                Click::Augment(upgrade) => {
                    set_upgrade(host, me.level, entity, upgrade);
                    if let Some(player) = player {
                        shrink_hand(host, player, event.hand, stack);
                    }
                }
                Click::Dye(network) => {
                    set_network(host, entity, network);
                    if let Some(player) = player {
                        shrink_hand(host, player, event.hand, stack);
                    }
                }
                Click::Nothing => return None,
            }
            Some(InteractionResult::Success)
        }
    }
}

/// `/botania info`'s spark line for the spark attached above the block at `attachable`.
pub fn readout_line(
    host: &mut dyn ServerHost,
    level: LevelRef,
    attachable: [i32; 3],
) -> Option<String> {
    let spark = attached_spark(&*host, level, attachable)?;
    let state = state_of(host, spark)?;
    Some(format_readout(attachable, &state))
}

/// `/botania info` at the air block a spark stands in: the line for the spark above the attachable under `pos`.
pub fn readout_above(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
    let below = [pos[0], pos[1] - 1, pos[2]];
    attachable_at(&*host, level, below)?;
    readout_line(host, level, below)
}

/// The tick of the spark entity.
struct SparkPart;

#[mod_api::sunrise_part]
impl EntityPart for SparkPart {
    fn general_entity_tick(&self, event: &mut GeneralEntityTickEvent<'_>) {
        let subject = &mut event.subject;
        let Some((entity, pos)) = subject.with_view(|view| (view.handle(), view.position())) else {
            return;
        };
        let host = subject.host();
        let Some(level) = entity.level(&*host) else {
            return;
        };
        tick_spark(
            host,
            &Spark {
                entity,
                level,
                pos,
                block: attach_pos(pos),
            },
        );
    }
}

pub struct SparkModule;

impl BotaniaModule for SparkModule {
    fn entity_interact(
        &self,
        host: HostSide<'_>,
        event: &mut EntityInteractEvent<'_>,
    ) -> Option<InteractionResult> {
        entity_interact(host, event)
    }

    /// `BotaniaEntities.SPARK`: `sized(0.2, 0.5)`, fire immune, tracking range 4, update interval 10, pickable.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        if let Ok(ty) = r.declare_general_entity(
            "spark",
            GeneralEntityCategory::Misc,
            0.2,
            HEIGHT,
            None,
            GeneralSavePolicy::Save,
            true,
            true,
            true,
            None,
            4,
            10,
            1,
            &[],
        ) {
            let _ = TYPE.set(ty);
        }
        let descriptor = AttachmentDescriptor::new("botania:spark_state", SparkState::default)
            .serialize(AttachmentCodec::new(encode, decode))
            .sync(AttachmentSyncCodec::new(encode_sync, decode));
        if let Ok(state) = r.register_attachment_type(descriptor) {
            spark_render::bind_look(state.clone(), |s| SparkLook {
                network: s.network,
                upgrade: s.upgrade,
                invis: s.invis,
            });
            let _ = STATE.set(state);
        }
        r.entity_part(KIND, SparkPart);
        let spark = r.item_key(ITEM);
        let _ = SPARK_ITEM.set(spark);
        r.item_part(spark, SparkItemPart);
        let items = AUGMENTS.map(|(_, id)| r.item_key(id));
        let _ = AUGMENT_ITEMS.set(items);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::key;

    const FULL: Receiver = Receiver {
        mana: 1_000_000,
        full: true,
    };
    const EMPTY: Receiver = Receiver {
        mana: 0,
        full: false,
    };

    fn peer(upgrade: Upgrade, is_pool: bool, receiver: Option<Receiver>) -> Peer {
        Peer {
            network: 0,
            upgrade,
            is_pool,
            incoming_done: false,
            receiver,
        }
    }

    #[test]
    fn upgrade_ordinals_match_upstream() {
        let expected = [
            (0, Upgrade::None),
            (1, Upgrade::Dispersive),
            (2, Upgrade::Dominant),
            (3, Upgrade::Recessive),
            (4, Upgrade::Isolated),
        ];
        for (ordinal, upgrade) in expected {
            assert_eq!(upgrade.ordinal(), ordinal);
            assert_eq!(Upgrade::from_ordinal(ordinal), Some(upgrade));
        }
        assert_eq!(Upgrade::default(), Upgrade::None);
        assert_eq!(Upgrade::from_ordinal(-1), None);
        assert_eq!(Upgrade::from_ordinal(5), None);
    }

    #[test]
    fn each_augment_item_maps_to_its_type_and_back() {
        for upgrade in Upgrade::ALL {
            match upgrade.item_id() {
                Some(id) => assert_eq!(Upgrade::of_item(id), Some(upgrade)),
                None => assert_eq!(upgrade, Upgrade::None),
            }
        }
        assert_eq!(
            Upgrade::Dominant.item_id(),
            Some("botania:spark_upgrade_dominant")
        );
        assert_eq!(Upgrade::of_item("botania:spark"), None);
    }

    #[test]
    fn dyes_are_networks_in_vanilla_order() {
        assert_eq!(dye_network("minecraft:white_dye"), Some(0));
        assert_eq!(dye_network("minecraft:light_blue_dye"), Some(3));
        assert_eq!(dye_network("minecraft:red_dye"), Some(14));
        assert_eq!(dye_network("minecraft:black_dye"), Some(15));
        assert_eq!(dye_network("minecraft:bone_meal"), None);
        assert_eq!(dye_network("botania:white_dye"), None);
        for network in 0..16 {
            let id = format!("minecraft:{}_dye", network_name(network));
            assert_eq!(dye_network(&id), Some(network));
        }
        assert_eq!(network_name(16), "white");
        assert_eq!(network_name(-1), "white");
    }

    #[test]
    fn the_state_round_trips_through_its_keys_and_drops_the_transient_part() {
        let state = SparkState {
            network: 11,
            upgrade: Upgrade::Recessive,
            invis: true,
            first_tick: false,
            receiver_was_full: false,
            ..SparkState::default()
        };
        let loaded = SparkState::read(&state.fields());
        assert_eq!(loaded.network, 11);
        assert_eq!(loaded.upgrade, Upgrade::Recessive);
        assert!(loaded.invis);
        assert!(loaded.first_tick, "a loaded spark rebuilds its lists");
        assert!(loaded.receiver_was_full);
        assert!(loaded.outgoing.is_empty() && loaded.inbound.is_empty());
    }

    #[test]
    fn the_saved_keys_are_upstreams() {
        let nbt = SparkState {
            network: 3,
            upgrade: Upgrade::Isolated,
            invis: false,
            ..SparkState::default()
        }
        .fields();
        assert_eq!(nbt.get(&key("network")), Some(&Tag::Int(3)));
        assert_eq!(nbt.get(&key("upgrade")), Some(&Tag::Int(4)));
        assert_eq!(nbt.get(&key("invis")), Some(&Tag::Byte(0)));
        assert_eq!(nbt.len(), 3);
    }

    #[test]
    fn a_bad_save_reads_as_a_plain_white_spark() {
        let nbt = state::compound(vec![("network", Tag::Int(99)), ("upgrade", Tag::Int(-4))]);
        let loaded = SparkState::read(&nbt);
        assert_eq!(loaded.network, 15);
        assert_eq!(loaded.upgrade, Upgrade::None);
        assert!(!loaded.invis);
        assert_eq!(SparkState::read(&Compound::new()), SparkState::default());
        assert_eq!(SparkState::new(-3).network, 0);
        assert_eq!(SparkState::new(40).network, 15);
    }

    #[test]
    fn a_new_spark_starts_with_first_tick_and_a_full_receiver() {
        let state = SparkState::default();
        assert!(state.first_tick && state.receiver_was_full);
        assert_eq!(
            (state.network, state.upgrade, state.invis),
            (0, Upgrade::None, false)
        );
    }

    #[test]
    fn only_plain_and_dispersive_sparks_are_recessive_targets() {
        assert!(recessive_target(Upgrade::None));
        assert!(recessive_target(Upgrade::Dispersive));
        assert!(!recessive_target(Upgrade::Dominant));
        assert!(!recessive_target(Upgrade::Recessive));
        assert!(!recessive_target(Upgrade::Isolated));
    }

    #[test]
    fn only_a_plain_spark_on_a_pool_is_a_dominant_source() {
        assert!(dominant_source(Upgrade::None, true));
        assert!(!dominant_source(Upgrade::None, false));
        for upgrade in [
            Upgrade::Dispersive,
            Upgrade::Dominant,
            Upgrade::Recessive,
            Upgrade::Isolated,
        ] {
            assert!(!dominant_source(upgrade, true));
        }
    }

    #[test]
    fn a_plain_pool_spark_feeds_a_non_pool_block_but_not_another_pool() {
        let plate = peer(Upgrade::None, false, Some(EMPTY));
        let pool = peer(Upgrade::None, true, Some(EMPTY));
        assert!(keeps_outgoing(Upgrade::None, 0, Some(&plate)));
        assert!(!keeps_outgoing(Upgrade::None, 0, Some(&pool)));
    }

    #[test]
    fn a_plain_spark_feeds_a_dominant_pool_and_a_recessive_one_feeds_plain_pools() {
        let dominant = peer(Upgrade::Dominant, true, Some(EMPTY));
        assert!(keeps_outgoing(Upgrade::None, 0, Some(&dominant)));
        for theirs in [Upgrade::None, Upgrade::Dispersive] {
            let pool = peer(theirs, true, Some(EMPTY));
            assert!(keeps_outgoing(Upgrade::Recessive, 0, Some(&pool)));
        }
        for theirs in [Upgrade::Dominant, Upgrade::Recessive, Upgrade::Isolated] {
            let pool = peer(theirs, true, Some(EMPTY));
            assert!(
                !keeps_outgoing(Upgrade::Recessive, 0, Some(&pool)),
                "a recessive spark never pushes into a {theirs:?} pool spark"
            );
        }
    }

    #[test]
    fn an_isolated_spark_takes_part_only_through_a_non_pool_registration() {
        let plate = peer(Upgrade::Isolated, false, Some(EMPTY));
        let pool = peer(Upgrade::Isolated, true, Some(EMPTY));
        assert!(keeps_outgoing(Upgrade::None, 0, Some(&plate)));
        assert!(!keeps_outgoing(Upgrade::None, 0, Some(&pool)));
        assert!(!keeps_outgoing(Upgrade::Recessive, 0, Some(&pool)));
        assert!(!keeps_inbound(
            Upgrade::Dominant,
            0,
            Some(EMPTY),
            Some(&peer(Upgrade::Isolated, true, Some(FULL)))
        ));
    }

    #[test]
    fn outgoing_drops_a_full_gone_foreign_or_finished_target() {
        let base = peer(Upgrade::None, false, Some(EMPTY));
        assert!(keeps_outgoing(Upgrade::None, 0, Some(&base)));
        assert!(!keeps_outgoing(Upgrade::None, 0, None));
        assert!(!keeps_outgoing(
            Upgrade::None,
            0,
            Some(&Peer {
                receiver: Some(FULL),
                ..base
            })
        ));
        assert!(!keeps_outgoing(
            Upgrade::None,
            0,
            Some(&Peer {
                receiver: None,
                ..base
            })
        ));
        assert!(!keeps_outgoing(
            Upgrade::None,
            0,
            Some(&Peer {
                incoming_done: true,
                ..base
            })
        ));
        assert!(!keeps_outgoing(
            Upgrade::None,
            0,
            Some(&Peer {
                network: 14,
                ..base
            })
        ));
        assert!(!keeps_outgoing(Upgrade::None, 14, Some(&base)));
    }

    #[test]
    fn a_dominant_spark_pulls_from_plain_pool_sparks_with_mana() {
        let source = peer(Upgrade::None, true, Some(FULL));
        assert!(keeps_inbound(
            Upgrade::Dominant,
            0,
            Some(EMPTY),
            Some(&source)
        ));
        let augmented = peer(Upgrade::Recessive, true, Some(FULL));
        assert!(!keeps_inbound(
            Upgrade::Dominant,
            0,
            Some(EMPTY),
            Some(&augmented)
        ));
        assert!(!keeps_inbound(Upgrade::None, 0, Some(EMPTY), Some(&source)));
    }

    #[test]
    fn inbound_needs_mana_a_receiver_room_and_the_same_network() {
        let source = peer(Upgrade::None, true, Some(FULL));
        assert!(!keeps_inbound(
            Upgrade::Dominant,
            0,
            Some(FULL),
            Some(&source)
        ));
        assert!(!keeps_inbound(Upgrade::Dominant, 0, None, Some(&source)));
        assert!(!keeps_inbound(Upgrade::Dominant, 0, Some(EMPTY), None));
        assert!(!keeps_inbound(
            Upgrade::Dominant,
            0,
            Some(EMPTY),
            Some(&peer(Upgrade::None, true, Some(EMPTY)))
        ));
        assert!(!keeps_inbound(
            Upgrade::Dominant,
            5,
            Some(EMPTY),
            Some(&source)
        ));
    }

    #[test]
    fn a_non_pool_inbound_source_is_kept_by_any_spark() {
        let enchanter = peer(
            Upgrade::None,
            false,
            Some(Receiver {
                mana: 5,
                full: false,
            }),
        );
        assert!(keeps_inbound(
            Upgrade::None,
            0,
            Some(EMPTY),
            Some(&enchanter)
        ));
    }

    #[test]
    fn one_target_gets_at_most_a_thousand_a_tick() {
        assert_eq!(split_outgoing(1_000_000, &[Some(500_000)]), vec![1000]);
        assert_eq!(split_outgoing(300, &[Some(500_000)]), vec![300]);
        assert_eq!(split_outgoing(1_000_000, &[Some(40)]), vec![40]);
        assert_eq!(split_outgoing(0, &[Some(40)]), vec![0]);
    }

    #[test]
    fn several_targets_share_the_total_evenly_in_integer_steps() {
        assert_eq!(
            split_outgoing(1_000_000, &[Some(500_000), Some(500_000)]),
            vec![1000, 1000]
        );
        assert_eq!(split_outgoing(100, &[Some(100); 3]), vec![33, 33, 34]);
        assert_eq!(
            split_outgoing(1000, &[Some(10), Some(500_000), Some(500_000)]),
            vec![10, 495, 495]
        );
    }

    #[test]
    fn a_skipped_target_still_counts_in_the_split() {
        assert_eq!(
            split_outgoing(100, &[None, Some(100), Some(100)]),
            vec![0, 50, 50]
        );
        assert_eq!(split_outgoing(100, &[Some(100), None]), vec![50, 0]);
        assert_eq!(split_outgoing(100, &[]), Vec::<i32>::new());
    }

    #[test]
    fn the_total_never_exceeds_the_mana_held_or_the_rate() {
        let spends = split_outgoing(2500, &[Some(5000); 5]);
        assert!(spends.iter().sum::<i32>() <= 2500);
        let spends = split_outgoing(i32::MAX, &[Some(i32::MAX); 8]);
        assert!(spends.iter().sum::<i32>() <= 8 * TRANSFER_RATE);
        assert_eq!(split_outgoing(-5, &[Some(10)]), vec![0]);
    }

    #[test]
    fn inbound_takes_at_most_a_thousand_a_source_and_the_room() {
        assert_eq!(split_inbound(1_000_000, &[Some(50_000)]), vec![1000]);
        assert_eq!(split_inbound(400, &[Some(50_000)]), vec![400]);
        assert_eq!(split_inbound(1_000_000, &[Some(7)]), vec![7]);
        assert_eq!(split_inbound(0, &[Some(7)]), vec![0]);
    }

    #[test]
    fn inbound_sources_give_the_emptiest_first_so_the_rest_cover_the_gap() {
        assert_eq!(
            split_inbound(1500, &[Some(100), Some(50_000)]),
            vec![100, 1400]
        );
        assert_eq!(
            split_inbound(1000, &[Some(50_000), Some(50_000)]),
            vec![500, 500]
        );
        assert_eq!(split_inbound(1000, &[None, Some(50_000)]), vec![0, 1000]);
    }

    #[test]
    fn a_spark_stands_on_the_block_it_is_attached_to() {
        assert_eq!(attach_pos(spawn_pos([4, 64, -9])), [4, 64, -9]);
        assert_eq!(attach_pos([0.5, 65.25, 0.5]), [0, 64, 0]);
        assert_eq!(attach_pos([-0.5, 1.25, -0.5]), [-1, 0, -1]);
        assert_eq!(spawn_pos([0, 0, 0]), [0.5, 1.25, 0.5]);
    }

    #[test]
    fn the_scan_centre_is_half_a_spark_up() {
        assert_eq!(scan_center([1.0, 65.25, 2.0]), [1.0, 65.5, 2.0]);
    }

    #[test]
    fn the_readout_follows_the_fixed_format() {
        let state = SparkState {
            network: 14,
            upgrade: Upgrade::Dominant,
            invis: false,
            outgoing: Vec::new(),
            inbound: Vec::new(),
            ..SparkState::default()
        };
        assert_eq!(
            format_readout([3, 64, -7], &state),
            "Spark above [3, 64, -7]: network red, upgrade dominant, outgoing 0, inbound 0, invis false"
        );
        assert_eq!(
            format_readout([0, 0, 0], &SparkState::default()),
            "Spark above [0, 0, 0]: network white, upgrade none, outgoing 0, inbound 0, invis false"
        );
    }

    #[test]
    fn a_wand_sneak_click_removes_and_a_plain_click_shows_the_network() {
        let plain = SparkState::default();
        assert_eq!(classify(WAND, true, &plain), Click::WandRemove);
        assert_eq!(classify(WAND, false, &plain), Click::WandIndicate);
        let augmented = SparkState {
            upgrade: Upgrade::Dominant,
            ..plain
        };
        assert_eq!(classify(WAND, true, &augmented), Click::WandRemove);
    }

    #[test]
    fn an_augment_goes_on_a_plain_spark_only() {
        let plain = SparkState::default();
        assert_eq!(
            classify("botania:spark_upgrade_recessive", false, &plain),
            Click::Augment(Upgrade::Recessive)
        );
        let augmented = SparkState {
            upgrade: Upgrade::Isolated,
            ..plain
        };
        assert_eq!(
            classify("botania:spark_upgrade_recessive", false, &augmented),
            Click::Nothing
        );
    }

    #[test]
    fn a_dye_of_another_colour_recolours_and_the_same_colour_does_nothing() {
        let red = SparkState::new(14);
        assert_eq!(classify("minecraft:blue_dye", false, &red), Click::Dye(11));
        assert_eq!(classify("minecraft:red_dye", false, &red), Click::Nothing);
        assert_eq!(classify("minecraft:stick", false, &red), Click::Nothing);
        assert_eq!(classify("botania:spark", false, &red), Click::Nothing);
    }

    /// A block with a spark: its mana, capacity and whether it is a pool, for the scenario runs.
    struct Block {
        mana: i32,
        cap: i32,
        pool: bool,
        upgrade: Upgrade,
        network: i32,
    }

    impl Block {
        fn receiver(&self) -> Receiver {
            Receiver {
                mana: self.mana,
                full: self.mana >= self.cap,
            }
        }

        fn peer(&self) -> Peer {
            Peer {
                network: self.network,
                upgrade: self.upgrade,
                is_pool: self.pool,
                incoming_done: false,
                receiver: Some(self.receiver()),
            }
        }
    }

    fn pool(mana: i32, upgrade: Upgrade, network: i32) -> Block {
        Block {
            mana,
            cap: 1_000_000,
            pool: true,
            upgrade,
            network,
        }
    }

    fn plate(mana: i32, network: i32) -> Block {
        Block {
            mana,
            cap: 500_000,
            pool: false,
            upgrade: Upgrade::None,
            network,
        }
    }

    /// One tick of `from`'s outgoing push into `to`, as `send_outgoing` does it; answers what moved.
    fn push(from: &mut Block, to: &mut Block) -> i32 {
        if !keeps_outgoing(from.upgrade, from.network, Some(&to.peer())) {
            return 0;
        }
        let space = (to.cap - to.mana).max(0);
        let spent = split_outgoing(from.mana, &[Some(space)])[0];
        from.mana -= spent;
        to.mana += spent;
        spent
    }

    /// One tick of `to`'s inbound pull from `from`, as `receive_inbound` does it.
    fn pull(to: &mut Block, from: &mut Block) -> i32 {
        if !keeps_inbound(
            to.upgrade,
            to.network,
            Some(to.receiver()),
            Some(&from.peer()),
        ) {
            return 0;
        }
        let gained = split_inbound((to.cap - to.mana).max(0), &[Some(from.mana)])[0];
        from.mana -= gained;
        to.mana += gained;
        gained
    }

    #[test]
    fn scenario_a_a_pool_spark_fills_a_plate_at_a_thousand_a_tick() {
        let (mut source, mut target) = (pool(1_000_000, Upgrade::None, 0), plate(0, 0));
        for tick in 1..=500 {
            assert_eq!(push(&mut source, &mut target), 1000, "tick {tick}");
        }
        assert_eq!((target.mana, source.mana), (500_000, 500_000));
        assert_eq!(
            push(&mut source, &mut target),
            0,
            "a full plate takes no more"
        );
    }

    #[test]
    fn scenario_b_a_different_network_moves_nothing() {
        let (mut source, mut target) = (pool(1_000_000, Upgrade::None, 14), plate(0, 0));
        assert_eq!(push(&mut source, &mut target), 0);
        assert_eq!((source.mana, target.mana), (1_000_000, 0));
    }

    #[test]
    fn scenario_c_a_dominant_pool_spark_pulls_from_a_plain_one_until_full() {
        let (mut empty, mut full) = (
            pool(0, Upgrade::Dominant, 0),
            pool(1_000_000, Upgrade::None, 0),
        );
        assert_eq!(pull(&mut empty, &mut full), 1000);
        assert_eq!(
            push(&mut full, &mut empty),
            1000,
            "a plain spark also pushes into a dominant pool"
        );
        let mut nearly = pool(999_500, Upgrade::Dominant, 0);
        assert_eq!(pull(&mut nearly, &mut full), 500);
        assert_eq!(nearly.mana, 1_000_000);
        assert_eq!(pull(&mut nearly, &mut full), 0);
    }

    #[test]
    fn scenario_d_a_recessive_pool_spark_pushes_into_a_plate_but_not_another_recessive_pool() {
        let mut source = pool(1_000_000, Upgrade::Recessive, 0);
        let mut target = plate(0, 0);
        assert_eq!(push(&mut source, &mut target), 1000);
        let mut other = pool(0, Upgrade::Recessive, 0);
        assert_eq!(push(&mut source, &mut other), 0);
        let mut dominant = pool(0, Upgrade::Dominant, 0);
        assert_eq!(push(&mut source, &mut dominant), 0);
        let mut plain = pool(0, Upgrade::None, 0);
        assert_eq!(push(&mut source, &mut plain), 1000);
    }

    #[test]
    fn two_plain_pool_sparks_never_move_mana() {
        let (mut a, mut b) = (pool(1_000_000, Upgrade::None, 0), pool(0, Upgrade::None, 0));
        assert_eq!(push(&mut a, &mut b), 0);
        assert_eq!(pull(&mut b, &mut a), 0);
    }

    struct Stub {
        creative_blocks: bool,
        spark_ok: bool,
    }

    impl ManaItem for Stub {
        fn id(&self) -> &'static str {
            "botania:stub"
        }
        fn mana(&self, d: &ManaData, _: i32) -> i32 {
            d.mana
        }
        fn max_mana(&self, d: &ManaData, _: i32) -> i32 {
            d.max_mana.unwrap_or(1_000_000)
        }
        fn add_mana(&self, d: &mut ManaData, _: i32, n: i32) {
            d.mana += n;
        }
        fn can_receive_from_pool(&self, _: &ManaData) -> bool {
            true
        }
        fn can_receive_from(&self, d: &ManaData, source: Source<'_>) -> bool {
            source == Source::Spark && self.spark_ok && !(self.creative_blocks && d.creative)
        }
        fn can_export_to_pool(&self, _: &ManaData) -> bool {
            true
        }
        fn can_export_to_item(&self, _: &ManaData) -> bool {
            true
        }
        fn bar_visible(&self, _: &ManaData) -> bool {
            true
        }
    }

    fn held(slot: i32, mana: i32, max: i32) -> Carried {
        Carried {
            slot,
            mana,
            max,
            accepts: true,
        }
    }

    #[test]
    fn dispersive_scans_inventory_then_armour_and_never_the_off_hand() {
        let slots: Vec<i32> = dispersive_slots().collect();
        assert_eq!(slots.len(), 40);
        assert_eq!(slots[..36], (0..36).collect::<Vec<_>>()[..]);
        assert_eq!(slots[36..], [100, 101, 102, 103]);
        assert!(!slots.contains(&mana_item::OFFHAND_SLOT));
    }

    #[test]
    fn dispersive_charges_the_first_item_in_scan_order() {
        let carried = [
            held(3, 0, 100_000),
            held(7, 0, 100_000),
            held(102, 0, 100_000),
        ];
        assert_eq!(dispersive_grant(500_000, &carried), Some((3, 1000)));
        let armour_only = [held(100, 0, 100_000), held(103, 0, 100_000)];
        assert_eq!(dispersive_grant(500_000, &armour_only), Some((100, 1000)));
    }

    #[test]
    fn dispersive_skips_full_and_unchargeable_items() {
        let mirror = Carried {
            accepts: false,
            ..held(0, 0, 1_000_000)
        };
        let carried = [mirror, held(1, 100_000, 100_000), held(2, 99_000, 100_000)];
        assert_eq!(dispersive_grant(500_000, &carried), Some((2, 1000)));
        assert_eq!(dispersive_grant(500_000, &carried[..2]), None);
        assert_eq!(dispersive_grant(500_000, &[]), None);
    }

    #[test]
    fn dispersive_grant_is_capped_by_rate_space_and_spark_mana() {
        assert_eq!(
            dispersive_grant(500_000, &[held(0, 0, 1_000_000)]),
            Some((0, 1000))
        );
        assert_eq!(
            dispersive_grant(500_000, &[held(0, 99_700, 100_000)]),
            Some((0, 300))
        );
        assert_eq!(
            dispersive_grant(250, &[held(0, 0, 100_000)]),
            Some((0, 250))
        );
        assert_eq!(dispersive_grant(0, &[held(0, 0, 100_000)]), None);
        assert!(
            (0..5)
                .filter_map(|i| dispersive_grant(i * 10_000, &[held(0, 0, 1_000_000)]))
                .all(|(_, grant)| grant <= TRANSFER_RATE)
        );
    }

    #[test]
    fn dispersive_reads_creative_tablet_and_mirror_as_unchargeable() {
        let tablet = Stub {
            creative_blocks: true,
            spark_ok: true,
        };
        let mirror = Stub {
            creative_blocks: false,
            spark_ok: false,
        };
        let creative = ManaData {
            creative: true,
            mana: 5,
            ..ManaData::default()
        };
        let plain = ManaData::default();
        assert!(!carried_entry(0, &tablet, &creative, 1).accepts);
        assert!(carried_entry(0, &tablet, &plain, 1).accepts);
        assert!(!carried_entry(0, &mirror, &plain, 1).accepts);
        let band = carried_entry(5, &tablet, &creative, 1);
        assert_eq!((band.slot, band.mana, band.max), (5, 5, 1_000_000));
    }

    #[test]
    fn dispersive_scan_box_reaches_twelve_blocks_each_way() {
        let (min, max) = scan_box(scan_center([10.0, 64.0, -4.0]));
        assert_eq!(min, [-2.0, 64.25 - 12.0, -16.0]);
        assert_eq!(max, [22.0, 64.25 + 12.0, 8.0]);
    }
}
