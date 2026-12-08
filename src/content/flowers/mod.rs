//! The bindable-flower base (`BindableSpecialFlowerBlockEntity`, `GeneratingFlowerBlockEntity`; s4.md §1.4; lane s4-wand).
use mod_api::{Compound, Host, LevelRef, ServerHost, Tag};

use crate::content::{pool, spreader};
use crate::mana::ManaProvider;
use crate::state::{self, KEY_MANA, compound, key, read_int};

pub mod functional;
pub mod generating;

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
    /// Java's `int` bit pattern: it wraps as upstream's counter does, keeping `== 1` and `% 2` exact.
    pub ticks_existed: u32,
}

impl GeneratingFlower {
    /// The saved flower; `ticksExisted` is 0 when absent (`Special:274–287`), and a slice-1 `age` is ignored.
    #[must_use]
    pub fn read(nbt: &Compound, max_mana: i32) -> Self {
        Self {
            mana: read_int(nbt, KEY_MANA).clamp(0, max_mana),
            max_mana,
            binding: read_pos(nbt, KEY_BINDING),
            ticks_existed: read_int(nbt, KEY_TICKS_EXISTED).cast_unsigned(),
        }
    }

    /// The fields [`Self::read`] reads; no `binding` key while unbound, as `writeBlockPos` is skipped for null.
    #[must_use]
    pub fn fields(&self) -> Vec<(&'static str, Tag)> {
        let mut fields = vec![
            (KEY_MANA, Tag::Int(self.mana)),
            (
                KEY_TICKS_EXISTED,
                Tag::Int(self.ticks_existed.cast_signed()),
            ),
        ];
        if let Some(pos) = self.binding {
            fields.push((KEY_BINDING, pos_tag(pos)));
        }
        fields
    }

    /// What clients get: [`Self::fields`] with `binding` always present (`{}` when unbound) so a merge clears it.
    #[must_use]
    pub fn update_fields(&self) -> Vec<(&'static str, Tag)> {
        let mut fields = self.fields();
        if self.binding.is_none() {
            fields.push((KEY_BINDING, Tag::Compound(Compound::new())));
        }
        fields
    }

    /// `commonTick`'s `ticksExisted++` and `Bindable.tickFlower` (`Bindable:66–82`): answers whether the binding changed.
    pub fn tick_binding(&mut self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        self.ticks_existed = self.ticks_existed.wrapping_add(1);
        if self.ticks_existed != 1
            || self
                .binding
                .is_some_and(|at| would_be_valid(host, level, pos, self.target(), at))
        {
            return false;
        }
        let closest = closest_target(host, level, pos, self.target());
        let changed = closest != self.binding;
        self.binding = closest;
        changed
    }

    /// `emptyManaIntoCollector` (`Gen:77–84`): everything that fits into the bound spreader, with no range check; answers the mana moved.
    pub fn empty_into_collector(&mut self, host: &mut dyn ServerHost, level: LevelRef) -> i32 {
        let Some(at) = self.binding else {
            return 0;
        };
        if self.mana <= 0
            || !level.is_loaded(&*host, at)
            || !holds_target(&*host, level, BindTarget::Collector, at)
        {
            return 0;
        }
        let moved = spreader::fill(host, level, at, self.mana);
        self.mana -= moved;
        moved
    }

    /// `addMana` (`Gen:119`): clamped to `[0, max_mana]`.
    pub fn add_mana(&mut self, n: i32) {
        self.mana = self.mana.saturating_add(n).clamp(0, self.max_mana);
    }
}

/// A functional flower's saved state (`FunctionalFlowerBlockEntity` + `SpecialFlowerBlockEntity.ticksExisted`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FunctionalFlower {
    pub mana: i32,
    pub max_mana: i32,
    pub binding: Option<[i32; 3]>,
    pub ticks_existed: u32,
    pub redstone_signal: i32,
}

impl FunctionalFlower {
    #[must_use]
    pub fn read(nbt: &Compound, max_mana: i32) -> Self {
        Self {
            mana: read_int(nbt, KEY_MANA).clamp(0, max_mana),
            max_mana,
            binding: read_pos(nbt, KEY_BINDING),
            ticks_existed: read_int(nbt, KEY_TICKS_EXISTED).cast_unsigned(),
            redstone_signal: 0,
        }
    }

    #[must_use]
    pub fn fields(&self) -> Vec<(&'static str, Tag)> {
        let mut fields = vec![
            (KEY_MANA, Tag::Int(self.mana)),
            (
                KEY_TICKS_EXISTED,
                Tag::Int(self.ticks_existed.cast_signed()),
            ),
        ];
        if let Some(pos) = self.binding {
            fields.push((KEY_BINDING, pos_tag(pos)));
        }
        fields
    }

    #[must_use]
    pub fn update_fields(&self) -> Vec<(&'static str, Tag)> {
        let mut fields = self.fields();
        if self.binding.is_none() {
            fields.push((KEY_BINDING, Tag::Compound(Compound::new())));
        }
        fields
    }

    pub fn write(&self, nbt: &mut Compound) {
        for (name, tag) in self.fields() {
            nbt.insert(key(name), tag);
        }
        if self.binding.is_none() {
            nbt.remove(&key(KEY_BINDING));
        }
    }

    /// `addMana` (`Func:107`): clamped to `[0, max_mana]`.
    pub fn add_mana(&mut self, n: i32) {
        self.mana = self.mana.saturating_add(n).clamp(0, self.max_mana);
    }

    /// `drawManaFromPool` (`Func:90–96`): draw all needed mana from the bound pool at once; answers what was drawn.
    pub fn draw_mana_from_pool(&mut self, host: &mut dyn ServerHost, level: LevelRef) -> i32 {
        let Some(at) = self.binding else {
            return 0;
        };
        let room = self.max_mana.saturating_sub(self.mana).max(0);
        if room <= 0
            || !level.is_loaded(&*host, at)
            || !holds_target(&*host, level, BindTarget::Pool, at)
        {
            return 0;
        }
        let Some(nbt) = host
            .block_entity(level, at)
            .and_then(|entity| entity.data(&*host))
        else {
            return 0;
        };
        let mut pool = pool::read(&nbt);
        let taken = pool.extract(room);
        if taken > 0 && state::merge_data(host, level, at, state::mana_field(pool.pool.mana)) {
            self.add_mana(taken);
            return taken;
        }
        0
    }

    /// `FunctionalFlowerBlockEntity.tickFlower` base (`Func:52–60`): tick counter, tick-1 bind (Pool, 10), draw, redstone; answers whether to sync.
    pub fn tick_base(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        accepts_redstone: bool,
    ) -> bool {
        self.ticks_existed = self.ticks_existed.wrapping_add(1);
        let mut sync = false;
        if self.ticks_existed == 1
            && !self
                .binding
                .is_some_and(|at| would_be_valid(&*host, level, pos, self.target(), at))
        {
            let closest = closest_target(&*host, level, pos, self.target());
            sync = closest != self.binding;
            self.binding = closest;
        }
        sync |= self.draw_mana_from_pool(host, level) > 0;
        self.redstone_signal = if accepts_redstone {
            level.best_neighbor_signal(&*host, pos).unwrap_or(0)
        } else {
            0
        };
        sync
    }
}

impl Bindable for FunctionalFlower {
    fn binding(&self) -> Option<[i32; 3]> {
        self.binding
    }

    fn set_binding(&mut self, pos: Option<[i32; 3]>) {
        self.binding = pos;
    }

    fn target(&self) -> BindTarget {
        BindTarget::Pool
    }
}

/// Shared `/botania info` readout format for slice 5 flowers (s5.md §9.1).
#[must_use]
pub fn flower_readout(
    name: &str,
    pos: [i32; 3],
    mana: i32,
    max: i32,
    binding: Option<[i32; 3]>,
    extra: &str,
    time: i64,
) -> String {
    let binding = binding.map_or_else(|| "none".to_owned(), |at| format!("{at:?}"));
    if extra.is_empty() {
        format!("{name} at {pos:?}: {mana}/{max} mana, binding {binding}, t={time}")
    } else {
        format!("{name} at {pos:?}: {mana}/{max} mana, binding {binding}, {extra}, t={time}")
    }
}

/// `NbtUtils.readBlockPos`: `{X, Y, Z}`, or the int array later versions write.
#[must_use]
pub fn read_pos(nbt: &Compound, name: &str) -> Option<[i32; 3]> {
    match nbt.get(&key(name))? {
        Tag::Compound(pos) => {
            let mut out = [0; 3];
            for (slot, axis) in out.iter_mut().zip(["X", "Y", "Z"]) {
                let Some(Tag::Int(value)) = pos.get(&key(axis)) else {
                    return None;
                };
                *slot = *value;
            }
            Some(out)
        }
        Tag::IntArray(ints) if ints.len() == 3 => Some([ints[0], ints[1], ints[2]]),
        _ => None,
    }
}

/// `NbtUtils.writeBlockPos` (1.20.1): `{X, Y, Z}`.
#[must_use]
pub fn pos_tag(pos: [i32; 3]) -> Tag {
    Tag::Compound(compound(vec![
        ("X", Tag::Int(pos[0])),
        ("Y", Tag::Int(pos[1])),
        ("Z", Tag::Int(pos[2])),
    ]))
}

/// `Bindable.bindTo` (`Bindable:145–147`, `:97–105`): bind the flower at `flower` to `to` if valid, saved and synced.
pub fn bind_to(
    host: &mut dyn ServerHost,
    level: LevelRef,
    flower: [i32; 3],
    target: BindTarget,
    to: [i32; 3],
) -> bool {
    if !would_be_valid(&*host, level, flower, target, to) {
        return false;
    }
    let mut data = Compound::new();
    data.insert(key(KEY_BINDING), pos_tag(to));
    state::merge_data(host, level, flower, data);
    if let Some(entity) = host.block_entity(level, flower) {
        let _ = entity.sync(host);
    }
    true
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

    #[test]
    fn functional_flower_round_trips_and_clamps_mana() {
        let mut flower = FunctionalFlower {
            mana: 40,
            max_mana: 100,
            binding: Some([2, 64, -5]),
            ticks_existed: 17,
            redstone_signal: 12,
        };
        assert_eq!(flower.target(), BindTarget::Pool);
        assert_eq!(flower.radius(), 10);

        let mut nbt = Compound::new();
        flower.write(&mut nbt);
        let loaded = FunctionalFlower::read(&nbt, 100);
        assert_eq!(loaded.mana, 40);
        assert_eq!(loaded.binding, Some([2, 64, -5]));
        assert_eq!(loaded.ticks_existed, 17);
        assert_eq!(loaded.redstone_signal, 0);

        flower.add_mana(200);
        assert_eq!(flower.mana, 100);
        flower.add_mana(-500);
        assert_eq!(flower.mana, 0);

        flower.set_binding(None);
        flower.write(&mut nbt);
        assert!(nbt.get(&key(KEY_BINDING)).is_none());
        assert_eq!(FunctionalFlower::read(&nbt, 100).binding, None);
        assert!(
            flower
                .update_fields()
                .contains(&(KEY_BINDING, Tag::Compound(Compound::new())))
        );
    }

    #[test]
    fn generating_flower_add_mana_clamps_to_bounds() {
        let mut flower = GeneratingFlower {
            mana: 100,
            max_mana: 150,
            binding: None,
            ticks_existed: 0,
        };
        flower.add_mana(80);
        assert_eq!(flower.mana, 150);
        flower.add_mana(-300);
        assert_eq!(flower.mana, 0);
    }

    #[test]
    fn flower_readout_matches_s5_format() {
        assert_eq!(
            flower_readout(
                "Hydroangeas",
                [1, 64, -3],
                12,
                150,
                Some([3, 64, -3]),
                "burn 40, cooldown 0, decay 5",
                99
            ),
            "Hydroangeas at [1, 64, -3]: 12/150 mana, binding [3, 64, -3], burn 40, cooldown 0, decay 5, t=99"
        );
        assert_eq!(
            flower_readout("Kekimurus", [0, 64, 0], 0, 9001, None, "", 7),
            "Kekimurus at [0, 64, 0]: 0/9001 mana, binding none, t=7"
        );
    }
}
