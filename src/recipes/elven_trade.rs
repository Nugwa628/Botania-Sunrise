//! `botania:elven_trade` and `botania:elven_trade_lexicon` (docs/slices/s8.md §2; lane s8-elven-trade).
use mod_api::serde_json::Value;
use mod_api::{Host, Ingredient, ItemStack, ReloadContext};

pub const TYPE: &str = "botania:elven_trade";
pub const LEXICON_TYPE: &str = "botania:elven_trade_lexicon";

/// A loaded elven trade recipe (`s8.md` §2.3).
pub enum ElvenTrade {
    Items {
        inputs: Vec<Ingredient>,
        outputs: Vec<ItemStack>,
    },
    Lexicon,
}

/// Validate a `botania:elven_trade` or `botania:elven_trade_lexicon` JSON document; stubbed until `s8-elven-trade`.
pub fn parse(json: &Value) -> Result<(), String> {
    let _ = json;
    Err("elven trade recipe parser not yet implemented".into())
}

pub(crate) fn check(json: &Value) -> Result<(), String> {
    parse(json)
}

pub(crate) fn check_lexicon(json: &Value) -> Result<(), String> {
    parse(json)
}

pub(crate) fn decode(cx: &dyn ReloadContext, id: &str, json: &Value) -> Option<ElvenTrade> {
    let _ = (cx, id, json);
    None
}

/// Whether any recipe in `recipes` accepts `stack` as an input; stubbed until `s8-elven-trade`.
#[must_use]
pub fn contains_item(host: &dyn Host, recipes: &[ElvenTrade], stack: &ItemStack) -> bool {
    let _ = (host, recipes, stack);
    false
}

/// First matching recipe in `recipes` for `stacks`, returning `(indices_to_remove, outputs)`; stubbed until `s8-elven-trade`.
#[must_use]
pub fn resolve(
    host: &dyn Host,
    recipes: &[ElvenTrade],
    stacks: &[ItemStack],
) -> Option<(Vec<usize>, Vec<ItemStack>)> {
    let _ = (host, recipes, stacks);
    None
}
