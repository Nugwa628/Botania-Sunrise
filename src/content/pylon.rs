//! The Mana Pylon (`botania:mana_pylon`): enchanting power, the enchanter's activation and its particles (s6.md §4; lane s6-pylon).
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockKey, BlockPart, Compound,
    EnchantPowerBonusEvent, Host, LevelRef, Registrar, RegistrationContext, ServerHost, Tag,
};

use crate::content::particles::{SPARKLE, SparkleData, WISP, WispData, math_random};
use crate::content::petals::{COLOURS, PETAL_COLOURS, mystical_flower};
use crate::module::BotaniaModule;
use crate::state::{self, compound, key, whole_number};

/// `BotaniaBlocks.manaPylon`.
pub const ID: &str = "botania:mana_pylon";
/// `BotaniaBlocks.naturaPylon`.
pub const NATURA_ID: &str = "botania:natura_pylon";
const TYPE: &str = "mana_pylon";
const NAME: &str = "Mana Pylon";
const NATURA_NAME: &str = "Natura Pylon";
/// `PylonBlock$Variant.MANA.getTargetBlock()`, the block an activated pylon glows toward (formed by the s6-enchanter lane).
pub const ENCHANTER_ID: &str = "botania:enchanter";

/// `PylonBlock$Variant.MANA.enchantPowerBonus`: eight bookshelves.
pub const ENCHANT_POWER: f32 = 8.0;
/// `PylonBlock$Variant.NATURA.enchantPowerBonus`: fifteen bookshelves.
pub const NATURA_ENCHANT_POWER: f32 = 15.0;
/// `PylonBlock$Variant.MANA`'s `r`, `g`, `b`: the idle sparkles' colour.
const MANA_COLOUR: [f32; 3] = [0.5, 0.5, 1.0];
/// `PylonBlock$Variant.NATURA`'s `r`, `g`, `b`.
const NATURA_COLOUR: [f32; 3] = [0.5, 1.0, 0.5];

/// `PylonBlock$Variant` (s8.md §3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PylonVariant {
    Mana,
    Natura,
}

impl PylonVariant {
    #[must_use]
    pub fn from_block_id(id: &str) -> Option<Self> {
        match id {
            ID => Some(Self::Mana),
            NATURA_ID => Some(Self::Natura),
            _ => None,
        }
    }

    #[must_use]
    pub const fn block_id(self) -> &'static str {
        match self {
            Self::Mana => ID,
            Self::Natura => NATURA_ID,
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Mana => NAME,
            Self::Natura => NATURA_NAME,
        }
    }

    #[must_use]
    pub const fn enchant_power(self) -> f32 {
        match self {
            Self::Mana => ENCHANT_POWER,
            Self::Natura => NATURA_ENCHANT_POWER,
        }
    }

    #[must_use]
    pub const fn colour(self) -> [f32; 3] {
        match self {
            Self::Mana => MANA_COLOUR,
            Self::Natura => NATURA_COLOUR,
        }
    }
}

/// `PylonBlockEntity.activated`; saved here because a block entity's whole compound is what the game keeps and syncs.
pub const KEY_ACTIVATED: &str = "activated";
/// `PylonBlockEntity.centerPos` as `[x, y, z]`; an empty array is none.
pub const KEY_CENTER: &str = "center";

static BLOCK: OnceLock<BlockKey> = OnceLock::new();

/// A pylon's state (`PylonBlockEntity`), set each tick by the enchanter it serves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pylon {
    pub activated: bool,
    pub center: Option<[i32; 3]>,
}

/// A fresh compound, a missing key or a malformed `center` reads as the constructor's state.
#[must_use]
pub fn read(nbt: &Compound) -> Pylon {
    let center = match nbt.get(&key(KEY_CENTER)) {
        Some(Tag::IntArray(at)) => <[i32; 3]>::try_from(at.as_slice()).ok(),
        _ => None,
    };
    Pylon {
        activated: nbt
            .get(&key(KEY_ACTIVATED))
            .and_then(whole_number)
            .is_some_and(|value| value != 0),
        center,
    }
}

/// The saved fields, in key order.
#[must_use]
pub fn fields(pylon: &Pylon) -> Vec<(&'static str, Tag)> {
    vec![
        (KEY_ACTIVATED, Tag::Byte(i8::from(pylon.activated))),
        (
            KEY_CENTER,
            Tag::IntArray(pylon.center.map_or_else(Vec::new, |at| at.to_vec())),
        ),
    ]
}

/// The fixed `/botania info` line (s6.md §9.1 item 6).
#[must_use]
pub fn readout(pylon: &Pylon, pos: [i32; 3]) -> String {
    readout_for(PylonVariant::Mana, pylon, pos)
}

/// The fixed `/botania info` line for `variant` (s6.md §9.1, s8.md §10.3).
#[must_use]
pub fn readout_for(variant: PylonVariant, pylon: &Pylon, pos: [i32; 3]) -> String {
    let center = pylon
        .center
        .map_or_else(|| "none".to_owned(), |at| format!("{at:?}"));
    format!(
        "{} at {pos:?}: activated {}, center {center}",
        variant.name(),
        pylon.activated
    )
}

fn block_is(host: &dyn Host, level: LevelRef, pos: [i32; 3], id: &str) -> bool {
    level
        .block_state(host, pos)
        .and_then(|state| state.block().id(host))
        == Some(id)
}

/// The enchanter or portal at `center` sets the pylon at `pos` for this tick; answers whether a pylon is there.
pub fn set_active(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    activated: bool,
    center: [i32; 3],
) -> bool {
    let is_pylon = level
        .block_state(&*host, pos)
        .and_then(|state| state.block().id(&*host))
        .and_then(PylonVariant::from_block_id)
        .is_some();
    if !is_pylon {
        return false;
    }
    let wanted = Pylon {
        activated,
        center: Some(center),
    };
    let current = host
        .block_entity(level, pos)
        .and_then(|entity| entity.data(&*host))
        .map(|nbt| read(&nbt));
    if current != Some(wanted) {
        state::merge_data(host, level, pos, compound(fields(&wanted)));
    }
    true
}

/// `MysticalPetalItem.getPetalLikeColor` of the flower `id` names, for a mystical flower (`BotaniaFlowerBlock`).
#[must_use]
pub fn flower_colour(id: &str) -> Option<u32> {
    COLOURS
        .iter()
        .position(|colour| mystical_flower(colour) == id)
        .map(|index| PETAL_COLOURS[index])
}

fn rgb(colour: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| ((colour >> shift) & 0xFF) as f32 / 255.0)
}

/// One particle the pylon asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fx {
    Wisp {
        at: [f64; 3],
        data: WispData,
        motion: [f64; 3],
    },
    Sparkle {
        at: [f64; 3],
        data: SparkleData,
    },
}

/// `Vec3.normalize().scale(len)`; the zero vector when too short to normalise.
fn heading(from: [f64; 3], to: [f64; 3], len: f64) -> [f64; 3] {
    let diff: [f64; 3] = std::array::from_fn(|i| to[i] - from[i]);
    let d = diff.iter().map(|c| c * c).sum::<f64>().sqrt();
    if d < 1.0e-5 {
        return [0.0; 3];
    }
    diff.map(|c| c / d * len)
}

/// The activated branch of `PylonBlockEntity.commonTick` (`Pylon:478–963`) over a flower of petal `colour`, with `Math.random()` as `random`.
#[must_use]
pub fn activated_fx(
    pos: [i32; 3],
    center: [i32; 3],
    colour: u32,
    sparkle: bool,
    mut random: impl FnMut() -> f64,
) -> Vec<Fx> {
    let [r, g, b] = rgb(colour);
    let at = pos.map(f64::from);
    let target = [
        f64::from(center[0]) + 0.5,
        f64::from(center[1]) + 0.75 + (random() - 0.125),
        f64::from(center[2]) + 0.5,
    ];
    let source = [
        at[0] + 0.5,
        at[1] + 0.5 + (1.0 + (random() - 0.125)),
        at[2] + 0.5,
    ];
    let toward = heading(source, target, 0.2).map(|c| f64::from(c as f32));
    let mut out = Vec::with_capacity(4);
    if sparkle {
        let size = random() as f32;
        out.push(Fx::Sparkle {
            at: [
                target[0] + (random() - 0.5) * 0.5,
                target[1],
                target[2] + (random() - 0.5) * 0.5,
            ],
            data: SparkleData {
                size,
                r,
                g,
                b,
                m: 8,
            },
        });
    }
    let size = random() as f32 / 3.0;
    out.push(Fx::Wisp {
        at: [
            at[0] + 0.5 + (random() - 0.5) * 0.25,
            at[1] - 0.5,
            at[2] + 0.5 + (random() - 0.5) * 0.25,
        ],
        data: WispData::new(size, r, g, b),
        motion: [0.0, f64::from(0.04_f32), 0.0],
    });
    let size = random() as f32 / 5.0;
    out.push(Fx::Wisp {
        at: [
            at[0] + 0.5 + (random() - 0.5) * 0.125,
            at[1] + 1.5,
            at[2] + 0.5 + (random() - 0.5) * 0.125,
        ],
        data: WispData::new(size, r, g, b),
        motion: [0.0, f64::from(0.001_f32), 0.0],
    });
    let size = random() as f32 / 8.0;
    out.push(Fx::Wisp {
        at: [
            at[0] + 0.5 + (random() - 0.5) * 0.25,
            at[1] + 1.5,
            at[2] + 0.5 + (random() - 0.5) * 0.25,
        ],
        data: WispData::new(size, r, g, b),
        motion: toward,
    });
    out
}

/// The sparkle every tick's coin flip adds, activated or not (`Pylon:985–1047`).
#[must_use]
pub fn idle_fx(pos: [i32; 3], mut random: impl FnMut() -> f64) -> Fx {
    let size = random() as f32;
    let [r, g, b] = MANA_COLOUR;
    Fx::Sparkle {
        at: [
            f64::from(pos[0]) + random(),
            f64::from(pos[1]) + random() * 1.5,
            f64::from(pos[2]) + random(),
        ],
        data: SparkleData {
            size,
            r,
            g,
            b,
            m: 2,
        },
    }
}

fn send(host: &mut dyn ServerHost, level: LevelRef, fx: &[Fx]) {
    let (Some(wisp), Some(sparkle)) = (WISP.get(), SPARKLE.get()) else {
        return;
    };
    for fx in fx {
        // A zero count sends one particle moving along `spread` times `speed`.
        let _ = match *fx {
            Fx::Wisp { at, data, motion } => {
                level.send_particles(host, &wisp.options(data), None, at, motion, 1.0, 0)
            }
            Fx::Sparkle { at, data } => {
                level.send_particles(host, &sparkle.options(data), None, at, [0.0; 3], 0.0, 0)
            }
        };
    }
}

pub struct PylonModule;

impl BotaniaModule for PylonModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let block = r.block_key(ID);
        let _ = BLOCK.set(block);
        r.block_part(block, PylonPower);
        let ty = r.block_entity_type(TYPE).blocks(&[ID]).build();
        let _ = r.block_entity_part(&ty, PylonPart);
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let variant = PylonVariant::from_block_id(level.block(host, pos)?.id(host)?)?;
        let nbt = host.block_entity(level, pos)?.data(host)?;
        let mut pylon = read(&nbt);
        let target = match variant {
            PylonVariant::Mana => ENCHANTER_ID,
            PylonVariant::Natura => crate::content::portal::ID,
        };
        pylon.center = pylon.center.filter(|at| block_is(host, level, *at, target));
        Some(readout_for(variant, &pylon, pos))
    }
}

/// `PylonBlock.getEnchantPowerBonus`.
struct PylonPower;

#[mod_api::sunrise_part]
impl BlockPart for PylonPower {
    fn enchant_power_bonus(&self, _: &dyn Host, event: &mut EnchantPowerBonusEvent) {
        event.power = ENCHANT_POWER;
    }
}

/// `PylonBlockEntity.commonTick` for the mana variant; upstream runs it on the client, so the particles are sent from here (G2).
struct PylonPart;

#[mod_api::sunrise_part]
impl BlockPart for PylonPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for PylonPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, mut pylon)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), read(view.nbt())))
        else {
            return;
        };
        let host = event.subject.host();
        let mut fx = Vec::new();
        if let Some(center) = pylon.center.filter(|_| pylon.activated) {
            if !block_is(&*host, level, center, ENCHANTER_ID) {
                pylon.activated = false;
                state::write_back(event, fields(&pylon));
                return;
            }
            let below = state::add(pos, [0, -1, 0]);
            let colour = level
                .block_state(&*host, below)
                .and_then(|state| state.block().id(&*host))
                .and_then(flower_colour);
            if let Some(colour) = colour {
                fx = activated_fx(pos, center, colour, math_random() < 0.25, math_random);
            }
        }
        if math_random() < 0.5 {
            fx.push(idle_fx(pos, math_random));
        }
        send(host, level, &fx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::compound;

    /// A `Math.random()` that answers `values` in turn, then the last again.
    fn sequence(values: &[f64]) -> impl FnMut() -> f64 + '_ {
        let mut next = 0;
        move || {
            let value = values[next.min(values.len() - 1)];
            next += 1;
            value
        }
    }

    fn wisps(fx: &[Fx]) -> Vec<(&[f64; 3], &WispData, &[f64; 3])> {
        fx.iter()
            .filter_map(|fx| match fx {
                Fx::Wisp { at, data, motion } => Some((at, data, motion)),
                Fx::Sparkle { .. } => None,
            })
            .collect()
    }

    #[test]
    fn a_pylon_is_eight_bookshelves_and_two_reach_level_thirty() {
        // `EnchantmentMenu` counts at most 15 bookshelves toward the cost; level 30 needs all 15.
        const SHELVES_FOR_LEVEL_30: f32 = 15.0;
        assert_eq!(ENCHANT_POWER, 8.0);
        const { assert!(2.0 * ENCHANT_POWER >= SHELVES_FOR_LEVEL_30) };
        const { assert!(ENCHANT_POWER < SHELVES_FOR_LEVEL_30) };
        assert_eq!(ENCHANTER_ID, "botania:enchanter");
    }

    #[test]
    fn a_fresh_pylon_is_inactive_with_no_centre() {
        assert_eq!(read(&Compound::new()), Pylon::default());
        assert!(!Pylon::default().activated);
        assert_eq!(Pylon::default().center, None);
    }

    #[test]
    fn the_state_round_trips() {
        for pylon in [
            Pylon {
                activated: true,
                center: Some([5, -3, 70]),
            },
            Pylon {
                activated: false,
                center: Some([0, 0, 0]),
            },
            Pylon {
                activated: true,
                center: None,
            },
        ] {
            assert_eq!(read(&compound(fields(&pylon))), pylon);
        }
    }

    #[test]
    fn a_cleared_centre_is_an_empty_array_and_reads_as_none() {
        let saved = compound(fields(&Pylon::default()));
        assert_eq!(
            saved.get(&key(KEY_CENTER)),
            Some(&Tag::IntArray(Vec::new()))
        );
        assert_eq!(read(&saved).center, None);
    }

    #[test]
    fn a_malformed_centre_reads_as_none() {
        for bad in [
            Tag::IntArray(vec![1, 2]),
            Tag::IntArray(vec![1, 2, 3, 4]),
            Tag::Int(7),
        ] {
            let nbt = compound(vec![(KEY_ACTIVATED, Tag::Byte(1)), (KEY_CENTER, bad)]);
            assert_eq!(
                read(&nbt),
                Pylon {
                    activated: true,
                    center: None
                }
            );
        }
    }

    #[test]
    fn activated_reads_any_whole_number() {
        for (tag, expected) in [
            (Tag::Byte(1), true),
            (Tag::Byte(0), false),
            (Tag::Int(1), true),
            (Tag::Short(0), false),
            (Tag::String("1".into()), false),
        ] {
            let nbt = compound(vec![(KEY_ACTIVATED, tag)]);
            assert_eq!(read(&nbt).activated, expected);
        }
    }

    #[test]
    fn the_saved_keys_are_upstreams_field_names() {
        let keys: Vec<_> = fields(&Pylon::default()).iter().map(|f| f.0).collect();
        assert_eq!(keys, ["activated", "center"]);
    }

    #[test]
    fn the_readout_has_the_fixed_format() {
        let active = Pylon {
            activated: true,
            center: Some([4, 65, -9]),
        };
        assert_eq!(
            readout(&active, [1, 64, -2]),
            "Mana Pylon at [1, 64, -2]: activated true, center [4, 65, -9]"
        );
        assert_eq!(
            readout(&Pylon::default(), [0, 70, 3]),
            "Mana Pylon at [0, 70, 3]: activated false, center none"
        );
    }

    #[test]
    fn flowers_give_their_petal_colour() {
        assert_eq!(
            flower_colour("botania:white_mystical_flower"),
            Some(0xF0_FAFF)
        );
        assert_eq!(
            flower_colour("botania:red_mystical_flower"),
            Some(0xDD_111F)
        );
        assert_eq!(
            flower_colour("botania:black_mystical_flower"),
            Some(0x26_1E28)
        );
        assert_eq!(flower_colour("botania:red_double_flower"), None);
        assert_eq!(flower_colour("botania:endoflame"), None);
        assert_eq!(flower_colour("minecraft:poppy"), None);
    }

    #[test]
    fn an_activated_pylon_over_a_flower_sends_three_wisps_and_a_quarter_chance_sparkle() {
        let plain = activated_fx([0, 0, 0], [0, 2, 0], 0xDD_111F, false, sequence(&[0.5]));
        assert_eq!(plain.len(), 3);
        assert_eq!(wisps(&plain).len(), 3);
        let lit = activated_fx([0, 0, 0], [0, 2, 0], 0xDD_111F, true, sequence(&[0.5]));
        assert_eq!(lit.len(), 4);
        assert!(matches!(lit[0], Fx::Sparkle { .. }));
    }

    #[test]
    fn the_wisps_rise_from_the_flower_and_the_last_heads_for_the_centre() {
        let fx = activated_fx([0, 0, 0], [0, 2, 0], 0xFF_FFFF, false, sequence(&[0.5]));
        let wisps = wisps(&fx);
        // At `random` 0.5: wisp 1 at the flower below the pylon, 2 and 3 above it.
        assert_eq!(*wisps[0].0, [0.5, -0.5, 0.5]);
        assert_eq!(*wisps[0].2, [0.0, f64::from(0.04_f32), 0.0]);
        assert_eq!(*wisps[1].0, [0.5, 1.5, 0.5]);
        assert_eq!(*wisps[1].2, [0.0, f64::from(0.001_f32), 0.0]);
        assert_eq!(*wisps[2].0, [0.5, 1.5, 0.5]);
        // The centre is at y 2.75 + 0.375, the pylon's anchor at 0.5 + 1 + 0.375: straight up, 0.2 a tick.
        assert_eq!(*wisps[2].2, [0.0, f64::from(0.2_f32), 0.0]);
        assert_eq!(wisps[0].1.size, 0.5 / 3.0);
        assert_eq!(wisps[1].1.size, 0.5 / 5.0);
        assert_eq!(wisps[2].1.size, 0.5 / 8.0);
    }

    #[test]
    fn the_last_wisp_moves_a_fifth_of_a_block_toward_the_centre() {
        let fx = activated_fx(
            [10, 64, 10],
            [14, 64, 10],
            0xFF_FFFF,
            false,
            sequence(&[0.5]),
        );
        let wisps = wisps(&fx);
        let motion = wisps[2].2;
        let length = motion.iter().map(|c| c * c).sum::<f64>().sqrt();
        assert!((length - 0.2).abs() < 1.0e-6, "{motion:?}");
        assert!(motion[0] > 0.19, "{motion:?}");
        assert!(motion[1] < 0.0 && motion[2] == 0.0, "{motion:?}");
    }

    #[test]
    fn a_zero_distance_gives_no_motion() {
        assert_eq!(heading([1.0; 3], [1.0; 3], 0.2), [0.0; 3]);
        assert_eq!(heading([0.0; 3], [0.0, 0.0, 2.0], 0.2), [0.0, 0.0, 0.2]);
    }

    #[test]
    fn the_particles_wear_the_flowers_colour() {
        let fx = activated_fx([0, 0, 0], [0, 2, 0], 0x72_C4FF, true, sequence(&[0.5]));
        let [r, g, b] = [0x72_u8, 0xC4, 0xFF].map(|c| f32::from(c) / 255.0);
        for fx in &fx {
            let (fr, fg, fb) = match fx {
                Fx::Wisp { data, .. } => (data.r, data.g, data.b),
                Fx::Sparkle { data, .. } => (data.r, data.g, data.b),
            };
            assert_eq!([fr, fg, fb], [r, g, b]);
        }
        let Fx::Sparkle { at, data } = fx[0] else {
            panic!("sparkle first");
        };
        assert_eq!(data.m, 8);
        assert_eq!(at, [0.5, 3.125, 0.5]);
    }

    #[test]
    fn the_idle_sparkle_is_the_pylons_own_blue() {
        let Fx::Sparkle { at, data } = idle_fx([2, 60, -4], sequence(&[0.5])) else {
            panic!("a sparkle");
        };
        assert_eq!(at, [2.5, 60.75, -3.5]);
        assert_eq!(
            (data.size, data.r, data.g, data.b, data.m),
            (0.5, 0.5, 0.5, 1.0, 2)
        );
    }

    #[test]
    fn the_idle_sparkle_stays_within_one_and_a_half_blocks_over_the_pylon() {
        let Fx::Sparkle { at, .. } = idle_fx([0, 0, 0], sequence(&[0.99])) else {
            panic!("a sparkle");
        };
        assert!(at.iter().all(|c| (0.0..1.5).contains(c)), "{at:?}");
    }
}
