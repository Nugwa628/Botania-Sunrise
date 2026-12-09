//! Recipe types and their machines; the coordinator adds each module's `mod` line and `MODULES` entry.
pub mod apothecary;
pub mod core;
pub mod daisy;
pub mod elven_trade;
pub mod infusion;
pub mod mana_upgrade;
pub mod orechid;
pub mod runic;
pub mod terra_plate;
pub mod twig_wand;

use crate::module::BotaniaModule;

pub const MODULES: &[&dyn BotaniaModule] = &[
    &core::RecipeCoreModule,
    &twig_wand::TwigWandModule,
    &mana_upgrade::ManaUpgradeModule,
];
