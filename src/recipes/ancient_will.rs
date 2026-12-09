//! `botania:ancient_will_attach`: attaches an Ancient Will to a Terrasteel helmet (docs/slices/s10.md §7.4; lane s10-wills).
use mod_api::{
    CraftingGrid, CraftingRecipeKind, ItemKey, ItemStack, LoopContext, Registrar,
    RegistrationContext,
};

use crate::content::terrasteel_armor;
use crate::content::wills::{Will, Wills, WillsComponent};
use crate::module::BotaniaModule;

pub const SERIALIZER: &str = "ancient_will_attach";

/// What a grid holds that the recipe cares about: one helmet and one will, and nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cell {
    Helmet,
    Will(Will),
}

/// `AncientWillRecipe.matches`: exactly one will and one helmet, in any cells.
fn pair(cells: impl IntoIterator<Item = Option<Cell>>) -> Option<Will> {
    let (mut will, mut helmet) = (None, false);
    for cell in cells.into_iter().flatten() {
        match cell {
            Cell::Will(found) if will.is_none() => will = Some(found),
            Cell::Helmet if !helmet => helmet = true,
            _ => return None,
        }
    }
    will.filter(|_| helmet)
}

/// The recipe file's `type` and `category` only; the rest is the jar's code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attach;

const WRITTEN: &str = r#"{"category":"misc"}"#;

fn decode(json: &str) -> Result<Attach, String> {
    match mod_api::serde_json::from_str::<mod_api::serde_json::Value>(json) {
        Ok(value) if value.is_object() => Ok(Attach),
        Ok(_) => Err("recipe must be an object".to_owned()),
        Err(error) => Err(error.to_string()),
    }
}

struct AncientWillAttach {
    helmet: ItemKey,
    wills: [(Will, ItemKey); 6],
}

impl AncientWillAttach {
    fn cell(&self, stack: &ItemStack) -> Option<Cell> {
        let item = stack.item();
        if item == self.helmet {
            return Some(Cell::Helmet);
        }
        self.wills
            .iter()
            .find(|(_, key)| *key == item)
            .map(|(will, _)| Cell::Will(*will))
    }

    /// The helmet's cell index and the will to attach, when the grid is one helmet and one will it lacks.
    fn attachment(&self, grid: &CraftingGrid) -> Option<(usize, Will)> {
        let cells: Vec<Option<Cell>> = grid
            .cells
            .iter()
            .map(|slot| slot.as_ref().map(|stack| self.cell(stack)))
            .map(|slot| slot.flatten())
            .collect();
        if grid.cells.iter().flatten().count() != cells.iter().flatten().count() {
            return None;
        }
        let will = pair(cells.iter().copied())?;
        let index = cells.iter().position(|cell| *cell == Some(Cell::Helmet))?;
        let held = grid.cells[index]
            .as_ref()?
            .get(&WillsComponent)
            .unwrap_or_default();
        (!held.has(will)).then_some((index, will))
    }
}

impl CraftingRecipeKind for AncientWillAttach {
    type Value = Attach;

    fn decode(&self, json: &str) -> Result<Attach, String> {
        decode(json)
    }

    fn write(&self, _value: &Attach) -> Result<String, String> {
        Ok(WRITTEN.to_owned())
    }

    fn matches(&self, _context: &dyn LoopContext, _value: &Attach, grid: CraftingGrid) -> bool {
        self.attachment(&grid).is_some()
    }

    fn assemble(
        &self,
        _context: &dyn LoopContext,
        _value: &Attach,
        grid: CraftingGrid,
    ) -> Option<ItemStack> {
        let (index, will) = self.attachment(&grid)?;
        let mut helmet = grid.cells[index].clone()?;
        let held: Wills = helmet.get(&WillsComponent).unwrap_or_default();
        helmet.set(&WillsComponent, held.with(will)).ok()?;
        Some(helmet)
    }
}

pub struct AncientWillModule;

impl BotaniaModule for AncientWillModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let helmet = r.item_key(terrasteel_armor::HELMET_ID);
        let wills = Will::ALL.map(|will| (will, r.item_key(will.item_id())));
        r.register_crafting_recipe_serializer(SERIALIZER, AncientWillAttach { helmet, wills });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: Option<Cell> = Some(Cell::Helmet);
    const AHRIM: Option<Cell> = Some(Cell::Will(Will::Ahrim));
    const KARIL: Option<Cell> = Some(Cell::Will(Will::Karil));

    fn matched(cells: &[Option<Cell>]) -> Option<Will> {
        pair(cells.iter().copied())
    }

    #[test]
    fn the_serializer_id_is_the_jars() {
        assert_eq!(SERIALIZER, "ancient_will_attach");
    }

    #[test]
    fn a_helmet_and_a_will_match_in_either_order_and_any_cell() {
        assert_eq!(matched(&[H, AHRIM]), Some(Will::Ahrim));
        assert_eq!(matched(&[AHRIM, H]), Some(Will::Ahrim));
        assert_eq!(
            matched(&[None, None, KARIL, None, None, H, None, None, None]),
            Some(Will::Karil)
        );
    }

    #[test]
    fn every_will_matches_with_a_helmet() {
        for will in Will::ALL {
            assert_eq!(matched(&[H, Some(Cell::Will(will))]), Some(will));
        }
    }

    #[test]
    fn a_will_alone_or_a_helmet_alone_does_not_match() {
        assert_eq!(matched(&[AHRIM]), None);
        assert_eq!(matched(&[H]), None);
        assert_eq!(matched(&[None, None]), None);
        assert_eq!(matched(&[]), None);
    }

    #[test]
    fn two_wills_or_two_helmets_do_not_match() {
        assert_eq!(matched(&[H, AHRIM, KARIL]), None);
        assert_eq!(matched(&[H, AHRIM, AHRIM]), None);
        assert_eq!(matched(&[H, H, AHRIM]), None);
    }

    #[test]
    fn decode_accepts_the_jars_file_and_refuses_anything_else() {
        assert_eq!(decode(r#"{"category":"misc"}"#), Ok(Attach));
        assert_eq!(decode("{}"), Ok(Attach));
        assert!(decode("[]").is_err());
        assert!(decode("not json").is_err());
    }

    #[test]
    fn the_written_recipe_decodes_back() {
        assert_eq!(decode(WRITTEN), Ok(Attach));
    }
}
