//! Manastar (`ManastarBlockEntity`; s9.md §3.19): wisps show whether the pools beside it are gaining or losing mana.
use std::cmp::Ordering;
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityClientTickEvent, BlockEntityPart, BlockEntityTickEvent,
    BlockEntityUpdateTagEvent, BlockKey, BlockPart, Compound, Host, LevelRef, Registrar,
    RegistrationContext, ServerHost, Tag,
};

use super::bergamute::plant_offset;
use crate::content::flowers::{KEY_TICKS_EXISTED, variant};
use crate::content::particles::{WISP, WispData, math_random};
use crate::content::pool;
use crate::module::BotaniaModule;
use crate::state::{self, compound, read_int, write_back};

const FLOWER: &str = "manastar";
const NAME: &str = "Manastar";
const SAMPLE_PERIOD: i32 = 60;
const KEY_LAST_MANA: &str = "lastMana";
const KEY_STATE: &str = "state";
/// `Direction.Plane.HORIZONTAL`: north, east, south, west.
const SIDES: [[i32; 3]; 4] = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]];

const NONE: i32 = 0;
const DECREASING: i32 = 1;
const INCREASING: i32 = 2;

/// The ground and floating block keys, in `variant::ids` order.
static KEYS: OnceLock<Vec<BlockKey>> = OnceLock::new();

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Manastar {
    ticks_existed: u32,
    last_mana: i32,
    state: i32,
}

impl Manastar {
    fn read(nbt: &Compound) -> Self {
        Self {
            ticks_existed: read_int(nbt, KEY_TICKS_EXISTED).cast_unsigned(),
            last_mana: read_int(nbt, KEY_LAST_MANA),
            state: read_int(nbt, KEY_STATE),
        }
    }

    fn fields(&self) -> Vec<(&'static str, Tag)> {
        vec![
            (
                KEY_TICKS_EXISTED,
                Tag::Int(self.ticks_existed.cast_signed()),
            ),
            (KEY_LAST_MANA, Tag::Int(self.last_mana)),
            (KEY_STATE, Tag::Int(self.state)),
        ]
    }

    /// `tickFlower`'s server half over this tick's pool total; answers whether the state changed.
    fn observe(&mut self, mana: i32) -> bool {
        self.ticks_existed = self.ticks_existed.wrapping_add(1);
        let state = match mana.cmp(&self.last_mana) {
            Ordering::Greater => INCREASING,
            Ordering::Less => DECREASING,
            Ordering::Equal => NONE,
        };
        let changed = state != self.state;
        self.state = state;
        if self.ticks_existed.cast_signed() % SAMPLE_PERIOD == 0 {
            self.last_mana = mana;
        }
        changed
    }
}

/// `tickFlower`'s client wisp for `state`: blue while gaining, red while losing, with `Math.random()` as `random`.
fn wisp(
    base: [f64; 3],
    state: i32,
    mut random: impl FnMut() -> f64,
) -> Option<([f64; 3], WispData, [f64; 3])> {
    if state == NONE || random() <= 0.6 {
        return None;
    }
    let (r, b) = if state == INCREASING {
        (0.05, 1.0)
    } else {
        (1.0, 0.05)
    };
    let data = WispData::new(random() as f32 / 7.0, r, 0.05, b);
    let at = [0.5, 0.75, 0.5].map(|from| from + random() * 0.2 - 0.1);
    let rise = f64::from(random() as f32 / 50.0);
    Some((
        std::array::from_fn(|i| base[i] + at[i]),
        data,
        [0.0, rise, 0.0],
    ))
}

fn pool_mana(host: &dyn Host, level: LevelRef, at: [i32; 3]) -> i32 {
    let Some(kind) = pool::variant_at(host, level, at) else {
        return 0;
    };
    host.block_entity(level, at)
        .and_then(|entity| entity.data(host))
        .map_or(0, |nbt| pool::read_variant(&nbt, kind).pool.mana)
}

fn neighbour_mana(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> i32 {
    SIDES.iter().fold(0, |sum, side| {
        sum.saturating_add(pool_mana(host, level, state::add(pos, *side)))
    })
}

fn line(pos: [i32; 3], saved: Manastar, pools: i32, time: i64) -> String {
    let Manastar {
        last_mana, state, ..
    } = saved;
    format!("{NAME} at {pos:?}: state {state}, lastMana {last_mana}, pools {pools}, t={time}")
}

pub struct ManastarModule;

impl BotaniaModule for ManastarModule {
    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let found = level.block(host, pos)?;
        if !KEYS.get()?.contains(&found) {
            return None;
        }
        let nbt = host.block_entity(level, pos)?.data(host)?;
        Some(line(
            pos,
            Manastar::read(&nbt),
            neighbour_mana(host, level, pos),
            level.game_time(host).unwrap_or(0),
        ))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let ids = variant::ids(FLOWER, false);
        let _ = KEYS.set(ids.iter().map(|id| r.block_key(id)).collect());
        let ty = r.block_entity_type(FLOWER).blocks(ids).build();
        let _ = r.block_entity_part(&ty, ManastarPart);
    }
}

/// Mods get no block event handler, so the state upstream sends as event 0 travels in the update tag.
struct ManastarPart;

#[mod_api::sunrise_part]
impl BlockPart for ManastarPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for ManastarPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, mut saved)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), Manastar::read(view.nbt())))
        else {
            return;
        };
        let changed = saved.observe(neighbour_mana(&*event.subject.host(), level, pos));
        write_back(event, saved.fields());
        if changed && let Some(handle) = event.subject.with_view(|view| view.handle()) {
            let _ = handle.sync(event.subject.host());
        }
    }

    fn block_entity_client_tick(&self, event: &mut BlockEntityClientTickEvent<'_>) {
        let Some((level, pos, state)) = event.subject.with_view(|view| {
            let state = read_int(view.nbt(), KEY_STATE);
            (view.level(), view.position(), state)
        }) else {
            return;
        };
        let host = event.subject.host();
        let ground = level.block(&*host, pos) == KEYS.get().and_then(|keys| keys.first().copied());
        let offset = if ground { plant_offset(pos) } else { [0.0; 3] };
        let base = std::array::from_fn(|i| f64::from(pos[i]) + offset[i]);
        let (Some(particle), Some((at, data, motion))) =
            (WISP.get(), wisp(base, state, math_random))
        else {
            return;
        };
        let _ = host.add_particle(&particle.options(data), at, motion);
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let saved = Manastar::read(event.entity.nbt());
        Some(compound(vec![(KEY_STATE, Tag::Int(saved.state))]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_compares_with_a_total_sampled_every_sixty_ticks() {
        let mut star = Manastar::default();
        assert!(star.observe(100));
        assert_eq!(star.state, INCREASING);
        for _ in 2..60 {
            assert!(!star.observe(100));
        }
        assert_eq!(star.last_mana, 0);
        assert!(!star.observe(100));
        assert_eq!((star.ticks_existed, star.last_mana), (60, 100));
        assert!(star.observe(100));
        assert_eq!(star.state, NONE);
        assert!(star.observe(40));
        assert_eq!(star.state, DECREASING);
        assert!(star.observe(101));
        assert_eq!(star.state, INCREASING);
    }

    #[test]
    fn the_saved_fields_round_trip() {
        let star = Manastar {
            ticks_existed: 61,
            last_mana: 5000,
            state: DECREASING,
        };
        assert_eq!(Manastar::read(&compound(star.fields())), star);
        assert_eq!(Manastar::read(&Compound::new()), Manastar::default());
    }

    #[test]
    fn a_gain_shines_blue_and_a_loss_red() {
        let (at, blue, motion) = wisp([1.0, 64.0, 2.0], INCREASING, || 0.7).unwrap();
        assert_eq!([blue.r, blue.g, blue.b], [0.05, 0.05, 1.0]);
        assert_eq!((blue.size, blue.max_age_mul), (0.7_f32 / 7.0, 1.0));
        assert_eq!(motion, [0.0, f64::from(0.7_f32 / 50.0), 0.0]);
        for (got, want) in at.into_iter().zip([1.54, 64.79, 2.54]) {
            assert!((got - want).abs() < 1.0e-9, "{got} != {want}");
        }
        let (_, red, _) = wisp([0.0; 3], DECREASING, || 0.7).unwrap();
        assert_eq!([red.r, red.g, red.b], [1.0, 0.05, 0.05]);
    }

    #[test]
    fn a_wisp_needs_a_change_and_a_roll_over_six_tenths() {
        assert!(wisp([0.0; 3], NONE, || 0.9).is_none());
        assert!(wisp([0.0; 3], INCREASING, || 0.6).is_none());
        assert!(wisp([0.0; 3], DECREASING, || 0.61).is_some());
    }

    #[test]
    fn the_readout_shows_the_state_and_totals() {
        let star = Manastar {
            ticks_existed: 3,
            last_mana: 500,
            state: INCREASING,
        };
        assert_eq!(
            line([1, 64, -3], star, 900, 99),
            "Manastar at [1, 64, -3]: state 2, lastMana 500, pools 900, t=99"
        );
    }
}
