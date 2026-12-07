//! The Lexica Botania (`LexicaBotaniaItem`) and its built-in book screen (s4.md §4, D1 simple; lane s4-lexicon).
use crate::module::BotaniaModule;

/// `botania:lexicon`.
pub const ID: &str = "botania:lexicon";

/// The item, its use, the entry reload listener and the mod screen. Stub: s4-lexicon.
pub struct LexiconModule;

impl BotaniaModule for LexiconModule {}
