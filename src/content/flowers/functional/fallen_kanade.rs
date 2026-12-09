//! Fallen Kanade (`FallenKanadeBlockEntity`; s9.md §3.5) and the base the lane's three effect flowers share.
use std::array;
use std::sync::LazyLock;

use mod_api::{
    ActiveEffect, ClientHost, Compound, DrawContext, EntityRef, Host, LevelRef, Registrar,
    RegistrationContext, ServerHost,
};

use super::{Act, FunctionalBlock, FunctionalPart, bellethorn};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::{FunctionalFlower, variant};
use crate::content::pool;
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;

const PATH: &str = "fallen_kanade";
const NAME: &str = "Fallen Kanade";
const COLOUR: u32 = 0xFF_FF00;
const MAX_MANA: i32 = 900;
const COST: i32 = 120;
const RANGE: i32 = 2;
const DOSE: Dose = Dose {
    effect: "minecraft:regeneration",
    duration: 59,
    amplifier: 2,
    ambient: true,
};

static FLOWER: LazyLock<GroundAndFloating> =
    LazyLock::new(|| GroundAndFloating::new(PATH, NAME, COLOUR, MAX_MANA, false, tend));

pub struct FallenKanadeModule;

impl BotaniaModule for FallenKanadeModule {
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

/// `canHeal`; `spectator` is `None` for anything but a player.
const fn can_heal(alive: bool, spectator: Option<bool>, tamed: Option<bool>) -> bool {
    alive && (matches!(spectator, Some(false)) || matches!(tamed, Some(true)))
}

fn healable(host: &dyn ServerHost, entity: EntityRef) -> bool {
    host.living(entity).is_some_and(|living| {
        can_heal(
            entity.is_alive(host) == Some(true),
            living
                .player(host)
                .and_then(|player| player.is_spectator(host)),
            living.is_tamed(host),
        )
    })
}

/// `tickFlower`: the mana is spent even when the mob refuses the effect, as a tamed undead horse does.
fn regenerate(flower: &mut FunctionalFlower, mobs: &mut dyn Patients) -> bool {
    let mut sync = false;
    for index in 0..mobs.count() {
        if flower.mana < COST {
            break;
        }
        if !mobs.has_effect(index) {
            let _ = mobs.give(index);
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
    flower.mana >= COST
        && LiveMobs::scan(host, level, pos, RANGE, healable, &DOSE)
            .is_some_and(|mut mobs| regenerate(flower, &mut mobs))
}

/// One functional flower under its ground and floating ids, which share a block entity type.
pub(super) struct GroundAndFloating {
    path: &'static str,
    blocks: [FunctionalBlock; 2],
}

impl GroundAndFloating {
    pub(super) fn new(
        path: &'static str,
        name: &'static str,
        colour: u32,
        max_mana: i32,
        accepts_redstone: bool,
        act: Act,
    ) -> Self {
        let ids = variant::ids(path, false);
        Self {
            path,
            blocks: array::from_fn(|i| {
                FunctionalBlock::new(ids[i], name, colour, max_mana, accepts_redstone, act)
            }),
        }
    }

    pub(super) fn register(&'static self, r: &mut dyn Registrar) {
        for block in &self.blocks {
            let _ = block.key.set(r.block_key(block.id));
            let _ = block.pool_item.set(r.item_key(pool::ID));
        }
        let ty = r
            .block_entity_type(self.path)
            .blocks(variant::ids(self.path, false))
            .build();
        // The part reads only what both blocks share: the cap, the redstone rule and the tick.
        let _ = r.block_entity_part(&ty, FunctionalPart(&self.blocks[0]));
    }

    fn at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<&FunctionalBlock> {
        self.blocks
            .iter()
            .find(|block| block.holds(host, level, pos))
    }

    pub(super) fn readout(
        &self,
        host: &dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
    ) -> Option<String> {
        self.at(host, level, pos)?.readout(host, level, pos)
    }

    #[cfg(test)]
    pub(super) fn ids(&self) -> [&'static str; 2] {
        [self.blocks[0].id, self.blocks[1].id]
    }
}

impl BindableBlock for GroundAndFloating {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        self.at(host, level, pos).is_some()
    }

    fn can_select(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3], player: u128) -> bool {
        self.blocks[0].can_select(host, level, pos, player)
    }

    fn bind_to(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        target: [i32; 3],
    ) -> bool {
        self.blocks[0].bind_to(host, level, pos, target)
    }
}

impl WandHudBlock for GroundAndFloating {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        self.at(host, level, pos).is_some()
    }

    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        if let Some(block) = self.at(host, level, pos) {
            block.draw(host, draw, level, pos, data);
        }
    }
}

/// The `MobEffectInstance` a flower gives; its particles and icon always show.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Dose {
    pub(super) effect: &'static str,
    pub(super) duration: i32,
    pub(super) amplifier: i32,
    pub(super) ambient: bool,
}

/// The mobs in a flower's box, as its tick sees them.
pub(super) trait Patients {
    fn count(&self) -> usize;

    fn has_effect(&self, index: usize) -> bool;

    /// `addEffect`: whether the mob took it.
    fn give(&mut self, index: usize) -> bool;
}

pub(super) struct LiveMobs<'a> {
    host: &'a mut dyn ServerHost,
    mobs: Vec<EntityRef>,
    effect: ActiveEffect,
}

impl<'a> LiveMobs<'a> {
    /// The mobs `select` takes from the box `pos - range` to `pos + range + 1`.
    pub(super) fn scan(
        host: &'a mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        range: i32,
        select: fn(&dyn ServerHost, EntityRef) -> bool,
        dose: &Dose,
    ) -> Option<Self> {
        let key = host.effect_key(dose.effect)?;
        let effect =
            ActiveEffect::new(key, dose.duration, dose.amplifier, dose.ambient, true, true);
        let mobs = bellethorn::mobs_in_range(host, level, pos, range, |h, e| select(&*h, e));
        Some(Self { host, mobs, effect })
    }
}

impl Patients for LiveMobs<'_> {
    fn count(&self) -> usize {
        self.mobs.len()
    }

    fn has_effect(&self, index: usize) -> bool {
        self.host
            .living(self.mobs[index])
            .is_some_and(|living| living.effect(&*self.host, self.effect.id).is_some())
    }

    fn give(&mut self, index: usize) -> bool {
        self.host
            .living(self.mobs[index])
            .is_some_and(|living| living.add_effect(self.host, &self.effect))
    }
}

/// Mobs that hold or refuse the effect by index, recording each one it was offered.
#[cfg(test)]
pub(super) struct Ward {
    pub(super) holding: Vec<bool>,
    pub(super) refusing: Vec<usize>,
    pub(super) offered: Vec<usize>,
}

#[cfg(test)]
impl Ward {
    pub(super) fn of(count: usize) -> Self {
        Self {
            holding: vec![false; count],
            refusing: Vec::new(),
            offered: Vec::new(),
        }
    }
}

#[cfg(test)]
impl Patients for Ward {
    fn count(&self) -> usize {
        self.holding.len()
    }

    fn has_effect(&self, index: usize) -> bool {
        self.holding[index]
    }

    fn give(&mut self, index: usize) -> bool {
        self.offered.push(index);
        !self.refusing.contains(&index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flower(mana: i32) -> FunctionalFlower {
        FunctionalFlower {
            mana,
            max_mana: MAX_MANA,
            ..FunctionalFlower::default()
        }
    }

    #[test]
    fn the_constants_and_ids_are_the_jars() {
        assert_eq!((COLOUR, MAX_MANA, COST, RANGE), (16_776_960, 900, 120, 2));
        assert_eq!(
            DOSE,
            Dose {
                effect: "minecraft:regeneration",
                duration: 59,
                amplifier: 2,
                ambient: true,
            }
        );
        assert_eq!(
            FLOWER.ids(),
            ["botania:fallen_kanade", "botania:floating_fallen_kanade"]
        );
    }

    #[test]
    fn only_living_players_out_of_spectator_and_tamed_animals_are_healed() {
        assert!(can_heal(true, Some(false), None));
        assert!(can_heal(true, None, Some(true)));
        assert!(!can_heal(true, Some(true), None));
        assert!(!can_heal(true, None, Some(false)));
        assert!(!can_heal(true, None, None));
        assert!(!can_heal(false, Some(false), None));
        assert!(!can_heal(false, None, Some(true)));
    }

    #[test]
    fn each_mob_without_regeneration_costs_one_dose_while_the_mana_lasts() {
        let mut saved = flower(300);
        let mut ward = Ward::of(4);
        ward.holding[0] = true;
        assert!(regenerate(&mut saved, &mut ward));
        assert_eq!(ward.offered, [1, 2]);
        assert_eq!(saved.mana, 60);
    }

    #[test]
    fn a_refused_dose_is_still_paid_for() {
        let mut saved = flower(120);
        let mut ward = Ward::of(1);
        ward.refusing = vec![0];
        assert!(regenerate(&mut saved, &mut ward));
        assert_eq!(saved.mana, 0);
    }

    #[test]
    fn nothing_happens_below_the_cost_or_when_everyone_already_has_it() {
        let mut ward = Ward::of(1);
        let mut poor = flower(119);
        assert!(!regenerate(&mut poor, &mut ward));
        assert_eq!((poor.mana, ward.offered.len()), (119, 0));
        ward.holding[0] = true;
        let mut full = flower(900);
        assert!(!regenerate(&mut full, &mut ward));
        assert_eq!((full.mana, ward.offered.len()), (900, 0));
    }
}
