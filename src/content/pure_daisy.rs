//! The Pure Daisy (`PureDaisyBlockEntity`): eight cells around it, converted on a timer (s3.md §3.1; lane s3-living).
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockKey, BlockPart, BlockState, BlockUpdateFlags,
    Compound, GameEventContext, HostBlockStates, LevelRef, Registrar, RegistrationContext,
    ServerHost, Tag,
};

use crate::content::particles::{SPARKLE, SparkleData, WISP, WispData, math_random};
use crate::module::BotaniaModule;
use crate::recipes::core::{self, DaisyRecipe};
use crate::state::{self, key};

/// `BotaniaFlowerBlocks.PURE_DAISY`.
pub const ID: &str = "botania:pure_daisy";
const FLOATING_ID: &str = "botania:floating_pure_daisy";
const TYPE: &str = "pure_daisy";
const NAME: &str = "Pure Daisy";

/// `PureDaisyBlockEntity.POSITIONS` (`Daisy:38`), visited in this order.
pub const POSITIONS: [[i32; 3]; 8] = [
    [-1, 0, -1],
    [-1, 0, 0],
    [-1, 0, 1],
    [0, 0, 1],
    [1, 0, 1],
    [1, 0, 0],
    [1, 0, -1],
    [0, 0, -1],
];

/// `TAG_POSITION`.
pub const KEY_POSITION: &str = "position";
/// `TAG_TICKS_REMAINING + i` (`Daisy:168`, `:177`: the `makeConcatWithConstants` recipe is `ticksRemaining\u0001`).
pub const KEY_TICKS: [&str; 8] = [
    "ticksRemaining0",
    "ticksRemaining1",
    "ticksRemaining2",
    "ticksRemaining3",
    "ticksRemaining4",
    "ticksRemaining5",
    "ticksRemaining6",
    "ticksRemaining7",
];

/// A cell with no conversion under way.
pub const IDLE: i32 = -1;

/// `GameEvent.f_157792_`: the event Botania sends for in-place state changes (Orechid, Mana Prism), not
/// `f_157794_` (Clayconia's destroy) or `f_157797_` (Jaded Amaranthus's place), so `BLOCK_CHANGE`.
const BLOCK_CHANGE: &str = "minecraft:block_change";

static BLOCK: OnceLock<BlockKey> = OnceLock::new();
static FLOATING_BLOCK: OnceLock<BlockKey> = OnceLock::new();

/// A Pure Daisy's saved state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PureDaisy {
    pub position: usize,
    pub ticks: [i32; 8],
}

impl Default for PureDaisy {
    /// The constructor's state (`Daisy:49–56`): position 0, every timer idle.
    fn default() -> Self {
        Self {
            position: 0,
            ticks: [IDLE; 8],
        }
    }
}

/// What the visited cell holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Air,
    /// A recipe matches, with its `time`.
    Matching(i32),
    Other,
}

impl PureDaisy {
    /// The next cell to visit (`Daisy:75–77`): the position moves before the look.
    pub fn advance(&mut self) -> usize {
        self.position = (self.position + 1) % POSITIONS.len();
        self.position
    }

    /// `Daisy:83–111` for the current cell: whether the recipe converts it now.
    pub fn visit(&mut self, cell: Cell) -> bool {
        let timer = &mut self.ticks[self.position];
        match cell {
            Cell::Matching(time) => {
                if *timer == IDLE {
                    *timer = time;
                }
                *timer -= 1;
                if *timer <= 0 {
                    *timer = IDLE;
                    return true;
                }
                false
            }
            Cell::Air | Cell::Other => {
                *timer = IDLE;
                false
            }
        }
    }
}

/// `readFromPacketNBT`; a key a fresh block entity has never written reads as the constructor's value.
#[must_use]
pub fn read(nbt: &Compound) -> PureDaisy {
    let int = |name: &str| match nbt.get(&key(name)) {
        Some(Tag::Int(value)) => Some(*value),
        _ => None,
    };
    let mut daisy = PureDaisy::default();
    if let Some(position) = int(KEY_POSITION).and_then(|p| usize::try_from(p).ok())
        && position < POSITIONS.len()
    {
        daisy.position = position;
    }
    for (timer, name) in daisy.ticks.iter_mut().zip(KEY_TICKS) {
        if let Some(value) = int(name) {
            *timer = value;
        }
    }
    daisy
}

/// `writeToPacketNBT`'s fields, in key order.
#[must_use]
pub fn fields(daisy: &PureDaisy) -> Vec<(&'static str, Tag)> {
    let mut out = vec![(KEY_POSITION, Tag::Int(daisy.position as i32))];
    out.extend(
        KEY_TICKS
            .iter()
            .zip(daisy.ticks)
            .map(|(name, t)| (*name, Tag::Int(t))),
    );
    out
}

/// The fixed `/botania info` line (s3.md §9.1 item 2).
#[must_use]
pub fn readout(daisy: &PureDaisy, pos: [i32; 3], time: i64) -> String {
    format!(
        "{NAME} at {pos:?}: position {}, timers {:?}, t={time}",
        daisy.position, daisy.ticks
    )
}

pub struct PureDaisyModule;

impl BotaniaModule for PureDaisyModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = BLOCK.set(r.block_key(ID));
        let _ = FLOATING_BLOCK.set(r.block_key(FLOATING_ID));
        let ty = r.block_entity_type(TYPE).blocks(&[ID, FLOATING_ID]).build();
        let _ = r.block_entity_part(&ty, PureDaisyPart);
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let found = level.block(host, pos)?;
        if Some(&found) != BLOCK.get() && Some(&found) != FLOATING_BLOCK.get() {
            return None;
        }
        let nbt = host.block_entity(level, pos)?.data(host)?;
        let time = level.game_time(host).unwrap_or(0);
        Some(readout(&read(&nbt), pos, time))
    }
}

/// `PureDaisyBlockEntity.tickFlower` (server half), plus the client half's particles sent from here.
struct PureDaisyPart;

#[mod_api::sunrise_part]
impl BlockPart for PureDaisyPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for PureDaisyPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, mut daisy)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), read(view.nbt())))
        else {
            return;
        };
        let host = event.subject.host();
        let at = state::add(pos, POSITIONS[daisy.advance()]);
        let found = level.block_state(&*host, at);
        let recipes = core::daisy();
        let recipe = found.and_then(|s| recipes.iter().find(|r| r.matches(&*host, s)));
        let cell = match (found, recipe) {
            (_, Some(recipe)) => Cell::Matching(recipe.time),
            (Some(s), None) if host.block_states().is_air(s) == Some(true) => Cell::Air,
            _ => Cell::Other,
        };
        if daisy.visit(cell)
            && let (Some(recipe), Some(found)) = (recipe, found)
        {
            convert(host, level, at, recipe, found);
        }
        sparkle_pending(host, level, pos, &daisy);
        state::write_back(event, fields(&daisy));
    }

    fn block_entity_update_tag(
        &self,
        event: &mut mod_api::BlockEntityUpdateTagEvent<'_>,
    ) -> Option<mod_api::Compound> {
        Some(crate::content::flowers::floating::with_floating(
            event.entity.nbt(),
            mod_api::Compound::new(),
        ))
    }
}

/// `PureDaisyRecipe.set` (`DaisyRecipe:67–81`) and the effects after it (`Daisy:98–103`); the success function is cut.
fn convert(
    host: &mut dyn ServerHost,
    level: LevelRef,
    at: [i32; 3],
    recipe: &DaisyRecipe,
    found: BlockState,
) {
    let output = recipe.output_for(&*host, found);
    let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS;
    if level.set_block(host, at, output, flags) != Ok(true) {
        return;
    }
    // Upstream passes `getOutputState()`, the default state even for a state-copying recipe.
    let _ = level.block_break_effect(host, at, recipe.output);
    let centre = at.map(|c| f64::from(c) + 0.5);
    let _ = level.game_event(host, BLOCK_CHANGE, centre, GameEventContext::default());
    send_wisps(host, level, at);
}

/// The block event 0 handler (`Daisy:136–150`): 25 white wisps of size `random / 2` in the converted cell.
fn send_wisps(host: &mut dyn ServerHost, level: LevelRef, cell: [i32; 3]) {
    let Some(wisp) = WISP.get() else {
        return;
    };
    for _ in 0..25 {
        let at = [
            f64::from(cell[0]) + math_random(),
            f64::from(cell[1]) + math_random() + 0.5,
            f64::from(cell[2]) + math_random(),
        ];
        let options = wisp.options(WispData::new(math_random() as f32 / 2.0, 1.0, 1.0, 1.0));
        let _ = level.send_particles(host, &options, None, at, [0.0; 3], 0.0, 0);
    }
}

/// The client tick (`Daisy:63–68`): a white sparkle (`m` 5, size `random`) in each cell whose timer runs.
fn sparkle_pending(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], daisy: &PureDaisy) {
    let Some(sparkle) = SPARKLE.get() else {
        return;
    };
    for (offset, timer) in POSITIONS.iter().zip(daisy.ticks) {
        if timer <= 0 {
            continue;
        }
        let cell = state::add(pos, *offset);
        let options = sparkle.options(SparkleData {
            size: math_random() as f32,
            r: 1.0,
            g: 1.0,
            b: 1.0,
            m: 5,
        });
        let at = cell.map(|c| f64::from(c) + math_random());
        let _ = level.send_particles(host, &options, None, at, [0.0; 3], 0.0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipes::daisy::DEFAULT_TIME;
    use crate::state::compound;

    /// Runs `ticks` ticks over a ring where `cell` says what each position holds; answers the tick each cell converted on.
    fn run(ticks: u32, cell: impl Fn(usize, u32) -> Cell) -> [Option<u32>; 8] {
        let mut daisy = PureDaisy::default();
        let mut converted = [None; 8];
        for tick in 1..=ticks {
            let at = daisy.advance();
            if converted[at].is_none() && daisy.visit(cell(at, tick)) {
                converted[at] = Some(tick);
            }
        }
        converted
    }

    #[test]
    fn a_full_ring_converts_on_each_cells_150th_visit() {
        let converted = run(1200, |_, _| Cell::Matching(DEFAULT_TIME));
        // The first tick moves to position 1, so position 0 is visited last in each round.
        let expected: Vec<u32> = (0..8)
            .map(|i| 149 * 8 + if i == 0 { 8 } else { i as u32 })
            .collect();
        assert_eq!(converted.map(Option::unwrap).to_vec(), expected);
        assert!(
            converted
                .iter()
                .flatten()
                .all(|t| (1193..=1200).contains(t))
        );
    }

    #[test]
    fn positions_go_round_in_the_upstream_order() {
        let mut daisy = PureDaisy::default();
        let order: Vec<usize> = (0..9).map(|_| daisy.advance()).collect();
        assert_eq!(order, vec![1, 2, 3, 4, 5, 6, 7, 0, 1]);
        assert_eq!(POSITIONS[3], [0, 0, 1]);
    }

    #[test]
    fn air_or_another_block_resets_the_timer() {
        let mut daisy = PureDaisy::default();
        daisy.advance();
        assert!(!daisy.visit(Cell::Matching(DEFAULT_TIME)));
        assert_eq!(daisy.ticks[1], DEFAULT_TIME - 1);
        assert!(!daisy.visit(Cell::Air));
        assert_eq!(daisy.ticks[1], IDLE);
        daisy.visit(Cell::Matching(DEFAULT_TIME));
        daisy.visit(Cell::Other);
        assert_eq!(daisy.ticks[1], IDLE);
    }

    #[test]
    fn a_one_tick_recipe_converts_on_its_first_visit() {
        let mut daisy = PureDaisy::default();
        daisy.advance();
        assert!(daisy.visit(Cell::Matching(1)));
        assert_eq!(daisy.ticks[1], IDLE);
    }

    #[test]
    fn the_daisy_round_trips_and_a_fresh_compound_is_idle() {
        let mut ticks = [IDLE; 8];
        ticks[2] = 17;
        let daisy = PureDaisy { position: 5, ticks };
        assert_eq!(read(&compound(fields(&daisy))), daisy);
        assert_eq!(read(&Compound::new()), PureDaisy::default());
        let bad = compound(vec![(KEY_POSITION, Tag::Int(9))]);
        assert_eq!(read(&bad).position, 0);
    }

    #[test]
    fn the_readout_has_the_fixed_format() {
        let mut ticks = [IDLE; 8];
        ticks[3] = 42;
        let daisy = PureDaisy { position: 3, ticks };
        assert_eq!(
            readout(&daisy, [1, 64, -2], 100),
            "Pure Daisy at [1, 64, -2]: position 3, timers [-1, -1, -1, 42, -1, -1, -1, -1], t=100"
        );
    }
}
