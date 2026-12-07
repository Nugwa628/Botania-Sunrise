//! `botania:mana_infusion` (`ManaInfusionRecipe`): an item, mana and an optional catalyst below the pool.
use mod_api::serde_json::Value;
use mod_api::{BlockState, Host, Ingredient, ItemStack, ReloadContext};

use super::core::{self, RawState, StateIngredient};

pub const TYPE: &str = "botania:mana_infusion";

/// `botania:mana_infusion` (`ManaInfusionRecipe`).
pub struct InfusionRecipe {
    pub id: String,
    pub input: Ingredient,
    pub mana: i32,
    pub catalyst: Option<StateIngredient>,
    pub output: ItemStack,
}

impl InfusionRecipe {
    /// `ManaInfusionRecipe.matches` (`:69`): the input accepts the stack.
    #[must_use]
    pub fn matches(&self, host: &dyn Host, stack: &ItemStack) -> bool {
        self.input.test(host, stack)
    }
}

/// `ManaPoolBlockEntity.getMatchingRecipe` (`:150–164`): the first match whose catalyst accepts `below`, else the first catalyst-free match.
#[must_use]
pub fn find<'a>(
    host: &dyn Host,
    recipes: &'a [InfusionRecipe],
    stack: &ItemStack,
    below: Option<BlockState>,
) -> Option<&'a InfusionRecipe> {
    let mut plain = None;
    for recipe in recipes.iter().filter(|recipe| recipe.matches(host, stack)) {
        match recipe.catalyst {
            None => {
                plain.get_or_insert(recipe);
            }
            Some(catalyst) => {
                if below.is_some_and(|state| catalyst.test(host, state)) {
                    return Some(recipe);
                }
            }
        }
    }
    plain
}

/// The file's fields in 26.3 spelling, before the host resolves them.
pub(crate) struct Raw {
    pub input: Value,
    pub mana: i32,
    pub catalyst: Option<RawState>,
    pub output: Value,
}

impl Raw {
    /// `ManaInfusionRecipe.Serializer.fromJson`: `input`, `output`, `mana`, optional `group` and `catalyst`; the legacy untyped catalyst is refused.
    pub(crate) fn parse(json: &Value) -> Result<Self, String> {
        let object = json.as_object().ok_or("recipe is not an object")?;
        let input = core::respell_ingredient(object.get("input").ok_or("missing `input`")?)?;
        let output = core::respell_result(object.get("output").ok_or("missing `output`")?)?;
        let mana = object
            .get("mana")
            .and_then(Value::as_i64)
            .and_then(|mana| i32::try_from(mana).ok())
            .ok_or("missing int `mana`")?;
        let catalyst = object.get("catalyst").map(RawState::parse).transpose()?;
        Ok(Self {
            input,
            mana,
            catalyst,
            output,
        })
    }
}

pub(crate) fn check(json: &Value) -> Result<(), String> {
    Raw::parse(json).map(|_| ())
}

pub(crate) fn decode(cx: &dyn ReloadContext, id: &str, json: &Value) -> Option<InfusionRecipe> {
    let raw = Raw::parse(json).ok()?;
    let catalyst = match &raw.catalyst {
        None => None,
        Some(catalyst) => Some(catalyst.resolve(cx)?),
    };
    Some(InfusionRecipe {
        id: id.to_owned(),
        input: core::ingredient(cx, &raw.input)?,
        mana: raw.mana,
        catalyst,
        output: core::result(cx, &raw.output)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipes::core::tests::{jar_json, jar_recipes};

    #[test]
    fn every_jar_infusion_recipe_parses() {
        let recipes = jar_recipes("mana_infusion");
        let infusions: Vec<_> = recipes
            .iter()
            .filter(|(_, json)| json["type"] == TYPE)
            .collect();
        assert_eq!(infusions.len(), 139);
        for (name, json) in infusions {
            Raw::parse(json).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }

    #[test]
    fn shipped_recipes_match_section_4_2() {
        let table = [
            (
                "manasteel",
                "minecraft:iron_ingot",
                3_000,
                "botania:manasteel_ingot",
            ),
            (
                "manasteel_block",
                "minecraft:iron_block",
                27_000,
                "botania:manasteel_block",
            ),
            (
                "mana_pearl",
                "minecraft:ender_pearl",
                6_000,
                "botania:mana_pearl",
            ),
            (
                "mana_diamond",
                "minecraft:diamond",
                10_000,
                "botania:mana_diamond",
            ),
            (
                "mana_diamond_block",
                "minecraft:diamond_block",
                90_000,
                "botania:mana_diamond_block",
            ),
        ];
        for (file, input, mana, output) in table {
            let raw = Raw::parse(&jar_json(&format!(
                "data/botania/recipes/mana_infusion/{file}.json"
            )))
            .unwrap();
            assert_eq!(
                (raw.input.as_str(), raw.mana),
                (Some(input), mana),
                "{file}"
            );
            assert_eq!(raw.output["id"], output, "{file}");
            assert!(raw.catalyst.is_none(), "{file}");
        }
        let dust = Raw::parse(&jar_json(
            "data/botania/recipes/mana_infusion/mana_powder_dust.json",
        ))
        .unwrap();
        assert_eq!(dust.mana, 500);
        assert_eq!(dust.input.as_array().map(Vec::len), Some(4));
        let dye = Raw::parse(&jar_json(
            "data/botania/recipes/mana_infusion/mana_powder_dye.json",
        ))
        .unwrap();
        assert_eq!(dye.mana, 400);
        assert_eq!(dye.input.as_array().map(Vec::len), Some(16));
        assert_eq!(dye.output["id"], "botania:mana_powder");
    }

    #[test]
    fn catalysts_parse_as_block_ingredients() {
        let raw = Raw::parse(&jar_json(
            "data/botania/recipes/mana_infusion/acacia_log_to_dark_oak_log.json",
        ))
        .unwrap();
        assert_eq!(
            raw.catalyst,
            Some(RawState::Block("botania:alchemy_catalyst".into()))
        );
        assert_eq!(raw.mana, 40);
    }
}
