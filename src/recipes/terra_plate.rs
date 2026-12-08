//! `botania:terra_plate` (`RecipeTerraPlate`): loose items, a mana cost and a result (s6.md §6.3; lane s6-plate).
use mod_api::serde_json::Value;
use mod_api::{Host, Ingredient, ItemStack, ReloadContext};

use super::core::{self, match_greedy};

pub const TYPE: &str = "botania:terra_plate";

/// `botania:terra_plate` (`RecipeTerraPlate`).
pub struct TerraPlateRecipe {
    pub id: String,
    pub inputs: Vec<Ingredient>,
    pub mana: i32,
    pub output: ItemStack,
}

impl TerraPlateRecipe {
    /// `RecipeTerraPlate.matches`: single items only, each taking its own ingredient, none of either left over.
    #[must_use]
    pub fn matches(&self, host: &dyn Host, items: &[ItemStack]) -> bool {
        items.iter().all(|item| item.count() <= 1)
            && match_greedy(&self.inputs, items, |input, item| input.test(host, item))
    }

    /// Whether any ingredient takes `stack` (`PlateBlock.usesItem`).
    #[must_use]
    pub fn uses(&self, host: &dyn Host, stack: &ItemStack) -> bool {
        self.inputs.iter().any(|input| input.test(host, stack))
    }
}

/// The file's fields in 26.3 spelling, before the host resolves them.
pub(crate) struct Raw {
    pub inputs: Vec<Value>,
    pub mana: i32,
    pub output: Value,
}

impl Raw {
    /// `RecipeTerraPlate.Serializer.fromJson`: `result`, `ingredients`, `mana`.
    pub(crate) fn parse(json: &Value) -> Result<Self, String> {
        let object = json.as_object().ok_or("recipe is not an object")?;
        let inputs = object
            .get("ingredients")
            .and_then(Value::as_array)
            .ok_or("missing array `ingredients`")?
            .iter()
            .map(core::respell_ingredient)
            .collect::<Result<Vec<_>, _>>()?;
        if inputs.is_empty() {
            return Err("no ingredients".into());
        }
        // A zero cost would read as the idle plate's `manaToGet`.
        let mana = object
            .get("mana")
            .and_then(Value::as_i64)
            .and_then(|mana| i32::try_from(mana).ok())
            .filter(|mana| *mana > 0)
            .ok_or("`mana` is not a positive int")?;
        let output = core::respell_result(object.get("result").ok_or("missing `result`")?)?;
        Ok(Self {
            inputs,
            mana,
            output,
        })
    }
}

pub(crate) fn check(json: &Value) -> Result<(), String> {
    Raw::parse(json).map(|_| ())
}

pub(crate) fn decode(cx: &dyn ReloadContext, id: &str, json: &Value) -> Option<TerraPlateRecipe> {
    let raw = Raw::parse(json).ok()?;
    Some(TerraPlateRecipe {
        id: id.to_owned(),
        inputs: raw
            .inputs
            .iter()
            .map(|input| core::ingredient(cx, input))
            .collect::<Option<_>>()?,
        mana: raw.mana,
        output: core::result(cx, &raw.output)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipes::core::tests::{jar_json, jar_recipes};

    const TERRASTEEL: &str = "data/botania/recipes/terra_plate/terrasteel_ingot.json";
    const INPUTS: [&str; 3] = [
        "botania:manasteel_ingot",
        "botania:mana_pearl",
        "botania:mana_diamond",
    ];

    fn matches(items: &[&str]) -> bool {
        let raw = Raw::parse(&jar_json(TERRASTEEL)).expect("parses");
        match_greedy(&raw.inputs, items, |input, item| {
            input.as_str() == Some(*item)
        })
    }

    #[test]
    fn the_jar_has_one_terra_plate_recipe_for_terrasteel() {
        let all = jar_recipes("terra_plate");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].1["type"], TYPE);
        let raw = Raw::parse(&all[0].1).expect("parses");
        assert_eq!(raw.mana, 500_000);
        assert_eq!(raw.output["id"], "botania:terrasteel_ingot");
        assert_eq!(raw.output["count"], 1);
        assert_eq!(raw.inputs, INPUTS.map(Value::from));
    }

    #[test]
    fn scenario_q_the_three_inputs_match_in_any_order_and_exactly() {
        let [steel, pearl, diamond] = INPUTS;
        assert!(matches(&[steel, pearl, diamond]));
        assert!(matches(&[diamond, steel, pearl]));
        assert!(!matches(&[steel, pearl]));
        assert!(!matches(&[steel, pearl, diamond, diamond]));
        assert!(!matches(&[steel, steel, diamond]));
        assert!(!matches(&[steel, pearl, "botania:terrasteel_ingot"]));
        assert!(!matches(&[]));
    }

    #[test]
    fn malformed_recipes_are_refused() {
        let good = jar_json(TERRASTEEL);
        assert!(check(&good).is_ok());
        for (field, value) in [
            ("ingredients", Value::Array(Vec::new())),
            ("ingredients", Value::from("botania:mana_pearl")),
            ("mana", Value::from(0)),
            ("mana", Value::from(-5)),
            ("mana", Value::from("500000")),
            ("result", Value::from("botania:terrasteel_ingot")),
        ] {
            let mut bad = good.clone();
            bad[field] = value.clone();
            assert!(check(&bad).is_err(), "{field} = {value}");
        }
    }
}
