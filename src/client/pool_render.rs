//! The Fabulous Mana Pool's block-entity renderer (`ManaPoolBlockEntityRenderer:61–75`): the pool's body tinted with a cycling hue.
use std::sync::RwLock;

use mod_api::{
    self, BlockEntityPart, BlockEntitySubmitEvent, BlockPart, ClientHost, ClientReloadHost,
    ClientResourcesReloadedEvent, ClientSetupContext, ClientSetupEvent, Identifier, ModelRef,
    Registrar, RegistrationContext, StandaloneModelsEvent,
};

use crate::content::pool::{self, FABULOUS_ID};
use crate::module::BotaniaModule;

/// The fabulous pool's block model, whose faces all carry tint index 0; the block itself draws no model (`ENTITYBLOCK_ANIMATED`).
pub const MODEL: &str = "botania:block/fabulous_pool";

/// `time *= 0.005F`: the hue turns once every 200 ticks.
const HUE_PER_TICK: f32 = 0.005;
/// `new Random(x ^ y ^ z).nextInt(100000)`: each pool starts at its own hue.
const PHASE_RANGE: i32 = 100_000;

/// The model resolved for the current resources; `None` until `client_setup` or when it failed to bake.
static BODY: RwLock<Option<ModelRef>> = RwLock::new(None);

fn resolve_body(host: &dyn ClientReloadHost) {
    let model = Identifier::parse(MODEL)
        .ok()
        .and_then(|id| host.render_assets().model(&id).ok());
    if let Ok(mut body) = BODY.write() {
        *body = model;
    }
}

fn body() -> Option<ModelRef> {
    BODY.read().ok().and_then(|body| *body)
}

/// `java.util.Random(seed).nextInt(bound)` for a bound that is not a power of two.
#[must_use]
pub fn java_next_int(seed: i64, bound: i32) -> i32 {
    const MULTIPLIER: i64 = 0x5_DEEC_E66D;
    const MASK: i64 = (1 << 48) - 1;
    let mut state = (seed ^ MULTIPLIER) & MASK;
    loop {
        state = state.wrapping_mul(MULTIPLIER).wrapping_add(0xB) & MASK;
        let bits = (state >> 17) as i32;
        let value = bits % bound;
        // Java rejects a draw from the incomplete last block through int overflow.
        if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
            return value;
        }
    }
}

/// The per-pool phase of the rainbow: `new Random(x ^ y ^ z).nextInt(100000)`.
#[must_use]
pub fn phase(pos: [i32; 3]) -> i32 {
    java_next_int(i64::from(pos[0] ^ pos[1] ^ pos[2]), PHASE_RANGE)
}

/// The hue (0 to 1) at `time` client ticks: `Mth.frac((time + phase) * 0.005)`.
#[must_use]
pub fn hue(time: f64, pos: [i32; 3]) -> f32 {
    let t = (time as f32 + phase(pos) as f32) * HUE_PER_TICK;
    t - t.floor()
}

/// `Mth.hsvToRgb`.
#[must_use]
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> u32 {
    let sector = (h * 6.0) as i32 % 6;
    let f = h * 6.0 - sector as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match sector {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    let channel = |c: f32| ((c * 255.0) as i32).clamp(0, 255) as u32;
    channel(r) << 16 | channel(g) << 8 | channel(b)
}

/// The opaque `0xAARRGGBB` tint of the pool at `pos` at `time` client ticks: saturation 0.6, value 1.
#[must_use]
pub fn tint(time: f64, pos: [i32; 3]) -> u32 {
    0xFF00_0000 | hsv_to_rgb(hue(time, pos), 0.6, 1.0)
}

pub struct PoolRenderModule;

impl BotaniaModule for PoolRenderModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let ty = r.block_entity_type_key(pool::ID);
        let _ = r.block_entity_part(&ty, FabulousRenderPart);
    }

    fn standalone_models(&self, _: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        event.register_model(MODEL);
    }

    fn client_setup(&self, cx: &mut dyn ClientSetupContext, _: &mut ClientSetupEvent) {
        resolve_body(cx);
    }

    fn client_resources_reloaded(
        &self,
        cx: &dyn ClientReloadHost,
        _: &mut ClientResourcesReloadedEvent,
    ) {
        resolve_body(cx);
    }
}

/// Draws only for the fabulous pool: the shared pool block entity type serves the other three pools, whose block models draw themselves.
struct FabulousRenderPart;

#[mod_api::sunrise_part]
impl BlockPart for FabulousRenderPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for FabulousRenderPart {
    fn block_entity_submit(&self, _: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        if event.block != FABULOUS_ID {
            return;
        }
        let Some(body) = body() else {
            return;
        };
        let tint = tint(event.draw.animation_time(), event.pos);
        let _ = event.draw.model(body, tint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_random_matches_known_values() {
        assert_eq!(java_next_int(42, 100_000), 31_130);
        assert_eq!(java_next_int(0, 100_000), 41_360);
    }

    #[test]
    fn the_phase_is_below_the_range_and_differs_per_pool() {
        let here = phase([3, 64, -7]);
        assert!((0..PHASE_RANGE).contains(&here));
        assert_ne!(here, phase([4, 64, -7]));
        assert_eq!(phase([5, 5, 5]), phase([5, 5, 5]));
    }

    #[test]
    fn the_phase_of_a_negative_xor_is_not_negative() {
        for pos in [[-1, -1, -1], [-100, 3, 50], [i32::MIN, 0, 0], [0, 0, 0]] {
            assert!((0..PHASE_RANGE).contains(&phase(pos)), "{pos:?}");
        }
    }

    #[test]
    fn hsv_matches_the_vanilla_sectors() {
        // 1 - 0.6f32 is just under 0.4, so the truncated floor channel is 101, as in Java's float maths.
        assert_eq!(hsv_to_rgb(0.0, 0.6, 1.0), 0xFF_6565);
        assert_eq!(hsv_to_rgb(0.5, 0.6, 1.0), 0x65_FFFF);
        assert_eq!(hsv_to_rgb(0.0, 0.0, 1.0), 0xFF_FFFF);
        assert_eq!(hsv_to_rgb(0.0, 1.0, 0.0), 0);
        assert_eq!(hsv_to_rgb(0.25, 1.0, 1.0), 0x7F_FF00);
    }

    #[test]
    fn the_hue_turns_once_every_two_hundred_ticks() {
        let pos = [0, 64, 0];
        let start = phase(pos) as f32 * HUE_PER_TICK;
        let first = hue(0.0, pos);
        assert!((first - (start - start.floor())).abs() < 1e-3);
        assert!((hue(200.0, pos) - first).abs() < 2e-3);
        assert!(hue(50.0, pos) != first);
        for time in [0.0, 1.0, 199.5, 123_456.7] {
            assert!((0.0..1.0).contains(&hue(time, pos)), "{time}");
        }
    }

    #[test]
    fn the_tint_is_opaque_and_saturated_at_six_tenths() {
        for time in [0.0, 33.0, 80.0, 150.0] {
            let tint = tint(time, [9, 70, 9]);
            assert_eq!(tint >> 24, 0xFF);
            let (r, g, b) = ((tint >> 16) & 0xFF, (tint >> 8) & 0xFF, tint & 0xFF);
            assert_eq!(r.max(g).max(b), 0xFF, "{tint:08X}");
            assert_eq!(r.min(g).min(b), 101, "{tint:08X}");
        }
    }
}
