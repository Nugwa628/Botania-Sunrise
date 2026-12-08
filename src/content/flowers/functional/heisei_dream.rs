//! Heisei Dream (`HeiseiDreamBlockEntity`; s9.md §3.6; lane s9-mob): turns the monsters around it on each other.
use std::ops::ControlFlow;

use mod_api::{
    EntityRef, LevelRef, MobCategory, MobRef, Registrar, RegistrationContext, ServerHost,
};

use super::{FunctionalBlock, FunctionalPart};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::{FunctionalFlower, variant};
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;

/// `BotaniaFlowerBlocks.HEISEI_DREAM`.
pub const ID: &str = "botania:heisei_dream";
const TYPE: &str = "heisei_dream";
const NAME: &str = "Heisei Dream";
/// `HeiseiDreamBlockEntity.getColor` (16720285).
const COLOUR: u32 = 0xFF_219D;
const MAX_MANA: i32 = 1000;
/// `HeiseiDreamBlockEntity.COST`.
const COST: i32 = 100;
/// The box is `pos − 5 … pos + 6` on every axis.
const BELOW: i32 = -5;
const ABOVE: i32 = 6;

static BLOCK: FunctionalBlock = FunctionalBlock::new(ID, NAME, COLOUR, MAX_MANA, false, tick);

pub struct HeiseiDreamModule;

impl BotaniaModule for HeiseiDreamModule {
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
        let floating = r
            .block_entity_type(&format!("floating_{TYPE}"))
            .blocks(&variant::ids(ID, false)[1..])
            .build();
        let _ = r.block_entity_part(&floating, FunctionalPart(&BLOCK));
    }
}

/// `brainwashEntity`: the first mob without an enemy target (`hunting_enemy[i]`) gets a random other mob as `(mob, target)`.
fn plan(
    hunting_enemy: &[bool],
    roll: &mut dyn FnMut(i32) -> Option<i32>,
) -> Option<(usize, usize)> {
    let others = i32::try_from(hunting_enemy.len().checked_sub(1)?).ok()?;
    if others == 0 {
        return None;
    }
    let from = hunting_enemy.iter().position(|hunting| !hunting)?;
    let pick = usize::try_from(roll(others)?).ok()?;
    Some((from, if pick >= from { pick + 1 } else { pick }))
}

fn is_enemy(host: &dyn mod_api::Host, entity: EntityRef) -> bool {
    entity.classification(host) == Some(MobCategory::Monster)
}

/// The `Mob`s of the box that are `Enemy`, in the order the level lists them.
fn enemies_in(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Vec<MobRef> {
    let min = pos.map(|c| f64::from(c + BELOW));
    let max = pos.map(|c| f64::from(c + ABOVE));
    let mut entities: Vec<EntityRef> = Vec::new();
    let _ = level.visit_entities_in(&*host, min, max, &mut |entity| {
        entities.push(entity);
        ControlFlow::Continue(())
    });
    entities
        .into_iter()
        .filter(|&entity| is_enemy(&*host, entity))
        .filter_map(|entity| host.mob(entity))
        .collect()
}

/// `HeiseiDreamBlockEntity.tickFlower`; the hurt-by-target ignore classes are out of reach (D3, row 9X3).
fn tick(
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    if flower.mana < COST {
        return false;
    }
    let mobs = enemies_in(host, level, pos);
    if mobs.len() <= 1 {
        return false;
    }
    let hunting_enemy: Vec<bool> = mobs
        .iter()
        .map(|mob| {
            mob.target(&*host)
                .is_some_and(|target| is_enemy(&*host, target.entity()))
        })
        .collect();
    let Some((from, to)) = plan(&hunting_enemy, &mut |bound| {
        level.with_random(host, |random| random.next_int_bound(bound))
    }) else {
        return false;
    };
    let Some(target) = host.living(mobs[to].entity()) else {
        return false;
    };
    if !mobs[from].set_target(host, Some(target)) {
        return false;
    }
    flower.add_mana(-COST);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(rolls: Vec<i32>) -> impl FnMut(i32) -> Option<i32> {
        let mut rolls = rolls.into_iter();
        move |bound| rolls.next().map(|roll| roll.min(bound - 1))
    }

    fn flower(mana: i32) -> FunctionalFlower {
        FunctionalFlower {
            mana,
            max_mana: MAX_MANA,
            binding: None,
            ticks_existed: 3,
            redstone_signal: 0,
        }
    }

    #[test]
    fn a_lone_mob_is_left_alone() {
        assert_eq!(plan(&[false], &mut fixed(vec![0])), None);
        assert_eq!(plan(&[], &mut fixed(vec![0])), None);
    }

    #[test]
    fn the_first_mob_without_an_enemy_target_is_retargeted() {
        assert_eq!(
            plan(&[true, false, false], &mut fixed(vec![0])),
            Some((1, 0))
        );
        assert_eq!(
            plan(&[false, false, false], &mut fixed(vec![0])),
            Some((0, 1))
        );
    }

    #[test]
    fn the_new_target_is_never_the_mob_itself() {
        for roll in 0..2 {
            let (from, to) = plan(&[true, false, true], &mut fixed(vec![roll])).unwrap();
            assert_eq!(from, 1);
            assert_ne!(to, from);
        }
        assert_eq!(
            plan(&[true, false, true], &mut fixed(vec![1])),
            Some((1, 2))
        );
    }

    #[test]
    fn every_other_mob_can_be_picked() {
        let picks: Vec<usize> = (0..3)
            .map(|roll| plan(&[false; 4], &mut fixed(vec![roll])).unwrap().1)
            .collect();
        assert_eq!(picks, [1, 2, 3]);
        let picks: Vec<usize> = (0..3)
            .map(|roll| {
                plan(&[true, true, true, false], &mut fixed(vec![roll]))
                    .unwrap()
                    .1
            })
            .collect();
        assert_eq!(picks, [0, 1, 2]);
    }

    #[test]
    fn mobs_all_hunting_enemies_are_left_alone() {
        assert_eq!(plan(&[true, true], &mut fixed(vec![0])), None);
    }

    #[test]
    fn a_failed_roll_changes_nothing() {
        assert_eq!(plan(&[false, false], &mut fixed(vec![])), None);
    }

    #[test]
    fn the_cost_is_one_hundred_and_the_buffer_one_thousand() {
        let mut saved = flower(1500);
        saved.add_mana(0);
        assert_eq!(saved.mana, 1000);
        saved.add_mana(-COST);
        assert_eq!(saved.mana, 900);
    }

    #[test]
    fn the_box_spans_eleven_blocks_and_a_step() {
        assert_eq!(ABOVE - BELOW, 11);
        assert_eq!(COLOUR, 16_720_285);
    }

    #[test]
    fn the_readout_has_the_slice_five_format() {
        assert_eq!(
            BLOCK.line(&flower(1000), [4, 70, -1], 9),
            "Heisei Dream at [4, 70, -1]: 1000/1000 mana, binding none, redstone 0, t=9"
        );
    }

    #[test]
    fn the_floating_id_follows_the_ground_one() {
        assert_eq!(
            variant::ids(ID, false),
            ["botania:heisei_dream", "botania:floating_heisei_dream"]
        );
    }
}
