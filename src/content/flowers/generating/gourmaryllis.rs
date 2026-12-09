//! Gourmaryllis (s5.md §2; lane s5-eaters), and the wand, tick and drop glue the three eater flowers share.
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockKey, BlockPart,
    ClientHost, ComponentId, Compound, DrawContext, Host, ItemEntityRef, ItemResource, ItemStack,
    LevelRef, ParticleKey, ParticleOptions, Registrar, RegistrationContext, RemovalReason,
    ServerHost, SetPlacedByEvent, SoundSource, Tag,
};

use crate::client::hud::WandHudBlock;
use crate::content::flowers::{self, BindTarget, GeneratingFlower, KEY_BINDING, flower_readout};
use crate::content::spreader;
use crate::content::wand::BindableBlock;
use crate::mana::{ManaBlock, ManaReceiver, hud};
use crate::module::BotaniaModule;
use crate::recipes::core;
use crate::state::{self, KEY_MANA, compound, key, read_int, whole_number};

pub const ID: &str = "botania:gourmaryllis";
const FLOATING_ID: &str = "botania:floating_gourmaryllis";
const TYPE: &str = "gourmaryllis";
const NAME: &str = "Gourmaryllis";
const HUD_COLOUR: u32 = 0xD3_D604;

/// `getDigestingMana(12, 1.8)`.
pub const MAX_MANA: i32 = 18_144;
const MAX_FOOD_VALUE: i32 = 12;
const STREAK_MULTIPLIERS: [f64; 8] = [0.0, 1.0, 1.3, 1.5, 1.6, 1.7, 1.75, 1.8];
const MAX_STREAK: i32 = 7;

pub const KEY_COOLDOWN: &str = "cooldown";
pub const KEY_DIGESTING_MANA: &str = "digestingMana";
pub const KEY_LAST_FOODS: &str = "lastFoods";
pub const KEY_LAST_FOOD_COUNT: &str = "lastFoodCount";
pub const KEY_STREAK_LENGTH: &str = "streakLength";
/// What the loot table keeps on the dropped flower, as upstream's `copy_nbt` does.
const KEPT_ON_DROP: &[&str] = &[KEY_LAST_FOODS, KEY_LAST_FOOD_COUNT, KEY_STREAK_LENGTH];

const EAT_SOUND: &str = "minecraft:entity.generic.eat";
const BURP_SOUND: &str = "minecraft:entity.player.burp";

static FLOATING_BLOCK: ManaBlock = ManaBlock::new(FLOATING_ID, NAME, |nbt| Box::new(read(nbt)));
pub static BLOCK: ManaBlock =
    ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt))).with_sibling(&FLOATING_BLOCK);
static WAND: FlowerWand = FlowerWand {
    block: &BLOCK,
    colour: HUD_COLOUR,
};

static ITEM_PARTICLE: OnceLock<ParticleKey> = OnceLock::new();
static MYCELIUM: OnceLock<BlockKey> = OnceLock::new();
static PODZOL: OnceLock<BlockKey> = OnceLock::new();

/// The digestion state; each remembered food is one item's saved compound, newest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Digestion {
    pub cooldown: i32,
    pub digesting_mana: i32,
    pub last_foods: Vec<Compound>,
    pub last_food_count: i32,
    pub streak_length: i32,
}

impl Default for Digestion {
    fn default() -> Self {
        Self {
            cooldown: 0,
            digesting_mana: 0,
            last_foods: Vec::new(),
            last_food_count: 0,
            streak_length: -1,
        }
    }
}

/// What one tick of digestion does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Digest {
    Idle,
    Chew,
    Done { mana: i32, pitch: f32 },
}

impl Digestion {
    /// `Gourm:106–127`.
    pub fn tick(&mut self) -> Digest {
        if self.cooldown > -1 {
            self.cooldown -= 1;
        }
        if self.digesting_mana == 0 {
            return Digest::Idle;
        }
        if self.cooldown == 0 {
            let mana = std::mem::take(&mut self.digesting_mana);
            let semitones = if self.streak_length == 0 {
                self.last_food_count.saturating_neg()
            } else {
                self.streak_length
            };
            let pitch = 2f64.powf(f64::from(semitones) / 12.0) as f32;
            return Digest::Done { mana, pitch };
        }
        let interval = self.last_food_count.saturating_mul(2).saturating_add(2);
        if self.cooldown.checked_rem(interval) == Some(0) {
            Digest::Chew
        } else {
            Digest::Idle
        }
    }

    /// Start digesting `food` (`Gourm:137–151`); false while still busy, when upstream wastes the item.
    pub fn eat(&mut self, food: Compound, nutrition: i32) -> bool {
        if self.cooldown > 0 {
            return false;
        }
        let rank = self.remember(food);
        self.streak_length = self.streak_length.saturating_add(1).min(rank);
        let value = nutrition.min(MAX_FOOD_VALUE);
        let multiplier = self.multiplier();
        self.digesting_mana = digesting_mana(value, multiplier);
        self.cooldown = value.saturating_mul(10).max(1);
        true
    }

    /// `processFood` (`Gourm:81–95`): the food's old place in the list, or 7 for a new one; the list keeps 6.
    fn remember(&mut self, food: Compound) -> i32 {
        if let Some(index) = self.last_foods.iter().position(|old| *old == food) {
            let old = self.last_foods.remove(index);
            self.last_foods.insert(0, old);
            return i32::try_from(index).unwrap_or(MAX_STREAK);
        }
        self.last_foods.insert(0, food);
        self.last_foods.truncate(MAX_STREAK as usize - 1);
        MAX_STREAK
    }

    /// `getMultiplierForStreak` (`Gourm:67–71`).
    fn multiplier(&mut self) -> f64 {
        if self.streak_length == 0 {
            self.last_food_count = self.last_food_count.saturating_add(1);
            return 1.0 / f64::from(self.last_food_count);
        }
        self.last_food_count = 1;
        usize::try_from(self.streak_length)
            .ok()
            .and_then(|streak| STREAK_MULTIPLIERS.get(streak))
            .copied()
            .unwrap_or(0.0)
    }
}

fn digesting_mana(value: i32, multiplier: f64) -> i32 {
    ((f64::from(value.saturating_mul(value).saturating_mul(70)) * multiplier) as i32).max(1)
}

#[derive(Clone, Debug, PartialEq)]
pub struct SavedGourmaryllis {
    pub flower: GeneratingFlower,
    pub digestion: Digestion,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedGourmaryllis {
    let last_foods = match nbt.get(&key(KEY_LAST_FOODS)) {
        Some(Tag::List(entries)) => entries
            .iter()
            .filter_map(|entry| match entry {
                Tag::Compound(food) => Some(food.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let streak_length = match nbt.get(&key(KEY_STREAK_LENGTH)) {
        Some(Tag::Int(streak)) => (*streak).clamp(-1, MAX_STREAK),
        _ => -1,
    };
    SavedGourmaryllis {
        flower: GeneratingFlower::read(nbt, MAX_MANA),
        digestion: Digestion {
            cooldown: read_int(nbt, KEY_COOLDOWN),
            digesting_mana: read_int(nbt, KEY_DIGESTING_MANA),
            last_foods,
            last_food_count: read_int(nbt, KEY_LAST_FOOD_COUNT),
            streak_length,
        },
    }
}

#[must_use]
pub fn fields(saved: &SavedGourmaryllis) -> Vec<(&'static str, Tag)> {
    let digestion = &saved.digestion;
    let foods = digestion.last_foods.iter().cloned().map(Tag::Compound);
    let mut fields = saved.flower.fields();
    fields.extend([
        (KEY_COOLDOWN, Tag::Int(digestion.cooldown)),
        (KEY_DIGESTING_MANA, Tag::Int(digestion.digesting_mana)),
        (KEY_LAST_FOODS, Tag::List(foods.collect())),
        (KEY_LAST_FOOD_COUNT, Tag::Int(digestion.last_food_count)),
        (KEY_STREAK_LENGTH, Tag::Int(digestion.streak_length)),
    ]);
    fields
}

impl ManaReceiver for SavedGourmaryllis {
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
        let d = &self.digestion;
        let extra = format!(
            "cooldown {}, digesting {}, streak {}, foods {}",
            d.cooldown,
            d.digesting_mana,
            d.streak_length,
            d.last_foods.len()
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

impl SavedGourmaryllis {
    /// One server tick (`Gourm:100–153`); answers whether to sync.
    fn tick(&mut self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
        let mut sync = self.flower.tick_binding(&*host, level, pos);
        sync |= self.flower.empty_into_collector(host, level) > 0;
        match self.digestion.tick() {
            Digest::Idle => {}
            Digest::Chew => chew(host, level, pos, self.digestion.last_foods.first()),
            Digest::Done { mana, pitch } => {
                self.flower.add_mana(mana);
                let at = centre(pos);
                level.play_sound(host, BURP_SOUND, at, SoundSource::Blocks, 1.0, pitch, None);
                sync = true;
            }
        }
        sync | self.feed(host, level, pos)
    }

    /// Every edible item in the 3×3×3 box is destroyed; only one that finds the flower idle is digested.
    fn feed(&mut self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
        let min = pos.map(|c| f64::from(c - 1));
        let max = pos.map(|c| f64::from(c + 2));
        let items = core::thrown_items(&*host, level, min, max);
        if items.is_empty() {
            return false;
        }
        let delay = modulated_delay(&*host, level, pos);
        let mut ate = false;
        for item in items {
            if item
                .entity()
                .tick_count(&*host)
                .is_none_or(|age| age <= delay)
            {
                continue;
            }
            let Some(mut stack) = item.with_stack(&*host, |stack| stack.project()).flatten() else {
                continue;
            };
            let Some(nutrition) = nutrition(&*host, &stack) else {
                continue;
            };
            if stack.set_count(1).is_err() {
                continue;
            }
            let Some(food) = stack.to_nbt(&*host) else {
                continue;
            };
            if self.digestion.eat(food, nutrition) {
                swallow(host, level, item, stack);
                ate = true;
            }
            let _ = item.entity().remove(host, RemovalReason::Discarded);
        }
        ate
    }
}

/// The nutrition of the stack's effective `minecraft:food` component; `None` when it is not food.
fn nutrition(host: &dyn Host, stack: &ItemStack) -> Option<i32> {
    let id = ComponentId::new("minecraft:food")?;
    food_nutrition(&ItemResource::of(stack).value(host, &id)?)
}

fn food_nutrition(food: &Tag) -> Option<i32> {
    let Tag::Compound(food) = food else {
        return None;
    };
    let nutrition = food.get(&key("nutrition")).and_then(whole_number)?;
    i32::try_from(nutrition).ok()
}

/// `getModulatedDelay` for a planted flower: mycelium 10 ticks, podzol 5, else none.
fn modulated_delay(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> i32 {
    let below = level.block(host, state::add(pos, [0, -1, 0]));
    if below.is_some() && below.as_ref() == MYCELIUM.get() {
        10
    } else if below.is_some() && below.as_ref() == PODZOL.get() {
        5
    } else {
        0
    }
}

fn crumbs(
    host: &mut dyn ServerHost,
    level: LevelRef,
    food: ItemStack,
    at: [f64; 3],
    speed: f64,
    count: i32,
) {
    if let Some(particle) = ITEM_PARTICLE.get() {
        let options = ParticleOptions::item_stack(*particle, food);
        level.send_particles(host, &options, None, at, [0.1; 3], speed, count);
    }
}

fn swallow(host: &mut dyn ServerHost, level: LevelRef, item: ItemEntityRef, food: ItemStack) {
    item.entity().play_sound(host, EAT_SOUND, 0.2, 0.6);
    if let Some(at) = item.entity().position(&*host) {
        crumbs(host, level, food, at, 0.05, 20);
    }
}

fn chew(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], food: Option<&Compound>) {
    let at = centre(pos);
    level.play_sound(host, EAT_SOUND, at, SoundSource::Blocks, 0.5, 1.0, None);
    if let Some(food) = food.and_then(|food| ItemStack::from_nbt(&*host, food)) {
        let mouth = [0.4, 0.6, 0.4];
        let at = std::array::from_fn(|i| f64::from(pos[i]) + mouth[i]);
        crumbs(host, level, food, at, 0.03, 10);
    }
}

pub(super) fn centre(pos: [i32; 3]) -> [f64; 3] {
    pos.map(|c| f64::from(c) + 0.5)
}

/// A generating flower's wand side: bindable to a collector, with `BindableFlowerWandHud`.
pub(super) struct FlowerWand {
    pub(super) block: &'static ManaBlock,
    pub(super) colour: u32,
}

impl BindableBlock for FlowerWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        self.block.is_at(host, level, pos)
    }

    fn can_select(&self, _: &dyn Host, _: LevelRef, _: [i32; 3], _: u128) -> bool {
        true
    }

    fn bind_to(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        target: [i32; 3],
    ) -> bool {
        flowers::bind_to(host, level, pos, BindTarget::Collector, target)
    }
}

impl WandHudBlock for FlowerWand {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        self.block.is_at(host, level, pos)
    }

    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        if data.get(&key(KEY_MANA)).is_none() {
            return;
        }
        let saved = self.block.load(data);
        let name = hud::block_name(self.block.id);
        let [cx, cy] = hud::centre(draw);
        let left = (102.max(hud::width(draw, &name)) + 4) / 2;
        hud::hud_box(draw, [cx - left, cy + 8, cx + left + 20, cy + 30]);
        let valid = flowers::read_pos(data, KEY_BINDING)
            .is_some_and(|at| flowers::would_be_valid(host, level, pos, BindTarget::Collector, at));
        hud::complex_mana_hud(
            draw,
            self.colour,
            saved.current_mana(),
            saved.capacity(),
            &name,
            spreader::item(),
            valid,
        );
    }
}

/// One block entity tick: read the saved flower, run it, write it back and sync when it says so.
pub(super) fn run_tick<F>(
    event: &mut BlockEntityTickEvent<'_>,
    read: fn(&Compound) -> F,
    fields: fn(&F) -> Vec<(&'static str, Tag)>,
    tick: fn(&mut F, &mut dyn ServerHost, LevelRef, [i32; 3]) -> bool,
) {
    let Some((level, pos, mut saved)) = event
        .subject
        .with_view(|view| (view.level(), view.position(), read(view.nbt())))
    else {
        return;
    };
    let sync = tick(&mut saved, event.subject.host(), level, pos);
    state::write_back(event, fields(&saved));
    if sync && let Some(handle) = event.subject.with_view(|view| view.handle()) {
        let _ = handle.sync(event.subject.host());
    }
}

/// Moves the keys the loot table copied into the item's custom data back onto the placed flower.
pub(super) struct KeptOnDrop(pub(super) &'static [&'static str]);

#[mod_api::sunrise_part]
impl BlockPart for KeptOnDrop {
    fn set_placed_by(&self, host: &mut dyn ServerHost, event: &mut SetPlacedByEvent<'_>) {
        let (Some(stack), Some(id)) = (event.stack, ComponentId::new("minecraft:custom_data"))
        else {
            return;
        };
        let Some(Tag::Compound(data)) = ItemResource::of(stack).component(&id) else {
            return;
        };
        let kept = kept(&data, self.0);
        if !kept.is_empty() {
            state::merge_data(host, event.level, event.pos, kept);
        }
    }
}

pub(super) fn kept(data: &Compound, names: &[&'static str]) -> Compound {
    compound(
        names
            .iter()
            .filter_map(|name| Some((*name, data.get(&key(name))?.clone())))
            .collect(),
    )
}

pub struct GourmaryllisModule;

impl BotaniaModule for GourmaryllisModule {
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
        let _ = r.block_entity_part(&ty, GourmaryllisPart);
        for id in [ID, FLOATING_ID] {
            let block = r.block_key(id);
            r.block_part(block, KeptOnDrop(KEPT_ON_DROP));
        }
        let _ = ITEM_PARTICLE.set(r.particle_key("minecraft:item"));
        let _ = MYCELIUM.set(r.block_key("minecraft:mycelium"));
        let _ = PODZOL.set(r.block_key("minecraft:podzol"));
    }
}

struct GourmaryllisPart;

#[mod_api::sunrise_part]
impl BlockPart for GourmaryllisPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for GourmaryllisPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        run_tick(event, read, fields, SavedGourmaryllis::tick);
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

    const BEEF: i32 = 8;
    const CARROT: i32 = 3;

    fn food(id: &str) -> Compound {
        compound(vec![("id", Tag::String(id.into())), ("count", Tag::Int(1))])
    }

    fn digest(digestion: &mut Digestion) -> (i32, u32) {
        for ticks in 1..1000 {
            if let Digest::Done { mana, .. } = digestion.tick() {
                return (mana, ticks);
            }
        }
        panic!("never finished");
    }

    fn feed(digestion: &mut Digestion, id: &str, nutrition: i32) -> i32 {
        assert!(digestion.eat(food(id), nutrition));
        digest(digestion).0
    }

    #[test]
    fn cooked_beef_pays_4480_after_80_ticks() {
        let mut d = Digestion::default();
        assert!(d.eat(food("minecraft:cooked_beef"), BEEF));
        assert_eq!((d.cooldown, d.digesting_mana), (80, 4480));
        assert_eq!(digest(&mut d), (4480, 80));
        assert_eq!((d.digesting_mana, d.streak_length), (0, 0));
    }

    #[test]
    fn a_repeat_halves_then_thirds_and_a_new_food_restores_the_streak() {
        let mut d = Digestion::default();
        assert_eq!(feed(&mut d, "beef", BEEF), 4480);
        assert_eq!(feed(&mut d, "beef", BEEF), 2240);
        assert_eq!(feed(&mut d, "beef", BEEF), 1493);
        assert_eq!(feed(&mut d, "carrot", CARROT), 630);
        assert_eq!((d.streak_length, d.last_food_count), (1, 1));
    }

    #[test]
    fn eight_different_foods_climb_the_whole_table() {
        let mut d = Digestion::default();
        let got: Vec<i32> = (0..9)
            .map(|i| feed(&mut d, &format!("food{i}"), 10))
            .collect();
        assert_eq!(
            got,
            [7000, 7000, 9100, 10500, 11200, 11900, 12250, 12600, 12600]
        );
    }

    #[test]
    fn the_list_keeps_six_newest_foods_and_ranks_a_repeat_by_its_place() {
        let mut d = Digestion::default();
        for i in 0..7 {
            feed(&mut d, &format!("food{i}"), 1);
        }
        assert_eq!(d.last_foods.len(), 6);
        assert_eq!(d.last_foods[0], food("food6"));
        assert_eq!(d.last_foods[5], food("food1"));
        feed(&mut d, "food3", 1);
        assert_eq!(d.streak_length, 3);
        assert_eq!(d.last_foods[0], food("food3"));
        assert_eq!(d.last_foods.len(), 6);
        feed(&mut d, "food0", 1);
        assert_eq!(d.streak_length, 4);
    }

    #[test]
    fn components_make_a_different_food() {
        let mut named = food("beef");
        named.insert(key("components"), Tag::Compound(food("x")));
        let mut d = Digestion::default();
        feed(&mut d, "beef", BEEF);
        assert!(d.eat(named, BEEF));
        assert_eq!((d.streak_length, d.last_foods.len()), (1, 2));
    }

    #[test]
    fn a_busy_flower_takes_nothing_new() {
        let mut d = Digestion::default();
        assert!(d.eat(food("beef"), BEEF));
        let busy = d.clone();
        assert!(!d.eat(food("carrot"), CARROT));
        assert_eq!(d, busy);
    }

    #[test]
    fn food_value_is_capped_and_zero_still_pays_one() {
        let mut d = Digestion::default();
        assert!(d.eat(food("feast"), 20));
        assert_eq!((d.cooldown, d.digesting_mana), (120, 10_080));
        let mut d = Digestion::default();
        assert!(d.eat(food("air"), 0));
        assert_eq!((d.cooldown, d.digesting_mana), (1, 1));
        assert_eq!(digesting_mana(MAX_FOOD_VALUE, 1.8), MAX_MANA);
    }

    #[test]
    fn it_chews_every_two_plus_twice_the_food_count_ticks() {
        let mut d = Digestion::default();
        assert!(d.eat(food("beef"), BEEF));
        let chews: Vec<i32> = (0..79)
            .filter_map(|_| (d.tick() == Digest::Chew).then_some(d.cooldown))
            .collect();
        assert_eq!(chews.first(), Some(&76));
        assert!(chews.iter().all(|c| c % 4 == 0));
        assert_eq!(chews.len(), 19);
    }

    #[test]
    fn the_burp_rises_with_the_streak_and_falls_with_repeats() {
        let pitch = |d: &mut Digestion| loop {
            if let Digest::Done { pitch, .. } = d.tick() {
                break pitch;
            }
        };
        let mut d = Digestion::default();
        d.eat(food("beef"), 1);
        assert!((pitch(&mut d) - 2f32.powf(-1.0 / 12.0)).abs() < 1e-6);
        d.eat(food("carrot"), 1);
        assert!((pitch(&mut d) - 2f32.powf(1.0 / 12.0)).abs() < 1e-6);
    }

    #[test]
    fn an_idle_cooldown_stops_at_minus_one() {
        let mut d = Digestion::default();
        for _ in 0..3 {
            assert_eq!(d.tick(), Digest::Idle);
        }
        assert_eq!(d.cooldown, -1);
    }

    #[test]
    fn the_saved_keys_round_trip() {
        let mut saved = read(&Compound::new());
        assert_eq!(saved.digestion, Digestion::default());
        saved.digestion.eat(food("beef"), BEEF);
        saved.flower.mana = 17;
        let nbt = compound(fields(&saved));
        assert_eq!(read(&nbt), saved);
        for name in KEPT_ON_DROP.iter().chain([&"cooldown", &"digestingMana"]) {
            assert!(nbt.get(&key(name)).is_some(), "{name}");
        }
    }

    #[test]
    fn a_stored_streak_out_of_range_is_clamped() {
        let streak = |n| read(&compound(vec![(KEY_STREAK_LENGTH, Tag::Int(n))])).digestion;
        assert_eq!(streak(-40).streak_length, -1);
        assert_eq!(streak(99).streak_length, 7);
    }

    #[test]
    fn only_the_listed_keys_return_from_a_dropped_flower() {
        let data = compound(vec![
            (KEY_STREAK_LENGTH, Tag::Int(3)),
            (KEY_MANA, Tag::Int(9000)),
        ]);
        assert_eq!(
            kept(&data, KEPT_ON_DROP),
            compound(vec![(KEY_STREAK_LENGTH, Tag::Int(3))])
        );
        assert!(kept(&Compound::new(), KEPT_ON_DROP).is_empty());
    }

    #[test]
    fn nutrition_comes_from_the_food_component() {
        let tag = |value| Tag::Compound(compound(vec![("nutrition", value)]));
        assert_eq!(food_nutrition(&tag(Tag::Int(8))), Some(8));
        assert_eq!(food_nutrition(&tag(Tag::Long(3))), Some(3));
        assert_eq!(food_nutrition(&Tag::Compound(Compound::new())), None);
        assert_eq!(food_nutrition(&Tag::Int(8)), None);
    }

    #[test]
    fn the_readout_matches_the_s5_format() {
        let mut saved = read(&Compound::new());
        assert_eq!(
            saved.readout([1, 64, -3], 99),
            "Gourmaryllis at [1, 64, -3]: 0/18144 mana, binding none, cooldown 0, digesting 0, streak -1, foods 0, t=99"
        );
        saved.digestion.eat(food("beef"), BEEF);
        saved.flower.binding = Some([3, 64, -3]);
        assert_eq!(
            saved.readout([1, 64, -3], 5),
            "Gourmaryllis at [1, 64, -3]: 0/18144 mana, binding [3, 64, -3], cooldown 80, digesting 4480, streak 0, foods 1, t=5"
        );
    }
}
