//! The bindable-flower base (`BindableSpecialFlowerBlockEntity`, `GeneratingFlowerBlockEntity`; s4.md §1.4; lane s4-wand).
use mod_api::{Host, LevelRef};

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

/// `wouldBeValidBinding`: `pos` is loaded, within the target's radius of `flower` and holds a target. Stub: s4-wand.
#[must_use]
pub fn would_be_valid(
    host: &dyn Host,
    level: LevelRef,
    flower: [i32; 3],
    target: BindTarget,
    pos: [i32; 3],
) -> bool {
    let _ = (host, level, flower, target, pos);
    false
}

/// `findClosestTarget`: the nearest loaded target within the radius; the first found wins a tie. Stub: s4-wand.
#[must_use]
pub fn closest_target(
    host: &dyn Host,
    level: LevelRef,
    flower: [i32; 3],
    target: BindTarget,
) -> Option<[i32; 3]> {
    let _ = (host, level, flower, target);
    None
}
