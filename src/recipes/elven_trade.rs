//! `botania:elven_trade` and `botania:elven_trade_lexicon` (docs/slices/s8.md §2; lane s8-elven-trade).
use mod_api::serde_json::Value;
use mod_api::{Host, Identifier, Ingredient, ItemStack, ReloadContext};

use super::core;
use crate::content::lexicon::{self, ElvenUnlockComponent};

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

/// An `Items` file's fields in 26.3 spelling, before the host resolves them.
pub(crate) struct Raw {
    pub inputs: Vec<Value>,
    pub outputs: Vec<Value>,
}

impl Raw {
    /// `ElvenTradeRecipe.Serializer.fromJson`: `ingredients` and `output`, each a non-empty array.
    pub(crate) fn parse(json: &Value) -> Result<Self, String> {
        let object = json.as_object().ok_or("recipe is not an object")?;
        let array = |field: &str| -> Result<&Vec<Value>, String> {
            object
                .get(field)
                .and_then(Value::as_array)
                .filter(|entries| !entries.is_empty())
                .ok_or_else(|| format!("missing non-empty array `{field}`"))
        };
        let inputs = array("ingredients")?
            .iter()
            .map(core::respell_ingredient)
            .collect::<Result<_, _>>()?;
        let outputs = array("output")?
            .iter()
            .map(core::respell_result)
            .collect::<Result<_, _>>()?;
        Ok(Self { inputs, outputs })
    }
}

/// Validate a `botania:elven_trade` or `botania:elven_trade_lexicon` JSON document, by its `type`.
pub fn parse(json: &Value) -> Result<(), String> {
    if json.get("type").and_then(Value::as_str) == Some(LEXICON_TYPE) {
        check_lexicon(json)
    } else {
        check(json)
    }
}

pub(crate) fn check(json: &Value) -> Result<(), String> {
    Raw::parse(json).map(|_| ())
}

/// `LexiconElvenTrade` carries no fields beyond its type.
pub(crate) fn check_lexicon(json: &Value) -> Result<(), String> {
    json.as_object()
        .map(|_| ())
        .ok_or_else(|| "recipe is not an object".into())
}

pub(crate) fn decode(cx: &dyn ReloadContext, _id: &str, json: &Value) -> Option<ElvenTrade> {
    if json.get("type").and_then(Value::as_str) == Some(LEXICON_TYPE) {
        return check_lexicon(json).ok().map(|()| ElvenTrade::Lexicon);
    }
    let raw = Raw::parse(json).ok()?;
    Some(ElvenTrade::Items {
        inputs: raw
            .inputs
            .iter()
            .map(|input| core::ingredient(cx, input))
            .collect::<Option<_>>()?,
        outputs: raw
            .outputs
            .iter()
            .map(|output| core::result(cx, output))
            .collect::<Option<_>>()?,
    })
}

/// `ElvenTradeRecipe.match`: each stack in turn takes the first still-missing input that accepts it, until none is missing.
fn match_indices<I, S>(
    inputs: &[I],
    stacks: &[S],
    accepts: impl Fn(&I, &S) -> bool,
) -> Option<Vec<usize>> {
    let mut missing: Vec<&I> = inputs.iter().collect();
    let mut taken = Vec::new();
    for (index, stack) in stacks.iter().enumerate() {
        if missing.is_empty() {
            break;
        }
        if let Some(found) = missing.iter().position(|input| accepts(input, stack)) {
            missing.remove(found);
            taken.push(index);
        }
    }
    missing.is_empty().then_some(taken)
}

fn lexicon_key(host: &dyn Host) -> Option<mod_api::ItemKey> {
    host.item_key(&Identifier::parse(lexicon::ID).ok()?)
}

/// A `botania:lexicon` without `botania:elven_unlock` (`LexiconElvenTrade.containsItem`).
fn is_locked_lexicon(host: &dyn Host, stack: &ItemStack) -> bool {
    lexicon_key(host) == Some(stack.item()) && !stack.get(&ElvenUnlockComponent).unwrap_or(false)
}

/// Whether any recipe in `recipes` accepts `stack` as an input (`ElvenTradeRecipe.containsItem`).
#[must_use]
pub fn contains_item(host: &dyn Host, recipes: &[ElvenTrade], stack: &ItemStack) -> bool {
    recipes.iter().any(|recipe| match recipe {
        ElvenTrade::Items { inputs, .. } => inputs.iter().any(|input| input.test(host, stack)),
        ElvenTrade::Lexicon => is_locked_lexicon(host, stack),
    })
}

fn resolve_one(
    host: &dyn Host,
    recipe: &ElvenTrade,
    stacks: &[ItemStack],
) -> Option<(Vec<usize>, Vec<ItemStack>)> {
    match recipe {
        ElvenTrade::Items { inputs, outputs } => {
            let taken = match_indices(inputs, stacks, |input, stack| input.test(host, stack))?;
            Some((taken, outputs.clone()))
        }
        ElvenTrade::Lexicon => {
            let index = stacks
                .iter()
                .position(|stack| is_locked_lexicon(host, stack))?;
            let mut unlocked = stacks[index].clone();
            unlocked.set(&ElvenUnlockComponent, true).ok()?;
            Some((vec![index], vec![unlocked]))
        }
    }
}

/// First matching recipe in `recipes` for `stacks`, returning `(indices_to_remove, outputs)`.
#[must_use]
pub fn resolve(
    host: &dyn Host,
    recipes: &[ElvenTrade],
    stacks: &[ItemStack],
) -> Option<(Vec<usize>, Vec<ItemStack>)> {
    recipes
        .iter()
        .find_map(|recipe| resolve_one(host, recipe, stacks))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipes::core::tests::{jar_json, jar_recipes};

    fn jar_trade(name: &str) -> Value {
        jar_json(&format!("data/botania/recipes/elven_trade/{name}.json"))
    }

    fn raw(name: &str) -> Raw {
        Raw::parse(&jar_trade(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// `(file, ingredients, outputs)` of the 14 item trades, in 26.3 spelling.
    const TRADES: [(&str, &[&str], &[&str]); 14] = [
        ("dreamwood", &["botania:livingwood"], &["botania:dreamwood"]),
        (
            "dreamwood_log",
            &["botania:livingwood_log"],
            &["botania:dreamwood_log"],
        ),
        (
            "elementium",
            &["#botania:manasteel_ingots", "#botania:manasteel_ingots"],
            &["botania:elementium_ingot"],
        ),
        (
            "elementium_block",
            &["botania:manasteel_block", "botania:manasteel_block"],
            &["botania:elementium_block"],
        ),
        (
            "pixie_dust",
            &["botania:mana_pearl"],
            &["botania:pixie_dust"],
        ),
        (
            "dragonstone",
            &["#botania:mana_diamond_gems"],
            &["botania:dragonstone"],
        ),
        (
            "dragonstone_block",
            &["botania:mana_diamond_block"],
            &["botania:dragonstone_block"],
        ),
        (
            "elf_quartz",
            &["minecraft:quartz"],
            &["botania:quartz_elven"],
        ),
        ("elf_glass", &["botania:mana_glass"], &["botania:elf_glass"]),
        (
            "diamond_return",
            &["minecraft:diamond"],
            &["minecraft:diamond"],
        ),
        (
            "diamond_block_return",
            &["minecraft:diamond_block"],
            &["minecraft:diamond_block"],
        ),
        (
            "iron_return",
            &["minecraft:iron_ingot"],
            &["minecraft:iron_ingot"],
        ),
        (
            "iron_block_return",
            &["minecraft:iron_block"],
            &["minecraft:iron_block"],
        ),
        (
            "ender_pearl_return",
            &["minecraft:ender_pearl"],
            &["minecraft:ender_pearl"],
        ),
    ];

    fn matches(name: &str, stacks: &[&str]) -> Option<Vec<usize>> {
        match_indices(&raw(name).inputs, stacks, |input, stack| {
            input.as_str() == Some(*stack)
        })
    }

    #[test]
    fn the_jar_has_fourteen_trades_and_the_lexicon_trade() {
        let all = jar_recipes("elven_trade");
        assert_eq!(all.len(), 15);
        let lexicon: Vec<_> = all
            .iter()
            .filter(|(_, j)| j["type"] == LEXICON_TYPE)
            .collect();
        assert_eq!(lexicon.len(), 1);
        assert!(lexicon[0].0.ends_with("/lexicon_elven.json"));
        assert_eq!(all.iter().filter(|(_, j)| j["type"] == TYPE).count(), 14);
    }

    #[test]
    fn every_jar_recipe_passes_its_serializer_check() {
        for (name, json) in jar_recipes("elven_trade") {
            parse(&json).unwrap_or_else(|e| panic!("{name}: {e}"));
            if json["type"] == LEXICON_TYPE {
                assert!(check_lexicon(&json).is_ok(), "{name}");
            } else {
                assert!(check(&json).is_ok(), "{name}");
            }
        }
    }

    #[test]
    fn the_fourteen_trades_parse_to_their_inputs_and_outputs() {
        for (name, inputs, outputs) in TRADES {
            let raw = raw(name);
            let expected: Vec<Value> = inputs.iter().map(|id| Value::from(*id)).collect();
            assert_eq!(raw.inputs, expected, "{name} inputs");
            assert_eq!(raw.outputs.len(), outputs.len(), "{name}");
            for (out, id) in raw.outputs.iter().zip(outputs) {
                assert_eq!(out["id"], *id, "{name}");
                assert_eq!(out["count"], 1, "{name}");
            }
        }
    }

    #[test]
    fn every_trade_file_is_covered_exactly_once() {
        let mut files: Vec<String> = jar_recipes("elven_trade")
            .into_iter()
            .filter(|(_, json)| json["type"] == TYPE)
            .map(|(name, _)| {
                name.trim_start_matches("data/botania/recipes/elven_trade/")
                    .trim_end_matches(".json")
                    .to_owned()
            })
            .collect();
        let mut covered: Vec<String> = TRADES.iter().map(|(n, ..)| (*n).to_owned()).collect();
        files.sort();
        covered.sort();
        assert_eq!(files, covered);
    }

    #[test]
    fn the_returns_give_back_the_same_item() {
        for name in [
            "diamond_return",
            "diamond_block_return",
            "iron_return",
            "iron_block_return",
            "ender_pearl_return",
        ] {
            let raw = raw(name);
            assert_eq!(raw.inputs.len(), 1, "{name}");
            assert_eq!(raw.inputs[0], raw.outputs[0]["id"], "{name}");
        }
    }

    #[test]
    fn every_trade_matches_its_own_inputs_exactly() {
        for (name, inputs, _) in TRADES {
            assert_eq!(
                matches(name, inputs),
                Some((0..inputs.len()).collect()),
                "{name}"
            );
            assert_eq!(matches(name, &["minecraft:dirt"]), None, "{name}");
            assert_eq!(matches(name, &[]), None, "{name}");
        }
    }

    #[test]
    fn a_two_input_trade_needs_both_stacks() {
        let tag = "#botania:manasteel_ingots";
        assert_eq!(matches("elementium", &[tag]), None);
        assert_eq!(matches("elementium", &[tag, tag]), Some(vec![0, 1]));
        assert_eq!(
            matches("elementium_block", &["botania:manasteel_block"]),
            None
        );
        assert_eq!(
            matches(
                "elementium_block",
                &["botania:manasteel_block", "botania:mana_pearl"]
            ),
            None
        );
    }

    #[test]
    fn unrelated_stacks_are_skipped_and_the_rest_are_recorded_by_index() {
        let tag = "#botania:manasteel_ingots";
        assert_eq!(
            matches(
                "elementium",
                &["minecraft:dirt", tag, "minecraft:stick", tag]
            ),
            Some(vec![1, 3])
        );
    }

    #[test]
    fn matching_stops_once_every_input_is_taken() {
        let tag = "#botania:manasteel_ingots";
        assert_eq!(matches("elementium", &[tag, tag, tag]), Some(vec![0, 1]));
        assert_eq!(
            matches(
                "diamond_return",
                &["minecraft:diamond", "minecraft:diamond"]
            ),
            Some(vec![0])
        );
    }

    #[test]
    fn an_input_is_taken_by_the_first_missing_ingredient_that_accepts_it() {
        let any = |_: &&str, _: &&str| true;
        assert_eq!(
            match_indices(&["a", "b"], &["x", "y", "z"], any),
            Some(vec![0, 1])
        );
        let only_b = |input: &&str, stack: &&str| input == stack;
        assert_eq!(
            match_indices(&["a", "b"], &["b", "a"], only_b),
            Some(vec![0, 1])
        );
        assert_eq!(match_indices(&["a", "b"], &["b", "b"], only_b), None);
        assert_eq!(
            match_indices::<&str, &str>(&[], &["b"], only_b),
            Some(vec![])
        );
    }

    #[test]
    fn malformed_trades_are_refused() {
        let good = jar_trade("elementium");
        assert!(check(&good).is_ok());
        for (field, value) in [
            ("ingredients", Value::Array(Vec::new())),
            ("ingredients", Value::from("botania:mana_pearl")),
            ("ingredients", Value::Array(vec![Value::from(3)])),
            ("output", Value::Array(Vec::new())),
            ("output", Value::from("botania:elementium_ingot")),
            (
                "output",
                Value::Array(vec![Value::from("botania:elementium_ingot")]),
            ),
        ] {
            let mut bad = good.clone();
            bad[field] = value.clone();
            assert!(check(&bad).is_err(), "{field} = {value}");
            assert!(parse(&bad).is_err(), "{field} = {value}");
        }
        for field in ["ingredients", "output"] {
            let mut bad = good.clone();
            bad.as_object_mut().expect("object").remove(field);
            assert!(check(&bad).is_err(), "missing {field}");
        }
        assert!(check(&Value::from("x")).is_err());
        assert!(check_lexicon(&Value::from("x")).is_err());
    }

    #[test]
    fn outputs_take_26_3_spelling_with_a_count() {
        let mut json = jar_trade("pixie_dust");
        json["output"] = mod_api::serde_json::json!([
            {"item": "botania:pixie_dust", "count": 2},
            {"id": "minecraft:dirt"}
        ]);
        let raw = Raw::parse(&json).expect("parses");
        assert_eq!(raw.outputs[0]["count"], 2);
        assert_eq!(raw.outputs[1]["id"], "minecraft:dirt");
        json["output"] = mod_api::serde_json::json!([{"item": "a:b", "count": 100}]);
        assert!(Raw::parse(&json).is_err());
    }

    #[test]
    fn the_lexicon_trade_takes_no_fields() {
        let json = jar_trade("lexicon_elven");
        assert_eq!(json.as_object().expect("object").len(), 1);
        assert!(parse(&json).is_ok());
    }
}
