//! The mana item contract, `botania:mana_item` component codec and inventory handler (docs/slices/s7.md §1; owned by lane s7-mana-item after the seam).
use mod_api::{
    BlockPos, Component, ComponentType, ComponentTypesEvent, Compound, GlobalPos, Host,
    HostTransaction, Identifier, ItemPlace, ItemStack, ItemStackView, LivingRef, PlayerRef,
    RegistrationContext, ServerHost, Tag,
};

use crate::module::BotaniaModule;
use crate::state::{key, whole_number};

/// The `botania:mana_item` stack data component id.
pub const COMPONENT: &str = "botania:mana_item";

/// `ItemPlace::PlayerSlot` slot number for the offhand.
pub const OFFHAND_SLOT: i32 = -106;

/// `ItemPlace::PlayerSlot` slot numbers for armour (feet to head).
pub const ARMOR_SLOTS: [i32; 4] = [100, 101, 102, 103];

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

/// Request up to `n` mana from `player`'s inventory (seam stub; s7-mana-item implements).
pub fn request_mana(
    host: &mut dyn ServerHost,
    stack_place: Option<&ItemPlace>,
    player: PlayerRef,
    n: i32,
    remove: bool,
) -> i32 {
    let _ = (host, stack_place, player, n, remove);
    0
}

/// Request all `n` mana or none from `player`'s inventory (seam stub; s7-mana-item implements).
pub fn request_mana_exact(
    host: &mut dyn ServerHost,
    stack_place: Option<&ItemPlace>,
    player: PlayerRef,
    n: i32,
    remove: bool,
) -> bool {
    let _ = (host, stack_place, player, n, remove);
    false
}

/// Dispatch up to `n` mana into `player`'s inventory (seam stub; s7-mana-item implements).
pub fn dispatch_mana(
    host: &mut dyn ServerHost,
    stack_place: Option<&ItemPlace>,
    player: PlayerRef,
    n: i32,
    add: bool,
) -> i32 {
    let _ = (host, stack_place, player, n, add);
    0
}

/// Dispatch all `n` mana into the first eligible item (seam stub; s7-mana-item implements).
pub fn dispatch_mana_exact(
    host: &mut dyn ServerHost,
    stack_place: Option<&ItemPlace>,
    player: PlayerRef,
    n: i32,
    add: bool,
) -> bool {
    let _ = (host, stack_place, player, n, add);
    false
}

/// Full tool mana discount from armour set bonuses and Unbreaking (seam stub; s7-mana-item implements).
#[must_use]
pub fn full_discount_for_tools(host: &dyn Host, stack: &ItemStack, player: PlayerRef) -> f32 {
    let _ = (host, stack, player);
    0.0
}

/// Apply `discount` to a mana cost `n`: `(n as f32 * max(0, 1 - discount)) as i32`.
#[must_use]
pub fn discount_for_tool(n: i32, discount: f32) -> i32 {
    (n as f32 * (1.0 - discount).max(0.0)) as i32
}

/// Request up to `n` discounted mana for a tool (seam stub; s7-mana-item implements).
pub fn request_mana_for_tool(
    host: &mut dyn ServerHost,
    stack: &ItemStack,
    stack_place: Option<&ItemPlace>,
    player: PlayerRef,
    n: i32,
    remove: bool,
) -> i32 {
    let _ = (host, stack, stack_place, player, n, remove);
    0
}

/// Request all `n` discounted mana or none for a tool (seam stub; s7-mana-item implements).
pub fn request_mana_exact_for_tool(
    host: &mut dyn ServerHost,
    stack: &ItemStack,
    stack_place: Option<&ItemPlace>,
    player: PlayerRef,
    n: i32,
    remove: bool,
) -> bool {
    let _ = (host, stack, stack_place, player, n, remove);
    false
}

/// Pay durability `amount` with mana at `mana_per_damage` per point; answers remaining damage (seam stub).
pub fn tool_damage(
    host: &mut dyn ServerHost,
    stack: &ItemStack,
    entity: Option<LivingRef>,
    amount: i32,
    mana_per_damage: i32,
) -> i32 {
    let _ = (host, stack, entity, mana_per_damage);
    amount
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
    fn empty_registry_returns_none() {
        assert!(mana_item("botania:mana_tablet").is_none());
    }
}
