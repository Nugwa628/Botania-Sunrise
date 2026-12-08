//! The livingrock, livingwood and dreamwood families: what their data cannot do, such as axe stripping (s3.md §3.3, s8.md §6.1).
use mod_api::{
    self, BlockKey, BlockPart, BlockState, Flow, Host, HostBlockStates, MapColorEvent, Registrar,
    RegistrationContext, ToolAbility, ToolModifiedStateEvent,
};

use crate::module::BotaniaModule;

/// `BotaniaBlocks.addAxeStripping` (`BotaniaBlocks:1549–1565`): each block and what an axe strips it to.
pub const STRIPPING: [(&str, &str); 14] = [
    ("botania:livingwood_log", "botania:stripped_livingwood_log"),
    (
        "botania:glimmering_livingwood_log",
        "botania:glimmering_stripped_livingwood_log",
    ),
    ("botania:livingwood", "botania:stripped_livingwood"),
    (
        "botania:glimmering_livingwood",
        "botania:glimmering_stripped_livingwood",
    ),
    ("botania:dreamwood_log", "botania:stripped_dreamwood_log"),
    (
        "botania:glimmering_dreamwood_log",
        "botania:glimmering_stripped_dreamwood_log",
    ),
    ("botania:dreamwood", "botania:stripped_dreamwood"),
    (
        "botania:glimmering_dreamwood",
        "botania:glimmering_stripped_dreamwood",
    ),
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
    (
        "botania:dreamwood_stairs",
        "botania:stripped_dreamwood_stairs",
    ),
    ("botania:dreamwood_slab", "botania:stripped_dreamwood_slab"),
    ("botania:dreamwood_wall", "botania:stripped_dreamwood_wall"),
];

/// The logs coloured by axis; the glimmering one copies the plain log's properties (`BotaniaBlocks:272–274`).
pub const AXIS_COLOURED_LOGS: [&str; 2] = [
    "botania:livingwood_log",
    "botania:glimmering_livingwood_log",
];

/// `MapColor.f_283798_`, the end grain, read as `TERRACOTTA_RED`; bark is the declared `PODZOL`. TODO: verify mapping.
pub const END_GRAIN_MAP_COLOR: u8 = 50;

pub struct LivingModule;

impl BotaniaModule for LivingModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for (from, to) in STRIPPING {
            let (from, to) = (r.block_key(from), r.block_key(to));
            r.block_part(from, Strip(to));
        }
        for log in AXIS_COLOURED_LOGS {
            let log = r.block_key(log);
            r.block_part(log, LogMapColor);
        }
    }
}

/// `ForgeCommonInitializer:363–367`: an axe strip keeps the properties both blocks share (`Block.withPropertiesOf`).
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

#[cfg(test)]
mod tests {
    use super::*;

    const LIVING: &str = include_str!("../../content/s3-living.toml");
    const DREAMWOOD: &str = include_str!("../../content/s8-dreamwood.toml");

    fn declaration(manifest: &'static str, id: &str) -> Option<&'static str> {
        let name = id.strip_prefix("botania:").expect("a botania id");
        let header = format!("[authored.\"data/botania/sunrise/block/{name}.json\"]\n");
        let body = &manifest[manifest.find(&header)? + header.len()..];
        Some(body.split("\n[").next().unwrap_or(body))
    }

    fn declared(id: &str) -> &'static str {
        declaration(LIVING, id)
            .or_else(|| declaration(DREAMWOOD, id))
            .unwrap_or_else(|| panic!("{id} is declared by no manifest"))
    }

    #[test]
    fn stripping_covers_every_upstream_pair() {
        let mut sources: Vec<_> = STRIPPING.iter().map(|(from, _)| *from).collect();
        sources.sort_unstable();
        sources.dedup();
        assert_eq!(sources.len(), STRIPPING.len());
        for (from, to) in STRIPPING {
            let wood = if from.contains("dreamwood") {
                "dreamwood"
            } else {
                "livingwood"
            };
            assert_eq!(to, from.replace(wood, &format!("stripped_{wood}")));
            declared(from);
            declared(to);
        }
    }

    #[test]
    fn the_manifest_declares_the_26_blocks() {
        let headers = DREAMWOOD.matches("[authored.\"data/botania/sunrise/block/");
        assert_eq!(headers.count(), 26);
    }

    #[test]
    fn stripped_glimmering_wood_is_dimmer() {
        for (from, to) in STRIPPING {
            if from.contains("glimmering") {
                assert!(declared(from).contains("light = 12,"), "{from}");
                assert!(declared(to).contains("light = 8,"), "{to}");
            } else {
                assert!(!declared(from).contains("light = "), "{from}");
                assert!(!declared(to).contains("light = "), "{to}");
            }
        }
    }

    #[test]
    fn axis_coloured_logs_declare_the_bark_colour() {
        for id in AXIS_COLOURED_LOGS {
            assert!(declared(id).contains("map_color = 34,"), "{id}");
        }
    }
}
