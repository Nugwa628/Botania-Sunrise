//! The Gaia head floor and wall blocks and skull model (docs/slices/s10.md §4.3; lane s10-head).
use mod_api::{CreateSkullModelsEvent, RegistrationContext, SkullModel};

use crate::module::BotaniaModule;

pub const ID: &str = "botania:gaia_head";
pub const WALL_ID: &str = "botania:gaia_wall_head";
/// The skull type the item model's `minecraft:head` names.
pub const KIND: &str = "botania:gaia";
/// Vanilla's player head model layer: upstream's `GaiaHeadModel` is the same cube.
pub const LAYER: &str = "minecraft:player_head#main";
/// A skull model's texture is fixed when it is registered, so the head cannot follow the viewer's skin (row 10X2).
pub const TEXTURE: &str = "entity/player/wide/steve";

pub struct HeadModule;

impl HeadModule {
    /// The one skull type, for `Hooks::create_skull_models`.
    pub fn skull_models() -> Vec<SkullModel> {
        vec![SkullModel {
            kind: KIND.to_owned(),
            layer: LAYER.to_owned(),
            texture: TEXTURE.to_owned(),
        }]
    }
}

impl BotaniaModule for HeadModule {
    fn create_skull_models(&self, _: &RegistrationContext, event: &mut CreateSkullModelsEvent<'_>) {
        for model in Self::skull_models() {
            event.register(model);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = include_str!("../../../content/s10-head.toml");

    #[test]
    fn registers_one_gaia_skull_kind_on_the_player_head_layer() {
        let models = HeadModule::skull_models();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].kind, KIND);
        assert_eq!(models[0].layer, "minecraft:player_head#main");
        assert!(!models[0].texture.is_empty());
    }

    #[test]
    fn the_kind_is_not_a_built_in_vanilla_skull_type() {
        for vanilla in [
            "skeleton",
            "wither_skeleton",
            "player",
            "zombie",
            "creeper",
            "piglin",
            "dragon",
        ] {
            assert_ne!(KIND, format!("minecraft:{vanilla}"));
        }
    }

    #[test]
    fn the_item_model_names_the_registered_kind() {
        assert!(MANIFEST.contains(&format!("kind = \"{KIND}\"")));
    }

    #[test]
    fn both_blocks_have_a_blockstate_model_and_loot_table() {
        for list in ["blockstates", "loot_blocks"] {
            let line = MANIFEST
                .lines()
                .find(|line| line.starts_with(&format!("{list} = ")))
                .unwrap_or_else(|| panic!("{list}"));
            for id in [ID, WALL_ID] {
                let stem = id.strip_prefix("botania:").unwrap();
                assert!(line.contains(&format!("\"{stem}\"")), "{list} {stem}");
            }
        }
        for id in [ID, WALL_ID] {
            let stem = id.strip_prefix("botania:").unwrap();
            let header = format!("[authored.\"assets/botania/models/block/{stem}.json\"]");
            assert!(MANIFEST.contains(&header), "authored block model {stem}");
        }
    }

    #[test]
    fn the_wall_block_has_no_item_of_its_own_and_picks_the_head() {
        let header = "[authored.\"data/botania/sunrise/block/gaia_wall_head.json\"]";
        let body = &MANIFEST[MANIFEST.find(header).unwrap() + header.len()..];
        let body = &body[..body.find("\n\n").unwrap_or(body.len())];
        assert!(body.contains("template = \"minecraft:player_wall_head\""));
        assert!(body.contains("item = false"));
        assert!(body.contains("block_item = \"botania:gaia_head\""));
    }

    #[test]
    fn the_standing_head_is_equippable_on_the_head() {
        let header = "[authored.\"data/botania/sunrise/block/gaia_head.json\"]";
        let body = &MANIFEST[MANIFEST.find(header).unwrap() + header.len()..];
        let body = &body[..body.find("\n\n").unwrap_or(body.len())];
        assert!(body.contains("template = \"minecraft:player_head\""));
        assert!(body.contains("slot = \"head\""));
        assert!(body.contains("\"minecraft:rarity\" = \"uncommon\""));
    }
}
