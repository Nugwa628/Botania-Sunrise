//! `botania:runic_altar` (`RunicAltarRecipe`): up to 16 inputs, a mana cost and an output (s5.md §4.7; lane s5-altar).
use mod_api::serde_json::Value;
use mod_api::{Host, Ingredient, ItemStack, ReloadContext};

use super::core::{self, match_greedy};

pub const TYPE: &str = "botania:runic_altar";

/// `botania:runic_altar` (`RunicAltarRecipe`).
pub struct RunicRecipe {
    pub id: String,
    pub inputs: Vec<Ingredient>,
    pub mana: i32,
    pub output: ItemStack,
}

impl RunicRecipe {
    /// `RunicAltarRecipe.matches` (`AltarRecipe:52`): the filled slots, in order, against [`match_greedy`].
    #[must_use]
    pub fn matches(&self, host: &dyn Host, slots: &[ItemStack]) -> bool {
        match_greedy(&self.inputs, slots, |input, slot| input.test(host, slot))
    }
}

/// The file's fields in 26.3 spelling, before the host resolves them.
pub(crate) struct Raw {
    pub inputs: Vec<Value>,
    pub mana: i32,
    pub output: Value,
}

impl Raw {
    /// `RunicAltarRecipe.Serializer.fromJson`: `output`, `ingredients`, `mana`.
    pub(crate) fn parse(json: &Value) -> Result<Self, String> {
        let object = json.as_object().ok_or("recipe is not an object")?;
        let inputs = object
            .get("ingredients")
            .and_then(Value::as_array)
            .ok_or("missing array `ingredients`")?
            .iter()
            .map(core::respell_ingredient)
            .collect::<Result<Vec<_>, _>>()?;
        let slots = super::apothecary::MAX_INPUTS;
        if inputs.is_empty() || inputs.len() > slots {
            return Err(format!("{} ingredients, 1 to {slots}", inputs.len()));
        }
        // A zero cost would read as the idle altar's `manaToGet`.
        let mana = object
            .get("mana")
            .and_then(Value::as_i64)
            .and_then(|mana| i32::try_from(mana).ok())
            .filter(|mana| *mana > 0)
            .ok_or("`mana` is not a positive int")?;
        let output = core::respell_result(object.get("output").ok_or("missing `output`")?)?;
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

pub(crate) fn decode(cx: &dyn ReloadContext, id: &str, json: &Value) -> Option<RunicRecipe> {
    let raw = Raw::parse(json).ok()?;
    Some(RunicRecipe {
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

    const RUNES: [(&str, i32, u64); 16] = [
        ("water", 5200, 2),
        ("fire", 5200, 2),
        ("earth", 5200, 2),
        ("air", 5200, 2),
        ("spring", 8000, 1),
        ("summer", 8000, 1),
        ("autumn", 8000, 1),
        ("winter", 8000, 1),
        ("mana", 8000, 1),
        ("lust", 12000, 1),
        ("gluttony", 12000, 1),
        ("greed", 12000, 1),
        ("sloth", 12000, 1),
        ("wrath", 12000, 1),
        ("envy", 12000, 1),
        ("pride", 12000, 1),
    ];

    fn jar(name: &str) -> Raw {
        let json = jar_json(&format!("data/botania/recipes/runic_altar/{name}.json"));
        assert_eq!(json["type"], TYPE, "{name}");
        Raw::parse(&json).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// An ingredient accepts a slot named by one of its spellings.
    fn accepts(input: &Value, slot: &&str) -> bool {
        match input {
            Value::Array(ids) => ids.iter().any(|id| id.as_str() == Some(*slot)),
            _ => input.as_str() == Some(*slot),
        }
    }

    #[test]
    fn the_jar_has_the_sixteen_rune_recipes_and_the_cut_head() {
        let all = jar_recipes("runic_altar");
        assert_eq!(all.iter().filter(|(_, j)| j["type"] == TYPE).count(), 16);
        assert_eq!(all.len(), 17);
        for (rune, mana, count) in RUNES {
            let raw = jar(rune);
            assert_eq!(raw.mana, mana, "{rune}");
            assert_eq!(raw.output["id"], format!("botania:rune_{rune}"));
            assert_eq!(raw.output["count"], count, "{rune}");
        }
    }

    #[test]
    fn scenario_r_the_rune_of_air_matches_in_any_order_and_exactly() {
        let air = jar("air");
        let dust = "#botania:mana_dusts";
        let steel = "#botania:manasteel_ingots";
        let carpet = "#minecraft:wool_carpets";
        let all = ["minecraft:string", carpet, dust, "minecraft:feather", steel];
        assert!(match_greedy(&air.inputs, &all, accepts));
        assert!(!match_greedy(&air.inputs, &all[..4], accepts));
        let mut extra = all.to_vec();
        extra.push("minecraft:feather");
        assert!(!match_greedy(&air.inputs, &extra, accepts));
    }

    #[test]
    fn scenario_s_the_rune_of_autumn_takes_runes_and_three_leaves() {
        let autumn = jar("autumn");
        let leaves = "#minecraft:leaves";
        let slots = [
            "botania:rune_fire",
            "botania:rune_air",
            leaves,
            leaves,
            leaves,
            "minecraft:spider_eye",
        ];
        assert_eq!(autumn.mana, 8000);
        assert!(match_greedy(&autumn.inputs, &slots, accepts));
        let mut short = slots.to_vec();
        short.remove(2);
        assert!(!match_greedy(&autumn.inputs, &short, accepts));
    }

    #[test]
    fn the_rune_of_earth_takes_either_mushroom() {
        let earth = jar("earth");
        for mushroom in ["minecraft:brown_mushroom", "minecraft:red_mushroom"] {
            let slots = [
                "#botania:mana_dusts",
                "#botania:manasteel_ingots",
                "minecraft:stone",
                "minecraft:coal_block",
                mushroom,
            ];
            assert!(match_greedy(&earth.inputs, &slots, accepts), "{mushroom}");
        }
    }

    #[test]
    fn malformed_recipes_are_refused() {
        let good = jar_json("data/botania/recipes/runic_altar/air.json");
        assert!(check(&good).is_ok());
        for (field, value) in [
            ("ingredients", Value::Array(Vec::new())),
            ("ingredients", Value::Array(vec![Value::from("a:b"); 17])),
            ("mana", Value::from(0)),
            ("mana", Value::from(-5)),
            ("mana", Value::from("5200")),
            ("output", Value::from("botania:rune_air")),
        ] {
            let mut bad = good.clone();
            bad[field] = value.clone();
            assert!(check(&bad).is_err(), "{field} = {value}");
        }
    }
}
