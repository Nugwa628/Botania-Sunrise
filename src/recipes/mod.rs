//! Recipe types and their machines; the coordinator adds each module's `mod` line and `MODULES` entry.
pub mod ancient_will;
pub mod apothecary;
pub mod armor_upgrade;
pub mod core;
pub mod daisy;
pub mod elven_trade;
pub mod infusion;
pub mod mana_upgrade;
pub mod orechid;
pub mod runic;
pub mod terra_pick_tipping;
pub mod terra_plate;
pub mod twig_wand;

use crate::module::BotaniaModule;

pub const MODULES: &[&dyn BotaniaModule] = &[
    &core::RecipeCoreModule,
    &twig_wand::TwigWandModule,
    &mana_upgrade::ManaUpgradeModule,
    &armor_upgrade::ArmorUpgradeModule,
    &ancient_will::AncientWillModule,
    &terra_pick_tipping::TerraPickTippingModule,
];
