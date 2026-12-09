//! Functional flowers (s5.md §3, s9.md §3) and the shared `FunctionalBlock` / `FunctionalPart`.
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockKey, BlockPart,
    ClientHost, Compound, DrawContext, Host, ItemKey, LevelRef, Registrar, ServerHost, Tag,
};

use crate::client::hud::WandHudBlock;
use crate::content::flowers::{
    self, Bindable, FunctionalFlower, KEY_BINDING, KEY_TICKS_EXISTED, flower_readout,
};
use crate::content::pool;
use crate::content::wand::BindableBlock;
use crate::mana::hud;
use crate::state::{KEY_MANA, compound, key};

pub mod agricarnation;
pub mod bellethorn;
pub mod bergamute;
pub mod bubbell;
pub mod clayconia;
pub mod daffomill;
pub mod exoflame;
pub mod fallen_kanade;
pub mod heisei_dream;
pub mod hopperhock;
pub mod hyacidus;
pub mod jaded_amaranthus;
pub mod labellia;
pub mod loonium;
pub mod manastar;
pub mod medumone;
pub mod orechid;
pub mod pollidisiac;
pub mod rannuncarpus;
pub mod solegnolia;
pub mod spectranthemum;
pub mod tangleberrie;
pub mod tigerseye;
pub mod vinculotus;

/// A functional flower's own `tickFlower`, run after the base; answers whether to sync.
pub(crate) type Act = fn(&mut FunctionalFlower, &mut dyn ServerHost, LevelRef, [i32; 3]) -> bool;

/// One functional flower block: its tick, saved data, `/botania info` line, wand binding and wand HUD.
pub(crate) struct FunctionalBlock {
    id: &'static str,
    name: &'static str,
    colour: u32,
    max_mana: i32,
    accepts_redstone: bool,
    act: Act,
    key: OnceLock<BlockKey>,
    pool_item: OnceLock<ItemKey>,
}

impl FunctionalBlock {
    pub(crate) const fn new(
        id: &'static str,
        name: &'static str,
        colour: u32,
        max_mana: i32,
        accepts_redstone: bool,
        act: Act,
    ) -> Self {
        Self {
            id,
            name,
            colour,
            max_mana,
            accepts_redstone,
            act,
            key: OnceLock::new(),
            pool_item: OnceLock::new(),
        }
    }

    pub(crate) fn register(&'static self, r: &mut dyn Registrar) {
        let _ = self.key.set(r.block_key(self.id));
        let _ = self.pool_item.set(r.item_key(pool::ID));
        let path = self.id.split_once(':').map_or(self.id, |(_, path)| path);
        let ty = r.block_entity_type(path).blocks(&[self.id]).build();
        let _ = r.block_entity_part(&ty, FunctionalPart(self));
    }

    fn holds(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        level
            .block(host, pos)
            .is_some_and(|found| self.key.get() == Some(&found))
    }

    /// The `/botania info` line, with the signal the next tick will read.
    pub(crate) fn readout(
        &self,
        host: &dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
    ) -> Option<String> {
        if !self.holds(host, level, pos) {
            return None;
        }
        let nbt = host.block_entity(level, pos)?.data(host)?;
        let mut flower = FunctionalFlower::read(&nbt, self.max_mana);
        if self.accepts_redstone {
            flower.redstone_signal = level.best_neighbor_signal(host, pos).unwrap_or(0);
        }
        Some(self.line(&flower, pos, level.game_time(host).unwrap_or(0)))
    }

    pub(crate) fn line(&self, flower: &FunctionalFlower, pos: [i32; 3], time: i64) -> String {
        flower_readout(
            self.name,
            pos,
            flower.mana,
            self.max_mana,
            flower.binding,
            &format!("redstone {}", flower.redstone_signal),
            time,
        )
    }
}

/// Puts `range` before the trailing `t=` of a [`flower_readout`] line.
pub(crate) fn with_range(line: &str, range: impl std::fmt::Display) -> String {
    match line.rsplit_once(", t=") {
        Some((head, time)) => format!("{head}, range {range}, t={time}"),
        None => line.to_owned(),
    }
}

impl BindableBlock for FunctionalBlock {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        self.holds(host, level, pos)
    }

    /// `Bindable:140`: always.
    fn can_select(&self, _: &dyn Host, _: LevelRef, _: [i32; 3], _: u128) -> bool {
        true
    }

    fn bind_to(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        target: [i32; 3],
    ) -> bool {
        flowers::bind_to(host, level, pos, flowers::BindTarget::Pool, target)
    }
}

impl WandHudBlock for FunctionalBlock {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        self.holds(host, level, pos)
    }

    /// `BindableFlowerWandHud.renderHUD` with the mana pool as the icon (`Func:113`).
    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        if data.get(&key(KEY_MANA)).is_none() {
            return;
        }
        let flower = FunctionalFlower::read(data, self.max_mana);
        let name = hud::block_name(self.id);
        let [cx, cy] = hud::centre(draw);
        let left = (102.max(hud::width(draw, &name)) + 4) / 2;
        hud::hud_box(draw, [cx - left, cy + 8, cx + left + 20, cy + 30]);
        let valid = flower
            .binding
            .is_some_and(|at| flowers::would_be_valid(host, level, pos, flower.target(), at));
        hud::complex_mana_hud(
            draw,
            self.colour,
            flower.mana,
            self.max_mana,
            &name,
            self.pool_item.get().copied(),
            valid,
        );
    }
}

/// Every key [`FunctionalFlower::write`] owns, `None` for one the flower no longer holds.
fn saved(flower: &FunctionalFlower) -> [(&'static str, Option<Tag>); 3] {
    let mut nbt = Compound::new();
    flower.write(&mut nbt);
    [KEY_MANA, KEY_TICKS_EXISTED, KEY_BINDING].map(|name| (name, nbt.get(&key(name)).cloned()))
}

pub(crate) struct FunctionalPart(pub(crate) &'static FunctionalBlock);

#[mod_api::sunrise_part]
impl BlockPart for FunctionalPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for FunctionalPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let block = self.0;
        let Some((level, pos, mut flower)) = event.subject.with_view(|view| {
            let flower = FunctionalFlower::read(view.nbt(), block.max_mana);
            (view.level(), view.position(), flower)
        }) else {
            return;
        };
        let host = event.subject.host();
        let mut sync = flower.tick_base(host, level, pos, block.accepts_redstone);
        sync |= (block.act)(&mut flower, host, level, pos);
        let Some((handle, changed)) = event.subject.with_view(|mut view| {
            let mut changed = false;
            for (name, tag) in saved(&flower) {
                changed |= view.set_nbt(key(name), tag);
            }
            (view.handle(), changed)
        }) else {
            return;
        };
        if changed {
            let _ = handle.set_changed(event.subject.host());
        }
        if sync {
            let _ = handle.sync(event.subject.host());
        }
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let flower = FunctionalFlower::read(event.entity.nbt(), self.0.max_mana);
        let mut out = compound(flower.update_fields());
        if let Some(floating) = event
            .entity
            .nbt()
            .get(&key(crate::content::flowers::floating::KEY_FLOATING))
            .cloned()
        {
            out.insert(
                key(crate::content::flowers::floating::KEY_FLOATING),
                floating,
            );
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_binding_is_removed_from_the_saved_data() {
        let mut live = FunctionalFlower {
            mana: 40,
            max_mana: 100,
            binding: Some([2, 64, -5]),
            ticks_existed: 7,
            redstone_signal: 12,
        };
        let writes = saved(&live);
        assert_eq!(writes[0], (KEY_MANA, Some(Tag::Int(40))));
        assert_eq!(writes[1], (KEY_TICKS_EXISTED, Some(Tag::Int(7))));
        assert_eq!(
            writes[2],
            (KEY_BINDING, Some(flowers::pos_tag([2, 64, -5])))
        );
        live.binding = None;
        assert_eq!(saved(&live)[2], (KEY_BINDING, None));
    }
}
