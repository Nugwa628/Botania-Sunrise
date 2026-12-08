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
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::PathBuf;
    use std::process::Command;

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

    const DEFERRED: [&str; 18] = [
        "agricarnation_chibi",
        "bellethorn_chibi",
        "blaze_quartz_deconstruct",
        "bubbell_chibi",
        "clayconia_chibi",
        "dark_quartz_deconstruct",
        "elf_quartz_deconstruct",
        "hopperhock_chibi",
        "hydroangeas_motif",
        "jiyuulia_chibi",
        "lavender_quartz_deconstruct",
        "mana_quartz_deconstruct",
        "marimorphosis_chibi",
        "rannuncarpus_chibi",
        "red_quartz_deconstruct",
        "solegnolia_chibi",
        "sunny_quartz_deconstruct",
        "tangleberrie_chibi",
    ];

    /// What `tools/import_assets.py` generates from the manifests, written to a temporary directory.
    struct Shipped(PathBuf);

    impl Shipped {
        fn generate() -> Self {
            let out = std::env::temp_dir().join(format!("botania-infusion-{}", std::process::id()));
            let run = Command::new("python3")
                .arg(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tools/import_assets.py"
                ))
                .arg("--out")
                .arg(&out)
                .output()
                .expect("python3 runs");
            assert!(
                run.status.success(),
                "{}",
                String::from_utf8_lossy(&run.stderr)
            );
            Self(out)
        }

        fn infusions(&self) -> BTreeMap<String, Value> {
            std::fs::read_dir(self.0.join("data/botania/recipe/mana_infusion"))
                .expect("generated recipes")
                .map(|entry| {
                    let path = entry.expect("entry").path();
                    let name = path.file_stem().expect("name").to_string_lossy();
                    let text = std::fs::read_to_string(&path).expect("recipe");
                    let json = mod_api::serde_json::from_str(&text).expect("json");
                    (name.into_owned(), json)
                })
                .collect()
        }

        fn declares(&self, kind: &str, id: &str) -> bool {
            id.strip_prefix("botania:").is_some_and(|name| {
                self.0
                    .join(format!("data/botania/sunrise/{kind}/{name}.json"))
                    .is_file()
            })
        }
    }

    impl Drop for Shipped {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn item_ids(value: &Value) -> Vec<&str> {
        match value {
            Value::Array(entries) => entries.iter().flat_map(item_ids).collect(),
            other => vec![other.as_str().expect("item id")],
        }
    }

    #[test]
    fn shipped_infusion_recipes_load_against_the_shipped_items() {
        let shipped = Shipped::generate();
        let recipes = shipped.infusions();

        let expected: BTreeSet<String> = jar_recipes("mana_infusion")
            .into_iter()
            .filter(|(_, json)| json.get("catalyst").is_some())
            .map(|(path, _)| {
                let file = path.rsplit('/').next().expect("file");
                file.trim_end_matches(".json").to_owned()
            })
            .filter(|name| !DEFERRED.contains(&name.as_str()))
            .collect();
        let catalysed: BTreeSet<String> = recipes
            .iter()
            .filter(|(_, json)| json.get("catalyst").is_some())
            .map(|(name, _)| name.clone())
            .collect();
        assert_eq!(catalysed, expected);

        let mut by_catalyst = BTreeMap::new();
        for (name, json) in &recipes {
            let raw = Raw::parse(json).unwrap_or_else(|e| panic!("{name}: {e}"));
            // `core::load` silently drops a recipe whose ids do not resolve, so each one is checked here.
            let mut ids = item_ids(&raw.input);
            ids.push(raw.output["id"].as_str().expect("output id"));
            for id in ids {
                // Vanilla ids and tags are checked by `tools/check_recipes.py`, which has the 26.3 registries.
                if id.starts_with("botania:") {
                    assert!(
                        shipped.declares("item", id) || shipped.declares("block", id),
                        "{name}: {id} is not shipped"
                    );
                }
                assert_ne!(id, "minecraft:grass", "{name}");
            }
            let catalyst = match raw.catalyst {
                None => None,
                Some(RawState::Block(block)) => {
                    assert!(shipped.declares("block", &block), "{name}: {block}");
                    Some(block)
                }
                Some(RawState::Tag(tag)) => panic!("{name}: catalyst tag {tag}"),
            };
            *by_catalyst.entry(catalyst).or_insert(0) += 1;
        }
        assert_eq!(
            by_catalyst,
            BTreeMap::from([
                (None, 7),
                (Some("botania:alchemy_catalyst".to_owned()), 85),
                (Some("botania:conjuration_catalyst".to_owned()), 19),
            ])
        );

        for (name, field, id) in [
            ("grass", "input", "minecraft:short_grass"),
            ("grass_to_fern", "input", "minecraft:short_grass"),
            ("dead_bush_to_grass", "output", "minecraft:short_grass"),
        ] {
            let raw = Raw::parse(&recipes[name]).expect("parses");
            let found = match field {
                "input" => raw.input.as_str(),
                _ => raw.output["id"].as_str(),
            };
            assert_eq!(found, Some(id), "{name}");
        }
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
