//! Clayconia (`ClayconiaBlockEntity`; s5.md §3): turns a nearby sand block into a clay ball.
use std::sync::OnceLock;

use mod_api::{ItemKey, ItemStack, LevelRef, Registrar, RegistrationContext, ServerHost, TagKey};

use super::FunctionalBlock;
use super::hopperhock::shared::FunctionalSet;
use crate::client::hud::WandHudBlock;
use crate::content::flowers::FunctionalFlower;
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;

/// `BotaniaFlowerBlocks.CLAYCONIA`, its floating form and their Petite pair.
pub const ID: &str = "botania:clayconia";
pub const FLOATING_ID: &str = "botania:floating_clayconia";
pub const CHIBI_ID: &str = "botania:clayconia_chibi";
pub const FLOATING_CHIBI_ID: &str = "botania:floating_clayconia_chibi";
const NAME: &str = "Clayconia";
const CHIBI_NAME: &str = "Petite Clayconia";
const COLOUR: u32 = 0x7B_8792;
const MAX_MANA: i32 = 640;
const COST: i32 = 80;
const PERIOD: i32 = 5;
/// `getRange` and `getRangeY`: the box is `± RANGE` across and `± RANGE_Y` up and down.
const RANGE: i32 = 5;
const RANGE_Y: i32 = 3;
/// `Clayconia$Mini.getRange` and `getRangeY`.
const CHIBI_RANGE: i32 = 2;
const CHIBI_RANGE_Y: i32 = 1;

static BLOCKS: FunctionalSet = FunctionalSet::new([
    FunctionalBlock::new(ID, NAME, COLOUR, MAX_MANA, false, bake),
    FunctionalBlock::new(FLOATING_ID, NAME, COLOUR, MAX_MANA, false, bake),
    FunctionalBlock::new(CHIBI_ID, CHIBI_NAME, COLOUR, MAX_MANA, false, bake_chibi),
    FunctionalBlock::new(
        FLOATING_CHIBI_ID,
        CHIBI_NAME,
        COLOUR,
        MAX_MANA,
        false,
        bake_chibi,
    ),
]);
static SAND: OnceLock<TagKey> = OnceLock::new();
static CLAY_BALL: OnceLock<ItemKey> = OnceLock::new();

pub struct ClayconiaModule;

impl BotaniaModule for ClayconiaModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&BLOCKS)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&BLOCKS)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        BLOCKS.readout(host, level, pos, [RANGE, CHIBI_RANGE])
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCKS.register(r);
        let _ = SAND.set(r.tag_key("minecraft:sand"));
        let _ = CLAY_BALL.set(r.item_key("minecraft:clay_ball"));
    }
}

/// `Clay:50–51`; it does not accept redstone.
fn ready(flower: &FunctionalFlower) -> bool {
    flower.ticks_existed.cast_signed() % PERIOD == 0 && flower.mana >= COST
}

/// `getCoordsToPut` (`Clay:75–85`): the sand cells of the box `± range` across and `± range_y` up and down, x outermost and z innermost.
fn sand_cells(
    origin: [i32; 3],
    range: i32,
    range_y: i32,
    mut is_sand: impl FnMut([i32; 3]) -> bool,
) -> Vec<[i32; 3]> {
    let [ox, oy, oz] = origin;
    (ox - range..=ox + range)
        .flat_map(|x| {
            (oy - range_y..=oy + range_y)
                .flat_map(move |y| (oz - range..=oz + range).map(move |z| [x, y, z]))
        })
        .filter(|cell| is_sand(*cell))
        .collect()
}

fn bake(
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    bake_in(flower, host, level, pos, RANGE, RANGE_Y)
}

fn bake_chibi(
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    bake_in(flower, host, level, pos, CHIBI_RANGE, CHIBI_RANGE_Y)
}

/// `ClayconiaBlockEntity.tickFlower`: remove one random sand block without drops, spawn a clay ball at its centre.
fn bake_in(
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    range: i32,
    range_y: i32,
) -> bool {
    if !ready(flower) {
        return false;
    }
    let (Some(sand), Some(clay_ball)) = (SAND.get(), CLAY_BALL.get()) else {
        return false;
    };
    let cells = sand_cells(pos, range, range_y, |cell| {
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
    use crate::content::flowers::variant;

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
        let all = sand_cells(origin, RANGE, RANGE_Y, |_| true);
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
            sand_cells([10, 64, -3], RANGE, RANGE_Y, |cell| sand.contains(&cell)),
            [[5, 61, -8], [15, 67, 2]]
        );
        assert!(sand_cells([10, 64, -3], RANGE, RANGE_Y, |_| false).is_empty());
    }

    #[test]
    fn the_readout_has_the_slice_five_format_and_no_signal() {
        let mut saved = flower(560, 5);
        saved.binding = Some([3, 64, 0]);
        assert_eq!(
            BLOCKS.form(0).line(&saved, [0, 64, 0], 12),
            "Clayconia at [0, 64, 0]: 560/640 mana, binding [3, 64, 0], redstone 0, t=12"
        );
    }

    #[test]
    fn the_four_ids_are_the_variant_ids() {
        assert_eq!(
            [ID, FLOATING_ID, CHIBI_ID, FLOATING_CHIBI_ID],
            variant::ids("clayconia", true)
        );
    }

    #[test]
    fn the_petite_box_reaches_two_across_and_one_up_and_down() {
        let origin = [10, 64, -3];
        let all = sand_cells(origin, CHIBI_RANGE, CHIBI_RANGE_Y, |_| true);
        assert_eq!(all.len(), 5 * 3 * 5);
        assert_eq!(all[0], [8, 63, -5]);
        assert_eq!(all[1], [8, 63, -4]);
        assert_eq!(all[5], [8, 64, -5]);
        assert_eq!(all.last(), Some(&[12, 65, -1]));
    }

    #[test]
    fn a_sand_block_outside_the_petite_box_is_left_alone() {
        let sand = [[8, 63, -5], [13, 64, -3], [10, 66, -3], [10, 62, -3]];
        assert_eq!(
            sand_cells([10, 64, -3], CHIBI_RANGE, CHIBI_RANGE_Y, |cell| sand
                .contains(&cell)),
            [[8, 63, -5]]
        );
    }

    #[test]
    fn the_petite_works_on_the_same_clock_and_cost_as_the_flower() {
        assert_eq!(CHIBI_NAME, "Petite Clayconia");
        let saved = flower(80, 5);
        let line = BLOCKS.form(2).line(&saved, [0, 64, 0], 1);
        assert_eq!(
            line,
            "Petite Clayconia at [0, 64, 0]: 80/640 mana, binding none, redstone 0, t=1"
        );
        assert_eq!(BLOCKS.form(3).line(&saved, [0, 64, 0], 1), line);
    }
}
