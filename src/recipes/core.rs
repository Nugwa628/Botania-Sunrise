//! Botania's recipe types, their per-load cache and the thrown-item helpers the machines share (s3.md §5; lane s3-recipe-core).
use std::sync::{Arc, OnceLock};

use mod_api::{
    AttachmentKey, BlockKey, BlockState, Host, Ingredient, ItemEntityRef, ItemStack, LevelRef,
    ServerHost, TagKey,
};

use crate::module::BotaniaModule;

/// `botania:petal_apothecary` (`PetalsRecipe`).
pub struct ApothecaryRecipe {
    pub id: String,
    pub inputs: Vec<Ingredient>,
    pub reagent: Ingredient,
    pub output: ItemStack,
}

/// `botania:mana_infusion` (`ManaInfusionRecipe`).
pub struct InfusionRecipe {
    pub id: String,
    pub input: Ingredient,
    pub mana: i32,
    pub catalyst: Option<StateIngredient>,
    pub output: ItemStack,
}

/// `botania:pure_daisy` and `botania:state_copying_pure_daisy` (`copy_state`).
pub struct DaisyRecipe {
    pub id: String,
    pub input: StateIngredient,
    pub output: BlockState,
    pub time: i32,
    pub copy_state: bool,
}

/// A block-state ingredient (`StateIngredientHelper`): the shipped recipes use `block` and `tag`.
pub enum StateIngredient {
    Block(BlockKey),
    Tag(TagKey<BlockKey>),
}

/// Which machine spawned or emptied an item (`ItemFlagsComponent`): each skips its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemFlags {
    pub apothecary_spawned: bool,
    pub infusion_spawned: bool,
}

/// `botania:item_flags` on item entities, once registered.
pub static ITEM_FLAGS: OnceLock<AttachmentKey<ItemFlags>> = OnceLock::new();

/// The machine that sets a flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Machine {
    Apothecary,
    Infusion,
}

/// The loaded `botania:petal_apothecary` recipes, in recipe-manager order.
#[must_use]
pub fn apothecary() -> Arc<[ApothecaryRecipe]> {
    Arc::from([])
}

/// The loaded `botania:mana_infusion` recipes, in recipe-manager order.
#[must_use]
pub fn infusion() -> Arc<[InfusionRecipe]> {
    Arc::from([])
}

/// The loaded Pure Daisy recipes of both types, in recipe-manager order.
#[must_use]
pub fn daisy() -> Arc<[DaisyRecipe]> {
    Arc::from([])
}

/// `PetalsRecipe.matches`: each slot takes the first remaining input that `accepts` it, and none may remain.
pub fn match_greedy<I, S>(inputs: &[I], slots: &[S], accepts: impl Fn(&I, &S) -> bool) -> bool {
    let _ = (inputs, slots, accepts);
    false
}

/// The live, non-empty item entities in the box `min..max`; callers check [`flags`] themselves.
#[must_use]
pub fn thrown_items(
    host: &dyn Host,
    level: LevelRef,
    min: [f64; 3],
    max: [f64; 3],
) -> Vec<ItemEntityRef> {
    let _ = (host, level, min, max);
    Vec::new()
}

/// An item entity's flags; all clear when it has none.
#[must_use]
pub fn flags(host: &dyn Host, item: ItemEntityRef) -> ItemFlags {
    let _ = (host, item);
    ItemFlags::default()
}

/// Set `by`'s flag on an item entity (an output, or a bucket the apothecary emptied).
pub fn set_flag(host: &mut dyn ServerHost, item: ItemEntityRef, by: Machine) {
    let _ = (host, item, by);
}

/// Spawn a craft's output at `(x + 0.5, y + 1.5, z + 0.5)` above `pos`, flagged by `by`.
pub fn spawn_output(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    stack: ItemStack,
    by: Machine,
) -> Option<ItemEntityRef> {
    let _ = (host, level, pos, stack, by);
    None
}

/// Award `recipe` to the player who threw `item`, if a player did.
pub fn award(host: &mut dyn ServerHost, item: ItemEntityRef, recipe: &str) {
    let _ = (host, item, recipe);
}

pub struct RecipeCoreModule;

impl BotaniaModule for RecipeCoreModule {}
