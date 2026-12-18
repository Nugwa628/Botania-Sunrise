//! Relic soulbinding, wrong-holder damage, tooltips and the dice relic table (docs/slices/s10.md §5.0).
use std::sync::OnceLock;

use mod_api::{
    ClientHost, Component, Compound, Host, HostTransaction, InventoryTickEvent, ItemKey, ItemPlace,
    ItemStack, ItemStackView, PlayerRef, Registrar, ServerHost, Tag, Text,
};

use crate::state::key;

/// `RelicImpl.TAG_SOULBIND_UUID`.
pub const KEY_SOULBIND: &str = "soulbindUUID";
pub const RELIC_DAMAGE_TYPE: &str = "botania:relic_damage";
pub const RELIC_DAMAGE_AMOUNT: f32 = 2.0;
pub const RELIC_DAMAGE_PERIOD: i32 = 10;

pub const DICE_ID: &str = "botania:dice";
pub const INFINITE_FRUIT_ID: &str = "botania:infinite_fruit";
pub const KING_KEY_ID: &str = "botania:king_key";
pub const FLUGEL_EYE_ID: &str = "botania:flugel_eye";
pub const THOR_RING_ID: &str = "botania:thor_ring";
pub const ODIN_RING_ID: &str = "botania:odin_ring";
pub const LOKI_RING_ID: &str = "botania:loki_ring";

/// The six relics the Dice of Fate rolls from, in upstream `DiceOfFateItem.RELIC_STACKS` order.
pub const RELICS: [&str; 6] = [
    INFINITE_FRUIT_ID,
    KING_KEY_ID,
    FLUGEL_EYE_ID,
    THOR_RING_ID,
    ODIN_RING_ID,
    LOKI_RING_ID,
];

/// Every soulbound item (the six relics and the Dice of Fate).
pub const ALL_SOULBOUND: [&str; 7] = [
    INFINITE_FRUIT_ID,
    KING_KEY_ID,
    FLUGEL_EYE_ID,
    THOR_RING_ID,
    ODIN_RING_ID,
    LOKI_RING_ID,
    DICE_ID,
];

const KEY_UNBOUND: &str = "botaniamisc.relicUnbound";
const KEY_SOULBOUND: &str = "botaniamisc.relicSoulbound";
const KEY_NOT_YOURS: &str = "botaniamisc.notYourSagittarius";

static RELIC_KEYS: OnceLock<[ItemKey; 6]> = OnceLock::new();

struct CustomDataComponent;

impl Component for CustomDataComponent {
    type Value = Compound;

    fn id(&self) -> &str {
        "minecraft:custom_data"
    }

    fn decode(&self, value: &Tag) -> Option<Compound> {
        match value {
            Tag::Compound(nbt) => Some(nbt.clone()),
            _ => None,
        }
    }

    fn encode(&self, value: Compound) -> Tag {
        Tag::Compound(value)
    }
}

pub(super) fn register_keys(r: &mut dyn Registrar) {
    let keys = RELICS.map(|id| r.item_key(id));
    let _ = RELIC_KEYS.set(keys);
}

#[must_use]
pub fn is_relic_id(id: &str) -> bool {
    ALL_SOULBOUND.contains(&id)
}

/// Format a UUID in standard lowercase hyphenated 8-4-4-4-12 form.
#[must_use]
pub fn format_uuid(uuid: u128) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        (uuid >> 96) as u32,
        ((uuid >> 80) & 0xFFFF) as u16,
        ((uuid >> 64) & 0xFFFF) as u16,
        ((uuid >> 48) & 0xFFFF) as u16,
        (uuid & 0xFFFF_FFFF_FFFF) as u64,
    )
}

/// Parse a canonical hyphenated (or 32-hex) UUID string.
#[must_use]
pub fn parse_uuid(text: &str) -> Option<u128> {
    let bytes = text.as_bytes();
    let hex = match bytes.len() {
        36 if bytes[8] == b'-' && bytes[13] == b'-' && bytes[18] == b'-' && bytes[23] == b'-' => {
            text.replace('-', "")
        }
        32 => text.to_owned(),
        _ => return None,
    };
    if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok()
}

fn read_soulbind_from_nbt(nbt: &Compound) -> Option<u128> {
    match nbt.get(&key(KEY_SOULBIND)) {
        Some(Tag::String(raw)) => parse_uuid(&raw.to_string_lossy()),
        _ => None,
    }
}

fn has_unparsable_soulbind(nbt: &Compound) -> bool {
    nbt.get(&key(KEY_SOULBIND)).is_some() && read_soulbind_from_nbt(nbt).is_none()
}

/// Read the soulbound owner UUID from an owned stack's `minecraft:custom_data`.
#[must_use]
pub fn soulbind(stack: &ItemStack) -> Option<u128> {
    let nbt = stack.get(&CustomDataComponent)?;
    read_soulbind_from_nbt(&nbt)
}

/// Read the soulbound owner UUID from a lent stack view's `minecraft:custom_data`.
#[must_use]
pub fn soulbind_view(stack: &ItemStackView<'_>) -> Option<u128> {
    let nbt = stack.get(&CustomDataComponent)?;
    read_soulbind_from_nbt(&nbt)
}

/// Write `uuid` as `soulbindUUID` into an owned stack's `minecraft:custom_data`.
pub fn bind_stack(stack: &mut ItemStack, uuid: u128) {
    let mut nbt = stack.get(&CustomDataComponent).unwrap_or_default();
    let formatted = format_uuid(uuid);
    nbt.insert(key(KEY_SOULBIND), Tag::String(formatted.as_str().into()));
    let _ = stack.set(&CustomDataComponent, nbt);
}

/// Write `uuid` as `soulbindUUID` on the stack at `place` inside a host transaction.
pub fn bind(place: &ItemPlace, host: &mut dyn ServerHost, uuid: u128) -> bool {
    let formatted = format_uuid(uuid);
    host.transaction(|host, tx| {
        place.edit(host, tx, |editor| {
            let mut nbt = editor.get(&CustomDataComponent).unwrap_or_default();
            nbt.insert(key(KEY_SOULBIND), Tag::String(formatted.as_str().into()));
            let _ = editor.set(&CustomDataComponent, nbt);
        })
    })
    .is_ok()
}

fn remove_soulbind(place: &ItemPlace, host: &mut dyn ServerHost) -> bool {
    host.transaction(|host, tx| {
        place.edit(host, tx, |editor| {
            if let Some(mut nbt) = editor.get(&CustomDataComponent) {
                nbt.remove(&key(KEY_SOULBIND));
                let _ = editor.set(&CustomDataComponent, nbt);
            }
        })
    })
    .is_ok()
}

/// Whether a wrong holder should take relic damage on this tick.
#[must_use]
pub const fn should_hurt_wrong_holder(
    owner: u128,
    holder: u128,
    creative: bool,
    tick_count: i32,
) -> bool {
    owner != holder && !creative && tick_count % RELIC_DAMAGE_PERIOD == 0
}

/// `RelicImpl.tickBinding`: bind an unbound relic to its holder, or hurt a wrong non-creative holder every 10 ticks.
pub fn tick_binding(host: &mut dyn ServerHost, event: &InventoryTickEvent<'_>) {
    let holder_uuid = match event.place {
        ItemPlace::PlayerSlot { player, .. } | ItemPlace::PlayerHand { player, .. } => *player,
        _ => return,
    };
    let Some(player) = host.player(holder_uuid) else {
        return;
    };
    let nbt = event
        .place
        .with_stack(host, |stack| stack.get(&CustomDataComponent))
        .flatten();
    if let Some(ref data) = nbt
        && has_unparsable_soulbind(data)
    {
        remove_soulbind(event.place, host);
    }
    let Some(owner) = nbt.as_ref().and_then(read_soulbind_from_nbt) else {
        bind(event.place, host, holder_uuid);
        return;
    };
    let creative = player.is_creative(&*host) == Some(true);
    let Some(body) = player.body(&*host) else {
        return;
    };
    let entity = body.entity();
    let tick_count = entity.tick_count(&*host).unwrap_or(0);
    if should_hurt_wrong_holder(owner, holder_uuid, creative, tick_count) {
        let _ = entity.hurt(host, RELIC_DAMAGE_TYPE, RELIC_DAMAGE_AMOUNT, None, None);
    }
}

/// Whether `player` is the soulbound owner of `stack` (`RelicImpl.isRightPlayer`).
#[must_use]
pub fn is_right_player(host: &dyn Host, stack: &ItemStackView<'_>, player: PlayerRef) -> bool {
    let _ = host;
    soulbind_view(stack) == Some(player.uuid())
}

/// Owned-stack counterpart of [`is_right_player`].
#[must_use]
pub fn is_right_player_stack(host: &dyn Host, stack: &ItemStack, player: PlayerRef) -> bool {
    let _ = host;
    soulbind(stack) == Some(player.uuid())
}

/// Pure tooltip line builder for `RelicImpl.addInformation`.
#[must_use]
pub fn tooltip_lines(
    bound: Option<u128>,
    viewer: Option<u128>,
    owner_name: Option<&str>,
) -> Vec<Text> {
    let Some(owner) = bound else {
        return vec![Text::translate(KEY_UNBOUND, Vec::new())];
    };
    let name = owner_name.map_or_else(|| format_uuid(owner), str::to_owned);
    let mut out = vec![Text::translate(KEY_SOULBOUND, vec![Text::literal(name)])];
    if viewer != Some(owner) {
        out.push(Text::translate(KEY_NOT_YOURS, Vec::new()));
    }
    out
}

/// Append soulbind tooltip lines for `stack` to `lines`.
pub fn tooltip(host: &dyn ClientHost, stack: &ItemStack, lines: &mut Vec<Text>) {
    let bound = soulbind(stack);
    let viewer = host.local_player().map(PlayerRef::uuid);
    let owner_name = bound
        .and_then(|uuid| host.player(uuid))
        .and_then(|player| player.name(host).map(str::to_owned));
    lines.extend(tooltip_lines(bound, viewer, owner_name.as_deref()));
}

/// Construct a fresh stack of the `index`-th relic in [`RELICS`] (for the Dice of Fate).
#[must_use]
pub fn relic_stack(index: usize) -> Option<ItemStack> {
    let key = *RELIC_KEYS.get()?.get(index)?;
    Some(ItemStack::of(key))
}

/// `/botania info` soulbind suffix: the bound UUID or `"unbound"`.
#[must_use]
pub fn readout(stack: &ItemStackView<'_>) -> String {
    soulbind_view(stack).map_or_else(|| "unbound".to_owned(), format_uuid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::compound;

    const ALICE: u128 = 0x0123_4567_89ab_cdef_fedc_ba98_7654_3210;
    const BOB: u128 = 0x1111_2222_3333_4444_5555_6666_7777_8888;

    #[test]
    fn uuid_formats_and_parses_canonically() {
        let formatted = format_uuid(ALICE);
        assert_eq!(formatted, "01234567-89ab-cdef-fedc-ba9876543210");
        assert_eq!(parse_uuid(&formatted), Some(ALICE));
        assert_eq!(parse_uuid(&formatted.to_uppercase()), Some(ALICE));
        assert_eq!(parse_uuid("0123456789abcdeffedcba9876543210"), Some(ALICE));
        assert_eq!(parse_uuid("not-a-uuid"), None);
        assert_eq!(parse_uuid("01234567-89ab-cdef-fedc-ba987654321g"), None);
        assert_eq!(parse_uuid("01234567_89ab_cdef_fedc_ba9876543210"), None);
    }

    #[test]
    fn nbt_reads_valid_uuid_and_flags_unparsable() {
        let formatted = format_uuid(ALICE);
        let valid = compound(vec![(KEY_SOULBIND, Tag::String(formatted.as_str().into()))]);
        assert_eq!(read_soulbind_from_nbt(&valid), Some(ALICE));
        assert!(!has_unparsable_soulbind(&valid));

        let bad_str = compound(vec![(KEY_SOULBIND, Tag::String("garbage".into()))]);
        assert_eq!(read_soulbind_from_nbt(&bad_str), None);
        assert!(has_unparsable_soulbind(&bad_str));

        let bad_tag = compound(vec![(KEY_SOULBIND, Tag::Int(42))]);
        assert_eq!(read_soulbind_from_nbt(&bad_tag), None);
        assert!(has_unparsable_soulbind(&bad_tag));

        let empty = Compound::new();
        assert_eq!(read_soulbind_from_nbt(&empty), None);
        assert!(!has_unparsable_soulbind(&empty));
    }

    #[test]
    fn wrong_holder_takes_damage_every_ten_ticks_unless_creative() {
        assert!(!should_hurt_wrong_holder(ALICE, ALICE, false, 0));
        assert!(!should_hurt_wrong_holder(ALICE, ALICE, false, 10));
        assert!(should_hurt_wrong_holder(ALICE, BOB, false, 0));
        assert!(should_hurt_wrong_holder(ALICE, BOB, false, 10));
        assert!(should_hurt_wrong_holder(ALICE, BOB, false, 20));
        assert!(!should_hurt_wrong_holder(ALICE, BOB, false, 1));
        assert!(!should_hurt_wrong_holder(ALICE, BOB, false, 9));
        assert!(!should_hurt_wrong_holder(ALICE, BOB, true, 0));
        assert!(!should_hurt_wrong_holder(ALICE, BOB, true, 10));
    }

    #[test]
    fn tooltip_lines_match_unbound_owner_and_wrong_player() {
        let unbound = tooltip_lines(None, Some(ALICE), None);
        assert_eq!(unbound, vec![Text::translate(KEY_UNBOUND, Vec::new())]);

        let own = tooltip_lines(Some(ALICE), Some(ALICE), Some("Alice"));
        assert_eq!(
            own,
            vec![Text::translate(KEY_SOULBOUND, vec![Text::literal("Alice")])]
        );

        let wrong_named = tooltip_lines(Some(ALICE), Some(BOB), Some("Alice"));
        assert_eq!(
            wrong_named,
            vec![
                Text::translate(KEY_SOULBOUND, vec![Text::literal("Alice")]),
                Text::translate(KEY_NOT_YOURS, Vec::new()),
            ]
        );

        let wrong_offline = tooltip_lines(Some(ALICE), Some(BOB), None);
        assert_eq!(
            wrong_offline,
            vec![
                Text::translate(KEY_SOULBOUND, vec![Text::literal(format_uuid(ALICE))]),
                Text::translate(KEY_NOT_YOURS, Vec::new()),
            ]
        );
    }

    #[test]
    fn relics_table_has_six_distinct_ids_and_all_soulbound_includes_dice() {
        let mut ids: Vec<_> = RELICS.into_iter().collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 6);
        assert!(RELICS.iter().all(|id| is_relic_id(id)));
        assert!(is_relic_id(DICE_ID));
        assert!(!is_relic_id("botania:mana_tablet"));
        assert_eq!(ALL_SOULBOUND.len(), 7);
    }

    #[test]
    fn custom_data_component_round_trips_soulbind_tag() {
        let formatted = format_uuid(ALICE);
        let nbt = compound(vec![(KEY_SOULBIND, Tag::String(formatted.as_str().into()))]);
        let encoded = CustomDataComponent.encode(nbt.clone());
        let decoded = CustomDataComponent.decode(&encoded).expect("compound");
        assert_eq!(read_soulbind_from_nbt(&decoded), Some(ALICE));
        assert_eq!(CustomDataComponent.decode(&Tag::Int(1)), None);
        assert_eq!(CustomDataComponent.id(), "minecraft:custom_data");
    }
}
