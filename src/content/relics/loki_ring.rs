//! Ring of Loki cursor editing, placement and multi-block breaking (docs/slices/s10.md §5.3; lane s10-loki).
use mod_api::{ItemStackView, PlayerRef, ServerHost};

use crate::module::BotaniaModule;

pub fn break_on_all_cursors(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    pos: [i32; 3],
    tool: &ItemStackView<'_>,
) {
    let _ = (host, player, pos, tool);
}

pub struct LokiModule;

impl BotaniaModule for LokiModule {}
