//! Munchdew (s5.md §2; lane s5-eaters).
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockKey, BlockPart,
    Compound, HostBlockStates, LevelRef, Registrar, RegistrationContext, ServerHost, Tag, TagKey,
};

use super::gourmaryllis::{FlowerWand, KeptOnDrop, run_tick};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::{GeneratingFlower, flower_readout};
use crate::content::particles::{WISP, WispData, math_random};
use crate::content::wand::BindableBlock;
use crate::mana::{ManaBlock, ManaReceiver};
use crate::module::BotaniaModule;
use crate::state::{self, compound, read_bool, read_int};

pub const ID: &str = "botania:munchdew";
const FLOATING_ID: &str = "botania:floating_munchdew";
const TYPE: &str = "munchdew";
const NAME: &str = "Munchdew";
const HUD_COLOUR: u32 = 0x79_C42F;
pub const MAX_MANA: i32 = 10_000;

const RANGE: i32 = 8;
const RANGE_Y: i32 = 16;
const MANA_PER_LEAF: i32 = 160;
const EAT_INTERVAL: u32 = 4;
const COOLDOWN: i32 = 1600;
const IDLE_LIMIT: i32 = 5;

pub const KEY_COOLDOWN: &str = "cooldown";
pub const KEY_ATE_ONCE: &str = "ateOnce";
/// Upstream keeps this in memory only; the port's ticker has nowhere but the saved compound.
const KEY_TICKS_WITHOUT_EATING: &str = "ticksWithoutEating";
const KEPT_ON_DROP: &[&str] = &[KEY_COOLDOWN];

static FLOATING_BLOCK: ManaBlock = ManaBlock::new(FLOATING_ID, NAME, |nbt| Box::new(read(nbt)));
pub static BLOCK: ManaBlock =
    ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt))).with_sibling(&FLOATING_BLOCK);
static WAND: FlowerWand = FlowerWand {
    block: &BLOCK,
    colour: HUD_COLOUR,
};
static LEAVES: OnceLock<TagKey> = OnceLock::new();

/// The meal and the rest after it: the cooldown only runs once no leaf has been eaten for 5 ticks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Appetite {
    pub cooldown: i32,
    pub ate_once: bool,
    pub ticks_without_eating: i32,
}

impl Appetite {
    /// Run one tick of the cooldown; true while it holds the flower idle.
    pub fn cool(&mut self) -> bool {
        let cooling = !self.ate_once && self.cooldown > 0;
        if cooling {
            self.cooldown -= 1;
        }
        cooling
    }

    pub fn ate(&mut self) {
        self.ticks_without_eating = 0;
        self.ate_once = true;
        self.cooldown = COOLDOWN;
    }

    /// The end of a tick (`Munch:124–130`); true when the meal just ended.
    pub fn settle(&mut self) -> bool {
        if !self.ate_once {
            return false;
        }
        self.ticks_without_eating = self.ticks_without_eating.saturating_add(1);
        if self.ticks_without_eating < IDLE_LIMIT {
            return false;
        }
        self.ate_once = false;
        self.ticks_without_eating = 0;
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedMunchdew {
    pub flower: GeneratingFlower,
    pub appetite: Appetite,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedMunchdew {
    SavedMunchdew {
        flower: GeneratingFlower::read(nbt, MAX_MANA),
        appetite: Appetite {
            cooldown: read_int(nbt, KEY_COOLDOWN),
            ate_once: read_bool(nbt, KEY_ATE_ONCE, false),
            ticks_without_eating: read_int(nbt, KEY_TICKS_WITHOUT_EATING),
        },
    }
}

#[must_use]
pub fn fields(saved: &SavedMunchdew) -> Vec<(&'static str, Tag)> {
    let appetite = &saved.appetite;
    let mut fields = saved.flower.fields();
    fields.extend([
        (KEY_COOLDOWN, Tag::Int(appetite.cooldown)),
        (KEY_ATE_ONCE, Tag::Byte(i8::from(appetite.ate_once))),
        (
            KEY_TICKS_WITHOUT_EATING,
            Tag::Int(appetite.ticks_without_eating),
        ),
    ]);
    fields
}

impl ManaReceiver for SavedMunchdew {
    fn current_mana(&self) -> i32 {
        self.flower.mana
    }

    fn capacity(&self) -> i32 {
        MAX_MANA
    }

    fn receive(&mut self, mana: i32) -> i32 {
        let before = self.flower.mana;
        self.flower.add_mana(mana);
        self.flower.mana - before
    }

    fn readout(&self, pos: [i32; 3], time: i64) -> String {
        let extra = format!(
            "cooldown {}, ate {}",
            self.appetite.cooldown, self.appetite.ate_once
        );
        let flower = &self.flower;
        flower_readout(
            NAME,
            pos,
            flower.mana,
            MAX_MANA,
            flower.binding,
            &extra,
            time,
        )
    }
}

impl SavedMunchdew {
    /// One server tick (`Munch:66–130`); answers whether to sync.
    fn tick(&mut self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
        let mut sync = self.flower.tick_binding(&*host, level, pos);
        sync |= self.flower.empty_into_collector(host, level) > 0;
        if self.appetite.cool() {
            rest_wisp(host, level, pos);
            return sync;
        }
        if MAX_MANA - self.flower.mana >= MANA_PER_LEAF
            && self.flower.ticks_existed.is_multiple_of(EAT_INTERVAL)
            && eat_leaf(host, level, pos)
        {
            self.appetite.ate();
            self.flower.add_mana(MANA_PER_LEAF);
            sync = true;
        }
        sync | self.appetite.settle()
    }
}

/// A leaf's score: its `distance` from a log (1 without the property) plus up to 2 at random.
fn score(distance: Option<i32>, roll: f32) -> f32 {
    distance.unwrap_or(1) as f32 + 2.0 * roll
}

/// The leaves within 1 of the best score.
fn best(scored: &[([i32; 3], f32)]) -> Vec<[i32; 3]> {
    let max = scored.iter().fold(0.0_f32, |max, (_, s)| max.max(*s));
    scored
        .iter()
        .filter(|(_, s)| *s >= max - 1.0)
        .map(|(pos, _)| *pos)
        .collect()
}

/// The 17×17×17 box from the flower's level upwards.
fn reach(pos: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    (-RANGE..=RANGE).flat_map(move |dz| {
        (0..=RANGE_Y)
            .flat_map(move |dy| (-RANGE..=RANGE).map(move |dx| state::add(pos, [dx, dy, dz])))
    })
}

const NEIGHBOURS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

fn exposed_leaves(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Vec<([i32; 3], f32)> {
    let Some(leaves) = LEAVES.get() else {
        return Vec::new();
    };
    let states = host.block_states();
    reach(pos)
        .filter(|at| {
            level.block_state(host, *at).is_some_and(|state| {
                state.is_in_tag(host.tags(), leaves.typed::<BlockKey>()) == Some(true)
            })
        })
        .filter(|at| {
            NEIGHBOURS.iter().any(|side| {
                level
                    .block_state(host, state::add(*at, *side))
                    .is_some_and(|next| states.is_air(next) == Some(true))
            })
        })
        .map(|at| {
            let distance = level
                .block_property(host, at, "distance")
                .and_then(|value| value.parse().ok());
            (at, score(distance, math_random() as f32))
        })
        .collect()
}

/// Break one of the best exposed leaves without drops; false when there is none to break.
fn eat_leaf(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
    let choices = best(&exposed_leaves(&*host, level, pos));
    let Ok(count @ 1..) = i32::try_from(choices.len()) else {
        return false;
    };
    let Some(pick) = level.with_random(host, |random| random.next_int_bound(count)) else {
        return false;
    };
    let Some(at) = usize::try_from(pick).ok().and_then(|i| choices.get(i)) else {
        return false;
    };
    matches!(
        level.destroy_block(host, *at, false, None, None, false),
        Ok(Some(_))
    )
}

/// The grey wisp upstream's client shows on half the ticks of the cooldown.
fn rest_wisp(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let Some(wisp) = WISP.get() else {
        return;
    };
    if math_random() >= 0.5 {
        return;
    }
    let options = wisp.options(WispData::new(0.05, 0.5, 0.5, 0.5));
    let at = [
        f64::from(pos[0]) + 0.2 + math_random() * 0.6,
        f64::from(pos[1]) + 0.6 + math_random() * 0.3,
        f64::from(pos[2]) + 0.2 + math_random() * 0.6,
    ];
    level.send_particles(host, &options, None, at, [0.0, 0.025, 0.0], 1.0, 0);
}

pub struct MunchdewModule;

impl BotaniaModule for MunchdewModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&WAND)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&WAND)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let ty = r.block_entity_type(TYPE).blocks(&[ID, FLOATING_ID]).build();
        let _ = r.block_entity_part(&ty, MunchdewPart);
        for id in [ID, FLOATING_ID] {
            let block = r.block_key(id);
            r.block_part(block, KeptOnDrop(KEPT_ON_DROP));
        }
        let _ = LEAVES.set(r.tag_key("minecraft:leaves"));
    }
}

struct MunchdewPart;

#[mod_api::sunrise_part]
impl BlockPart for MunchdewPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for MunchdewPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        run_tick(event, read, fields, SavedMunchdew::tick);
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(crate::content::flowers::floating::with_floating(
            event.entity.nbt(),
            compound(read(event.entity.nbt()).flower.update_fields()),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::flowers::generating::gourmaryllis::kept;
    use crate::state::key;

    #[test]
    fn the_score_is_the_distance_plus_up_to_two() {
        assert_eq!(score(Some(7), 0.0), 7.0);
        assert_eq!(score(Some(3), 0.5), 4.0);
        assert_eq!(score(None, 0.25), 1.5);
    }

    #[test]
    fn only_leaves_within_one_of_the_best_are_candidates() {
        let at = |x| [x, 70, 0];
        let scored = [(at(0), 3.0), (at(1), 5.0), (at(2), 4.0), (at(3), 3.9)];
        assert_eq!(best(&scored), [at(1), at(2)]);
        assert_eq!(best(&[(at(0), 1.0)]), [at(0)]);
        assert!(best(&[]).is_empty());
    }

    #[test]
    fn the_reach_is_eight_out_and_sixteen_up() {
        let flower = [10, 64, -3];
        let cells: Vec<_> = reach(flower).collect();
        assert_eq!(cells.len(), 17 * 17 * 17);
        assert!(cells.contains(&[2, 64, -11]));
        assert!(cells.contains(&[18, 80, 5]));
        assert!(cells.iter().all(|c| (64..=80).contains(&c[1])));
    }

    #[test]
    fn the_cooldown_waits_for_five_ticks_without_a_leaf() {
        let mut appetite = Appetite::default();
        assert!(!appetite.cool());
        appetite.ate();
        assert!(!appetite.settle());
        for _ in 0..3 {
            assert!(!appetite.cool());
            assert!(!appetite.settle());
        }
        appetite.ate();
        for _ in 0..4 {
            assert!(!appetite.settle());
        }
        assert!(appetite.settle());
        assert_eq!((appetite.ate_once, appetite.cooldown), (false, 1600));
        for _ in 0..1600 {
            assert!(appetite.cool());
        }
        assert!(!appetite.cool());
        assert_eq!(appetite.cooldown, 0);
    }

    #[test]
    fn the_saved_keys_round_trip_and_only_the_cooldown_survives_a_drop() {
        let mut saved = read(&Compound::new());
        assert_eq!(saved.appetite, Appetite::default());
        saved.appetite.ate();
        saved.appetite.settle();
        let nbt = compound(fields(&saved));
        assert_eq!(read(&nbt), saved);
        assert_eq!(nbt.get(&key(KEY_ATE_ONCE)), Some(&Tag::Byte(1)));
        assert_eq!(
            kept(&nbt, KEPT_ON_DROP),
            compound(vec![(KEY_COOLDOWN, Tag::Int(1600))])
        );
    }

    #[test]
    fn the_readout_matches_the_s5_format() {
        let mut saved = read(&Compound::new());
        saved.appetite.ate();
        saved.flower.mana = 160;
        saved.flower.binding = Some([2, 64, 0]);
        assert_eq!(
            saved.readout([0, 64, 0], 12),
            "Munchdew at [0, 64, 0]: 160/10000 mana, binding [2, 64, 0], cooldown 1600, ate true, t=12"
        );
    }
}
