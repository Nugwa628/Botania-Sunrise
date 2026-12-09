//! Bergamute (`BergamuteBlockEntity`, `SoundEngineMixin`; s9.md §3.1); vibration occlusion is engine-blocked (G2, O6).
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};

use mod_api::{
    self, BlockEntityClientTickEvent, BlockEntityPart, BlockEntityTickEvent,
    BlockEntityUpdateTagEvent, BlockKey, BlockPart, ClientHost, Compound, Host, LevelRef,
    PlaySoundEvent, Registrar, RegistrationContext, ServerHost, SoundSource, Tag,
};

use crate::content::flowers::variant;
use crate::content::particles::{SPARKLE, SparkleData, math_random};
use crate::module::BotaniaModule;
use crate::state::{compound, read_bool, write_back};

const FLOWER: &str = "bergamute";
const NAME: &str = "Bergamute";
const RANGE: i32 = 4;
/// `SoundEngineMixin` asks `getBergamutesNearby` for at most eight.
const MAX_STACKED: usize = 8;
/// `BergamuteBlockEntity.particle`: colour 50943 for 5 ticks of `m`.
const SPARKLE_RGB: [f32; 3] = [0.0, 198.0 / 255.0, 1.0];
const SPARKLE_M: i32 = 5;
const KEY_POWERED: &str = "powered";

/// The ground and floating block keys, in `variant::ids` order.
static KEYS: OnceLock<Vec<BlockKey>> = OnceLock::new();

type Heard = HashMap<(LevelRef, [i32; 3]), bool>;

/// Each Bergamute this client has ticked, with whether redstone silences it (upstream's `clientFlowers`).
static HEARD: LazyLock<Mutex<Heard>> = LazyLock::new(Mutex::default);

fn heard() -> MutexGuard<'static, Heard> {
    HEARD.lock().unwrap_or_else(PoisonError::into_inner)
}

fn holds(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    level
        .block(host, pos)
        .is_some_and(|found| KEYS.get().is_some_and(|keys| keys.contains(&found)))
}

/// `Mth.getSeed`-based `BlockState.getOffset` of a ground flower, which `emitParticle` adds; a floating one has none.
pub(super) fn plant_offset(pos: [i32; 3]) -> [f64; 3] {
    let seed =
        i64::from(pos[0].wrapping_mul(3_129_871)) ^ i64::from(pos[2]).wrapping_mul(116_129_781);
    let seed = seed
        .wrapping_mul(seed)
        .wrapping_mul(42_317_861)
        .wrapping_add(seed.wrapping_mul(11))
        >> 16;
    let axis = |bits: i64| (f64::from((bits & 15) as f32 / 15.0) - 0.5) * 0.5;
    [axis(seed), 0.0, axis(seed >> 8)]
}

/// `shouldSilence`, with 26.3's separate interface source exempt as well.
fn attenuates(source: SoundSource) -> bool {
    !matches!(
        source,
        SoundSource::Voice
            | SoundSource::Music
            | SoundSource::Records
            | SoundSource::Ambient
            | SoundSource::Ui
    )
}

/// `BlockPos.distToCenterSqr(x, y, z) <= 16`.
fn in_range(flower: [i32; 3], at: [f64; 3]) -> bool {
    let squared: f64 = (0..3)
        .map(|i| f64::from(flower[i]) + 0.5 - at[i])
        .map(|d| d * d)
        .sum();
    squared <= f64::from(RANGE * RANGE)
}

/// `getBergamutesNearby`: how many unpowered ones reach `at`, up to eight, and the first of them.
fn nearby<K: Copy>(
    flowers: impl IntoIterator<Item = (K, [i32; 3], bool)>,
    at: [f64; 3],
) -> Option<(usize, K)> {
    let mut reaching = flowers
        .into_iter()
        .filter(|(_, pos, powered)| !powered && in_range(*pos, at))
        .take(MAX_STACKED);
    let (first, ..) = reaching.next()?;
    Some((1 + reaching.count(), first))
}

/// The mixer gain giving upstream's `clamp(volume * 0.5^count, 0, 1)` at full category volume, leaving range alone.
fn gain(volume: f32, count: usize) -> f32 {
    let halved = volume * 0.5_f32.powi(count as i32);
    halved.min(1.0) / volume.min(1.0)
}

/// `BergamuteBlockEntity.particle` at the flower's corner `base`, with `Math.random()` as `random`.
fn sparkle(base: [f64; 3], mut random: impl FnMut() -> f64) -> ([f64; 3], SparkleData) {
    let [r, g, b] = SPARKLE_RGB;
    let data = SparkleData {
        size: random() as f32,
        r,
        g,
        b,
        m: SPARKLE_M,
    };
    let at = [0.3, 0.5, 0.3].map(|from| from + random() * 0.5);
    (std::array::from_fn(|i| base[i] + at[i]), data)
}

fn emit(host: &mut dyn ClientHost, level: LevelRef, pos: [i32; 3]) {
    let Some(particle) = SPARKLE.get() else {
        return;
    };
    let ground = level.block(&*host, pos) == KEYS.get().and_then(|keys| keys.first().copied());
    let offset = if ground { plant_offset(pos) } else { [0.0; 3] };
    let (at, data) = sparkle(
        std::array::from_fn(|i| f64::from(pos[i]) + offset[i]),
        math_random,
    );
    let _ = host.add_particle(&particle.options(data), at, [0.0; 3]);
}

fn line(pos: [i32; 3], signal: i32, time: i64) -> String {
    format!("{NAME} at {pos:?}: range {RANGE}, redstone {signal}, t={time}")
}

fn powered_fields(powered: bool) -> Vec<(&'static str, Tag)> {
    vec![(KEY_POWERED, Tag::Byte(i8::from(powered)))]
}

pub struct BergamuteModule;

impl BotaniaModule for BergamuteModule {
    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        holds(host, level, pos).then(|| {
            let signal = level.best_neighbor_signal(host, pos).unwrap_or(0);
            line(pos, signal, level.game_time(host).unwrap_or(0))
        })
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let ids = variant::ids(FLOWER, false);
        let _ = KEYS.set(ids.iter().map(|id| r.block_key(id)).collect());
        let ty = r.block_entity_type(FLOWER).blocks(ids).build();
        let _ = r.block_entity_part(&ty, BergamutePart);
    }

    fn play_sound(&self, host: &mut dyn ClientHost, event: &mut PlaySoundEvent<'_>) {
        let Some(sound) = event.sound.as_mut() else {
            return;
        };
        if !attenuates(sound.source) || sound.volume <= 0.0 {
            return;
        }
        // A live refresh already carries the edit made at the start: halving again would quarter it.
        if !event.starting && event.original.effects.gain < 1.0 {
            return;
        }
        let at = sound.position;
        let found = {
            let mut flowers = heard();
            flowers.retain(|(level, pos), _| !in_range(*pos, at) || holds(&*host, *level, *pos));
            nearby(
                flowers
                    .iter()
                    .map(|(&(level, pos), &powered)| ((level, pos), pos, powered)),
                at,
            )
        };
        let Some((count, (level, pos))) = found else {
            return;
        };
        sound.effects.gain *= gain(sound.volume, count);
        if event.starting && math_random() < 0.5 {
            emit(host, level, pos);
        }
    }
}

/// The server tells clients whether redstone silences the flower; each client lists the flowers it ticks.
struct BergamutePart;

#[mod_api::sunrise_part]
impl BlockPart for BergamutePart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for BergamutePart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, was)) = event.subject.with_view(|view| {
            let was = read_bool(view.nbt(), KEY_POWERED, false);
            (view.level(), view.position(), was)
        }) else {
            return;
        };
        let powered = level.has_neighbor_signal(&*event.subject.host(), pos);
        if powered == was {
            return;
        }
        write_back(event, powered_fields(powered));
        if let Some(handle) = event.subject.with_view(|view| view.handle()) {
            let _ = handle.sync(event.subject.host());
        }
    }

    fn block_entity_client_tick(&self, event: &mut BlockEntityClientTickEvent<'_>) {
        let Some((at, powered)) = event.subject.with_view(|view| {
            let powered = read_bool(view.nbt(), KEY_POWERED, false);
            ((view.level(), view.position()), powered)
        }) else {
            return;
        };
        heard().insert(at, powered);
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let powered = read_bool(event.entity.nbt(), KEY_POWERED, false);
        Some(compound(powered_fields(powered)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reach_is_four_blocks_from_the_flowers_centre() {
        let flower = [10, 64, -3];
        assert!(in_range(flower, [14.5, 64.5, -2.5]));
        assert!(in_range(flower, [10.5, 60.5, -2.5]));
        assert!(!in_range(flower, [14.6, 64.5, -2.5]));
        assert!(!in_range(flower, [13.5, 67.5, -2.5]));
    }

    #[test]
    fn powered_and_distant_flowers_do_not_count_and_eight_is_the_most() {
        let at = [0.5, 64.5, 0.5];
        assert_eq!(nearby::<u8>([], at), None);
        assert_eq!(nearby([(1u8, [0, 64, 0], true)], at), None);
        assert_eq!(nearby([(1u8, [9, 64, 0], false)], at), None);
        let mixed = [
            (1u8, [0, 64, 0], true),
            (2, [1, 64, 0], false),
            (3, [2, 64, 0], false),
        ];
        assert_eq!(nearby(mixed, at), Some((2, 2)));
        let many = (0..12u8).map(|n| (n, [0, 64, 0], false));
        assert_eq!(nearby(many, at), Some((8, 0)));
    }

    #[test]
    fn each_flower_halves_a_sound_that_is_not_louder_than_one() {
        assert_eq!(gain(1.0, 1), 0.5);
        assert_eq!(gain(0.25, 1), 0.5);
        assert_eq!(gain(0.25, 3), 0.125);
        assert_eq!(gain(1.0, 8), 1.0 / 256.0);
    }

    #[test]
    fn a_loud_sound_is_halved_before_the_clamp() {
        assert_eq!(gain(4.0, 1), 1.0);
        assert_eq!(gain(4.0, 2), 1.0);
        assert_eq!(gain(4.0, 3), 0.5);
        assert_eq!(gain(10_000.0, 8), 1.0);
    }

    #[test]
    fn voice_music_records_ambient_and_the_interface_are_exempt() {
        for exempt in [
            SoundSource::Voice,
            SoundSource::Music,
            SoundSource::Records,
            SoundSource::Ambient,
            SoundSource::Ui,
        ] {
            assert!(!attenuates(exempt), "{exempt:?}");
        }
        for heard in [
            SoundSource::Master,
            SoundSource::Weather,
            SoundSource::Blocks,
            SoundSource::Hostile,
            SoundSource::Neutral,
            SoundSource::Players,
        ] {
            assert!(attenuates(heard), "{heard:?}");
        }
    }

    #[test]
    fn the_plant_offset_follows_the_column_and_stays_within_a_quarter_block() {
        assert_eq!(plant_offset([0, 64, 0]), [-0.25, 0.0, -0.25]);
        assert_eq!(plant_offset([5, 64, -9]), plant_offset([5, -3, -9]));
        for x in -20..20 {
            let [dx, dy, dz] = plant_offset([x, 0, x * 7]);
            assert!(dx.abs() <= 0.25 && dz.abs() <= 0.25 && dy == 0.0);
        }
    }

    #[test]
    fn the_sparkle_sits_over_the_flower_in_its_blue() {
        let (at, data) = sparkle([2.0, 64.0, 3.0], || 0.5);
        assert_eq!(at, [2.55, 64.75, 3.55]);
        assert_eq!((data.size, data.m), (0.5, 5));
        assert_eq!([data.r, data.g, data.b], [0.0, 198.0 / 255.0, 1.0]);
    }

    #[test]
    fn the_readout_names_the_range_and_signal() {
        assert_eq!(
            line([1, 64, -3], 15, 99),
            "Bergamute at [1, 64, -3]: range 4, redstone 15, t=99"
        );
    }
}
