//! The blocks and entities, one module each; the coordinator adds each new module's `mod` line and `MODULES` entry.
pub mod burst;
pub mod endoflame;
pub mod pool;
pub mod spreader;

use crate::module::BotaniaModule;

pub const MODULES: &[&dyn BotaniaModule] = &[
    &burst::BurstModule,
    &endoflame::EndoflameModule,
    &pool::PoolModule,
    &spreader::SpreaderModule,
];
