//! Shulk Me Not (s9.md §2.6; lane s9-gen-b).
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockPart, Compound,
    EntityRef, EntityTypeKey, GameEventContext, Host, LevelRef, LivingRef, MobCategory,
    ParticleKey, ParticleOptions, Registrar, RegistrationContext, ServerHost, SoundSource, Tag,
};

use super::gourmaryllis::{FlowerWand, centre, run_tick};
use super::spectrolus::VariantHud;
use crate::client::hud::WandHudBlock;
use crate::content::flowers::{GeneratingFlower, flower_readout, variant};
use crate::content::wand::BindableBlock;
use crate::mana::{ManaBlock, ManaReceiver};
use crate::module::BotaniaModule;
use crate::state::compound;

pub const ID: &str = "botania:shulk_me_not";
const FLOATING_ID: &str = "botania:floating_shulk_me_not";
const TYPE: &str = "shulk_me_not";
const NAME: &str = "Shulk Me Not";
const HUD_COLOUR: u32 = 8_476_056;
pub const MAX_MANA: i32 = 75_000;

const RANGE: i32 = 8;
const SOUND: &str = "botania:shulk_me_not";
const BLOCK_ACTIVATE: &str = "minecraft:block_activate";
const LEVITATION: &str = "minecraft:levitation";

static FLOATING: ManaBlock = ManaBlock::new(FLOATING_ID, "Floating Shulk Me Not", load);
pub static BLOCK: ManaBlock = ManaBlock::new(ID, NAME, load).with_sibling(&FLOATING);
static WAND: FlowerWand = FlowerWand {
    block: &BLOCK,
    colour: HUD_COLOUR,
};
static HUD: VariantHud = VariantHud {
    ground: &BLOCK,
    floating: &FLOATING,
    colour: HUD_COLOUR,
};
static SHULKER: OnceLock<EntityTypeKey> = OnceLock::new();
static EXPLOSION: OnceLock<ParticleKey> = OnceLock::new();
static PORTAL: OnceLock<ParticleKey> = OnceLock::new();

fn load(nbt: &Compound) -> Box<dyn ManaReceiver> {
    Box::new(read(nbt))
}

/// A saved Shulk Me Not: nothing beyond the generating-flower base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedShulkMeNot {
    pub flower: GeneratingFlower,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedShulkMeNot {
    SavedShulkMeNot {
        flower: GeneratingFlower::read(nbt, MAX_MANA),
    }
}

#[must_use]
pub fn fields(saved: &SavedShulkMeNot) -> Vec<(&'static str, Tag)> {
    saved.flower.fields()
}

impl ManaReceiver for SavedShulkMeNot {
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
        let extra = format!("range {RANGE}");
        let flower = &self.flower;
        flower_readout(
            NAME,
            pos,
            flower.mana,
            MAX_MANA,
            flower.binding,
            &extra,
            time,
        )
    }
}

/// One meal fills the whole buffer, so only an empty flower hunts.
fn hungry(flower: &GeneratingFlower) -> bool {
    flower.mana == 0
}

/// Strictly within 8 of the flower block's corner (`Shulk:55–65`).
fn near(pos: [i32; 3], at: [f64; 3]) -> bool {
    let squared: f64 = (0..3)
        .map(|i| at[i] - f64::from(pos[i]))
        .map(|d| d * d)
        .sum();
    squared < f64::from(RANGE * RANGE)
}

/// Upstream's `instanceof Enemy`, read as the type's spawn category.
fn is_enemy(category: MobCategory) -> bool {
    category == MobCategory::Monster
}

/// A live entity strictly in range.
fn in_reach(host: &dyn Host, entity: EntityRef, pos: [i32; 3]) -> bool {
    entity.is_alive(host) == Some(true) && entity.position(host).is_some_and(|at| near(pos, at))
}

fn shulkers(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Vec<EntityRef> {
    let mut found = Vec::new();
    let Some(kind) = SHULKER.get() else {
        return found;
    };
    let min = pos.map(|c| f64::from(c - RANGE));
    let max = pos.map(|c| f64::from(c + RANGE + 1));
    let _ = level.visit_entities_in(host, min, max, &mut |entity| {
        if entity.kind(host).as_ref() == Some(kind) {
            found.push(entity);
        }
        std::ops::ControlFlow::Continue(())
    });
    found
}

/// The levitating monster `shulker` is after, when both are in reach.
fn victim(host: &dyn Host, shulker: EntityRef, pos: [i32; 3]) -> Option<LivingRef> {
    if !in_reach(host, shulker, pos) {
        return None;
    }
    let target = host.mob(shulker)?.target(host)?;
    let levitation = host.effect_key(LEVITATION)?;
    let entity = target.entity();
    (entity.classification(host).is_some_and(is_enemy)
        && in_reach(host, entity, pos)
        && target.effect(host, levitation).is_some())
    .then_some(target)
}

/// Where a vanished entity's burst goes: its position and `[width, height]`.
fn body(host: &dyn Host, entity: EntityRef) -> Option<([f64; 3], [f64; 2])> {
    Some((entity.position(host)?, entity.dimensions(host)?))
}

fn bang(host: &mut dyn ServerHost, level: LevelRef, at: [f64; 3]) {
    level.play_sound(host, SOUND, at, SoundSource::Blocks, 10.0, 1.0, None);
}

/// Three bangs, an explosion cloud on each body and portal sparks on the flower (`Shulk:69–84`).
fn burst(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    bodies: [Option<([f64; 3], [f64; 2])>; 2],
) {
    bang(host, level, centre(pos));
    for (at, [width, height]) in bodies.into_iter().flatten() {
        bang(host, level, at);
        if let Some(particle) = EXPLOSION.get() {
            let middle = [at[0], at[1] + height / 2.0, at[2]];
            let spread = [width, height, width];
            let options = ParticleOptions::simple(*particle);
            level.send_particles(host, &options, None, middle, spread, 0.05, 100);
        }
    }
    if let Some(particle) = PORTAL.get() {
        let options = ParticleOptions::simple(*particle);
        level.send_particles(host, &options, None, centre(pos), [0.0; 3], 0.6, 40);
    }
    level.game_event(
        host,
        BLOCK_ACTIVATE,
        centre(pos),
        GameEventContext::default(),
    );
}

impl SavedShulkMeNot {
    /// One server tick (`Shulk:43–89`); answers whether to sync.
    fn tick(&mut self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
        let mut sync = self.flower.tick_binding(&*host, level, pos);
        sync |= self.flower.empty_into_collector(host, level) > 0;
        if !hungry(&self.flower) {
            return sync;
        }
        for shulker in shulkers(&*host, level, pos) {
            if !hungry(&self.flower) {
                break;
            }
            let Some(target) = victim(&*host, shulker, pos) else {
                continue;
            };
            let target = target.entity();
            let bodies = [body(&*host, target), body(&*host, shulker)];
            if !target.discard(host) {
                continue;
            }
            shulker.discard(host);
            burst(host, level, pos, bodies);
            self.flower.add_mana(MAX_MANA);
            sync = true;
        }
        sync
    }
}

pub struct ShulkMeNotModule;

impl BotaniaModule for ShulkMeNotModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&WAND)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&HUD)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let ty = r
            .block_entity_type(TYPE)
            .blocks(variant::ids(TYPE, false))
            .build();
        let _ = r.block_entity_part(&ty, ShulkMeNotPart);
        let _ = SHULKER.set(r.entity_type_key("minecraft:shulker"));
        let _ = EXPLOSION.set(r.particle_key("minecraft:explosion"));
        let _ = PORTAL.set(r.particle_key("minecraft:portal"));
    }
}

struct ShulkMeNotPart;

#[mod_api::sunrise_part]
impl BlockPart for ShulkMeNotPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for ShulkMeNotPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        run_tick(event, read, fields, SavedShulkMeNot::tick);
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(compound(read(event.entity.nbt()).flower.update_fields()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_registers_the_ground_and_floating_blocks() {
        assert_eq!(variant::ids(TYPE, false), [ID, FLOATING_ID]);
    }

    #[test]
    fn only_an_empty_flower_has_room_for_a_meal() {
        let mut flower = read(&Compound::new()).flower;
        assert!(hungry(&flower));
        flower.add_mana(MAX_MANA);
        assert_eq!(flower.mana, 75_000);
        assert!(!hungry(&flower));
        flower.mana = 1;
        assert!(!hungry(&flower));
    }

    #[test]
    fn the_reach_is_strictly_under_eight_from_the_corner() {
        let pos = [10, 64, -3];
        assert!(near(pos, [17.9, 64.0, -3.0]));
        assert!(!near(pos, [18.0, 64.0, -3.0]));
        assert!(near(pos, [2.1, 64.0, -3.0]));
        assert!(!near(pos, [2.0, 64.0, -3.0]));
        assert!(!near(pos, [16.0, 70.0, -3.0]));
    }

    #[test]
    fn only_monsters_are_enemies() {
        assert!(is_enemy(MobCategory::Monster));
        for other in [
            MobCategory::Creature,
            MobCategory::Misc,
            MobCategory::Ambient,
        ] {
            assert!(!is_enemy(other));
        }
    }

    #[test]
    fn the_saved_flower_round_trips_and_reads_out_its_range() {
        let mut saved = read(&Compound::new());
        saved.flower.mana = MAX_MANA;
        saved.flower.binding = Some([1, 2, 3]);
        saved.flower.ticks_existed = 9;
        assert_eq!(read(&compound(fields(&saved))), saved);
        assert_eq!(
            saved.readout([0, 64, 0], 7),
            "Shulk Me Not at [0, 64, 0]: 75000/75000 mana, binding [1, 2, 3], range 8, t=7"
        );
    }
}
