//! Rod of the Bifrost and bifrost blocks (docs/slices/s8.md §7; lane s8-bifrost).
use std::sync::atomic::{AtomicI64, Ordering};

use mod_api::{
    AnimateTickEvent, BeaconColorMultiplierEvent, BlockEntityPart, BlockEntityTickEvent, BlockPart,
    BlockState, BlockUpdateFlags, ClientHost, ClientTickPostEvent, CloneItemStackEvent,
    CraftingRemainderEvent, Host, HostBlockStates, HostSide, Identifier, InteractionResult,
    ItemPart, ItemStack, LevelRef, LevelTickPostEvent, Registrar, RegistrationContext, ServerHost,
    SoundSource, Tag, UseItemEvent,
};

use crate::content::particles::{SPARKLE, SparkleData, math_random};
use crate::mana::hsv_to_rgb;
use crate::mana_item;
use crate::module::BotaniaModule;
use crate::state::{self, compound, read_int};

/// `BotaniaItems.rainbowRod`.
pub const ROD_ID: &str = "botania:rainbow_rod";
/// `BotaniaBlocks.bifrost`, the temporary block.
pub const BIFROST_ID: &str = "botania:bifrost";
/// `BotaniaBlocks.bifrostPerm`.
pub const PERM_ID: &str = "botania:bifrost_perm";
/// `BotaniaBlockEntities.BIFROST`.
const TYPE: &str = "bifrost";
/// `BotaniaSounds.bifrostRod`.
const SOUND: &str = "botania:bifrost_rod";
/// `GameEvent.ITEM_INTERACT_FINISH`, the rod's event.
const GAME_EVENT: &str = "minecraft:item_interact_finish";

/// `BifrostRodItem.MANA_COST`.
pub const MANA_COST: i32 = 750;
/// The no-proficiency reach in blocks (`BifrostRodItem.use`); O2-A leaves the 160 of proficiency unreachable until Slice 13.
pub const RANGE: i32 = 100;
/// The no-proficiency life of a bridge block in ticks (`BifrostRodItem.use`); the proficient 960 waits with the 160 reach.
pub const TIME: i32 = 600;
/// `ItemCooldowns.addCooldown(this, …)` outside creative.
pub const COOLDOWN_TICKS: i32 = 600;
/// The same in creative.
pub const CREATIVE_COOLDOWN_TICKS: i32 = 10;
/// `BifrostRodItem.use` starts a bridge a block under the player's feet.
const START_BELOW: f64 = 1.0;
/// The path's first steps may pass through solids: `count >= 4` is when an obstruction ends it.
const OBSTRUCTION_FROM: i32 = 4;

/// `BifrostBlockEntity.TAG_TICKS`.
pub const KEY_TICKS: &str = "ticks";

/// `Level.setBlock(…, 2)`: the client update only.
const UPDATE_CLIENTS: BlockUpdateFlags = BlockUpdateFlags::from_bits_retain(2);

/// The hue wheel's turn in ticks: `getBeaconColorMultiplier` moves 5 degrees a tick around 360.
const HUE_DEGREES_PER_TICK: i64 = 5;
const HUE_DEGREES: i64 = 360;
const BEACON_SATURATION: f32 = 0.4;
const BEACON_VALUE: f32 = 0.9;

/// The latest level game time either side has seen; the beacon hook is given no level to read it from.
static GAME_TIME: AtomicI64 = AtomicI64::new(0);

/// What the bridge walk asks of the level; the live one is [`LiveBridge`].
pub trait BridgeWorld {
    fn is_air(&self, pos: [i32; 3]) -> bool;
    fn is_bifrost(&self, pos: [i32; 3]) -> bool;
    fn outside_build_height(&self, y: i32) -> bool;
    /// Sets bifrost in an air cell, then `ticks` on its entity; answers whether the cell now holds a bifrost entity.
    fn place(&mut self, pos: [i32; 3], ticks: i32) -> bool;
}

/// `BlockPos.MutableBlockPos.set(double, double, double)`.
fn floor3(at: [f64; 3]) -> [i32; 3] {
    at.map(|c| c.floor() as i32)
}

/// `Vec3.normalize`: the zero vector when too short to scale.
fn normalize(v: [f64; 3]) -> [f64; 3] {
    let length = v.iter().map(|c| c * c).sum::<f64>().sqrt();
    if length < 1.0e-5 {
        [0.0; 3]
    } else {
        v.map(|c| c / length)
    }
}

/// `BifrostRodItem.placeBridgeSegment`'s 3 by 3 flat cells, x outermost.
#[must_use]
pub fn segment_cells(center: [i32; 3]) -> [[i32; 3]; 9] {
    std::array::from_fn(|i| {
        let (dx, dz) = (i as i32 / 3 - 1, i as i32 % 3 - 1);
        [center[0] + dx, center[1], center[2] + dz]
    })
}

/// `placeBridgeSegment`: every air or bifrost cell of the flat 3 by 3 gets `ticks`; answers whether any did.
fn place_segment(world: &mut impl BridgeWorld, center: [i32; 3], ticks: i32) -> bool {
    let mut placed = false;
    for cell in segment_cells(center) {
        if (world.is_air(cell) || world.is_bifrost(cell)) && world.place(cell, ticks) {
            placed = true;
        }
    }
    placed
}

/// `BifrostRodItem.use`'s walk from `origin` (the player's feet) along `look`: a 3 by 3 bridge at each new cell for
/// `range` steps, ending at the first obstruction after the fourth step or at the build limit; answers whether any block was placed.
pub fn build_bridge(
    world: &mut impl BridgeWorld,
    origin: [f64; 3],
    look: [f64; 3],
    range: i32,
    ticks: i32,
) -> bool {
    let step = normalize(look);
    let mut at = [origin[0], origin[1] - START_BELOW, origin[2]];
    // `new MutableBlockPos(int, int, int)` truncates here, where `set` floors from the second step on.
    let mut pos = at.map(|c| c as i32);
    let mut last = [0.0, -1.0, 0.0];
    let mut placed = false;
    for count in 0..range {
        if pos != floor3(last) {
            if !world.is_air(pos) && !world.is_bifrost(pos) && count >= OBSTRUCTION_FROM {
                break;
            }
            if world.outside_build_height(pos[1]) {
                break;
            }
            placed |= place_segment(world, pos, ticks);
        }
        last = at;
        at = std::array::from_fn(|i| at[i] + step[i]);
        pos = floor3(at);
    }
    placed
}

/// `ItemCooldowns.addCooldown`'s ticks after a bridge.
#[must_use]
pub const fn cooldown_ticks(creative: bool) -> i32 {
    if creative {
        CREATIVE_COOLDOWN_TICKS
    } else {
        COOLDOWN_TICKS
    }
}

/// What `BifrostBlockEntity.serverTick` does with `ticks` left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decay {
    /// `level.removeBlock(pos, false)`.
    Remove,
    /// The next `ticks`.
    Left(i32),
}

#[must_use]
pub const fn decay(ticks: i32) -> Decay {
    if ticks <= 0 {
        Decay::Remove
    } else {
        Decay::Left(ticks - 1)
    }
}

/// The saved `ticks`; a fresh entity has none and reads 0.
#[must_use]
pub fn read_ticks(nbt: &mod_api::Compound) -> i32 {
    read_int(nbt, KEY_TICKS)
}

/// The saved fields, in key order.
#[must_use]
pub fn fields(ticks: i32) -> Vec<(&'static str, Tag)> {
    vec![(KEY_TICKS, Tag::Int(ticks))]
}

/// The hue of `getBeaconColorMultiplier` at `game_time`, a turn per 72 ticks.
#[must_use]
pub fn beacon_hue(game_time: i64) -> f32 {
    (game_time * HUE_DEGREES_PER_TICK % HUE_DEGREES) as f32 / HUE_DEGREES as f32
}

/// `getBeaconColorMultiplier` as `0xRRGGBB`.
#[must_use]
pub fn beacon_colour(game_time: i64) -> u32 {
    hsv_to_rgb(beacon_hue(game_time), BEACON_SATURATION, BEACON_VALUE)
}

/// `PermanentBifrostBlock.animateTick`'s sparkle at `pos`, with `Math.random()` as `random`.
#[must_use]
pub fn sparkle(pos: [i32; 3], mut random: impl FnMut() -> f64) -> ([f64; 3], SparkleData) {
    let data = SparkleData {
        size: 0.45_f32 + 0.2_f32 * random() as f32,
        r: random() as f32,
        g: random() as f32,
        b: random() as f32,
        m: 6,
    };
    (pos.map(f64::from).map(|c| c + random()), data)
}

/// A bridge over a live level.
struct LiveBridge<'a> {
    host: &'a mut dyn ServerHost,
    level: LevelRef,
    bifrost: BlockState,
    min_y: i32,
    height: i32,
}

impl BridgeWorld for LiveBridge<'_> {
    fn is_air(&self, pos: [i32; 3]) -> bool {
        self.level
            .block_state(&*self.host, pos)
            .is_some_and(|found| self.host.block_states().is_air(found) == Some(true))
    }

    fn is_bifrost(&self, pos: [i32; 3]) -> bool {
        self.level.block_state(&*self.host, pos) == Some(self.bifrost)
    }

    fn outside_build_height(&self, y: i32) -> bool {
        y < self.min_y || y >= self.min_y + self.height
    }

    fn place(&mut self, pos: [i32; 3], ticks: i32) -> bool {
        if self.is_air(pos)
            && self
                .level
                .set_block(self.host, pos, self.bifrost, UPDATE_CLIENTS)
                .is_err()
        {
            return false;
        }
        let Some(entity) = self.host.block_entity(self.level, pos) else {
            return false;
        };
        let _ = entity.merge_data(self.host, compound(fields(ticks)));
        true
    }
}

/// The rod's use on the server (`BifrostRodItem.use`).
fn use_rod(host: &mut dyn ServerHost, event: &UseItemEvent<'_>) {
    let Some(player) = host.player(event.player) else {
        return;
    };
    let Some(level) = player.level(&*host) else {
        return;
    };
    if !mana_item::request_mana_exact_for_tool(host, event.stack, None, player, MANA_COST, false) {
        return;
    }
    let Some(body) = player.body(&*host) else {
        return;
    };
    let entity = body.entity();
    let (Some(origin), Some(look)) = (entity.position(&*host), entity.view_vector(&*host)) else {
        return;
    };
    let (Some(bifrost), Some((min_y, height))) =
        (host.block_state_id(BIFROST_ID), level.height(&*host))
    else {
        return;
    };
    let mut world = LiveBridge {
        host: &mut *host,
        level,
        bifrost,
        min_y,
        height,
    };
    if !build_bridge(&mut world, origin, look, RANGE, TIME) {
        return;
    }
    level.play_sound(host, SOUND, origin, SoundSource::Players, 1.0, 1.0, None);
    entity.game_event(host, GAME_EVENT);
    mana_item::request_mana_exact_for_tool(host, event.stack, None, player, MANA_COST, true);
    let creative = player.is_creative(&*host) == Some(true);
    if let Some(group) = event.stack.item().id(&*host).map(str::to_owned) {
        player.set_item_cooldown(host, &group, cooldown_ticks(creative));
    }
}

/// `BifrostRodItem` and `SelfReturningItem`.
struct RodPart;

#[mod_api::sunrise_part]
impl ItemPart for RodPart {
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        if let HostSide::Server(host) = host {
            use_rod(host, event);
        }
        Some(InteractionResult::Success)
    }

    /// `SelfReturningItem.getCraftingRemainder`: crafting a permanent block keeps the rod.
    fn crafting_remainder(&self, _: &dyn Host, event: &mut CraftingRemainderEvent<'_>) {
        *event.remainder = ItemStack::new(event.stack.item(), 1);
    }
}

/// `PermanentBifrostBlock`'s sparkles and beam colour, shared by both blocks.
struct ShimmerPart;

#[mod_api::sunrise_part]
impl BlockPart for ShimmerPart {
    fn animate_tick(&self, host: &mut dyn ClientHost, event: &mut AnimateTickEvent<'_>) {
        if !event.random.next_boolean() {
            return;
        }
        let Some(sparkle_type) = SPARKLE.get() else {
            return;
        };
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let (at, data) = sparkle(pos, math_random);
        host.add_particle(&sparkle_type.options(data), at, [0.0; 3]);
    }

    fn beacon_color_multiplier(&self, _: &dyn Host, event: &mut BeaconColorMultiplierEvent<'_>) {
        *event.color = Some(beacon_colour(GAME_TIME.load(Ordering::Relaxed)));
    }
}

/// `BifrostBlock.getCloneItemStack`: pick-block gives the rod.
struct TemporaryPart;

#[mod_api::sunrise_part]
impl BlockPart for TemporaryPart {
    fn clone_item_stack(
        &self,
        host: &dyn Host,
        _: &mut CloneItemStackEvent<'_>,
    ) -> Option<ItemStack> {
        Some(ItemStack::of(
            host.item_key(&Identifier::parse(ROD_ID).ok()?)?,
        ))
    }
}

/// `BifrostBlockEntity.serverTick`.
struct BifrostEntity;

#[mod_api::sunrise_part]
impl BlockPart for BifrostEntity {}

#[mod_api::sunrise_part]
impl BlockEntityPart for BifrostEntity {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, ticks)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), read_ticks(view.nbt())))
        else {
            return;
        };
        match decay(ticks) {
            Decay::Remove => {
                level.remove_block(event.subject.host(), pos, false);
            }
            Decay::Left(left) => state::write_back(event, fields(left)),
        }
    }
}

pub struct BifrostModule;

impl BotaniaModule for BifrostModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let rod = r.item_key(ROD_ID);
        r.item_part(rod, RodPart);
        let temporary = r.block_key(BIFROST_ID);
        r.block_part(temporary, ShimmerPart);
        r.block_part(temporary, TemporaryPart);
        let permanent = r.block_key(PERM_ID);
        r.block_part(permanent, ShimmerPart);
        let ty = r.block_entity_type(TYPE).blocks(&[BIFROST_ID]).build();
        let _ = r.block_entity_part(&ty, BifrostEntity);
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        let time = host
            .local_player()
            .and_then(|player| player.level(&*host))
            .and_then(|level| level.game_time(&*host));
        if let Some(time) = time {
            GAME_TIME.store(time, Ordering::Relaxed);
        }
    }

    fn level_tick_post(&self, host: &mut dyn ServerHost, event: &mut LevelTickPostEvent) {
        if let Some(time) = event.level.game_time(&*host) {
            GAME_TIME.store(time, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Cell {
        Solid,
        Bifrost(i32),
    }

    /// A level of air with the cells in `cells`, bounded to `0..256` in y.
    #[derive(Default)]
    struct Grid {
        cells: HashMap<[i32; 3], Cell>,
        unplaceable: HashSet<[i32; 3]>,
    }

    impl Grid {
        fn solid(&mut self, pos: [i32; 3]) {
            self.cells.insert(pos, Cell::Solid);
        }

        fn bifrost(&self) -> Vec<[i32; 3]> {
            let mut found: Vec<_> = self
                .cells
                .iter()
                .filter(|(_, cell)| matches!(cell, Cell::Bifrost(_)))
                .map(|(pos, _)| *pos)
                .collect();
            found.sort_unstable();
            found
        }
    }

    impl BridgeWorld for Grid {
        fn is_air(&self, pos: [i32; 3]) -> bool {
            !self.cells.contains_key(&pos)
        }

        fn is_bifrost(&self, pos: [i32; 3]) -> bool {
            matches!(self.cells.get(&pos), Some(Cell::Bifrost(_)))
        }

        fn outside_build_height(&self, y: i32) -> bool {
            !(0..256).contains(&y)
        }

        fn place(&mut self, pos: [i32; 3], ticks: i32) -> bool {
            if self.unplaceable.contains(&pos) {
                return false;
            }
            self.cells.insert(pos, Cell::Bifrost(ticks));
            true
        }
    }

    fn east(grid: &mut Grid, range: i32) -> bool {
        build_bridge(grid, [0.5, 65.0, 0.5], [1.0, 0.0, 0.0], range, TIME)
    }

    #[test]
    fn the_rod_costs_750_mana_and_reaches_100_blocks_for_600_ticks() {
        assert_eq!((MANA_COST, RANGE, TIME), (750, 100, 600));
        assert_eq!(ROD_ID, "botania:rainbow_rod");
        assert_eq!(BIFROST_ID, "botania:bifrost");
        assert_eq!(PERM_ID, "botania:bifrost_perm");
    }

    #[test]
    fn the_cooldown_is_600_ticks_or_10_in_creative() {
        assert_eq!(cooldown_ticks(false), 600);
        assert_eq!(cooldown_ticks(true), 10);
    }

    #[test]
    fn a_segment_is_the_flat_3_by_3_with_x_outermost() {
        let cells = segment_cells([10, 64, -5]);
        assert_eq!(cells[0], [9, 64, -6]);
        assert_eq!(cells[1], [9, 64, -5]);
        assert_eq!(cells[2], [9, 64, -4]);
        assert_eq!(cells[3], [10, 64, -6]);
        assert_eq!(cells[4], [10, 64, -5]);
        assert_eq!(cells[8], [11, 64, -4]);
        assert!(cells.iter().all(|cell| cell[1] == 64));
        assert_eq!(cells.iter().collect::<HashSet<_>>().len(), 9);
    }

    #[test]
    fn a_bridge_runs_a_block_below_the_feet_one_segment_per_step() {
        let mut grid = Grid::default();
        assert!(east(&mut grid, 3));
        // Centres 0, 1, 2 at y 64 cover x -1..=3, three wide.
        let cells = grid.bifrost();
        assert_eq!(cells.len(), 5 * 3);
        assert!(cells.iter().all(|cell| cell[1] == 64));
        assert_eq!(cells.first(), Some(&[-1, 64, -1]));
        assert_eq!(cells.last(), Some(&[3, 64, 1]));
    }

    #[test]
    fn a_full_range_bridge_is_a_hundred_centres_long() {
        let mut grid = Grid::default();
        assert!(east(&mut grid, RANGE));
        assert_eq!(grid.bifrost().len(), (RANGE as usize + 2) * 3);
        assert_eq!(grid.bifrost().last(), Some(&[100, 64, 1]));
    }

    #[test]
    fn every_placed_block_gets_the_time() {
        let mut grid = Grid::default();
        east(&mut grid, 5);
        assert!(grid.cells.values().all(|cell| *cell == Cell::Bifrost(TIME)));
    }

    #[test]
    fn a_zero_range_places_nothing() {
        let mut grid = Grid::default();
        assert!(!east(&mut grid, 0));
        assert!(grid.cells.is_empty());
    }

    #[test]
    fn an_obstruction_after_the_fourth_step_ends_the_bridge_before_it() {
        let mut grid = Grid::default();
        for z in -3..=3 {
            grid.solid([20, 64, z]);
        }
        assert!(east(&mut grid, RANGE));
        let cells = grid.bifrost();
        assert!(cells.iter().all(|cell| cell[0] < 20));
        // Centres 0..=19 reach x 20 at most: the walk stopped at the wall, not at the range.
        assert!(cells.contains(&[19, 64, 0]));
        assert!(!cells.contains(&[21, 64, 0]));
    }

    #[test]
    fn an_obstruction_in_the_first_four_steps_is_walked_through() {
        let mut grid = Grid::default();
        grid.solid([2, 64, 0]);
        assert!(east(&mut grid, 10));
        let cells = grid.bifrost();
        assert!(cells.contains(&[9, 64, 0]));
        assert!(!cells.contains(&[2, 64, 0]));
        assert_eq!(grid.cells.get(&[2, 64, 0]), Some(&Cell::Solid));
    }

    #[test]
    fn the_obstruction_gate_opens_on_exactly_the_fifth_step() {
        let mut at_four = Grid::default();
        at_four.solid([4, 64, 0]);
        east(&mut at_four, 20);
        assert!(at_four.bifrost().iter().all(|cell| cell[0] <= 4));
        assert_eq!(at_four.bifrost().iter().map(|cell| cell[0]).max(), Some(4));

        let mut at_three = Grid::default();
        at_three.solid([3, 64, 0]);
        east(&mut at_three, 20);
        // Twenty centres, 0..=19, reach x 20.
        assert_eq!(
            at_three.bifrost().iter().map(|cell| cell[0]).max(),
            Some(20)
        );
    }

    #[test]
    fn solid_cells_of_a_segment_are_skipped_not_replaced() {
        let mut grid = Grid::default();
        grid.solid([5, 64, 1]);
        east(&mut grid, 10);
        assert_eq!(grid.cells.get(&[5, 64, 1]), Some(&Cell::Solid));
        assert!(grid.is_bifrost([5, 64, 0]));
    }

    #[test]
    fn existing_bifrost_is_walked_through_and_refreshed() {
        let mut grid = Grid::default();
        for x in -1..=30 {
            for z in -1..=1 {
                grid.cells.insert([x, 64, z], Cell::Bifrost(3));
            }
        }
        assert!(east(&mut grid, 40));
        assert_eq!(grid.cells.get(&[10, 64, 0]), Some(&Cell::Bifrost(TIME)));
        assert!(grid.is_bifrost([39, 64, 0]));
    }

    #[test]
    fn a_bridge_of_only_solid_cells_reports_nothing_placed() {
        let mut grid = Grid::default();
        for x in -1..=12 {
            for z in -1..=1 {
                grid.solid([x, 64, z]);
            }
        }
        assert!(!east(&mut grid, 10));
    }

    #[test]
    fn a_segment_whose_cells_all_refuse_reports_nothing_placed() {
        let mut grid = Grid::default();
        for cell in (-1..=12).flat_map(|x| (-1..=1).map(move |z| [x, 64, z])) {
            grid.unplaceable.insert(cell);
        }
        assert!(!east(&mut grid, 10));
        assert!(grid.cells.is_empty());
    }

    #[test]
    fn a_bridge_ends_at_the_bottom_of_the_world() {
        let mut grid = Grid::default();
        let went = build_bridge(&mut grid, [0.5, 6.0, 0.5], [0.0, -1.0, 0.0], 50, TIME);
        assert!(went);
        let lowest = grid.bifrost().iter().map(|cell| cell[1]).min();
        assert_eq!(lowest, Some(0));
    }

    #[test]
    fn a_bridge_ends_at_the_top_of_the_world() {
        let mut grid = Grid::default();
        build_bridge(&mut grid, [0.5, 250.0, 0.5], [0.0, 1.0, 0.0], 50, TIME);
        assert_eq!(grid.bifrost().iter().map(|cell| cell[1]).max(), Some(255));
    }

    #[test]
    fn starting_outside_the_world_places_nothing() {
        let mut grid = Grid::default();
        assert!(!build_bridge(
            &mut grid,
            [0.5, -5.0, 0.5],
            [1.0, 0.0, 0.0],
            10,
            TIME
        ));
    }

    #[test]
    fn a_diagonal_look_does_not_repeat_a_cell() {
        let mut grid = Grid::default();
        let mut visited = Vec::new();
        struct Spy<'a>(&'a mut Grid, &'a mut Vec<[i32; 3]>);
        impl BridgeWorld for Spy<'_> {
            fn is_air(&self, pos: [i32; 3]) -> bool {
                self.0.is_air(pos)
            }
            fn is_bifrost(&self, pos: [i32; 3]) -> bool {
                self.0.is_bifrost(pos)
            }
            fn outside_build_height(&self, y: i32) -> bool {
                self.0.outside_build_height(y)
            }
            fn place(&mut self, pos: [i32; 3], ticks: i32) -> bool {
                self.1.push(pos);
                self.0.place(pos, ticks)
            }
        }
        let mut spy = Spy(&mut grid, &mut visited);
        build_bridge(&mut spy, [0.5, 65.0, 0.5], [0.3, 0.0, 0.1], 60, TIME);
        // 60 steps of 0.95 blocks along x: the walk takes each centre once, so a centre's nine cells come in order.
        let first = segment_cells([0, 64, 0]);
        assert_eq!(visited[..9], first);
        let centres: Vec<_> = visited.chunks(9).map(|chunk| chunk[4]).collect();
        let unique: HashSet<_> = centres.iter().collect();
        assert!(centres.len() > 40);
        assert!(centres.windows(2).all(|pair| pair[0] != pair[1]));
        assert!(unique.len() >= centres.len() / 2);
    }

    #[test]
    fn the_walk_starts_at_the_truncated_feet_cell_even_below_zero() {
        let mut grid = Grid::default();
        build_bridge(&mut grid, [-0.5, 65.0, -0.5], [1.0, 0.0, 0.0], 1, TIME);
        // `new MutableBlockPos(int, int, int)` truncates -0.5 to 0, so the first centre is (0, 64, 0), not (-1, 64, -1).
        assert_eq!(grid.bifrost().first(), Some(&[-1, 64, -1]));
        assert!(grid.is_bifrost([0, 64, 0]));
        assert_eq!(grid.bifrost().len(), 9);
        assert!(grid.is_bifrost([1, 64, 1]));
    }

    #[test]
    fn later_steps_floor_below_zero() {
        let mut grid = Grid::default();
        build_bridge(&mut grid, [-0.5, 65.0, -0.5], [1.0, 0.0, 0.0], 2, TIME);
        // Second step: x 0.5, z -0.5 floor to (0, 64, -1).
        assert!(grid.is_bifrost([0, 64, -2]));
        assert!(grid.is_bifrost([1, 64, -2]));
    }

    #[test]
    fn a_zero_look_vector_stays_on_the_first_cell() {
        let mut grid = Grid::default();
        build_bridge(&mut grid, [0.5, 65.0, 0.5], [0.0; 3], 30, TIME);
        assert_eq!(grid.bifrost().len(), 9);
    }

    #[test]
    fn a_look_that_is_not_unit_length_is_normalised() {
        let mut long = Grid::default();
        build_bridge(&mut long, [0.5, 65.0, 0.5], [8.0, 0.0, 0.0], 10, TIME);
        let mut unit = Grid::default();
        east(&mut unit, 10);
        assert_eq!(long.bifrost(), unit.bifrost());
    }

    #[test]
    fn the_start_cell_may_already_be_the_dummy_previous_cell() {
        let mut grid = Grid::default();
        // The walk's first comparison is against (0, -1, 0), so a player there skips the first centre.
        build_bridge(&mut grid, [0.5, 0.0, 0.5], [1.0, 0.0, 0.0], 1, TIME);
        assert!(grid.bifrost().is_empty());
    }

    #[test]
    fn a_fresh_bifrost_entity_reads_zero_ticks_and_goes_at_once() {
        let nbt = mod_api::Compound::new();
        assert_eq!(read_ticks(&nbt), 0);
        assert_eq!(decay(read_ticks(&nbt)), Decay::Remove);
    }

    #[test]
    fn the_saved_ticks_round_trip_under_upstreams_key() {
        for ticks in [0, 1, 599, TIME, 960] {
            let saved = compound(fields(ticks));
            assert_eq!(read_ticks(&saved), ticks);
        }
        assert_eq!(fields(7), vec![("ticks", Tag::Int(7))]);
        assert_eq!(KEY_TICKS, "ticks");
    }

    #[test]
    fn a_malformed_ticks_tag_reads_zero() {
        let nbt = compound(vec![(KEY_TICKS, Tag::String("600".into()))]);
        assert_eq!(read_ticks(&nbt), 0);
    }

    #[test]
    fn each_tick_counts_down_and_the_next_one_after_zero_removes() {
        assert_eq!(decay(5), Decay::Left(4));
        assert_eq!(decay(1), Decay::Left(0));
        assert_eq!(decay(0), Decay::Remove);
        assert_eq!(decay(-3), Decay::Remove);
    }

    #[test]
    fn a_bridge_block_lives_the_time_plus_the_removing_tick() {
        let (mut ticks, mut survived) = (TIME, 0);
        while let Decay::Left(left) = decay(ticks) {
            ticks = left;
            survived += 1;
        }
        assert_eq!(survived, TIME);
    }

    #[test]
    fn the_beam_starts_a_pale_pink_and_turns_every_72_ticks() {
        assert_eq!(beacon_colour(0), 0xE5_8989);
        assert_eq!(beacon_colour(72), beacon_colour(0));
        assert_eq!(beacon_colour(72 * 40), beacon_colour(0));
        assert_ne!(beacon_colour(1), beacon_colour(0));
    }

    #[test]
    fn the_hue_moves_five_degrees_a_tick() {
        assert_eq!(beacon_hue(0), 0.0);
        assert_eq!(beacon_hue(36), 0.5);
        assert_eq!(beacon_hue(18), 0.25);
        assert_eq!(beacon_hue(71), 355.0 / 360.0);
        assert_eq!(beacon_hue(72), 0.0);
    }

    #[test]
    fn half_a_turn_is_a_pale_cyan() {
        assert_eq!(beacon_colour(36), 0x89_E5E5);
    }

    #[test]
    fn the_beam_colour_stays_saturated_at_four_tenths_and_bright_at_nine_tenths() {
        for time in 0..72 {
            let colour = beacon_colour(time);
            let channels = [16, 8, 0].map(|shift| ((colour >> shift) & 0xFF) as u8);
            let (max, min) = (
                channels.iter().max().copied().unwrap_or(0),
                channels.iter().min().copied().unwrap_or(0),
            );
            assert_eq!(max, 229, "time {time}: {colour:06X}");
            assert!((136..=138).contains(&min), "time {time}: {colour:06X}");
        }
    }

    /// A `Math.random()` that answers `values` in turn, then the last again.
    fn sequence(values: &[f64]) -> impl FnMut() -> f64 + '_ {
        let mut next = 0;
        move || {
            let value = values[next.min(values.len() - 1)];
            next += 1;
            value
        }
    }

    #[test]
    fn the_sparkle_sizes_from_0_45_to_0_65_with_a_random_colour_and_lifetime_6() {
        let (_, low) = sparkle([0, 0, 0], sequence(&[0.0, 0.25, 0.5, 0.75, 0.0]));
        assert_eq!(low.size, 0.45);
        assert_eq!((low.r, low.g, low.b), (0.25, 0.5, 0.75));
        assert_eq!(low.m, 6);
        let (_, high) = sparkle([0, 0, 0], sequence(&[1.0, 0.0]));
        assert_eq!(high.size, 0.45 + 0.2);
    }

    #[test]
    fn the_sparkle_appears_within_the_block() {
        let (at, _) = sparkle([3, -4, 70], sequence(&[0.5, 0.5, 0.5, 0.5, 0.1, 0.5, 0.9]));
        assert_eq!(at, [3.1, -3.5, 70.9]);
        let (inside, _) = sparkle([0, 0, 0], sequence(&[0.99]));
        assert!(inside.iter().all(|c| (0.0..1.0).contains(c)));
    }

    #[test]
    fn the_sparkle_draws_size_colour_then_position() {
        let (at, data) = sparkle([0, 0, 0], sequence(&[0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7]));
        assert_eq!((data.r, data.g, data.b), (0.2, 0.3, 0.4));
        assert_eq!(at, [0.5, 0.6, 0.7]);
    }

    #[test]
    fn the_walk_normalises_like_vec3() {
        assert_eq!(normalize([0.0; 3]), [0.0; 3]);
        assert_eq!(normalize([0.0, 0.0, 5.0]), [0.0, 0.0, 1.0]);
        assert_eq!(normalize([1.0e-6, 0.0, 0.0]), [0.0; 3]);
        let unit = normalize([1.0, 2.0, 2.0]);
        assert!((unit.iter().map(|c| c * c).sum::<f64>() - 1.0).abs() < 1.0e-12);
    }

    #[test]
    fn floors_follow_mutable_block_pos_set() {
        assert_eq!(floor3([-0.5, 64.9, 2.0]), [-1, 64, 2]);
        assert_eq!(floor3([0.0, -1.0, 0.0]), [0, -1, 0]);
    }
}
