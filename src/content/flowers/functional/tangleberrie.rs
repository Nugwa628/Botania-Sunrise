//! Tangleberrie and Jiyuulia (`TangleberrieBlockEntity`, `JiyuuliaBlockEntity`; s9.md §3.16; lane s9-movers).
use std::ops::ControlFlow;

use mod_api::{
    ClientHost, Compound, DrawContext, EntityRef, Host, LevelRef, Registrar, RegistrationContext,
    ServerHost,
};

use super::FunctionalBlock;
use crate::client::hud::WandHudBlock;
use crate::content::flowers::FunctionalFlower;
use crate::content::flowers::variant::{self, Variant};
use crate::content::particles::{SPARKLE, SparkleData, math_random};
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;

const MAX_MANA: i32 = 20;
/// `Tangle:73`: one mana every this many ticks while the flower holds any.
const COST_PERIOD: i32 = 4;
const TANGLEBERRIE_COLOUR: u32 = 4_946_300;
const JIYUULIA_COLOUR: u32 = 12_425_930;
/// `Entity.canChangeDimensions` is false for these (`Tangle:56`), so the flower leaves them alone.
const BOSSES: [&str; 2] = ["minecraft:ender_dragon", "minecraft:wither"];

/// A flower of this module and its variant: Tangleberrie is index 0..4, Jiyuulia 4..8, each in `variant::ids` order.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spec {
    repels: bool,
    petite: bool,
}

impl Spec {
    const fn of(index: usize) -> Self {
        Self {
            repels: index >= 4,
            petite: variant_at(index).is_petite(),
        }
    }

    /// `getRange`: Tangleberrie 7 (petite 3), Jiyuulia 8 (petite 3).
    const fn range(self) -> f64 {
        match (self.repels, self.petite) {
            (_, true) => 3.0,
            (false, false) => 7.0,
            (true, false) => 8.0,
        }
    }

    /// `getMaxDistance`: Tangleberrie 6 (petite 2), Jiyuulia 0.
    const fn max_distance(self) -> f64 {
        match (self.repels, self.petite) {
            (true, _) => 0.0,
            (false, true) => 2.0,
            (false, false) => 6.0,
        }
    }

    /// `getMotionVelocity`: `max(speed / 2, 0.05)`; Jiyuulia flips and doubles it.
    fn velocity(self, speed: f32) -> f32 {
        let base = (speed / 2.0).max(0.05);
        if self.repels { -base * 2.0 } else { base }
    }
}

/// The variant of [`BLOCKS`]'s `index`-th entry.
const fn variant_at(index: usize) -> Variant {
    match index % 4 {
        0 => Variant::Normal,
        1 => Variant::Floating,
        2 => Variant::Petite,
        _ => Variant::FloatingPetite,
    }
}

/// `MathHelper.pointDistanceSpace`: the distance as a float.
fn distance(a: [f64; 3], b: [f64; 3]) -> f32 {
    let sum: f64 = (0..3).map(|i| (a[i] - b[i]) * (a[i] - b[i])).sum();
    sum.sqrt() as f32
}

/// The distance band the flower acts on (`Tangle:51–52`).
fn in_ring(spec: Spec, distance: f32) -> bool {
    f64::from(distance) > spec.max_distance() && f64::from(distance) < spec.range()
}

/// `MathHelper.setEntityMotionFromVector`: toward `target` from the entity's centre, normalised past one block, times `factor`.
fn motion_toward(target: [f64; 3], feet: [f64; 3], height: f32, factor: f32) -> [f64; 3] {
    let centre = [feet[0], feet[1] + f64::from(height / 2.0), feet[2]];
    let mut delta = [0, 1, 2].map(|i| target[i] - centre[i]);
    let length = delta.iter().map(|c| c * c).sum::<f64>().sqrt();
    if length > 1.0 {
        delta = delta.map(|c| c / length);
    }
    delta.map(|c| c * f64::from(factor))
}

/// The query box (`Tangle:34–40`): the flower's centre ± range, one block further on the high side.
fn search_box(centre: [f64; 3], range: f64) -> ([f64; 3], [f64; 3]) {
    (centre.map(|c| c - range), centre.map(|c| c + range + 1.0))
}

/// `ticksExisted % 4 == 0` after the base tick's increment (`Tangle:73`).
const fn pays(ticks_existed: u32) -> bool {
    ticks_existed.cast_signed() % COST_PERIOD == 0
}

/// `tickFlower` for flower `K` of [`BLOCKS`].
fn act<const K: usize>(
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    if flower.mana <= 0 {
        return false;
    }
    let spec = Spec::of(K);
    let origin = variant::effective_pos(pos, variant_at(K));
    let centre = origin.map(|c| f64::from(c) + 0.5);
    let (min, max) = search_box(centre, spec.range());
    let mut found: Vec<EntityRef> = Vec::new();
    let _ = level.visit_entities_in(&*host, min, max, &mut |entity| {
        found.push(entity);
        ControlFlow::Continue(())
    });
    for entity in found {
        pull(host, level, entity, centre, spec);
    }
    if pays(flower.ticks_existed) {
        flower.add_mana(-1);
        return true;
    }
    false
}

/// One living non-player in the box: inside the ring it is given the flower's motion and may shed a sparkle.
fn pull(
    host: &mut dyn ServerHost,
    level: LevelRef,
    entity: EntityRef,
    centre: [f64; 3],
    spec: Spec,
) {
    let Some(living) = host.living(entity) else {
        return;
    };
    if living.player(&*host).is_some() || is_boss(&*host, entity) {
        return;
    }
    let (Some(feet), Some([width, height])) = (entity.position(&*host), entity.dimensions(&*host))
    else {
        return;
    };
    if !in_ring(spec, distance(centre, feet)) {
        return;
    }
    let speed = living
        .attribute_value(&*host, "minecraft:movement_speed")
        .unwrap_or(0.0) as f32;
    let motion = motion_toward(centre, feet, height as f32, spec.velocity(speed));
    if entity.set_delta_movement(host, motion).is_ok() {
        let _ = entity.sync_velocity(host);
    }
    if level.with_random(host, |random| random.next_int_bound(3)) != Some(0) {
        return;
    }
    let Some(sparkle) = SPARKLE.get() else {
        return;
    };
    let options = sparkle.options(SparkleData {
        size: 1.0,
        r: 0.5,
        g: 0.5,
        b: 0.5,
        m: 3,
    });
    let at = [
        feet[0] + math_random() * width,
        feet[1] + math_random() * height,
        feet[2] + math_random() * width,
    ];
    let _ = level.send_particles(host, &options, None, at, [0.0; 3], 0.0, 0);
}

fn is_boss(host: &dyn ServerHost, entity: EntityRef) -> bool {
    super::hopperhock::shared::entity_id(host, entity)
        .is_some_and(|id| BOSSES.contains(&id.as_str()))
}

macro_rules! flower {
    ($k:literal, $id:literal, $name:literal, $colour:expr) => {
        FunctionalBlock::new($id, $name, $colour, MAX_MANA, false, act::<$k>)
    };
}

/// Tangleberrie, then Jiyuulia, each as ground, floating, petite and floating petite (`variant::ids` order).
static BLOCKS: [FunctionalBlock; 8] = [
    flower!(
        0,
        "botania:tangleberrie",
        "Tangleberrie",
        TANGLEBERRIE_COLOUR
    ),
    flower!(
        1,
        "botania:floating_tangleberrie",
        "Floating Tangleberrie",
        TANGLEBERRIE_COLOUR
    ),
    flower!(
        2,
        "botania:tangleberrie_chibi",
        "Tangleberrie Petite",
        TANGLEBERRIE_COLOUR
    ),
    flower!(
        3,
        "botania:floating_tangleberrie_chibi",
        "Floating Tangleberrie Petite",
        TANGLEBERRIE_COLOUR
    ),
    flower!(4, "botania:jiyuulia", "Jiyuulia", JIYUULIA_COLOUR),
    flower!(
        5,
        "botania:floating_jiyuulia",
        "Floating Jiyuulia",
        JIYUULIA_COLOUR
    ),
    flower!(
        6,
        "botania:jiyuulia_chibi",
        "Jiyuulia Petite",
        JIYUULIA_COLOUR
    ),
    flower!(
        7,
        "botania:floating_jiyuulia_chibi",
        "Floating Jiyuulia Petite",
        JIYUULIA_COLOUR
    ),
];

static GROUP: Group = Group::new(&BLOCKS);

/// Several [`FunctionalBlock`]s a module answers for as one: the wand, the HUD and `/botania info` ask each in turn.
pub(super) struct Group {
    blocks: &'static [FunctionalBlock],
}

impl Group {
    pub(super) const fn new(blocks: &'static [FunctionalBlock]) -> Self {
        Self { blocks }
    }

    /// Registers the block of each id in `ids`.
    pub(super) fn register(&'static self, r: &mut dyn Registrar, ids: &[&str]) {
        for block in self.blocks.iter().filter(|block| ids.contains(&block.id)) {
            block.register(r);
        }
    }

    pub(super) fn block_at(
        &self,
        host: &dyn Host,
        level: LevelRef,
        pos: [i32; 3],
    ) -> Option<&FunctionalBlock> {
        self.blocks
            .iter()
            .find(|block| block.holds(host, level, pos))
    }
}

impl BindableBlock for Group {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        self.block_at(host, level, pos).is_some()
    }

    fn can_select(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3], player: u128) -> bool {
        self.block_at(host, level, pos)
            .is_some_and(|block| BindableBlock::can_select(block, host, level, pos, player))
    }

    fn bind_to(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        target: [i32; 3],
    ) -> bool {
        self.block_at(&*host, level, pos)
            .is_some_and(|block| BindableBlock::bind_to(block, host, level, pos, target))
    }
}

impl WandHudBlock for Group {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        self.block_at(host, level, pos).is_some()
    }

    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        if let Some(block) = self.block_at(host, level, pos) {
            WandHudBlock::draw(block, host, draw, level, pos, data);
        }
    }
}

pub struct TangleberrieModule;

impl BotaniaModule for TangleberrieModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&GROUP)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&GROUP)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let index = BLOCKS
            .iter()
            .position(|block| block.holds(host, level, pos))?;
        let line = BLOCKS[index].readout(host, level, pos)?;
        Some(with_range(&line, Spec::of(index)))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        GROUP.register(r, variant::ids("tangleberrie", true));
        GROUP.register(r, variant::ids("jiyuulia", true));
    }
}

/// Puts `range` before the trailing `t=` of a [`flower_readout`] line.
fn with_range(line: &str, spec: Spec) -> String {
    match line.rsplit_once(", t=") {
        Some((head, time)) => format!("{head}, range {}, t={time}", spec.range()),
        None => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::flowers::flower_readout;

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
    fn the_ranges_are_the_jars() {
        let ranges: Vec<(f64, f64)> = (0..8)
            .map(|k| (Spec::of(k).range(), Spec::of(k).max_distance()))
            .collect();
        assert_eq!(
            ranges,
            [
                (7.0, 6.0),
                (7.0, 6.0),
                (3.0, 2.0),
                (3.0, 2.0),
                (8.0, 0.0),
                (8.0, 0.0),
                (3.0, 0.0),
                (3.0, 0.0),
            ]
        );
    }

    #[test]
    fn only_jiyuulia_repels() {
        assert!((0..4).all(|k| !Spec::of(k).repels));
        assert!((4..8).all(|k| Spec::of(k).repels));
        assert!([2, 3, 6, 7].iter().all(|k| Spec::of(*k).petite));
        assert!([0, 1, 4, 5].iter().all(|k| !Spec::of(*k).petite));
    }

    #[test]
    fn the_blocks_are_the_variant_ids_in_order() {
        let mut ids: Vec<&str> = variant::ids("tangleberrie", true).to_vec();
        ids.extend(variant::ids("jiyuulia", true));
        let held: Vec<&str> = BLOCKS.iter().map(|block| block.id).collect();
        assert_eq!(held, ids);
        for (index, id) in ids.iter().enumerate() {
            let (_, v) = variant::variant_of(id).expect("a flower id");
            assert_eq!(Spec::of(index).petite, v.is_petite(), "{id}");
            assert_eq!(variant_at(index), v, "{id}");
        }
    }

    #[test]
    fn the_flowers_hold_twenty_mana_and_ignore_redstone() {
        assert!(BLOCKS.iter().all(|block| block.max_mana == 20));
        assert!(BLOCKS.iter().all(|block| !block.accepts_redstone));
        assert_eq!(BLOCKS[0].colour, 4_946_300);
        assert_eq!(BLOCKS[4].colour, 12_425_930);
    }

    #[test]
    fn velocity_is_half_the_speed_with_a_floor() {
        let pull = Spec::of(0);
        assert_eq!(pull.velocity(0.4), 0.2);
        assert_eq!(pull.velocity(0.0), 0.05);
        assert_eq!(pull.velocity(0.05), 0.05);
        assert_eq!(pull.velocity(-1.0), 0.05);
    }

    #[test]
    fn jiyuulia_flips_and_doubles_the_velocity() {
        let push = Spec::of(4);
        assert_eq!(push.velocity(0.4), -0.4);
        assert_eq!(push.velocity(0.0), -0.1);
    }

    #[test]
    fn tangleberrie_acts_between_max_distance_and_range() {
        let spec = Spec::of(0);
        assert!(!in_ring(spec, 6.0));
        assert!(in_ring(spec, 6.01));
        assert!(in_ring(spec, 6.99));
        assert!(!in_ring(spec, 7.0));
        let petite = Spec::of(2);
        assert!(!in_ring(petite, 2.0));
        assert!(in_ring(petite, 2.5));
        assert!(!in_ring(petite, 3.0));
    }

    #[test]
    fn jiyuulia_acts_on_everything_inside_its_range() {
        let spec = Spec::of(4);
        assert!(!in_ring(spec, 0.0));
        assert!(in_ring(spec, 0.01));
        assert!(in_ring(spec, 7.99));
        assert!(!in_ring(spec, 8.0));
    }

    #[test]
    fn the_distance_is_measured_from_the_flower_centre_to_the_entity_feet() {
        assert_eq!(distance([0.5, 64.5, 0.5], [3.5, 64.5, 4.5]), 5.0);
        assert_eq!(distance([1.0, 2.0, 3.0], [1.0, 2.0, 3.0]), 0.0);
    }

    #[test]
    fn a_far_entity_gets_a_unit_vector_times_the_factor() {
        let motion = motion_toward([0.5, 64.5, 0.5], [6.5, 64.0, 0.5], 1.0, 0.2);
        // The entity centre is 64.5, level with the flower.
        assert!((motion[0] + 0.2).abs() < 1e-7);
        assert!(motion[1].abs() < 1e-12);
        assert!(motion[2].abs() < 1e-12);
    }

    #[test]
    fn a_near_entity_keeps_the_short_vector() {
        let motion = motion_toward([0.5, 64.5, 0.5], [0.5, 64.0, 0.0], 1.0, 1.0);
        assert!((motion[0]).abs() < 1e-12);
        assert!((motion[1]).abs() < 1e-12);
        assert!((motion[2] - 0.5).abs() < 1e-12);
    }

    #[test]
    fn a_negative_factor_pushes_away() {
        let motion = motion_toward([0.0, 0.0, 0.0], [0.0, -3.0, 4.0], 0.0, -0.1);
        assert!(motion[0].abs() < 1e-12);
        assert!((motion[1] + 0.06).abs() < 1e-7);
        assert!((motion[2] - 0.08).abs() < 1e-7);
    }

    #[test]
    fn the_search_box_runs_one_block_further_on_the_high_side() {
        let (min, max) = search_box([10.5, 64.5, -3.5], 7.0);
        assert_eq!(min, [3.5, 57.5, -10.5]);
        assert_eq!(max, [18.5, 72.5, 4.5]);
    }

    #[test]
    fn one_mana_is_paid_every_fourth_tick() {
        let paying: Vec<u32> = (1..=9).filter(|t| pays(*t)).collect();
        assert_eq!(paying, [4, 8]);
        assert!(pays(0));
        assert!(!pays(u32::MAX));
    }

    #[test]
    fn the_range_is_added_to_the_slice_five_readout() {
        let mut saved = flower(12, 3);
        saved.binding = Some([2, 64, 0]);
        let line = BLOCKS[0].line(&saved, [0, 64, 0], 9);
        assert_eq!(
            with_range(&line, Spec::of(0)),
            "Tangleberrie at [0, 64, 0]: 12/20 mana, binding [2, 64, 0], redstone 0, range 7, t=9"
        );
        assert_eq!(
            with_range(
                &flower_readout("Jiyuulia Petite", [0, 64, 0], 0, 20, None, "redstone 0", 1),
                Spec::of(6)
            ),
            "Jiyuulia Petite at [0, 64, 0]: 0/20 mana, binding none, redstone 0, range 3, t=1"
        );
    }
}
