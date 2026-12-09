//! The homing magic missile entity (docs/slices/s10.md §3.2; lane s10-gaia-entities).
use mod_api::{EntityRef, LevelRef, ServerHost};

use crate::module::BotaniaModule;

pub const ID: &str = "botania:magic_missile";

pub fn spawn(
    host: &mut dyn ServerHost,
    level: LevelRef,
    owner: EntityRef,
    at: [f64; 3],
    evil: bool,
) -> Option<EntityRef> {
    let _ = (host, level, owner, at, evil);
    None
}

pub struct MissileModule;

impl BotaniaModule for MissileModule {}
