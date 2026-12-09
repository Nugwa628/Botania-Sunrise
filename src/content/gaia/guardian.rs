//! The Gaia Guardian entity body and state attachment (docs/slices/s10.md §2.0–2.1; lane s10-guardian-body).
use mod_api::{EntityRef, Host, ServerHost};

use super::Arena;
use crate::module::BotaniaModule;

pub const ID: &str = "botania:doppleganger";

#[must_use]
pub fn is_guardian(host: &dyn Host, entity: EntityRef) -> bool {
    let _ = (host, entity);
    false
}

#[must_use]
pub fn arena_of(host: &dyn Host, entity: EntityRef) -> Option<Arena> {
    let _ = (host, entity);
    None
}

#[must_use]
pub fn readout(host: &dyn ServerHost, entity: EntityRef) -> Option<String> {
    let _ = (host, entity);
    None
}

pub struct GuardianModule;

impl BotaniaModule for GuardianModule {}
