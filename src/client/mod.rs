//! Client-only parts (renderers, particles, HUD); the coordinator adds each module's `mod` line and `MODULES` entry.
pub mod altar_hud;
pub mod apothecary_render;
pub mod burst_fx;
pub mod fx;
pub mod hud;
pub mod pool_render;
pub mod spreader_render;

use crate::module::BotaniaModule;

pub const MODULES: &[&dyn BotaniaModule] = &[
    &spreader_render::SpreaderRenderModule,
    &fx::FxModule,
    &burst_fx::BurstFxModule,
    &apothecary_render::ApothecaryRenderModule,
    &hud::HudModule,
    &altar_hud::AltarHudModule,
    &pool_render::PoolRenderModule,
];
