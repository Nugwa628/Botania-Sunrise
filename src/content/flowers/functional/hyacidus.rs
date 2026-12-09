//! Hyacidus (`HyacidusBlockEntity`; s9.md §3.7).
use std::sync::LazyLock;

use mod_api::{LevelRef, Registrar, RegistrationContext, ServerHost};

use super::bellethorn::default_selector;
use super::fallen_kanade::{Dose, GroundAndFloating, LiveMobs, Patients};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::FunctionalFlower;
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;

const PATH: &str = "hyacidus";
const NAME: &str = "Hyacidus";
const COLOUR: u32 = 0x8B_438F;
const MAX_MANA: i32 = 180;
const COST: i32 = 20;
const RANGE: i32 = 6;
const DOSE: Dose = Dose {
    effect: "minecraft:poison",
    duration: 60,
    amplifier: 0,
    ambient: false,
};

static FLOWER: LazyLock<GroundAndFloating> =
    LazyLock::new(|| GroundAndFloating::new(PATH, NAME, COLOUR, MAX_MANA, true, tend));

pub struct HyacidusModule;

impl BotaniaModule for HyacidusModule {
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
    flower.redstone_signal <= 0 && flower.mana >= COST
}

/// `tickFlower`: only an accepted dose is paid for, so the undead and spiders cost nothing.
fn poison(flower: &mut FunctionalFlower, mobs: &mut dyn Patients) -> bool {
    let mut sync = false;
    for index in 0..mobs.count() {
        if flower.mana < COST {
            break;
        }
        if !mobs.has_effect(index) && mobs.give(index) {
            flower.add_mana(-COST);
            sync = true;
        }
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
            .is_some_and(|mut mobs| poison(flower, &mut mobs))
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
        assert_eq!((COLOUR, MAX_MANA, COST, RANGE), (9_126_799, 180, 20, 6));
        assert_eq!(
            DOSE,
            Dose {
                effect: "minecraft:poison",
                duration: 60,
                amplifier: 0,
                ambient: false,
            }
        );
        assert_eq!(
            FLOWER.ids(),
            ["botania:hyacidus", "botania:floating_hyacidus"]
        );
    }

    #[test]
    fn a_signal_or_too_little_mana_stops_it() {
        assert!(ready(&flower(20, 0)));
        assert!(!ready(&flower(19, 0)));
        assert!(!ready(&flower(180, 1)));
    }

    #[test]
    fn poisoned_and_immune_mobs_cost_nothing() {
        let mut saved = flower(180, 0);
        let mut ward = Ward::of(4);
        ward.holding[0] = true;
        ward.refusing = vec![1];
        assert!(poison(&mut saved, &mut ward));
        assert_eq!(ward.offered, [1, 2, 3]);
        assert_eq!(saved.mana, 140);
    }

    #[test]
    fn it_stops_when_the_mana_runs_out() {
        let mut saved = flower(50, 0);
        let mut ward = Ward::of(5);
        assert!(poison(&mut saved, &mut ward));
        assert_eq!(ward.offered, [0, 1]);
        assert_eq!(saved.mana, 10);
    }

    #[test]
    fn a_box_of_immune_mobs_does_not_sync() {
        let mut saved = flower(180, 0);
        let mut ward = Ward::of(2);
        ward.refusing = vec![0, 1];
        assert!(!poison(&mut saved, &mut ward));
        assert_eq!(saved.mana, 180);
    }
}
