//! Pollidisiac (`PollidisiacBlockEntity`): feeds the animals around it from the food lying on the ground (s9.md §3.12; lane s9-items).
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockHit, BlockKey,
    BlockPart, ClientHost, Compound, DrawContext, EntityRef, Host, ItemEntityRef, ItemStack,
    LevelRef, Registrar, RegistrationContext, ServerHost, Tag, TagKey, Text,
};

use super::hopperhock::shared;
use crate::client::hud::WandHudBlock;
use crate::content::flowers::variant;
use crate::content::flowers::{self, BindTarget, FunctionalFlower, flower_readout};
use crate::content::wand::{BindableBlock, WandableBlock};
use crate::mana::hud;
use crate::module::BotaniaModule;
use crate::state::{self, compound, key, read_int};

/// `BotaniaFlowerBlocks.POLLIDISIAC`.
pub const ID: &str = "botania:pollidisiac";
const FLOWER: &str = "pollidisiac";
const NAME: &str = "Pollidisiac";

/// `PollidisiacBlockEntity.getMaxMana`.
pub const MAX_MANA: i32 = 120;
/// `PollidisiacBlockEntity.getColor`.
const HUD_COLOUR: u32 = 0xCF_4919;
/// `MANA_COST`: one food item.
const COST: i32 = 12;
/// `RANGE`: the box is the block inflated by this.
const RANGE: i32 = 6;
/// `setInLoveTime(1200)`.
const LOVE_TICKS: i32 = 1200;
/// A baby this far from grown (ticks) only eats on whole seconds (`-age % 100`).
const BABY_FEED_BELOW: i32 = -600;
const BABY_FEED_PERIOD: i32 = 100;
/// `ClientboundEntityEventPacket` 18, the hearts.
const LOVE_EVENT: u8 = 18;
const MOOSHROOM_EAT: &str = "minecraft:entity.mooshroom.eat";
const SMALL_FLOWERS: &str = "minecraft:small_flowers";

/// Upstream's saved key, and the three modes' serialised names.
pub const KEY_MODE: &str = "mode";

/// The animal keys the port reads and writes (26.3 entity NBT).
const KEY_AGE: &str = "Age";
const KEY_FORCED_AGE: &str = "ForcedAge";
const KEY_IN_LOVE: &str = "InLove";
const KEY_TYPE: &str = "Type";
const KEY_STEW_EFFECTS: &str = "stew_effects";

/// `SuspiciousStewEffects.Entry`'s default duration, left out of the saved entry.
const STEW_DEFAULT_DURATION: i32 = 160;

/// `PollidisiacBlockEntity$Mode`: which animals the flower feeds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    FeedAdults,
    FeedBabies,
    FeedAll,
}

impl Mode {
    pub const ALL: [Self; 3] = [Self::FeedAdults, Self::FeedBabies, Self::FeedAll];

    /// `Mode.getSerializedName`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::FeedAdults => "feed_adults",
            Self::FeedBabies => "feed_babies",
            Self::FeedAll => "feed_all",
        }
    }

    /// `Mode.forName`: an unknown name is `FEED_ADULTS`.
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|mode| mode.name() == name)
            .unwrap_or_default()
    }

    /// `getNextMode`: the next in declaration order, wrapping.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::FeedAdults => Self::FeedBabies,
            Self::FeedBabies => Self::FeedAll,
            Self::FeedAll => Self::FeedAdults,
        }
    }

    /// The mode's predicate on `Animal.isBaby`.
    #[must_use]
    pub const fn feeds(self, baby: bool) -> bool {
        match self {
            Self::FeedAdults => !baby,
            Self::FeedBabies => baby,
            Self::FeedAll => true,
        }
    }

    /// `botaniamisc.pollidisiac.<name>`, the lang key the wand HUD shows.
    #[must_use]
    pub fn lang_key(self) -> String {
        format!("botaniamisc.pollidisiac.{}", self.name())
    }
}

/// A saved Pollidisiac: the functional-flower base and its feeding mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SavedPollidisiac {
    pub flower: FunctionalFlower,
    pub mode: Mode,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedPollidisiac {
    let mode = match nbt.get(&key(KEY_MODE)) {
        Some(Tag::String(name)) => Mode::from_name(&name.to_string_lossy()),
        _ => Mode::default(),
    };
    SavedPollidisiac {
        flower: FunctionalFlower::read(nbt, MAX_MANA),
        mode,
    }
}

/// The fields [`read`] reads, in key order.
#[must_use]
pub fn fields(saved: &SavedPollidisiac) -> Vec<(&'static str, Tag)> {
    let mut fields = saved.flower.fields();
    fields.push((KEY_MODE, Tag::String(saved.mode.name().into())));
    fields
}

/// `/botania info`'s line: the mana, the binding and the mode.
#[must_use]
pub fn readout(name: &str, saved: &SavedPollidisiac, pos: [i32; 3], time: i64) -> String {
    flower_readout(
        name,
        pos,
        saved.flower.mana,
        MAX_MANA,
        saved.flower.binding,
        &format!("mode {}", saved.mode.name()),
        time,
    )
}

/// Every id `variant::ids` gives, ground first, with its block key.
static BLOCKS: OnceLock<Vec<(BlockKey, &'static str)>> = OnceLock::new();
/// The food tag of each animal kind, and `#minecraft:small_flowers`.
static FOOD_TAGS: OnceLock<Vec<(&'static str, TagKey)>> = OnceLock::new();
static FLOWER_TAG: OnceLock<TagKey> = OnceLock::new();

/// The animals `Animal.isFood` answers for, each with the 26.3 item tag of what it eats.
const FOODS: &[(&str, &str)] = &[
    ("minecraft:armadillo", "minecraft:armadillo_food"),
    ("minecraft:axolotl", "minecraft:axolotl_food"),
    ("minecraft:bee", "minecraft:bee_food"),
    ("minecraft:camel", "minecraft:camel_food"),
    ("minecraft:camel_husk", "minecraft:camel_husk_food"),
    ("minecraft:cat", "minecraft:cat_food"),
    ("minecraft:chicken", "minecraft:chicken_food"),
    ("minecraft:cow", "minecraft:cow_food"),
    ("minecraft:donkey", "minecraft:horse_food"),
    ("minecraft:fox", "minecraft:fox_food"),
    ("minecraft:frog", "minecraft:frog_food"),
    ("minecraft:goat", "minecraft:goat_food"),
    ("minecraft:happy_ghast", "minecraft:happy_ghast_food"),
    ("minecraft:hoglin", "minecraft:hoglin_food"),
    ("minecraft:horse", "minecraft:horse_food"),
    ("minecraft:llama", "minecraft:llama_food"),
    ("minecraft:mooshroom", "minecraft:cow_food"),
    ("minecraft:mule", "minecraft:horse_food"),
    ("minecraft:nautilus", "minecraft:nautilus_food"),
    ("minecraft:ocelot", "minecraft:ocelot_food"),
    ("minecraft:panda", "minecraft:panda_food"),
    ("minecraft:pig", "minecraft:pig_food"),
    ("minecraft:rabbit", "minecraft:rabbit_food"),
    ("minecraft:sheep", "minecraft:sheep_food"),
    ("minecraft:sniffer", "minecraft:sniffer_food"),
    ("minecraft:strider", "minecraft:strider_food"),
    ("minecraft:trader_llama", "minecraft:llama_food"),
    ("minecraft:turtle", "minecraft:turtle_food"),
    ("minecraft:wolf", "minecraft:wolf_food"),
    ("minecraft:zombie_nautilus", "minecraft:nautilus_food"),
];

/// `SuspiciousEffectHolder.tryGet` for the small flowers: the stew effect and its duration in ticks.
const STEW_EFFECTS: &[(&str, &str, i32)] = &[
    ("minecraft:allium", "minecraft:fire_resistance", 80),
    ("minecraft:azure_bluet", "minecraft:blindness", 160),
    ("minecraft:blue_orchid", "minecraft:saturation", 7),
    ("minecraft:closed_eyeblossom", "minecraft:nausea", 140),
    ("minecraft:cornflower", "minecraft:jump_boost", 120),
    ("minecraft:dandelion", "minecraft:saturation", 7),
    ("minecraft:lily_of_the_valley", "minecraft:poison", 240),
    ("minecraft:open_eyeblossom", "minecraft:blindness", 220),
    ("minecraft:orange_tulip", "minecraft:weakness", 180),
    ("minecraft:oxeye_daisy", "minecraft:regeneration", 160),
    ("minecraft:pink_tulip", "minecraft:weakness", 180),
    ("minecraft:poppy", "minecraft:night_vision", 100),
    ("minecraft:red_tulip", "minecraft:weakness", 180),
    ("minecraft:torchflower", "minecraft:night_vision", 100),
    ("minecraft:white_tulip", "minecraft:weakness", 180),
    ("minecraft:wither_rose", "minecraft:wither", 160),
];

#[must_use]
fn stew_effect(item: &str) -> Option<(&'static str, i32)> {
    STEW_EFFECTS
        .iter()
        .find(|(flower, _, _)| *flower == item)
        .map(|(_, effect, duration)| (*effect, *duration))
}

/// The id `variant::ids` gave the block at `pos`, when it is one of this flower's.
fn id_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<&'static str> {
    let found = level.block(host, pos)?;
    BLOCKS
        .get()?
        .iter()
        .find_map(|(block, id)| (*block == found).then_some(*id))
}

/// `Animal.isFood(stack)` for the animal of type `kind`.
fn is_food(host: &dyn ServerHost, kind: &str, stack: &ItemStack) -> bool {
    let Some(tags) = FOOD_TAGS.get() else {
        return false;
    };
    tags.iter()
        .find(|(animal, _)| *animal == kind)
        .is_some_and(|(_, tag)| stack.item().is_in_tag(host.tags(), tag.typed()) == Some(true))
}

/// `isBrownMooshroomWithoutEffect` on the saved data of a mooshroom.
fn plain_brown_mooshroom(nbt: &Compound) -> bool {
    matches!(nbt.get(&key(KEY_TYPE)), Some(Tag::String(kind)) if kind.to_string_lossy() == "brown")
        && nbt.get(&key(KEY_STEW_EFFECTS)).is_none()
}

/// The eating test: a grown animal that is not already in love, or a baby on a whole-five-seconds tick.
#[must_use]
const fn wants_food(age: i32, in_love: bool) -> bool {
    (age == 0 && !in_love) || (age < BABY_FEED_BELOW && (-age) % BABY_FEED_PERIOD == 0)
}

/// `AgeableMob.ageUp(getSpeedUpSecondsWhenFeeding(-age), true)`: the baby's new `(Age, ForcedAge)`.
#[must_use]
fn fed_baby(age: i32, forced_age: i32) -> (i32, i32) {
    let seconds = ((-age / 20) as f32 * 0.1) as i32;
    let grown = (age + seconds * 20).min(0);
    let forced = forced_age + (grown - age);
    (if grown == 0 { forced } else { grown }, forced)
}

/// `Collections.shuffle`: `roll(n)` is a uniform number in `0..n`.
fn shuffle<T>(items: &mut [T], mut roll: impl FnMut(usize) -> usize) {
    for end in (2..=items.len()).rev() {
        items.swap(end - 1, roll(end));
    }
}

/// An animal in range: its entity, kind, whether it is a baby and its saved data.
struct Animal {
    entity: EntityRef,
    kind: &'static str,
    baby: bool,
    nbt: Compound,
}

impl Animal {
    fn age(&self) -> i32 {
        read_int(&self.nbt, KEY_AGE)
    }

    fn in_love(&self) -> bool {
        read_int(&self.nbt, KEY_IN_LOVE) > 0
    }
}

impl SavedPollidisiac {
    /// `getAnimals`: the animals in the block inflated by 6 that the mode feeds.
    fn animals(&self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Vec<Animal> {
        let (min, max) = feeding_box(variant::effective_pos(pos, variant::Variant::Normal));
        let mut found = Vec::new();
        let _ = level.visit_entities_in(&*host, min, max, &mut |entity| {
            found.push(entity);
            std::ops::ControlFlow::Continue(())
        });
        let mut animals = Vec::new();
        for entity in found {
            let Some(id) = shared::entity_id(&*host, entity) else {
                continue;
            };
            let Some((kind, _)) = FOODS.iter().find(|(animal, _)| *animal == id) else {
                continue;
            };
            let baby = host
                .living(entity)
                .and_then(|living| living.baby(&*host))
                .unwrap_or(false);
            if !self.mode.feeds(baby) {
                continue;
            }
            if let Some(nbt) = entity.nbt(host) {
                animals.push(Animal {
                    entity,
                    kind,
                    baby,
                    nbt,
                });
            }
        }
        animals
    }

    /// `getItems`: the items in the block inflated by 6 that the flower may touch.
    fn items(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Vec<ItemEntityRef> {
        let (min, max) = feeding_box(pos);
        let delay = shared::modulated_delay(&*host, level, pos);
        shared::item_entities_in(host, level, min, max)
            .into_iter()
            .filter(|item| shared::can_interact(&*host, *item, delay))
            .collect()
    }

    /// `PollidisiacBlockEntity.tickFlower` (`Pollidisiac:60–69`); answers whether to sync.
    fn tick(&mut self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
        let mut sync = self.flower.tick_base(host, level, pos, false);
        if self.flower.mana < COST {
            return sync;
        }
        let items = Self::items(host, level, pos);
        if items.is_empty() {
            return sync;
        }
        let animals = self.animals(host, level, pos);
        sync |= self.feed_animals(host, level, animals, &items);
        sync
    }

    /// `feedAnimal` (`Pollidisiac:93–153`); answers whether anything was fed.
    fn feed_animals(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        mut animals: Vec<Animal>,
        items: &[ItemEntityRef],
    ) -> bool {
        shuffle(&mut animals, |bound| {
            let bound = i32::try_from(bound).unwrap_or(i32::MAX);
            level
                .with_random(host, |random| random.next_int_bound(bound))
                .and_then(|roll| usize::try_from(roll).ok())
                .unwrap_or(0)
        });
        animals.sort_by_key(|animal| (animal.baby, animal.age().min(0)));
        let mut did = false;
        for animal in &animals {
            if wants_food(animal.age(), animal.in_love()) {
                if let Some(item) =
                    first_item(host, items, |host, stack| is_food(host, animal.kind, stack))
                {
                    self.consume(host, item);
                    did = true;
                    love(host, animal);
                }
                if self.flower.mana < COST {
                    break;
                }
            }
            if !animal.baby && plain_brown_mooshroom(&animal.nbt) {
                if let Some((item, effect)) = first_flower(host, items) {
                    self.consume(host, item);
                    did = true;
                    stew(host, animal, effect);
                }
                if self.flower.mana < COST {
                    break;
                }
            }
        }
        did
    }

    /// `consumeFoodItemAndMana`.
    fn consume(&mut self, host: &mut dyn ServerHost, item: ItemEntityRef) {
        shared::take_from_item(host, item, 1);
        self.flower.add_mana(-COST);
    }
}

/// The block inflated by `RANGE`: `pos - 6 … pos + 7`.
fn feeding_box(pos: [i32; 3]) -> ([f64; 3], [f64; 3]) {
    (
        pos.map(|c| f64::from(c - RANGE)),
        pos.map(|c| f64::from(c + RANGE + 1)),
    )
}

/// The first item of `items` that still holds a stack `wanted` accepts.
fn first_item(
    host: &mut dyn ServerHost,
    items: &[ItemEntityRef],
    wanted: impl Fn(&dyn ServerHost, &ItemStack) -> bool,
) -> Option<ItemEntityRef> {
    items
        .iter()
        .copied()
        .find(|item| shared::item_stack(&*host, *item).is_some_and(|stack| wanted(&*host, &stack)))
}

/// The first small flower among `items` that gives a stew effect.
fn first_flower(
    host: &mut dyn ServerHost,
    items: &[ItemEntityRef],
) -> Option<(ItemEntityRef, (&'static str, i32))> {
    items.iter().copied().find_map(|item| {
        let stack = shared::item_stack(&*host, item)?;
        let small = FLOWER_TAG
            .get()
            .is_some_and(|tag| stack.item().is_in_tag(host.tags(), tag.typed()) == Some(true));
        let id = stack.item().id(&*host)?.to_string();
        small.then(|| stew_effect(&id)).flatten().map(|e| (item, e))
    })
}

/// A fed baby ages up; a fed adult falls in love; either shows hearts.
fn love(host: &mut dyn ServerHost, animal: &Animal) {
    let write = if animal.baby {
        let (age, forced) = fed_baby(animal.age(), read_int(&animal.nbt, KEY_FORCED_AGE));
        compound(vec![
            (KEY_AGE, Tag::Int(age)),
            (KEY_FORCED_AGE, Tag::Int(forced)),
        ])
    } else {
        compound(vec![(KEY_IN_LOVE, Tag::Int(LOVE_TICKS))])
    };
    animal.entity.merge_nbt(host, write);
    animal.entity.broadcast_event(host, LOVE_EVENT);
}

/// `MushroomCow.setEffect` and the eating sound.
fn stew(host: &mut dyn ServerHost, animal: &Animal, (effect, duration): (&str, i32)) {
    let mut entry = vec![("id", Tag::String(effect.into()))];
    if duration != STEW_DEFAULT_DURATION {
        entry.push(("duration", Tag::Int(duration)));
    }
    let write = compound(vec![(
        KEY_STEW_EFFECTS,
        Tag::List(vec![Tag::Compound(compound(entry))]),
    )]);
    animal.entity.merge_nbt(host, write);
    animal.entity.play_sound(host, MOOSHROOM_EAT, 2.0, 1.0);
}

pub struct PollidisiacModule;

impl BotaniaModule for PollidisiacModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&PollidisiacWand)
    }

    fn wandable(&self) -> Option<&'static dyn WandableBlock> {
        Some(&PollidisiacWand)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&PollidisiacWand)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let id = id_at(host, level, pos)?;
        let nbt = host.block_entity(level, pos)?.data(host)?;
        Some(readout(
            display_name(id),
            &read(&nbt),
            pos,
            level.game_time(host).unwrap_or(0),
        ))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        shared::register_shared(r);
        let ids = variant::ids(FLOWER, false);
        let _ = BLOCKS.set(ids.iter().map(|id| (r.block_key(id), *id)).collect());
        let _ = FOOD_TAGS.set(
            FOODS
                .iter()
                .map(|(animal, tag)| (*animal, r.tag_key(tag)))
                .collect(),
        );
        let _ = FLOWER_TAG.set(r.tag_key(SMALL_FLOWERS));
        for id in ids {
            let path = id.split_once(':').map_or(*id, |(_, path)| path);
            let ty = r.block_entity_type(path).blocks(&[id]).build();
            let _ = r.block_entity_part(&ty, PollidisiacPart);
        }
    }
}

/// The name a readout and the HUD give the ground or floating block.
fn display_name(id: &str) -> &'static str {
    if id == ID {
        NAME
    } else {
        "Floating Pollidisiac"
    }
}

/// The Pollidisiac's wand side: `WandBindable`, `Wandable` and `PollidisiacBlockEntity$WandHud`.
struct PollidisiacWand;

impl BindableBlock for PollidisiacWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        id_at(host, level, pos).is_some()
    }

    /// `Bindable:140`: always.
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
        flowers::bind_to(host, level, pos, BindTarget::Pool, target)
    }
}

impl WandableBlock for PollidisiacWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        id_at(host, level, pos).is_some()
    }

    /// `onUsedByWand` (`Pollidisiac:195–202`): no player, or a sneaking one, takes the next mode and syncs; any other click fails.
    fn on_used_by_wand(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        player: Option<u128>,
        sneaking: bool,
        _: BlockHit,
    ) -> bool {
        if player.is_some() && !sneaking {
            return false;
        }
        let Some(entity) = host.block_entity(level, pos) else {
            return false;
        };
        let Some(nbt) = entity.data(&*host) else {
            return false;
        };
        let next = read(&nbt).mode.next();
        let write = compound(vec![(KEY_MODE, Tag::String(next.name().into()))]);
        if state::merge_data(host, level, pos, write) {
            let _ = entity.sync(host);
        }
        true
    }
}

impl WandHudBlock for PollidisiacWand {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        id_at(host, level, pos).is_some()
    }

    /// `PollidisiacBlockEntity$WandHud.renderHUD`: the flower's HUD in a taller box, the mode under the bar in the flower's colour.
    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        let Some(id) = id_at(host, level, pos) else {
            return;
        };
        if data.get(&key(state::KEY_MANA)).is_none() {
            return;
        }
        let saved = read(data);
        let label = Text::translate(saved.mode.lang_key(), Vec::new());
        let width = hud::width(draw, &label);
        let pad = (width + 4) / 2;
        let extra = shared::BoxExtra {
            left: pad,
            right: pad,
            height: 40,
        };
        shared::draw_hud(host, draw, level, pos, id, HUD_COLOUR, &saved.flower, extra);
        let [_, cy] = hud::centre(draw);
        let x = (draw.size()[0] as i32 - width) / 2;
        hud::text(draw, &label, [x, cy + 30], HUD_COLOUR);
    }
}

/// `SpecialFlowerBlockEntity.commonTick` for the Pollidisiac: the base tick, then the feeding.
struct PollidisiacPart;

#[mod_api::sunrise_part]
impl BlockPart for PollidisiacPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for PollidisiacPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, mut saved)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), read(view.nbt())))
        else {
            return;
        };
        let sync = saved.tick(event.subject.host(), level, pos);
        state::write_back(event, fields(&saved));
        if sync && let Some(handle) = event.subject.with_view(|view| view.handle()) {
            let _ = handle.sync(event.subject.host());
        }
    }

    /// `writeToPacketNBT`: the flower's fields and `mode`, for the wand HUD.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let saved = read(event.entity.nbt());
        let mut out = saved.flower.update_fields();
        out.push((KEY_MODE, Tag::String(saved.mode.name().into())));
        Some(compound(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::flowers::KEY_BINDING;
    use crate::state::KEY_MANA;

    fn saved(mana: i32, mode: Mode) -> SavedPollidisiac {
        SavedPollidisiac {
            flower: FunctionalFlower {
                mana,
                max_mana: MAX_MANA,
                binding: Some([4, 64, -2]),
                ticks_existed: 9,
                redstone_signal: 0,
            },
            mode,
        }
    }

    #[test]
    fn the_flower_registers_its_ground_and_floating_ids() {
        assert_eq!(
            variant::ids(FLOWER, false),
            &["botania:pollidisiac", "botania:floating_pollidisiac"]
        );
        assert_eq!(ID, variant::ids(FLOWER, false)[0]);
        assert_eq!(display_name("botania:pollidisiac"), "Pollidisiac");
        assert_eq!(
            display_name("botania:floating_pollidisiac"),
            "Floating Pollidisiac"
        );
    }

    #[test]
    fn the_constants_are_the_jar_s() {
        assert_eq!((MAX_MANA, COST, RANGE, LOVE_TICKS), (120, 12, 6, 1200));
        assert_eq!(HUD_COLOUR, 13_584_665);
    }

    #[test]
    fn the_modes_cycle_adults_babies_all() {
        assert_eq!(Mode::default(), Mode::FeedAdults);
        assert_eq!(Mode::FeedAdults.next(), Mode::FeedBabies);
        assert_eq!(Mode::FeedBabies.next(), Mode::FeedAll);
        assert_eq!(Mode::FeedAll.next(), Mode::FeedAdults);
    }

    #[test]
    fn the_modes_serialise_by_name_and_an_unknown_name_is_adults() {
        for mode in Mode::ALL {
            assert_eq!(Mode::from_name(mode.name()), mode);
        }
        assert_eq!(Mode::FeedBabies.name(), "feed_babies");
        assert_eq!(Mode::from_name(""), Mode::FeedAdults);
        assert_eq!(Mode::from_name("FEED_ALL"), Mode::FeedAdults);
    }

    #[test]
    fn each_mode_picks_its_animals() {
        assert!(Mode::FeedAdults.feeds(false) && !Mode::FeedAdults.feeds(true));
        assert!(!Mode::FeedBabies.feeds(false) && Mode::FeedBabies.feeds(true));
        assert!(Mode::FeedAll.feeds(false) && Mode::FeedAll.feeds(true));
    }

    #[test]
    fn the_hud_looks_the_mode_up_under_botaniamisc() {
        assert_eq!(
            Mode::FeedBabies.lang_key(),
            "botaniamisc.pollidisiac.feed_babies"
        );
    }

    #[test]
    fn the_saved_flower_round_trips_with_its_mode() {
        for mode in Mode::ALL {
            let flower = saved(7, mode);
            assert_eq!(read(&compound(fields(&flower))), flower);
        }
        let nbt = compound(fields(&saved(7, Mode::FeedAll)));
        assert_eq!(
            nbt.get(&key(KEY_MODE)),
            Some(&Tag::String("feed_all".into()))
        );
        assert_eq!(nbt.get(&key(KEY_MANA)), Some(&Tag::Int(7)));
        assert!(nbt.get(&key(KEY_BINDING)).is_some());
    }

    #[test]
    fn a_fresh_flower_feeds_adults_with_the_flower_cap() {
        let fresh = read(&Compound::new());
        assert_eq!(fresh.mode, Mode::FeedAdults);
        assert_eq!(fresh.flower.max_mana, 120);
        assert_eq!(fresh.flower.mana, 0);
        let odd = compound(vec![(KEY_MODE, Tag::Int(2))]);
        assert_eq!(read(&odd).mode, Mode::FeedAdults);
    }

    #[test]
    fn mana_above_the_cap_reads_clamped() {
        let nbt = compound(vec![(KEY_MANA, Tag::Int(999))]);
        assert_eq!(read(&nbt).flower.mana, 120);
    }

    #[test]
    fn the_readout_names_the_mode() {
        assert_eq!(
            readout("Pollidisiac", &saved(50, Mode::FeedBabies), [1, 64, -3], 99),
            "Pollidisiac at [1, 64, -3]: 50/120 mana, binding [4, 64, -2], mode feed_babies, t=99"
        );
    }

    #[test]
    fn the_box_is_the_block_inflated_by_six() {
        assert_eq!(
            feeding_box([10, 64, 20]),
            ([4.0, 58.0, 14.0], [17.0, 71.0, 27.0])
        );
    }

    #[test]
    fn a_grown_animal_not_in_love_eats() {
        assert!(wants_food(0, false));
        assert!(!wants_food(0, true));
        assert!(!wants_food(6000, false));
    }

    #[test]
    fn a_baby_eats_only_on_whole_five_second_ticks_past_thirty_seconds() {
        assert!(wants_food(-700, false));
        assert!(wants_food(-24000, true));
        assert!(!wants_food(-701, false));
        assert!(!wants_food(-600, false));
        assert!(!wants_food(-100, false));
    }

    #[test]
    fn a_fed_baby_gains_a_tenth_of_the_wait_in_whole_seconds() {
        assert_eq!(fed_baby(-24000, 0), (-21600, 2400));
        assert_eq!(fed_baby(-700, 0), (-700 + 60, 60));
    }

    #[test]
    fn a_baby_close_to_grown_does_not_pass_zero_and_takes_the_forced_age() {
        let (age, forced) = fed_baby(-100, 0);
        assert_eq!((age, forced), (-100, 0));
        let (age, forced) = fed_baby(-10, 0);
        assert_eq!((age, forced), (-10, 0));
        let (age, forced) = fed_baby(-24000, 21600);
        assert_eq!((age, forced), (-21600, 24000));
    }

    #[test]
    fn shuffle_swaps_from_the_end_as_java_does() {
        let mut items = [0, 1, 2, 3];
        let mut asked = Vec::new();
        shuffle(&mut items, |bound| {
            asked.push(bound);
            0
        });
        assert_eq!(asked, [4, 3, 2]);
        assert_eq!(items, [1, 2, 3, 0]);
        let mut one = [9];
        shuffle(&mut one, |_| unreachable!());
        assert_eq!(one, [9]);
    }

    #[test]
    fn adults_sort_before_babies_and_the_youngest_babies_first() {
        let mut animals = [(true, -100), (false, 0), (true, -24000), (false, 6000)];
        animals.sort_by_key(|(baby, age): &(bool, i32)| (*baby, (*age).min(0)));
        assert_eq!(
            animals,
            [(false, 0), (false, 6000), (true, -24000), (true, -100)]
        );
    }

    #[test]
    fn only_a_brown_mooshroom_without_an_effect_takes_a_flower() {
        let brown = compound(vec![(KEY_TYPE, Tag::String("brown".into()))]);
        assert!(plain_brown_mooshroom(&brown));
        let red = compound(vec![(KEY_TYPE, Tag::String("red".into()))]);
        assert!(!plain_brown_mooshroom(&red));
        assert!(!plain_brown_mooshroom(&Compound::new()));
        let mut stewed = brown.clone();
        stewed.insert(key(KEY_STEW_EFFECTS), Tag::List(Vec::new()));
        assert!(!plain_brown_mooshroom(&stewed));
    }

    #[test]
    fn the_food_table_has_no_duplicate_animal_and_names_namespaced_tags() {
        for (index, (animal, tag)) in FOODS.iter().enumerate() {
            assert!(animal.starts_with("minecraft:") && tag.ends_with("_food"));
            assert!(FOODS[..index].iter().all(|(other, _)| other != animal));
        }
        assert!(FOODS.contains(&("minecraft:cow", "minecraft:cow_food")));
        assert!(FOODS.contains(&("minecraft:mooshroom", "minecraft:cow_food")));
    }

    #[test]
    fn a_small_flower_gives_its_stew_effect() {
        assert_eq!(
            stew_effect("minecraft:poppy"),
            Some(("minecraft:night_vision", 100))
        );
        assert_eq!(
            stew_effect("minecraft:dandelion"),
            Some(("minecraft:saturation", 7))
        );
        assert_eq!(stew_effect("minecraft:stone"), None);
        for (flower, effect, duration) in STEW_EFFECTS {
            assert!(flower.starts_with("minecraft:") && effect.starts_with("minecraft:"));
            assert!(*duration > 0);
        }
    }
}
