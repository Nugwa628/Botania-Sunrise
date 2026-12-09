//! `botania:mana_upgrade` and `_shapeless`: crafting that carries the inputs' mana to the result (s7.md §4.5).
use mod_api::serde_json::{self, Map, Value, json};
use mod_api::{
    CraftingGrid, CraftingRecipeKind, ItemKey, ItemStack, LoopContext, Registrar,
    RegistrationContext, TagKey,
};

use super::core::match_greedy;
use crate::mana_item::{self, MANA_ITEMS, ManaData, ManaItem, ManaItemComponent};
use crate::module::BotaniaModule;

/// The shaped serializer id, the recipe file's `type`.
pub const SHAPED: &str = "mana_upgrade";
/// The shapeless serializer id.
pub const SHAPELESS: &str = "mana_upgrade_shapeless";

const MANASTEEL_INGOT: &str = "botania:manasteel_ingot";
const TERRASTEEL_INGOTS: &str = "botania:terrasteel_ingots";
const TABLET: &str = "botania:mana_tablet";
const RING: &str = "botania:mana_ring";
const GREATER_RING: &str = "botania:mana_ring_greater";
const TWIG: &str = "botania:livingwood_twig";
const TERRA_PICK: &str = "botania:terra_pick";

// `decode` cannot resolve an id to a key, so the ingredients and results are the closed sets the jar's recipes name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Input {
    ManasteelIngot,
    TerrasteelIngots,
    Tablet,
    Ring,
    Twig,
}

impl Input {
    const ALL: [Self; 5] = [
        Self::ManasteelIngot,
        Self::TerrasteelIngots,
        Self::Tablet,
        Self::Ring,
        Self::Twig,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::ManasteelIngot => MANASTEEL_INGOT,
            Self::TerrasteelIngots => "#botania:terrasteel_ingots",
            Self::Tablet => TABLET,
            Self::Ring => RING,
            Self::Twig => TWIG,
        }
    }

    const fn symbol(self) -> char {
        match self {
            Self::ManasteelIngot => 'I',
            Self::TerrasteelIngots => 'S',
            Self::Tablet => 'T',
            Self::Ring => 'R',
            Self::Twig => 'L',
        }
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
        Self::ALL
            .into_iter()
            .find(|input| input.id() == name)
            .ok_or_else(|| format!("ingredient {name} is not supported"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Output {
    Ring,
    GreaterRing,
    TerraPick,
}

impl Output {
    const fn id(self) -> &'static str {
        match self {
            Self::Ring => RING,
            Self::GreaterRing => GREATER_RING,
            Self::TerraPick => TERRA_PICK,
        }
    }

    fn parse(recipe: &Value) -> Result<Self, String> {
        let result = recipe.get("result").ok_or("recipe has no result")?;
        if result.get("count").is_some_and(|count| *count != 1) {
            return Err("result count must be 1".into());
        }
        let id = result
            .get("id")
            .or_else(|| result.get("item"))
            .and_then(Value::as_str)
            .ok_or("result has no item")?;
        [Self::Ring, Self::GreaterRing, Self::TerraPick]
            .into_iter()
            .find(|output| output.id() == id)
            .ok_or_else(|| format!("result {id} is not supported"))
    }
}

/// The bounding box of a row-major grid's occupied cells, as its width and cells.
fn trimmed<T: Copy>(width: usize, cells: &[Option<T>]) -> Option<(usize, Vec<Option<T>>)> {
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
    Some((right - left + 1, inside))
}

/// A shaped recipe, its pattern trimmed as `ShapedRecipePattern` does.
#[derive(Debug, PartialEq, Eq)]
pub struct Shaped {
    width: usize,
    cells: Vec<Option<Input>>,
    result: Output,
}

impl Shaped {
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
        let (width, cells) = trimmed(width, &cells).ok_or("pattern is empty")?;
        Ok(Self {
            width,
            cells,
            result: Output::parse(recipe)?,
        })
    }

    fn to_json(&self) -> Value {
        let mut keys = Map::new();
        let rows: Vec<String> = self
            .cells
            .chunks(self.width)
            .map(|row| {
                row.iter()
                    .map(|cell| {
                        cell.map_or(' ', |input| {
                            keys.insert(input.symbol().to_string(), json!(input.id()));
                            input.symbol()
                        })
                    })
                    .collect()
            })
            .collect();
        json!({ "key": keys, "pattern": rows, "result": { "id": self.result.id() } })
    }

    /// `ShapedRecipe.matches`: anywhere in the grid, as written or mirrored.
    fn matches<S: Copy>(
        &self,
        width: usize,
        grid: &[Option<S>],
        accepts: impl Fn(Input, S) -> bool,
    ) -> bool {
        let Some((w, cells)) = trimmed(width, grid) else {
            return false;
        };
        if w != self.width || cells.len() != self.cells.len() {
            return false;
        }
        let fits = |mirrored: bool| {
            self.cells
                .chunks(w)
                .zip(cells.chunks(w))
                .all(|(want, got)| {
                    (0..w).all(
                        |x| match (want[if mirrored { w - 1 - x } else { x }], got[x]) {
                            (None, None) => true,
                            (Some(input), Some(stack)) => accepts(input, stack),
                            _ => false,
                        },
                    )
                })
        };
        fits(false) || fits(true)
    }
}

/// A shapeless recipe.
#[derive(Debug, PartialEq, Eq)]
pub struct Shapeless {
    inputs: Vec<Input>,
    result: Output,
}

impl Shapeless {
    fn parse(recipe: &Value) -> Result<Self, String> {
        let inputs = recipe
            .get("ingredients")
            .and_then(Value::as_array)
            .ok_or("recipe has no ingredients")?;
        if inputs.is_empty() || inputs.len() > 9 {
            return Err("recipe must have 1 to 9 ingredients".into());
        }
        Ok(Self {
            inputs: inputs.iter().map(Input::parse).collect::<Result<_, _>>()?,
            result: Output::parse(recipe)?,
        })
    }

    fn to_json(&self) -> Value {
        let inputs: Vec<&str> = self.inputs.iter().map(|input| input.id()).collect();
        json!({ "ingredients": inputs, "result": { "id": self.result.id() } })
    }

    /// `ShapelessRecipe.matches`: every item takes one ingredient and none is left over.
    fn matches<S: Copy>(&self, grid: &[Option<S>], accepts: impl Fn(Input, S) -> bool) -> bool {
        let items: Vec<S> = grid.iter().copied().flatten().collect();
        match_greedy(&self.inputs, &items, |input, item| accepts(*input, *item))
    }
}

/// `ManaUpgradeRecipe.output`: each input's mana is added to the result, up to the result's capacity.
fn carry_mana<'a>(
    output: &dyn ManaItem,
    data: &mut ManaData,
    inputs: impl IntoIterator<Item = (&'a dyn ManaItem, ManaData, i32)>,
) {
    for (item, input, count) in inputs {
        let room = (output.max_mana(data, 1) - output.mana(data, 1)).max(0);
        output.add_mana(data, 1, item.mana(&input, count).min(room));
    }
}

/// The keys both kinds match and assemble with, resolved at registration.
#[derive(Clone)]
struct Keys {
    manasteel_ingot: ItemKey,
    terrasteel_ingots: TagKey<ItemKey>,
    tablet: ItemKey,
    ring: ItemKey,
    greater_ring: ItemKey,
    twig: ItemKey,
    terra_pick: ItemKey,
    mana_items: Vec<(ItemKey, &'static dyn ManaItem)>,
}

impl Keys {
    fn resolve(r: &mut dyn Registrar) -> Self {
        Self {
            manasteel_ingot: r.item_key(MANASTEEL_INGOT),
            terrasteel_ingots: r.tag_key(TERRASTEEL_INGOTS).typed(),
            tablet: r.item_key(TABLET),
            ring: r.item_key(RING),
            greater_ring: r.item_key(GREATER_RING),
            twig: r.item_key(TWIG),
            terra_pick: r.item_key(TERRA_PICK),
            mana_items: MANA_ITEMS
                .iter()
                .map(|item| (r.item_key(item.id()), *item))
                .collect(),
        }
    }

    fn accepts(&self, context: &dyn LoopContext, input: Input, stack: &ItemStack) -> bool {
        let item = stack.item();
        match input {
            Input::ManasteelIngot => item == self.manasteel_ingot,
            Input::TerrasteelIngots => {
                context.is_in_tag(item, self.terrasteel_ingots) == Some(true)
            }
            Input::Tablet => item == self.tablet,
            Input::Ring => item == self.ring,
            Input::Twig => item == self.twig,
        }
    }

    fn mana_item(&self, key: ItemKey) -> Option<&'static dyn ManaItem> {
        self.mana_items
            .iter()
            .find(|(item, _)| *item == key)
            .map(|(_, mana_item)| *mana_item)
    }

    fn assemble(&self, result: Output, grid: &CraftingGrid) -> Option<ItemStack> {
        let key = match result {
            Output::Ring => self.ring,
            Output::GreaterRing => self.greater_ring,
            Output::TerraPick => self.terra_pick,
        };
        let mut stack = ItemStack::of(key);
        let output = self.mana_item(key)?;
        let mut data = ManaData::default();
        let inputs = grid.cells.iter().flatten().filter_map(|input| {
            let item = self.mana_item(input.item())?;
            let count = i32::try_from(input.count()).ok()?;
            Some((item, mana_item::read(input), count))
        });
        carry_mana(output, &mut data, inputs);
        if data != ManaData::default() {
            stack.set(&ManaItemComponent, data).ok()?;
        }
        Some(stack)
    }
}

fn cells(grid: &CraftingGrid) -> Vec<Option<&ItemStack>> {
    grid.cells.iter().map(Option::as_ref).collect()
}

fn parse_json(json: &str) -> Result<Value, String> {
    serde_json::from_str(json).map_err(|e| e.to_string())
}

struct ShapedUpgrade(Keys);

impl ShapedUpgrade {
    fn fits(&self, context: &dyn LoopContext, value: &Shaped, grid: &CraftingGrid) -> bool {
        value.matches(grid.width as usize, &cells(grid), |input, stack| {
            self.0.accepts(context, input, stack)
        })
    }
}

impl CraftingRecipeKind for ShapedUpgrade {
    type Value = Shaped;

    fn decode(&self, json: &str) -> Result<Shaped, String> {
        Shaped::parse(&parse_json(json)?)
    }

    fn write(&self, value: &Shaped) -> Result<String, String> {
        Ok(value.to_json().to_string())
    }

    fn matches(&self, context: &dyn LoopContext, value: &Shaped, grid: CraftingGrid) -> bool {
        self.fits(context, value, &grid)
    }

    fn assemble(
        &self,
        context: &dyn LoopContext,
        value: &Shaped,
        grid: CraftingGrid,
    ) -> Option<ItemStack> {
        if !self.fits(context, value, &grid) {
            return None;
        }
        self.0.assemble(value.result, &grid)
    }
}

struct ShapelessUpgrade(Keys);

impl ShapelessUpgrade {
    fn fits(&self, context: &dyn LoopContext, value: &Shapeless, grid: &CraftingGrid) -> bool {
        value.matches(&cells(grid), |input, stack| {
            self.0.accepts(context, input, stack)
        })
    }
}

impl CraftingRecipeKind for ShapelessUpgrade {
    type Value = Shapeless;

    fn decode(&self, json: &str) -> Result<Shapeless, String> {
        Shapeless::parse(&parse_json(json)?)
    }

    fn write(&self, value: &Shapeless) -> Result<String, String> {
        Ok(value.to_json().to_string())
    }

    fn matches(&self, context: &dyn LoopContext, value: &Shapeless, grid: CraftingGrid) -> bool {
        self.fits(context, value, &grid)
    }

    fn assemble(
        &self,
        context: &dyn LoopContext,
        value: &Shapeless,
        grid: CraftingGrid,
    ) -> Option<ItemStack> {
        if !self.fits(context, value, &grid) {
            return None;
        }
        self.0.assemble(value.result, &grid)
    }
}

/// Registers both crafting serializers.
pub struct ManaUpgradeModule;

impl BotaniaModule for ManaUpgradeModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let keys = Keys::resolve(r);
        r.register_crafting_recipe_serializer(SHAPED, ShapedUpgrade(keys.clone()));
        r.register_crafting_recipe_serializer(SHAPELESS, ShapelessUpgrade(keys));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mana_item::Source;

    const I: Option<Input> = Some(Input::ManasteelIngot);
    const S: Option<Input> = Some(Input::TerrasteelIngots);
    const T: Option<Input> = Some(Input::Tablet);
    const R: Option<Input> = Some(Input::Ring);
    const E: Option<Input> = None;

    fn same(want: Input, got: Input) -> bool {
        want == got
    }

    fn mana_ring() -> Value {
        json!({
            "category": "equipment",
            "key": { "I": { "item": MANASTEEL_INGOT }, "T": { "item": TABLET } },
            "pattern": ["TI ", "I I", " I "],
            "result": { "item": RING },
            "show_notification": true,
        })
    }

    fn mana_ring_greater() -> Value {
        json!({
            "category": "equipment",
            "ingredients": [{ "tag": TERRASTEEL_INGOTS }, { "item": RING }],
            "result": { "item": GREATER_RING },
        })
    }

    // `add_mana` is left unclamped so the tests see `carry_mana`'s own bound.
    struct Holder(i32);

    impl ManaItem for Holder {
        fn id(&self) -> &'static str {
            "test:holder"
        }
        fn mana(&self, d: &ManaData, count: i32) -> i32 {
            let one = if d.creative { self.0 } else { d.mana };
            one * count
        }
        fn max_mana(&self, _: &ManaData, count: i32) -> i32 {
            self.0 * count
        }
        fn add_mana(&self, d: &mut ManaData, _: i32, n: i32) {
            d.mana += n;
        }
        fn can_receive_from_pool(&self, _: &ManaData) -> bool {
            true
        }
        fn can_receive_from(&self, _: &ManaData, _: Source<'_>) -> bool {
            true
        }
        fn can_export_to_pool(&self, _: &ManaData) -> bool {
            true
        }
        fn can_export_to_item(&self, _: &ManaData) -> bool {
            true
        }
        fn bar_visible(&self, _: &ManaData) -> bool {
            true
        }
    }

    const BAND: Holder = Holder(500_000);
    const GREATER: Holder = Holder(2_000_000);
    const CREATIVE_TABLET: Holder = Holder(501_000);

    fn holding(mana: i32) -> ManaData {
        ManaData {
            mana,
            ..ManaData::default()
        }
    }

    fn crafted(output: &Holder, inputs: &[(&Holder, ManaData)]) -> ManaData {
        let mut data = ManaData::default();
        let inputs = inputs
            .iter()
            .map(|(item, input)| (*item as &dyn ManaItem, input.clone(), 1));
        carry_mana(output, &mut data, inputs);
        data
    }

    #[test]
    fn the_shaped_jar_recipe_matches_as_written_and_mirrored_only() {
        let recipe = Shaped::parse(&mana_ring()).unwrap();
        assert_eq!(recipe.result, Output::Ring);
        assert!(recipe.matches(3, &[T, I, E, I, E, I, E, I, E], same));
        assert!(recipe.matches(3, &[E, I, T, I, E, I, E, I, E], same));
        assert!(!recipe.matches(3, &[I, T, E, I, E, I, E, I, E], same));
        assert!(!recipe.matches(3, &[T, I, E, I, S, I, E, I, E], same));
        assert!(!recipe.matches(3, &[T, I, E, I, E, I, E, E, E], same));
        assert!(!recipe.matches(2, &[T, I, I, E], same));
        assert!(!recipe.matches(3, &[E; 9], same));
    }

    #[test]
    fn a_smaller_pattern_matches_anywhere_in_the_grid() {
        let recipe = Shaped::parse(&json!({
            "key": { "T": TABLET, "I": MANASTEEL_INGOT },
            "pattern": ["   ", " TI", "   "],
            "result": { "id": RING },
        }))
        .unwrap();
        assert!(recipe.matches(3, &[E, E, E, E, E, E, T, I, E], same));
        assert!(recipe.matches(3, &[E, I, T, E, E, E, E, E, E], same));
        assert!(recipe.matches(2, &[E, E, T, I], same));
        assert!(!recipe.matches(2, &[T, E, I, E], same));
    }

    #[test]
    fn the_shapeless_jar_recipe_matches_in_any_slots_without_extras() {
        let recipe = Shapeless::parse(&mana_ring_greater()).unwrap();
        assert_eq!(recipe.result, Output::GreaterRing);
        assert!(recipe.matches(&[S, R, E, E], same));
        assert!(recipe.matches(&[E, E, E, E, R, E, E, E, S], same));
        assert!(!recipe.matches(&[R, E, E, E], same));
        assert!(!recipe.matches(&[S, R, R, E], same));
        assert!(!recipe.matches(&[S, T, E, E], same));
        assert!(!recipe.matches(&[E; 4], same));
    }

    #[test]
    fn write_gives_back_what_decode_reads() {
        let shaped = Shaped::parse(&mana_ring()).unwrap();
        assert_eq!(Shaped::parse(&shaped.to_json()), Ok(shaped));
        let shapeless = Shapeless::parse(&mana_ring_greater()).unwrap();
        assert_eq!(Shapeless::parse(&shapeless.to_json()), Ok(shapeless));
    }

    #[test]
    fn unsupported_ids_counts_and_shapes_are_refused() {
        let mut stick = mana_ring();
        stick["key"]["I"] = json!({ "item": "minecraft:stick" });
        assert!(Shaped::parse(&stick).is_err());
        let mut tablet = mana_ring();
        tablet["result"] = json!({ "item": TABLET });
        assert!(Shaped::parse(&tablet).is_err());
        let mut two = mana_ring_greater();
        two["result"]["count"] = json!(2);
        assert!(Shapeless::parse(&two).is_err());
        let mut ragged = mana_ring();
        ragged["pattern"] = json!(["TI", "I"]);
        assert!(Shaped::parse(&ragged).is_err());
        let mut blank = mana_ring();
        blank["pattern"] = json!(["  "]);
        assert!(Shaped::parse(&blank).is_err());
        let mut none = mana_ring_greater();
        none["ingredients"] = json!([]);
        assert!(Shapeless::parse(&none).is_err());
    }

    #[test]
    fn the_stored_mana_moves_to_the_result() {
        assert_eq!(
            crafted(&GREATER, &[(&BAND, holding(100_000))]),
            holding(100_000)
        );
        assert_eq!(
            crafted(&BAND, &[(&CREATIVE_TABLET, holding(12_345))]),
            holding(12_345)
        );
        assert_eq!(
            crafted(&BAND, &[(&BAND, ManaData::default())]),
            ManaData::default()
        );
    }

    const L: Option<Input> = Some(Input::Twig);

    fn terra_pick() -> Value {
        crate::recipes::core::tests::jar_json("data/botania/recipes/terra_pick.json")
    }

    fn real(id: &str) -> &'static dyn ManaItem {
        mana_item::mana_item(id).expect("a mana item")
    }

    #[test]
    fn the_shatterer_jar_recipe_is_a_shaped_upgrade_of_ingots_tablet_and_twigs() {
        let recipe = Shaped::parse(&terra_pick()).unwrap();
        assert_eq!(recipe.result, Output::TerraPick);
        assert_eq!(recipe.result.id(), TERRA_PICK);
        assert_eq!(recipe.width, 3);
        assert_eq!(recipe.cells, vec![S, T, S, S, L, S, E, L, E]);
    }

    #[test]
    fn the_shatterer_recipe_matches_as_written_and_mirrored_only() {
        let recipe = Shaped::parse(&terra_pick()).unwrap();
        assert!(recipe.matches(3, &[S, T, S, S, L, S, E, L, E], same));
        assert!(recipe.matches(3, &[S, T, S, S, L, S, E, L, E], same));
        assert!(!recipe.matches(3, &[S, T, S, S, T, S, E, L, E], same));
        assert!(!recipe.matches(3, &[S, T, S, S, L, S, E, E, E], same));
        assert!(!recipe.matches(3, &[I, T, I, I, L, I, E, L, E], same));
        assert!(!recipe.matches(3, &[S, S, S, S, L, S, E, L, E], same));
    }

    #[test]
    fn the_shatterer_recipe_writes_what_it_decodes() {
        let recipe = Shaped::parse(&terra_pick()).unwrap();
        let written = recipe.to_json();
        assert_eq!(written["result"]["id"], TERRA_PICK);
        assert_eq!(Shaped::parse(&written), Ok(recipe));
    }

    #[test]
    fn twigs_are_an_ingredient_and_the_shatterer_a_result_but_other_items_are_not() {
        assert_eq!(Input::parse(&json!({ "item": TWIG })), Ok(Input::Twig));
        assert_eq!(Input::Twig.symbol(), 'L');
        let mut stick = terra_pick();
        stick["key"]["L"] = json!({ "item": "minecraft:stick" });
        assert!(Shaped::parse(&stick).is_err());
        let mut pick = mana_ring();
        pick["result"] = json!({ "item": TERRA_PICK });
        assert_eq!(Shaped::parse(&pick).unwrap().result, Output::TerraPick);
        pick["result"] = json!({ "item": "botania:terra_axe" });
        assert!(Shaped::parse(&pick).is_err());
    }

    #[test]
    fn the_tablets_mana_all_moves_into_the_shatterer() {
        let pick = real(TERRA_PICK);
        let tablet = real(TABLET);
        let mut data = ManaData::default();
        carry_mana(pick, &mut data, [(tablet, holding(437_500), 1)]);
        assert_eq!(data, holding(437_500));
        assert_eq!(pick.mana(&data, 1), 437_500);
    }

    #[test]
    fn a_full_tablet_makes_a_rank_c_shatterer() {
        let pick = real(TERRA_PICK);
        let mut data = ManaData::default();
        carry_mana(pick, &mut data, [(real(TABLET), holding(500_000), 1)]);
        assert_eq!(crate::content::terra_tools::pick::rank(data.mana), 1);
    }

    #[test]
    fn a_creative_tablet_gives_the_shatterer_its_full_creative_mana() {
        let pick = real(TERRA_PICK);
        let creative = ManaData {
            creative: true,
            ..ManaData::default()
        };
        let mut data = ManaData::default();
        carry_mana(pick, &mut data, [(real(TABLET), creative, 1)]);
        assert_eq!(
            data.mana,
            crate::content::mana_items::CREATIVE_TABLET_MAX_MANA
        );
    }

    #[test]
    fn an_empty_tablet_leaves_the_shatterer_without_mana() {
        let mut data = ManaData::default();
        carry_mana(
            real(TERRA_PICK),
            &mut data,
            [(real(TABLET), ManaData::default(), 1)],
        );
        assert_eq!(data, ManaData::default());
    }

    #[test]
    fn several_inputs_add_up_to_the_result_capacity() {
        let two = [(&BAND, holding(300_000)), (&BAND, holding(150_000))];
        assert_eq!(crafted(&GREATER, &two), holding(450_000));
        assert_eq!(
            crafted(&BAND, &[two[0].clone(), two[0].clone()]),
            holding(500_000)
        );
        let creative = ManaData {
            creative: true,
            ..ManaData::default()
        };
        assert_eq!(
            crafted(&BAND, &[(&CREATIVE_TABLET, creative)]),
            holding(500_000)
        );
    }
}
