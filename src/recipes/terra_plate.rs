//! Terrestrial Agglomeration Plate recipes (`botania:terra_plate`; s6.md §6.3; lane s6-plate).
use mod_api::serde_json::Value;
use mod_api::{Ingredient, ItemStack, ReloadContext};

pub const TYPE: &str = "botania:terra_plate";

/// `botania:terra_plate` (`RecipeTerraPlate`).
pub struct TerraPlateRecipe {
    pub id: String,
    pub inputs: Vec<Ingredient>,
    pub mana: i32,
    pub output: ItemStack,
}

/// The file's fields in 26.3 spelling, before the host resolves them.
pub(crate) struct Raw;

impl Raw {
    pub(crate) fn parse(_: &Value) -> Result<Self, String> {
        Err("botania:terra_plate parser not yet implemented".into())
    }
}

pub(crate) fn check(json: &Value) -> Result<(), String> {
    Raw::parse(json).map(|_| ())
}

pub(crate) fn decode(_: &dyn ReloadContext, _: &str, _: &Value) -> Option<TerraPlateRecipe> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_parser_returns_error() {
        let json = mod_api::serde_json::json!({});
        assert!(Raw::parse(&json).is_err());
        assert!(check(&json).is_err());
    }
}
