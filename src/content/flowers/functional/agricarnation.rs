//! Agricarnation (`AgricarnationBlockEntity`; s5.md §3): binds and draws mana; its growth step is engine-blocked.
use mod_api::{LevelRef, Registrar, RegistrationContext, ServerHost};

use super::jaded_amaranthus::FunctionalBlock;
use crate::client::hud::WandHudBlock;
use crate::content::flowers::FunctionalFlower;
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;

/// `BotaniaFlowerBlocks.AGRICARNATION`.
pub const ID: &str = "botania:agricarnation";
const NAME: &str = "Agricarnation";
const COLOUR: u32 = 0x8E_F828;
const MAX_MANA: i32 = 200;
/// `Agri:49–50`.
const RESYNC: i32 = 200;

static BLOCK: FunctionalBlock = FunctionalBlock::new(ID, NAME, COLOUR, MAX_MANA, true, tick);

pub struct AgricarnationModule;

impl BotaniaModule for AgricarnationModule {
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
    }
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
            BLOCK.line(&saved, [-2, 70, 5], 3),
            "Agricarnation at [-2, 70, 5]: 200/200 mana, binding none, redstone 15, t=3"
        );
        saved.binding = Some([-2, 70, 9]);
        saved.redstone_signal = 0;
        assert_eq!(
            BLOCK.line(&saved, [-2, 70, 5], 4),
            "Agricarnation at [-2, 70, 5]: 200/200 mana, binding [-2, 70, 9], redstone 0, t=4"
        );
    }
}
