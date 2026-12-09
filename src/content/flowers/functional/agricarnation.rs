//! Agricarnation (`AgricarnationBlockEntity`; s5.md §3): binds and draws mana; its growth step is engine-blocked.
use mod_api::{LevelRef, Registrar, RegistrationContext, ServerHost};

use super::FunctionalBlock;
use super::hopperhock::shared::FunctionalSet;
use crate::client::hud::WandHudBlock;
use crate::content::flowers::FunctionalFlower;
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;

/// `BotaniaFlowerBlocks.AGRICARNATION`, its floating form and their Petite pair.
pub const ID: &str = "botania:agricarnation";
pub const FLOATING_ID: &str = "botania:floating_agricarnation";
pub const CHIBI_ID: &str = "botania:agricarnation_chibi";
pub const FLOATING_CHIBI_ID: &str = "botania:floating_agricarnation_chibi";
const NAME: &str = "Agricarnation";
const CHIBI_NAME: &str = "Petite Agricarnation";
const COLOUR: u32 = 0x8E_F828;
const MAX_MANA: i32 = 200;
/// `Agri:49–50`.
const RESYNC: i32 = 200;
/// `getRange` and `Agricarnation$Mini.getRange`: the growth box is `pos ± range`.
const RANGE: i32 = 5;
const CHIBI_RANGE: i32 = 2;

static BLOCKS: FunctionalSet = FunctionalSet::new([
    FunctionalBlock::new(ID, NAME, COLOUR, MAX_MANA, true, tick),
    FunctionalBlock::new(FLOATING_ID, NAME, COLOUR, MAX_MANA, true, tick),
    FunctionalBlock::new(CHIBI_ID, CHIBI_NAME, COLOUR, MAX_MANA, true, tick),
    FunctionalBlock::new(FLOATING_CHIBI_ID, CHIBI_NAME, COLOUR, MAX_MANA, true, tick),
]);

pub struct AgricarnationModule;

impl BotaniaModule for AgricarnationModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&BLOCKS)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&BLOCKS)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        BLOCKS.readout(host, level, pos, [range(false), range(true)])
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCKS.register(r);
    }
}

/// `getRange`; read by the growth step once the engine can run it.
#[must_use]
pub const fn range(petite: bool) -> i32 {
    if petite { CHIBI_RANGE } else { RANGE }
}

fn resync(flower: &FunctionalFlower) -> bool {
    flower.ticks_existed.cast_signed() % RESYNC == 0
}

// Engine gap: no mod read of `isRandomlyTicking`, `isValidBonemealTarget` or the vegetation class (`Agri:111–127`).
fn tick(flower: &mut FunctionalFlower, _: &mut dyn ServerHost, _: LevelRef, _: [i32; 3]) -> bool {
    resync(flower)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::flowers::variant;

    fn flower(mana: i32, ticks_existed: u32, redstone_signal: i32) -> FunctionalFlower {
        FunctionalFlower {
            mana,
            max_mana: MAX_MANA,
            binding: None,
            ticks_existed,
            redstone_signal,
        }
    }

    #[test]
    fn it_resyncs_every_two_hundred_ticks() {
        assert!(resync(&flower(0, 200, 0)));
        assert!(resync(&flower(200, 400, 15)));
        assert!(!resync(&flower(200, 199, 0)));
        assert!(!resync(&flower(200, 6, 0)));
    }

    #[test]
    fn the_buffer_holds_two_hundred() {
        let mut saved = flower(0, 1, 0);
        saved.add_mana(500);
        assert_eq!(saved.mana, 200);
    }

    #[test]
    fn the_readout_has_the_slice_five_format() {
        let mut saved = flower(200, 7, 15);
        assert_eq!(
            BLOCKS.form(0).line(&saved, [-2, 70, 5], 3),
            "Agricarnation at [-2, 70, 5]: 200/200 mana, binding none, redstone 15, t=3"
        );
        saved.binding = Some([-2, 70, 9]);
        saved.redstone_signal = 0;
        assert_eq!(
            BLOCKS.form(1).line(&saved, [-2, 70, 5], 4),
            "Agricarnation at [-2, 70, 5]: 200/200 mana, binding [-2, 70, 9], redstone 0, t=4"
        );
    }

    #[test]
    fn the_four_ids_are_the_variant_ids() {
        assert_eq!(
            [ID, FLOATING_ID, CHIBI_ID, FLOATING_CHIBI_ID],
            variant::ids("agricarnation", true)
        );
    }

    #[test]
    fn the_petite_reaches_two_and_the_flower_five() {
        assert_eq!(range(false), 5);
        assert_eq!(range(true), 2);
    }

    #[test]
    fn the_petite_has_its_own_name_and_the_floating_forms_share_their_ground_names() {
        let saved = flower(10, 7, 0);
        let line = |form: usize| BLOCKS.form(form).line(&saved, [0, 64, 0], 1);
        assert_eq!(
            line(2),
            "Petite Agricarnation at [0, 64, 0]: 10/200 mana, binding none, redstone 0, t=1"
        );
        assert_eq!(line(3), line(2));
        assert_eq!(line(1), line(0));
    }
}
