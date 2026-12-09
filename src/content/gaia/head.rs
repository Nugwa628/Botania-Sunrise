//! The Gaia head floor and wall blocks and skull model (docs/slices/s10.md §4.3; lane s10-head).
use crate::module::BotaniaModule;

pub const ID: &str = "botania:gaia_head";
pub const WALL_ID: &str = "botania:gaia_wall_head";

pub struct HeadModule;

impl BotaniaModule for HeadModule {}
