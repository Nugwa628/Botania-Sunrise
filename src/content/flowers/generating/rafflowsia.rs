//! Rafflowsia (s9.md §2.5; lane s9-gen-b).
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockKey, BlockPart,
    Compound, LevelRef, Registrar, RegistrationContext, ServerHost, Tag, TagKey,
};

use super::gourmaryllis::{FlowerWand, KeptOnDrop, run_tick};
use super::spectrolus::VariantHud;
use crate::client::hud::WandHudBlock;
use crate::content::flowers::{GeneratingFlower, flower_readout, variant};
use crate::content::wand::BindableBlock;
use crate::mana::{ManaBlock, ManaReceiver};
use crate::module::BotaniaModule;
use crate::state::{self, compound, key, read_int};

pub const ID: &str = "botania:rafflowsia";
const FLOATING_ID: &str = "botania:floating_rafflowsia";
const TYPE: &str = "rafflowsia";
const NAME: &str = "Rafflowsia";
const HUD_COLOUR: u32 = 5_254_262;
pub const MAX_MANA: i32 = 638_554;

const RANGE: i32 = 5;
const EAT_INTERVAL: u32 = 40;
const MIN_ROOM: i32 = 2100;
const STREAK_OUTPUTS: [i32; 48] = [
    2000, 2100, 2200, 2300, 3280, 4033, 4657, 5150, 6622, 7860, 10418, 12600, 14769, 16671, 19000,
    25400, 33471, 40900, 47579, 53600, 59057, 64264, 69217, 74483, 79352, 83869, 88059, 92129,
    96669, 100940, 105239, 112044, 118442, 124612, 130583, 136228, 141703, 178442, 213959, 247725,
    279956, 313671, 345833, 377227, 437689, 495526, 553702, 638554,
];
const MAX_STREAK: i32 = STREAK_OUTPUTS.len() as i32 - 1;

pub const KEY_LAST_FLOWERS: &str = "lastFlowers";
pub const KEY_LAST_FLOWER_TIMES: &str = "lastFlowerTimes";
pub const KEY_STREAK_LENGTH: &str = "streakLength";
const KEPT_ON_DROP: &[&str] = &[KEY_LAST_FLOWERS, KEY_LAST_FLOWER_TIMES];

static FLOATING: ManaBlock = ManaBlock::new(FLOATING_ID, "Floating Rafflowsia", load);
pub static BLOCK: ManaBlock = ManaBlock::new(ID, NAME, load).with_sibling(&FLOATING);
static WAND: FlowerWand = FlowerWand {
    block: &BLOCK,
    colour: HUD_COLOUR,
};
static HUD: VariantHud = VariantHud {
    ground: &BLOCK,
    floating: &FLOATING,
    colour: HUD_COLOUR,
};
static SPECIAL_FLOWERS: OnceLock<TagKey> = OnceLock::new();
static SELF: OnceLock<BlockKey> = OnceLock::new();

fn load(nbt: &Compound) -> Box<dyn ManaReceiver> {
    Box::new(read(nbt))
}

/// The flowers eaten so far, newest first, and how long they have all been different.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    pub last_flowers: Vec<String>,
    pub last_flower_times: i32,
    pub streak_length: i32,
}

impl Default for History {
    fn default() -> Self {
        Self {
            last_flowers: Vec::new(),
            last_flower_times: 0,
            streak_length: -1,
        }
    }
}

impl History {
    /// Remember a meal and answer its mana (`Raff:52–56`, `:96–99`).
    pub fn eat(&mut self, flower: &str) -> i32 {
        let rank = self.remember(flower);
        self.streak_length = self.streak_length.saturating_add(1).min(rank);
        if self.streak_length != 0 {
            self.last_flower_times = 0;
        }
        self.last_flower_times = self.last_flower_times.saturating_add(1).max(1);
        let output = usize::try_from(self.streak_length)
            .ok()
            .and_then(|streak| STREAK_OUTPUTS.get(streak))
            .copied()
            .unwrap_or(0);
        output / self.last_flower_times
    }

    /// `processFlower` (`Raff:65–79`): a repeat's old place, or 47 for a new flower; the list keeps 46.
    fn remember(&mut self, flower: &str) -> i32 {
        if let Some(index) = self.last_flowers.iter().position(|old| old == flower) {
            let old = self.last_flowers.remove(index);
            self.last_flowers.insert(0, old);
            return i32::try_from(index).unwrap_or(MAX_STREAK);
        }
        self.last_flowers.insert(0, flower.to_owned());
        self.last_flowers.truncate(MAX_STREAK as usize - 1);
        MAX_STREAK
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedRafflowsia {
    pub flower: GeneratingFlower,
    pub history: History,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedRafflowsia {
    let last_flowers = match nbt.get(&key(KEY_LAST_FLOWERS)) {
        Some(Tag::List(entries)) => entries
            .iter()
            .filter_map(|entry| match entry {
                Tag::String(id) => Some(id.to_string_lossy().to_string()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let streak_length = match nbt.get(&key(KEY_STREAK_LENGTH)) {
        Some(Tag::Int(streak)) => (*streak).clamp(-1, MAX_STREAK),
        _ => -1,
    };
    SavedRafflowsia {
        flower: GeneratingFlower::read(nbt, MAX_MANA),
        history: History {
            last_flowers,
            last_flower_times: read_int(nbt, KEY_LAST_FLOWER_TIMES),
            streak_length,
        },
    }
}

#[must_use]
pub fn fields(saved: &SavedRafflowsia) -> Vec<(&'static str, Tag)> {
    let history = &saved.history;
    let flowers = history
        .last_flowers
        .iter()
        .map(|id| Tag::String(id.as_str().into()));
    let mut fields = saved.flower.fields();
    fields.extend([
        (KEY_LAST_FLOWERS, Tag::List(flowers.collect())),
        (KEY_LAST_FLOWER_TIMES, Tag::Int(history.last_flower_times)),
        (KEY_STREAK_LENGTH, Tag::Int(history.streak_length)),
    ]);
    fields
}

impl ManaReceiver for SavedRafflowsia {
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
        let history = &self.history;
        let extra = format!(
            "range {RANGE}, streakLength {}, lastFlowers {}, lastFlowerTimes {}",
            history.streak_length,
            history.last_flowers.len(),
            history.last_flower_times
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

impl SavedRafflowsia {
    /// One server tick (`Raff:84–101`); answers whether to sync.
    fn tick(&mut self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
        let mut sync = self.flower.tick_binding(&*host, level, pos);
        sync |= self.flower.empty_into_collector(host, level) > 0;
        if hungry(&self.flower)
            && let Some(eaten) = eat_flower(host, level, pos)
        {
            let mana = self.history.eat(&eaten);
            self.flower.add_mana(mana);
            sync = true;
        }
        sync
    }
}

fn hungry(flower: &GeneratingFlower) -> bool {
    MAX_MANA - flower.mana >= MIN_ROOM && flower.ticks_existed.is_multiple_of(EAT_INTERVAL)
}

/// Upstream's scan order: x outermost, z innermost.
fn reach(pos: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    (-RANGE..=RANGE).flat_map(move |dx| {
        (-RANGE..=RANGE)
            .flat_map(move |dy| (-RANGE..=RANGE).map(move |dz| state::add(pos, [dx, dy, dz])))
    })
}

/// Break the first special flower in reach other than a planted Rafflowsia, without drops; answers its id.
fn eat_flower(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
    let tag = SPECIAL_FLOWERS.get()?.typed::<BlockKey>();
    let own = SELF.get()?;
    let at = reach(pos).find(|at| {
        level
            .block_state(&*host, *at)
            .is_some_and(|state| state.is_in_tag(host.tags(), tag) == Some(true))
            && level.block(&*host, *at).as_ref() != Some(own)
    })?;
    let id = level.block(&*host, at)?.id(&*host)?.to_owned();
    matches!(
        level.destroy_block(host, at, false, None, None, false),
        Ok(Some(_))
    )
    .then_some(id)
}

pub struct RafflowsiaModule;

impl BotaniaModule for RafflowsiaModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&WAND)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&HUD)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let ids = variant::ids(TYPE, false);
        let ty = r.block_entity_type(TYPE).blocks(ids).build();
        let _ = r.block_entity_part(&ty, RafflowsiaPart);
        for id in ids {
            let block = r.block_key(id);
            r.block_part(block, KeptOnDrop(KEPT_ON_DROP));
        }
        let _ = SELF.set(r.block_key(ID));
        let _ = SPECIAL_FLOWERS.set(r.tag_key("botania:special_flowers"));
    }
}

struct RafflowsiaPart;

#[mod_api::sunrise_part]
impl BlockPart for RafflowsiaPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for RafflowsiaPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        run_tick(event, read, fields, SavedRafflowsia::tick);
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(compound(read(event.entity.nbt()).flower.update_fields()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::flowers::generating::gourmaryllis::kept;

    #[test]
    fn it_registers_the_ground_and_floating_blocks() {
        assert_eq!(variant::ids(TYPE, false), [ID, FLOATING_ID]);
    }

    #[test]
    fn repeats_divide_the_first_value_and_a_new_flower_restarts_the_count() {
        let mut history = History::default();
        assert_eq!(history.eat("botania:endoflame"), 2000);
        assert_eq!(history.eat("botania:hydroangeas"), 2100);
        assert_eq!(history.eat("botania:hydroangeas"), 1000);
        assert_eq!(history.eat("botania:hydroangeas"), 666);
        assert_eq!((history.streak_length, history.last_flower_times), (0, 3));
        assert_eq!(history.eat("botania:thermalily"), 2100);
        assert_eq!((history.streak_length, history.last_flower_times), (1, 1));
    }

    #[test]
    fn the_same_flower_twice_halves_the_second_meal() {
        let mut history = History::default();
        assert_eq!(history.eat("botania:endoflame"), 2000);
        assert_eq!(history.eat("botania:endoflame"), 1000);
    }

    #[test]
    fn a_repeat_caps_the_streak_at_its_place_in_the_list() {
        let mut history = History::default();
        for flower in ["a", "b", "c", "d"] {
            history.eat(flower);
        }
        assert_eq!(history.streak_length, 3);
        assert_eq!(history.eat("b"), STREAK_OUTPUTS[2]);
        assert_eq!(history.last_flowers, ["b", "d", "c", "a"]);
    }

    #[test]
    fn all_different_flowers_climb_the_table_and_the_list_keeps_46() {
        let mut history = History::default();
        let got: Vec<i32> = (0..50).map(|i| history.eat(&format!("f{i}"))).collect();
        assert_eq!(&got[..48], &STREAK_OUTPUTS);
        assert_eq!(&got[48..], [MAX_MANA, MAX_MANA]);
        assert_eq!(history.last_flowers.len(), 46);
        assert_eq!(history.last_flowers[0], "f49");
        assert_eq!(history.last_flowers[45], "f4");
        assert_eq!(history.streak_length, 47);
    }

    #[test]
    fn it_eats_every_40_ticks_with_room_for_2100() {
        let mut flower = read(&Compound::new()).flower;
        flower.ticks_existed = 40;
        assert!(hungry(&flower));
        flower.ticks_existed = 41;
        assert!(!hungry(&flower));
        flower.ticks_existed = 80;
        flower.mana = MAX_MANA - MIN_ROOM;
        assert!(hungry(&flower));
        flower.mana += 1;
        assert!(!hungry(&flower));
    }

    #[test]
    fn the_scan_is_five_each_way_x_outermost() {
        let cells: Vec<_> = reach([0, 64, 0]).collect();
        assert_eq!(cells.len(), 11 * 11 * 11);
        assert_eq!(cells[0], [-5, 59, -5]);
        assert_eq!(cells[1], [-5, 59, -4]);
        assert_eq!(cells[121], [-4, 59, -5]);
    }

    #[test]
    fn the_history_round_trips_and_a_drop_forgets_the_streak() {
        let mut saved = read(&Compound::new());
        assert_eq!(saved.history, History::default());
        saved.history.eat("botania:endoflame");
        saved.history.eat("botania:munchdew");
        let nbt = compound(fields(&saved));
        assert_eq!(read(&nbt), saved);
        let dropped = read(&kept(&nbt, KEPT_ON_DROP)).history;
        assert_eq!(dropped.last_flowers, saved.history.last_flowers);
        assert_eq!(dropped.last_flower_times, 1);
        assert_eq!(dropped.streak_length, -1);
    }

    #[test]
    fn a_stored_streak_out_of_range_is_clamped() {
        let streak = |n| read(&compound(vec![(KEY_STREAK_LENGTH, Tag::Int(n))])).history;
        assert_eq!(streak(-40).streak_length, -1);
        assert_eq!(streak(99).streak_length, 47);
    }

    #[test]
    fn the_readout_shows_the_range_and_history() {
        let mut saved = read(&Compound::new());
        let mana = saved.history.eat("botania:endoflame");
        saved.flower.add_mana(mana);
        assert_eq!(
            saved.readout([0, 64, 0], 40),
            "Rafflowsia at [0, 64, 0]: 2000/638554 mana, binding none, range 5, streakLength 0, lastFlowers 1, lastFlowerTimes 1, t=40"
        );
    }
}
