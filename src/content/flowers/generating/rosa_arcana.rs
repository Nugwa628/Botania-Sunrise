//! Rosa Arcana (`RosaArcanaBlockEntity`; s5.md §2): turns player experience, experience orbs and enchantments into mana.
use std::ops::ControlFlow;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockPart, ClientHost,
    Compound, DrawContext, Host, Identifier, ItemEntityRef, ItemKey, ItemStack, LevelRef,
    PlayerRef, Registrar, RegistrationContext, RemovalReason, ServerHost, SoundSource, Tag,
};

use crate::client::hud::WandHudBlock;
use crate::content::flowers::{self, Bindable, GeneratingFlower, flower_readout};
use crate::content::spreader;
use crate::content::wand::BindableBlock;
use crate::mana::{ManaBlock, ManaReceiver, hud};
use crate::module::BotaniaModule;
use crate::state::{self, compound, key, saturating_i32, whole_number};

/// `BotaniaFlowerBlocks.ROSA_ARCANA`.
pub const ID: &str = "botania:rosa_arcana";
const FLOATING_ID: &str = "botania:floating_rosa_arcana";
const TYPE: &str = "rosa_arcana";
const NAME: &str = "Rosa Arcana";

/// `RosaArcanaBlockEntity.MANA_PER_XP`, `getMaxMana` and `getColor`.
pub const MANA_PER_XP: i32 = 50;
pub const MAX_MANA: i32 = 6000;
const HUD_COLOUR: u32 = 0xFF_8EF8;

const ENCHANTED_BOOK: &str = "minecraft:enchanted_book";
const BOOK: &str = "minecraft:book";
const ORB_SOUND: &str = "minecraft:entity.experience_orb.pickup";
const DISENCHANT_SOUND: &str = "botania:arcane_rose_disenchant";
const COMPONENT_ENCHANTMENTS: &str = "minecraft:enchantments";
const COMPONENT_STORED: &str = "minecraft:stored_enchantments";
const COMPONENT_REPAIR_COST: &str = "minecraft:repair_cost";
const COMPONENT_CUSTOM_NAME: &str = "minecraft:custom_name";

static FLOATING_BLOCK: ManaBlock = ManaBlock::new(FLOATING_ID, NAME, |nbt| Box::new(read(nbt)));
pub static BLOCK: ManaBlock =
    ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt))).with_sibling(&FLOATING_BLOCK);

/// A saved Rosa Arcana: only the generating-flower base (`tickFlower` adds no keys of its own).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SavedRosa {
    pub flower: GeneratingFlower,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedRosa {
    SavedRosa {
        flower: GeneratingFlower::read(nbt, MAX_MANA),
    }
}

/// The fields [`read`] reads.
#[must_use]
pub fn fields(saved: &SavedRosa) -> Vec<(&'static str, Tag)> {
    saved.flower.fields()
}

/// The effect box `getEffectivePos().offset(-1)` to `.offset(2)`: block corners with no `+ 1`, so 3 wide.
#[must_use]
pub fn effect_box(pos: [i32; 3]) -> ([f64; 3], [f64; 3]) {
    (pos.map(|c| f64::from(c - 1)), pos.map(|c| f64::from(c + 2)))
}

/// `AABB.intersects`: face contact does not count.
#[must_use]
pub fn overlaps(bounds: [[f64; 3]; 2], min: [f64; 3], max: [f64; 3]) -> bool {
    (0..3).all(|axis| bounds[0][axis] < max[axis] && bounds[1][axis] > min[axis])
}

/// Rule 1's test (`Rosa:61`): some experience, and on the ground.
#[must_use]
pub fn player_gives_xp(level: i32, progress: f32, on_ground: bool) -> bool {
    (level > 0 || progress > 0.0) && on_ground
}

/// Rule 2's mana (`Rosa:74`): the orb's value (not its merge count) times 50.
#[must_use]
pub fn orb_mana(value: i32) -> i32 {
    value.saturating_mul(MANA_PER_XP)
}

/// What eating one unit of an orb leaves (`Rosa:75–78`): its merge count minus one, or nothing at 1.
#[must_use]
pub fn orb_remaining(count: u32) -> Option<u32> {
    count.checked_sub(1).filter(|left| *left > 0)
}

/// `getEnchantmentXpValue` (`Rosa:115–126`): the sum of every non-curse enchantment's minimum cost at its level.
#[must_use]
pub fn enchantment_xp_value(
    enchantments: &[(String, u32)],
    is_curse: impl Fn(&str) -> bool,
    min_cost: impl Fn(&str, u32) -> Option<i32>,
) -> i32 {
    enchantments
        .iter()
        .filter(|(id, _)| !is_curse(id))
        .filter_map(|(id, level)| min_cost(id, *level))
        .fold(0, i32::saturating_add)
}

/// The levels a component patch holds under `component` (an `ItemEnchantments` map `{id: level}`).
#[must_use]
pub fn read_enchantments(patch: &Compound, component: &str) -> Vec<(String, u32)> {
    let Some(Tag::Compound(levels)) = patch.get(&key(component)) else {
        return Vec::new();
    };
    levels
        .iter()
        .filter_map(|(id, level)| {
            let level = u32::try_from(whole_number(level)?)
                .ok()
                .filter(|l| *l > 0)?;
            Some((id.to_string_lossy(), level))
        })
        .collect()
}

/// `AnvilMenu.calculateIncreasedRepairCost`: `cost * 2 + 1`, saturating.
#[must_use]
pub fn increased_repair_cost(cost: i32) -> i32 {
    cost.saturating_mul(2).saturating_add(1)
}

/// What `removeNonCurses` (`Rosa:131–150`) leaves of a stack.
#[derive(Debug, PartialEq)]
pub enum Disenchanted {
    /// An enchanted book with no curse left: a fresh book that keeps only the custom name.
    PlainBook,
    /// The component patch with only the curses (`enchantments`, or `stored_enchantments` on a book), and the repair cost.
    Patched(Compound),
}

/// `removeNonCurses`: drop every non-curse enchantment and recompute the repair cost from the curses left.
#[must_use]
pub fn disenchant(patch: &Compound, book: bool, is_curse: impl Fn(&str) -> bool) -> Disenchanted {
    let source = if book {
        COMPONENT_STORED
    } else {
        COMPONENT_ENCHANTMENTS
    };
    let curses: Vec<(String, u32)> = read_enchantments(patch, source)
        .into_iter()
        .filter(|(id, _)| is_curse(id))
        .collect();
    if book && curses.is_empty() {
        return Disenchanted::PlainBook;
    }
    let mut out = patch.clone();
    out.remove(&key(COMPONENT_ENCHANTMENTS));
    out.remove(&key(COMPONENT_STORED));
    out.remove(&key(COMPONENT_REPAIR_COST));
    if !curses.is_empty() {
        let levels = curses
            .iter()
            .map(|(id, level)| (key(id), Tag::Int(saturating_i32(*level))))
            .fold(Compound::new(), |mut levels, (id, level)| {
                levels.insert(id, level);
                levels
            });
        out.insert(key(source), Tag::Compound(levels));
        let cost = curses.iter().fold(0, |cost, _| increased_repair_cost(cost));
        out.insert(key(COMPONENT_REPAIR_COST), Tag::Int(cost));
    }
    Disenchanted::Patched(out)
}

impl SavedRosa {
    /// One server tick (`Special:143–144`, `Bindable:66–82`, `Gen:77–84`, then `tickFlower`); answers whether to sync.
    fn tick(&mut self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
        let mut sync = self.flower.tick_binding(&*host, level, pos);
        sync |= self.flower.empty_into_collector(host, level) > 0;
        if self.flower.mana >= MAX_MANA {
            return sync;
        }
        let (min, max) = effect_box(pos);
        // Each rule acts at most once a tick and ends the tick (`Rosa:66`, `:83`, `:107`).
        let acted = self.absorb_player(host, level, min, max)
            || self.absorb_orb(host, level, pos, min, max)
            || self.disenchant_item(host, level, pos, min, max);
        sync || acted
    }

    /// Rule 1: one experience point from the first player in the box who has some and stands on the ground.
    fn absorb_player(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        min: [f64; 3],
        max: [f64; 3],
    ) -> bool {
        let mut players: Vec<PlayerRef> = Vec::new();
        let _ = level.visit_online_players(&*host, &mut |player| {
            players.push(player);
            ControlFlow::Continue(())
        });
        for player in players {
            let Some(body) = player.body(&*host) else {
                continue;
            };
            let entity = body.entity();
            let in_box = entity
                .bounding_box(&*host)
                .is_some_and(|bounds| overlaps(bounds, min, max));
            let Some(xp) = player.experience(&*host) else {
                continue;
            };
            if in_box
                && player_gives_xp(
                    xp.level,
                    xp.progress,
                    entity.on_ground(&*host).unwrap_or(false),
                )
                && player.give_experience_points(host, -1)
            {
                self.flower.add_mana(MANA_PER_XP);
                return true;
            }
        }
        false
    }

    /// Rule 2: one unit of the first live experience orb in the box, 50 mana a point.
    fn absorb_orb(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        min: [f64; 3],
        max: [f64; 3],
    ) -> bool {
        let mut orbs = Vec::new();
        let _ = level.visit_experience_orbs(&*host, min, max, &mut |orb| {
            orbs.push(orb);
            ControlFlow::Continue(())
        });
        for orb in orbs {
            let (Ok(value), Ok(count)) = (orb.value(&*host), orb.count(&*host)) else {
                continue;
            };
            if count == 0 {
                continue;
            }
            self.flower.add_mana(orb_mana(value));
            match orb_remaining(count) {
                Some(left) => {
                    let _ = orb.set_count(host, left);
                }
                None => {
                    let _ = orb.entity().remove(host, RemovalReason::Discarded);
                }
            }
            let [r1, r2] = random_floats(host, level);
            play(host, level, pos, ORB_SOUND, 0.07, (r1 - r2) * 0.35 + 0.9);
            return true;
        }
        false
    }

    /// Rule 3: the first enchanted book or item with experience value is stripped to its curses and its value dropped as orbs.
    fn disenchant_item(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        min: [f64; 3],
        max: [f64; 3],
    ) -> bool {
        let mut items: Vec<ItemEntityRef> = Vec::new();
        let reader: &dyn Host = &*host;
        let _ = level.visit_entities_in(reader, min, max, &mut |entity| {
            if let Some(item) = reader.item_entity(entity) {
                items.push(item);
            }
            ControlFlow::Continue(())
        });
        let Some(book) = item_key(&*host, ENCHANTED_BOOK) else {
            return false;
        };
        let curses = curse_ids(&*host);
        for item in items {
            let Some(stack) = item.with_stack(&*host, |view| view.project()).flatten() else {
                continue;
            };
            let is_book = stack.item() == book;
            let patch = stack
                .components()
                .map(|c| c.as_nbt().clone())
                .unwrap_or_default();
            let source = if is_book {
                COMPONENT_STORED
            } else {
                COMPONENT_ENCHANTMENTS
            };
            let enchanted = !read_enchantments(&patch, COMPONENT_ENCHANTMENTS).is_empty();
            if !is_book && !enchanted {
                continue;
            }
            let xp = enchantment_xp_value(
                &read_enchantments(&patch, source),
                |id| curses.iter().any(|curse| curse == id),
                |id, level| host.enchantment_min_cost(id, level),
            );
            if xp <= 0 {
                continue;
            }
            let Some(stripped) = stripped_stack(&*host, &stack, &patch, is_book, &curses) else {
                continue;
            };
            let entity = item.entity();
            let (Some(at), Some(motion)) = (entity.position(&*host), entity.delta_movement(&*host))
            else {
                continue;
            };
            // Spawn before shrinking so a refused spawn loses nothing.
            let spawned =
                level.spawn_item_with_motion(host, at[0], at[1], at[2], stripped, motion, 0);
            if !matches!(spawned, Ok(Some(_))) {
                continue;
            }
            consume_one(host, item, stack);
            let [pitch] = random_floats::<1>(host, level);
            play(host, level, pos, DISENCHANT_SOUND, 1.0, pitch * 0.1 + 0.9);
            let centre = pos.map(|c| f64::from(c) + 0.5);
            let _ = level.award_experience(
                host,
                centre[0],
                centre[1],
                centre[2],
                u32::try_from(xp).unwrap_or(0),
            );
            return true;
        }
        false
    }
}

fn item_key(host: &dyn Host, id: &str) -> Option<ItemKey> {
    host.item_key(&Identifier::parse(id).ok()?)
}

/// The curse enchantments (`#minecraft:curse`) of the world's registry.
fn curse_ids(host: &dyn Host) -> Vec<String> {
    host.enchantments()
        .into_iter()
        .filter(|info| info.curse)
        .map(|info| info.id)
        .collect()
}

/// The one-item stack `removeNonCurses` makes from `stack` (count 1).
fn stripped_stack(
    host: &dyn Host,
    stack: &ItemStack,
    patch: &Compound,
    is_book: bool,
    curses: &[String],
) -> Option<ItemStack> {
    let mut out = match disenchant(patch, is_book, |id| curses.iter().any(|curse| curse == id)) {
        Disenchanted::PlainBook => {
            let mut book = ItemStack::of(item_key(host, BOOK)?);
            book.copy_component_from(stack, COMPONENT_CUSTOM_NAME);
            book
        }
        Disenchanted::Patched(patch) => {
            let mut out = stack.clone();
            out.set_components(patch).ok()?;
            out
        }
    };
    out.set_count(1).ok()?;
    Some(out)
}

/// `EntityHelper.shrinkItem`: take one item; the last removes the entity.
fn consume_one(host: &mut dyn ServerHost, item: ItemEntityRef, mut stack: ItemStack) {
    let count = stack.count();
    if count > 1 {
        if stack.set_count(count - 1).is_ok() {
            let _ = item.set_stack(host, Some(stack));
        }
    } else {
        let _ = item.entity().remove(host, RemovalReason::Discarded);
    }
}

/// `N` draws of `Level.random.nextFloat()`.
fn random_floats<const N: usize>(host: &mut dyn ServerHost, level: LevelRef) -> [f32; N] {
    level
        .with_random(host, |random| std::array::from_fn(|_| random.next_float()))
        .unwrap_or([0.5; N])
}

/// `Level.playSound(null, pos, event, BLOCKS, volume, pitch)`: at the block's centre.
fn play(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    sound: &str,
    volume: f32,
    pitch: f32,
) {
    let centre = pos.map(|c| f64::from(c) + 0.5);
    level.play_sound(
        host,
        sound,
        centre,
        SoundSource::Blocks,
        volume,
        pitch,
        None,
    );
}

impl ManaReceiver for SavedRosa {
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
        flower_readout(
            NAME,
            pos,
            self.flower.mana,
            MAX_MANA,
            self.flower.binding(),
            "",
            time,
        )
    }
}

pub struct RosaArcanaModule;

impl BotaniaModule for RosaArcanaModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&RosaWand)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&RosaWand)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let ty = r.block_entity_type(TYPE).blocks(&[ID, FLOATING_ID]).build();
        let _ = r.block_entity_part(&ty, RosaPart);
    }
}

/// The wand side: `BindableSpecialFlowerBlockEntity` and its `BindableFlowerWandHud`.
struct RosaWand;

impl BindableBlock for RosaWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCK.is_at(host, level, pos)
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
        flowers::bind_to(host, level, pos, flowers::BindTarget::Collector, target)
    }
}

impl WandHudBlock for RosaWand {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCK.is_at(host, level, pos)
    }

    /// `BindableFlowerWandHud.renderHUD` (`Bindable:210–220`): its box, then the complex mana HUD with the spreader icon.
    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        if data.get(&key(state::KEY_MANA)).is_none() {
            return;
        }
        let saved = read(data);
        let name = hud::block_name(ID);
        let [cx, cy] = hud::centre(draw);
        let left = (102.max(hud::width(draw, &name)) + 4) / 2;
        hud::hud_box(draw, [cx - left, cy + 8, cx + left + 20, cy + 30]);
        let valid = saved
            .flower
            .binding()
            .is_some_and(|at| flowers::would_be_valid(host, level, pos, saved.flower.target(), at));
        hud::complex_mana_hud(
            draw,
            HUD_COLOUR,
            saved.flower.mana,
            MAX_MANA,
            &name,
            spreader::item(),
            valid,
        );
    }
}

/// `SpecialFlowerBlockEntity.commonTick` for the Rosa Arcana: tick, bind, transfer, absorb.
struct RosaPart;

#[mod_api::sunrise_part]
impl BlockPart for RosaPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for RosaPart {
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

    /// `writeToPacketNBT`: mana, `ticksExisted` and `binding`, for the wand HUD.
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
    use crate::content::flowers::{KEY_BINDING, KEY_TICKS_EXISTED};
    use crate::state::KEY_MANA;

    fn saved(binding: Option<[i32; 3]>, ticks_existed: u32) -> SavedRosa {
        SavedRosa {
            flower: GeneratingFlower {
                mana: 321,
                max_mana: MAX_MANA,
                binding,
                ticks_existed,
            },
        }
    }

    fn levels(entries: &[(&str, i32)]) -> Tag {
        Tag::Compound(compound_owned(entries))
    }

    fn compound_owned(entries: &[(&str, i32)]) -> Compound {
        let mut levels = Compound::new();
        for (id, level) in entries {
            levels.insert(key(id), Tag::Int(*level));
        }
        levels
    }

    fn patch(entries: Vec<(&str, Tag)>) -> Compound {
        let mut patch = Compound::new();
        for (name, tag) in entries {
            patch.insert(key(name), tag);
        }
        patch
    }

    fn curse(id: &str) -> bool {
        matches!(id, "minecraft:binding_curse" | "minecraft:vanishing_curse")
    }

    fn min_cost(id: &str, level: u32) -> Option<i32> {
        let level = i32::try_from(level).ok()?;
        match id {
            "minecraft:sharpness" => Some(1 + (level - 1) * 11),
            "minecraft:unbreaking" => Some(5 + (level - 1) * 8),
            "minecraft:mending" => Some(level * 25),
            "minecraft:binding_curse" | "minecraft:vanishing_curse" => Some(25),
            _ => None,
        }
    }

    #[test]
    fn the_constants_are_the_specs() {
        assert_eq!(ID, "botania:rosa_arcana");
        assert_eq!(MANA_PER_XP, 50);
        assert_eq!(MAX_MANA, 6000);
        assert_eq!(HUD_COLOUR, 16_748_280);
    }

    #[test]
    fn a_player_with_levels_or_progress_on_the_ground_gives_a_point() {
        assert!(player_gives_xp(1, 0.0, true));
        assert!(player_gives_xp(0, 0.01, true));
        assert!(player_gives_xp(30, 0.5, true));
    }

    #[test]
    fn a_player_with_no_experience_or_in_the_air_gives_nothing() {
        assert!(!player_gives_xp(0, 0.0, true));
        assert!(!player_gives_xp(5, 0.5, false));
        assert!(!player_gives_xp(0, 0.5, false));
        assert!(!player_gives_xp(-1, 0.0, true));
    }

    #[test]
    fn an_orb_is_worth_fifty_times_its_value_not_its_count() {
        assert_eq!(orb_mana(1), 50);
        assert_eq!(orb_mana(3), 150);
        assert_eq!(orb_mana(2477), 123_850);
        assert_eq!(orb_mana(0), 0);
    }

    #[test]
    fn an_orb_value_cannot_overflow_the_mana() {
        assert_eq!(orb_mana(i32::MAX), i32::MAX);
        assert_eq!(orb_mana(i32::MIN), i32::MIN);
    }

    #[test]
    fn eating_a_merged_orb_takes_one_count_and_the_last_removes_it() {
        assert_eq!(orb_remaining(5), Some(4));
        assert_eq!(orb_remaining(2), Some(1));
        assert_eq!(orb_remaining(1), None);
        assert_eq!(orb_remaining(0), None);
    }

    #[test]
    fn the_effect_box_is_three_wide_from_one_below_to_two_above() {
        let (min, max) = effect_box([10, 64, -3]);
        assert_eq!(min, [9.0, 63.0, -4.0]);
        assert_eq!(max, [12.0, 66.0, -1.0]);
    }

    #[test]
    fn a_player_box_overlaps_the_effect_box_but_a_touching_face_does_not() {
        let (min, max) = effect_box([0, 64, 0]);
        let player = |x: f64, z: f64| [[x - 0.3, 64.0, z - 0.3], [x + 0.3, 65.8, z + 0.3]];
        assert!(overlaps(player(0.5, 0.5), min, max));
        assert!(overlaps(player(2.2, 0.5), min, max));
        assert!(!overlaps(player(2.8, 0.5), min, max));
        assert!(!overlaps([[2.0, 64.0, 0.0], [3.0, 65.0, 1.0]], min, max));
        assert!(!overlaps([[0.0, 66.0, 0.0], [1.0, 67.0, 1.0]], min, max));
    }

    #[test]
    fn the_xp_value_sums_the_minimum_cost_of_each_non_curse_at_its_level() {
        let enchantments = vec![
            ("minecraft:sharpness".to_owned(), 5),
            ("minecraft:unbreaking".to_owned(), 3),
        ];
        assert_eq!(
            enchantment_xp_value(&enchantments, curse, min_cost),
            45 + 21
        );
    }

    #[test]
    fn curses_and_unknown_enchantments_add_no_experience() {
        let enchantments = vec![
            ("minecraft:binding_curse".to_owned(), 1),
            ("minecraft:vanishing_curse".to_owned(), 1),
            ("other:missing".to_owned(), 4),
        ];
        assert_eq!(enchantment_xp_value(&enchantments, curse, min_cost), 0);
        assert_eq!(enchantment_xp_value(&[], curse, min_cost), 0);
    }

    #[test]
    fn the_xp_value_keeps_only_non_curses_of_a_mixed_item() {
        let enchantments = vec![
            ("minecraft:mending".to_owned(), 1),
            ("minecraft:binding_curse".to_owned(), 1),
        ];
        assert_eq!(enchantment_xp_value(&enchantments, curse, min_cost), 25);
    }

    #[test]
    fn enchantment_levels_read_from_the_component_map() {
        let held = patch(vec![(
            COMPONENT_ENCHANTMENTS,
            levels(&[("minecraft:sharpness", 5)]),
        )]);
        assert_eq!(
            read_enchantments(&held, COMPONENT_ENCHANTMENTS),
            vec![("minecraft:sharpness".to_owned(), 5)]
        );
        assert!(read_enchantments(&held, COMPONENT_STORED).is_empty());
        assert!(read_enchantments(&Compound::new(), COMPONENT_ENCHANTMENTS).is_empty());
    }

    #[test]
    fn a_non_positive_or_non_numeric_level_is_ignored() {
        let mut map = compound_owned(&[("minecraft:sharpness", 0), ("minecraft:mending", -2)]);
        map.insert(key("minecraft:unbreaking"), Tag::String("3".into()));
        map.insert(key("minecraft:fortune"), Tag::Short(2));
        let held = patch(vec![(COMPONENT_ENCHANTMENTS, Tag::Compound(map))]);
        assert_eq!(
            read_enchantments(&held, COMPONENT_ENCHANTMENTS),
            vec![("minecraft:fortune".to_owned(), 2)]
        );
    }

    #[test]
    fn the_repair_cost_doubles_and_adds_one() {
        assert_eq!(increased_repair_cost(0), 1);
        assert_eq!(increased_repair_cost(1), 3);
        assert_eq!(increased_repair_cost(3), 7);
        assert_eq!(increased_repair_cost(i32::MAX), i32::MAX);
    }

    #[test]
    fn a_book_with_no_curse_becomes_a_plain_book() {
        let held = patch(vec![(
            COMPONENT_STORED,
            levels(&[("minecraft:sharpness", 5)]),
        )]);
        assert_eq!(disenchant(&held, true, curse), Disenchanted::PlainBook);
    }

    #[test]
    fn a_book_keeps_its_curses_as_stored_enchantments() {
        let held = patch(vec![(
            COMPONENT_STORED,
            levels(&[("minecraft:sharpness", 5), ("minecraft:binding_curse", 1)]),
        )]);
        let Disenchanted::Patched(out) = disenchant(&held, true, curse) else {
            panic!("a book with a curse stays a book");
        };
        assert_eq!(
            read_enchantments(&out, COMPONENT_STORED),
            vec![("minecraft:binding_curse".to_owned(), 1)]
        );
        assert!(out.get(&key(COMPONENT_ENCHANTMENTS)).is_none());
        assert_eq!(out.get(&key(COMPONENT_REPAIR_COST)), Some(&Tag::Int(1)));
    }

    #[test]
    fn an_item_keeps_its_curses_as_enchantments() {
        let held = patch(vec![
            (
                COMPONENT_ENCHANTMENTS,
                levels(&[
                    ("minecraft:mending", 1),
                    ("minecraft:binding_curse", 1),
                    ("minecraft:vanishing_curse", 1),
                ]),
            ),
            (COMPONENT_REPAIR_COST, Tag::Int(31)),
        ]);
        let Disenchanted::Patched(out) = disenchant(&held, false, curse) else {
            panic!("an item is never replaced");
        };
        let mut kept = read_enchantments(&out, COMPONENT_ENCHANTMENTS);
        kept.sort();
        assert_eq!(
            kept,
            vec![
                ("minecraft:binding_curse".to_owned(), 1),
                ("minecraft:vanishing_curse".to_owned(), 1)
            ]
        );
        assert_eq!(out.get(&key(COMPONENT_REPAIR_COST)), Some(&Tag::Int(3)));
    }

    #[test]
    fn an_item_with_no_curse_loses_the_enchantments_and_the_repair_cost() {
        let held = patch(vec![
            (
                COMPONENT_ENCHANTMENTS,
                levels(&[("minecraft:sharpness", 3)]),
            ),
            (COMPONENT_REPAIR_COST, Tag::Int(15)),
            (COMPONENT_CUSTOM_NAME, Tag::String("Edge".into())),
        ]);
        let Disenchanted::Patched(out) = disenchant(&held, false, curse) else {
            panic!("an item is never replaced");
        };
        assert!(out.get(&key(COMPONENT_ENCHANTMENTS)).is_none());
        assert!(out.get(&key(COMPONENT_REPAIR_COST)).is_none());
        assert_eq!(
            out.get(&key(COMPONENT_CUSTOM_NAME)),
            Some(&Tag::String("Edge".into()))
        );
    }

    #[test]
    fn disenchanting_drops_stored_enchantments_an_item_should_not_hold() {
        let held = patch(vec![
            (
                COMPONENT_ENCHANTMENTS,
                levels(&[("minecraft:sharpness", 3)]),
            ),
            (COMPONENT_STORED, levels(&[("minecraft:mending", 1)])),
        ]);
        let Disenchanted::Patched(out) = disenchant(&held, false, curse) else {
            panic!("an item is never replaced");
        };
        assert!(out.get(&key(COMPONENT_STORED)).is_none());
        assert!(out.get(&key(COMPONENT_ENCHANTMENTS)).is_none());
    }

    #[test]
    fn three_curses_cost_seven_to_repair() {
        let held = patch(vec![(
            COMPONENT_ENCHANTMENTS,
            levels(&[
                ("minecraft:binding_curse", 1),
                ("minecraft:vanishing_curse", 1),
                ("minecraft:sharpness", 1),
                ("other:cursed", 1),
            ]),
        )]);
        let Disenchanted::Patched(out) =
            disenchant(&held, false, |id| curse(id) || id == "other:cursed")
        else {
            panic!("an item is never replaced");
        };
        assert_eq!(out.get(&key(COMPONENT_REPAIR_COST)), Some(&Tag::Int(7)));
    }

    #[test]
    fn a_disenchanted_item_has_no_experience_left() {
        let held = patch(vec![(
            COMPONENT_ENCHANTMENTS,
            levels(&[("minecraft:sharpness", 5), ("minecraft:binding_curse", 1)]),
        )]);
        let Disenchanted::Patched(out) = disenchant(&held, false, curse) else {
            panic!("an item is never replaced");
        };
        let left = read_enchantments(&out, COMPONENT_ENCHANTMENTS);
        assert_eq!(enchantment_xp_value(&left, curse, min_cost), 0);
    }

    #[test]
    fn the_flower_round_trips_with_its_binding() {
        for flower in [
            saved(Some([-30_000_000, -64, 29_999_999]), 41),
            saved(None, 0),
        ] {
            assert_eq!(read(&compound(fields(&flower))), flower);
        }
        let nbt = compound(fields(&saved(Some([1, 2, 3]), 5)));
        let Some(Tag::Compound(pos)) = nbt.get(&key(KEY_BINDING)) else {
            panic!("binding is not {{X, Y, Z}}");
        };
        assert_eq!(pos.get(&key("Y")), Some(&Tag::Int(2)));
    }

    #[test]
    fn the_saved_mana_clamps_to_six_thousand() {
        let nbt = compound(vec![(KEY_MANA, Tag::Int(9_999))]);
        assert_eq!(read(&nbt).flower.mana, MAX_MANA);
        let nbt = compound(vec![(KEY_MANA, Tag::Int(-5))]);
        assert_eq!(read(&nbt).flower.mana, 0);
    }

    #[test]
    fn it_saves_no_key_beyond_the_generating_base() {
        let nbt = compound(fields(&saved(Some([1, 2, 3]), 5)));
        let mut names: Vec<String> = nbt.keys().map(|k| k.to_string_lossy()).collect();
        names.sort();
        assert_eq!(names, vec!["binding", "mana", "ticksExisted"]);
    }

    #[test]
    fn ticks_existed_keeps_javas_int_bits() {
        let nbt = compound(fields(&saved(None, u32::MAX)));
        assert_eq!(nbt.get(&key(KEY_TICKS_EXISTED)), Some(&Tag::Int(-1)));
        assert_eq!(read(&nbt).flower.ticks_existed, u32::MAX);
    }

    #[test]
    fn the_update_tag_clears_a_binding_on_the_client() {
        let fields = saved(None, 3).flower.update_fields();
        assert!(fields.contains(&(KEY_BINDING, Tag::Compound(Compound::new()))));
    }

    #[test]
    fn receiving_mana_clamps_and_reports_the_change() {
        let mut flower = saved(None, 0);
        assert_eq!(flower.receive(100), 100);
        assert_eq!(flower.current_mana(), 421);
        assert_eq!(flower.receive(10_000), MAX_MANA - 421);
        assert!(flower.is_full());
        assert_eq!(flower.receive(-10_000), -MAX_MANA);
        assert_eq!(flower.capacity(), MAX_MANA);
        assert!(!flower.can_receive_from_bursts());
    }

    #[test]
    fn the_readout_follows_the_s5_flower_format() {
        assert_eq!(
            saved(Some([3, 64, -3]), 0).readout([1, 64, -3], 99),
            "Rosa Arcana at [1, 64, -3]: 321/6000 mana, binding [3, 64, -3], t=99"
        );
        assert_eq!(
            saved(None, 0).readout([0, 64, 0], 7),
            "Rosa Arcana at [0, 64, 0]: 321/6000 mana, binding none, t=7"
        );
    }

    #[test]
    fn disenchanting_keeps_every_other_component() {
        let held = patch(vec![
            (
                COMPONENT_ENCHANTMENTS,
                levels(&[("minecraft:sharpness", 3)]),
            ),
            ("minecraft:unbreakable", Tag::Compound(Compound::new())),
            (COMPONENT_CUSTOM_NAME, Tag::String("Edge".into())),
        ]);
        let Disenchanted::Patched(out) = disenchant(&held, false, curse) else {
            panic!("an item is never replaced");
        };
        assert!(out.contains_key(&key("minecraft:unbreakable")));
        assert!(out.contains_key(&key(COMPONENT_CUSTOM_NAME)));
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn a_book_reads_stored_enchantments_and_an_item_reads_enchantments() {
        let held = patch(vec![
            (
                COMPONENT_ENCHANTMENTS,
                levels(&[("minecraft:binding_curse", 1)]),
            ),
            (COMPONENT_STORED, levels(&[("minecraft:mending", 1)])),
        ]);
        assert_eq!(disenchant(&held, true, curse), Disenchanted::PlainBook);
        let Disenchanted::Patched(out) = disenchant(&held, false, curse) else {
            panic!("an item is never replaced");
        };
        assert_eq!(
            read_enchantments(&out, COMPONENT_ENCHANTMENTS),
            vec![("minecraft:binding_curse".to_owned(), 1)]
        );
    }

    #[test]
    fn the_effect_box_follows_negative_coordinates() {
        let (min, max) = effect_box([-1, -64, -1]);
        assert_eq!(min, [-2.0, -65.0, -2.0]);
        assert_eq!(max, [1.0, -62.0, 1.0]);
    }

    #[test]
    fn mana_per_point_scales_through_orb_and_player() {
        for points in [1, 2, 7, 17, 37, 73, 149, 307, 617, 1237, 2477] {
            assert_eq!(orb_mana(points), points * 50);
        }
    }
}
