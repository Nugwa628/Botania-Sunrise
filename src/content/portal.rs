//! The Elven Gateway Core (`botania:alfheim_portal`, docs/slices/s8.md §1; lane s8-portal).
use mod_api::{HostBlockStates, LevelRef, ServerHost};

use crate::module::BotaniaModule;
use crate::state::read_int;

pub const ID: &str = "botania:alfheim_portal";
pub const NAME: &str = "Elven Gateway Core";
pub const STATE_PROPERTY: &str = "state";
pub const KEY_TICKS_OPEN: &str = "ticksOpen";
pub const KEY_TICKS_SINCE_LAST_ITEM: &str = "ticksSinceLastItem";
pub const KEY_STACK_COUNT: &str = "stackCount";

/// The fixed `/botania info` line for an Elven Gateway Core (s8.md §10.3).
#[must_use]
pub fn readout(
    state: &str,
    ticks_open: i32,
    ticks_since_last_item: i32,
    stack_count: i32,
    pos: [i32; 3],
) -> String {
    format!(
        "{NAME} at {pos:?}: state {state}, ticksOpen {ticks_open}, ticksSinceLastItem {ticks_since_last_item}, stacks {stack_count}"
    )
}

pub struct PortalModule;

impl BotaniaModule for PortalModule {
    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let block_state = level.block_state(host, pos)?;
        if block_state.block().id(host)? != ID {
            return None;
        }
        let states = host.block_states();
        let state = block_state
            .property(&states, STATE_PROPERTY)
            .ok()
            .flatten()
            .unwrap_or("off");
        let nbt = host.block_entity(level, pos)?.data(host)?;
        Some(readout(
            state,
            read_int(&nbt, KEY_TICKS_OPEN),
            read_int(&nbt, KEY_TICKS_SINCE_LAST_ITEM),
            read_int(&nbt, KEY_STACK_COUNT),
            pos,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readout_formats_portal_fields() {
        assert_eq!(
            readout("on_z", 65, 2, 3, [1, 64, -2]),
            "Elven Gateway Core at [1, 64, -2]: state on_z, ticksOpen 65, ticksSinceLastItem 2, stacks 3"
        );
    }
}
