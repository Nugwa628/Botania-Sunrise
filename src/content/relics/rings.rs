//! Rings of Thor and Odin (docs/slices/s10.md §5.1–5.2; lane s10-rings).
use mod_api::{Host, PlayerRef};

use crate::module::BotaniaModule;

#[must_use]
pub fn has_thor(host: &dyn Host, player: PlayerRef) -> bool {
    let _ = (host, player);
    false
}

pub struct RingsModule;

impl BotaniaModule for RingsModule {}
