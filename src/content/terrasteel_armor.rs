//! Terrasteel armour set bonus: regeneration and mana dispatch (docs/slices/s10.md §7.4; lane s10-terra-armor).
use crate::module::BotaniaModule;

pub const HELMET_ID: &str = "botania:terrasteel_helmet";
pub const CHESTPLATE_ID: &str = "botania:terrasteel_chestplate";
pub const LEGGINGS_ID: &str = "botania:terrasteel_leggings";
pub const BOOTS_ID: &str = "botania:terrasteel_boots";

pub struct TerrasteelArmorModule;

impl BotaniaModule for TerrasteelArmorModule {}
