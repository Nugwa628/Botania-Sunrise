//! Kekimurus (s5.md §2; lane s5-eaters).
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockKey, BlockPart,
    BlockUpdateFlags, Compound, LevelRef, Registrar, RegistrationContext, ServerHost, SoundSource,
    Tag,
};

use super::gourmaryllis::{FlowerWand, centre, run_tick};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::{GeneratingFlower, flower_readout};
use crate::content::particles::math_random;
use crate::content::wand::BindableBlock;
use crate::mana::{ManaBlock, ManaReceiver};
use crate::module::BotaniaModule;
use crate::state::{self, compound};

pub const ID: &str = "botania:kekimurus";
const FLOATING_ID: &str = "botania:floating_kekimurus";
const TYPE: &str = "kekimurus";
const NAME: &str = "Kekimurus";
const HUD_COLOUR: u32 = 0x93_5D28;
pub const MAX_MANA: i32 = 9001;

const RANGE: i32 = 5;
const MANA_PER_SLICE: i32 = 1800;
const EAT_INTERVAL: u32 = 80;
const LAST_BITES: i32 = 6;
const BITES: &str = "bites";
const EAT_SOUND: &str = "minecraft:entity.generic.eat";

static FLOATING_BLOCK: ManaBlock = ManaBlock::new(FLOATING_ID, NAME, |nbt| Box::new(read(nbt)));
pub static BLOCK: ManaBlock =
    ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt))).with_sibling(&FLOATING_BLOCK);
static WAND: FlowerWand = FlowerWand {
    block: &BLOCK,
    colour: HUD_COLOUR,
};
static CAKE: OnceLock<BlockKey> = OnceLock::new();

/// A saved Kekimurus: nothing beyond the generating-flower base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedKekimurus {
    pub flower: GeneratingFlower,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedKekimurus {
    SavedKekimurus {
        flower: GeneratingFlower::read(nbt, MAX_MANA),
    }
}

#[must_use]
pub fn fields(saved: &SavedKekimurus) -> Vec<(&'static str, Tag)> {
    saved.flower.fields()
}

impl ManaReceiver for SavedKekimurus {
    fn current_mana(&self) -> i32 {
        self.flower.mana
    }

    fn capacity(&self) -> i32 {
        MAX_MANA
    }

    fn receive(&mut self, mana: i32) -> i32 {
        let before = self.flower.mana;
        self.flower.add_mana(mana);
        self.flower.mana - before
    }

    fn readout(&self, pos: [i32; 3], time: i64) -> String {
        let flower = &self.flower;
        flower_readout(NAME, pos, flower.mana, MAX_MANA, flower.binding, "", time)
    }
}

impl SavedKekimurus {
    /// One server tick (`Keki:33–62`); answers whether to sync.
    fn tick(&mut self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
        let mut sync = self.flower.tick_binding(&*host, level, pos);
        sync |= self.flower.empty_into_collector(host, level) > 0;
        if hungry(&self.flower) && eat_slice(host, level, pos) {
            self.flower.add_mana(MANA_PER_SLICE);
            sync = true;
        }
        sync
    }
}

fn hungry(flower: &GeneratingFlower) -> bool {
    MAX_MANA - flower.mana >= MANA_PER_SLICE && flower.ticks_existed.is_multiple_of(EAT_INTERVAL)
}

/// The `bites` of a cake after one more; `None` when that bite finishes it.
fn next_bites(bites: i32) -> Option<i32> {
    (bites < LAST_BITES).then(|| bites + 1)
}

/// Upstream's scan order: x outermost, z innermost; the first cake found is bitten.
fn reach(pos: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    (-RANGE..=RANGE).flat_map(move |dx| {
        (-RANGE..=RANGE)
            .flat_map(move |dy| (-RANGE..=RANGE).map(move |dz| state::add(pos, [dx, dy, dz])))
    })
}

/// Bite the first cake in reach; false when there is none or the world refuses the write.
fn eat_slice(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
    let Some(cake) = CAKE.get() else {
        return false;
    };
    let Some(at) = reach(pos).find(|at| level.block(&*host, *at).as_ref() == Some(cake)) else {
        return false;
    };
    let Some(before) = level.block_state(&*host, at) else {
        return false;
    };
    let Some(bites) = level
        .block_property(&*host, at, BITES)
        .and_then(|bites| bites.parse().ok())
    else {
        return false;
    };
    let eaten = match next_bites(bites) {
        Some(next) => {
            let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS;
            level.set_block_property(host, at, BITES, &next.to_string(), flags) == Ok(true)
        }
        None => level.remove_block(host, at, false),
    };
    if eaten {
        level.block_break_effect(host, at, before);
        let pitch = 0.5 + math_random() as f32 * 0.5;
        let here = centre(pos);
        level.play_sound(host, EAT_SOUND, here, SoundSource::Blocks, 1.0, pitch, None);
    }
    eaten
}

pub struct KekimurusModule;

impl BotaniaModule for KekimurusModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&WAND)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&WAND)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let ty = r.block_entity_type(TYPE).blocks(&[ID, FLOATING_ID]).build();
        let _ = r.block_entity_part(&ty, KekimurusPart);
        let _ = CAKE.set(r.block_key("minecraft:cake"));
    }
}

struct KekimurusPart;

#[mod_api::sunrise_part]
impl BlockPart for KekimurusPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for KekimurusPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        run_tick(event, read, fields, SavedKekimurus::tick);
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(crate::content::flowers::floating::with_floating(
            event.entity.nbt(),
            compound(read(event.entity.nbt()).flower.update_fields()),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cake_gives_seven_slices() {
        let mut bites = 0;
        let mut slices = 1;
        while let Some(next) = next_bites(bites) {
            bites = next;
            slices += 1;
        }
        assert_eq!((bites, slices), (6, 7));
        assert_eq!(slices * MANA_PER_SLICE, 12_600);
    }

    #[test]
    fn it_eats_every_80_ticks_with_room_for_a_slice() {
        let mut flower = read(&Compound::new()).flower;
        flower.ticks_existed = 80;
        assert!(hungry(&flower));
        flower.ticks_existed = 81;
        assert!(!hungry(&flower));
        flower.ticks_existed = 160;
        flower.mana = MAX_MANA - MANA_PER_SLICE;
        assert!(hungry(&flower));
        flower.mana += 1;
        assert!(!hungry(&flower));
    }

    #[test]
    fn the_scan_runs_x_then_y_then_z() {
        let cells: Vec<_> = reach([0, 64, 0]).collect();
        assert_eq!(cells.len(), 11 * 11 * 11);
        assert_eq!(cells[0], [-5, 59, -5]);
        assert_eq!(cells[1], [-5, 59, -4]);
        assert_eq!(cells[11], [-5, 60, -5]);
        assert_eq!(cells[121], [-4, 59, -5]);
        assert_eq!(cells.last(), Some(&[5, 69, 5]));
    }

    #[test]
    fn the_saved_flower_round_trips() {
        let mut saved = read(&Compound::new());
        saved.flower.mana = 1800;
        saved.flower.binding = Some([1, 2, 3]);
        saved.flower.ticks_existed = 80;
        assert_eq!(read(&compound(fields(&saved))), saved);
    }

    #[test]
    fn the_readout_has_no_extra() {
        assert_eq!(
            read(&Compound::new()).readout([0, 64, 0], 7),
            "Kekimurus at [0, 64, 0]: 0/9001 mana, binding none, t=7"
        );
    }
}
