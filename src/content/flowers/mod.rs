//! The bindable-flower base (`BindableSpecialFlowerBlockEntity`, `GeneratingFlowerBlockEntity`; s4.md §1.4; lane s4-wand).
use mod_api::{Host, LevelRef};

use crate::content::{pool, spreader};

/// Slice 5's generating flowers (s5 cut fills it).
pub mod generating {}

/// Slice 5's functional flowers (s5 cut fills it).
pub mod functional {}

/// Upstream's saved keys.
pub const KEY_BINDING: &str = "binding";
pub const KEY_TICKS_EXISTED: &str = "ticksExisted";

/// What a flower binds to: a generating flower to a mana collector (a spreader), a functional one to a pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindTarget {
    Collector,
    Pool,
}

impl BindTarget {
    /// `getBindingRadius`: `LINK_RANGE` 6 for generating flowers (`Gen:65`), 10 for functional ones (`Func:78`).
    #[must_use]
    pub const fn radius(self) -> i32 {
        match self {
            Self::Collector => 6,
            Self::Pool => 10,
        }
    }
}

/// A flower's saved binding, as upstream's `BindableSpecialFlowerBlockEntity` holds it.
pub trait Bindable {
    fn binding(&self) -> Option<[i32; 3]>;

    fn set_binding(&mut self, pos: Option<[i32; 3]>);

    fn target(&self) -> BindTarget;

    fn radius(&self) -> i32 {
        self.target().radius()
    }
}

/// A generating flower's saved state (`GeneratingFlowerBlockEntity` + `SpecialFlowerBlockEntity.ticksExisted`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GeneratingFlower {
    pub mana: i32,
    pub max_mana: i32,
    pub binding: Option<[i32; 3]>,
    pub ticks_existed: u32,
}

impl Bindable for GeneratingFlower {
    fn binding(&self) -> Option<[i32; 3]> {
        self.binding
    }

    fn set_binding(&mut self, pos: Option<[i32; 3]>) {
        self.binding = pos;
    }

    fn target(&self) -> BindTarget {
        BindTarget::Collector
    }
}

/// `MathHelper.distSqr` against `getBindingRadius()²` (`Bindable:121–124`): block positions, no centre offset.
#[must_use]
pub fn within_radius(flower: [i32; 3], pos: [i32; 3], target: BindTarget) -> bool {
    let squared: i128 = (0..3)
        .map(|i| i128::from(pos[i]) - i128::from(flower[i]))
        .map(|d| d * d)
        .sum();
    let radius = i128::from(target.radius());
    squared <= radius * radius
}

/// Whether `pos` holds a block of `target`'s kind (`findBindCandidateAt`).
fn holds_target(host: &dyn Host, level: LevelRef, target: BindTarget, pos: [i32; 3]) -> bool {
    match target {
        BindTarget::Collector => spreader::BLOCK.is_at(host, level, pos),
        BindTarget::Pool => pool::BLOCK.is_at(host, level, pos),
    }
}

/// `wouldBeValidBinding` (`Bindable:121–124`): `pos` is loaded, within the target's radius of `flower` and holds a target.
#[must_use]
pub fn would_be_valid(
    host: &dyn Host,
    level: LevelRef,
    flower: [i32; 3],
    target: BindTarget,
    pos: [i32; 3],
) -> bool {
    level.is_loaded(host, pos)
        && within_radius(flower, pos, target)
        && holds_target(host, level, target, pos)
}

/// The cells within `target`'s radius of `flower`, x fastest, then y, then z.
fn candidates(flower: [i32; 3], target: BindTarget) -> impl Iterator<Item = [i32; 3]> {
    let r = target.radius();
    let [fx, fy, fz] = flower;
    (fz - r..=fz + r)
        .flat_map(move |z| {
            (fy - r..=fy + r).flat_map(move |y| (fx - r..=fx + r).map(move |x| [x, y, z]))
        })
        .filter(move |pos| within_radius(flower, *pos, target))
}

/// The nearest of `found` to `flower` by squared distance; the first found wins a tie (`Net:81–93`).
#[must_use]
pub fn nearest(flower: [i32; 3], found: impl IntoIterator<Item = [i32; 3]>) -> Option<[i32; 3]> {
    let mut best: Option<(i128, [i32; 3])> = None;
    for pos in found {
        let squared: i128 = (0..3)
            .map(|i| i128::from(pos[i]) - i128::from(flower[i]))
            .map(|d| d * d)
            .sum();
        if best.is_none_or(|(best, _)| squared < best) {
            best = Some((squared, pos));
        }
    }
    best.map(|(_, pos)| pos)
}

/// `findClosestTarget` (`Gen:71–73`, `Func:84–86`): the nearest loaded target within the radius; the first found wins a tie.
#[must_use]
pub fn closest_target(
    host: &dyn Host,
    level: LevelRef,
    flower: [i32; 3],
    target: BindTarget,
) -> Option<[i32; 3]> {
    nearest(
        flower,
        candidates(flower, target)
            .filter(|pos| level.is_loaded(host, *pos) && holds_target(host, level, target, *pos)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_generating_flower_reaches_six_blocks_and_no_further() {
        let flower = [10, 64, -3];
        let at = |d: [i32; 3]| [flower[0] + d[0], flower[1] + d[1], flower[2] + d[2]];
        assert!(within_radius(flower, at([6, 0, 0]), BindTarget::Collector));
        assert!(within_radius(flower, at([0, -6, 0]), BindTarget::Collector));
        assert!(within_radius(flower, at([3, 4, 0]), BindTarget::Collector));
        assert!(!within_radius(flower, at([7, 0, 0]), BindTarget::Collector));
        assert!(!within_radius(flower, at([6, 1, 0]), BindTarget::Collector));
        assert!(!within_radius(flower, at([4, 4, 3]), BindTarget::Collector));
    }

    #[test]
    fn a_functional_flower_reaches_ten() {
        let flower = [0, 0, 0];
        assert!(within_radius(flower, [10, 0, 0], BindTarget::Pool));
        assert!(within_radius(flower, [6, 8, 0], BindTarget::Pool));
        assert!(!within_radius(flower, [6, 8, 1], BindTarget::Pool));
        assert!(!within_radius(flower, [7, 0, 0], BindTarget::Collector));
    }

    #[test]
    fn far_coordinates_do_not_overflow() {
        let flower = [i32::MAX, 0, i32::MIN];
        assert!(!within_radius(
            flower,
            [i32::MIN, 0, i32::MAX],
            BindTarget::Collector
        ));
        assert!(within_radius(
            flower,
            [i32::MAX - 6, 0, i32::MIN],
            BindTarget::Collector
        ));
    }

    #[test]
    fn the_candidates_are_the_ball_of_the_radius() {
        let count = candidates([0, 64, 0], BindTarget::Collector).count();
        let expected = (-6..=6i32)
            .flat_map(|x| {
                (-6..=6i32).flat_map(move |y| (-6..=6i32).map(move |z| x * x + y * y + z * z))
            })
            .filter(|d| *d <= 36)
            .count();
        assert_eq!(count, expected);
        assert!(
            candidates([0, 64, 0], BindTarget::Collector).all(|p| within_radius(
                [0, 64, 0],
                p,
                BindTarget::Collector
            ))
        );
    }

    #[test]
    fn the_nearest_wins_and_the_first_found_breaks_a_tie() {
        let flower = [0, 64, 0];
        assert_eq!(nearest(flower, []), None);
        assert_eq!(nearest(flower, [[4, 64, 0], [0, 66, 0]]), Some([0, 66, 0]));
        assert_eq!(nearest(flower, [[0, 64, 2], [2, 64, 0]]), Some([0, 64, 2]));
    }
}
