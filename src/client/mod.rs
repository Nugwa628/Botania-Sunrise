//! Client-only parts (renderers, particles, HUD); the coordinator adds each module's `mod` line and `MODULES` entry.
pub mod altar_hud;
pub mod apothecary_render;
pub mod armor_render;
pub mod babylon_render;
pub mod burst_fx;
pub mod enchanter_render;
pub mod floating_render;
pub mod fx;
pub mod gaia_fx;
pub mod guardian_render;
pub mod hud;
pub mod loki_render;
pub mod mana_item_render;
pub mod pixie_render;
pub mod pool_render;
pub mod portal_render;
pub mod pylon_render;
pub mod spark_render;
pub mod spreader_render;
pub mod terra_plate_render;

use crate::module::BotaniaModule;

pub const MODULES: &[&dyn BotaniaModule] = &[
    &spreader_render::SpreaderRenderModule,
    &fx::FxModule,
    &burst_fx::BurstFxModule,
    &apothecary_render::ApothecaryRenderModule,
    &hud::HudModule,
    &altar_hud::AltarHudModule,
    &pool_render::PoolRenderModule,
    &spark_render::SparkRenderModule,
    &enchanter_render::EnchanterRenderModule,
    &pylon_render::PylonRenderModule,
    &terra_plate_render::TerraPlateRenderModule,
    &armor_render::ArmorRenderModule,
    &mana_item_render::ManaItemRenderModule,
    &pixie_render::PixieRenderModule,
    &portal_render::PortalRenderModule,
    &floating_render::FloatingRenderModule,
    &guardian_render::GuardianRenderModule,
    &gaia_fx::GaiaFxModule,
    &loki_render::LokiRenderModule,
    &babylon_render::BabylonRenderModule,
];
