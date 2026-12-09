//! Rannuncarpus (`RannuncarpusBlockEntity`): places dropped block items on ground matching the block under its soil (s9.md §3.13; lane s9-placer).
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockHit, BlockKey,
    BlockPart, BlockState, ClientHost, Compound, DrawContext, Hand, Host, HostBlockStates,
    ItemEntityRef, ItemKey, ItemStack, LevelRef, PlayerAction, PlayerActionSetup, Registrar,
    RegistrationContext, ServerHost, Tag, Text,
};

use super::hopperhock::{self, shared};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::variant::{self, Variant};
use crate::content::flowers::{self, BindTarget, FunctionalFlower, flower_readout};
use crate::content::wand::{BindableBlock, WandableBlock};
use crate::mana::hud;
use crate::module::BotaniaModule;
use crate::state::{self, KEY_MANA, compound, key, read_bool};

pub const FLOWER: &str = "rannuncarpus";
const NAME: &str = "Rannuncarpus";

/// `getMaxMana` and `getColor`.
pub const MAX_MANA: i32 = 20;
const COLOUR: u32 = 0xFF_B27F;
/// `PLACE_INTERVAL_TICKS`.
const PLACE_INTERVAL: u32 = 10;
/// `DelayHelper.FUNCTIONAL_INHERENT_DELAY`.
const INHERENT_DELAY: i32 = 60;
/// The corners of the item box, from the flower.
const PICKUP_MIN: [i32; 3] = [-2, -3, -2];
const PICKUP_MAX: [i32; 3] = [3, 4, 3];

pub const KEY_STATE_SENSITIVE: &str = "stateSensitive";
/// The floating island's saved data, which the flower's packet carries (`SpecialFlowerBlockEntity.writeToPacketNBT`).
const KEY_FLOATING: &str = "floating";

/// The connectionless player that does the placing: upstream's player-less `BlockPlaceContext`.
const PLACER_UUID: u128 = 0x6f3a_1c52_9d0b_4e7e_a5c4_72b1_08d9_3a61;
const PLACER_NAME: &str = "[Rannuncarpus]";
/// The placer's eyes above the cell being filled: in reach of the substrate, its body clear of a fence or door.
const EYE_HEIGHT: f64 = 4.0;

static BLOCKS: VariantBlocks = VariantBlocks::new(FLOWER);

/// The ground, floating and petite blocks of one flower, resolved to keys at registration.
pub(super) struct VariantBlocks {
    flower: &'static str,
    keys: OnceLock<Vec<(BlockKey, &'static str, Variant)>>,
}

impl VariantBlocks {
    pub(super) const fn new(flower: &'static str) -> Self {
        Self {
            flower,
            keys: OnceLock::new(),
        }
    }

    pub(super) fn register(&self, r: &mut dyn Registrar) {
        let keys = variant::ids(self.flower, true)
            .iter()
            .filter_map(|&id| Some((r.block_key(id), id, variant::variant_of(id)?.1)))
            .collect();
        let _ = self.keys.set(keys);
    }

    /// The block id and variant at `pos`, when it is one of this flower's.
    pub(super) fn at(
        &self,
        host: &dyn Host,
        level: LevelRef,
        pos: [i32; 3],
    ) -> Option<(&'static str, Variant)> {
        let block = level.block(host, pos)?;
        self.keys
            .get()?
            .iter()
            .find(|(found, ..)| *found == block)
            .map(|&(_, id, variant)| (id, variant))
    }
}

/// Upstream's two block entity types, each over a ground and a floating block, as `(type path, blocks)`.
pub(super) fn entity_types(flower: &'static str) -> [(&'static str, &'static [&'static str]); 2] {
    let ids = variant::ids(flower, true);
    [&ids[..2], &ids[2..]].map(|blocks| (blocks[0].trim_start_matches("botania:"), blocks))
}

/// The packet compound: `fields`, plus the island data a floating flower holds.
pub(super) fn packet(nbt: &Compound, mut fields: Vec<(&'static str, Tag)>) -> Compound {
    if let Some(island) = nbt.get(&key(KEY_FLOATING)) {
        fields.push((KEY_FLOATING, island.clone()));
    }
    compound(fields)
}

/// A saved Rannuncarpus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SavedRannuncarpus {
    pub flower: FunctionalFlower,
    pub state_sensitive: bool,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedRannuncarpus {
    SavedRannuncarpus {
        flower: FunctionalFlower::read(nbt, MAX_MANA),
        state_sensitive: read_bool(nbt, KEY_STATE_SENSITIVE, false),
    }
}

fn sensitive_field(state_sensitive: bool) -> (&'static str, Tag) {
    (KEY_STATE_SENSITIVE, Tag::Byte(i8::from(state_sensitive)))
}

/// `getPlaceRange` and `getVerticalPlaceRange`, with the petite's.
#[must_use]
pub const fn place_range(variant: Variant, mana: i32) -> (i32, i32) {
    match (variant.is_petite(), mana > 0) {
        (false, true) => (8, 6),
        (false, false) => (6, 6),
        (true, true) => (3, 2),
        (true, false) => (2, 2),
    }
}

/// `getFilterPos`: the block under the soil, or directly under a floating flower's island.
#[must_use]
pub const fn filter_pos([x, y, z]: [i32; 3], variant: Variant) -> [i32; 3] {
    let depth = if variant.is_floating() { 1 } else { 2 };
    [x, y - depth, z]
}

/// Which of upstream's two candidate lists a matching block joins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// Air, or a replaceable block of another item, lies on it.
    Empty,
    /// A part-filled block of the same item lies on it (a candle, a slab, a snow layer).
    Additive,
}

/// `getCandidatePosition`'s test of the block above; the engine decides whether an additive click really adds.
#[must_use]
pub const fn fill_of(air: bool, replaceable: bool, same_item: bool, full: bool) -> Option<Fill> {
    if air || (replaceable && !same_item) {
        Some(Fill::Empty)
    } else if same_item && !full {
        Some(Fill::Additive)
    } else {
        None
    }
}

/// A random empty candidate, else a random additive one; `draw(n)` picks below `n`.
pub fn pick<T: Copy>(
    empty: &[T],
    additive: &[T],
    draw: impl FnOnce(usize) -> usize,
) -> Option<(T, Fill)> {
    let (list, fill) = if empty.is_empty() {
        (additive, Fill::Additive)
    } else {
        (empty, Fill::Empty)
    };
    if list.is_empty() {
        return None;
    }
    list.get(draw(list.len())).map(|&at| (at, fill))
}

/// Whether the placer clicks the substrate itself, as upstream always does, rather than the empty cell above it.
#[must_use]
pub const fn clicks_substrate(fill: Fill, replaceable: bool, same_item: bool, full: bool) -> bool {
    matches!(fill, Fill::Additive) || replaceable || (same_item && !full)
}

/// `RannuncarpusPlaceContext`'s facing as a player's yaw and pitch: away from the flower towards `delta`.
#[must_use]
pub fn look([dx, dy, dz]: [i32; 3]) -> [f32; 2] {
    let [dx, dy, dz] = [dx, dy, dz].map(f64::from);
    let yaw = -dx.atan2(dz).to_degrees();
    let pitch = -dy.atan2(dx.hypot(dz)).to_degrees();
    [yaw as f32, pitch as f32]
}

/// A placement costs one mana, only while more than one is held.
#[must_use]
pub const fn placement_cost(mana: i32) -> i32 {
    if mana > 1 { 1 } else { 0 }
}

/// `/botania info`'s line.
#[must_use]
pub fn readout(
    saved: &SavedRannuncarpus,
    variant: Variant,
    pos: [i32; 3],
    redstone: i32,
    time: i64,
) -> String {
    let (range, _) = place_range(variant, saved.flower.mana);
    flower_readout(
        NAME,
        pos,
        saved.flower.mana,
        MAX_MANA,
        saved.flower.binding,
        &format!(
            "range {range}, stateSensitive {}, redstone {redstone}",
            saved.state_sensitive
        ),
        time,
    )
}

fn same_item(host: &dyn Host, state: BlockState, item: ItemKey) -> bool {
    host.block_item(state.block()) == Some(item)
}

fn is_full(host: &dyn Host, state: BlockState) -> bool {
    host.block_states().collision_is_full_block(state) == Some(true)
}

/// `getCandidatePosition`: the substrate blocks in range matching `underlying`, split by what lies on them.
fn candidates(
    host: &dyn Host,
    level: LevelRef,
    centre: [i32; 3],
    (range, range_y): (i32, i32),
    underlying: BlockState,
    state_sensitive: bool,
    item: ItemKey,
) -> [Vec<[i32; 3]>; 2] {
    let [cx, cy, cz] = centre;
    let [mut empty, mut additive] = [Vec::new(), Vec::new()];
    for z in cz - range..=cz + range {
        for y in cy - range_y..=cy + range_y {
            for x in cx - range..=cx + range {
                let Some(state) = level.block_state(host, [x, y, z]) else {
                    continue;
                };
                let matches = if state_sensitive {
                    state == underlying
                } else {
                    state.block() == underlying.block()
                };
                if !matches {
                    continue;
                }
                let Some(above) = level.block_state(host, [x, y + 1, z]) else {
                    continue;
                };
                let states = host.block_states();
                let fill = fill_of(
                    states.is_air(above) == Some(true),
                    states.replaceable(above) == Some(true),
                    same_item(host, above, item),
                    is_full(host, above),
                );
                match fill {
                    Some(Fill::Empty) => empty.push([x, y, z]),
                    Some(Fill::Additive) => additive.push([x, y, z]),
                    None => {}
                }
            }
        }
    }
    [empty, additive]
}

/// What one placement attempt did with the single item it was given.
#[derive(Default)]
struct Attempt {
    /// Where the block went, when the item was used up.
    placed: Option<[i32; 3]>,
    /// Stacks the placer ended up with, which go back into the world.
    returned: Vec<ItemStack>,
}

/// `BlockItem.place` on top of `ground`, run by the engine for a fake player so the item's data reaches the block.
fn place(
    host: &mut dyn ServerHost,
    level: LevelRef,
    flower: [i32; 3],
    ground: [i32; 3],
    fill: Fill,
    one: ItemStack,
) -> Attempt {
    let item = one.item();
    let Some(substrate) = level.block_state(&*host, ground) else {
        return Attempt::default();
    };
    let above = state::add(ground, [0, 1, 0]);
    let on_substrate = clicks_substrate(
        fill,
        host.block_states().replaceable(substrate) == Some(true),
        same_item(&*host, substrate, item),
        is_full(&*host, substrate),
    );
    let [x, y, z] = above.map(f64::from);
    let top = [x + 0.5, y, z + 0.5];
    let action = PlayerAction::UseOn {
        hand: Hand::Main,
        pos: if on_substrate { ground } else { above },
        hit: BlockHit::new(top, [0, 1, 0], false),
    };
    let [yaw, pitch] = look([0, 1, 2].map(|axis| ground[axis] - flower[axis]));
    let setup = PlayerActionSetup::new(
        Some(one),
        [top[0], top[1] + EYE_HEIGHT, top[2]],
        yaw,
        pitch,
        false,
    );
    let Some(placer) = host.fake_player(level, PLACER_UUID, PLACER_NAME) else {
        eprintln!("[botania] rannuncarpus at {flower:?} has no placer in its level");
        return Attempt::default();
    };
    let result = match placer.perform_action_scoped(host, action, setup) {
        Ok(result) => result,
        Err(why) => {
            eprintln!("[botania] rannuncarpus could not place at {above:?}: {why:?}");
            return Attempt::default();
        }
    };
    let used = result.held.as_ref().is_none_or(|held| held.item() != item);
    let mut returned = result.other;
    if used {
        returned.extend(result.held);
    }
    let placed = used.then(|| {
        if level.block_state(&*host, ground) == Some(substrate) {
            above
        } else {
            ground
        }
    });
    Attempt { placed, returned }
}

impl SavedRannuncarpus {
    /// One server tick; answers whether to sync.
    fn tick(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        variant: Variant,
    ) -> bool {
        let mut sync = self.flower.tick_base(host, level, pos, true);
        if self.flower.redstone_signal > 0
            || !self.flower.ticks_existed.is_multiple_of(PLACE_INTERVAL)
        {
            return sync;
        }
        let min = state::add(pos, PICKUP_MIN).map(f64::from);
        let max = state::add(pos, PICKUP_MAX).map(f64::from);
        let items = shared::item_entities_in(host, level, min, max);
        if items.is_empty() {
            return sync;
        }
        let under = filter_pos(pos, variant);
        let Some(underlying) = level.block_state(&*host, under) else {
            return sync;
        };
        let filter = hopperhock::filter_for(host, level, under);
        // Only mycelium and podzol islands delay a floating flower, and those islands are Slice 13's.
        let delay = if variant.is_floating() {
            0
        } else {
            shared::modulated_delay(&*host, level, pos)
        };
        for item in items {
            if !shared::can_interact(&*host, item, INHERENT_DELAY + delay) {
                continue;
            }
            if self.offer(host, level, pos, variant, underlying, &filter, item) {
                let cost = placement_cost(self.flower.mana);
                self.flower.add_mana(-cost);
                sync |= cost > 0;
                break;
            }
        }
        sync
    }

    /// The per-item body of the tick loop; answers whether the item was placed.
    #[allow(clippy::too_many_arguments)]
    fn offer(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        variant: Variant,
        underlying: BlockState,
        filter: &[ItemStack],
        item: ItemEntityRef,
    ) -> bool {
        let Some(stack) = shared::item_stack(&*host, item) else {
            return false;
        };
        if !hopperhock::can_accept_item(&stack, filter, 0, ItemStack::is_stackable_with)
            || host.item_block(stack.item()).is_none()
        {
            return false;
        }
        let [empty, additive] = candidates(
            &*host,
            level,
            variant::effective_pos(pos, variant),
            place_range(variant, self.flower.mana),
            underlying,
            self.state_sensitive,
            stack.item(),
        );
        let draw = |bound: usize| {
            let bound = i32::try_from(bound).unwrap_or(i32::MAX);
            level
                .with_random(host, |random| random.next_int_bound(bound))
                .and_then(|drawn| usize::try_from(drawn).ok())
                .unwrap_or(0)
        };
        let Some((ground, fill)) = pick(&empty, &additive, draw) else {
            return false;
        };
        let mut one = stack.clone();
        if one.set_count(1).is_err() {
            return false;
        }
        let attempt = place(host, level, pos, ground, fill, one);
        let [x, y, z] = pos.map(|c| f64::from(c) + 0.5);
        for returned in attempt.returned {
            if let Err(why) = level.spawn_item(host, x, y, z, returned, 10) {
                eprintln!("[botania] rannuncarpus lost a returned stack at {pos:?}: {why:?}");
            }
        }
        let Some(placed) = attempt.placed else {
            return false;
        };
        shared::take_from_item(host, item, 1);
        if let Some(state) = level.block_state(&*host, placed) {
            let _ = level.block_break_effect(host, ground, state);
        }
        true
    }
}

pub struct RannuncarpusModule;

impl BotaniaModule for RannuncarpusModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&RannuncarpusWand)
    }

    fn wandable(&self) -> Option<&'static dyn WandableBlock> {
        Some(&RannuncarpusWand)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&RannuncarpusWand)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let (_, variant) = BLOCKS.at(host, level, pos)?;
        let nbt = host.block_entity(level, pos)?.data(host)?;
        Some(readout(
            &read(&nbt),
            variant,
            pos,
            level.best_neighbor_signal(host, pos).unwrap_or(0),
            level.game_time(host).unwrap_or(0),
        ))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCKS.register(r);
        shared::register_shared(r);
        for (path, blocks) in entity_types(FLOWER) {
            let ty = r.block_entity_type(path).blocks(blocks).build();
            let _ = r.block_entity_part(&ty, RannuncarpusPart);
        }
    }
}

/// The wand side: `WandBindable`, `Wandable` and `RannuncarpusBlockEntity$WandHud`.
struct RannuncarpusWand;

impl BindableBlock for RannuncarpusWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCKS.at(host, level, pos).is_some()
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
        flowers::bind_to(host, level, pos, BindTarget::Pool, target)
    }
}

impl WandableBlock for RannuncarpusWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCKS.at(host, level, pos).is_some()
    }

    /// `onUsedByWand`: no player, or a sneaking one, toggles `stateSensitive`.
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
        let toggled = compound(vec![sensitive_field(!read(&nbt).state_sensitive)]);
        if state::merge_data(host, level, pos, toggled) {
            let _ = entity.sync(host);
        }
        true
    }
}

/// `botaniamisc.rannuncarpus.state_*`.
#[must_use]
pub const fn sensitivity_key(state_sensitive: bool) -> &'static str {
    if state_sensitive {
        "botaniamisc.rannuncarpus.state_sensitive"
    } else {
        "botaniamisc.rannuncarpus.state_insensitive"
    }
}

impl WandHudBlock for RannuncarpusWand {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCKS.at(host, level, pos).is_some()
    }

    /// The flower's HUD, then the matching mode and the block being matched.
    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        let Some((id, variant)) = BLOCKS.at(host, level, pos) else {
            return;
        };
        if data.get(&key(KEY_MANA)).is_none() {
            return;
        }
        let saved = read(data);
        let matched = level
            .block(host, filter_pos(pos, variant))
            .and_then(|block| {
                let item = host.block_item(block)?;
                if item.id(host) == Some("minecraft:air") {
                    return None;
                }
                Some((item, hud::block_name(block.id(host)?)))
            });
        let label = Text::translate(sensitivity_key(saved.state_sensitive), Vec::new());
        let width = hud::width(draw, &label);
        let name_width = matched
            .as_ref()
            .map_or(0, |(_, name)| hud::item_with_name_width(draw, name));
        let pad = (name_width.max(width) + 4) / 2;
        let extra = shared::BoxExtra {
            left: pad,
            right: pad,
            height: if matched.is_some() { 60 } else { 40 },
        };
        shared::draw_hud(host, draw, level, pos, id, COLOUR, &saved.flower, extra);
        let [_, cy] = hud::centre(draw);
        let x = (draw.size()[0] as i32 - width) / 2;
        hud::text(draw, &label, [x, cy + 30], COLOUR);
        if let Some((item, name)) = matched {
            hud::item_with_name_centered(draw, item, &name, cy + 40, COLOUR);
        }
    }
}

struct RannuncarpusPart;

#[mod_api::sunrise_part]
impl BlockPart for RannuncarpusPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for RannuncarpusPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, mut saved)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), read(view.nbt())))
        else {
            return;
        };
        let host = event.subject.host();
        let Some((_, variant)) = BLOCKS.at(&*host, level, pos) else {
            return;
        };
        let sync = saved.tick(host, level, pos, variant);
        let Some((handle, changed)) = event.subject.with_view(|mut view| {
            let mut changed = false;
            for (name, tag) in super::saved(&saved.flower) {
                changed |= view.set_nbt(key(name), tag);
            }
            (view.handle(), changed)
        }) else {
            return;
        };
        if changed {
            let _ = handle.set_changed(event.subject.host());
        }
        if sync {
            let _ = handle.sync(event.subject.host());
        }
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let nbt = event.entity.nbt();
        let saved = read(nbt);
        let mut fields = saved.flower.update_fields();
        fields.push(sensitive_field(saved.state_sensitive));
        Some(packet(nbt, fields))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_flower_ignores_block_states_and_a_toggle_round_trips() {
        let fresh = read(&Compound::new());
        assert!(!fresh.state_sensitive);
        assert_eq!(fresh.flower.max_mana, 20);
        for state_sensitive in [false, true] {
            let nbt = compound(vec![sensitive_field(state_sensitive)]);
            assert_eq!(read(&nbt).state_sensitive, state_sensitive);
        }
    }

    #[test]
    fn mana_widens_the_place_range_and_a_petite_is_smaller() {
        assert_eq!(place_range(Variant::Normal, 0), (6, 6));
        assert_eq!(place_range(Variant::Normal, 1), (8, 6));
        assert_eq!(place_range(Variant::Floating, 20), (8, 6));
        assert_eq!(place_range(Variant::Petite, 0), (2, 2));
        assert_eq!(place_range(Variant::Petite, 1), (3, 2));
        assert_eq!(place_range(Variant::FloatingPetite, 0), (2, 2));
    }

    #[test]
    fn the_matched_block_is_under_the_soil_or_under_the_island() {
        let pos = [4, 70, -9];
        assert_eq!(filter_pos(pos, Variant::Normal), [4, 68, -9]);
        assert_eq!(filter_pos(pos, Variant::Petite), [4, 68, -9]);
        assert_eq!(filter_pos(pos, Variant::Floating), [4, 69, -9]);
        assert_eq!(filter_pos(pos, Variant::FloatingPetite), [4, 69, -9]);
    }

    #[test]
    fn air_and_other_replaceable_blocks_are_empty_candidates() {
        assert_eq!(fill_of(true, true, false, false), Some(Fill::Empty));
        assert_eq!(fill_of(false, true, false, false), Some(Fill::Empty));
    }

    #[test]
    fn a_part_filled_block_of_the_same_item_is_an_additive_candidate() {
        assert_eq!(fill_of(false, false, true, false), Some(Fill::Additive));
        assert_eq!(fill_of(false, true, true, false), Some(Fill::Additive));
        assert_eq!(fill_of(false, false, true, true), None);
        assert_eq!(fill_of(false, false, false, false), None);
        assert_eq!(fill_of(false, false, false, true), None);
    }

    #[test]
    fn empty_candidates_win_over_additive_ones() {
        let last = |bound: usize| bound - 1;
        assert_eq!(pick(&[1, 2], &[3], last), Some((2, Fill::Empty)));
        assert_eq!(pick(&[], &[3, 4], last), Some((4, Fill::Additive)));
        assert_eq!(pick::<i32>(&[], &[], |_| unreachable!()), None);
    }

    #[test]
    fn the_placer_clicks_the_empty_cell_unless_the_substrate_can_take_the_item() {
        assert!(!clicks_substrate(Fill::Empty, false, false, true));
        assert!(!clicks_substrate(Fill::Empty, false, false, false));
        assert!(!clicks_substrate(Fill::Empty, false, true, true));
        assert!(clicks_substrate(Fill::Empty, false, true, false));
        assert!(clicks_substrate(Fill::Empty, true, false, false));
        assert!(clicks_substrate(Fill::Additive, false, false, true));
    }

    #[test]
    fn the_placer_looks_from_the_flower_towards_the_block() {
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        for (delta, yaw) in [([0, -1, 3], 0.0), ([-3, -1, 0], 90.0), ([3, -1, 0], -90.0)] {
            assert!(near(look(delta)[0], yaw), "{delta:?}");
        }
        assert!(near(look([0, -1, -3])[0].abs(), 180.0));
        assert!(near(look([3, 0, 0])[1], 0.0));
        assert!(near(look([3, 3, 0])[1], -45.0));
        assert!(near(look([0, -3, 3])[1], 45.0));
        assert!(near(look([0, -1, 0])[1], 90.0));
    }

    #[test]
    fn the_last_mana_is_never_spent() {
        assert_eq!(placement_cost(0), 0);
        assert_eq!(placement_cost(1), 0);
        assert_eq!(placement_cost(2), 1);
        assert_eq!(placement_cost(20), 1);
    }

    #[test]
    fn the_two_block_entity_types_split_by_size() {
        let [(big, big_blocks), (small, small_blocks)] = entity_types(FLOWER);
        assert_eq!(big, "rannuncarpus");
        assert_eq!(
            big_blocks,
            ["botania:rannuncarpus", "botania:floating_rannuncarpus"]
        );
        assert_eq!(small, "rannuncarpus_chibi");
        assert_eq!(
            small_blocks,
            [
                "botania:rannuncarpus_chibi",
                "botania:floating_rannuncarpus_chibi"
            ]
        );
    }

    #[test]
    fn the_packet_carries_a_floating_island() {
        let island = Tag::Compound(compound(vec![("islandType", Tag::Int(1))]));
        let nbt = compound(vec![(KEY_FLOATING, island.clone())]);
        let sent = packet(&nbt, vec![(KEY_MANA, Tag::Int(3))]);
        assert_eq!(sent.get(&key(KEY_FLOATING)), Some(&island));
        assert_eq!(sent.get(&key(KEY_MANA)), Some(&Tag::Int(3)));
        let ground = packet(&Compound::new(), Vec::new());
        assert_eq!(ground.get(&key(KEY_FLOATING)), None);
    }

    #[test]
    fn the_readout_names_the_range_and_the_matching_mode() {
        let saved = SavedRannuncarpus {
            flower: FunctionalFlower {
                mana: 5,
                max_mana: MAX_MANA,
                ..FunctionalFlower::default()
            },
            state_sensitive: true,
        };
        assert_eq!(
            readout(&saved, Variant::Petite, [1, 64, 2], 0, 40),
            "Rannuncarpus at [1, 64, 2]: 5/20 mana, binding none, range 3, stateSensitive true, redstone 0, t=40"
        );
    }

    #[test]
    fn the_hud_labels_are_the_jar_s_keys() {
        assert_eq!(
            sensitivity_key(true),
            "botaniamisc.rannuncarpus.state_sensitive"
        );
        assert_eq!(
            sensitivity_key(false),
            "botaniamisc.rannuncarpus.state_insensitive"
        );
    }
}
