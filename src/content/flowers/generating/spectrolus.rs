//! Spectrolus (s9.md §2.3; lane s9-gen-b), and the variant-named wand HUD this lane's flowers share.
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockKey, BlockPart,
    ClientHost, Compound, DrawContext, EntityRef, EntityTypeKey, Flow, Host, ItemEntityRef,
    ItemKey, ItemStack, LevelRef, LivingDropsEvent, ParticleKey, ParticleOptions, Registrar,
    RegistrationContext, ServerHost, Tag,
};

use super::gourmaryllis::{FlowerWand, KeptOnDrop, run_tick};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::{
    self, BindTarget, GeneratingFlower, KEY_BINDING, flower_readout, variant,
};
use crate::content::particles::math_random;
use crate::content::petals::COLOURS;
use crate::content::spreader;
use crate::content::wand::BindableBlock;
use crate::mana::{ManaBlock, ManaReceiver, hud};
use crate::module::BotaniaModule;
use crate::recipes::core;
use crate::state::{self, KEY_MANA, compound, key, read_bool, read_int, whole_number};

pub const ID: &str = "botania:spectrolus";
const FLOATING_ID: &str = "botania:floating_spectrolus";
const TYPE: &str = "spectrolus";
const NAME: &str = "Spectrolus";
const TAG_NO_DROPS: &str = "botania:spectrolus_taken";
pub const MAX_MANA: i32 = 16_000;

const RANGE: i32 = 1;
const SHEEP_MANA: i32 = 5000;
const BABY_SHEEP_MANA: i32 = 1;
const WOOL_MANA: i32 = 1200;

pub const KEY_NEXT_COLOR: &str = "nextColor";
const KEPT_ON_DROP: &[&str] = &[KEY_NEXT_COLOR];

/// `DyeColor.getTextColor` by id.
const TEXT_COLOURS: [u32; 16] = [
    0xFF_FFFF, 0xFF_681F, 0xFF_00FF, 0x9A_C0CD, 0xFF_FF00, 0xBF_FF00, 0xFF_69B4, 0x80_8080,
    0xD3_D3D3, 0x00_FFFF, 0xA0_20F0, 0x00_00FF, 0x8B_4513, 0x00_FF00, 0xFF_0000, 0x00_0000,
];

const SHEEP_SOUND: &str = "minecraft:entity.sheep.death";
const EAT_SOUND: &str = "minecraft:entity.generic.eat";

static FLOATING: ManaBlock = ManaBlock::new(FLOATING_ID, "Floating Spectrolus", load);
pub static BLOCK: ManaBlock = ManaBlock::new(ID, NAME, load).with_sibling(&FLOATING);
static WAND: FlowerWand = FlowerWand {
    block: &BLOCK,
    colour: TEXT_COLOURS[0],
};
static HUD: SpectrolusHud = SpectrolusHud;

static SHEEP: OnceLock<EntityTypeKey> = OnceLock::new();
static WOOL: OnceLock<[ItemKey; 16]> = OnceLock::new();
static MUTTON: OnceLock<[ItemKey; 2]> = OnceLock::new();
static ITEM_PARTICLE: OnceLock<ParticleKey> = OnceLock::new();
static MYCELIUM: OnceLock<BlockKey> = OnceLock::new();
static PODZOL: OnceLock<BlockKey> = OnceLock::new();

fn load(nbt: &Compound) -> Box<dyn ManaReceiver> {
    Box::new(read(nbt))
}

/// `next_color` is a `DyeColor` id, 0 (white) to 15 (black).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedSpectrolus {
    pub flower: GeneratingFlower,
    pub next_color: u8,
}

/// `DyeColor.byId`: an id out of range reads as white.
fn dye(id: i64) -> u8 {
    u8::try_from(id).ok().filter(|id| *id < 16).unwrap_or(0)
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedSpectrolus {
    SavedSpectrolus {
        flower: GeneratingFlower::read(nbt, MAX_MANA),
        next_color: dye(i64::from(read_int(nbt, KEY_NEXT_COLOR))),
    }
}

#[must_use]
pub fn fields(saved: &SavedSpectrolus) -> Vec<(&'static str, Tag)> {
    let mut fields = saved.flower.fields();
    fields.push((KEY_NEXT_COLOR, Tag::Int(i32::from(saved.next_color))));
    fields
}

fn update_tag(saved: &SavedSpectrolus) -> Compound {
    let mut fields = saved.flower.update_fields();
    fields.push((KEY_NEXT_COLOR, Tag::Int(i32::from(saved.next_color))));
    compound(fields)
}

/// `ColorHelper.getColorLegibleOnGrayBackground`.
fn legible(colour: u8) -> u32 {
    match colour {
        7 => 0xA0_A0A0,
        11 => 0x66_66FF,
        12 => 0x8B_6543,
        15 => 0x80_8080,
        _ => TEXT_COLOURS[usize::from(colour)],
    }
}

fn wool_id(colour: u8) -> String {
    format!("minecraft:{}_wool", COLOURS[usize::from(colour)])
}

/// The sheep's saved `Color` and `Sheared`; `None` without a colour.
fn fleece(nbt: &Compound) -> Option<(u8, bool)> {
    let colour = nbt.get(&key("Color")).and_then(whole_number)?;
    Some((dye(colour), read_bool(nbt, "Sheared", false)))
}

impl SavedSpectrolus {
    /// `addManaAndCycle` (`Spec:103–105`).
    fn add_and_cycle(&mut self, mana: i32) {
        self.flower.add_mana(mana);
        self.next_color = (self.next_color + 1) % 16;
    }

    /// Whether a sheep of this fleece pays (`Spec:71–73`).
    fn offer_sheep(&mut self, (colour, sheared): (u8, bool), baby: bool) -> bool {
        let pays = !sheared && colour == self.next_color;
        if pays {
            self.add_and_cycle(if baby { BABY_SHEEP_MANA } else { SHEEP_MANA });
        }
        pays
    }

    /// Whether a wool stack of this colour pays: once for the whole stack (`Spec:89–92`).
    fn offer_wool(&mut self, colour: u8) -> bool {
        let pays = colour == self.next_color;
        if pays {
            self.add_and_cycle(WOOL_MANA);
        }
        pays
    }

    /// One server tick (`Spec:56–99`); answers whether to sync.
    fn tick(&mut self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
        let mut sync = self.flower.tick_binding(&*host, level, pos);
        sync |= self.flower.empty_into_collector(host, level) > 0;
        let sheep = live_sheep(&*host, level, pos);
        let wool = wool_items(&*host, level, pos);
        for sheep in sheep {
            sync |= self.take_sheep(host, level, sheep);
        }
        for (item, stack, colour) in wool {
            sync |= self.take_wool(host, level, item, stack, colour);
        }
        sync
    }

    /// Every sheep in the flower's block dies without drops, whether or not it pays (`Spec:70–84`).
    fn take_sheep(&mut self, host: &mut dyn ServerHost, level: LevelRef, sheep: EntityRef) -> bool {
        let Some(living) = host.living(sheep) else {
            return false;
        };
        let baby = living.baby(&*host) == Some(true);
        let fleece = sheep.nbt(host).as_ref().and_then(fleece);
        let paid = fleece.is_some_and(|fleece| self.offer_sheep(fleece, baby));
        if let Some((colour, _)) = fleece.filter(|_| paid) {
            slaughter_effects(host, level, sheep, colour, baby);
        }
        // The engine rolls death loot for zero health, vanilla's `setHealth(0)` does not.
        sheep.add_tag(host, TAG_NO_DROPS);
        living.set_health(host, 0.0);
        paid
    }

    /// Any wool is destroyed; only the wanted colour pays (`Spec:85–96`).
    fn take_wool(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        item: ItemEntityRef,
        stack: ItemStack,
        colour: u8,
    ) -> bool {
        let at = item.entity().position(&*host);
        if !item.entity().discard(host) || !self.offer_wool(colour) {
            return false;
        }
        if let Some(at) = at {
            crumbs(host, level, stack, at);
        }
        true
    }
}

fn live_sheep(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Vec<EntityRef> {
    let mut sheep = Vec::new();
    let Some(kind) = SHEEP.get() else {
        return sheep;
    };
    let min = pos.map(f64::from);
    let max = min.map(|c| c + 1.0);
    let _ = level.visit_entities_in(host, min, max, &mut |entity| {
        if entity.kind(host).as_ref() == Some(kind) && entity.is_alive(host) == Some(true) {
            sheep.push(entity);
        }
        std::ops::ControlFlow::Continue(())
    });
    sheep
}

/// The wool item entities in reach that are old enough, with their stacks and colours.
fn wool_items(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
) -> Vec<(ItemEntityRef, ItemStack, u8)> {
    let Some(wool) = WOOL.get() else {
        return Vec::new();
    };
    let min = pos.map(|c| f64::from(c - RANGE));
    let max = pos.map(|c| f64::from(c + RANGE + 1));
    let items = core::thrown_items(host, level, min, max);
    if items.is_empty() {
        return Vec::new();
    }
    let delay = modulated_delay(host, level, pos);
    items
        .into_iter()
        .filter(|item| {
            item.entity()
                .tick_count(host)
                .is_some_and(|age| age > delay)
        })
        .filter_map(|item| {
            let stack = item.with_stack(host, |stack| stack.project()).flatten()?;
            let colour = wool.iter().position(|key| *key == stack.item())?;
            Some((item, stack, u8::try_from(colour).ok()?))
        })
        .collect()
}

/// `getModulatedDelay`: soil delays a planted flower; the grass and snow islands do not.
fn modulated_delay(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> i32 {
    if FLOATING.is_at(host, level, pos) {
        return 0;
    }
    let below = level.block(host, state::add(pos, [0, -1, 0]));
    if below.is_some() && below.as_ref() == MYCELIUM.get() {
        10
    } else if below.is_some() && below.as_ref() == PODZOL.get() {
        5
    } else {
        0
    }
}

fn crumbs(host: &mut dyn ServerHost, level: LevelRef, stack: ItemStack, at: [f64; 3]) {
    if let Some(particle) = ITEM_PARTICLE.get() {
        let options = ParticleOptions::item_stack(*particle, stack);
        level.send_particles(host, &options, None, at, [0.1; 3], 0.05, 20);
    }
}

/// The death cry, the bite, then meat and wool crumbs from the sheep's head (`Spec:73–82`).
fn slaughter_effects(
    host: &mut dyn ServerHost,
    level: LevelRef,
    sheep: EntityRef,
    colour: u8,
    baby: bool,
) {
    let base = if baby { 1.5 } else { 1.0 };
    let pitch = (math_random() - math_random()) as f32 * 0.2 + base;
    sheep.play_sound(host, SHEEP_SOUND, 0.9, pitch);
    sheep.play_sound(host, EAT_SOUND, 1.0, 1.0);
    let (Some(mut at), Some(eyes)) = (sheep.position(&*host), sheep.eye_height(&*host)) else {
        return;
    };
    at[1] += eyes;
    if let Some([raw, cooked]) = MUTTON.get() {
        let meat = if sheep.is_on_fire(&*host) == Some(true) {
            cooked
        } else {
            raw
        };
        crumbs(host, level, ItemStack::of(*meat), at);
    }
    if let Some(wool) = WOOL.get() {
        crumbs(host, level, ItemStack::of(wool[usize::from(colour)]), at);
    }
}

impl ManaReceiver for SavedSpectrolus {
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
        let extra = format!("range {RANGE}, nextColor {}", self.next_color);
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

/// `FlowerWand`'s HUD, named for whichever of the ground and floating blocks is targeted.
pub(super) struct VariantHud {
    pub(super) ground: &'static ManaBlock,
    pub(super) floating: &'static ManaBlock,
    pub(super) colour: u32,
}

impl WandHudBlock for VariantHud {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        self.ground.is_at(host, level, pos)
    }

    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        let block = if self.floating.is_at(host, level, pos) {
            self.floating
        } else {
            self.ground
        };
        let wand = FlowerWand {
            block,
            colour: self.colour,
        };
        WandHudBlock::draw(&wand, host, draw, level, pos, data);
    }
}

/// `SpectrolusBlockEntity$WandHud`: the flower HUD in the wanted colour, over the wanted wool.
struct SpectrolusHud;

impl WandHudBlock for SpectrolusHud {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCK.is_at(host, level, pos)
    }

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
        let saved = read(data);
        let id = if FLOATING.is_at(host, level, pos) {
            FLOATING_ID
        } else {
            ID
        };
        let name = hud::block_name(id);
        let wool_name = hud::block_name(&wool_id(saved.next_color));
        let colour = legible(saved.next_color);
        let [cx, cy] = hud::centre(draw);
        let base = (102.max(hud::width(draw, &name)) + 4) / 2;
        let wool_half = hud::item_with_name_width(draw, &wool_name) / 2 + 2;
        let (left, right) = (base.max(wool_half), (base + 20).max(wool_half));
        hud::hud_box(draw, [cx - left, cy + 8, cx + right, cy + 48]);
        let valid = flowers::read_pos(data, KEY_BINDING)
            .is_some_and(|at| flowers::would_be_valid(host, level, pos, BindTarget::Collector, at));
        hud::complex_mana_hud(
            draw,
            colour,
            saved.flower.mana,
            MAX_MANA,
            &name,
            spreader::item(),
            valid,
        );
        if let Some(wool) = WOOL.get() {
            let item = wool[usize::from(saved.next_color)];
            hud::item_with_name_centered(draw, item, &wool_name, cy + 30, colour);
        }
    }
}

pub struct SpectrolusModule;

impl BotaniaModule for SpectrolusModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&WAND)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&HUD)
    }

    fn living_drops(&self, host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) -> Flow {
        let taken = host
            .entity(event.entity)
            .and_then(|entity| entity.tags(&*host))
            .is_some_and(|tags| tags.contains(TAG_NO_DROPS));
        if taken { Flow::Cancel } else { Flow::Continue }
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let ids = variant::ids(TYPE, false);
        let ty = r.block_entity_type(TYPE).blocks(ids).build();
        let _ = r.block_entity_part(&ty, SpectrolusPart);
        for id in ids {
            let block = r.block_key(id);
            r.block_part(block, KeptOnDrop(KEPT_ON_DROP));
        }
        let _ = SHEEP.set(r.entity_type_key("minecraft:sheep"));
        let _ = WOOL.set(std::array::from_fn(|i| r.item_key(&wool_id(i as u8))));
        let _ =
            MUTTON.set(["minecraft:mutton", "minecraft:cooked_mutton"].map(|id| r.item_key(id)));
        let _ = ITEM_PARTICLE.set(r.particle_key("minecraft:item"));
        let _ = MYCELIUM.set(r.block_key("minecraft:mycelium"));
        let _ = PODZOL.set(r.block_key("minecraft:podzol"));
    }
}

struct SpectrolusPart;

#[mod_api::sunrise_part]
impl BlockPart for SpectrolusPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for SpectrolusPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        run_tick(event, read, fields, SavedSpectrolus::tick);
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(update_tag(&read(event.entity.nbt())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::flowers::generating::gourmaryllis::kept;

    fn fresh() -> SavedSpectrolus {
        read(&Compound::new())
    }

    #[test]
    fn it_starts_white_and_registers_the_ground_and_floating_blocks() {
        assert_eq!(fresh().next_color, 0);
        assert_eq!(variant::ids(TYPE, false), [ID, FLOATING_ID]);
    }

    #[test]
    fn sixteen_sheep_in_order_walk_the_whole_cycle() {
        let mut saved = fresh();
        for colour in 0..16u8 {
            saved.flower.mana = 0;
            assert!(saved.offer_sheep((colour, false), false), "{colour}");
            assert_eq!(saved.flower.mana, 5000);
        }
        assert_eq!(saved.next_color, 0);
    }

    #[test]
    fn a_wrong_or_sheared_sheep_pays_nothing_and_a_baby_pays_one() {
        let mut saved = fresh();
        assert!(!saved.offer_sheep((1, false), false));
        assert!(!saved.offer_sheep((0, true), false));
        assert_eq!((saved.flower.mana, saved.next_color), (0, 0));
        assert!(saved.offer_sheep((0, false), true));
        assert_eq!((saved.flower.mana, saved.next_color), (1, 1));
        assert!(!saved.offer_sheep((0, false), false));
    }

    #[test]
    fn wool_pays_1200_for_the_wanted_colour_only_and_the_buffer_caps() {
        let mut saved = fresh();
        assert!(!saved.offer_wool(1));
        assert!(saved.offer_wool(0));
        assert!(saved.offer_wool(1));
        assert_eq!((saved.flower.mana, saved.next_color), (2400, 2));
        saved.flower.mana = MAX_MANA - 1;
        assert!(saved.offer_wool(2));
        assert_eq!((saved.flower.mana, saved.next_color), (MAX_MANA, 3));
    }

    #[test]
    fn the_fleece_comes_from_the_sheeps_saved_data() {
        let sheep = |colour, sheared| {
            compound(vec![
                ("Color", Tag::Byte(colour)),
                ("Sheared", Tag::Byte(sheared)),
            ])
        };
        assert_eq!(fleece(&sheep(14, 0)), Some((14, false)));
        assert_eq!(fleece(&sheep(3, 1)), Some((3, true)));
        assert_eq!(fleece(&Compound::new()), None);
    }

    #[test]
    fn the_wool_ids_follow_the_dye_order() {
        assert_eq!(wool_id(0), "minecraft:white_wool");
        assert_eq!(wool_id(1), "minecraft:orange_wool");
        assert_eq!(wool_id(15), "minecraft:black_wool");
    }

    #[test]
    fn dark_colours_are_lightened_for_the_hud() {
        assert_eq!(
            [7, 11, 12, 15].map(legible),
            [10_526_880, 6_711_039, 9_135_427, 8_421_504]
        );
        assert_eq!(legible(0), 0xFF_FFFF);
        assert_eq!(legible(14), 0xFF_0000);
    }

    #[test]
    fn the_wanted_colour_is_saved_synced_and_kept_on_the_drop() {
        let mut saved = fresh();
        saved.next_color = 9;
        let nbt = compound(fields(&saved));
        assert_eq!(read(&nbt), saved);
        assert_eq!(
            update_tag(&saved).get(&key(KEY_NEXT_COLOR)),
            Some(&Tag::Int(9))
        );
        assert_eq!(
            kept(&nbt, KEPT_ON_DROP),
            compound(vec![(KEY_NEXT_COLOR, Tag::Int(9))])
        );
        let out_of_range = compound(vec![(KEY_NEXT_COLOR, Tag::Int(40))]);
        assert_eq!(read(&out_of_range).next_color, 0);
    }

    #[test]
    fn the_readout_shows_the_range_and_next_colour() {
        let mut saved = fresh();
        saved.add_and_cycle(5000);
        assert_eq!(
            saved.readout([0, 64, 0], 7),
            "Spectrolus at [0, 64, 0]: 5000/16000 mana, binding none, range 1, nextColor 1, t=7"
        );
    }
}
