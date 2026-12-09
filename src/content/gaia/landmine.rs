//! The Gaia Guardian's magic landmine ("Gaia Trap") entity (docs/slices/s10.md §3.1; lane s10-gaia-entities).
use mod_api::{EntityRef, LevelRef, ServerHost};

use crate::module::BotaniaModule;

pub const ID: &str = "botania:magic_landmine";

pub fn spawn(
    host: &mut dyn ServerHost,
    level: LevelRef,
    summoner: EntityRef,
    at: [f64; 3],
) -> Option<EntityRef> {
    let _ = (host, level, summoner, at);
    None
}

pub struct LandmineModule;

impl BotaniaModule for LandmineModule {}
