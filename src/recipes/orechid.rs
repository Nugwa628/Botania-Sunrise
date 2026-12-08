//! `botania:orechid`, `botania:orechid_ignem` and `botania:marimorphosis` recipes (`OrechidRecipe`, `MarimorphosisRecipe`; s9.md §3.10).
use mod_api::serde_json::{Map, Value};
use mod_api::{BlockState, Host, LevelRef, ReloadContext};

use super::core::{self, RawState, StateIngredient};

pub const TYPE: &str = "botania:orechid";
pub const IGNEM_TYPE: &str = "botania:orechid_ignem";
pub const MARIMORPHOSIS_TYPE: &str = "botania:marimorphosis";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OreKind {
    Orechid,
    OrechidIgnem,
    Marimorphosis,
}

/// `MarimorphosisRecipe`: `weight` more where the biome is in `tag`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BiomeBonus {
    pub weight: i32,
    pub tag: String,
}

pub struct OreRecipe {
    pub id: String,
    pub kind: OreKind,
    pub input: StateIngredient,
    pub output: BlockState,
    pub weight: i32,
    pub biome_bonus: Option<BiomeBonus>,
}

impl OreRecipe {
    /// `getWeight(level, pos)`: `pos` is the block being converted, not the flower.
    #[must_use]
    pub fn weight(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> i32 {
        weigh(self.weight, self.biome_bonus.as_ref(), |tag| {
            level
                .biome_at(host, pos)
                .is_some_and(|biome| level.biome_in_tag(host, &biome, tag) == Some(true))
        })
    }
}

fn weigh(base: i32, bonus: Option<&BiomeBonus>, in_tag: impl FnOnce(&str) -> bool) -> i32 {
    match bonus {
        Some(bonus) if in_tag(&bonus.tag) => base + bonus.weight,
        _ => base,
    }
}

/// The file's fields, before the host resolves them.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Raw {
    pub input: RawState,
    pub output: String,
    pub weight: i32,
    pub biome_bonus: Option<BiomeBonus>,
}

impl Raw {
    /// `OrechidRecipe.Serializer` and `MarimorphosisRecipe.Serializer.fromJson`; `success_function` is not ported.
    pub(crate) fn parse(json: &Value, kind: OreKind) -> Result<Self, String> {
        let object = json.as_object().ok_or("recipe is not an object")?;
        if object.contains_key("success_function") {
            return Err("`success_function` is not supported".into());
        }
        let input = RawState::parse(object.get("input").ok_or("missing `input`")?)?;
        let output = match RawState::parse(object.get("output").ok_or("missing `output`")?)? {
            RawState::Block(id) => id,
            RawState::Tag(_) => return Err("`output` must be a block".into()),
        };
        let weight = int(object, "weight")?.ok_or("missing `weight`")?;
        if weight < 0 {
            return Err("`weight` is negative".into());
        }
        let biome_bonus = if kind == OreKind::Marimorphosis {
            let tag = core::string(object, "biome_bonus_tag")?.to_owned();
            let bonus = int(object, "biome_bonus")?.unwrap_or(0);
            if weight.checked_add(bonus).is_none_or(|total| total <= 0) {
                return Err("`weight` plus `biome_bonus` is not a positive int".into());
            }
            Some(BiomeBonus { weight: bonus, tag })
        } else {
            None
        };
        Ok(Self {
            input,
            output,
            weight,
            biome_bonus,
        })
    }
}

fn int(object: &Map<String, Value>, field: &str) -> Result<Option<i32>, String> {
    object
        .get(field)
        .map(|value| {
            value
                .as_i64()
                .and_then(|value| i32::try_from(value).ok())
                .ok_or_else(|| format!("`{field}` is not an int"))
        })
        .transpose()
}

pub fn check(json: &Value) -> Result<(), String> {
    Raw::parse(json, OreKind::Orechid).map(|_| ())
}

pub fn check_ignem(json: &Value) -> Result<(), String> {
    Raw::parse(json, OreKind::OrechidIgnem).map(|_| ())
}

pub fn check_marimorphosis(json: &Value) -> Result<(), String> {
    Raw::parse(json, OreKind::Marimorphosis).map(|_| ())
}

pub(crate) fn decode(
    cx: &dyn ReloadContext,
    kind: OreKind,
    id: &str,
    json: &Value,
) -> Option<OreRecipe> {
    let raw = Raw::parse(json, kind).ok()?;
    let block = cx.block_key(&raw.output)?;
    Some(OreRecipe {
        id: id.to_owned(),
        kind,
        input: raw.input.resolve(cx)?,
        output: BlockState::of(&cx.block_states(), block, &[]).ok()?,
        weight: raw.weight,
        biome_bonus: raw.biome_bonus,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipes::core::tests::jar_recipes;

    /// The jar files of one type, as `(output block, parsed recipe)`.
    fn jar(dir: &str, kind: OreKind) -> Vec<(String, Raw)> {
        let mut recipes: Vec<(String, Raw)> = jar_recipes(dir)
            .into_iter()
            .map(|(name, json)| {
                assert_eq!(json["type"], format!("botania:{dir}"), "{name}");
                let raw = Raw::parse(&json, kind).unwrap_or_else(|e| panic!("{name}: {e}"));
                (raw.output.clone(), raw)
            })
            .collect();
        recipes.sort_by(|a, b| a.0.cmp(&b.0));
        recipes
    }

    fn weights(recipes: &[(String, Raw)], input: &str) -> Vec<(String, i32)> {
        let mut found: Vec<(String, i32)> = recipes
            .iter()
            .filter(|(_, raw)| raw.input == RawState::Block(input.into()))
            .map(|(output, raw)| (output.replace("minecraft:", ""), raw.weight))
            .collect();
        found.sort_by_key(|(_, weight)| -weight);
        found
    }

    fn named(table: &[(&str, i32)]) -> Vec<(String, i32)> {
        table.iter().map(|&(id, w)| (id.to_owned(), w)).collect()
    }

    #[test]
    fn the_sixteen_orechid_files_parse_with_the_jar_weights() {
        let recipes = jar("orechid", OreKind::Orechid);
        assert_eq!(recipes.len(), 16);
        assert!(recipes.iter().all(|(_, raw)| raw.biome_bonus.is_none()));
        assert_eq!(
            weights(&recipes, "minecraft:stone"),
            named(&[
                ("coal_ore", 67415),
                ("iron_ore", 29371),
                ("redstone_ore", 7654),
                ("copper_ore", 7000),
                ("gold_ore", 2647),
                ("emerald_ore", 1239),
                ("lapis_ore", 1079),
                ("diamond_ore", 883),
            ])
        );
        assert_eq!(
            weights(&recipes, "minecraft:deepslate"),
            named(&[
                ("deepslate_iron_ore", 250),
                ("deepslate_lapis_ore", 175),
                ("deepslate_redstone_ore", 150),
                ("deepslate_gold_ore", 125),
                ("deepslate_diamond_ore", 100),
                ("deepslate_coal_ore", 75),
                ("deepslate_copper_ore", 75),
                ("deepslate_emerald_ore", 50),
            ])
        );
    }

    #[test]
    fn the_three_ignem_files_turn_netherrack_into_nether_ores() {
        let recipes = jar("orechid_ignem", OreKind::OrechidIgnem);
        assert_eq!(recipes.len(), 3);
        assert_eq!(
            weights(&recipes, "minecraft:netherrack"),
            named(&[
                ("nether_quartz_ore", 19600),
                ("nether_gold_ore", 3635),
                ("ancient_debris", 148),
            ])
        );
    }

    #[test]
    fn the_eight_marimorphosis_files_have_weight_one_and_an_eleven_biome_bonus() {
        let recipes = jar("marimorphosis", OreKind::Marimorphosis);
        let biomes = [
            "desert", "forest", "fungal", "mesa", "mountain", "plains", "swamp", "taiga",
        ];
        assert_eq!(recipes.len(), biomes.len());
        for ((output, raw), biome) in recipes.iter().zip(biomes) {
            assert_eq!(output, &format!("botania:metamorphic_{biome}_stone"));
            assert_eq!(
                raw.input,
                RawState::Tag("botania:marimorphosis_convertable".into())
            );
            assert_eq!(raw.weight, 1);
            assert_eq!(
                raw.biome_bonus,
                Some(BiomeBonus {
                    weight: 11,
                    tag: format!("botania:marimorphosis_{biome}_bonus"),
                })
            );
        }
    }

    #[test]
    fn the_bonus_is_added_only_where_the_biome_is_in_the_tag() {
        let bonus = BiomeBonus {
            weight: 11,
            tag: "botania:marimorphosis_forest_bonus".into(),
        };
        let mut asked = String::new();
        assert_eq!(
            weigh(1, Some(&bonus), |tag| {
                asked = tag.to_owned();
                true
            }),
            12
        );
        assert_eq!(asked, "botania:marimorphosis_forest_bonus");
        assert_eq!(weigh(1, Some(&bonus), |_| false), 1);
        assert_eq!(weigh(883, None, |_| panic!("no bonus, no biome read")), 883);
    }

    #[test]
    fn what_the_port_cannot_run_is_refused() {
        let parse = |fields: &str, kind| {
            let json =
                format!(r#"{{"input":{{"type":"block","block":"minecraft:stone"}},{fields}}}"#);
            Raw::parse(&mod_api::serde_json::from_str(&json).expect("json"), kind)
        };
        const OUT: &str = r#""output":{"type":"block","block":"minecraft:coal_ore"}"#;
        let ore = |rest: &str| parse(&format!("{OUT},{rest}"), OreKind::Orechid);
        assert!(ore(r#""weight":0"#).is_ok());
        assert!(ore(r#""weight":-1"#).is_err());
        assert!(ore(r#""weight":"1""#).is_err());
        assert!(ore(r#""weight":1,"success_function":"a:b""#).is_err());
        assert!(parse(OUT, OreKind::Orechid).is_err());
        assert!(
            parse(
                r#""output":{"type":"tag","tag":"minecraft:coal_ores"},"weight":1"#,
                OreKind::Orechid
            )
            .is_err()
        );
        let mari = |rest: &str| parse(&format!("{OUT},{rest}"), OreKind::Marimorphosis);
        assert!(mari(r#""weight":1"#).is_err());
        assert_eq!(
            mari(r#""weight":1,"biome_bonus_tag":"a:b""#).map(|raw| raw.biome_bonus),
            Ok(Some(BiomeBonus {
                weight: 0,
                tag: "a:b".into()
            }))
        );
        assert!(mari(r#""weight":1,"biome_bonus":-1,"biome_bonus_tag":"a:b""#).is_err());
        assert!(mari(r#""weight":2147483647,"biome_bonus":1,"biome_bonus_tag":"a:b""#).is_err());
    }
}
