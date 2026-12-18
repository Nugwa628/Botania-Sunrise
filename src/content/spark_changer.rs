//! The Spark Tinkerer (`botania:spark_changer`; s6.md §2; lane s6-spark-changer).
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};

use mod_api::{
    AnalogOutputEvent, BlockClick, BlockEntityOnLoadEvent, BlockEntityPart, BlockEntityRef,
    BlockEntityScope, BlockEntitySideScope, BlockEntitySubmitEvent, BlockEntityTickEvent,
    BlockEntityUpdateTagEvent, BlockKey, BlockPart, BlockState, BlockStates, BlockUpdateFlags,
    CanPlaceItemEvent, ClientHost, Compound, ContentsChangedEvent, DimensionKey,
    HasAnalogOutputEvent, Host, HostBlockStates, HostSide, HostTransaction, ITEMS,
    InteractionResult, ItemDisplayContext, ItemKey, ItemStack, LevelHost, LevelRandomHost,
    LevelRef, LevelWriteHost, ModContainer, NeighborChangedEvent, Registrar, RegistrationContext,
    ServerHost, Tag, UseItemOnEvent, UseWithoutItemEvent,
};

use crate::content::apothecary::Slots;
use crate::content::spark::{self, Upgrade};
use crate::module::BotaniaModule;
use crate::state::{compound, key};

/// `BotaniaBlocks.sparkChanger`, the block, its item and its block entity type.
pub const ID: &str = "botania:spark_changer";
const NAME: &str = "Spark Tinkerer";
const POWERED: &str = "powered";
/// The update tag's field naming the held augment: a client's block entity has no item slots.
const KEY_AUGMENT: &str = "augment";
/// `SparkTinkererBlockEntity$1.getMaxStackSize`.
const SLOT_LIMIT: u32 = 1;
/// `Block.UPDATE_INVISIBLE`, the only flag upstream writes `powered` with.
const UPDATE_INVISIBLE: BlockUpdateFlags = BlockUpdateFlags::from_bits_retain(4);

/// The augment items, in `Upgrade` order from `Dispersive`.
pub const AUGMENTS: [(&str, Upgrade); 4] = [
    ("botania:spark_upgrade_dispersive", Upgrade::Dispersive),
    ("botania:spark_upgrade_dominant", Upgrade::Dominant),
    ("botania:spark_upgrade_recessive", Upgrade::Recessive),
    ("botania:spark_upgrade_isolated", Upgrade::Isolated),
];

static AUGMENT_KEYS: OnceLock<[ItemKey; 4]> = OnceLock::new();
static BLOCK: OnceLock<BlockKey> = OnceLock::new();

/// The augment type of an item id (`SparkAugmentItem.type`); `None` for any other item.
#[must_use]
pub fn augment_of(id: &str) -> Option<Upgrade> {
    AUGMENTS
        .iter()
        .find(|(augment, _)| *augment == id)
        .map(|&(_, upgrade)| upgrade)
}

/// The augment item of a type (`SparkAugmentItem.getByType`); `None` for `Upgrade::None`.
#[must_use]
pub fn augment_id(upgrade: Upgrade) -> Option<&'static str> {
    AUGMENTS
        .iter()
        .find(|(_, augment)| *augment == upgrade)
        .map(|&(id, _)| id)
}

/// What the slot offers a swap, given its item's augment type: `None` (no swap) for a non-augment.
#[must_use]
pub fn slot_upgrade(held: Option<Option<Upgrade>>) -> Option<Upgrade> {
    held.unwrap_or(Some(Upgrade::None))
}

/// `canPlaceItemThroughFace`: an augment, into the empty slot only.
#[must_use]
pub const fn may_insert(augment: bool, filled: bool) -> bool {
    augment && !filled
}

/// `getAnalogOutputSignal`: the held augment's ordinal + 1, else 0.
#[must_use]
pub fn comparator(held: Option<&str>) -> i32 {
    held.and_then(augment_of)
        .map_or(0, |upgrade| upgrade.ordinal() + 1)
}

/// A change of the `powered` property that `neighborChanged` makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Rising,
    Falling,
}

/// `neighborChanged`: only a rising edge swaps.
#[must_use]
pub const fn edge(signal: bool, powered: bool) -> Option<Edge> {
    match (signal, powered) {
        (true, false) => Some(Edge::Rising),
        (false, true) => Some(Edge::Falling),
        _ => None,
    }
}

/// `doSwap`: one random spark whose upgrade differs from `held`, rolling only when there is one.
#[must_use]
pub fn pick_swap<T>(
    held: Upgrade,
    sparks: impl IntoIterator<Item = (T, Upgrade)>,
    roll: impl FnOnce(i32) -> Option<i32>,
) -> Option<(T, Upgrade)> {
    let mut candidates: Vec<(T, Upgrade)> = sparks
        .into_iter()
        .filter(|(_, upgrade)| *upgrade != held)
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let index = usize::try_from(roll(i32::try_from(candidates.len()).ok()?)?).ok()?;
    (index < candidates.len()).then(|| candidates.swap_remove(index))
}

/// `Direction.Plane.HORIZONTAL` from `pos`: north, east, south, west.
#[must_use]
pub fn horizontal_neighbours(pos: [i32; 3]) -> [[i32; 3]; 4] {
    let [x, y, z] = pos;
    [[x, y, z - 1], [x + 1, y, z], [x, y, z + 1], [x - 1, y, z]]
}

/// What a click on the block does (`SparkTinkererBlock.use`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    /// Give the held augment back, whatever the player holds.
    Take,
    /// One augment from the hand into the empty slot, creative players included.
    Insert,
    Pass,
}

#[must_use]
pub const fn click(filled: bool, holding_augment: bool) -> Click {
    if filled {
        Click::Take
    } else if holding_augment {
        Click::Insert
    } else {
        Click::Pass
    }
}

/// The one slot, reachable by automation through every face (`ExposedSimpleInventoryBlockEntity`).
#[must_use]
pub fn container() -> ModContainer {
    ModContainer {
        slots: 1,
        faces: std::array::from_fn(|_| vec![0]),
        inputs: vec![0],
        outputs: vec![0],
        ..ModContainer::default()
    }
}

/// The saved item in the slot, from the block entity's `Items`.
fn saved_item(nbt: &Compound) -> Option<Compound> {
    Slots::read(nbt).0[0].clone()
}

fn item_id(item: &Compound) -> Option<String> {
    match item.get(&key("id")) {
        Some(Tag::String(id)) => Some(id.to_string_lossy()),
        _ => None,
    }
}

/// The held item's id in a server block entity's saved data.
#[must_use]
pub fn saved_id(nbt: &Compound) -> Option<String> {
    item_id(&saved_item(nbt)?)
}

/// The update tag: always carries the field, so an emptied slot clears the client's copy.
#[must_use]
pub fn update_tag(held: Option<Upgrade>) -> Compound {
    let id = held.and_then(augment_id).unwrap_or_default();
    compound(vec![(KEY_AUGMENT, Tag::String(id.into()))])
}

/// The augment a client's block entity was told of.
#[must_use]
pub fn client_augment(nbt: &Compound) -> Option<Upgrade> {
    match nbt.get(&key(KEY_AUGMENT)) {
        Some(Tag::String(id)) => augment_of(&id.to_string_lossy()),
        _ => None,
    }
}

/// s6.md §9.1 item 6.
#[must_use]
pub fn readout_line(pos: [i32; 3], held: Option<&str>, powered: bool) -> String {
    format!(
        "{NAME} at {pos:?}: augment {}, powered {powered}, comparator {}",
        held.unwrap_or("none"),
        comparator(held)
    )
}

/// Rising edges not yet swapped: `neighbor_changed` has no Host to reach spark entities with.
#[derive(Default)]
struct Pending(HashMap<(DimensionKey, [i32; 3]), u32>);

impl Pending {
    fn add(&mut self, at: (DimensionKey, [i32; 3])) {
        *self.0.entry(at).or_default() += 1;
    }

    fn take(&mut self, at: (DimensionKey, [i32; 3])) -> u32 {
        self.0.remove(&at).unwrap_or(0)
    }
}

static PENDING: LazyLock<Mutex<Pending>> = LazyLock::new(Mutex::default);

fn with_pending<R>(f: impl FnOnce(&mut Pending) -> R) -> R {
    f(&mut PENDING.lock().unwrap_or_else(PoisonError::into_inner))
}

fn augment_key(upgrade: Upgrade) -> Option<ItemKey> {
    let keys = AUGMENT_KEYS.get()?;
    let index = AUGMENTS.iter().position(|(_, held)| *held == upgrade)?;
    Some(keys[index])
}

fn augment_of_key(item: ItemKey) -> Option<Upgrade> {
    let index = AUGMENT_KEYS.get()?.iter().position(|key| *key == item)?;
    Some(AUGMENTS[index].1)
}

fn augment_stack(upgrade: Upgrade) -> Option<ItemStack> {
    ItemStack::new(augment_key(upgrade)?, 1)
}

fn is_powered(states: &BlockStates<'_>, state: BlockState) -> bool {
    state.property(states, POWERED) == Ok(Some("true"))
}

/// One `doSwap`: the spark takes the slot's augment and the slot takes the spark's.
fn swap(
    subject: &mut BlockEntityScope<'_>,
    level: LevelRef,
    pos: [i32; 3],
    handle: BlockEntityRef,
) {
    let held = subject.with_view(|view| {
        slot_upgrade(
            view.item_slot(0)
                .map(|stack| stack.item().and_then(augment_of_key)),
        )
    });
    // Upstream's cast throws on a non-augment; leave such an item where it is.
    let Some(Some(held)) = held else {
        return;
    };
    let host = subject.host();
    let mut sparks = Vec::new();
    for at in horizontal_neighbours(pos) {
        if spark::attachable_at(&*host, level, at).is_none() {
            continue;
        }
        let Some(entity) = spark::attached_spark(&*host, level, at) else {
            continue;
        };
        if let Some(upgrade) = spark::upgrade_of(host, entity) {
            sparks.push((entity, upgrade));
        }
    }
    let picked = pick_swap(held, sparks, |bound| {
        level.with_random(host, |random| random.next_int_bound(bound))
    });
    let Some((entity, taken)) = picked else {
        return;
    };
    let written = subject.with_view(|mut view| view.set_item_slot(0, augment_stack(taken)));
    if !matches!(written, Some(Ok(true))) {
        return;
    }
    let host = subject.host();
    spark::set_upgrade(host, level, entity, held);
    let _ = handle.set_changed(host);
}

fn set_slot(host: &mut dyn ServerHost, handle: BlockEntityRef, stack: Option<ItemStack>) -> bool {
    let written = host.transaction(|host, tx| handle.set_item_slot(host, tx, 0, stack));
    if !matches!(written, Ok(true)) {
        return false;
    }
    let _ = handle.set_changed(host);
    true
}

/// Whether the slot holds anything: the server's saved item, or what a client was told.
fn filled(host: &HostSide<'_>, level: LevelRef, pos: [i32; 3]) -> Option<bool> {
    match host {
        HostSide::Server(host) => {
            let nbt = host.block_entity(level, pos)?.data(&**host)?;
            Some(saved_item(&nbt).is_some())
        }
        HostSide::Client(host) => {
            let nbt = host.block_entity(level, pos)?.data(&**host)?;
            Some(client_augment(&nbt).is_some())
        }
    }
}

fn interact(host: HostSide<'_>, event: &BlockClick<'_>) -> InteractionResult {
    let read = |host: &dyn Host| {
        let player = host.player(event.player)?;
        let level = player.level(host)?;
        let holding = event
            .stack
            .and_then(|stack| stack.item().id(host))
            .is_some_and(|id| augment_of(id).is_some());
        Some((player, level, holding))
    };
    let found = match &host {
        HostSide::Server(host) => read(&**host),
        HostSide::Client(host) => read(&**host),
    };
    let Some((player, level, holding)) = found else {
        return InteractionResult::Pass;
    };
    let Some(filled) = filled(&host, level, event.pos) else {
        return InteractionResult::Pass;
    };
    let action = click(filled, holding);
    if action == Click::Pass {
        return InteractionResult::Pass;
    }
    let HostSide::Server(host) = host else {
        return InteractionResult::Success;
    };
    let Some(handle) = host.block_entity(level, event.pos) else {
        return InteractionResult::Pass;
    };
    if action == Click::Take {
        let stack = handle
            .data(&*host)
            .and_then(|nbt| saved_item(&nbt))
            .and_then(|item| ItemStack::from_nbt(&*host, &item));
        // A refused give leaves the augment in the slot.
        if let Some(stack) = stack
            && player.give_stack(host, stack).is_ok()
        {
            set_slot(host, handle, None);
        }
    } else if let Some(held) = event.stack {
        let mut one = held.clone();
        if one.set_count(1).is_ok()
            && set_slot(host, handle, Some(one))
            && let Some(living) = player.body(&*host).and_then(|b| host.living(b.entity()))
        {
            let _ = living.set_hand_item(host, event.hand, held.clone().shrink(1));
        }
    }
    InteractionResult::Success
}

/// The block entity: the slot's rules, the queued swaps, the client copy and the renderer.
struct TinkererPart;

#[mod_api::sunrise_part]
impl BlockPart for TinkererPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for TinkererPart {
    /// The engine keeps no per-slot limit in the declaration, so it is set on the entity.
    fn block_entity_on_load(&self, event: &mut BlockEntityOnLoadEvent<'_>) {
        let BlockEntitySideScope::Server(scope) = &mut event.subject else {
            return;
        };
        let Some((level, pos)) = scope.with_view(|view| (view.level(), view.position())) else {
            return;
        };
        with_pending(|pending| pending.take((level.dimension(), pos)));
        let host = scope.host();
        if let Some(items) = level.capability(host, &ITEMS, pos, None) {
            let _ = host.transaction(|host, tx| items.set_max_stack_size(host, tx, SLOT_LIMIT));
        }
    }

    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, handle)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), view.handle()))
        else {
            return;
        };
        for _ in 0..with_pending(|pending| pending.take((level.dimension(), pos))) {
            swap(&mut event.subject, level, pos, handle);
        }
    }

    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        Some(may_insert(
            augment_of_key(event.stack.item()).is_some(),
            event.entity.items.first().is_some_and(Option::is_some),
        ))
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let held = event
            .entity
            .item_slot(0)
            .and_then(|stack| stack.item())
            .and_then(augment_of_key);
        Some(update_tag(held))
    }

    /// `SparkTinkererBlockEntityRenderer`: the augment lies flat on top.
    fn block_entity_submit(&self, _: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let Some(stack) = client_augment(event.entity.nbt()).and_then(augment_stack) else {
            return;
        };
        let draw = &mut *event.draw;
        draw.push();
        draw.rotate_about([1.0, 0.0, 0.0], 90.0, [0.0; 3]);
        draw.translate([1.0, -0.125, -0.25]);
        draw.rotate_about([0.0, 1.0, 0.0], 180.0, [0.0; 3]);
        draw.translate([0.5, 0.5, 0.0]);
        let _ = draw.item(&stack, ItemDisplayContext::Ground, None, 0);
        draw.pop();
    }
}

/// The block's clicks, redstone and comparator.
struct TinkererBlockPart;

#[mod_api::sunrise_part]
impl BlockPart for TinkererBlockPart {
    fn neighbor_changed(&self, level: &mut dyn LevelWriteHost, event: &mut NeighborChangedEvent) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let signal = level.best_neighbor_signal(pos).is_some_and(|s| s > 0);
        let powered = is_powered(&level.block_states(), event.state);
        let Some(edge) = edge(signal, powered) else {
            return;
        };
        if edge == Edge::Rising
            && let Some(dimension) = level.dimension()
        {
            with_pending(|pending| pending.add((dimension, pos)));
        }
        let value = if signal { "true" } else { "false" };
        level.set_block_property(pos, POWERED, value, UPDATE_INVISIBLE);
    }

    /// Hoppers, clicks and swaps all notify here, so clients get the new augment.
    fn contents_changed(&self, host: &mut dyn ServerHost, event: &mut ContentsChangedEvent) {
        if event.observer.is_some() {
            return;
        }
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        if let Some(handle) = host.block_entity(event.level, pos) {
            let _ = handle.sync(host);
        }
    }

    fn has_analog_output(&self, _: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {
        event.output = true;
    }

    fn analog_output(&self, level: &mut dyn LevelRandomHost, event: &mut AnalogOutputEvent) {
        let pos = event.pos;
        let held = level
            .block_entity([pos.x, pos.y, pos.z])
            .and_then(|entity| level.block_entity_data(entity))
            .and_then(|nbt| saved_id(&nbt));
        event.output = comparator(held.as_deref());
    }

    fn use_item_on(
        &self,
        host: HostSide,
        event: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        // An empty hand goes on to `use_without_item`.
        event.click.stack?;
        Some(interact(host, event.click))
    }

    fn use_without_item(
        &self,
        host: HostSide,
        event: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        Some(interact(host, event.click))
    }
}

pub struct SparkChangerModule;

impl BotaniaModule for SparkChangerModule {
    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        if level.block(host, pos)? != *BLOCK.get()? {
            return None;
        }
        let nbt = host.block_entity(level, pos)?.data(host)?;
        let powered = is_powered(&host.block_states(), level.block_state(host, pos)?);
        Some(readout_line(pos, saved_id(&nbt).as_deref(), powered))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = AUGMENT_KEYS.set(AUGMENTS.map(|(id, _)| r.item_key(id)));
        let ty = r.block_entity_type(ID).blocks(&[ID]).build();
        let _ = r.block_entity_part(&ty, TinkererPart);
        let block = r.block_key(ID);
        let _ = BLOCK.set(block);
        r.block_container(&block, container());
        r.block_part(block, TinkererBlockPart);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOMINANT: &str = "botania:spark_upgrade_dominant";

    fn saved(id: &str) -> Compound {
        let mut slots = Slots::default();
        slots.0[0] = Some(compound(vec![
            ("id", Tag::String(id.into())),
            ("count", Tag::Int(1)),
        ]));
        compound(vec![("Items", slots.tag())])
    }

    #[test]
    fn the_four_augment_items_map_both_ways() {
        assert_eq!(
            AUGMENTS.map(|(_, upgrade)| upgrade).as_slice(),
            &Upgrade::ALL[1..]
        );
        for (id, upgrade) in AUGMENTS {
            assert_eq!(augment_of(id), Some(upgrade));
            assert_eq!(augment_id(upgrade), Some(id));
        }
        assert_eq!(augment_of("botania:spark"), None);
        assert_eq!(augment_of("minecraft:stone"), None);
        assert_eq!(augment_id(Upgrade::None), None);
    }

    #[test]
    fn the_slot_is_one_augment_reachable_from_every_face() {
        let container = container();
        assert_eq!(container.slots, 1);
        assert_eq!(SLOT_LIMIT, 1);
        assert!(container.faces.iter().all(|face| face == &[0]));
        assert_eq!(container.inputs, [0]);
        assert_eq!(container.outputs, [0]);
        assert_eq!(container.menu, None);
    }

    #[test]
    fn a_click_takes_a_filled_slot_whatever_is_held_else_inserts_an_augment() {
        assert_eq!(click(true, false), Click::Take);
        assert_eq!(click(true, true), Click::Take);
        assert_eq!(click(false, true), Click::Insert);
        assert_eq!(click(false, false), Click::Pass);
    }

    #[test]
    fn only_a_rising_signal_swaps() {
        assert_eq!(edge(true, false), Some(Edge::Rising));
        assert_eq!(edge(false, true), Some(Edge::Falling));
        assert_eq!(edge(true, true), None);
        assert_eq!(edge(false, false), None);
    }

    #[test]
    fn automation_inserts_one_augment_into_the_empty_slot_only() {
        assert!(may_insert(true, false));
        assert!(!may_insert(true, true));
        assert!(!may_insert(false, false));
    }

    #[test]
    fn a_swap_skips_sparks_that_already_match_the_slot() {
        let sparks = [
            ('n', Upgrade::Dominant),
            ('e', Upgrade::None),
            ('s', Upgrade::Dominant),
            ('w', Upgrade::Isolated),
        ];
        let roll = |expected: i32, index: i32| {
            move |bound: i32| {
                assert_eq!(bound, expected);
                Some(index)
            }
        };
        assert_eq!(
            pick_swap(Upgrade::Dominant, sparks, roll(2, 0)),
            Some(('e', Upgrade::None))
        );
        assert_eq!(
            pick_swap(Upgrade::Dominant, sparks, roll(2, 1)),
            Some(('w', Upgrade::Isolated))
        );
    }

    #[test]
    fn an_empty_slot_takes_an_augment_off_a_spark() {
        let sparks = [('n', Upgrade::None), ('e', Upgrade::Recessive)];
        assert_eq!(
            pick_swap(Upgrade::None, sparks, |_| Some(0)),
            Some(('e', Upgrade::Recessive))
        );
    }

    #[test]
    fn no_candidate_means_no_random_draw() {
        let matching = [('n', Upgrade::None), ('e', Upgrade::None)];
        assert_eq!(pick_swap(Upgrade::None, matching, |_| unreachable!()), None);
        assert_eq!(
            pick_swap::<char>(Upgrade::Dominant, [], |_| unreachable!()),
            None
        );
        let one = [('n', Upgrade::None)];
        assert_eq!(pick_swap(Upgrade::Dominant, one, |_| None), None);
    }

    #[test]
    fn a_foreign_item_is_neither_swapped_nor_counted() {
        assert_eq!(slot_upgrade(None), Some(Upgrade::None));
        assert_eq!(
            slot_upgrade(Some(augment_of(DOMINANT))),
            Some(Upgrade::Dominant)
        );
        assert_eq!(slot_upgrade(Some(augment_of("minecraft:stone"))), None);
        assert_eq!(comparator(Some("minecraft:stone")), 0);
    }

    #[test]
    fn the_comparator_reads_the_ordinal_plus_one() {
        assert_eq!(comparator(None), 0);
        let read: Vec<i32> = AUGMENTS
            .iter()
            .map(|(id, _)| comparator(Some(id)))
            .collect();
        assert_eq!(read, [2, 3, 4, 5]);
    }

    #[test]
    fn horizontal_neighbours_follow_the_plane_order() {
        assert_eq!(
            horizontal_neighbours([1, 64, -3]),
            [[1, 64, -4], [2, 64, -3], [1, 64, -2], [0, 64, -3]]
        );
    }

    #[test]
    fn the_slot_is_read_from_saved_items() {
        assert_eq!(saved_id(&saved(DOMINANT)).as_deref(), Some(DOMINANT));
        assert_eq!(saved_id(&Compound::new()), None);
        assert_eq!(
            saved_id(&compound(vec![("Items", Slots::default().tag())])),
            None
        );
    }

    #[test]
    fn the_client_tag_round_trips_and_clears() {
        for (_, upgrade) in AUGMENTS {
            assert_eq!(client_augment(&update_tag(Some(upgrade))), Some(upgrade));
        }
        let empty = update_tag(None);
        assert_eq!(empty.len(), 1);
        assert_eq!(client_augment(&empty), None);
        assert_eq!(client_augment(&Compound::new()), None);
    }

    #[test]
    fn rising_edges_are_kept_per_dimension_and_position_until_taken() {
        let mut pending = Pending::default();
        let here = (DimensionKey::OVERWORLD, [0, 64, 0]);
        let there = (DimensionKey::NETHER, [0, 64, 0]);
        pending.add(here);
        pending.add(here);
        pending.add(there);
        assert_eq!(pending.take(here), 2);
        assert_eq!(pending.take(here), 0);
        assert_eq!(pending.take(there), 1);
    }

    #[test]
    fn the_readout_has_the_harness_format() {
        assert_eq!(
            readout_line([1, 64, -3], Some(DOMINANT), false),
            "Spark Tinkerer at [1, 64, -3]: augment botania:spark_upgrade_dominant, powered false, comparator 3"
        );
        assert_eq!(
            readout_line([0, 64, 0], None, true),
            "Spark Tinkerer at [0, 64, 0]: augment none, powered true, comparator 0"
        );
    }
}
