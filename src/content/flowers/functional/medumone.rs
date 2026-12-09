//! Medumone (`MedumoneBlockEntity`; s9.md §3.11).
use std::sync::LazyLock;

use mod_api::{LevelRef, Registrar, RegistrationContext, ServerHost};

use super::bellethorn::default_selector;
use super::fallen_kanade::{Dose, GroundAndFloating, LiveMobs, Patients};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::FunctionalFlower;
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;

const PATH: &str = "medumone";
const NAME: &str = "Medumone";
const COLOUR: u32 = 0x3D_2204;
const MAX_MANA: i32 = 4000;
const COST: i32 = 1;
const RANGE: i32 = 6;
const DOSE: Dose = Dose {
    effect: "minecraft:slowness",
    duration: 2,
    amplifier: 100,
    ambient: false,
};

static FLOWER: LazyLock<GroundAndFloating> =
    LazyLock::new(|| GroundAndFloating::new(PATH, NAME, COLOUR, MAX_MANA, true, tend));

pub struct MedumoneModule;

impl BotaniaModule for MedumoneModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(LazyLock::force(&FLOWER))
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(LazyLock::force(&FLOWER))
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        FLOWER.readout(host, level, pos)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        LazyLock::force(&FLOWER).register(r);
    }
}

fn ready(flower: &FunctionalFlower) -> bool {
    flower.redstone_signal == 0 && flower.mana > 0
}

/// `tickFlower`: every mob costs one mana each tick, whether or not its effect changes.
fn freeze(flower: &mut FunctionalFlower, mobs: &mut dyn Patients) -> bool {
    let mut sync = false;
    for index in 0..mobs.count() {
        if flower.mana < COST {
            break;
        }
        let _ = mobs.give(index);
        flower.add_mana(-COST);
        sync = true;
    }
    sync
}

fn tend(
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    ready(flower)
        && LiveMobs::scan(host, level, pos, RANGE, default_selector, &DOSE)
            .is_some_and(|mut mobs| freeze(flower, &mut mobs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::flowers::functional::fallen_kanade::Ward;

    fn flower(mana: i32, redstone_signal: i32) -> FunctionalFlower {
        FunctionalFlower {
            mana,
            max_mana: MAX_MANA,
            redstone_signal,
            ..FunctionalFlower::default()
        }
    }

    #[test]
    fn the_constants_and_ids_are_the_jars() {
        assert_eq!((COLOUR, MAX_MANA, COST, RANGE), (4_006_404, 4000, 1, 6));
        assert_eq!(
            DOSE,
            Dose {
                effect: "minecraft:slowness",
                duration: 2,
                amplifier: 100,
                ambient: false,
            }
        );
        assert_eq!(
            FLOWER.ids(),
            ["botania:medumone", "botania:floating_medumone"]
        );
    }

    #[test]
    fn a_signal_or_an_empty_buffer_stops_it() {
        assert!(ready(&flower(1, 0)));
        assert!(!ready(&flower(0, 0)));
        assert!(!ready(&flower(4000, 1)));
    }

    #[test]
    fn every_mob_is_slowed_and_paid_for_even_if_already_slowed_or_refusing() {
        let mut saved = flower(10, 0);
        let mut ward = Ward::of(3);
        ward.holding[0] = true;
        ward.refusing = vec![1];
        assert!(freeze(&mut saved, &mut ward));
        assert_eq!(ward.offered, [0, 1, 2]);
        assert_eq!(saved.mana, 7);
    }

    #[test]
    fn the_last_mana_ends_the_pass() {
        let mut saved = flower(2, 0);
        let mut ward = Ward::of(5);
        assert!(freeze(&mut saved, &mut ward));
        assert_eq!(ward.offered, [0, 1]);
        assert_eq!(saved.mana, 0);
    }

    #[test]
    fn an_empty_box_costs_nothing() {
        let mut saved = flower(100, 0);
        assert!(!freeze(&mut saved, &mut Ward::of(0)));
        assert_eq!(saved.mana, 100);
    }
}
