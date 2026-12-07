//! The blocks, one module each; the coordinator adds each new block's `mod` line and `MODULES` entry.
pub mod endoflame;
pub mod pool;
pub mod spreader;

use crate::module::BotaniaModule;

pub const MODULES: &[&dyn BotaniaModule] = &[
    &endoflame::EndoflameModule,
    &pool::PoolModule,
    &spreader::SpreaderModule,
];
