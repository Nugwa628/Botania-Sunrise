//! `botania:armor_upgrade`: shaped upgrade from manasteel to terrasteel armour preserving components (docs/slices/s10.md §7.4; lane s10-terra-armor).
use mod_api::{
    CraftingGrid, CraftingRecipeKind, ItemStack, LoopContext, Registrar, RegistrationContext,
};

use crate::module::BotaniaModule;

pub const SERIALIZER: &str = "armor_upgrade";

struct ArmorUpgradeStub;

impl CraftingRecipeKind for ArmorUpgradeStub {
    type Value = String;

    fn decode(&self, json: &str) -> Result<String, String> {
        Ok(json.to_owned())
    }

    fn write(&self, value: &String) -> Result<String, String> {
        Ok(value.clone())
    }

    fn matches(&self, _context: &dyn LoopContext, _value: &String, _grid: CraftingGrid) -> bool {
        false
    }

    fn assemble(
        &self,
        _context: &dyn LoopContext,
        _value: &String,
        _grid: CraftingGrid,
    ) -> Option<ItemStack> {
        None
    }
}

pub struct ArmorUpgradeModule;

impl BotaniaModule for ArmorUpgradeModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        r.register_crafting_recipe_serializer(SERIALIZER, ArmorUpgradeStub);
    }
}
