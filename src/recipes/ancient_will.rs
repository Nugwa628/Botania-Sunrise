//! `botania:ancient_will_attach`: attaches an Ancient Will to a Terrasteel helmet (docs/slices/s10.md §7.4; lane s10-wills).
use mod_api::{
    CraftingGrid, CraftingRecipeKind, ItemStack, LoopContext, Registrar, RegistrationContext,
};

use crate::module::BotaniaModule;

pub const SERIALIZER: &str = "ancient_will_attach";

struct AncientWillStub;

impl CraftingRecipeKind for AncientWillStub {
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

pub struct AncientWillModule;

impl BotaniaModule for AncientWillModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        r.register_crafting_recipe_serializer(SERIALIZER, AncientWillStub);
    }
}
