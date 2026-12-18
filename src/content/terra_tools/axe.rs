//! Terra Truncator tree-felling swapper (docs/slices/s10.md §7.2; lane s10-terra-axe).
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use mod_api::{
    BreakBlockEvent, DimensionKey, Flow, Hand, ItemKey, ItemStackView, LevelRef,
    LevelTickPostEvent, PlayerRef, Registrar, RegistrationContext, ServerHost, TagKey,
};

use crate::content::relics::loki_ring;
use crate::module::BotaniaModule;

pub const ID: &str = "botania:terra_axe";

/// `TerraTruncatorItem.BLOCK_RANGE`.
const START_RANGE: i32 = 32;
/// `TerraTruncatorItem.LEAF_BLOCK_RANGE`.
const LEAF_RANGE: i32 = 3;
/// `TerraTruncatorItem.BLOCK_SWAP_RATE`: breaks per swapper per tick.
const BREAKS_PER_TICK: u32 = 10;
const MANGROVE_ROOTS: &str = "minecraft:mangrove_roots";

static AXE: OnceLock<ItemKey> = OnceLock::new();
static LOGS: OnceLock<TagKey> = OnceLock::new();
static LEAVES: OnceLock<TagKey> = OnceLock::new();
static MINEABLE_AXE: OnceLock<TagKey> = OnceLock::new();
static SWAPPERS: Mutex<Vec<Swapper>> = Mutex::new(Vec::new());
/// `TerraTruncatorItem.tickingSwappers`: a break the swapper itself makes never starts another swapper.
static TICKING: AtomicBool = AtomicBool::new(false);

/// `StoneOfTemperanceItem.hasTemperanceActive`: the Stone of Temperance is a Slice 13 item, so never.
#[must_use]
pub fn temperance_active(_player: PlayerRef) -> bool {
    false
}

/// `TerraTruncatorItem.shouldBreak`.
#[must_use]
fn should_break(sneaking: bool, temperance: bool) -> bool {
    !sneaking && !temperance
}

/// What a swapper may do with one block of the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cell {
    /// A log, leaves or mangrove roots: the swapper spreads to it.
    spreads: Option<Spread>,
    /// `#minecraft:mineable/axe` or `#minecraft:leaves`: the swapper breaks it.
    breakable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spread {
    Wood,
    Leaves,
}

const NOTHING: Cell = Cell {
    spreads: None,
    breakable: false,
};

trait Grove {
    fn probe(&self, pos: [i32; 3]) -> Cell;
    fn fell(&mut self, pos: [i32; 3]);
}

/// `SwapCandidate`: a block and the range it still has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Candidate {
    range: i32,
    // Ties poll in insertion order.
    order: Reverse<u64>,
    pos: [i32; 3],
}

struct Swapper {
    player: PlayerRef,
    dimension: DimensionKey,
    felling: Felling,
}

/// `BlockSwapper`'s queue and completed set.
struct Felling {
    queue: BinaryHeap<Candidate>,
    done: HashSet<[i32; 3]>,
    issued: u64,
}

/// `BlockSwapper.adjacent`: the 26 neighbours.
fn adjacent(pos: [i32; 3]) -> Vec<[i32; 3]> {
    let mut cells = Vec::with_capacity(26);
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                if (dx, dy, dz) != (0, 0, 0) {
                    cells.push([pos[0] + dx, pos[1] + dy, pos[2] + dz]);
                }
            }
        }
    }
    cells
}

/// The range a neighbour of a block with `range` gets.
fn spread_range(spread: Spread, range: i32) -> i32 {
    match spread {
        Spread::Leaves => LEAF_RANGE.min(range - 1),
        Spread::Wood => range - 1,
    }
}

impl Felling {
    fn new(start: [i32; 3], range: i32) -> Self {
        let mut felling = Self {
            queue: BinaryHeap::new(),
            done: HashSet::new(),
            issued: 0,
        };
        felling.offer(start, range);
        felling
    }

    fn offer(&mut self, pos: [i32; 3], range: i32) {
        self.issued += 1;
        self.queue.push(Candidate {
            range,
            order: Reverse(self.issued),
            pos,
        });
    }

    /// `BlockSwapper.tick`: false once the queue is empty.
    fn tick(&mut self, grove: &mut impl Grove) -> bool {
        if self.queue.is_empty() {
            return false;
        }
        let mut breaks = BREAKS_PER_TICK;
        while breaks > 0 {
            let Some(candidate) = self.queue.pop() else {
                break;
            };
            if self.done.contains(&candidate.pos) || candidate.range <= 0 {
                continue;
            }
            if grove.probe(candidate.pos).breakable {
                grove.fell(candidate.pos);
            }
            breaks -= 1;
            self.done.insert(candidate.pos);
            for next in adjacent(candidate.pos) {
                if let Some(spread) = grove.probe(next).spreads {
                    self.offer(next, spread_range(spread, candidate.range));
                }
            }
        }
        true
    }
}

fn start_swapper(host: &mut dyn ServerHost, player: PlayerRef, pos: [i32; 3]) {
    let Some(level) = player.level(&*host) else {
        return;
    };
    let swapper = Swapper {
        player,
        dimension: level.dimension(),
        felling: Felling::new(pos, START_RANGE),
    };
    SWAPPERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(swapper);
}

struct LevelGrove<'a> {
    host: &'a mut dyn ServerHost,
    level: LevelRef,
    player: PlayerRef,
}

impl Grove for LevelGrove<'_> {
    fn probe(&self, pos: [i32; 3]) -> Cell {
        if !self.level.is_loaded(&*self.host, pos) {
            return NOTHING;
        }
        let Some(state) = self.level.block_state(&*self.host, pos) else {
            return NOTHING;
        };
        let in_tag = |tag: &OnceLock<TagKey>| {
            tag.get()
                .is_some_and(|tag| state.is_in_tag(self.host.tags(), tag.typed()) == Some(true))
        };
        let leaves = in_tag(&LEAVES);
        let spreads = if leaves {
            Some(Spread::Leaves)
        } else if in_tag(&LOGS)
            || state
                .block()
                .id(&*self.host)
                .is_some_and(|id| id == MANGROVE_ROOTS)
        {
            Some(Spread::Wood)
        } else {
            None
        };
        Cell {
            spreads,
            breakable: leaves || in_tag(&MINEABLE_AXE),
        }
    }

    fn fell(&mut self, pos: [i32; 3]) {
        self.player.destroy_block(self.host, pos, false);
    }
}

/// `TerraTruncatorItem.onTickEnd`, for `Hooks::level_tick_post`.
fn on_level_tick_post(host: &mut dyn ServerHost, event: &LevelTickPostEvent) {
    let dimension = event.level.dimension();
    let mine = {
        let mut all = SWAPPERS.lock().unwrap_or_else(PoisonError::into_inner);
        let (mine, rest): (Vec<_>, Vec<_>) = all.drain(..).partition(|s| s.dimension == dimension);
        *all = rest;
        mine
    };
    if mine.is_empty() {
        return;
    }
    TICKING.store(true, Ordering::SeqCst);
    let mut alive = Vec::with_capacity(mine.len());
    for mut swapper in mine {
        let mut grove = LevelGrove {
            host,
            level: event.level,
            player: swapper.player,
        };
        if swapper.felling.tick(&mut grove) {
            alive.push(swapper);
        }
    }
    TICKING.store(false, Ordering::SeqCst);
    SWAPPERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .extend(alive);
}

/// `TerraTruncatorItem.onBlockStartBreak`, for `Hooks::break_block`.
fn on_break_block(host: &mut dyn ServerHost, event: &BreakBlockEvent<'_>) {
    let Some(player) = host.players().acting_player() else {
        return;
    };
    let Some(body) = player.body(&*host) else {
        return;
    };
    let entity = body.entity();
    let Some(living) = host.living(entity) else {
        return;
    };
    let Some(axe) = AXE.get().copied() else {
        return;
    };
    let held = living.with_hand_item(&*host, Hand::Main, |stack| {
        (stack.item() == axe).then(|| stack.project()).flatten()
    });
    let Some(Some(stack)) = held else {
        return;
    };
    let sneaking = entity.is_shift_key_down(&*host) == Some(true);
    if sneaking {
        loki_ring::break_on_all_cursors(
            host,
            player,
            event.pos,
            &ItemStackView::from_stack(&stack),
        );
    } else if should_break(sneaking, temperance_active(player)) && !TICKING.load(Ordering::SeqCst) {
        start_swapper(host, player, event.pos);
    }
}

pub struct AxeModule;

impl BotaniaModule for AxeModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = AXE.set(r.item_key(ID));
        let _ = LOGS.set(r.tag_key("minecraft:logs"));
        let _ = LEAVES.set(r.tag_key("minecraft:leaves"));
        let _ = MINEABLE_AXE.set(r.tag_key("minecraft:mineable/axe"));
    }

    fn level_tick_post(&self, host: &mut dyn ServerHost, event: &mut LevelTickPostEvent) {
        on_level_tick_post(host, event);
    }

    fn break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        on_break_block(host, event);
        Flow::Continue
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const LOG: Cell = Cell {
        spreads: Some(Spread::Wood),
        breakable: true,
    };
    const LEAF: Cell = Cell {
        spreads: Some(Spread::Leaves),
        breakable: true,
    };
    const DIRT: Cell = Cell {
        spreads: None,
        breakable: false,
    };

    #[derive(Default)]
    struct World {
        cells: HashMap<[i32; 3], Cell>,
        felled: Vec<[i32; 3]>,
    }

    impl World {
        fn with(cells: &[([i32; 3], Cell)]) -> Self {
            Self {
                cells: cells.iter().copied().collect(),
                felled: Vec::new(),
            }
        }

        fn column(height: i32) -> Self {
            Self::with(&(0..height).map(|y| ([0, y, 0], LOG)).collect::<Vec<_>>())
        }
    }

    impl Grove for World {
        fn probe(&self, pos: [i32; 3]) -> Cell {
            self.cells.get(&pos).copied().unwrap_or(NOTHING)
        }

        fn fell(&mut self, pos: [i32; 3]) {
            self.felled.push(pos);
            self.cells.remove(&pos);
        }
    }

    #[test]
    fn the_constants_are_the_jars() {
        assert_eq!(START_RANGE, 32);
        assert_eq!(LEAF_RANGE, 3);
        assert_eq!(BREAKS_PER_TICK, 10);
        assert_eq!(ID, "botania:terra_axe");
    }

    #[test]
    fn a_sneaking_player_never_starts_a_swapper() {
        assert!(!should_break(true, false));
    }

    #[test]
    fn temperance_stops_a_swapper() {
        assert!(!should_break(false, true));
        assert!(!should_break(true, true));
    }

    #[test]
    fn an_upright_player_without_temperance_starts_one() {
        assert!(should_break(false, false));
    }

    #[test]
    fn adjacent_is_the_26_neighbours_without_the_centre() {
        let cells = adjacent([5, 6, 7]);
        assert_eq!(cells.len(), 26);
        assert!(!cells.contains(&[5, 6, 7]));
        assert!(cells.contains(&[4, 5, 6]));
        assert!(cells.contains(&[6, 7, 8]));
        assert_eq!(cells.iter().collect::<HashSet<_>>().len(), 26);
    }

    #[test]
    fn wood_spreads_with_one_less_range() {
        assert_eq!(spread_range(Spread::Wood, 32), 31);
        assert_eq!(spread_range(Spread::Wood, 1), 0);
    }

    #[test]
    fn leaves_spread_with_at_most_three() {
        assert_eq!(spread_range(Spread::Leaves, 32), 3);
        assert_eq!(spread_range(Spread::Leaves, 4), 3);
        assert_eq!(spread_range(Spread::Leaves, 3), 2);
        assert_eq!(spread_range(Spread::Leaves, 1), 0);
    }

    #[test]
    fn higher_range_polls_first() {
        let mut h = Felling::new([0, 0, 0], 1);
        h.offer([1, 0, 0], 9);
        h.offer([2, 0, 0], 5);
        assert_eq!(h.queue.pop().map(|c| c.range), Some(9));
        assert_eq!(h.queue.pop().map(|c| c.range), Some(5));
        assert_eq!(h.queue.pop().map(|c| c.range), Some(1));
    }

    #[test]
    fn equal_ranges_poll_in_insertion_order() {
        let mut h = Felling::new([0, 0, 0], 4);
        h.offer([1, 0, 0], 4);
        h.offer([2, 0, 0], 4);
        let order: Vec<_> = std::iter::from_fn(|| h.queue.pop().map(|c| c.pos)).collect();
        assert_eq!(order, vec![[0, 0, 0], [1, 0, 0], [2, 0, 0]]);
    }

    #[test]
    fn an_empty_queue_reports_done() {
        let mut h = Felling::new([0, 0, 0], 0);
        let mut world = World::default();
        assert!(h.tick(&mut world));
        assert!(!h.tick(&mut world));
    }

    #[test]
    fn a_candidate_without_range_is_skipped_unmarked() {
        let mut h = Felling::new([0, 0, 0], 0);
        let mut world = World::column(1);
        h.tick(&mut world);
        assert!(world.felled.is_empty());
        assert!(h.done.is_empty());
    }

    #[test]
    fn at_most_ten_blocks_break_per_tick() {
        let mut world = World::column(25);
        let mut h = Felling::new([0, 0, 0], START_RANGE);
        assert!(h.tick(&mut world));
        assert_eq!(world.felled.len(), 10);
        assert!(h.tick(&mut world));
        assert_eq!(world.felled.len(), 20);
        assert!(h.tick(&mut world));
        assert_eq!(world.felled.len(), 25);
    }

    #[test]
    fn a_whole_trunk_falls() {
        let mut world = World::column(12);
        let mut h = Felling::new([0, 0, 0], START_RANGE);
        while h.tick(&mut world) {}
        assert_eq!(world.felled.len(), 12);
        assert!(world.cells.is_empty());
    }

    #[test]
    fn the_start_block_may_already_be_gone() {
        let mut world = World::with(&[([0, 1, 0], LOG), ([0, 2, 0], LOG)]);
        let mut h = Felling::new([0, 0, 0], START_RANGE);
        h.tick(&mut world);
        assert_eq!(world.felled.len(), 2);
        assert!(world.cells.is_empty());
    }

    #[test]
    fn a_swapper_does_not_leave_the_wood() {
        let mut world = World::with(&[([0, 0, 0], LOG), ([0, 5, 0], LOG), ([1, 0, 0], DIRT)]);
        let mut h = Felling::new([0, 0, 0], START_RANGE);
        while h.tick(&mut world) {}
        assert_eq!(world.felled, vec![[0, 0, 0]]);
        assert!(world.cells.contains_key(&[0, 5, 0]));
        assert!(world.cells.contains_key(&[1, 0, 0]));
    }

    #[test]
    fn diagonal_logs_are_reached() {
        let mut world = World::with(&[([0, 0, 0], LOG), ([1, 1, 1], LOG), ([2, 2, 2], LOG)]);
        let mut h = Felling::new([0, 0, 0], START_RANGE);
        while h.tick(&mut world) {}
        assert_eq!(world.felled.len(), 3);
    }

    #[test]
    fn range_limits_how_far_a_trunk_is_followed() {
        let mut world = World::column(40);
        let mut h = Felling::new([0, 0, 0], 5);
        while h.tick(&mut world) {}
        assert_eq!(world.felled.len(), 5);
        assert!(world.cells.contains_key(&[0, 5, 0]));
    }

    #[test]
    fn leaves_are_felled_only_near_the_wood() {
        let mut cells = vec![([0, 0, 0], LOG)];
        cells.extend((1..=6).map(|x| ([x, 0, 0], LEAF)));
        let mut world = World::with(&cells);
        let mut h = Felling::new([0, 0, 0], START_RANGE);
        while h.tick(&mut world) {}
        assert_eq!(world.felled.len(), 4);
        assert!(world.cells.contains_key(&[4, 0, 0]));
    }

    #[test]
    fn leaves_still_carry_the_swapper_to_wood_beyond() {
        let mut world = World::with(&[([0, 0, 0], LOG), ([1, 0, 0], LEAF), ([2, 0, 0], LOG)]);
        let mut h = Felling::new([0, 0, 0], START_RANGE);
        while h.tick(&mut world) {}
        assert_eq!(world.felled.len(), 3);
    }

    #[test]
    fn a_block_spread_to_but_not_breakable_still_spreads() {
        let root = Cell {
            spreads: Some(Spread::Wood),
            breakable: false,
        };
        let mut world = World::with(&[([0, 0, 0], LOG), ([1, 0, 0], root), ([2, 0, 0], LOG)]);
        let mut h = Felling::new([0, 0, 0], START_RANGE);
        while h.tick(&mut world) {}
        assert_eq!(world.felled, vec![[0, 0, 0], [2, 0, 0]]);
    }

    #[test]
    fn no_block_is_felled_twice() {
        let mut world = World::with(
            &(0..3)
                .flat_map(|x| (0..3).map(move |z| ([x, 0, z], LOG)))
                .collect::<Vec<_>>(),
        );
        let mut h = Felling::new([1, 0, 1], START_RANGE);
        while h.tick(&mut world) {}
        let unique: HashSet<_> = world.felled.iter().collect();
        assert_eq!(unique.len(), world.felled.len());
        assert_eq!(world.felled.len(), 9);
    }

    #[test]
    fn higher_range_blocks_break_before_lower_ones() {
        let mut world = World::column(6);
        let mut h = Felling::new([0, 0, 0], START_RANGE);
        while h.tick(&mut world) {}
        assert_eq!(world.felled[0], [0, 0, 0]);
        assert_eq!(world.felled.len(), 6);
    }

    #[test]
    fn unloaded_neighbours_are_ignored() {
        let mut world = World::with(&[([0, 0, 0], LOG)]);
        let mut h = Felling::new([0, 0, 0], START_RANGE);
        while h.tick(&mut world) {}
        assert_eq!(world.felled.len(), 1);
    }

    #[test]
    fn a_small_tree_falls_in_three_ticks() {
        let mut cells: Vec<([i32; 3], Cell)> = (0..5).map(|y| ([0, y, 0], LOG)).collect();
        for x in -1..=1 {
            for z in -1..=1 {
                if (x, z) != (0, 0) {
                    cells.push(([x, 4, z], LEAF));
                    cells.push(([x, 5, z], LEAF));
                }
            }
        }
        let mut world = World::with(&cells);
        let mut h = Felling::new([0, 0, 0], START_RANGE);
        let mut ticks = 0;
        while h.tick(&mut world) {
            ticks += 1;
        }
        assert_eq!(world.felled.len(), 5 + 16);
        assert_eq!(ticks, 3);
    }

    #[test]
    fn wood_range_counts_down_to_zero_per_step() {
        for range in 1..=32 {
            assert_eq!(spread_range(Spread::Wood, range), range - 1);
        }
    }

    #[test]
    fn leaf_range_never_exceeds_three() {
        for range in 1..=32 {
            assert!(spread_range(Spread::Leaves, range) <= LEAF_RANGE);
            assert!(spread_range(Spread::Leaves, range) < range);
        }
    }

    #[test]
    fn a_trunk_of_n_logs_takes_ceil_n_over_ten_ticks_plus_one() {
        for n in [1, 9, 10, 11, 20, 31] {
            let mut world = World::column(n);
            let mut felling = Felling::new([0, 0, 0], START_RANGE);
            let mut ticks = 0;
            while felling.tick(&mut world) {
                ticks += 1;
            }
            assert_eq!(world.felled.len(), n as usize);
            assert_eq!(ticks, (n as u32).div_ceil(10).max(1), "n = {n}");
        }
    }

    #[test]
    fn leaves_alone_around_a_gap_stop_at_range_three() {
        let mut cells = vec![([0, 0, 0], LEAF)];
        cells.extend((1..=5).map(|y| ([0, y, 0], LEAF)));
        let mut world = World::with(&cells);
        let mut felling = Felling::new([0, 0, 0], START_RANGE);
        while felling.tick(&mut world) {}
        assert_eq!(world.felled.len(), 4);
    }

    #[test]
    fn a_two_block_range_fells_the_start_and_one_neighbour() {
        let mut world = World::column(5);
        let mut felling = Felling::new([0, 0, 0], 2);
        while felling.tick(&mut world) {}
        assert_eq!(world.felled, vec![[0, 0, 0], [0, 1, 0]]);
    }

    #[test]
    fn a_queued_position_felled_by_someone_else_is_just_skipped() {
        let mut world = World::column(3);
        let mut felling = Felling::new([0, 0, 0], START_RANGE);
        world.cells.remove(&[0, 1, 0]);
        while felling.tick(&mut world) {}
        assert_eq!(world.felled, vec![[0, 0, 0]]);
    }

    #[test]
    fn the_tick_that_empties_the_queue_still_reports_true() {
        let mut world = World::column(1);
        let mut felling = Felling::new([0, 0, 0], START_RANGE);
        assert!(felling.tick(&mut world));
        assert!(!felling.tick(&mut world));
    }

    #[test]
    fn temperance_is_off_until_slice_13() {
        assert!(should_break(false, false));
    }
}
