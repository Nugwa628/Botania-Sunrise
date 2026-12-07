//! `botania:twig_wand`, the wand's crafting kind (`WandOfTheForestRecipe`; s4.md §1.1, O1-A; lane s4-wand).
use crate::module::BotaniaModule;

/// The serializer id, the recipe file's `type`.
pub const SERIALIZER: &str = "twig_wand";

/// Registers the crafting serializer. Stub: s4-wand.
pub struct TwigWandModule;

impl BotaniaModule for TwigWandModule {}
