//! `botania:terra_pick_tipping`: combines a Terra Shatterer with an Elementium Pickaxe (docs/slices/s10.md §7.3; lane s10-terra-pick).
use mod_api::serde_json::{self, Value};
use mod_api::{
    CraftingGrid, CraftingRecipeKind, ItemKey, ItemStack, LoopContext, Registrar,
    RegistrationContext,
};

use crate::content::terra_tools::pick::{self, PickComponent};
use crate::module::BotaniaModule;

pub const SERIALIZER: &str = "terra_pick_tipping";
const ELEMENTIUM_PICK: &str = "botania:elementium_pickaxe";

/// What one non-empty cell of the grid is to the recipe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cell {
    /// A Terra Shatterer that is not tipped yet.
    Shatterer,
    /// An Elementium Pickaxe.
    Elementium,
    /// Anything else, which spoils the match.
    Other,
}

/// `TerraShattererTippingRecipe.matches`: exactly one untipped Shatterer and one Elementium Pickaxe, nothing else.
fn matches_cells(cells: impl IntoIterator<Item = Cell>) -> bool {
    let (mut shatterer, mut elementium) = (false, false);
    for cell in cells {
        match cell {
            Cell::Shatterer if !shatterer => shatterer = true,
            Cell::Elementium if !elementium => elementium = true,
            _ => return false,
        }
    }
    shatterer && elementium
}

fn decode_object(json: &str) -> Result<(), String> {
    match serde_json::from_str::<Value>(json).map_err(|e| e.to_string())? {
        Value::Object(_) => Ok(()),
        _ => Err("recipe must be an object".into()),
    }
}

struct TerraPickTipping {
    shatterer: ItemKey,
    elementium: ItemKey,
}

impl TerraPickTipping {
    fn classify(&self, stack: &ItemStack) -> Cell {
        let item = stack.item();
        if item == self.shatterer && !stack.get(&PickComponent).unwrap_or_default().tipped {
            Cell::Shatterer
        } else if item == self.elementium {
            Cell::Elementium
        } else {
            Cell::Other
        }
    }

    fn cells<'a>(&self, grid: &'a CraftingGrid) -> impl Iterator<Item = (&'a ItemStack, Cell)> {
        grid.cells
            .iter()
            .flatten()
            .map(|stack| (stack, self.classify(stack)))
    }
}

impl CraftingRecipeKind for TerraPickTipping {
    type Value = ();

    fn decode(&self, json: &str) -> Result<(), String> {
        decode_object(json)
    }

    fn write(&self, (): &()) -> Result<String, String> {
        Ok("{}".to_owned())
    }

    fn matches(&self, _: &dyn LoopContext, (): &(), grid: CraftingGrid) -> bool {
        matches_cells(self.cells(&grid).map(|(_, cell)| cell))
    }

    /// `assemble`: a copy of the Shatterer, tipped.
    fn assemble(&self, _: &dyn LoopContext, (): &(), grid: CraftingGrid) -> Option<ItemStack> {
        let (stack, _) = self
            .cells(&grid)
            .find(|(stack, _)| stack.item() == self.shatterer)?;
        let mut tipped = stack.clone();
        let state = pick::PickState {
            tipped: true,
            ..tipped.get(&PickComponent).unwrap_or_default()
        };
        tipped.set(&PickComponent, state).ok()?;
        Some(tipped)
    }
}

pub struct TerraPickTippingModule;

impl BotaniaModule for TerraPickTippingModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let recipe = TerraPickTipping {
            shatterer: r.item_key(pick::ID),
            elementium: r.item_key(ELEMENTIUM_PICK),
        };
        r.register_crafting_recipe_serializer(SERIALIZER, recipe);
    }
}

#[cfg(test)]
mod tests {
    use super::Cell::{Elementium, Other, Shatterer};
    use super::*;

    #[test]
    fn a_shatterer_and_an_elementium_pickaxe_match_in_any_order() {
        assert!(matches_cells([Shatterer, Elementium]));
        assert!(matches_cells([Elementium, Shatterer]));
    }

    #[test]
    fn a_lone_tool_does_not_match() {
        assert!(!matches_cells([Shatterer]));
        assert!(!matches_cells([Elementium]));
        assert!(!matches_cells([]));
    }

    #[test]
    fn a_second_copy_or_any_other_item_spoils_the_match() {
        assert!(!matches_cells([Shatterer, Shatterer, Elementium]));
        assert!(!matches_cells([Shatterer, Elementium, Elementium]));
        assert!(!matches_cells([Shatterer, Elementium, Other]));
        assert!(!matches_cells([Other, Shatterer, Elementium]));
        assert!(!matches_cells([Shatterer, Other]));
    }

    #[test]
    fn the_jar_file_names_no_ingredients() {
        let jar = crate::recipes::core::tests::jar_json(
            "data/botania/recipes/dynamic/terra_pick_tipping.json",
        );
        assert_eq!(jar["type"], "botania:terra_pick_tipping");
        assert!(jar.get("ingredients").is_none() && jar.get("pattern").is_none());
    }

    #[test]
    fn decode_takes_an_object_only() {
        assert_eq!(decode_object(r#"{"category":"equipment"}"#), Ok(()));
        assert_eq!(decode_object("{}"), Ok(()));
        assert!(decode_object("[]").is_err());
        assert!(decode_object("not json").is_err());
    }
}
