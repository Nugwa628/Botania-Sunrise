//! Recipe types and their machines; the coordinator adds each module's `mod` line and `MODULES` entry.
pub mod core;

use crate::module::BotaniaModule;

pub const MODULES: &[&dyn BotaniaModule] = &[&core::RecipeCoreModule];
