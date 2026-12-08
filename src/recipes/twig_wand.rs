//! `botania:twig_wand`, both wands' crafting kind (`WandOfTheForestRecipe`; s4.md §1.1, O1-A; s8.md §3.3).
//!
//! Engine gap: `decode` and `matches` cannot turn an id into an `ItemKey` or `TagKey`, so `register`
//! resolves the ingredient, petal and result keys up front and `decode` refuses any other id.
use mod_api::serde_json::{self, Map, Value, json};
use mod_api::{
    CraftingGrid, CraftingRecipeKind, ItemKey, ItemStack, LoopContext, Registrar,
    RegistrationContext, TagKey,
};

use crate::content::petals::COLOURS;
use crate::content::wand::{WandComponent, WandData, WandKind};
use crate::module::BotaniaModule;

/// The serializer id, the recipe file's `type`.
pub const SERIALIZER: &str = "twig_wand";

const PETALS: &str = "botania:petals";

/// The twig of a wand's wood.
const fn twig(wood: WandKind) -> &'static str {
    match wood {
        WandKind::Livingwood => "botania:livingwood_twig",
        WandKind::Dreamwood => "botania:dreamwood_twig",
    }
}

/// What a pattern cell takes: the ingredients the two jar recipes name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Petal,
    Twig(WandKind),
}

impl Cell {
    fn parse(json: &Value) -> Result<Self, String> {
        let id = match json {
            Value::String(id) => id.as_str(),
            Value::Object(object) => match (object.get("tag"), object.get("item")) {
                (Some(Value::String(tag)), None) => return Self::from_tag(tag),
                (None, Some(Value::String(item))) => item.as_str(),
                _ => return Err("ingredient must name one item or one tag".into()),
            },
            _ => return Err("ingredient must be a string or an object".into()),
        };
        match id.strip_prefix('#') {
            Some(tag) => Self::from_tag(tag),
            None => WandKind::ALL
                .into_iter()
                .find(|wood| twig(*wood) == id)
                .map(Self::Twig)
                .ok_or_else(|| format!("ingredient {id} is not supported")),
        }
    }

    fn from_tag(tag: &str) -> Result<Self, String> {
        if tag == PETALS {
            Ok(Self::Petal)
        } else {
            Err(format!("ingredient tag {tag} is not supported"))
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Self::Petal => "#botania:petals",
            Self::Twig(wood) => twig(wood),
        }
    }

    const fn symbol(self) -> char {
        match self {
            Self::Petal => 'P',
            Self::Twig(WandKind::Livingwood) => 'S',
            Self::Twig(WandKind::Dreamwood) => 'D',
        }
    }
}

/// A shaped pattern, trimmed of empty rows and columns as `ShapedRecipePattern` does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<Option<Cell>>,
}

impl Pattern {
    /// `ShapedRecipePattern` from `key` and `pattern`; refuses unknown keys and unused symbols.
    pub fn parse(json: &Value) -> Result<Self, String> {
        let object = json.as_object().ok_or("recipe is not an object")?;
        let keys = object
            .get("key")
            .and_then(Value::as_object)
            .ok_or("recipe has no key")?;
        let rows: Vec<&str> = object
            .get("pattern")
            .and_then(Value::as_array)
            .ok_or("recipe has no pattern")?
            .iter()
            .map(|row| row.as_str().ok_or("pattern rows must be strings"))
            .collect::<Result<_, _>>()?;
        let width = rows.first().map_or(0, |row| row.chars().count());
        if rows.is_empty() || rows.len() > 3 || width == 0 || width > 3 {
            return Err("pattern must be 1 to 3 rows of 1 to 3 cells".into());
        }
        let mut cells = Vec::new();
        for row in &rows {
            if row.chars().count() != width {
                return Err("pattern rows differ in width".into());
            }
            for symbol in row.chars() {
                cells.push(match symbol {
                    ' ' => None,
                    _ => Some(Cell::parse(
                        keys.get(&symbol.to_string())
                            .ok_or(format!("pattern symbol {symbol} has no key"))?,
                    )?),
                });
            }
        }
        Ok(trim(width, rows.len(), &cells))
    }

    fn mirrored(&self, x: usize, y: usize) -> Option<Cell> {
        self.cells[y * self.width + (self.width - 1 - x)]
    }

    /// `ShapedRecipePattern.matches` on a grid trimmed to its items: as written or mirrored.
    #[must_use]
    pub fn matches(&self, width: usize, height: usize, grid: &[Option<Option<Cell>>]) -> bool {
        let grid = trim_grid(width, height, grid);
        let Some((w, h, cells)) = grid else {
            return false;
        };
        if (w, h) != (self.width, self.height) {
            return false;
        }
        let fits = |want: &dyn Fn(usize, usize) -> Option<Cell>| {
            (0..h).all(|y| (0..w).all(|x| cells[y * w + x] == want(x, y).map(Some)))
        };
        fits(&|x, y| self.cells[y * w + x]) || fits(&|x, y| self.mirrored(x, y))
    }
}

fn trim(width: usize, height: usize, cells: &[Option<Cell>]) -> Pattern {
    let used = |x: usize, y: usize| cells[y * width + x].is_some();
    let columns: Vec<usize> = (0..width)
        .filter(|&x| (0..height).any(|y| used(x, y)))
        .collect();
    let rows: Vec<usize> = (0..height)
        .filter(|&y| (0..width).any(|x| used(x, y)))
        .collect();
    let (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) =
        (columns.first(), columns.last(), rows.first(), rows.last())
    else {
        return Pattern {
            width: 0,
            height: 0,
            cells: Vec::new(),
        };
    };
    Pattern {
        width: x1 - x0 + 1,
        height: y1 - y0 + 1,
        cells: (y0..=y1)
            .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
            .map(|(x, y)| cells[y * width + x])
            .collect(),
    }
}

/// A grid of cells (`None` empty, `Some(None)` an item no ingredient takes) trimmed to its items.
type Trimmed = (usize, usize, Vec<Option<Option<Cell>>>);

fn trim_grid(width: usize, height: usize, grid: &[Option<Option<Cell>>]) -> Option<Trimmed> {
    let used = |x: usize, y: usize| grid[y * width + x].is_some();
    let x0 = (0..width).find(|&x| (0..height).any(|y| used(x, y)))?;
    let x1 = (0..width)
        .rev()
        .find(|&x| (0..height).any(|y| used(x, y)))?;
    let y0 = (0..height).find(|&y| (0..width).any(|x| used(x, y)))?;
    let y1 = (0..height)
        .rev()
        .find(|&y| (0..width).any(|x| used(x, y)))?;
    let cells = (y0..=y1)
        .flat_map(|y| (x0..=x1).map(move |x| grid[y * width + x]))
        .collect();
    Some((x1 - x0 + 1, y1 - y0 + 1, cells))
}

/// `WandOfTheForestRecipe.assemble` (`WandRecipe:43–62`): the first and second petals in slot order give the colours.
#[must_use]
pub fn colours(petals: impl IntoIterator<Item = Option<usize>>) -> (i32, i32) {
    let mut found = petals.into_iter().flatten();
    let first = found.next().map_or(0, |c| c as i32);
    let second = found.next().map_or(0, |c| c as i32);
    (first, second)
}

/// One decoded recipe: the shape and which wand it makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WandRecipe {
    pub pattern: Pattern,
    pub wand: WandKind,
}

impl WandRecipe {
    pub fn decode(json: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let result = value.get("result").ok_or("recipe has no result")?;
        let id = result
            .get("id")
            .or_else(|| result.get("item"))
            .and_then(Value::as_str)
            .ok_or("result has no item")?;
        let wand = WandKind::from_id(id).ok_or_else(|| format!("result {id} is not a wand"))?;
        let pattern = Pattern::parse(&value)?;
        Ok(Self { pattern, wand })
    }

    #[must_use]
    pub fn encode(&self) -> String {
        let mut keys = Map::new();
        let rows: Vec<String> = self
            .pattern
            .cells
            .chunks(self.pattern.width.max(1))
            .map(|row| {
                row.iter()
                    .map(|cell| match cell {
                        None => ' ',
                        Some(cell) => {
                            keys.insert(cell.symbol().to_string(), json!(cell.id()));
                            cell.symbol()
                        }
                    })
                    .collect()
            })
            .collect();
        json!({ "key": keys, "pattern": rows, "result": { "id": self.wand.id() } }).to_string()
    }
}

/// The kind, with every key its recipes may name resolved at registration.
struct TwigWand {
    petals: TagKey<ItemKey>,
    twigs: [ItemKey; 2],
    wands: [ItemKey; 2],
    petal_items: [ItemKey; 16],
}

impl TwigWand {
    fn cell(&self, context: &dyn LoopContext, stack: &ItemStack) -> Option<Cell> {
        let item = stack.item();
        let twig = WandKind::ALL
            .into_iter()
            .find(|wood| self.twigs[*wood as usize] == item);
        if let Some(wood) = twig {
            Some(Cell::Twig(wood))
        } else if context.is_in_tag(item, self.petals) == Some(true) {
            Some(Cell::Petal)
        } else {
            None
        }
    }

    fn classify(
        &self,
        context: &dyn LoopContext,
        grid: &CraftingGrid,
    ) -> Vec<Option<Option<Cell>>> {
        grid.cells
            .iter()
            .map(|stack| stack.as_ref().map(|stack| self.cell(context, stack)))
            .collect()
    }

    fn matches_grid(
        &self,
        context: &dyn LoopContext,
        pattern: &Pattern,
        grid: &CraftingGrid,
    ) -> bool {
        let cells = self.classify(context, grid);
        pattern.matches(grid.width as usize, grid.height as usize, &cells)
    }
}

impl CraftingRecipeKind for TwigWand {
    type Value = WandRecipe;

    fn decode(&self, json: &str) -> Result<WandRecipe, String> {
        WandRecipe::decode(json)
    }

    fn write(&self, value: &WandRecipe) -> Result<String, String> {
        Ok(value.encode())
    }

    fn matches(&self, context: &dyn LoopContext, value: &WandRecipe, grid: CraftingGrid) -> bool {
        self.matches_grid(context, &value.pattern, &grid)
    }

    fn assemble(
        &self,
        context: &dyn LoopContext,
        value: &WandRecipe,
        grid: CraftingGrid,
    ) -> Option<ItemStack> {
        if !self.matches_grid(context, &value.pattern, &grid) {
            return None;
        }
        let petal_colour = |stack: &Option<ItemStack>| {
            let item = stack.as_ref()?.item();
            self.petal_items.iter().position(|petal| *petal == item)
        };
        let (color1, color2) = colours(grid.cells.iter().map(petal_colour));
        let mut stack = ItemStack::of(self.wands[value.wand as usize]);
        stack
            .set(&WandComponent, WandData::with_colors(color1, color2))
            .ok()?;
        Some(stack)
    }
}

/// Registers the crafting serializer.
pub struct TwigWandModule;

impl BotaniaModule for TwigWandModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let kind = TwigWand {
            petals: r.tag_key(PETALS).typed(),
            twigs: WandKind::ALL.map(|wood| r.item_key(twig(wood))),
            wands: WandKind::ALL.map(|kind| r.item_key(kind.id())),
            petal_items: COLOURS.map(|colour| r.item_key(&format!("botania:{colour}_petal"))),
        };
        r.register_crafting_recipe_serializer(SERIALIZER, kind);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: Option<Option<Cell>> = Some(Some(Cell::Petal));
    const S: Option<Option<Cell>> = Some(Some(Cell::Twig(WandKind::Livingwood)));
    const D: Option<Option<Cell>> = Some(Some(Cell::Twig(WandKind::Dreamwood)));
    const E: Option<Option<Cell>> = None;
    const X: Option<Option<Cell>> = Some(None);

    fn jar_json(twig: &str, wand: &str) -> String {
        json!({
            "type": "botania:twig_wand",
            "key": { "P": { "tag": "botania:petals" }, "S": { "item": twig } },
            "pattern": [" PS", " SP", "S  "],
            "result": { "item": wand },
        })
        .to_string()
    }

    fn jar_recipe(wood: WandKind) -> WandRecipe {
        WandRecipe::decode(&jar_json(twig(wood), wood.id())).unwrap()
    }

    fn jar() -> Pattern {
        jar_recipe(WandKind::Livingwood).pattern
    }

    #[test]
    fn the_jar_pattern_parses_and_unknown_ids_are_refused() {
        let pattern = jar();
        assert_eq!((pattern.width, pattern.height), (3, 3));
        assert_eq!(pattern.cells[1], Some(Cell::Petal));
        assert_eq!(pattern.cells[6], Some(Cell::Twig(WandKind::Livingwood)));
        let stick = mod_api::serde_json::json!({
            "key": { "S": { "item": "minecraft:stick" } }, "pattern": ["S"],
        });
        assert!(Pattern::parse(&stick).is_err());
        let respelled = mod_api::serde_json::json!({
            "key": { "P": "#botania:petals", "S": "botania:livingwood_twig" }, "pattern": ["PS"],
        });
        assert_eq!(
            Pattern::parse(&respelled).unwrap().cells,
            vec![Some(Cell::Petal), Some(Cell::Twig(WandKind::Livingwood))]
        );
        let stick_result = jar_json("botania:livingwood_twig", "minecraft:stick");
        assert!(WandRecipe::decode(&stick_result).is_err());
    }

    #[test]
    fn the_recipe_json_decides_the_twig_and_the_wand() {
        let elven = jar_recipe(WandKind::Dreamwood);
        assert_eq!(elven.wand, WandKind::Dreamwood);
        assert!(elven.pattern.matches(3, 3, &[E, P, D, E, D, P, D, E, E]));
        assert!(!elven.pattern.matches(3, 3, &[E, P, S, E, S, P, S, E, E]));
        assert!(!elven.pattern.matches(3, 3, &[E, P, D, E, S, P, D, E, E]));
        let living = jar_recipe(WandKind::Livingwood);
        assert_eq!(living.wand, WandKind::Livingwood);
        assert!(!living.pattern.matches(3, 3, &[E, P, D, E, D, P, D, E, E]));
        let crossed = jar_json("botania:dreamwood_twig", "botania:twig_wand");
        let crossed = WandRecipe::decode(&crossed).unwrap();
        assert_eq!(crossed.wand, WandKind::Livingwood);
        assert_eq!(crossed.pattern, elven.pattern);
    }

    #[test]
    fn the_grid_matches_as_written_and_mirrored_only() {
        let pattern = jar();
        assert!(pattern.matches(3, 3, &[E, P, S, E, S, P, S, E, E]));
        assert!(pattern.matches(3, 3, &[S, P, E, P, S, E, E, E, S]));
        assert!(!pattern.matches(3, 3, &[E, P, S, E, S, P, S, E, X]));
        assert!(!pattern.matches(3, 3, &[E, S, P, E, P, S, S, E, E]));
        assert!(!pattern.matches(3, 3, &[E; 9]));
    }

    #[test]
    fn a_smaller_pattern_matches_anywhere_in_a_bigger_grid() {
        let json = mod_api::serde_json::json!({
            "key": { "P": { "tag": "botania:petals" }, "S": { "item": "botania:livingwood_twig" } },
            "pattern": ["   ", " PS", "   "],
        });
        let pattern = Pattern::parse(&json).unwrap();
        assert_eq!((pattern.width, pattern.height), (2, 1));
        assert!(pattern.matches(3, 3, &[E, E, E, E, E, E, P, S, E]));
        assert!(pattern.matches(3, 3, &[S, P, E, E, E, E, E, E, E]));
        assert!(pattern.matches(2, 2, &[E, E, P, S]));
    }

    #[test]
    fn the_first_and_second_petals_in_slot_order_give_the_colours() {
        assert_eq!(
            colours([None, Some(0), None, None, None, Some(14)]),
            (0, 14)
        );
        assert_eq!(colours([Some(11), Some(3), Some(5)]), (11, 3));
        assert_eq!(colours([None, Some(7)]), (7, 0));
        assert_eq!(colours(std::iter::empty()), (0, 0));
    }

    #[test]
    fn write_gives_back_what_decode_reads() {
        for wood in WandKind::ALL {
            let recipe = jar_recipe(wood);
            assert_eq!(WandRecipe::decode(&recipe.encode()), Ok(recipe));
        }
        let mixed = json!({
            "key": { "S": "botania:livingwood_twig", "D": "botania:dreamwood_twig" },
            "pattern": ["SD"],
            "result": { "id": "botania:dreamwood_wand" },
        });
        let mixed = WandRecipe::decode(&mixed.to_string()).unwrap();
        assert_eq!(WandRecipe::decode(&mixed.encode()), Ok(mixed));
    }
}
