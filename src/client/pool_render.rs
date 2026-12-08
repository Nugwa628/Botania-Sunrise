//! The Fabulous Mana Pool's tinted body (`ManaPoolBlockEntityRenderer:61–75`) and the wisps of a pool charging or draining an item.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError, RwLock};

use mod_api::{
    self, BlockEntityPart, BlockEntitySubmitEvent, BlockPart, ClientHost, ClientReloadHost,
    ClientResourcesReloadedEvent, ClientSetupContext, ClientSetupEvent, Identifier, LevelRef,
    ModelRef, Registrar, RegistrationContext, ServerHost, StandaloneModelsEvent,
};

use crate::content::particles::{WISP, WispData, math_random};
use crate::content::pool::{self, FABULOUS_ID};
use crate::module::BotaniaModule;

/// `serverTick` restarts a transferring item's effect every 10 ticks (`PoolBE:407–410`).
const FLOW_PERIOD: i64 = 10;
/// Block events 1 and 2 run the effect for 15 ticks (`PoolBE:236–243`).
const FLOW_TICKS: u8 = 15;
/// `addManaFlowParticle`'s wisp (`PoolBE:339`).
const FLOW_SIZE: f32 = 0.1;
const FLOW_GREEN: f32 = 0.776_470_6;
const FLOW_GRAVITY: f64 = 0.003_f32 as f64;
/// The wisp's `maxAgeMul` per tick of flight (`PoolBE:339`).
const FLOW_AGE_PER_TICK: f64 = 0.025;
/// What `client::fx` keeps of a wisp's velocity each tick.
const WISP_DRAG: f64 = 0.98;

/// One running effect: its direction and the item's quantised place in the pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Flow {
    charging: bool,
    cell: u8,
}

type Flows = HashMap<(LevelRef, [i32; 3]), HashMap<Flow, u8>>;

/// Upstream's client-side `chargingParticles` and `drainingParticles`, kept by the server that sends the wisps.
static FLOWS: LazyLock<Mutex<Flows>> = LazyLock::new(Mutex::default);

/// `encodeRelativeItemPosition` (`PoolBE:438–446`): `offset` from the pool's corner, in 3 + 2 + 3 bits.
fn item_cell(offset: [f64; 3]) -> u8 {
    let side = |c: f64| (7.0 * c.clamp(0.0, 1.0)).round() as u8;
    let height = (0.125 + 0.875 * offset[1]).clamp(0.125, 0.9);
    // `4 - Mth.ceillog2(n)` for `n` from 2 to 13.
    let level = 4
        - ((14 - (14.0 * height) as u32)
            .next_power_of_two()
            .trailing_zeros() as u8);
    side(offset[0]) | level << 3 | side(offset[2]) << 5
}

/// `decodeRelativeItemPosition` (`PoolBE:453–461`): the item is drawn no lower than half the pool's `fill`.
fn cell_offset(cell: u8, fill: f64) -> [f64; 3] {
    let level = (cell >> 3) & 3;
    [
        f64::from(cell & 7) / 7.0,
        (1.0 - 0.875 / f64::from(1_u8 << level)).max(0.5 * fill),
        f64::from(cell >> 5) / 7.0,
    ]
}

/// One wisp of `flow` (`PoolBE:291–302`, `:313`, `:328–341`), relative to the pool's corner, flying straight where upstream arcs.
fn flow_wisp(
    flow: Flow,
    fill: f64,
    mut random: impl FnMut() -> f64,
) -> ([f64; 3], [f64; 3], WispData) {
    let [x, y, z] = cell_offset(flow.cell, fill);
    let item = [
        x + 0.1 * random() - 0.05,
        y + 0.1 * random() + 0.25,
        z + 0.1 * random() - 0.05,
    ];
    let (start, end) = if flow.charging {
        let surface = [0.1 + 0.8 * random(), 0.1 + 0.4 * fill, 0.1 + 0.8 * random()];
        (surface, item)
    } else {
        let surface = [0.05 + 0.9 * random(), 0.35 * fill, 0.05 + 0.9 * random()];
        (item, surface)
    };
    // The flight time of upstream's arc, which sets how long the wisp lives.
    let apex = start[1].max(end[1]) - end[1] + 0.05 * random();
    let rise = start[1] - end[1];
    let up = (2.0 * FLOW_GRAVITY * (apex - rise)).sqrt();
    let flight = (up + (2.0 * FLOW_GRAVITY * apex).sqrt()) / FLOW_GRAVITY;
    let reach = (1.0 - WISP_DRAG) / (1.0 - WISP_DRAG.powf(flight));
    let motion = std::array::from_fn(|i| (end[i] - start[i]) * reach);
    let data = WispData {
        max_age_mul: (FLOW_AGE_PER_TICK * flight) as f32,
        ..WispData::new(FLOW_SIZE, 0.0, FLOW_GREEN, 1.0)
    };
    (start, motion, data)
}

/// One tick of `displayChargingParticles` (`PoolBE:272–309`): the effects that send a wisp now; an empty pool stops charging ones.
fn step(flows: &mut HashMap<Flow, u8>, empty: bool) -> Vec<Flow> {
    let mut due = Vec::new();
    flows.retain(|flow, left| {
        if empty && flow.charging {
            return false;
        }
        *left -= 1;
        if *left % 2 == 0 {
            due.push(*flow);
        }
        *left > 0
    });
    due
}

/// Mana moved between the pool at `pos` and an item at `item`: on every tenth tick `now`, (re)start its effect.
pub fn start_flow(level: LevelRef, pos: [i32; 3], item: [f64; 3], charging: bool, now: i64) {
    if now % FLOW_PERIOD != 0 {
        return;
    }
    let cell = item_cell(std::array::from_fn(|i| item[i] - f64::from(pos[i])));
    FLOWS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry((level, pos))
        .or_default()
        .insert(Flow { charging, cell }, FLOW_TICKS);
}

/// Send this tick's wisps for the pool at `pos`, which holds `mana` of `cap`.
pub fn tick_flows(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], mana: i32, cap: i32) {
    let due = {
        let mut flows = FLOWS.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(running) = flows.get_mut(&(level, pos)) else {
            return;
        };
        let due = step(running, mana == 0);
        if running.is_empty() {
            flows.remove(&(level, pos));
        }
        due
    };
    let Some(wisp) = WISP.get() else {
        return;
    };
    let fill = f64::from(mana as f32 / cap as f32);
    for flow in due {
        let (offset, motion, data) = flow_wisp(flow, fill, math_random);
        let at = std::array::from_fn(|i| f64::from(pos[i]) + offset[i]);
        // A zero count sends one particle moving along `spread` times `speed`.
        level.send_particles(host, &wisp.options(data), None, at, motion, 1.0, 0);
    }
}

/// Drop the effects of the pools `keep` refuses.
pub fn retain_flows(keep: impl Fn(&(LevelRef, [i32; 3])) -> bool) {
    FLOWS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|at, _| keep(at));
}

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

    /// Where a wisp is after `ticks` of `client::fx`'s motion.
    fn flown(start: [f64; 3], mut motion: [f64; 3], ticks: i32) -> [f64; 3] {
        let mut at = start;
        for _ in 0..ticks {
            at = std::array::from_fn(|i| at[i] + motion[i]);
            motion = motion.map(|c| c * WISP_DRAG);
        }
        at
    }

    #[test]
    fn an_item_is_quantised_into_eight_by_four_by_eight_cells() {
        assert_eq!(item_cell([0.0, 0.0, 0.0]), 0);
        assert_eq!(item_cell([1.0, 0.0, 1.0]), 7 | 7 << 5);
        assert_eq!(item_cell([-3.0, -1.0, 9.0]), 7 << 5);
        assert_eq!(item_cell([0.5, 0.0625, 0.5]), 4 | 4 << 5);
        let level = |y: f64| (item_cell([0.0, y, 0.0]) >> 3) & 3;
        assert_eq!(
            [0.0, 0.3, 0.5, 0.75, 1.0].map(level),
            [0, 0, 1, 2, 3],
            "levels by height"
        );
    }

    #[test]
    fn a_cell_decodes_to_the_item_height_or_half_the_fill() {
        let cell = 7 | 2 << 3 | 3 << 5;
        let [x, y, z] = cell_offset(cell, 0.0);
        assert_eq!((x, y, z), (1.0, 0.78125, 3.0 / 7.0));
        assert_eq!(cell_offset(0, 0.0)[1], 0.125);
        assert_eq!(cell_offset(0, 1.0)[1], 0.5);
    }

    #[test]
    fn an_effect_sends_a_wisp_every_other_tick_for_fifteen_ticks() {
        let flow = Flow {
            charging: true,
            cell: 9,
        };
        let mut flows = HashMap::from([(flow, FLOW_TICKS)]);
        let sent: Vec<bool> = (0..15)
            .map(|_| !step(&mut flows, false).is_empty())
            .collect();
        let expected: Vec<bool> = (0..15).map(|tick| tick % 2 == 0).collect();
        assert_eq!(sent, expected);
        assert!(flows.is_empty());
    }

    #[test]
    fn an_empty_pool_stops_charging_effects_but_not_draining_ones() {
        let charging = Flow {
            charging: true,
            cell: 0,
        };
        let draining = Flow {
            charging: false,
            cell: 0,
        };
        let mut flows = HashMap::from([(charging, FLOW_TICKS), (draining, FLOW_TICKS)]);
        assert_eq!(step(&mut flows, true), [draining]);
        assert_eq!(flows.keys().collect::<Vec<_>>(), [&draining]);
    }

    #[test]
    fn wisps_leave_the_pool_for_the_item_when_charging_and_return_when_draining() {
        let cell = item_cell([0.5, 0.0625, 0.5]);
        let (fill, side) = (0.5, 4.0 / 7.0);
        let item = [side, 0.25 + 0.05 + 0.25, side];
        for (charging, surface) in [(true, [0.5, 0.3, 0.5]), (false, [0.5, 0.175, 0.5])] {
            let (start, motion, data) = flow_wisp(Flow { charging, cell }, fill, || 0.5);
            let (from, to) = if charging {
                (surface, item)
            } else {
                (item, surface)
            };
            let flight = f64::from(data.max_age_mul) / FLOW_AGE_PER_TICK;
            let end = flown(start, motion, flight.round() as i32);
            for i in 0..3 {
                assert!((start[i] - from[i]).abs() < 1e-9, "{charging} {start:?}");
                assert!((end[i] - to[i]).abs() < 0.01, "{charging} {end:?}");
            }
            assert_eq!(
                (data.size, data.r, data.g, data.b),
                (0.1, 0.0, FLOW_GREEN, 1.0)
            );
        }
    }

    #[test]
    fn a_wisp_lives_as_long_as_upstreams_arc_flies() {
        let flow = Flow {
            charging: false,
            cell: 0,
        };
        let (_, _, data) = flow_wisp(flow, 0.0, || 0.5);
        // From y 0.425 to the empty pool's floor, with an apex 0.025 above the start.
        let up = (2.0 * FLOW_GRAVITY * 0.025).sqrt();
        let down = (2.0 * FLOW_GRAVITY * 0.45).sqrt();
        let flight = (up + down) / FLOW_GRAVITY;
        assert!((f64::from(data.max_age_mul) - 0.025 * flight).abs() < 1e-5);
    }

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
