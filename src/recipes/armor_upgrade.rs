//! `botania:armor_upgrade`: shaped upgrade from manasteel to terrasteel armour preserving components (docs/slices/s10.md §7.4; lane s10-terra-armor).
use mod_api::serde_json::{self, Map, Value, json};
use mod_api::{
    CraftingGrid, CraftingRecipeKind, ItemKey, ItemStack, LoopContext, Registrar,
    RegistrationContext, TagKey,
};

use crate::module::BotaniaModule;

pub const SERIALIZER: &str = "armor_upgrade";

const TWIG: &str = "botania:livingwood_twig";
const TERRASTEEL_INGOTS: &str = "botania:terrasteel_ingots";
const DAMAGE: &str = "minecraft:damage";
/// The upgraded pieces in slot order: helmet, chestplate, leggings, boots.
const MANASTEEL: [&str; 4] = [
    "botania:manasteel_helmet",
    "botania:manasteel_chestplate",
    "botania:manasteel_leggings",
    "botania:manasteel_boots",
];
const TERRASTEEL: [&str; 4] = [
    "botania:terrasteel_helmet",
    "botania:terrasteel_chestplate",
    "botania:terrasteel_leggings",
    "botania:terrasteel_boots",
];
const RUNES: [&str; 4] = [
    "botania:rune_spring",
    "botania:rune_summer",
    "botania:rune_autumn",
    "botania:rune_winter",
];

// `decode` cannot resolve an id to a key, so the ingredients are the closed set the jar's four recipes name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Input {
    Twig,
    TerrasteelIngots,
    Rune(usize),
    Manasteel(usize),
}

impl Input {
    fn id(self) -> String {
        match self {
            Self::Twig => TWIG.into(),
            Self::TerrasteelIngots => format!("#{TERRASTEEL_INGOTS}"),
            Self::Rune(i) => RUNES[i].into(),
            Self::Manasteel(i) => MANASTEEL[i].into(),
        }
    }

    fn all() -> impl Iterator<Item = Self> {
        [Self::Twig, Self::TerrasteelIngots]
            .into_iter()
            .chain((0..4).map(Self::Rune))
            .chain((0..4).map(Self::Manasteel))
    }

    fn parse(json: &Value) -> Result<Self, String> {
        let name = match json {
            Value::String(name) => name.clone(),
            Value::Object(object) => match (object.get("item"), object.get("tag")) {
                (Some(Value::String(item)), None) => item.clone(),
                (None, Some(Value::String(tag))) => format!("#{tag}"),
                _ => return Err("ingredient must name one item or one tag".into()),
            },
            _ => return Err("ingredient must be a string or an object".into()),
        };
        Self::all()
            .find(|input| input.id() == name)
            .ok_or_else(|| format!("ingredient {name} is not supported"))
    }
}

/// A shaped recipe: a trimmed pattern and the terrasteel piece (an index into [`TERRASTEEL`]) it makes.
#[derive(Debug, PartialEq, Eq)]
pub struct Recipe {
    width: usize,
    height: usize,
    cells: Vec<Option<Input>>,
    result: usize,
}

/// The bounding box of a row-major grid's occupied cells: its width, height and cells.
fn trimmed<T: Copy>(width: usize, cells: &[Option<T>]) -> Option<(usize, usize, Vec<Option<T>>)> {
    let used = || {
        cells
            .iter()
            .enumerate()
            .filter(|(_, cell)| cell.is_some())
            .map(|(i, _)| (i % width, i / width))
    };
    let left = used().map(|(x, _)| x).min()?;
    let right = used().map(|(x, _)| x).max()?;
    let top = used().map(|(_, y)| y).min()?;
    let bottom = used().map(|(_, y)| y).max()?;
    let inside = (top..=bottom)
        .flat_map(|y| (left..=right).map(move |x| cells[y * width + x]))
        .collect();
    Some((right - left + 1, bottom - top + 1, inside))
}

impl Recipe {
    fn parse(recipe: &Value) -> Result<Self, String> {
        let keys = recipe
            .get("key")
            .and_then(Value::as_object)
            .ok_or("recipe has no key")?;
        let rows: Vec<&str> = recipe
            .get("pattern")
            .and_then(Value::as_array)
            .ok_or("recipe has no pattern")?
            .iter()
            .map(|row| row.as_str().ok_or("pattern rows must be strings"))
            .collect::<Result<_, _>>()?;
        let width = rows.first().map_or(0, |row| row.chars().count());
        if rows.len() > 3 || width > 3 || rows.iter().any(|row| row.chars().count() != width) {
            return Err("pattern must be at most 3 equal rows of at most 3 cells".into());
        }
        let cells = rows
            .iter()
            .flat_map(|row| row.chars())
            .map(|symbol| match symbol {
                ' ' => Ok(None),
                _ => keys
                    .get(&symbol.to_string())
                    .ok_or_else(|| format!("pattern symbol {symbol} has no key"))
                    .and_then(Input::parse)
                    .map(Some),
            })
            .collect::<Result<Vec<_>, String>>()?;
        let (width, height, cells) = trimmed(width, &cells).ok_or("pattern is empty")?;
        Ok(Self {
            width,
            height,
            cells,
            result: parse_result(recipe)?,
        })
    }

    fn to_json(&self) -> Value {
        let mut keys = Map::new();
        let mut symbols: Vec<Input> = Vec::new();
        let rows: Vec<String> = self
            .cells
            .chunks(self.width)
            .map(|row| {
                row.iter()
                    .map(|cell| {
                        cell.map_or(' ', |input| {
                            let at = symbols.iter().position(|seen| *seen == input);
                            let at = at.unwrap_or_else(|| {
                                symbols.push(input);
                                symbols.len() - 1
                            });
                            let symbol = char::from(b'A' + at as u8);
                            keys.insert(symbol.to_string(), json!(input.id()));
                            symbol
                        })
                    })
                    .collect()
            })
            .collect();
        json!({ "key": keys, "pattern": rows, "result": { "id": TERRASTEEL[self.result] } })
    }

    /// `ShapedRecipe.matches`: the pattern anywhere in the grid, as written or mirrored, with every other cell empty.
    fn matches<S: Copy>(
        &self,
        grid_width: usize,
        grid: &[Option<S>],
        accepts: impl Fn(Input, S) -> bool,
    ) -> bool {
        let grid_height = grid.len().checked_div(grid_width).unwrap_or(0);
        if self.width > grid_width || self.height > grid_height {
            return false;
        }
        (0..=grid_width - self.width).any(|left| {
            (0..=grid_height - self.height).any(|top| {
                [false, true]
                    .into_iter()
                    .any(|mirrored| self.fits_at(grid_width, grid, left, top, mirrored, &accepts))
            })
        })
    }

    fn fits_at<S: Copy>(
        &self,
        grid_width: usize,
        grid: &[Option<S>],
        left: usize,
        top: usize,
        mirrored: bool,
        accepts: &impl Fn(Input, S) -> bool,
    ) -> bool {
        grid.iter().enumerate().all(|(i, got)| {
            let (x, y) = (i % grid_width, i / grid_width);
            let inside = x >= left && x < left + self.width && y >= top && y < top + self.height;
            if !inside {
                return got.is_none();
            }
            let column = if mirrored {
                self.width - 1 - (x - left)
            } else {
                x - left
            };
            match (self.cells[(y - top) * self.width + column], got) {
                (None, None) => true,
                (Some(input), Some(stack)) => accepts(input, *stack),
                _ => false,
            }
        })
    }
}

fn parse_result(recipe: &Value) -> Result<usize, String> {
    let result = recipe.get("result").ok_or("recipe has no result")?;
    if result.get("count").is_some_and(|count| *count != 1) {
        return Err("result count must be 1".into());
    }
    let id = result
        .get("id")
        .or_else(|| result.get("item"))
        .and_then(Value::as_str)
        .ok_or("result has no item")?;
    TERRASTEEL
        .iter()
        .position(|piece| *piece == id)
        .ok_or_else(|| format!("result {id} is not supported"))
}

/// The keys the recipe matches and assembles with, resolved at registration.
struct ArmorUpgrade {
    twig: ItemKey,
    terrasteel_ingots: TagKey<ItemKey>,
    runes: [ItemKey; 4],
    manasteel: [ItemKey; 4],
    terrasteel: [ItemKey; 4],
}

impl ArmorUpgrade {
    fn resolve(r: &mut dyn Registrar) -> Self {
        Self {
            twig: r.item_key(TWIG),
            terrasteel_ingots: r.tag_key(TERRASTEEL_INGOTS).typed(),
            runes: RUNES.map(|id| r.item_key(id)),
            manasteel: MANASTEEL.map(|id| r.item_key(id)),
            terrasteel: TERRASTEEL.map(|id| r.item_key(id)),
        }
    }

    fn accepts(&self, context: &dyn LoopContext, input: Input, stack: &ItemStack) -> bool {
        let item = stack.item();
        match input {
            Input::Twig => item == self.twig,
            Input::TerrasteelIngots => {
                context.is_in_tag(item, self.terrasteel_ingots) == Some(true)
            }
            Input::Rune(i) => item == self.runes[i],
            Input::Manasteel(i) => item == self.manasteel[i],
        }
    }

    fn fits(&self, context: &dyn LoopContext, value: &Recipe, grid: &CraftingGrid) -> bool {
        let cells: Vec<Option<&ItemStack>> = grid.cells.iter().map(Option::as_ref).collect();
        value.matches(grid.width as usize, &cells, |input, stack| {
            self.accepts(context, input, stack)
        })
    }
}

/// `ArmorUpgradeRecipe.assemble`: the result takes the first manasteel piece's components, enchantments, damage and name with them.
fn carry_components(from: &ItemStack, into: &mut ItemStack) -> Option<()> {
    if let Some(patch) = from.components() {
        into.apply_components(patch.as_nbt()).ok()?;
    }
    into.copy_component_from(from, DAMAGE);
    Some(())
}

impl CraftingRecipeKind for ArmorUpgrade {
    type Value = Recipe;

    fn decode(&self, json: &str) -> Result<Recipe, String> {
        Recipe::parse(&serde_json::from_str(json).map_err(|e| e.to_string())?)
    }

    fn write(&self, value: &Recipe) -> Result<String, String> {
        Ok(value.to_json().to_string())
    }

    fn matches(&self, context: &dyn LoopContext, value: &Recipe, grid: CraftingGrid) -> bool {
        self.fits(context, value, &grid)
    }

    fn assemble(
        &self,
        context: &dyn LoopContext,
        value: &Recipe,
        grid: CraftingGrid,
    ) -> Option<ItemStack> {
        if !self.fits(context, value, &grid) {
            return None;
        }
        let mut result = ItemStack::of(self.terrasteel[value.result]);
        let source = grid
            .cells
            .iter()
            .flatten()
            .find(|stack| self.manasteel.contains(&stack.item()))?;
        carry_components(source, &mut result)?;
        Some(result)
    }
}

pub struct ArmorUpgradeModule;

impl BotaniaModule for ArmorUpgradeModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let kind = ArmorUpgrade::resolve(r);
        r.register_crafting_recipe_serializer(SERIALIZER, kind);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upgrade(piece: usize) -> Value {
        let tags = ["spring", "summer", "autumn", "winter"];
        json!({
            "category": "equipment",
            "key": {
                "A": { "item": MANASTEEL[piece] },
                "R": { "item": format!("botania:rune_{}", tags[piece]) },
                "S": { "tag": TERRASTEEL_INGOTS },
                "T": { "item": TWIG },
            },
            "pattern": ["TRT", "SAS", " S "],
            "result": { "item": TERRASTEEL[piece] },
            "show_notification": true,
        })
    }

    fn recipe(piece: usize) -> Recipe {
        Recipe::parse(&upgrade(piece)).unwrap()
    }

    /// The pattern's cells as inputs, row-major in a 3x3 grid.
    fn full_grid(piece: usize) -> Vec<Option<Input>> {
        let t = Some(Input::Twig);
        let s = Some(Input::TerrasteelIngots);
        let r = Some(Input::Rune(piece));
        let a = Some(Input::Manasteel(piece));
        vec![t, r, t, s, a, s, None, s, None]
    }

    fn same(want: Input, got: Input) -> bool {
        want == got
    }

    #[test]
    fn the_serializer_is_armor_upgrade() {
        assert_eq!(SERIALIZER, "armor_upgrade");
    }

    #[test]
    fn the_four_recipes_parse_with_their_rune_piece_and_result() {
        for piece in 0..4 {
            let parsed = recipe(piece);
            assert_eq!((parsed.width, parsed.height), (3, 3));
            assert_eq!(parsed.result, piece);
            assert_eq!(parsed.cells, full_grid(piece));
        }
    }

    #[test]
    fn the_runes_are_the_seasons_in_slot_order() {
        assert_eq!(RUNES[0], "botania:rune_spring");
        assert_eq!(RUNES[1], "botania:rune_summer");
        assert_eq!(RUNES[2], "botania:rune_autumn");
        assert_eq!(RUNES[3], "botania:rune_winter");
    }

    #[test]
    fn a_result_in_the_26_3_form_parses_too() {
        let mut value = upgrade(2);
        value["result"] = json!({ "id": TERRASTEEL[2], "count": 1 });
        assert_eq!(Recipe::parse(&value).unwrap().result, 2);
    }

    #[test]
    fn plain_string_ingredients_parse() {
        let mut value = upgrade(0);
        value["key"]["S"] = json!(format!("#{TERRASTEEL_INGOTS}"));
        value["key"]["T"] = json!(TWIG);
        assert_eq!(recipe(0), Recipe::parse(&value).unwrap());
    }

    #[test]
    fn the_exact_layout_matches() {
        for piece in 0..4 {
            assert!(recipe(piece).matches(3, &full_grid(piece), same));
        }
    }

    #[test]
    fn the_mirrored_layout_matches() {
        let mut grid = full_grid(0);
        for row in grid.chunks_mut(3) {
            row.reverse();
        }
        assert!(recipe(0).matches(3, &grid, same));
    }

    #[test]
    fn the_wrong_rune_or_piece_does_not_match() {
        let mut grid = full_grid(0);
        grid[1] = Some(Input::Rune(1));
        assert!(!recipe(0).matches(3, &grid, same));
        let mut grid = full_grid(0);
        grid[4] = Some(Input::Manasteel(3));
        assert!(!recipe(0).matches(3, &grid, same));
        assert!(!recipe(1).matches(3, &full_grid(0), same));
    }

    #[test]
    fn a_missing_ingredient_or_extra_item_does_not_match() {
        let mut grid = full_grid(0);
        grid[7] = None;
        assert!(!recipe(0).matches(3, &grid, same));
        let mut grid = full_grid(0);
        grid[6] = Some(Input::Twig);
        assert!(!recipe(0).matches(3, &grid, same));
    }

    #[test]
    fn a_grid_smaller_than_the_pattern_never_matches() {
        let grid = vec![Some(Input::Twig); 4];
        assert!(!recipe(0).matches(2, &grid, same));
        assert!(!recipe(0).matches(0, &[], same));
    }

    #[test]
    fn a_trimmed_pattern_matches_anywhere_in_a_larger_grid() {
        let value = json!({
            "key": { "A": { "item": MANASTEEL[0] }, "T": { "item": TWIG } },
            "pattern": ["TA"],
            "result": { "item": TERRASTEEL[0] },
        });
        let recipe = Recipe::parse(&value).unwrap();
        let (t, a) = (Some(Input::Twig), Some(Input::Manasteel(0)));
        assert!(recipe.matches(3, &[t, a, None, None, None, None, None, None, None], same));
        assert!(recipe.matches(3, &[None, None, None, None, None, None, None, t, a], same));
        assert!(!recipe.matches(3, &[t, None, a, None, None, None, None, None, None], same));
    }

    #[test]
    fn the_pattern_is_trimmed_like_a_shaped_recipe() {
        let value = json!({
            "key": { "T": { "item": TWIG } },
            "pattern": ["   ", " T ", "   "],
            "result": { "item": TERRASTEEL[1] },
        });
        let parsed = Recipe::parse(&value).unwrap();
        assert_eq!((parsed.width, parsed.height), (1, 1));
        assert_eq!(parsed.cells, [Some(Input::Twig)]);
    }

    #[test]
    fn json_round_trips_through_write() {
        for (piece, id) in TERRASTEEL.iter().enumerate() {
            let parsed = recipe(piece);
            let written = parsed.to_json();
            assert_eq!(Recipe::parse(&written).unwrap(), parsed);
            assert_eq!(written["result"]["id"], *id);
            assert_eq!(written["pattern"], json!(["ABA", "CDC", " C "]));
        }
    }

    #[test]
    fn written_keys_name_each_input_once() {
        let written = recipe(3).to_json();
        let keys = written["key"].as_object().unwrap();
        assert_eq!(keys.len(), 4);
        assert_eq!(keys["A"], TWIG);
        assert_eq!(keys["B"], "botania:rune_winter");
        assert_eq!(keys["C"], format!("#{TERRASTEEL_INGOTS}"));
        assert_eq!(keys["D"], MANASTEEL[3]);
    }

    #[test]
    fn unsupported_ingredients_and_results_are_refused() {
        let mut value = upgrade(0);
        value["key"]["A"] = json!({ "item": "minecraft:iron_helmet" });
        assert!(Recipe::parse(&value).unwrap_err().contains("not supported"));
        let mut value = upgrade(0);
        value["result"] = json!({ "item": "botania:elementium_helmet" });
        assert!(Recipe::parse(&value).unwrap_err().contains("not supported"));
        let mut value = upgrade(0);
        value["result"] = json!({ "id": TERRASTEEL[0], "count": 2 });
        assert!(Recipe::parse(&value).unwrap_err().contains("count"));
    }

    #[test]
    fn malformed_recipes_are_refused() {
        for (field, replacement) in [
            ("key", json!(null)),
            ("pattern", json!(null)),
            ("result", json!(null)),
            ("pattern", json!(["TRT", "SA"])),
            ("pattern", json!(["TRTT"])),
            ("pattern", json!(["TRT", "SAS", " S ", "   "])),
            ("pattern", json!(["TXT"])),
            ("pattern", json!(["   "])),
            ("pattern", json!([1])),
        ] {
            let mut value = upgrade(0);
            value[field] = replacement.clone();
            assert!(Recipe::parse(&value).is_err(), "{field} = {replacement}");
        }
        let mut value = upgrade(0);
        value["key"]["S"] = json!({ "item": TWIG, "tag": TERRASTEEL_INGOTS });
        assert!(Recipe::parse(&value).is_err());
        value["key"]["S"] = json!(5);
        assert!(Recipe::parse(&value).is_err());
    }

    #[test]
    fn every_input_id_is_distinct() {
        let ids: Vec<String> = Input::all().map(Input::id).collect();
        assert_eq!(ids.len(), 10);
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 10);
    }

    #[test]
    fn manasteel_and_terrasteel_pieces_are_paired_by_slot() {
        for (steel, terra) in MANASTEEL.iter().zip(TERRASTEEL) {
            assert_eq!(
                steel.trim_start_matches("botania:manasteel_"),
                terra.trim_start_matches("botania:terrasteel_")
            );
        }
    }

    #[test]
    fn trimming_drops_empty_borders_only() {
        let cells = [None, None, None, None, Some(1), None, None, Some(2), None];
        let (width, height, inside) = trimmed(3, &cells).unwrap();
        assert_eq!((width, height), (1, 2));
        assert_eq!(inside, [Some(1), Some(2)]);
        assert!(trimmed::<i32>(3, &[None, None, None]).is_none());
    }
}
