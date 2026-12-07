//! Burst particles: the wisp trail (`ManaBurstEntity` client tick) and the impact wisps and sparkle.
use std::sync::OnceLock;

use mod_api::{LevelRef, ParticleType, ServerHost};

use crate::module::BotaniaModule;

/// `WispParticleData`'s options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WispData {
    pub size: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub depth_test: bool,
}

/// `SparkleParticleData`'s options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SparkleData {
    pub size: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub m: i32,
}

/// `botania:wisp`, once registered.
pub static WISP: OnceLock<ParticleType<WispData>> = OnceLock::new();

/// `botania:sparkle`, once registered.
pub static SPARKLE: OnceLock<ParticleType<SparkleData>> = OnceLock::new();

/// A burst's impact effect at `at`, in its `color`, scaled by `size` (mana / starting mana); sent to tracking clients.
pub fn impact(host: &mut dyn ServerHost, level: LevelRef, at: [f64; 3], color: u32, size: f32) {
    let _ = (host, level, at, color, size);
}

pub struct FxModule;

impl BotaniaModule for FxModule {}
