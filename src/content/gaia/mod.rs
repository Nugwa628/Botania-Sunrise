//! The Gaia Guardian, its ritual, AI, combat, entities and head (docs/slices/s10.md §1.2, §2–3, §4.3).
pub mod ai;
pub mod combat;
pub mod guardian;
pub mod head;
pub mod landmine;
pub mod missile;
pub mod ritual;

/// A live Gaia Guardian's arena anchor and mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arena {
    pub source: [i32; 3],
    pub hard: bool,
}
