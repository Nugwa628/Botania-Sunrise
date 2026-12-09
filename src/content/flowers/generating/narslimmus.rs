//! Narslimmus (s9.md §2.2; lane s9-gen-a).
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockPart, Compound,
    EntityRef, EntityTypeKey, FinalizeSpawnEvent, Flow, Host, LevelRef, ParticleKey,
    ParticleOptions, Registrar, RegistrationContext, ServerHost, SpawnReason, Tag,
};

use super::gourmaryllis::{FlowerWand, run_tick};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::functional::bellethorn::mobs_in_range;
use crate::content::flowers::variant;
use crate::content::flowers::{GeneratingFlower, flower_readout};
use crate::content::particles::math_random;
use crate::content::wand::BindableBlock;
use crate::mana::{ManaBlock, ManaReceiver};
use crate::module::BotaniaModule;
use crate::state::{compound, key, whole_number};

pub const ID: &str = "botania:narslimmus";
const FLOATING_ID: &str = "botania:floating_narslimmus";
const FLOWER: &str = "narslimmus";
const NAME: &str = "Narslimmus";
const HUD_COLOUR: u32 = 7_455_603;

const RANGE: i32 = 2;
const EAT_INTERVAL: u32 = 5;
const MANA_BASE: i32 = 1200;
const MAX_SIZE_FOR_MANA: i32 = 4;
pub const MAX_MANA: i32 = mana_for_size(MAX_SIZE_FOR_MANA);
const EAT_BIG: &str = "botania:narslimmus_eat_big";
const EAT_SMALL: &str = "botania:narslimmus_eat_small";
const NATURAL_TAG: &str = "botania:narslimmus_natural";
const SLIMES: [&str; 2] = ["minecraft:slime", "minecraft:magma_cube"];

static FLOATING: ManaBlock = ManaBlock::new(FLOATING_ID, NAME, |nbt| Box::new(read(nbt)));
pub static BLOCK: ManaBlock =
    ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt))).with_sibling(&FLOATING);
static WAND: FlowerWand = FlowerWand {
    block: &BLOCK,
    colour: HUD_COLOUR,
};

static SLIME_KINDS: OnceLock<[EntityTypeKey; 2]> = OnceLock::new();
static SLIME_DRIP: OnceLock<ParticleKey> = OnceLock::new();

/// A saved Narslimmus: nothing beyond the generating-flower base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedNarslimmus {
    pub flower: GeneratingFlower,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedNarslimmus {
    SavedNarslimmus {
        flower: GeneratingFlower::read(nbt, MAX_MANA),
    }
}

#[must_use]
pub fn fields(saved: &SavedNarslimmus) -> Vec<(&'static str, Tag)> {
    saved.flower.fields()
}

impl ManaReceiver for SavedNarslimmus {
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
        let extra = format!("range {RANGE}");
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

impl SavedNarslimmus {
    /// One server tick (`Narslimmus:44–102`); answers whether to sync.
    fn tick(&mut self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
        let mut sync = self.flower.tick_binding(&*host, level, pos);
        sync |= self.flower.empty_into_collector(host, level) > 0;
        if !self.flower.ticks_existed.is_multiple_of(EAT_INTERVAL) {
            return sync;
        }
        let slimes = mobs_in_range(host, level, pos, RANGE, |host, entity| {
            is_slime(host, entity)
        });
        for slime in slimes {
            if let Some(size) = eat(host, level, slime) {
                self.flower.add_mana(mana_for_size(size));
                sync = true;
            }
        }
        sync
    }
}

/// `manaForSize`: `1200 * 2^min(size, 4)`.
const fn mana_for_size(size: i32) -> i32 {
    let size = if size < MAX_SIZE_FOR_MANA {
        size
    } else {
        MAX_SIZE_FOR_MANA
    };
    MANA_BASE * (1 << size)
}

/// `Slime.getSize`: the saved `Size` is one less (`Slime.addAdditionalSaveData`).
fn size_of(nbt: &Compound) -> i32 {
    let saved = nbt
        .get(&key("Size"))
        .and_then(whole_number)
        .unwrap_or(0)
        .clamp(0, i64::from(i32::MAX - 1));
    saved as i32 + 1
}

fn sound_for(size: i32) -> &'static str {
    if size > 1 { EAT_BIG } else { EAT_SMALL }
}

/// `8 * (int) Math.pow(2, size)` particles.
fn particle_count(size: i32) -> usize {
    8 * (1usize << size.clamp(0, 12) as u32)
}

/// One particle's offset from the slime's feet (`Narslimmus:101–126`): a ring of radius `size / 2`, shrunk by `0.5…1`.
fn particle_offset(size: i32, angle: f32, shrink: f32, rise: f32) -> [f64; 3] {
    let reach = size as f32 * 0.5 * shrink;
    [
        f64::from(angle.sin() * reach),
        f64::from(rise * reach),
        f64::from(angle.cos() * reach),
    ]
}

fn is_slime(host: &dyn Host, entity: EntityRef) -> bool {
    SLIME_KINDS
        .get()
        .is_some_and(|kinds| entity.kind(host).is_some_and(|kind| kinds.contains(&kind)))
}

/// Eat one natural slime: answers its size, or `None` when it is dead or not marked.
fn eat(host: &mut dyn ServerHost, level: LevelRef, slime: EntityRef) -> Option<i32> {
    if slime.is_alive(&*host) != Some(true)
        || !slime
            .tags(&*host)
            .is_some_and(|tags| tags.contains(NATURAL_TAG))
    {
        return None;
    }
    let size = size_of(&slime.nbt(host)?);
    let at = slime.position(&*host)?;
    let floor = slime
        .bounding_box(&*host)
        .map_or(at[1], |bounds| bounds[0][1]);
    slime.play_sound(host, sound_for(size), 1.0, 1.0);
    slime.discard(host);
    drip(host, level, [at[0], floor, at[2]], size);
    Some(size)
}

fn drip(host: &mut dyn ServerHost, level: LevelRef, feet: [f64; 3], size: i32) {
    let Some(particle) = SLIME_DRIP.get() else {
        return;
    };
    let positions: Vec<[f64; 3]> = (0..particle_count(size))
        .map(|_| {
            let angle = math_random() as f32 * std::f32::consts::PI * 2.0;
            let shrink = math_random() as f32 * 0.5 + 0.5;
            let offset = particle_offset(size, angle, shrink, math_random() as f32);
            std::array::from_fn(|axis| feet[axis] + offset[axis])
        })
        .collect();
    let options = ParticleOptions::simple(*particle);
    let _ = level.send_particles_batch(host, &options, None, &positions, [0.0; 3], 0.0, 0);
}

fn is_slime_kind(kind: &str) -> bool {
    SLIMES.contains(&kind)
}

/// `NaturalSpawnerMixin`: a slime that spawned by the level's own spawning in a slime chunk is marked.
fn marks_natural(kind: &str, reason: SpawnReason, slime_chunk: bool) -> bool {
    is_slime_kind(kind) && reason == SpawnReason::Natural && slime_chunk
}

/// The chunk a position is in (`new ChunkPos(BlockPos.containing(x, 0, z))`).
fn chunk_of(pos: [f64; 3]) -> [i32; 2] {
    [pos[0], pos[2]].map(|c| (c.floor() as i32) >> 4)
}

pub struct NarslimmusModule;

impl BotaniaModule for NarslimmusModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&WAND)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&WAND)
    }

    fn finalize_spawn(&self, host: &dyn Host, event: &mut FinalizeSpawnEvent<'_>) -> Flow {
        if !is_slime_kind(event.kind) || event.reason != SpawnReason::Natural {
            return Flow::Continue;
        }
        let in_slime_chunk = host
            .level(event.dimension)
            .and_then(|level| level.chunk_ref(host, chunk_of(event.pos)))
            .and_then(|chunk| chunk.is_slime_chunk(host))
            == Some(true);
        if marks_natural(event.kind, event.reason, in_slime_chunk) {
            let _ = event.mob.add_tag(NATURAL_TAG);
        }
        Flow::Continue
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let ty = r
            .block_entity_type(FLOWER)
            .blocks(variant::ids(FLOWER, false))
            .build();
        let _ = r.block_entity_part(&ty, NarslimmusPart);
        let _ = SLIME_KINDS.set(SLIMES.map(|kind| r.entity_type_key(kind)));
        let _ = SLIME_DRIP.set(r.particle_key("minecraft:item_slime"));
    }
}

struct NarslimmusPart;

#[mod_api::sunrise_part]
impl BlockPart for NarslimmusPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for NarslimmusPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        run_tick(event, read, fields, SavedNarslimmus::tick);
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
    fn mana_doubles_per_size_up_to_four() {
        let by_size: Vec<_> = (1..=6).map(mana_for_size).collect();
        assert_eq!(by_size, [2400, 4800, 9600, 19_200, 19_200, 19_200]);
    }

    #[test]
    fn the_flower_holds_exactly_the_biggest_slime() {
        assert_eq!(MAX_MANA, 19_200);
    }

    #[test]
    fn a_big_slime_fills_an_empty_flower() {
        let mut flower = read(&Compound::new()).flower;
        flower.add_mana(mana_for_size(4));
        assert_eq!(flower.mana, MAX_MANA);
        flower.add_mana(mana_for_size(1));
        assert_eq!(flower.mana, MAX_MANA);
    }

    #[test]
    fn the_size_is_the_saved_value_plus_one() {
        let saved = |size: i32| compound(vec![("Size", Tag::Int(size))]);
        assert_eq!(size_of(&saved(0)), 1);
        assert_eq!(size_of(&saved(1)), 2);
        assert_eq!(size_of(&saved(3)), 4);
        assert_eq!(size_of(&Compound::new()), 1);
        assert_eq!(size_of(&saved(-5)), 1);
    }

    #[test]
    fn only_sizes_above_one_squish_big() {
        assert_eq!(sound_for(1), EAT_SMALL);
        assert_eq!(sound_for(2), EAT_BIG);
        assert_eq!(sound_for(4), EAT_BIG);
    }

    #[test]
    fn the_particle_count_is_eight_per_doubling() {
        let counts: Vec<_> = (1..=4).map(particle_count).collect();
        assert_eq!(counts, [16, 32, 64, 128]);
    }

    #[test]
    fn a_particle_ring_has_the_slimes_half_size_as_its_reach() {
        let [x, y, z] = particle_offset(4, std::f32::consts::FRAC_PI_2, 1.0, 0.5);
        assert!((x - 2.0).abs() < 1e-6 && z.abs() < 1e-5);
        assert!((y - 1.0).abs() < 1e-6);
        let [x, _, z] = particle_offset(2, 0.0, 0.5, 0.0);
        assert!(x.abs() < 1e-6 && (z - 0.5).abs() < 1e-6);
    }

    #[test]
    fn only_a_natural_spawn_in_a_slime_chunk_is_marked() {
        let slime = "minecraft:slime";
        assert!(marks_natural(slime, SpawnReason::Natural, true));
        assert!(marks_natural(
            "minecraft:magma_cube",
            SpawnReason::Natural,
            true
        ));
        assert!(!marks_natural(slime, SpawnReason::Natural, false));
        assert!(!marks_natural(slime, SpawnReason::Command, true));
        assert!(!marks_natural(slime, SpawnReason::Spawner, true));
        assert!(!marks_natural(slime, SpawnReason::ChunkGeneration, true));
        assert!(!marks_natural(
            "minecraft:zombie",
            SpawnReason::Natural,
            true
        ));
    }

    #[test]
    fn the_chunk_floors_towards_negative_infinity() {
        assert_eq!(chunk_of([0.0, 64.0, 0.0]), [0, 0]);
        assert_eq!(chunk_of([15.9, 64.0, 16.0]), [0, 1]);
        assert_eq!(chunk_of([-0.1, 64.0, -16.0]), [-1, -1]);
        assert_eq!(chunk_of([-16.5, 64.0, -17.0]), [-2, -2]);
    }

    #[test]
    fn the_saved_flower_round_trips() {
        let mut saved = read(&Compound::new());
        saved.flower.mana = 4800;
        saved.flower.binding = Some([1, 2, 3]);
        saved.flower.ticks_existed = 10;
        assert_eq!(read(&compound(fields(&saved))), saved);
    }

    #[test]
    fn the_mana_clamps_to_the_maximum() {
        let saved = read(&compound(vec![(crate::state::KEY_MANA, Tag::Int(99_999))]));
        assert_eq!(saved.flower.mana, 19_200);
    }

    #[test]
    fn the_readout_names_the_range() {
        assert_eq!(
            read(&Compound::new()).readout([0, 64, 0], 7),
            "Narslimmus at [0, 64, 0]: 0/19200 mana, binding none, range 2, t=7"
        );
    }

    #[test]
    fn the_ground_and_floating_ids_are_the_variant_ids() {
        assert_eq!(variant::ids(FLOWER, false), [ID, FLOATING_ID]);
        assert_eq!(BLOCK.id, ID);
        assert_eq!(FLOATING.id, FLOATING_ID);
    }
}
