//! The livingrock and livingwood families: what their data cannot do, such as axe stripping (s3.md §3.3; lane s3-living).
use mod_api::{
    self, BlockKey, BlockPart, BlockState, Flow, Host, HostBlockStates, MapColorEvent, Registrar,
    RegistrationContext, ToolAbility, ToolModifiedStateEvent,
};

use crate::module::BotaniaModule;

/// `BotaniaBlocks.addAxeStripping` (`BotaniaBlocks:1549–1565`): each block and what an axe strips it to; the
/// glimmering pairs are cut (s3.md §9.1).
pub const STRIPPING: [(&str, &str); 5] = [
    ("botania:livingwood_log", "botania:stripped_livingwood_log"),
    ("botania:livingwood", "botania:stripped_livingwood"),
    (
        "botania:livingwood_stairs",
        "botania:stripped_livingwood_stairs",
    ),
    (
        "botania:livingwood_slab",
        "botania:stripped_livingwood_slab",
    ),
    (
        "botania:livingwood_wall",
        "botania:stripped_livingwood_wall",
    ),
];

pub const LIVINGWOOD_LOG: &str = "botania:livingwood_log";

/// `MapColor.f_283798_`, the log's end grain (`BotaniaBlocks:272`), which the planks and stripped log also use:
/// `TERRACOTTA_RED`; its bark, `f_283774_`, is the declared `PODZOL` (34). TODO: verify mapping.
pub const END_GRAIN_MAP_COLOR: u8 = 50;

pub struct LivingModule;

impl BotaniaModule for LivingModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for (from, to) in STRIPPING {
            let (from, to) = (r.block_key(from), r.block_key(to));
            r.block_part(from, Strip(to));
        }
        let log = r.block_key(LIVINGWOOD_LOG);
        r.block_part(log, LogMapColor);
    }
}

/// The Forge `BlockToolModificationEvent` listener (`ForgeCommonInitializer:363–367`): an axe strip turns the block
/// into its stripped form, keeping the properties both share (`Block.withPropertiesOf`).
struct Strip(BlockKey);

#[mod_api::sunrise_part]
impl BlockPart for Strip {
    fn tool_modified_state(&self, host: &dyn Host, event: &mut ToolModifiedStateEvent<'_>) -> Flow {
        if event.tool.ability == ToolAbility::AxeStrip
            && let Some(stripped) = with_properties_of(host, self.0, event.state)
        {
            *event.final_state = Some(stripped);
        }
        Flow::Continue
    }
}

/// `Block.withPropertiesOf`: `block`'s default state with each property `from` shares with it.
fn with_properties_of(host: &dyn Host, block: BlockKey, from: BlockState) -> Option<BlockState> {
    let states = host.block_states();
    let mut out = BlockState::of(&states, block, &[]).ok()?;
    let _ = from.visit_properties(&states, &mut |name, value| {
        if let Ok(next) = out.with(&states, name, value) {
            out = next;
        }
    });
    Some(out)
}

/// The log's `mapColor` function (`BotaniaBlocks:272`): end grain on the Y axis, bark otherwise.
struct LogMapColor;

#[mod_api::sunrise_part]
impl BlockPart for LogMapColor {
    fn map_color(&self, host: &dyn Host, event: &mut MapColorEvent) {
        if event.state.property(&host.block_states(), "axis") == Ok(Some("y")) {
            event.color = END_GRAIN_MAP_COLOR;
        }
    }
}
