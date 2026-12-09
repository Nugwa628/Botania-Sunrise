//! `botania:terra_pick_tipping`: combines a Terra Shatterer with an Elementium Pickaxe (docs/slices/s10.md §7.3; lane s10-terra-pick).
use mod_api::{
    CraftingGrid, CraftingRecipeKind, ItemStack, LoopContext, Registrar, RegistrationContext,
};

use crate::module::BotaniaModule;

pub const SERIALIZER: &str = "terra_pick_tipping";

struct TerraPickTippingStub;

impl CraftingRecipeKind for TerraPickTippingStub {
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

pub struct TerraPickTippingModule;

impl BotaniaModule for TerraPickTippingModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        r.register_crafting_recipe_serializer(SERIALIZER, TerraPickTippingStub);
    }
}
