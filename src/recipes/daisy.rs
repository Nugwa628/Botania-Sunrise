//! `botania:pure_daisy` (`PureDaisyRecipe`) and `botania:state_copying_pure_daisy` (`StateCopyingPureDaisyRecipe`), one recipe type.
use mod_api::serde_json::Value;
use mod_api::{BlockState, Host, HostBlockStates, ReloadContext, StateConstraint};

use super::core::{self, RawState, StateIngredient};

pub const TYPE: &str = "botania:pure_daisy";
pub const STATE_COPYING: &str = "botania:state_copying_pure_daisy";

/// `PureDaisyRecipe.DEFAULT_TIME`, the serializers' `time` default.
pub const DEFAULT_TIME: i32 = 150;

/// `botania:pure_daisy` and `botania:state_copying_pure_daisy` (`copy_state`).
pub struct DaisyRecipe {
    pub id: String,
    pub input: StateIngredient,
    pub output: BlockState,
    pub time: i32,
    pub copy_state: bool,
}

impl DaisyRecipe {
    /// The state `state` becomes: the output, with `state`'s shared properties when copying (`Block.withPropertiesOf`).
    #[must_use]
    pub fn output_for(&self, host: &dyn Host, state: BlockState) -> BlockState {
        if !self.copy_state {
            return self.output;
        }
        let states = host.block_states();
        let mut out = self.output;
        let _ = state.visit_properties(&states, &mut |name, value| {
            if let Ok(next) = out.with(&states, name, value) {
                out = next;
            }
        });
        out
    }

    /// `PureDaisyRecipe.matches` (`:62`; `StateCopyingPureDaisyRecipe:43`): the input accepts `state` and it is not already the output.
    #[must_use]
    pub fn matches(&self, host: &dyn Host, state: BlockState) -> bool {
        self.input.test(host, state) && state != self.output_for(host, state)
    }
}

/// An output state by name: `{"name", "properties"}` (`StateIngredientHelper.readBlockState`), or a bare block id when copying.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RawOutput {
    pub block: String,
    pub properties: Vec<(String, String)>,
}

/// The file's fields, before the host resolves them; `success_function` is cut (s3.md §9.1).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Raw {
    pub input: RawState,
    pub output: RawOutput,
    pub time: i32,
    pub copy_state: bool,
}

impl Raw {
    /// `PureDaisyRecipe.Serializer` / `StateCopyingPureDaisyRecipe.Serializer.fromJson`: `input`, `output`, `time` (default 150).
    pub(crate) fn parse(json: &Value, copy_state: bool) -> Result<Self, String> {
        let object = json.as_object().ok_or("recipe is not an object")?;
        let input = RawState::parse(object.get("input").ok_or("missing `input`")?)?;
        let output = if copy_state {
            RawOutput {
                block: core::string(object, "output")?.to_owned(),
                properties: Vec::new(),
            }
        } else {
            let state = object
                .get("output")
                .and_then(Value::as_object)
                .ok_or("missing object `output`")?;
            let properties = match state.get("properties") {
                None => Vec::new(),
                Some(properties) => properties
                    .as_object()
                    .ok_or("`properties` is not an object")?
                    .iter()
                    .map(|(name, value)| {
                        value
                            .as_str()
                            .map(|value| (name.clone(), value.to_owned()))
                            .ok_or_else(|| format!("property `{name}` is not a string"))
                    })
                    .collect::<Result<_, _>>()?,
            };
            RawOutput {
                block: core::string(state, "name")?.to_owned(),
                properties,
            }
        };
        let time = match object.get("time") {
            None => DEFAULT_TIME,
            Some(time) => time
                .as_i64()
                .and_then(|time| i32::try_from(time).ok())
                .ok_or("`time` is not an int")?,
        };
        Ok(Self {
            input,
            output,
            time,
            copy_state,
        })
    }
}

pub(crate) fn check(json: &Value) -> Result<(), String> {
    Raw::parse(json, false).map(|_| ())
}

pub(crate) fn check_copying(json: &Value) -> Result<(), String> {
    Raw::parse(json, true).map(|_| ())
}

pub(crate) fn decode(cx: &dyn ReloadContext, id: &str, json: &Value) -> Option<DaisyRecipe> {
    let raw = Raw::parse(
        json,
        json.get("type").and_then(Value::as_str) == Some(STATE_COPYING),
    )
    .ok()?;
    let block = cx.block_key(&raw.output.block)?;
    let constraints: Vec<StateConstraint> = raw
        .output
        .properties
        .iter()
        .map(|(name, value)| StateConstraint::new(name.as_str(), value.as_str()))
        .collect();
    Some(DaisyRecipe {
        id: id.to_owned(),
        input: raw.input.resolve(cx)?,
        output: BlockState::of(&cx.block_states(), block, &constraints).ok()?,
        time: raw.time,
        copy_state: raw.copy_state,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipes::core::tests::{jar_json, jar_recipes};

    fn parse(json: &Value) -> Result<Raw, String> {
        Raw::parse(json, json["type"] == STATE_COPYING)
    }

    #[test]
    fn every_jar_daisy_recipe_parses_with_the_default_time() {
        let recipes = jar_recipes("pure_daisy");
        assert_eq!(recipes.len(), 9);
        for (name, json) in &recipes {
            let raw = parse(json).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(raw.time, DEFAULT_TIME, "{name}");
        }
    }

    #[test]
    fn shipped_recipes_decode_as_upstream() {
        let rock = parse(&jar_json("data/botania/recipes/pure_daisy/livingrock.json")).unwrap();
        assert_eq!(rock.input, RawState::Block("minecraft:stone".into()));
        assert_eq!(
            rock.output,
            RawOutput {
                block: "botania:livingrock".into(),
                properties: vec![]
            }
        );
        assert!(!rock.copy_state);

        let wood = parse(&jar_json("data/botania/recipes/pure_daisy/livingwood.json")).unwrap();
        assert_eq!(wood.input, RawState::Tag("minecraft:logs".into()));
        assert_eq!(wood.output.block, "botania:livingwood_log");
        assert!(wood.copy_state);

        let snow = parse(&jar_json("data/botania/recipes/pure_daisy/snow_block.json")).unwrap();
        assert_eq!(snow.input, RawState::Block("minecraft:water".into()));
        assert_eq!(snow.output.block, "minecraft:snow_block");
    }

    #[test]
    fn output_properties_and_time_are_read() {
        let json: Value = mod_api::serde_json::from_str(
            r#"{"input":{"type":"block","block":"minecraft:stone"},"output":{"name":"minecraft:oak_log","properties":{"axis":"x"}},"time":20}"#,
        )
        .unwrap();
        let raw = Raw::parse(&json, false).unwrap();
        assert_eq!(
            raw.output.properties,
            vec![("axis".to_owned(), "x".to_owned())]
        );
        assert_eq!(raw.time, 20);
        assert!(Raw::parse(&json, true).is_err());
    }
}
