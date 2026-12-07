//! The Wand of the Forest (`WandOfTheForestItem`): binding, wand clicks and block rotation (s4.md §1; lane s4-wand).
use mod_api::{BlockHit, Host, LevelRef, ServerHost};

use crate::module::BotaniaModule;

/// `botania:twig_wand`.
pub const ID: &str = "botania:twig_wand";

/// A block the wand can select and bind (upstream's `WandBindable`), acting on its saved block entity.
pub trait BindableBlock: Sync {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool;

    /// `canSelect`: always true for flowers and spreaders.
    fn can_select(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3], player: u128) -> bool;

    /// `bindTo`: bind the block at `pos` to `target`; answers whether it took.
    fn bind_to(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        target: [i32; 3],
    ) -> bool;
}

/// A block that answers a wand click (upstream's `Wandable`), acting on its saved block entity.
pub trait WandableBlock: Sync {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool;

    /// `onUsedByWand`: `player` is `None` for a dispenser (cut); answers Success (true) or Fail.
    fn on_used_by_wand(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        player: Option<u128>,
        sneaking: bool,
        hit: BlockHit,
    ) -> bool;
}

/// The bindable block at `pos`, among the content modules'.
#[must_use]
pub fn bindable_at(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
) -> Option<&'static dyn BindableBlock> {
    crate::content::MODULES
        .iter()
        .filter_map(|module| module.bindable())
        .find(|block| block.is_at(host, level, pos))
}

/// The wandable block at `pos`, among the content modules'.
#[must_use]
pub fn wandable_at(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
) -> Option<&'static dyn WandableBlock> {
    crate::content::MODULES
        .iter()
        .filter_map(|module| module.wandable())
        .find(|block| block.is_at(host, level, pos))
}

/// The wand item, its component, model property, tint source and clicks. Stub: s4-wand.
pub struct WandModule;

impl BotaniaModule for WandModule {}
