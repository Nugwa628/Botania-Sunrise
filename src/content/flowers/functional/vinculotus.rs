//! Vinculotus (`VinculotusBlockEntity`; s9.md §3.18; lane s9-mob): pulls Enderman teleports to itself.
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use mod_api::{
    DimensionKey, EnderEntityTeleportEvent, EntityJoinLevelEvent, EntityRef, EntityResidency, Flow,
    Host, LevelRef, LevelTickPostEvent, LoopContext, Registrar, RegistrationContext, ServerHost,
};

use super::{FunctionalBlock, FunctionalPart, with_range};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::{FunctionalFlower, variant};
use crate::content::particles::math_random;
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;

/// `BotaniaFlowerBlocks.VINCULOTUS`.
pub const ID: &str = "botania:vinculotus";
const TYPE: &str = "vinculotus";
const NAME: &str = "Vinculotus";
/// `VinculotusBlockEntity.getColor` (680017).
const COLOUR: u32 = 0x0A_6051;
const MAX_MANA: i32 = 500;
/// `onEndermanTeleport`'s cost; a flower must hold more than this.
const COST: i32 = 50;
/// `TARGET_RANGE`: the destination is within this of the flower's `(0.5, 1.5, 0.5)` point.
const RANGE: f32 = 64.0;
/// The enderman lands within this of the flower's point on x and z.
const SCATTER: f64 = 1.2;
/// The only kind `EntityTeleportEvent.EnderEntity` is applied to; a shulker's teleport is left alone.
const ENDERMAN: &str = "minecraft:enderman";
/// A flower that has not ticked for this many game ticks no longer counts.
const STALE_AFTER: i64 = 2;

static BLOCK: FunctionalBlock = FunctionalBlock::new(ID, NAME, COLOUR, MAX_MANA, true, tick);
/// `VinculotusBlockEntity.existingFlowers`, and the level each enderman is in (the teleport event names no level, G3).
static INDEX: Mutex<Index<DimensionKey, EntityRef>> = Mutex::new(Index::new());

pub struct VinculotusModule;

impl BotaniaModule for VinculotusModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&BLOCK)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&BLOCK)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let line = BLOCK.readout(host, level, pos)?;
        Some(with_range(&line, RANGE))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let floating = r
            .block_entity_type(&format!("floating_{TYPE}"))
            .blocks(&variant::ids(ID, false)[1..])
            .build();
        let _ = r.block_entity_part(&floating, FunctionalPart(&BLOCK));
    }

    fn entity_join_level(
        &self,
        host: &mut dyn ServerHost,
        event: &mut EntityJoinLevelEvent<'_>,
    ) -> Flow {
        if event.kind == ENDERMAN
            && let Some(level) = event.subject.level(&*host)
        {
            lock().place(event.subject.id().get(), level.dimension(), event.subject);
        }
        Flow::Continue
    }

    /// Drops the flowers that stopped ticking and the endermen that left the level.
    fn level_tick_post(&self, host: &mut dyn ServerHost, event: &mut LevelTickPostEvent) {
        let dimension = event.level.dimension();
        let now = event.level.game_time(&*host).unwrap_or(0);
        let host: &dyn Host = &*host;
        let mut index = lock();
        index.drop_stale(dimension, now);
        index.drop_gone(dimension, |entity| {
            matches!(entity.residency(host), EntityResidency::Gone)
        });
    }

    /// `VinculotusBlockEntity.onEndermanTeleport`, with its 50 mana queued for the flower's next tick (D7).
    fn ender_entity_teleport(
        &self,
        _: &dyn LoopContext,
        event: &mut EnderEntityTeleportEvent<'_>,
    ) -> Flow {
        if event.kind == ENDERMAN
            && let Some(landing) = lock().redirect(event.entity, *event.target, &mut math_random)
        {
            *event.target = landing;
        }
        Flow::Continue
    }
}

fn lock() -> MutexGuard<'static, Index<DimensionKey, EntityRef>> {
    INDEX.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One flower as the last tick saw it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Flower<D> {
    dimension: D,
    pos: [i32; 3],
    mana: i32,
    redstone_signal: i32,
    seen: i64,
    /// Mana an enderman has taken that the flower has not yet paid.
    charge: i32,
}

impl<D> Flower<D> {
    /// `getEffectivePos` + `(0.5, 1.5, 0.5)`.
    fn anchor(&self) -> [f64; 3] {
        [
            f64::from(self.pos[0]) + 0.5,
            f64::from(self.pos[1]) + 1.5,
            f64::from(self.pos[2]) + 0.5,
        ]
    }

    /// `redstoneSignal <= 0 && getMana() > COST`, with what other endermen have already taken.
    fn can_pay(&self) -> bool {
        self.redstone_signal <= 0 && self.mana - self.charge > COST
    }
}

/// `MathHelper.pointDistanceSpace` as a float.
fn distance(a: [f64; 3], b: [f64; 3]) -> f32 {
    let squares: f64 = (0..3).map(|axis| (a[axis] - b[axis]).powi(2)).sum();
    squares.sqrt() as f32
}

/// The flowers and the endermen's levels, written by the flowers' ticks and the join hook, read by the teleport hook.
struct Index<D, H> {
    flowers: Vec<Flower<D>>,
    endermen: BTreeMap<u32, (D, H)>,
}

impl<D: Copy + Eq, H: Copy> Index<D, H> {
    const fn new() -> Self {
        Self {
            flowers: Vec::new(),
            endermen: BTreeMap::new(),
        }
    }

    /// An enderman joined `dimension`; a move to another level replaces its entry.
    fn place(&mut self, enderman: u32, dimension: D, handle: H) {
        self.endermen.insert(enderman, (dimension, handle));
    }

    /// The flower's tick: its current state, with any charge already queued kept until [`Self::take_charge`].
    fn refresh(&mut self, dimension: D, pos: [i32; 3], mana: i32, redstone_signal: i32, now: i64) {
        let entry = self
            .flowers
            .iter_mut()
            .find(|f| f.dimension == dimension && f.pos == pos);
        match entry {
            Some(flower) => {
                flower.mana = mana;
                flower.redstone_signal = redstone_signal;
                flower.seen = now;
            }
            None => self.flowers.push(Flower {
                dimension,
                pos,
                mana,
                redstone_signal,
                seen: now,
                charge: 0,
            }),
        }
    }

    /// What endermen have taken from the flower since its last tick.
    fn take_charge(&mut self, dimension: D, pos: [i32; 3]) -> i32 {
        self.flowers
            .iter_mut()
            .find(|f| f.dimension == dimension && f.pos == pos)
            .map_or(0, |flower| std::mem::take(&mut flower.charge))
    }

    fn drop_stale(&mut self, dimension: D, now: i64) {
        self.flowers
            .retain(|f| f.dimension != dimension || f.seen >= now - STALE_AFTER);
    }

    fn drop_gone(&mut self, dimension: D, mut gone: impl FnMut(H) -> bool) {
        self.endermen
            .retain(|_, (level, handle)| *level != dimension || !gone(*handle));
    }

    /// Where the enderman lands on a flower of its level within [`RANGE`] of `destination`, which then owes [`COST`].
    fn redirect(
        &mut self,
        enderman: u32,
        destination: [f64; 3],
        random: &mut dyn FnMut() -> f64,
    ) -> Option<[f64; 3]> {
        let (dimension, _) = *self.endermen.get(&enderman)?;
        let candidates: Vec<usize> = self
            .flowers
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                f.dimension == dimension && f.can_pay() && distance(f.anchor(), destination) < RANGE
            })
            .map(|(at, _)| at)
            .collect();
        let last = candidates.len().checked_sub(1)?;
        let chosen = candidates[((random() * candidates.len() as f64) as usize).min(last)];
        let flower = &mut self.flowers[chosen];
        flower.charge += COST;
        let [x, y, z] = flower.anchor();
        let mut scatter = || random() * 2.0 * SCATTER - SCATTER;
        Some([x + scatter(), y, z + scatter()])
    }
}

/// `VinculotusBlockEntity.tickFlower`: lists the flower and pays what endermen have taken since the last tick.
fn tick(
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    let dimension = level.dimension();
    let now = level.game_time(&*host).unwrap_or(0);
    let mut index = lock();
    let charge = index.take_charge(dimension, pos);
    flower.add_mana(-charge);
    index.refresh(dimension, pos, flower.mana, flower.redstone_signal, now);
    charge > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    type Test = Index<u8, u32>;

    /// The point of a flower at `[0, 64, 0]`.
    const NEAR: [f64; 3] = [0.5, 65.5, 0.5];

    fn index_with(flowers: &[(u8, [i32; 3], i32)]) -> Test {
        let mut index = Test::new();
        for &(dimension, pos, mana) in flowers {
            index.refresh(dimension, pos, mana, 0, 100);
        }
        index
    }

    fn always(value: f64) -> impl FnMut() -> f64 {
        move || value
    }

    #[test]
    fn the_enderman_lands_on_the_flower() {
        let mut index = index_with(&[(0, [10, 64, -4], 500)]);
        index.place(7, 0, 7);
        let landing = index
            .redirect(7, [30.0, 70.0, 20.0], &mut always(0.5))
            .unwrap();
        assert_eq!(landing, [10.5, 65.5, -3.5]);
    }

    #[test]
    fn the_landing_scatters_by_up_to_one_and_a_fifth_on_x_and_z() {
        let mut index = index_with(&[(0, [0, 64, 0], 500)]);
        index.place(1, 0, 1);
        let low = index.redirect(1, NEAR, &mut always(0.0)).unwrap();
        assert!((low[0] - (0.5 - 1.2)).abs() < 1e-9 && (low[2] - (0.5 - 1.2)).abs() < 1e-9);
        assert_eq!(low[1], 65.5);
        let mut index = index_with(&[(0, [0, 64, 0], 500)]);
        index.place(1, 0, 1);
        let high = index.redirect(1, NEAR, &mut always(1.0)).unwrap();
        assert!((high[0] - (0.5 + 1.2)).abs() < 1e-9);
    }

    #[test]
    fn an_unknown_enderman_is_not_redirected() {
        let mut index = index_with(&[(0, [0, 64, 0], 500)]);
        assert_eq!(index.redirect(3, NEAR, &mut always(0.5)), None);
    }

    #[test]
    fn only_a_flower_of_the_endermans_level_counts() {
        let mut index = index_with(&[(1, [0, 64, 0], 500)]);
        index.place(5, 0, 5);
        assert_eq!(index.redirect(5, NEAR, &mut always(0.5)), None);
        index.place(5, 1, 5);
        assert!(index.redirect(5, NEAR, &mut always(0.5)).is_some());
    }

    #[test]
    fn the_destination_must_be_within_sixty_four_of_the_flower() {
        let mut index = index_with(&[(0, [0, 64, 0], 500)]);
        index.place(1, 0, 1);
        assert!(
            index
                .redirect(1, [63.5, 65.5, 0.5], &mut always(0.5))
                .is_some()
        );
        let mut index = index_with(&[(0, [0, 64, 0], 500)]);
        index.place(1, 0, 1);
        assert_eq!(index.redirect(1, [64.5, 65.5, 0.5], &mut always(0.5)), None);
    }

    #[test]
    fn a_flower_needs_more_than_fifty_mana() {
        for (mana, ok) in [(50, false), (51, true), (500, true), (0, false)] {
            let mut index = index_with(&[(0, [0, 64, 0], mana)]);
            index.place(1, 0, 1);
            assert_eq!(
                index.redirect(1, NEAR, &mut always(0.5)).is_some(),
                ok,
                "{mana}"
            );
        }
    }

    #[test]
    fn a_powered_flower_is_ignored() {
        let mut index = Test::new();
        index.refresh(0, [0, 64, 0], 500, 3, 100);
        index.place(1, 0, 1);
        assert_eq!(index.redirect(1, NEAR, &mut always(0.5)), None);
    }

    #[test]
    fn the_charge_waits_for_the_flowers_next_tick() {
        let mut index = index_with(&[(0, [0, 64, 0], 90)]);
        index.place(1, 0, 1);
        index.place(2, 0, 2);
        assert!(index.redirect(1, NEAR, &mut always(0.5)).is_some());
        assert_eq!(
            index.redirect(2, NEAR, &mut always(0.5)),
            None,
            "90 - 50 is not above 50"
        );
        assert_eq!(index.take_charge(0, [0, 64, 0]), COST);
        assert_eq!(index.take_charge(0, [0, 64, 0]), 0);
    }

    #[test]
    fn a_refresh_keeps_a_queued_charge() {
        let mut index = index_with(&[(0, [0, 64, 0], 500)]);
        index.place(1, 0, 1);
        let _ = index.redirect(1, NEAR, &mut always(0.5));
        index.refresh(0, [0, 64, 0], 500, 0, 101);
        assert_eq!(index.take_charge(0, [0, 64, 0]), COST);
    }

    #[test]
    fn the_flower_is_picked_at_random() {
        let mut index = index_with(&[(0, [0, 64, 0], 500), (0, [10, 64, 0], 500)]);
        index.place(1, 0, 1);
        let first = index
            .redirect(1, [5.0, 65.0, 0.0], &mut always(0.0))
            .unwrap();
        assert!(first[0] < 5.0);
        let second = index
            .redirect(1, [5.0, 65.0, 0.0], &mut always(0.99))
            .unwrap();
        assert!(second[0] > 5.0);
        assert_eq!(index.take_charge(0, [0, 64, 0]), COST);
        assert_eq!(index.take_charge(0, [10, 64, 0]), COST);
    }

    #[test]
    fn a_roll_of_one_still_picks_the_last_flower() {
        let mut index = index_with(&[(0, [0, 64, 0], 500), (0, [10, 64, 0], 500)]);
        index.place(1, 0, 1);
        let landing = index
            .redirect(1, [5.0, 65.0, 0.0], &mut always(1.0))
            .unwrap();
        assert!(landing[0] > 5.0);
    }

    #[test]
    fn a_flower_that_stopped_ticking_is_dropped_with_its_level() {
        let mut index = index_with(&[(0, [0, 64, 0], 500), (1, [0, 64, 0], 500)]);
        index.refresh(0, [4, 64, 0], 500, 0, 110);
        index.drop_stale(0, 110);
        let kept: Vec<(u8, [i32; 3])> =
            index.flowers.iter().map(|f| (f.dimension, f.pos)).collect();
        assert_eq!(kept, [(1, [0, 64, 0]), (0, [4, 64, 0])]);
    }

    #[test]
    fn a_ticking_flower_is_not_stale() {
        let mut index = index_with(&[(0, [0, 64, 0], 500)]);
        index.drop_stale(0, 100 + STALE_AFTER);
        assert_eq!(index.flowers.len(), 1);
        index.drop_stale(0, 100 + STALE_AFTER + 1);
        assert!(index.flowers.is_empty());
    }

    #[test]
    fn an_enderman_that_left_the_level_is_forgotten() {
        let mut index = Test::new();
        index.place(1, 0, 11);
        index.place(2, 0, 22);
        index.place(3, 1, 33);
        index.drop_gone(0, |handle| handle == 11 || handle == 33);
        let kept: Vec<u32> = index.endermen.keys().copied().collect();
        assert_eq!(kept, [2, 3]);
    }

    #[test]
    fn an_enderman_that_changed_level_is_found_in_the_new_one() {
        let mut index = index_with(&[(1, [0, 64, 0], 500)]);
        index.place(9, 0, 9);
        assert_eq!(index.redirect(9, NEAR, &mut always(0.5)), None);
        index.place(9, 1, 9);
        assert!(index.redirect(9, NEAR, &mut always(0.5)).is_some());
    }

    #[test]
    fn the_distance_is_euclidean() {
        assert!((distance([0.0, 0.0, 0.0], [3.0, 4.0, 12.0]) - 13.0).abs() < 1e-6);
    }

    #[test]
    fn the_readout_has_the_slice_five_format() {
        let saved = FunctionalFlower {
            mana: 500,
            max_mana: MAX_MANA,
            binding: None,
            ticks_existed: 2,
            redstone_signal: 15,
        };
        assert_eq!(
            BLOCK.line(&saved, [1, 2, 3], 5),
            "Vinculotus at [1, 2, 3]: 500/500 mana, binding none, redstone 15, t=5"
        );
        assert_eq!(COLOUR, 680_017);
    }

    #[test]
    fn the_floating_id_follows_the_ground_one() {
        assert_eq!(
            variant::ids(ID, false),
            ["botania:vinculotus", "botania:floating_vinculotus"]
        );
    }
}
