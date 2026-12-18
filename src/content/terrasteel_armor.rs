//! Terrasteel armour set bonus: regeneration and mana dispatch (docs/slices/s10.md §7.4; lane s10-terra-armor).
use mod_api::{
    InventoryTickEvent, ItemPart, ItemPlace, LivingRef, Registrar, RegistrationContext, ServerHost,
};

use crate::content::armor::{self, ArmorSet};
use crate::mana_item;
use crate::module::BotaniaModule;

pub const HELMET_ID: &str = "botania:terrasteel_helmet";
pub const CHESTPLATE_ID: &str = "botania:terrasteel_chestplate";
pub const LEGGINGS_ID: &str = "botania:terrasteel_leggings";
pub const BOOTS_ID: &str = "botania:terrasteel_boots";

/// Ticks between the set's one-point heals (`TerrasteelHelmItem.onArmorTick`, `tickCount % 80`).
const HEAL_PERIOD: i32 = 80;
/// Ticks between the set's mana dispatches (`tickCount % 10`).
const DISPATCH_PERIOD: i32 = 10;
/// Mana each dispatch hands to the wearer's mana items.
const DISPATCH_MANA: i32 = 10;
/// The food levels, exclusive of 0, below which the set heals (`food > 0 && food < 18`).
const HEAL_BELOW_FOOD: i32 = 18;

/// Whether the set heals the wearer this tick: hungry but not starved, hurt, on the heal beat.
fn regen_due(food: i32, hurt: bool, tick: i32) -> bool {
    food > 0 && food < HEAL_BELOW_FOOD && hurt && tick % HEAL_PERIOD == 0
}

/// Whether the set dispatches mana this tick.
fn dispatch_due(tick: i32) -> bool {
    tick % DISPATCH_PERIOD == 0
}

/// The helmet's worn-set bonuses (`TerrasteelHelmItem.m_6883_`): only the worn helmet ticks them.
struct HelmetPart;

#[mod_api::sunrise_part]
impl ItemPart for HelmetPart {
    fn inventory_tick(&self, host: &mut dyn ServerHost, event: &mut InventoryTickEvent<'_>) {
        let ItemPlace::PlayerSlot { player, slot } = event.place else {
            return;
        };
        if !mana_item::ARMOR_SLOTS.contains(slot) {
            return;
        }
        let Some(player) = host.player(*player) else {
            return;
        };
        if armor::pieces_worn(&*host, player, ArmorSet::Terrasteel) != 4 {
            return;
        }
        let Some(body) = player.body(&*host) else {
            return;
        };
        let entity = body.entity();
        let Some(tick) = entity.tick_count(&*host) else {
            return;
        };
        let living = LivingRef::new(entity);
        let hurt = living
            .health(&*host)
            .zip(living.max_health(&*host))
            .is_some_and(|(health, max)| health > 0.0 && health < max);
        let food = player.food(&*host).map_or(0, |food| food.level);
        if regen_due(food, hurt, tick) {
            living.heal(host, 1.0);
        }
        if dispatch_due(tick) {
            mana_item::dispatch_mana_exact(host, Some(event.place), player, DISPATCH_MANA, true);
        }
    }
}

pub struct TerrasteelArmorModule;

impl BotaniaModule for TerrasteelArmorModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let helmet = r.item_key(HELMET_ID);
        r.item_part(helmet, HelmetPart);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATA: &str = include_str!("../../content/s10-armor.toml");

    #[test]
    fn the_four_piece_ids_are_the_terrasteel_set_in_slot_order() {
        assert_eq!(
            [HELMET_ID, CHESTPLATE_ID, LEGGINGS_ID, BOOTS_ID],
            [
                "botania:terrasteel_helmet",
                "botania:terrasteel_chestplate",
                "botania:terrasteel_leggings",
                "botania:terrasteel_boots",
            ]
        );
    }

    #[test]
    fn a_hungry_hurt_wearer_heals_every_80th_tick() {
        assert!(regen_due(10, true, 0));
        assert!(regen_due(10, true, 80));
        assert!(regen_due(10, true, 160));
        assert!(!regen_due(10, true, 40));
        assert!(!regen_due(10, true, 79));
        assert!(!regen_due(10, true, 81));
    }

    #[test]
    fn food_must_be_between_1_and_17() {
        assert!(!regen_due(0, true, 80));
        assert!(regen_due(1, true, 80));
        assert!(regen_due(17, true, 80));
        assert!(!regen_due(18, true, 80));
        assert!(!regen_due(20, true, 80));
    }

    #[test]
    fn a_healthy_wearer_is_not_healed() {
        assert!(!regen_due(10, false, 80));
    }

    #[test]
    fn mana_is_dispatched_every_tenth_tick() {
        assert!(dispatch_due(0));
        assert!(dispatch_due(10));
        assert!(dispatch_due(80));
        assert!(!dispatch_due(1));
        assert!(!dispatch_due(15));
        assert!(!dispatch_due(99));
    }

    #[test]
    fn every_heal_tick_is_also_a_dispatch_tick() {
        assert!((0..2000).all(|tick| !regen_due(10, true, tick) || dispatch_due(tick)));
    }

    #[test]
    fn the_beats_and_amount_are_the_jars() {
        assert_eq!(HEAL_PERIOD, 80);
        assert_eq!(DISPATCH_PERIOD, 10);
        assert_eq!(DISPATCH_MANA, 10);
        assert_eq!(HEAL_BELOW_FOOD, 18);
    }

    /// The pieces' data in `content/s10-armor.toml`: (piece, max damage, defence, slot, knockback resistance).
    const PIECES: [(&str, i32, f32, &str, f32); 4] = [
        ("helmet", 374, 3.0, "head", 0.15),
        ("chestplate", 544, 8.0, "chest", 0.4),
        ("leggings", 510, 6.0, "legs", 0.3),
        ("boots", 442, 3.0, "feet", 0.15),
    ];

    fn block<'a>(toml: &'a str, piece: &str) -> &'a str {
        let header =
            format!("[authored.\"data/botania/sunrise/item/terrasteel_{piece}.json\".components]");
        let start = toml.find(&header).expect("piece block") + header.len();
        let rest = &toml[start..];
        &rest[..rest.find("\n[").unwrap_or(rest.len())]
    }

    #[test]
    fn durability_is_34_times_the_vanilla_base() {
        for (piece, durability, ..) in PIECES {
            let base = match piece {
                "helmet" => 11,
                "chestplate" => 16,
                "leggings" => 15,
                _ => 13,
            };
            assert_eq!(durability, 34 * base, "{piece}");
            assert!(
                block(DATA, piece).contains(&format!("\"minecraft:max_damage\" = {durability}\n")),
                "{piece}"
            );
        }
    }

    #[test]
    fn defence_is_3_8_6_3_head_to_feet() {
        for (piece, _, defence, slot, _) in PIECES {
            let line = format!(
                "type = \"minecraft:armor\", id = \"minecraft:armor.{piece}\", amount = {defence:?}, operation = \"add_value\", slot = \"{slot}\""
            );
            assert!(block(DATA, piece).contains(&line), "{piece}");
        }
        let total: f32 = PIECES.iter().map(|p| p.2).sum();
        assert_eq!(total, 20.0);
    }

    #[test]
    fn each_piece_resists_knockback_by_defence_over_20() {
        for (piece, _, defence, slot, resistance) in PIECES {
            assert_eq!(resistance, defence / 20.0, "{piece}");
            let line = format!(
                "type = \"minecraft:knockback_resistance\", id = \"minecraft:armor.{piece}\", amount = {resistance}, operation = \"add_value\", slot = \"{slot}\""
            );
            assert!(block(DATA, piece).contains(&line), "{piece}");
        }
    }

    #[test]
    fn toughness_enchantability_and_repair_are_the_materials() {
        for (piece, .., slot, _) in PIECES {
            let data = block(DATA, piece);
            assert!(
                data.contains("\"minecraft:enchantable\" = { value = 26 }"),
                "{piece}"
            );
            assert!(
                data.contains("items = \"#botania:terrasteel_ingots\""),
                "{piece}"
            );
            assert!(
                data.contains(&format!(
                    "slot = \"{slot}\", equip_sound = \"botania:equip_terrasteel\", asset_id = \"botania:terrasteel\""
                )),
                "{piece}"
            );
            assert!(
                data.contains(&format!(
                    "type = \"minecraft:armor_toughness\", id = \"minecraft:armor.{piece}\", amount = 3.0"
                )),
                "{piece}"
            );
        }
    }

    #[test]
    fn the_manifest_lists_the_pieces_in_every_registry() {
        for kind in ["items", "item_models"] {
            let line = DATA
                .lines()
                .find(|line| line.starts_with(&format!("{kind} = ")))
                .unwrap_or_else(|| panic!("no {kind}"));
            for piece in PIECES {
                assert!(
                    line.contains(&format!("\"terrasteel_{}\"", piece.0)),
                    "{kind} {}",
                    piece.0
                );
            }
        }
        for piece in PIECES {
            let recipe = format!(
                "{{ name = \"terrasteel_{}\", transform = \"copy\" }}",
                piece.0
            );
            assert!(DATA.contains(&recipe), "recipe {}", piece.0);
        }
    }

    #[test]
    fn the_manifest_names_the_set_texture_sound_and_lang() {
        assert!(DATA.contains("\"model/armor_terrasteel\""));
        assert!(DATA.contains("sounds = [\"equip_terrasteel\"]"));
        for key in [
            "botania.armorset.terrasteel.name",
            "botania.armorset.terrasteel.desc0",
            "botania.armorset.terrasteel.desc1",
            "botania.armorset.terrasteel.desc2",
            "botania.subtitle.equipTerrasteel",
        ] {
            assert!(DATA.contains(&format!("\"{key}\"")), "{key}");
        }
    }

    #[test]
    fn the_pieces_are_tagged_as_mana_users_and_by_slot() {
        assert!(DATA.contains("tag = \"botania:mana_using_items\""));
        for tag in [
            "minecraft:head_armor",
            "minecraft:chest_armor",
            "minecraft:leg_armor",
            "minecraft:foot_armor",
        ] {
            assert!(DATA.contains(&format!("tag = \"{tag}\"")), "{tag}");
        }
    }
}
