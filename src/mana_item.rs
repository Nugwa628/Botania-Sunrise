//! The mana item contract, `botania:mana_item` component codec and inventory handler (docs/slices/s7.md §1; owned by lane s7-mana-item after the seam).
use mod_api::{
    BlockPos, Component, ComponentType, ComponentTypesEvent, Compound, GlobalPos, Host,
    HostTransaction, Identifier, ItemPlace, ItemStack, ItemStackView, LivingRef, PlayerRef,
    RegistrationContext, ServerHost, Tag,
};

use crate::content::flowers::generating::rosa_arcana::read_enchantments;
use crate::module::BotaniaModule;
use crate::state::{key, whole_number};

/// The `botania:mana_item` stack data component id.
pub const COMPONENT: &str = "botania:mana_item";

/// `ItemPlace::PlayerSlot` slot number for the offhand.
pub const OFFHAND_SLOT: i32 = -106;

/// `ItemPlace::PlayerSlot` slot numbers for armour (feet to head).
pub const ARMOR_SLOTS: [i32; 4] = [100, 101, 102, 103];

/// `inventory.items` size: the slots the handler scans before the offhand.
const INVENTORY_SLOTS: i32 = 36;

const KEY_MANA: &str = "mana";
const KEY_CREATIVE: &str = "creative";
const KEY_ONE_USE: &str = "oneUse";
const KEY_MAX_MANA: &str = "maxMana";
const KEY_BACKLOG: &str = "manaBacklog";
const KEY_POS: &str = "pos";
const KEY_DIMENSION: &str = "dimension";

/// Saved data in `botania:mana_item`, matching upstream 1.20.1 NBT keys.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManaData {
    pub mana: i32,
    pub creative: bool,
    pub one_use: bool,
    pub max_mana: Option<i32>,
    pub backlog: i32,
    pub pos: Option<GlobalPos>,
}

impl ManaData {
    #[must_use]
    pub fn read(nbt: &Compound) -> Self {
        let number = |name: &str| nbt.get(&key(name)).and_then(whole_number);
        let int = |name: &str| number(name).and_then(|v| i32::try_from(v).ok());
        let flag = |name: &str| number(name).is_some_and(|v| v != 0);
        Self {
            mana: int(KEY_MANA).unwrap_or(0),
            creative: flag(KEY_CREATIVE),
            one_use: flag(KEY_ONE_USE),
            max_mana: int(KEY_MAX_MANA),
            backlog: int(KEY_BACKLOG).unwrap_or(0),
            pos: nbt.get(&key(KEY_POS)).and_then(decode_global_pos),
        }
    }

    #[must_use]
    pub fn write(&self) -> Compound {
        let mut nbt = Compound::new();
        if self.mana > 0 {
            nbt.insert(key(KEY_MANA), Tag::Int(self.mana));
        }
        if self.creative {
            nbt.insert(key(KEY_CREATIVE), Tag::Byte(1));
        }
        if self.one_use {
            nbt.insert(key(KEY_ONE_USE), Tag::Byte(1));
        }
        if let Some(max_mana) = self.max_mana {
            nbt.insert(key(KEY_MAX_MANA), Tag::Int(max_mana));
        }
        if self.backlog != 0 {
            nbt.insert(key(KEY_BACKLOG), Tag::Int(self.backlog));
        }
        if let Some(pos) = &self.pos {
            nbt.insert(key(KEY_POS), encode_global_pos(pos));
        }
        nbt
    }
}

fn decode_global_pos(tag: &Tag) -> Option<GlobalPos> {
    let Tag::Compound(nbt) = tag else {
        return None;
    };
    let dimension = match nbt.get(&key(KEY_DIMENSION)) {
        Some(Tag::String(raw)) => Identifier::parse(&raw.to_string().ok()?).ok()?,
        _ => return None,
    };
    let coords = match nbt.get(&key(KEY_POS)) {
        Some(Tag::IntArray(values)) if values.len() == 3 => [values[0], values[1], values[2]],
        Some(Tag::List(values)) if values.len() == 3 => [
            i32::try_from(whole_number(&values[0])?).ok()?,
            i32::try_from(whole_number(&values[1])?).ok()?,
            i32::try_from(whole_number(&values[2])?).ok()?,
        ],
        _ => return None,
    };
    // Upstream writes y = Integer.MIN_VALUE for an unbound Mana Mirror.
    if coords[1] == i32::MIN {
        return None;
    }
    Some(GlobalPos::new(
        dimension,
        BlockPos::new(coords[0], coords[1], coords[2]),
    ))
}

fn encode_global_pos(pos: &GlobalPos) -> Tag {
    let mut nbt = Compound::new();
    nbt.insert(
        key(KEY_DIMENSION),
        Tag::String(pos.dimension().to_string().as_str().into()),
    );
    let block = pos.pos();
    nbt.insert(key(KEY_POS), Tag::IntArray(vec![block.x, block.y, block.z]));
    Tag::Compound(nbt)
}

/// The `botania:mana_item` component's codec.
pub struct ManaItemComponent;

impl Component for ManaItemComponent {
    type Value = ManaData;

    fn id(&self) -> &str {
        COMPONENT
    }

    fn decode(&self, value: &Tag) -> Option<ManaData> {
        match value {
            Tag::Compound(nbt) => Some(ManaData::read(nbt)),
            _ => None,
        }
    }

    fn encode(&self, value: ManaData) -> Tag {
        Tag::Compound(value.write())
    }
}

/// What is offering or requesting mana (`ManaItem.canReceiveManaFromItem`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source<'a> {
    Pool,
    Item(&'a str),
    Spark,
}

/// Behaviour of a mana-holding item (upstream's `ManaItem` capability).
pub trait ManaItem: Sync {
    fn id(&self) -> &'static str;
    fn mana(&self, d: &ManaData, count: i32) -> i32;
    fn max_mana(&self, d: &ManaData, count: i32) -> i32;
    fn add_mana(&self, d: &mut ManaData, count: i32, n: i32);
    fn can_receive_from_pool(&self, d: &ManaData) -> bool;
    fn can_receive_from(&self, d: &ManaData, source: Source<'_>) -> bool;
    fn can_export_to_pool(&self, d: &ManaData) -> bool;
    fn can_export_to_item(&self, d: &ManaData) -> bool;
    fn bar_visible(&self, d: &ManaData) -> bool;
}

/// Static registry of all mana items, fed by [`crate::content::mana_items::ALL`].
pub const MANA_ITEMS: &[&dyn ManaItem] = crate::content::mana_items::ALL;

/// Look up a mana item by its item id (`"botania:mana_tablet"`, etc.).
#[must_use]
pub fn mana_item(id: &str) -> Option<&'static dyn ManaItem> {
    MANA_ITEMS.iter().copied().find(|item| item.id() == id)
}

/// Read `botania:mana_item` from an owned stack, defaulting when absent.
#[must_use]
pub fn read(stack: &ItemStack) -> ManaData {
    stack.get(&ManaItemComponent).unwrap_or_default()
}

/// Read `botania:mana_item` from a lent stack view, defaulting when absent.
#[must_use]
pub fn read_view(stack: &ItemStackView<'_>) -> ManaData {
    stack.get(&ManaItemComponent).unwrap_or_default()
}

/// Edit `botania:mana_item` in place inside a host transaction.
pub fn edit(place: &ItemPlace, host: &mut dyn ServerHost, f: impl FnOnce(&mut ManaData)) -> bool {
    let mut f = Some(f);
    host.transaction(|host, tx| {
        place.edit(host, tx, |editor| {
            let mut data = editor.get(&ManaItemComponent).unwrap_or_default();
            if let Some(f) = f.take() {
                f(&mut data);
            }
            let _ = editor.set(&ManaItemComponent, data);
        })
    })
    .is_ok()
}

/// One mana item found in the player's inventory.
struct Held<'a> {
    slot: i32,
    id: String,
    item: &'a dyn ManaItem,
    data: ManaData,
    count: i32,
}

impl Held<'_> {
    fn mana(&self) -> i32 {
        self.item.mana(&self.data, self.count)
    }
}

/// The stack asking for or offering mana; an absent one is a request with no stack behind it.
struct Requester<'a> {
    slot: Option<i32>,
    id: String,
    item: Option<&'a dyn ManaItem>,
    data: ManaData,
}

impl<'a> Requester<'a> {
    fn none() -> Self {
        Self {
            slot: None,
            id: String::new(),
            item: None,
            data: ManaData::default(),
        }
    }

    fn is(&self, held: &Held<'_>) -> bool {
        self.slot == Some(held.slot)
    }

    fn accepts_from(&self, source: &Held<'_>) -> bool {
        self.item
            .is_none_or(|item| item.can_receive_from(&self.data, Source::Item(&source.id)))
    }

    fn exports_to_items(&self) -> bool {
        self.item
            .is_none_or(|item| item.can_export_to_item(&self.data))
    }
}

/// What a planned request takes: the mana found and the per-slot amounts to remove.
struct Taken {
    got: i32,
    removals: Vec<(i32, i32)>,
}

/// `requestMana` / `requestManaExact` over a snapshot: walk in order, take `min(n - got, mana)` from each source.
fn plan_request(held: &[Held<'_>], requester: &Requester<'_>, n: i32) -> Taken {
    let mut taken = Taken {
        got: 0,
        removals: Vec::new(),
    };
    for source in held {
        if requester.is(source)
            || !source.item.can_export_to_item(&source.data)
            || source.mana() <= 0
            || !requester.accepts_from(source)
        {
            continue;
        }
        let take = (n - taken.got).min(source.mana());
        taken.removals.push((source.slot, take));
        taken.got += take;
        if taken.got >= n {
            break;
        }
    }
    taken
}

/// `dispatchMana` / `dispatchManaExact`: the first slot that accepts and can hold the mana, with the amount it takes in.
fn plan_dispatch(
    held: &[Held<'_>],
    requester: &Requester<'_>,
    n: i32,
    exact: bool,
) -> Option<(i32, i32)> {
    held.iter().find_map(|target| {
        if requester.is(target)
            || !target
                .item
                .can_receive_from(&target.data, Source::Item(&requester.id))
            || !requester.exports_to_items()
        {
            return None;
        }
        let total = i64::from(target.mana()) + i64::from(n);
        let max = i64::from(target.item.max_mana(&target.data, target.count));
        if exact && total > max {
            return None;
        }
        let taken = if total <= max {
            n
        } else {
            (max - i64::from(target.mana())) as i32
        };
        Some((target.slot, taken.max(0)))
    })
}

/// The slots the handler scans, in order: `inventory.items`, then the offhand (O1: no accessories).
fn discovery_slots() -> impl Iterator<Item = i32> {
    (0..INVENTORY_SLOTS).chain(std::iter::once(OFFHAND_SLOT))
}

fn collect<'a>(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    lookup: &impl Fn(&str) -> Option<&'a dyn ManaItem>,
) -> Vec<Held<'a>> {
    let uuid = player.uuid();
    discovery_slots()
        .filter_map(|slot| {
            let place = ItemPlace::PlayerSlot { player: uuid, slot };
            let (key, count, data) =
                place.with_stack(host, |view| (view.item(), view.count(), read_view(&view)))?;
            let id = key.id(&*host)?.to_owned();
            let item = lookup(&id)?;
            Some(Held {
                slot,
                id,
                item,
                data,
                count: i32::try_from(count).unwrap_or(i32::MAX),
            })
        })
        .collect()
}

/// The requesting stack; `None` when `stack_place` names a place with nothing in it (upstream answers nothing for an empty stack).
fn requester_at<'a>(
    host: &mut dyn ServerHost,
    stack_place: Option<&ItemPlace>,
    lookup: &impl Fn(&str) -> Option<&'a dyn ManaItem>,
) -> Option<Requester<'a>> {
    let Some(place) = stack_place else {
        return Some(Requester::none());
    };
    let (key, data) = place.with_stack(host, |view| (view.item(), read_view(&view)))?;
    let id = key.id(&*host)?.to_owned();
    let slot = match place {
        ItemPlace::PlayerSlot { slot, .. } => Some(*slot),
        _ => None,
    };
    Some(Requester {
        slot,
        item: lookup(&id),
        id,
        data,
    })
}

/// Write each `(slot, delta)` of mana into the held item at that slot in one transaction.
fn apply(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    held: &[Held<'_>],
    deltas: &[(i32, i32)],
) -> bool {
    let uuid = player.uuid();
    host.transaction(|host, tx| {
        for &(slot, delta) in deltas {
            let Some(target) = held.iter().find(|h| h.slot == slot) else {
                continue;
            };
            ItemPlace::PlayerSlot { player: uuid, slot }
                .edit(host, tx, |editor| {
                    let mut data = editor.get(&ManaItemComponent).unwrap_or_default();
                    target.item.add_mana(&mut data, target.count, delta);
                    let _ = editor.set(&ManaItemComponent, data);
                })
                .map_err(|_| ())?;
        }
        Ok::<(), ()>(())
    })
    .is_ok()
}

fn registry_lookup(id: &str) -> Option<&'static dyn ManaItem> {
    mana_item(id)
}

/// The mana found for a request, `None` for an empty requester, a short exact request or a failed write.
fn request_with<'a>(
    host: &mut dyn ServerHost,
    stack_place: Option<&ItemPlace>,
    player: PlayerRef,
    n: i32,
    remove: bool,
    exact: bool,
    lookup: &impl Fn(&str) -> Option<&'a dyn ManaItem>,
) -> Option<i32> {
    let requester = requester_at(host, stack_place, lookup)?;
    let held = collect(host, player, lookup);
    let taken = plan_request(&held, &requester, n);
    if exact && taken.got != n {
        return None;
    }
    if remove {
        let deltas: Vec<(i32, i32)> = taken
            .removals
            .iter()
            .filter(|(_, take)| *take != 0)
            .map(|&(slot, take)| (slot, -take))
            .collect();
        if !apply(host, player, &held, &deltas) {
            return None;
        }
    }
    Some(taken.got)
}

/// The mana the target takes in, `None` when nothing accepts, the requester is empty or the write fails.
fn dispatch_with<'a>(
    host: &mut dyn ServerHost,
    stack_place: Option<&ItemPlace>,
    player: PlayerRef,
    n: i32,
    add: bool,
    exact: bool,
    lookup: &impl Fn(&str) -> Option<&'a dyn ManaItem>,
) -> Option<i32> {
    let requester = requester_at(host, stack_place, lookup)?;
    let held = collect(host, player, lookup);
    let (slot, taken) = plan_dispatch(&held, &requester, n, exact)?;
    if add && !apply(host, player, &held, &[(slot, n)]) {
        return None;
    }
    Some(taken)
}

/// Request up to `n` mana from `player`'s inventory and offhand, answering how much was found (`Handler.requestMana`).
pub fn request_mana(
    host: &mut dyn ServerHost,
    stack_place: Option<&ItemPlace>,
    player: PlayerRef,
    n: i32,
    remove: bool,
) -> i32 {
    request_with(
        host,
        stack_place,
        player,
        n,
        remove,
        false,
        &registry_lookup,
    )
    .unwrap_or(0)
}

/// Request all `n` mana or none (`Handler.requestManaExact`).
pub fn request_mana_exact(
    host: &mut dyn ServerHost,
    stack_place: Option<&ItemPlace>,
    player: PlayerRef,
    n: i32,
    remove: bool,
) -> bool {
    request_with(host, stack_place, player, n, remove, true, &registry_lookup).is_some()
}

/// Dispatch up to `n` mana into the first accepting item, answering how much it takes in (`Handler.dispatchMana`).
pub fn dispatch_mana(
    host: &mut dyn ServerHost,
    stack_place: Option<&ItemPlace>,
    player: PlayerRef,
    n: i32,
    add: bool,
) -> i32 {
    dispatch_with(host, stack_place, player, n, add, false, &registry_lookup).unwrap_or(0)
}

/// Dispatch all `n` mana into the first accepting item that can hold it (`Handler.dispatchManaExact`).
pub fn dispatch_mana_exact(
    host: &mut dyn ServerHost,
    stack_place: Option<&ItemPlace>,
    player: PlayerRef,
    n: i32,
    add: bool,
) -> bool {
    dispatch_with(host, stack_place, player, n, add, true, &registry_lookup).is_some()
}

const UNBREAKING: &str = "minecraft:unbreaking";
const ENCHANTMENTS: &str = "minecraft:enchantments";

fn unbreaking_level(patch: &Compound) -> u32 {
    read_enchantments(patch, ENCHANTMENTS)
        .into_iter()
        .find_map(|(id, level)| (id == UNBREAKING).then_some(level))
        .unwrap_or(0)
}

/// Full tool mana discount: the armour slots' set bonuses, then Unbreaking × 0.05 (`Handler.getFullDiscountForTools`).
#[must_use]
pub fn full_discount_for_tools(host: &dyn Host, stack: &ItemStack, player: PlayerRef) -> f32 {
    let armor: f32 = ARMOR_SLOTS.iter().fold(0.0, |sum, &slot| {
        sum + crate::content::armor::discount(host, player, slot)
    });
    let unbreaking = stack
        .components()
        .map_or(0, |components| unbreaking_level(components.as_nbt()));
    armor + unbreaking as f32 * 0.05
}

/// Apply `discount` to a mana cost `n`: `(n as f32 * max(0, 1 - discount)) as i32`.
#[must_use]
pub fn discount_for_tool(n: i32, discount: f32) -> i32 {
    (n as f32 * (1.0 - discount).max(0.0)) as i32
}

fn discounted(host: &mut dyn ServerHost, stack: &ItemStack, player: PlayerRef, n: i32) -> i32 {
    discount_for_tool(n, full_discount_for_tools(&*host, stack, player))
}

/// Request up to `n` mana for a tool, after its discount (`Handler.requestManaForTool`).
pub fn request_mana_for_tool(
    host: &mut dyn ServerHost,
    stack: &ItemStack,
    stack_place: Option<&ItemPlace>,
    player: PlayerRef,
    n: i32,
    remove: bool,
) -> i32 {
    let cost = discounted(host, stack, player, n);
    request_mana(host, stack_place, player, cost, remove)
}

/// Request all `n` mana for a tool, after its discount, or none (`Handler.requestManaExactForTool`).
pub fn request_mana_exact_for_tool(
    host: &mut dyn ServerHost,
    stack: &ItemStack,
    stack_place: Option<&ItemPlace>,
    player: PlayerRef,
    n: i32,
    remove: bool,
) -> bool {
    let cost = discounted(host, stack, player, n);
    request_mana_exact(host, stack_place, player, cost, remove)
}

/// Pay durability `amount` with mana at `mana_per_damage` per point; answers the points left (`ToolCommons.damageItemIfPossible`).
pub fn tool_damage(
    host: &mut dyn ServerHost,
    stack: &ItemStack,
    entity: Option<LivingRef>,
    amount: i32,
    mana_per_damage: i32,
) -> i32 {
    let Some(player) = entity
        .and_then(|entity| entity.entity().uuid(host))
        .and_then(|uuid| host.player(uuid))
    else {
        return amount;
    };
    let mut left = amount;
    while left > 0 && request_mana_exact_for_tool(host, stack, None, player, mana_per_damage, true)
    {
        left -= 1;
    }
    left
}

/// Registers the `botania:mana_item` data component.
pub struct ManaItemModule;

impl BotaniaModule for ManaItemModule {
    fn component_types(&self, _: &RegistrationContext, event: &mut ComponentTypesEvent<'_>) {
        event.register(ComponentType::new(COMPONENT));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::compound;

    #[test]
    fn empty_compound_decodes_to_defaults_and_encodes_empty() {
        let codec = ManaItemComponent;
        let empty = Tag::Compound(Compound::new());
        let decoded = codec.decode(&empty).expect("compound decodes");
        assert_eq!(decoded, ManaData::default());
        assert_eq!(codec.encode(decoded), empty);
        assert_eq!(codec.decode(&Tag::Int(7)), None);
    }

    #[test]
    fn codec_round_trips_all_fields() {
        let codec = ManaItemComponent;
        let pos = GlobalPos::new(
            Identifier::parse("minecraft:the_nether").expect("valid id"),
            BlockPos::new(12, 64, -34),
        );
        let original = ManaData {
            mana: 250_000,
            creative: true,
            one_use: true,
            max_mana: Some(1_000_000),
            backlog: -120,
            pos: Some(pos),
        };
        let encoded = codec.encode(original.clone());
        let decoded = codec.decode(&encoded).expect("round trip decodes");
        assert_eq!(decoded, original);
    }

    #[test]
    fn non_positive_mana_is_omitted_on_encode() {
        let codec = ManaItemComponent;
        let zero = ManaData {
            mana: 0,
            ..ManaData::default()
        };
        let negative = ManaData {
            mana: -50,
            ..ManaData::default()
        };
        assert_eq!(codec.encode(zero), Tag::Compound(Compound::new()));
        assert_eq!(codec.encode(negative), Tag::Compound(Compound::new()));
    }

    #[test]
    fn unbound_pos_sentinel_decodes_as_none() {
        let codec = ManaItemComponent;
        let pos = compound(vec![
            (KEY_DIMENSION, Tag::String("minecraft:overworld".into())),
            (KEY_POS, Tag::IntArray(vec![0, i32::MIN, 0])),
        ]);
        let nbt = compound(vec![(KEY_POS, Tag::Compound(pos))]);
        let decoded = codec.decode(&Tag::Compound(nbt)).expect("decodes");
        assert_eq!(decoded.pos, None);
        assert_eq!(codec.encode(decoded), Tag::Compound(Compound::new()));
    }

    #[test]
    fn list_pos_and_widened_numbers_decode() {
        let codec = ManaItemComponent;
        let pos = compound(vec![
            (KEY_DIMENSION, Tag::String("minecraft:overworld".into())),
            (
                KEY_POS,
                Tag::List(vec![Tag::Long(1), Tag::Short(70), Tag::Int(-2)]),
            ),
        ]);
        let nbt = compound(vec![
            (KEY_MANA, Tag::Long(500)),
            (KEY_CREATIVE, Tag::Int(1)),
            (KEY_MAX_MANA, Tag::Double(1_000_000.0f64.to_bits())),
            (KEY_BACKLOG, Tag::Short(-10)),
            (KEY_POS, Tag::Compound(pos)),
        ]);
        let decoded = codec.decode(&Tag::Compound(nbt)).expect("decodes");
        assert_eq!(decoded.mana, 500);
        assert!(decoded.creative);
        assert!(!decoded.one_use);
        assert_eq!(decoded.max_mana, Some(1_000_000));
        assert_eq!(decoded.backlog, -10);
        assert_eq!(
            decoded.pos,
            Some(GlobalPos::new(
                Identifier::parse("minecraft:overworld").expect("valid id"),
                BlockPos::new(1, 70, -2),
            ))
        );
    }

    #[test]
    fn malformed_pos_is_ignored() {
        let codec = ManaItemComponent;
        let bad_dim = compound(vec![
            (KEY_DIMENSION, Tag::String("not a valid id".into())),
            (KEY_POS, Tag::IntArray(vec![1, 2, 3])),
        ]);
        let short_coords = compound(vec![
            (KEY_DIMENSION, Tag::String("minecraft:overworld".into())),
            (KEY_POS, Tag::IntArray(vec![1, 2])),
        ]);
        for bad in [bad_dim, short_coords] {
            let nbt = compound(vec![(KEY_POS, Tag::Compound(bad))]);
            assert_eq!(
                codec.decode(&Tag::Compound(nbt)).expect("decodes").pos,
                None
            );
        }
    }

    #[test]
    fn discount_for_tool_scales_and_clamps() {
        assert_eq!(discount_for_tool(60, 0.0), 60);
        assert_eq!(discount_for_tool(60, 0.1), 54);
        assert_eq!(discount_for_tool(60, 0.4), 36);
        assert_eq!(discount_for_tool(60, 1.5), 0);
    }

    #[test]
    fn unknown_item_id_is_not_a_mana_item() {
        assert!(mana_item("minecraft:stone").is_none());
    }

    #[test]
    fn dispatch_from_a_non_mana_item_requester_skips_the_export_check() {
        let inv = [held(1, &BAND, 10)];
        let aura = Requester {
            slot: Some(3),
            id: "botania:aura_ring".to_owned(),
            item: None,
            data: ManaData::default(),
        };
        assert_eq!(plan_dispatch(&inv, &aura, 50, true), Some((1, 50)));
    }

    struct Fake {
        id: &'static str,
        max: i32,
        exports: bool,
        rejects_source: &'static str,
    }

    impl ManaItem for Fake {
        fn id(&self) -> &'static str {
            self.id
        }
        fn mana(&self, d: &ManaData, count: i32) -> i32 {
            d.mana * count
        }
        fn max_mana(&self, _: &ManaData, _: i32) -> i32 {
            self.max
        }
        fn add_mana(&self, d: &mut ManaData, _: i32, n: i32) {
            d.mana = (d.mana + n).clamp(0, self.max);
        }
        fn can_receive_from_pool(&self, _: &ManaData) -> bool {
            true
        }
        fn can_receive_from(&self, _: &ManaData, source: Source<'_>) -> bool {
            !matches!(source, Source::Item(id) if id == self.rejects_source)
        }
        fn can_export_to_pool(&self, _: &ManaData) -> bool {
            true
        }
        fn can_export_to_item(&self, _: &ManaData) -> bool {
            self.exports
        }
        fn bar_visible(&self, _: &ManaData) -> bool {
            true
        }
    }

    static TABLET: Fake = Fake {
        id: "botania:mana_tablet",
        max: 500_000,
        exports: true,
        rejects_source: "botania:mana_tablet",
    };
    static BAND: Fake = Fake {
        id: "botania:mana_ring",
        max: 1_000_000,
        exports: true,
        rejects_source: "",
    };
    static SEALED: Fake = Fake {
        id: "botania:sealed",
        max: 100,
        exports: false,
        rejects_source: "",
    };

    fn held(slot: i32, item: &'static Fake, mana: i32) -> Held<'static> {
        Held {
            slot,
            id: item.id.to_owned(),
            item,
            data: ManaData {
                mana,
                ..ManaData::default()
            },
            count: 1,
        }
    }

    fn requester(slot: Option<i32>, item: &'static Fake, mana: i32) -> Requester<'static> {
        Requester {
            slot,
            id: item.id.to_owned(),
            item: Some(item),
            data: ManaData {
                mana,
                ..ManaData::default()
            },
        }
    }

    fn removals(taken: &Taken) -> Vec<(i32, i32)> {
        taken.removals.clone()
    }

    #[test]
    fn discovery_scans_inventory_then_offhand() {
        let slots: Vec<i32> = discovery_slots().collect();
        assert_eq!(slots.len(), 37);
        assert_eq!(slots[0], 0);
        assert_eq!(slots[35], 35);
        assert_eq!(slots[36], OFFHAND_SLOT);
        assert!(slots.iter().all(|slot| !ARMOR_SLOTS.contains(slot)));
    }

    #[test]
    fn request_takes_in_slot_order_and_stops_at_n() {
        let inv = [
            held(2, &BAND, 300),
            held(5, &BAND, 500),
            held(9, &BAND, 900),
        ];
        let taken = plan_request(&inv, &Requester::none(), 600);
        assert_eq!(taken.got, 600);
        assert_eq!(removals(&taken), vec![(2, 300), (5, 300)]);
    }

    #[test]
    fn request_answers_the_shortfall_when_sources_run_dry() {
        let inv = [held(0, &BAND, 100), held(1, &BAND, 50)];
        let taken = plan_request(&inv, &Requester::none(), 1000);
        assert_eq!(taken.got, 150);
        assert_eq!(removals(&taken), vec![(0, 100), (1, 50)]);
    }

    #[test]
    fn request_skips_the_requesting_slot() {
        let inv = [held(3, &BAND, 800), held(4, &BAND, 800)];
        let taken = plan_request(&inv, &requester(Some(3), &BAND, 0), 500);
        assert_eq!(removals(&taken), vec![(4, 500)]);
    }

    #[test]
    fn request_skips_empty_and_non_exporting_sources() {
        let inv = [held(0, &BAND, 0), held(1, &SEALED, 90), held(2, &BAND, 40)];
        let taken = plan_request(&inv, &Requester::none(), 100);
        assert_eq!(taken.got, 40);
        assert_eq!(removals(&taken), vec![(2, 40)]);
    }

    #[test]
    fn request_honours_what_the_requester_accepts() {
        let inv = [held(0, &TABLET, 700), held(1, &BAND, 700)];
        let taken = plan_request(&inv, &requester(Some(8), &TABLET, 0), 500);
        assert_eq!(removals(&taken), vec![(1, 500)]);
    }

    #[test]
    fn request_without_a_stack_accepts_every_source() {
        let inv = [held(0, &TABLET, 700)];
        let taken = plan_request(&inv, &Requester::none(), 500);
        assert_eq!(removals(&taken), vec![(0, 500)]);
    }

    #[test]
    fn exact_request_is_all_or_nothing() {
        let inv = [held(0, &BAND, 100), held(1, &BAND, 50)];
        assert_ne!(plan_request(&inv, &Requester::none(), 151).got, 151);
        assert_eq!(plan_request(&inv, &Requester::none(), 150).got, 150);
    }

    #[test]
    fn requesting_zero_takes_nothing() {
        let inv = [held(0, &BAND, 100)];
        let taken = plan_request(&inv, &Requester::none(), 0);
        assert_eq!(taken.got, 0);
        assert_eq!(removals(&taken), vec![(0, 0)]);
    }

    #[test]
    fn dispatch_fills_the_first_accepting_target() {
        let inv = [held(1, &BAND, 900_000), held(2, &BAND, 0)];
        let source = requester(Some(7), &TABLET, 5000);
        assert_eq!(plan_dispatch(&inv, &source, 400, false), Some((1, 400)));
    }

    #[test]
    fn dispatch_stops_at_a_full_first_target_as_upstream_does() {
        let inv = [held(1, &BAND, 1_000_000), held(2, &BAND, 0)];
        let source = requester(Some(7), &TABLET, 5000);
        assert_eq!(plan_dispatch(&inv, &source, 400, false), Some((1, 0)));
        assert_eq!(plan_dispatch(&inv, &source, 400, true), Some((2, 400)));
    }

    #[test]
    fn dispatch_reports_only_what_fits() {
        let inv = [held(4, &TABLET, 499_900)];
        let source = requester(Some(7), &BAND, 5000);
        assert_eq!(plan_dispatch(&inv, &source, 400, false), Some((4, 100)));
        let full = [held(4, &TABLET, 500_000)];
        assert_eq!(plan_dispatch(&full, &source, 400, false), Some((4, 0)));
    }

    #[test]
    fn exact_dispatch_needs_room_for_all_of_it() {
        let source = requester(Some(7), &BAND, 5000);
        let tight = [held(4, &TABLET, 499_900), held(5, &BAND, 10)];
        assert_eq!(plan_dispatch(&tight, &source, 400, true), Some((5, 400)));
        let snug = [held(4, &TABLET, 499_600)];
        assert_eq!(plan_dispatch(&snug, &source, 400, true), Some((4, 400)));
        let over = [held(4, &TABLET, 499_601)];
        assert_eq!(plan_dispatch(&over, &source, 400, true), None);
    }

    #[test]
    fn dispatch_skips_targets_that_reject_the_source() {
        let inv = [held(0, &TABLET, 0), held(1, &BAND, 0)];
        let source = requester(Some(7), &TABLET, 5000);
        assert_eq!(plan_dispatch(&inv, &source, 100, false), Some((1, 100)));
    }

    #[test]
    fn dispatch_needs_a_source_that_can_export() {
        let inv = [held(0, &BAND, 0)];
        let sealed = requester(Some(7), &SEALED, 50);
        assert_eq!(plan_dispatch(&inv, &sealed, 10, false), None);
        assert_eq!(plan_dispatch(&inv, &sealed, 10, true), None);
    }

    #[test]
    fn dispatch_skips_the_dispatching_slot() {
        let inv = [held(7, &BAND, 0)];
        let source = requester(Some(7), &TABLET, 500);
        assert_eq!(plan_dispatch(&inv, &source, 10, false), None);
    }

    #[test]
    fn dispatch_into_an_empty_inventory_finds_nothing() {
        let source = requester(Some(7), &BAND, 500);
        assert_eq!(plan_dispatch(&[], &source, 10, false), None);
    }

    #[test]
    fn fake_inventory_round_trip_conserves_mana() {
        let mut inv = vec![held(0, &BAND, 300), held(1, &BAND, 300)];
        let taken = plan_request(&inv, &Requester::none(), 450);
        for &(slot, take) in &taken.removals {
            let target = inv.iter_mut().find(|h| h.slot == slot).expect("slot");
            target.item.add_mana(&mut target.data, 1, -take);
        }
        assert_eq!(inv.iter().map(Held::mana).sum::<i32>(), 150);
        let source = requester(Some(9), &BAND, 0);
        let (slot, _) = plan_dispatch(&inv, &source, 450, false).expect("target");
        let target = inv.iter_mut().find(|h| h.slot == slot).expect("slot");
        target.item.add_mana(&mut target.data, 1, 450);
        assert_eq!(inv.iter().map(Held::mana).sum::<i32>(), 600);
    }

    #[test]
    fn unbreaking_level_reads_the_enchantments_patch() {
        let levels = compound(vec![
            ("minecraft:sharpness", Tag::Int(5)),
            ("minecraft:unbreaking", Tag::Int(3)),
        ]);
        let patch = compound(vec![(ENCHANTMENTS, Tag::Compound(levels))]);
        assert_eq!(unbreaking_level(&patch), 3);
        assert_eq!(unbreaking_level(&Compound::new()), 0);
        let other = compound(vec![(
            ENCHANTMENTS,
            Tag::Compound(compound(vec![("minecraft:mending", Tag::Int(1))])),
        )]);
        assert_eq!(unbreaking_level(&other), 0);
    }

    #[test]
    fn unbreaking_adds_five_percent_a_level_to_the_discount() {
        let level_three = 3.0_f32 * 0.05;
        assert_eq!(
            discount_for_tool(60, level_three),
            (60.0_f32 * (1.0 - level_three)) as i32
        );
        assert_eq!(discount_for_tool(100, 0.05 + 0.4), 54); // f32 truncation, as upstream
    }
}
