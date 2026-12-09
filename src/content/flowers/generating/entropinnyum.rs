//! Entropinnyum (s9.md §2.1; lane s9-gen-a).
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockKey, BlockPart,
    Compound, EntityJoinLevelEvent, EntityRef, EntityTypeKey, Flow, Host, LevelRef, ParticleKey,
    ParticleOptions, Registrar, RegistrationContext, ServerHost, Tag, TagKey,
};

use super::gourmaryllis::{FlowerWand, run_tick};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::functional::bellethorn::mobs_in_range;
use crate::content::flowers::variant;
use crate::content::flowers::{GeneratingFlower, flower_readout};
use crate::content::particles::{SPARKLE, SparkleData, math_random};
use crate::content::wand::BindableBlock;
use crate::mana::{ManaBlock, ManaReceiver};
use crate::module::BotaniaModule;
use crate::state::{self, compound, key, whole_number};

pub const ID: &str = "botania:entropinnyum";
const FLOATING_ID: &str = "botania:floating_entropinnyum";
const FLOWER: &str = "entropinnyum";
const NAME: &str = "Entropinnyum";
const HUD_COLOUR: u32 = 13_303_808;
pub const MAX_MANA: i32 = 6500;

const RANGE: i32 = 12;
const UNETHICAL_MANA: i32 = 3;
const HAPPY_SOUND: &str = "botania:entropinnyum_happy";
const ANGRY_SOUND: &str = "botania:entropinnyum_angry";
const SPARKLES: usize = 50;
const TNT: &str = "minecraft:tnt";
const MOVING_PISTON: &str = "minecraft:moving_piston";
const UNETHICAL_TAG: &str = "botania:unethical";
const UNETHICAL_BLOCKS: &str = "botania:unethical_tnt_check";
/// `Direction.values()`: down, up, north, south, west, east, as the piston's `facing` byte counts them.
const DIRECTIONS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

static FLOATING: ManaBlock = ManaBlock::new(FLOATING_ID, NAME, |nbt| Box::new(read(nbt)));
pub static BLOCK: ManaBlock =
    ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt))).with_sibling(&FLOATING);
static WAND: FlowerWand = FlowerWand {
    block: &BLOCK,
    colour: HUD_COLOUR,
};

static TNT_KIND: OnceLock<EntityTypeKey> = OnceLock::new();
static MOVING_PISTON_BLOCK: OnceLock<BlockKey> = OnceLock::new();
static UNETHICAL_BLOCK_TAG: OnceLock<TagKey> = OnceLock::new();
static SMOKE: OnceLock<ParticleKey> = OnceLock::new();
static EXPLOSION: OnceLock<ParticleKey> = OnceLock::new();

/// A saved Entropinnyum: nothing beyond the generating-flower base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedEntropinnyum {
    pub flower: GeneratingFlower,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedEntropinnyum {
    SavedEntropinnyum {
        flower: GeneratingFlower::read(nbt, MAX_MANA),
    }
}

#[must_use]
pub fn fields(saved: &SavedEntropinnyum) -> Vec<(&'static str, Tag)> {
    saved.flower.fields()
}

impl ManaReceiver for SavedEntropinnyum {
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

impl SavedEntropinnyum {
    /// One server tick (`Entropinnyum:39–84`); answers whether to sync.
    fn tick(&mut self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
        let mut sync = self.flower.tick_binding(&*host, level, pos);
        sync |= self.flower.empty_into_collector(host, level) > 0;
        if self.flower.mana == 0
            && let Some(unethical) = eat_tnt(host, level, pos)
        {
            self.flower.add_mana(payout(unethical));
            sync = true;
        }
        sync
    }
}

/// `addMana(unethical ? 3 : getMaxMana())`.
const fn payout(unethical: bool) -> i32 {
    if unethical { UNETHICAL_MANA } else { MAX_MANA }
}

/// The TNT about to explode: a fuse of exactly 1 (`PrimedTnt.getFuse() == 1`).
fn ready(fuse: Option<i64>) -> bool {
    fuse == Some(1)
}

/// `(1 + (r1 - r2) * 0.2) * 0.7`: the pitch both sounds play at.
fn sound_pitch(r1: f32, r2: f32) -> f32 {
    (1.0 + (r1 - r2) * 0.2) * 0.7
}

fn fuse_of(nbt: &Compound) -> Option<i64> {
    whole_number(nbt.get(&key("fuse"))?)
}

fn is_tnt(host: &dyn Host, entity: EntityRef) -> bool {
    TNT_KIND
        .get()
        .is_some_and(|kind| entity.kind(host) == Some(*kind))
}

/// Eat the first primed TNT in reach whose fuse is out; answers whether it was unethical.
fn eat_tnt(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<bool> {
    let candidates = mobs_in_range(host, level, pos, RANGE, |host, entity| is_tnt(host, entity));
    for tnt in candidates {
        let Some(at) = tnt.block_position(&*host) else {
            continue;
        };
        let in_fluid = level
            .fluid_state(&*host, at)
            .is_some_and(|fluid| !fluid.is_empty());
        let alive = tnt.is_alive(&*host) == Some(true);
        let fuse = tnt.nbt(host).as_ref().and_then(fuse_of);
        if !ready(fuse) || !alive || in_fluid {
            continue;
        }
        let unethical = tnt
            .tags(&*host)
            .is_some_and(|tags| tags.contains(UNETHICAL_TAG));
        let Some(origin) = tnt.position(&*host) else {
            continue;
        };
        let sound = if unethical { ANGRY_SOUND } else { HAPPY_SOUND };
        let pitch = sound_pitch(math_random() as f32, math_random() as f32);
        tnt.play_sound(host, sound, 1.0, pitch);
        tnt.discard(host);
        celebrate(host, level, origin, unethical);
        return Some(unethical);
    }
    None
}

/// The block event's client half (`m_7531_`), sent from the server: sparkles and an explosion, or angry smoke.
fn celebrate(host: &mut dyn ServerHost, level: LevelRef, origin: [f64; 3], unethical: bool) {
    let around = || std::array::from_fn(|axis| origin[axis] + math_random() * 4.0 - 2.0);
    if unethical {
        let Some(smoke) = SMOKE.get() else {
            return;
        };
        let positions: Vec<[f64; 3]> = (0..SPARKLES).map(|_| around()).collect();
        let options = ParticleOptions::simple(*smoke);
        let _ = level.send_particles_batch(host, &options, None, &positions, [0.0; 3], 0.0, 0);
        return;
    }
    if let Some(sparkle) = SPARKLE.get() {
        for _ in 0..SPARKLES {
            let data = SparkleData {
                size: math_random() as f32 * 0.65 + 1.25,
                r: 1.0,
                g: math_random() as f32 * 0.25,
                b: math_random() as f32 * 0.25,
                m: 12,
            };
            let _ = level.send_particles(
                host,
                &sparkle.options(data),
                None,
                around(),
                [0.0; 3],
                0.0,
                0,
            );
        }
    }
    if let Some(explosion) = EXPLOSION.get() {
        let options = ParticleOptions::simple(*explosion);
        let _ = level.send_particles(host, &options, None, origin, [1.0, 0.0, 0.0], 1.0, 0);
    }
}

/// A `minecraft:moving_piston` block entity's saved data, as far as the ethics check reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct MovingPiston {
    facing: i64,
    moved_block: String,
}

/// `PistonMovingBlockEntity.saveAdditional`: `facing` is the direction's 3D id, `blockState` the moved state.
fn moving_piston_of(data: &Compound) -> Option<MovingPiston> {
    let facing = whole_number(data.get(&key("facing"))?)?;
    let Tag::Compound(state) = data.get(&key("blockState"))? else {
        return None;
    };
    let Tag::String(name) = state.get(&key("Name"))? else {
        return None;
    };
    Some(MovingPiston {
        facing,
        moved_block: name.to_string().ok()?,
    })
}

/// `EthicalTntHelper.checkUnethical`: a neighbour moving a TNT block (or a tagged one) away from the TNT.
fn unethical_neighbour(
    pos: [i32; 3],
    mut moving_at: impl FnMut([i32; 3]) -> Option<MovingPiston>,
    mut counts_as_tnt: impl FnMut(&str) -> bool,
) -> bool {
    DIRECTIONS.iter().enumerate().any(|(facing, offset)| {
        moving_at(state::add(pos, *offset)).is_some_and(|piston| {
            piston.facing == facing as i64
                && (piston.moved_block == TNT || counts_as_tnt(&piston.moved_block))
        })
    })
}

fn moving_piston_at(host: &dyn Host, level: LevelRef, at: [i32; 3]) -> Option<MovingPiston> {
    if level.block(host, at).as_ref() != MOVING_PISTON_BLOCK.get() {
        return None;
    }
    moving_piston_of(&host.block_entity(level, at)?.data(host)?)
}

fn in_unethical_tag(host: &dyn Host, block: &str) -> bool {
    let (Some(tag), Some(block)) = (UNETHICAL_BLOCK_TAG.get(), host.block_key(block)) else {
        return false;
    };
    host.tags().block_in_tag(block, tag.typed::<BlockKey>()) == Some(true)
}

pub struct EntropinnyumModule;

impl BotaniaModule for EntropinnyumModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&WAND)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&WAND)
    }

    /// D1: the TNT is judged at its join, not in the piston's move call (9X2).
    fn entity_join_level(
        &self,
        host: &mut dyn ServerHost,
        event: &mut EntityJoinLevelEvent<'_>,
    ) -> Flow {
        if event.kind != TNT || event.loaded_from_disk {
            return Flow::Continue;
        }
        let Some(level) = host.level(event.dimension) else {
            return Flow::Continue;
        };
        let pos = event.pos.map(|c| c.floor() as i32);
        let host_ref: &dyn Host = &*host;
        let unethical = unethical_neighbour(
            pos,
            |at| moving_piston_at(host_ref, level, at),
            |block| in_unethical_tag(host_ref, block),
        );
        if unethical {
            event.subject.add_tag(host, UNETHICAL_TAG);
        }
        Flow::Continue
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let ty = r
            .block_entity_type(FLOWER)
            .blocks(variant::ids(FLOWER, false))
            .build();
        let _ = r.block_entity_part(&ty, EntropinnyumPart);
        let _ = TNT_KIND.set(r.entity_type_key(TNT));
        let _ = MOVING_PISTON_BLOCK.set(r.block_key(MOVING_PISTON));
        let _ = UNETHICAL_BLOCK_TAG.set(r.tag_key(UNETHICAL_BLOCKS));
        let _ = SMOKE.set(r.particle_key("minecraft:angry_villager"));
        let _ = EXPLOSION.set(r.particle_key("minecraft:explosion_emitter"));
    }
}

struct EntropinnyumPart;

#[mod_api::sunrise_part]
impl BlockPart for EntropinnyumPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for EntropinnyumPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        run_tick(event, read, fields, SavedEntropinnyum::tick);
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

    fn piston(facing: i8, block: &str) -> Compound {
        compound(vec![
            ("facing", Tag::Byte(facing)),
            (
                "blockState",
                Tag::Compound(compound(vec![("Name", Tag::String(block.into()))])),
            ),
            ("extending", Tag::Byte(1)),
        ])
    }

    fn check(pos: [i32; 3], pistons: &[([i32; 3], Compound)], tagged: &[&str]) -> bool {
        unethical_neighbour(
            pos,
            |at| {
                pistons
                    .iter()
                    .find(|(p, _)| *p == at)
                    .and_then(|(_, data)| moving_piston_of(data))
            },
            |block| tagged.contains(&block),
        )
    }

    #[test]
    fn a_fuse_of_one_is_the_only_ready_fuse() {
        assert!(ready(Some(1)));
        assert!(!ready(Some(0)) && !ready(Some(2)) && !ready(Some(80)) && !ready(None));
    }

    #[test]
    fn the_fuse_reads_from_a_saved_short() {
        let tnt = compound(vec![("fuse", Tag::Short(1))]);
        assert_eq!(fuse_of(&tnt), Some(1));
        assert_eq!(fuse_of(&Compound::new()), None);
    }

    #[test]
    fn ethical_tnt_fills_the_flower_and_unethical_gives_three() {
        assert_eq!(payout(false), MAX_MANA);
        assert_eq!(payout(true), 3);
        let mut flower = read(&Compound::new()).flower;
        flower.add_mana(payout(false));
        assert_eq!(flower.mana, 6500);
        flower.mana = 0;
        flower.add_mana(payout(true));
        assert_eq!(flower.mana, 3);
    }

    #[test]
    fn the_sound_pitch_spans_point_five_six_to_point_eight_four() {
        assert!((sound_pitch(0.5, 0.5) - 0.7).abs() < 1e-6);
        assert!((sound_pitch(1.0, 0.0) - 0.84).abs() < 1e-6);
        assert!((sound_pitch(0.0, 1.0) - 0.56).abs() < 1e-6);
    }

    #[test]
    fn a_piston_moving_tnt_away_from_the_tnt_marks_it() {
        let pos = [10, 64, 10];
        for (facing, offset) in DIRECTIONS.iter().enumerate() {
            let pistons = [(state::add(pos, *offset), piston(facing as i8, TNT))];
            assert!(check(pos, &pistons, &[]), "direction {facing}");
        }
    }

    #[test]
    fn a_piston_moving_toward_the_tnt_or_sideways_does_not() {
        let pos = [0, 64, 0];
        let east = state::add(pos, [1, 0, 0]);
        assert!(!check(pos, &[(east, piston(4, TNT))], &[]));
        assert!(!check(pos, &[(east, piston(2, TNT))], &[]));
    }

    #[test]
    fn only_tnt_or_tagged_blocks_count() {
        let pos = [0, 64, 0];
        let up = state::add(pos, [0, 1, 0]);
        assert!(!check(pos, &[(up, piston(1, "minecraft:stone"))], &[]));
        assert!(check(
            pos,
            &[(up, piston(1, "ae2:tiny_tnt"))],
            &["ae2:tiny_tnt"]
        ));
    }

    #[test]
    fn a_second_neighbour_can_mark_after_a_first_that_does_not() {
        let pos = [0, 64, 0];
        let pistons = [
            (state::add(pos, DIRECTIONS[0]), piston(1, TNT)),
            (state::add(pos, DIRECTIONS[5]), piston(5, TNT)),
        ];
        assert!(check(pos, &pistons, &[]));
    }

    #[test]
    fn no_neighbouring_piston_is_ethical() {
        assert!(!check([0, 64, 0], &[], &[]));
    }

    #[test]
    fn a_moving_piston_reads_its_facing_and_moved_block() {
        assert_eq!(
            moving_piston_of(&piston(3, TNT)),
            Some(MovingPiston {
                facing: 3,
                moved_block: TNT.into()
            })
        );
        assert_eq!(moving_piston_of(&Compound::new()), None);
        assert_eq!(
            moving_piston_of(&compound(vec![("facing", Tag::Byte(1))])),
            None
        );
    }

    #[test]
    fn the_saved_flower_round_trips() {
        let mut saved = read(&Compound::new());
        saved.flower.mana = 3;
        saved.flower.binding = Some([1, 2, 3]);
        saved.flower.ticks_existed = 9;
        assert_eq!(read(&compound(fields(&saved))), saved);
    }

    #[test]
    fn the_mana_clamps_to_the_maximum() {
        let saved = read(&compound(vec![(state::KEY_MANA, Tag::Int(99_999))]));
        assert_eq!(saved.flower.mana, 6500);
    }

    #[test]
    fn the_readout_names_the_range() {
        assert_eq!(
            read(&Compound::new()).readout([0, 64, 0], 7),
            "Entropinnyum at [0, 64, 0]: 0/6500 mana, binding none, range 12, t=7"
        );
    }

    #[test]
    fn the_ground_and_floating_ids_are_the_variant_ids() {
        assert_eq!(variant::ids(FLOWER, false), [ID, FLOATING_ID]);
        assert_eq!(BLOCK.id, ID);
        assert_eq!(FLOATING.id, FLOATING_ID);
    }
}
