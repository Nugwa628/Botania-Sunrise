//! `botania:orechid`, `botania:orechid_ignem` and `botania:marimorphosis` recipes (s9.md §3.10, §6; lane s9-orechid).
use mod_api::serde_json::Value;
use mod_api::{BlockState, Host, LevelRef, ReloadContext};

use super::core::StateIngredient;

pub const TYPE: &str = "botania:orechid";
pub const IGNEM_TYPE: &str = "botania:orechid_ignem";
pub const MARIMORPHOSIS_TYPE: &str = "botania:marimorphosis";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OreKind {
    Orechid,
    OrechidIgnem,
    Marimorphosis,
}

pub struct OreRecipe {
    pub id: String,
    pub kind: OreKind,
    pub input: StateIngredient,
    pub output: BlockState,
    pub weight: i32,
    pub biome_bonus: Option<i32>,
    pub biome_bonus_tag: Option<String>,
}

impl OreRecipe {
    #[must_use]
    pub fn weight(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> i32 {
        let _ = (host, level, pos);
        self.weight
    }
}

pub fn check(json: &Value) -> Result<(), String> {
    let _ = json;
    Err("orechid recipe parser stub".into())
}

pub fn check_ignem(json: &Value) -> Result<(), String> {
    let _ = json;
    Err("orechid_ignem recipe parser stub".into())
}

pub fn check_marimorphosis(json: &Value) -> Result<(), String> {
    let _ = json;
    Err("marimorphosis recipe parser stub".into())
}

pub(crate) fn decode(
    cx: &dyn ReloadContext,
    kind: OreKind,
    id: &str,
    json: &Value,
) -> Option<OreRecipe> {
    let _ = (cx, kind, id, json);
    None
}
