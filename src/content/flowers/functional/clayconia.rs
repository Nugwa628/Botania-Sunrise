//! Clayconia (`ClayconiaBlockEntity`; s5.md §3): turns a nearby sand block into a clay ball.
use std::sync::OnceLock;

use mod_api::{ItemKey, ItemStack, LevelRef, Registrar, RegistrationContext, ServerHost, TagKey};

use super::jaded_amaranthus::FunctionalBlock;
use crate::client::hud::WandHudBlock;
use crate::content::flowers::FunctionalFlower;
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;

/// `BotaniaFlowerBlocks.CLAYCONIA`.
pub const ID: &str = "botania:clayconia";
const NAME: &str = "Clayconia";
const COLOUR: u32 = 0x7B_8792;
const MAX_MANA: i32 = 640;
const COST: i32 = 80;
const PERIOD: i32 = 5;
const RANGE: i32 = 5;
const RANGE_Y: i32 = 3;

static BLOCK: FunctionalBlock = FunctionalBlock::new(ID, NAME, COLOUR, MAX_MANA, false, bake);
static SAND: OnceLock<TagKey> = OnceLock::new();
static CLAY_BALL: OnceLock<ItemKey> = OnceLock::new();

pub struct ClayconiaModule;

impl BotaniaModule for ClayconiaModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&BLOCK)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&BLOCK)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        BLOCK.readout(host, level, pos)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let _ = SAND.set(r.tag_key("minecraft:sand"));
        let _ = CLAY_BALL.set(r.item_key("minecraft:clay_ball"));
    }
}

/// `Clay:50–51`; it does not accept redstone.
fn ready(flower: &FunctionalFlower) -> bool {
    flower.ticks_existed.cast_signed() % PERIOD == 0 && flower.mana >= COST
}

/// `getCoordsToPut` (`Clay:75–85`): the sand cells of the 11×7×11 box, x outermost and z innermost.
fn sand_cells(origin: [i32; 3], mut is_sand: impl FnMut([i32; 3]) -> bool) -> Vec<[i32; 3]> {
    let [ox, oy, oz] = origin;
    (ox - RANGE..=ox + RANGE)
        .flat_map(|x| {
            (oy - RANGE_Y..=oy + RANGE_Y)
                .flat_map(move |y| (oz - RANGE..=oz + RANGE).map(move |z| [x, y, z]))
        })
        .filter(|cell| is_sand(*cell))
        .collect()
}

/// `ClayconiaBlockEntity.tickFlower`: remove one random sand block without drops, spawn a clay ball at its centre.
fn bake(
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    if !ready(flower) {
        return false;
    }
    let (Some(sand), Some(clay_ball)) = (SAND.get(), CLAY_BALL.get()) else {
        return false;
    };
    let cells = sand_cells(pos, |cell| {
        level
            .block_state(&*host, cell)
            .is_some_and(|state| state.is_in_tag(host.tags(), sand.typed()) == Some(true))
    });
    if cells.is_empty() {
        return false;
    }
    let Some(pick) = level.with_random(host, |random| random.next_int_bound(cells.len() as i32))
    else {
        return false;
    };
    let Some(&at) = usize::try_from(pick).ok().and_then(|i| cells.get(i)) else {
        return false;
    };
    let (Some(state), Some(clay)) = (level.block_state(&*host, at), ItemStack::new(*clay_ball, 1))
    else {
        return false;
    };
    if !level.remove_block(host, at, false) {
        return false;
    }
    let _ = level.block_break_effect(host, at, state);
    let [x, y, z] = at.map(|c| f64::from(c) + 0.5);
    let _ = level.spawn_item(host, x, y, z, clay, 0);
    flower.add_mana(-COST);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flower(mana: i32, ticks_existed: u32) -> FunctionalFlower {
        FunctionalFlower {
            mana,
            max_mana: MAX_MANA,
            binding: None,
            ticks_existed,
            redstone_signal: 0,
        }
    }

    #[test]
    fn it_works_every_five_ticks_with_eighty_mana() {
        assert!(ready(&flower(80, 5)));
        assert!(ready(&flower(640, 10)));
        assert!(!ready(&flower(79, 5)));
        assert!(!ready(&flower(80, 4)));
        assert!(!ready(&flower(80, 6)));
    }

    #[test]
    fn the_box_reaches_five_across_and_three_up_and_down() {
        let origin = [10, 64, -3];
        let all = sand_cells(origin, |_| true);
        assert_eq!(all.len(), 11 * 7 * 11);
        assert_eq!(all[0], [5, 61, -8]);
        assert_eq!(all[1], [5, 61, -7]);
        assert_eq!(all[11], [5, 62, -8]);
        assert_eq!(all[11 * 7], [6, 61, -8]);
        assert_eq!(all.last(), Some(&[15, 67, 2]));
    }

    #[test]
    fn only_sand_is_a_candidate() {
        let sand = [[15, 67, 2], [5, 61, -8], [16, 64, -3], [10, 68, -3]];
        assert_eq!(
            sand_cells([10, 64, -3], |cell| sand.contains(&cell)),
            [[5, 61, -8], [15, 67, 2]]
        );
        assert!(sand_cells([10, 64, -3], |_| false).is_empty());
    }

    #[test]
    fn the_readout_has_the_slice_five_format_and_no_signal() {
        let mut saved = flower(560, 5);
        saved.binding = Some([3, 64, 0]);
        assert_eq!(
            BLOCK.line(&saved, [0, 64, 0], 12),
            "Clayconia at [0, 64, 0]: 560/640 mana, binding [3, 64, 0], redstone 0, t=12"
        );
    }
}
