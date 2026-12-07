//! `botania:petal_apothecary` (`PetalsRecipe`): up to 16 inputs, a reagent and an output.
use mod_api::serde_json::Value;
use mod_api::{Host, Ingredient, ItemStack, ReloadContext};

use super::core::{self, match_greedy};

pub const TYPE: &str = "botania:petal_apothecary";

/// `PetalsRecipe`'s input limit (`PetalsRecipe:42–44`), the apothecary's 16 one-item slots.
pub const MAX_INPUTS: usize = 16;

/// `botania:petal_apothecary` (`PetalsRecipe`).
pub struct ApothecaryRecipe {
    pub id: String,
    pub inputs: Vec<Ingredient>,
    pub reagent: Ingredient,
    pub output: ItemStack,
}

impl ApothecaryRecipe {
    /// `PetalsRecipe.matches`: the filled slots, in order, against [`match_greedy`].
    #[must_use]
    pub fn matches(&self, host: &dyn Host, slots: &[ItemStack]) -> bool {
        match_greedy(&self.inputs, slots, |input, slot| input.test(host, slot))
    }

    /// Whether `stack` is this recipe's reagent (`getReagent().test`).
    #[must_use]
    pub fn is_reagent(&self, host: &dyn Host, stack: &ItemStack) -> bool {
        self.reagent.test(host, stack)
    }
}

/// The file's fields in 26.3 spelling, before the host resolves them.
pub(crate) struct Raw {
    pub inputs: Vec<Value>,
    pub reagent: Value,
    pub output: Value,
}

impl Raw {
    /// `PetalsRecipe.Serializer.fromJson`: `output`, `reagent`, `ingredients`.
    pub(crate) fn parse(json: &Value) -> Result<Self, String> {
        let object = json.as_object().ok_or("recipe is not an object")?;
        let inputs = object
            .get("ingredients")
            .and_then(Value::as_array)
            .ok_or("missing array `ingredients`")?
            .iter()
            .map(core::respell_ingredient)
            .collect::<Result<Vec<_>, _>>()?;
        if inputs.len() > MAX_INPUTS {
            return Err(format!(
                "{} ingredients, at most {MAX_INPUTS}",
                inputs.len()
            ));
        }
        let reagent = core::respell_ingredient(object.get("reagent").ok_or("missing `reagent`")?)?;
        let output = core::respell_result(object.get("output").ok_or("missing `output`")?)?;
        Ok(Self {
            inputs,
            reagent,
            output,
        })
    }
}

pub(crate) fn check(json: &Value) -> Result<(), String> {
    Raw::parse(json).map(|_| ())
}

pub(crate) fn decode(cx: &dyn ReloadContext, id: &str, json: &Value) -> Option<ApothecaryRecipe> {
    let raw = Raw::parse(json).ok()?;
    Some(ApothecaryRecipe {
        id: id.to_owned(),
        inputs: raw
            .inputs
            .iter()
            .map(|input| core::ingredient(cx, input))
            .collect::<Option<_>>()?,
        reagent: core::ingredient(cx, &raw.reagent)?,
        output: core::result(cx, &raw.output)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipes::core::tests::{jar_json, jar_recipes};

    #[test]
    fn every_jar_apothecary_recipe_parses() {
        let recipes = jar_recipes("petal_apothecary");
        let plain: Vec<_> = recipes
            .iter()
            .filter(|(_, json)| json["type"] == TYPE)
            .collect();
        assert_eq!(plain.len(), 43);
        for (name, json) in plain {
            Raw::parse(json).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }

    #[test]
    fn shipped_recipes_decode_as_upstream() {
        let daisy = Raw::parse(&jar_json(
            "data/botania/recipes/petal_apothecary/pure_daisy.json",
        ))
        .unwrap();
        assert_eq!(daisy.inputs, vec![Value::from("#botania:petals/white"); 4]);
        assert_eq!(
            daisy.reagent,
            Value::from("#botania:seed_apothecary_reagent")
        );
        assert_eq!(daisy.output["id"], "botania:pure_daisy");
        assert_eq!(daisy.output["count"], 1);

        let endoflame = Raw::parse(&jar_json(
            "data/botania/recipes/petal_apothecary/endoflame.json",
        ))
        .unwrap();
        let petals = ["brown", "brown", "red", "light_gray"]
            .map(|c| Value::from(format!("#botania:petals/{c}")));
        assert_eq!(endoflame.inputs, petals);
        assert_eq!(endoflame.output["id"], "botania:endoflame");
    }

    #[test]
    fn more_than_sixteen_inputs_are_refused() {
        let mut json = jar_json("data/botania/recipes/petal_apothecary/pure_daisy.json");
        json["ingredients"] = Value::Array(vec![Value::from("minecraft:dirt"); 17]);
        assert!(check(&json).is_err());
    }
}
