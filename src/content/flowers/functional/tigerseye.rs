//! Tigerseye (`TigerseyeBlockEntity`; s9.md §3.17; lane s9-mob): frightens the creepers around it.
use std::ops::ControlFlow;
use std::sync::OnceLock;

use mod_api::{
    EntityJoinLevelEvent, EntityRef, EntityTypeKey, Flow, GoalSpec, Host, LevelRef, MobFilter,
    Registrar, RegistrationContext, ServerHost,
};

use super::{FunctionalBlock, FunctionalPart, with_range};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::{FunctionalFlower, variant};
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;

/// `BotaniaFlowerBlocks.TIGERSEYE`.
pub const ID: &str = "botania:tigerseye";
const TYPE: &str = "tigerseye";
const NAME: &str = "Tigerseye";
/// `TigerseyeBlockEntity.getColor` (11642392).
const COLOUR: u32 = 0xB1_A618;
const MAX_MANA: i32 = 1000;
/// `TigerseyeBlockEntity.COST`.
const COST: i32 = 70;
/// The box is `pos − (10, 4, 10) … pos + (11, 5, 11)`.
const BELOW: [i32; 3] = [-10, -4, -10];
const ABOVE: [i32; 3] = [11, 5, 11];
const CREEPER: &str = "minecraft:creeper";
/// The entity tag standing for upstream's `TigerseyeComponent.pacified`.
const PACIFIED: &str = "botania:pacified";
const SOUND: &str = "botania:tigerseye_pacify";
/// `CreeperMixin.addTigerseyeGoal`'s priority, and `CreeperAvoidPlayerGoal`'s `(Player, 6.0, 1.0, 1.2)`.
const AVOID_PRIORITY: i32 = 3;
const AVOID_DISTANCE: f32 = 6.0;
const AVOID_WALK: f64 = 1.0;
const AVOID_SPRINT: f64 = 1.2;
/// The kind id of `NearestAttackableTargetGoal`, which a creeper aims at players with.
const NEAREST_TARGET: &str = "nearest_target";

static CREEPER_TYPE: OnceLock<EntityTypeKey> = OnceLock::new();
static BLOCK: FunctionalBlock = FunctionalBlock::new(ID, NAME, COLOUR, MAX_MANA, false, tick);

pub struct TigerseyeModule;

impl BotaniaModule for TigerseyeModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&BLOCK)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&BLOCK)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let line = BLOCK.readout(host, level, pos)?;
        Some(with_range(&line, ABOVE[0] - 1))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let _ = CREEPER_TYPE.set(r.entity_type_key(CREEPER));
        let floating = r
            .block_entity_type(&format!("floating_{TYPE}"))
            .blocks(&variant::ids(ID, false)[1..])
            .build();
        let _ = r.block_entity_part(&floating, FunctionalPart(&BLOCK));
    }

    /// `TigerseyeBlockEntity.pacifyAfterLoad`: a pacified creeper gets its goals back when it joins the level.
    fn entity_join_level(
        &self,
        host: &mut dyn ServerHost,
        event: &mut EntityJoinLevelEvent<'_>,
    ) -> Flow {
        if event.kind == CREEPER && is_pacified(&*host, event.subject) {
            let _ = calm_goals(host, event.subject);
        }
        Flow::Continue
    }
}

fn is_pacified(host: &dyn Host, creeper: EntityRef) -> bool {
    creeper
        .tags(host)
        .is_some_and(|tags| tags.contains(PACIFIED))
}

fn is_creeper(host: &dyn Host, entity: EntityRef) -> bool {
    CREEPER_TYPE
        .get()
        .is_some_and(|ty| entity.kind(host) == Some(*ty))
}

/// `CreeperAvoidPlayerGoal` enabled and the player-hunting goal gone (`pacifyCreeper`); whether either changed.
fn calm_goals(host: &mut dyn ServerHost, creeper: EntityRef) -> bool {
    let Some(mob) = host.mob(creeper) else {
        return false;
    };
    let avoid = GoalSpec::AvoidEntity {
        what: MobFilter::Player,
        max_dist: AVOID_DISTANCE,
        walk: AVOID_WALK,
        sprint: AVOID_SPRINT,
    };
    let added = mob.add_goal(host, AVOID_PRIORITY, &avoid);
    let removed = mob
        .remove_target_goal(host, NEAREST_TARGET)
        .is_some_and(|count| count > 0);
    added || removed
}

/// What one tick does to the creepers of the box, so the cost rules run without a level.
trait Pen {
    fn creepers(&self) -> usize;
    /// `Mob.setTarget(null)`.
    fn clear_target(&mut self, creeper: usize);
    /// `pacifyCreeper` plus the mark; whether the creeper had not been pacified.
    fn pacify(&mut self, creeper: usize) -> bool;
    /// The sound and the block event.
    fn celebrate(&mut self, creeper: usize);
}

/// The creeper's swell reset is engine-blocked (G1, row 9X6); the target is cleared as upstream does.
fn calm(flower: &mut FunctionalFlower, pen: &mut dyn Pen) -> bool {
    let mut sync = false;
    for creeper in 0..pen.creepers() {
        pen.clear_target(creeper);
        if flower.mana >= COST && pen.pacify(creeper) {
            pen.celebrate(creeper);
            flower.add_mana(-COST);
            sync = true;
        }
    }
    sync
}

struct Field<'a> {
    host: &'a mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    creepers: Vec<EntityRef>,
}

impl Pen for Field<'_> {
    fn creepers(&self) -> usize {
        self.creepers.len()
    }

    fn clear_target(&mut self, creeper: usize) {
        if let Some(mob) = self.host.mob(self.creepers[creeper]) {
            let _ = mob.set_target(self.host, None);
        }
    }

    fn pacify(&mut self, creeper: usize) -> bool {
        let entity = self.creepers[creeper];
        if is_pacified(&*self.host, entity) || !calm_goals(self.host, entity) {
            return false;
        }
        entity.add_tag(self.host, PACIFIED)
    }

    fn celebrate(&mut self, creeper: usize) {
        let entity = self.creepers[creeper];
        let pitch = self
            .level
            .with_random(self.host, |random| {
                (random.next_float() - random.next_float()) * 0.2 + 1.0
            })
            .unwrap_or(1.0);
        let _ = entity.play_sound(self.host, SOUND, 1.0, pitch);
        if let Some(block) = self.level.block(&*self.host, self.pos) {
            let id = i32::try_from(entity.id()).unwrap_or(0);
            let _ = self.level.block_event(self.host, self.pos, block, 0, id);
        }
    }
}

fn creepers_in(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Vec<EntityRef> {
    let min: [f64; 3] = std::array::from_fn(|axis| f64::from(pos[axis] + BELOW[axis]));
    let max: [f64; 3] = std::array::from_fn(|axis| f64::from(pos[axis] + ABOVE[axis]));
    let mut entities: Vec<EntityRef> = Vec::new();
    let _ = level.visit_entities_in(&*host, min, max, &mut |entity| {
        entities.push(entity);
        ControlFlow::Continue(())
    });
    entities.retain(|&entity| is_creeper(&*host, entity));
    entities
}

/// `TigerseyeBlockEntity.tickFlower`.
fn tick(
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    let creepers = creepers_in(host, level, pos);
    calm(
        flower,
        &mut Field {
            host,
            level,
            pos,
            creepers,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        pacified: Vec<bool>,
        targets_cleared: Vec<usize>,
        celebrated: Vec<usize>,
    }

    impl Pen for Fake {
        fn creepers(&self) -> usize {
            self.pacified.len()
        }

        fn clear_target(&mut self, creeper: usize) {
            self.targets_cleared.push(creeper);
        }

        fn pacify(&mut self, creeper: usize) -> bool {
            !std::mem::replace(&mut self.pacified[creeper], true)
        }

        fn celebrate(&mut self, creeper: usize) {
            self.celebrated.push(creeper);
        }
    }

    fn flower(mana: i32) -> FunctionalFlower {
        FunctionalFlower {
            mana,
            max_mana: MAX_MANA,
            binding: None,
            ticks_existed: 4,
            redstone_signal: 0,
        }
    }

    #[test]
    fn each_new_creeper_costs_seventy() {
        let mut pen = Fake {
            pacified: vec![false; 3],
            ..Fake::default()
        };
        let mut saved = flower(1000);
        assert!(calm(&mut saved, &mut pen));
        assert_eq!(saved.mana, 1000 - 3 * COST);
        assert_eq!(pen.celebrated, [0, 1, 2]);
    }

    #[test]
    fn a_pacified_creeper_costs_nothing_again() {
        let mut pen = Fake {
            pacified: vec![true, false],
            ..Fake::default()
        };
        let mut saved = flower(500);
        assert!(calm(&mut saved, &mut pen));
        assert_eq!(saved.mana, 430);
        assert_eq!(pen.celebrated, [1]);
        assert!(!calm(&mut saved, &mut pen));
        assert_eq!(saved.mana, 430);
    }

    #[test]
    fn every_creeper_loses_its_target_even_without_mana() {
        let mut pen = Fake {
            pacified: vec![false; 2],
            ..Fake::default()
        };
        let mut saved = flower(COST - 1);
        assert!(!calm(&mut saved, &mut pen));
        assert_eq!(pen.targets_cleared, [0, 1]);
        assert_eq!(pen.pacified, [false, false]);
        assert_eq!(saved.mana, COST - 1);
    }

    #[test]
    fn the_mana_runs_out_part_way() {
        let mut pen = Fake {
            pacified: vec![false; 3],
            ..Fake::default()
        };
        let mut saved = flower(COST + 10);
        assert!(calm(&mut saved, &mut pen));
        assert_eq!(saved.mana, 10);
        assert_eq!(pen.celebrated, [0]);
        assert_eq!(pen.pacified, [true, false, false]);
    }

    #[test]
    fn no_creepers_is_no_sync() {
        let mut saved = flower(1000);
        assert!(!calm(&mut saved, &mut Fake::default()));
    }

    #[test]
    fn the_goal_ids_are_the_engines() {
        let hunt = GoalSpec::NearestTarget {
            prey: MobFilter::Player,
            must_see: true,
            must_reach: false,
            interval: 10,
        };
        assert_eq!(hunt.id(), NEAREST_TARGET);
    }

    #[test]
    fn the_box_and_colour_are_the_jars() {
        let size: Vec<i32> = (0..3).map(|axis| ABOVE[axis] - BELOW[axis]).collect();
        assert_eq!(size, [21, 9, 21]);
        assert_eq!(COLOUR, 11_642_392);
    }

    #[test]
    fn the_readout_has_the_slice_five_format() {
        assert_eq!(
            BLOCK.line(&flower(70), [0, 64, 0], 1),
            "Tigerseye at [0, 64, 0]: 70/1000 mana, binding none, redstone 0, t=1"
        );
    }

    #[test]
    fn the_floating_id_follows_the_ground_one() {
        assert_eq!(
            variant::ids(ID, false),
            ["botania:tigerseye", "botania:floating_tigerseye"]
        );
    }
}
