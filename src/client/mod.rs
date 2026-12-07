//! Client-only parts (renderers, particles, HUD); the coordinator adds each module's `mod` line and `MODULES` entry.
use crate::module::BotaniaModule;

pub const MODULES: &[&dyn BotaniaModule] = &[];
