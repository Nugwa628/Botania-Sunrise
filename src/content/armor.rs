//! Manasteel, Manaweave and Elementium armour: mana repair and wear, set discount and set tooltip (docs/slices/s7.md §8.1–8.3, s8.md §5.5).
use std::sync::OnceLock;

use mod_api::text::TextStyle;
use mod_api::{
    ClientHost, DamageItemEvent, EquipmentSlot, Flow, Host, HostTransaction, InventoryTickEvent,
    ItemKey, ItemPart, ItemPlace, LivingRef, PlayerRef, Registrar, RegistrationContext, ServerHost,
    Text, TooltipEvent,
};

use crate::mana_item;
use crate::module::BotaniaModule;

/// The armour slots in the order upstream lists a set: head, chest, legs, feet.
const SLOTS: [EquipmentSlot; 4] = [
    EquipmentSlot::Head,
    EquipmentSlot::Chest,
    EquipmentSlot::Legs,
    EquipmentSlot::Feet,
];

const HEAD_SLOT: i32 = mana_item::ARMOR_SLOTS[3];

/// The id of the set piece worn in each of [`SLOTS`], `None` for anything else.
type Worn = [Option<&'static str>; 4];

static PIECES: OnceLock<Vec<(ItemKey, &'static str)>> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArmorSet {
    Manasteel,
    Manaweave,
    Elementium,
    Terrasteel,
}

impl ArmorSet {
    const ALL: [Self; 4] = [
        Self::Manasteel,
        Self::Manaweave,
        Self::Elementium,
        Self::Terrasteel,
    ];

    /// The set's item ids, in [`SLOTS`] order.
    const fn pieces(self) -> [&'static str; 4] {
        match self {
            Self::Manasteel => [
                "botania:manasteel_helmet",
                "botania:manasteel_chestplate",
                "botania:manasteel_leggings",
                "botania:manasteel_boots",
            ],
            Self::Manaweave => [
                "botania:manaweave_helmet",
                "botania:manaweave_chestplate",
                "botania:manaweave_leggings",
                "botania:manaweave_boots",
            ],
            Self::Elementium => [
                "botania:elementium_helmet",
                "botania:elementium_chestplate",
                "botania:elementium_leggings",
                "botania:elementium_boots",
            ],
            Self::Terrasteel => [
                "botania:terrasteel_helmet",
                "botania:terrasteel_chestplate",
                "botania:terrasteel_leggings",
                "botania:terrasteel_boots",
            ],
        }
    }

    /// `getManaPerDamage`.
    const fn mana_per_damage(self) -> i32 {
        match self {
            Self::Manasteel | Self::Elementium | Self::Terrasteel => 70,
            Self::Manaweave => 30,
        }
    }

    /// `getDiscount` of the set's helmet while the whole set is worn.
    const fn discount(self) -> f32 {
        match self {
            Self::Manasteel | Self::Elementium => 0.1,
            Self::Manaweave => 0.4,
            Self::Terrasteel => 0.2,
        }
    }

    const fn name_key(self) -> &'static str {
        match self {
            Self::Manasteel => "botania.armorset.manasteel.name",
            Self::Manaweave => "botania.armorset.manaweave.name",
            Self::Elementium => "botania.armorset.elementium.name",
            Self::Terrasteel => "botania.armorset.terrasteel.name",
        }
    }

    const fn description_keys(self) -> &'static [&'static str] {
        match self {
            Self::Manasteel => &["botania.armorset.manasteel.desc"],
            Self::Manaweave => &[
                "botania.armorset.manaweave.desc0",
                "botania.armorset.manaweave.desc1",
            ],
            Self::Elementium => &["botania.armorset.elementium.desc"],
            Self::Terrasteel => &[
                "botania.armorset.terrasteel.desc0",
                "botania.armorset.terrasteel.desc1",
                "botania.armorset.terrasteel.desc2",
            ],
        }
    }

    fn pieces_worn(self, worn: &Worn) -> usize {
        self.pieces()
            .into_iter()
            .zip(worn)
            .filter(|(piece, worn)| **worn == Some(*piece))
            .count()
    }
}

fn worn_by(host: &dyn Host, player: PlayerRef) -> Worn {
    let Some(body) = player.body(host) else {
        return [None; 4];
    };
    let living = LivingRef::new(body.entity());
    SLOTS.map(|slot| {
        let item = living.with_equipment(host, slot, |stack| stack.item())?;
        PIECES
            .get()?
            .iter()
            .find_map(|(key, id)| (*key == item).then_some(*id))
    })
}

fn set_discount(worn: &Worn) -> f32 {
    ArmorSet::ALL
        .into_iter()
        .find(|set| set.pieces_worn(worn) == SLOTS.len())
        .map_or(0.0, ArmorSet::discount)
}

/// How many pieces of `set` `player` is wearing (0..=4).
#[must_use]
pub fn pieces_worn(host: &dyn Host, player: PlayerRef, set: ArmorSet) -> usize {
    set.pieces_worn(&worn_by(host, player))
}

/// Armour set mana discount contributed by the `ItemPlace::PlayerSlot` armour `slot`: only the helmet's gives one.
#[must_use]
pub fn discount(host: &dyn Host, player: PlayerRef, slot: i32) -> f32 {
    if slot != HEAD_SLOT {
        return 0.0;
    }
    set_discount(&worn_by(host, player))
}

fn colored(text: Text, color: &str) -> Text {
    let mut style = TextStyle::default();
    style.color = Some(color.into());
    text.with_style(style)
}

fn translated(key: &str) -> Text {
    Text::translate(key, Vec::new())
}

/// `TooltipHandler.addOnShift` around `ManasteelArmorItem.addInformationAfterShift` (`Armor:89–106`).
fn tooltip_lines(set: ArmorSet, worn: &Worn, shift: bool) -> Vec<Text> {
    if !shift {
        let key = colored(Text::literal("SHIFT"), "aqua");
        return vec![colored(
            Text::translate("botaniamisc.shiftinfo", vec![key]),
            "gray",
        )];
    }
    let count = format!(" ({}/{})", set.pieces_worn(worn), SLOTS.len());
    let name = translated(set.name_key()).append(Text::literal(count));
    let mut lines = vec![
        translated("botaniamisc.armorset")
            .append(Text::literal(" "))
            .append(colored(name, "gray")),
    ];
    lines.extend(
        set.description_keys()
            .iter()
            .map(|key| colored(translated(key), "gray")),
    );
    lines.extend(set.pieces().into_iter().zip(worn).map(|(piece, worn)| {
        let color = if *worn == Some(piece) {
            "green"
        } else {
            "gray"
        };
        let name = translated(&format!("item.{}", piece.replace(':', ".")));
        colored(Text::literal(" - ").append(name), color)
    }));
    lines
}

struct ArmorPart(ArmorSet);

#[mod_api::sunrise_part]
impl ItemPart for ArmorPart {
    /// `inventoryTick` (`Armor:61–66`): any carried slot, worn or not, repairs 1 point for twice the wear cost.
    fn inventory_tick(&self, host: &mut dyn ServerHost, event: &mut InventoryTickEvent<'_>) {
        let owner = match event.place {
            ItemPlace::PlayerSlot { player, .. } | ItemPlace::PlayerHand { player, .. } => *player,
            _ => return,
        };
        let place = event.place;
        let Some(damage) = place
            .with_stack(host, |stack| stack.damage())
            .filter(|damage| *damage > 0)
        else {
            return;
        };
        let Some(player) = host.player(owner) else {
            return;
        };
        let cost = 2 * self.0.mana_per_damage();
        if !mana_item::request_mana_exact(host, Some(place), player, cost, true) {
            return;
        }
        let _ = host
            .transaction(|host, tx| place.edit(host, tx, |editor| editor.set_damage(damage - 1)));
    }

    /// `damageItem` (`Armor:70`): mana pays for the wear it can, the rest lands.
    fn damage_item(&self, host: &mut dyn ServerHost, event: &mut DamageItemEvent<'_>) -> Flow {
        event.amount = mana_item::tool_damage(
            host,
            event.stack,
            event.entity,
            event.amount,
            self.0.mana_per_damage(),
        );
        Flow::Continue
    }

    fn tooltip(&self, host: &dyn ClientHost, event: &mut TooltipEvent<'_, '_>) {
        let worn = host
            .player(event.context.player)
            .map_or_else(Worn::default, |player| worn_by(host, player));
        for line in tooltip_lines(self.0, &worn, host.modifiers().shift()) {
            let _ = event.lines.push((line, u32::MAX));
        }
    }
}

/// The twelve Manasteel, Manaweave and Elementium armour pieces.
pub struct ArmorModule;

impl BotaniaModule for ArmorModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let mut pieces = Vec::new();
        for set in ArmorSet::ALL {
            for id in set.pieces() {
                let item = r.item_key(id);
                r.item_part(item, ArmorPart(set));
                pieces.push((item, id));
            }
        }
        let _ = PIECES.set(pieces);
    }
}

#[cfg(test)]
mod tests {
    use mod_api::text::TextContent;

    use super::*;

    fn full(set: ArmorSet) -> Worn {
        set.pieces().map(Some)
    }

    fn key(text: &Text) -> &str {
        match &text.content {
            TextContent::Translatable { key, .. } => key,
            other => panic!("not a translation: {other:?}"),
        }
    }

    fn color(text: &Text) -> Option<&str> {
        text.style.color.as_deref()
    }

    #[test]
    fn wear_costs_70_and_30_mana_per_point() {
        assert_eq!(ArmorSet::Manasteel.mana_per_damage(), 70);
        assert_eq!(ArmorSet::Manaweave.mana_per_damage(), 30);
    }

    #[test]
    fn full_sets_discount_tools_by_10_and_40_percent() {
        let steel = set_discount(&full(ArmorSet::Manasteel));
        let weave = set_discount(&full(ArmorSet::Manaweave));
        assert_eq!(mana_item::discount_for_tool(60, steel), 54);
        assert_eq!(mana_item::discount_for_tool(60, weave), 36);
        assert_eq!(mana_item::discount_for_tool(70, steel), 63);
        assert_eq!(mana_item::discount_for_tool(30, weave), 18);
    }

    #[test]
    fn an_incomplete_mixed_or_misplaced_set_gives_no_discount() {
        assert_eq!(set_discount(&Worn::default()), 0.0);
        for slot in 0..SLOTS.len() {
            let mut worn = full(ArmorSet::Manaweave);
            worn[slot] = None;
            assert_eq!(set_discount(&worn), 0.0);
            worn[slot] = full(ArmorSet::Manasteel)[slot];
            assert_eq!(set_discount(&worn), 0.0);
        }
        let mut swapped = full(ArmorSet::Manasteel);
        swapped.swap(0, 3);
        assert_eq!(set_discount(&swapped), 0.0);
        assert_eq!(ArmorSet::Manasteel.pieces_worn(&swapped), 2);
    }

    #[test]
    fn only_the_helmet_slot_is_slot_103() {
        assert_eq!(HEAD_SLOT, 103);
        assert_eq!(SLOTS[0], EquipmentSlot::Head);
    }

    #[test]
    fn without_shift_the_tooltip_only_says_to_hold_it() {
        let lines = tooltip_lines(ArmorSet::Manasteel, &full(ArmorSet::Manasteel), false);
        assert_eq!(lines.len(), 1);
        assert_eq!(key(&lines[0]), "botaniamisc.shiftinfo");
        assert_eq!(color(&lines[0]), Some("gray"));
    }

    #[test]
    fn with_shift_the_tooltip_counts_and_colours_the_worn_pieces() {
        let mut worn = full(ArmorSet::Manaweave);
        worn[1] = Some("botania:manasteel_chestplate");
        let lines = tooltip_lines(ArmorSet::Manaweave, &worn, true);
        assert_eq!(lines.len(), 7);
        assert_eq!(key(&lines[0]), "botaniamisc.armorset");
        let name = &lines[0].children[1];
        assert_eq!(key(name), "botania.armorset.manaweave.name");
        assert_eq!(color(name), Some("gray"));
        assert_eq!(name.children[0], Text::literal(" (3/4)"));
        assert_eq!(key(&lines[1]), "botania.armorset.manaweave.desc0");
        assert_eq!(key(&lines[2]), "botania.armorset.manaweave.desc1");
        let pieces: Vec<_> = lines[3..]
            .iter()
            .map(|line| (key(&line.children[0]), color(line)))
            .collect();
        assert_eq!(
            pieces,
            [
                ("item.botania.manaweave_helmet", Some("green")),
                ("item.botania.manaweave_chestplate", Some("gray")),
                ("item.botania.manaweave_leggings", Some("green")),
                ("item.botania.manaweave_boots", Some("green")),
            ]
        );
    }

    #[test]
    fn the_manasteel_tooltip_has_one_description_line() {
        let lines = tooltip_lines(ArmorSet::Manasteel, &Worn::default(), true);
        assert_eq!(lines.len(), 6);
        assert_eq!(key(&lines[1]), "botania.armorset.manasteel.desc");
        assert_eq!(lines[0].children[1].children[0], Text::literal(" (0/4)"));
    }

    #[test]
    fn every_set_registers_its_four_distinct_pieces() {
        let mut ids: Vec<_> = ArmorSet::ALL
            .into_iter()
            .flat_map(ArmorSet::pieces)
            .collect();
        assert_eq!(ids.len(), 16);
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 16);
        assert!(ids.iter().all(|id| id.starts_with("botania:")));
    }

    #[test]
    fn elementium_pieces_are_in_slot_order() {
        assert_eq!(
            ArmorSet::Elementium.pieces(),
            [
                "botania:elementium_helmet",
                "botania:elementium_chestplate",
                "botania:elementium_leggings",
                "botania:elementium_boots",
            ]
        );
    }

    #[test]
    fn elementium_wears_like_manasteel_and_discounts_tools_by_10_percent() {
        assert_eq!(ArmorSet::Elementium.mana_per_damage(), 70);
        let discount = set_discount(&full(ArmorSet::Elementium));
        assert_eq!(discount, 0.1);
        assert_eq!(mana_item::discount_for_tool(60, discount), 54);
    }

    #[test]
    fn a_partial_or_mixed_elementium_set_gives_no_discount() {
        for slot in 0..SLOTS.len() {
            let mut worn = full(ArmorSet::Elementium);
            worn[slot] = None;
            assert_eq!(set_discount(&worn), 0.0);
            worn[slot] = full(ArmorSet::Manasteel)[slot];
            assert_eq!(set_discount(&worn), 0.0);
            assert_eq!(ArmorSet::Elementium.pieces_worn(&worn), 3);
        }
    }

    #[test]
    fn the_elementium_tooltip_names_the_blessing_and_counts_pieces() {
        let mut worn = Worn::default();
        worn[0] = Some("botania:elementium_helmet");
        worn[3] = Some("botania:elementium_boots");
        let lines = tooltip_lines(ArmorSet::Elementium, &worn, true);
        assert_eq!(lines.len(), 6);
        let name = &lines[0].children[1];
        assert_eq!(key(name), "botania.armorset.elementium.name");
        assert_eq!(name.children[0], Text::literal(" (2/4)"));
        assert_eq!(key(&lines[1]), "botania.armorset.elementium.desc");
        let pieces: Vec<_> = lines[2..]
            .iter()
            .map(|line| (key(&line.children[0]), color(line)))
            .collect();
        assert_eq!(
            pieces,
            [
                ("item.botania.elementium_helmet", Some("green")),
                ("item.botania.elementium_chestplate", Some("gray")),
                ("item.botania.elementium_leggings", Some("gray")),
                ("item.botania.elementium_boots", Some("green")),
            ]
        );
    }

    /// The pieces' data in `content/s8-armor.toml`: (item, max damage, defence, pixie chance, slot, modifier id suffix).
    const ELEMENTIUM_DATA: [(&str, i32, f32, f32, &str, &str); 4] = [
        ("helmet", 198, 2.0, 0.11, "head", "head"),
        ("chestplate", 288, 6.0, 0.17, "chest", "chest"),
        ("leggings", 270, 5.0, 0.15, "legs", "legs"),
        ("boots", 234, 2.0, 0.09, "feet", "feet"),
    ];

    fn piece_block(toml: &str, piece: &str) -> String {
        let header =
            format!("[authored.\"data/botania/sunrise/item/elementium_{piece}.json\".components]");
        let start = toml.find(&header).expect("piece block");
        let rest = &toml[start + header.len()..];
        rest[..rest.find("\n[").unwrap_or(rest.len())].to_owned()
    }

    #[test]
    fn the_data_matches_the_jar_armor_material_and_pixie_modifiers() {
        let toml = include_str!("../../content/s8-armor.toml");
        for (piece, durability, defence, pixie, slot, id) in ELEMENTIUM_DATA {
            let block = piece_block(toml, piece);
            assert!(
                block.contains(&format!("\"minecraft:max_damage\" = {durability}\n")),
                "{piece}"
            );
            assert!(
                block.contains("\"minecraft:enchantable\" = { value = 18 }"),
                "{piece}"
            );
            assert!(
                block.contains("items = \"#botania:elementium_ingots\""),
                "{piece}"
            );
            assert!(
                block.contains(&format!(
                    "slot = \"{slot}\", equip_sound = \"botania:equip_elementium\""
                )),
                "{piece}"
            );
            assert!(block.contains(&format!("type = \"minecraft:armor\", id = \"minecraft:armor.{piece}\", amount = {defence:?}")), "{piece}");
            let modifier = format!(
                "type = \"botania:pixie_spawn_chance\", id = \"botania:pixie_spawn_chance/{id}\", amount = {pixie}, operation = \"add_value\", slot = \"{slot}\""
            );
            assert!(block.contains(&modifier), "{piece}");
        }
    }

    #[test]
    fn the_pixie_chances_of_a_full_set_add_up_to_52_percent() {
        let total: f32 = ELEMENTIUM_DATA.iter().map(|data| data.3).sum();
        assert!((total - 0.52).abs() < 1e-6);
    }
}
