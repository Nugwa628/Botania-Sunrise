//! Jaded Amaranthus (`JadedAmaranthusBlockEntity`; s5.md §3).
use mod_api::{
    BlockState, BlockUpdateFlags, HostBlockStates, LevelRef, Registrar, RegistrationContext,
    ServerHost,
};

#[cfg(test)]
use super::FunctionalBlock;
use crate::client::hud::WandHudBlock;
use crate::content::flowers::FunctionalFlower;
use crate::content::petals;
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;

/// `BotaniaFlowerBlocks.JADED_AMARANTHUS`.
pub const ID: &str = "botania:jaded_amaranthus";
const NAME: &str = "Jaded Amaranthus";
const COLOUR: u32 = 0x96_1283;
const MAX_MANA: i32 = 100;
const COST: i32 = 100;
const PERIOD: i32 = 30;
const RANGE: i32 = 4;
/// `Jaded:47–66`: the column is walked from five above the flower through eight cells.
const TOP: i32 = 5;
const CELLS: i32 = 8;

static SET: super::exoflame::Variants = super::exoflame::Variants::new(
    "jaded_amaranthus",
    [NAME, NAME],
    COLOUR,
    MAX_MANA,
    true,
    bloom,
);
#[cfg(test)]
static BLOCK: FunctionalBlock = FunctionalBlock::new(ID, NAME, COLOUR, MAX_MANA, true, bloom);

pub struct JadedAmaranthusModule;

impl BotaniaModule for JadedAmaranthusModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&SET)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&SET)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        SET.readout(host, level, pos)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        SET.register(r);
    }
}

/// `Jaded:37–40`.
fn ready(flower: &FunctionalFlower) -> bool {
    flower.redstone_signal <= 0
        && flower.ticks_existed.cast_signed() % PERIOD == 0
        && flower.mana >= COST
}

/// What the column walk asks of the level; `None` from `roll` ends the walk.
trait Garden {
    /// `level.random.nextInt(bound)`.
    fn roll(&mut self, bound: i32) -> Option<i32>;

    /// Whether `cell` is air and the mystical flower of `colour` survives there.
    fn takes(&mut self, cell: [i32; 3], colour: usize) -> bool;
}

/// `Jaded:41–66`: a random column, then the first cell from the top that takes a freshly rolled colour.
fn find_bloom(origin: [i32; 3], garden: &mut dyn Garden) -> Option<([i32; 3], usize)> {
    let x = origin[0] - RANGE + garden.roll(2 * RANGE + 1)?;
    let z = origin[2] - RANGE + garden.roll(2 * RANGE + 1)?;
    for down in 0..CELLS {
        let cell = [x, origin[1] + TOP - down, z];
        let colour = usize::try_from(garden.roll(petals::COLOURS.len() as i32)?).ok()?;
        if garden.takes(cell, colour) {
            return Some((cell, colour));
        }
    }
    None
}

fn mystical_flower_state(host: &dyn ServerHost, colour: usize) -> Option<BlockState> {
    host.block_state_id(&petals::mystical_flower(petals::COLOURS.get(colour)?))
}

struct LevelGarden<'a> {
    host: &'a mut dyn ServerHost,
    level: LevelRef,
}

impl Garden for LevelGarden<'_> {
    fn roll(&mut self, bound: i32) -> Option<i32> {
        self.level
            .with_random(self.host, |random| random.next_int_bound(bound))
    }

    fn takes(&mut self, cell: [i32; 3], colour: usize) -> bool {
        let host = &*self.host;
        let air = self
            .level
            .block_state(host, cell)
            .is_some_and(|found| host.block_states().is_air(found) == Some(true));
        air && mystical_flower_state(host, colour)
            .is_some_and(|state| self.level.can_survive(host, cell, state) == Ok(true))
    }
}

/// `JadedAmaranthusBlockEntity.tickFlower`.
fn bloom(
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    if !ready(flower) {
        return false;
    }
    let Some((cell, colour)) = find_bloom(pos, &mut LevelGarden { host, level }) else {
        return false;
    };
    let Some(state) = mystical_flower_state(host, colour) else {
        return false;
    };
    let _ = level.block_break_effect(host, cell, state);
    if level.set_block(host, cell, state, BlockUpdateFlags::from_bits_retain(3)) != Ok(true) {
        return false;
    }
    flower.add_mana(-COST);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flower(mana: i32, ticks_existed: u32, redstone_signal: i32) -> FunctionalFlower {
        FunctionalFlower {
            mana,
            max_mana: MAX_MANA,
            binding: None,
            ticks_existed,
            redstone_signal,
        }
    }

    /// Rolls from a script, takes one cell, and records what was asked.
    struct Script {
        rolls: Vec<i32>,
        takes: Option<[i32; 3]>,
        bounds: Vec<i32>,
        asked: Vec<([i32; 3], usize)>,
    }

    impl Script {
        fn new(rolls: Vec<i32>, takes: Option<[i32; 3]>) -> Self {
            Self {
                rolls,
                takes,
                bounds: Vec::new(),
                asked: Vec::new(),
            }
        }
    }

    impl Garden for Script {
        fn roll(&mut self, bound: i32) -> Option<i32> {
            self.bounds.push(bound);
            (!self.rolls.is_empty()).then(|| self.rolls.remove(0))
        }

        fn takes(&mut self, cell: [i32; 3], colour: usize) -> bool {
            self.asked.push((cell, colour));
            self.takes == Some(cell)
        }
    }

    #[test]
    fn it_blooms_every_thirty_ticks_with_a_full_buffer_and_no_signal() {
        assert!(ready(&flower(100, 30, 0)));
        assert!(ready(&flower(100, 60, 0)));
        assert!(!ready(&flower(99, 30, 0)));
        assert!(!ready(&flower(100, 29, 0)));
        assert!(!ready(&flower(100, 31, 0)));
        assert!(!ready(&flower(100, 30, 1)));
    }

    #[test]
    fn the_column_is_walked_from_five_above_to_two_below_with_a_new_colour_each_cell() {
        let mut rolls = vec![0, 8];
        rolls.extend(0..8);
        let mut script = Script::new(rolls, None);
        assert_eq!(find_bloom([10, 64, -3], &mut script), None);
        assert_eq!(script.bounds, [9, 9, 16, 16, 16, 16, 16, 16, 16, 16]);
        let expected: Vec<_> = (0..8usize).map(|i| ([6, 69 - i as i32, 1], i)).collect();
        assert_eq!(script.asked, expected);
    }

    #[test]
    fn the_first_cell_that_takes_the_flower_ends_the_walk() {
        let mut script = Script::new(vec![4, 4, 3, 15, 7], Some([0, 68, 0]));
        assert_eq!(find_bloom([0, 64, 0], &mut script), Some(([0, 68, 0], 15)));
        assert_eq!(script.asked, [([0, 69, 0], 3), ([0, 68, 0], 15)]);
        assert_eq!(script.rolls, [7]);
    }

    #[test]
    fn a_level_with_no_random_places_nothing() {
        let mut script = Script::new(vec![4], Some([0, 69, 0]));
        assert_eq!(find_bloom([0, 64, 0], &mut script), None);
        assert!(script.asked.is_empty());
    }

    #[test]
    fn the_readout_has_the_slice_five_format() {
        let mut saved = flower(40, 7, 12);
        assert_eq!(
            BLOCK.line(&saved, [1, 64, -3], 99),
            "Jaded Amaranthus at [1, 64, -3]: 40/100 mana, binding none, redstone 12, t=99"
        );
        saved.binding = Some([4, 64, -3]);
        saved.redstone_signal = 0;
        assert_eq!(
            BLOCK.line(&saved, [1, 64, -3], 100),
            "Jaded Amaranthus at [1, 64, -3]: 40/100 mana, binding [4, 64, -3], redstone 0, t=100"
        );
    }
}
