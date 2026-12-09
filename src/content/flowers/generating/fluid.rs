//! Hydroangeas and Thermalily (`FluidGeneratorBlockEntity`; s5.md §1–§2; lane s5-fluid).
use std::sync::OnceLock;

use mod_api::{
    self, AnalogOutputEvent, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent,
    BlockPart, BlockState, BlockUpdateFlags, ClientHost, Compound, DrawContext, FluidKey,
    HasAnalogOutputEvent, Host, HostBlockStates, HostTransaction, LevelHost, LevelRandomHost,
    LevelRef, Registrar, RegistrationContext, ServerHost, SoundSource, Tag, TagKey,
};

use crate::client::hud::WandHudBlock;
use crate::content::flowers::{self, Bindable, GeneratingFlower};
use crate::content::particles::math_random;
use crate::content::spreader;
use crate::content::wand::BindableBlock;
use crate::mana::{ManaBlock, ManaReceiver, hud};
use crate::module::BotaniaModule;
use crate::state::{self, KEY_MANA, compound, key, read_int};

/// `BotaniaFlowerBlocks.HYDROANGEAS`.
pub const HYDROANGEAS_ID: &str = "botania:hydroangeas";
const FLOATING_HYDROANGEAS_ID: &str = "botania:floating_hydroangeas";
/// `BotaniaFlowerBlocks.THERMALILY`.
pub const THERMALILY_ID: &str = "botania:thermalily";
const FLOATING_THERMALILY_ID: &str = "botania:floating_thermalily";
const HYDROANGEAS_TYPE: &str = "hydroangeas";
const THERMALILY_TYPE: &str = "thermalily";

/// Upstream's saved keys (`FluidGen:142–151`, `Hydro`, `Therm`).
pub const KEY_BURN_TIME: &str = "burnTime";
pub const KEY_COOLDOWN: &str = "cooldown";
pub const KEY_PASSIVE_DECAY_TICKS: &str = "passiveDecayTicks";
pub const KEY_COOLDOWN_STRENGTH: &str = "cooldownStrength";

/// `HydroangeasBlockEntity.DECAY_TIME`: a flower decays once its counter passes it.
pub const DECAY_TIME: i32 = 72_000;
/// `ThermalilyBlockEntity.COOLDOWN_TICKS_MULTIPLER`.
pub const COOLDOWN_TICKS_MULTIPLIER: i32 = 400;
/// `ThermalilyBlockEntity.COOLDOWN_ROLL_PDF`; its sum is `COOLDOWN_ROLL_TOTAL`.
const COOLDOWN_ROLL_PDF: [i32; 15] = [10, 5, 3, 2, 1, 1, 3, 3, 3, 2, 1, 1, 1, 2, 2];
const COOLDOWN_ROLL_TOTAL: i32 = 40;
/// A fresh Thermalily's `cooldownStrength` (`Therm:26`).
const INITIAL_STRENGTH: i32 = 15;

const WATER: &str = "minecraft:water";
const LAVA: &str = "minecraft:lava";
const AIR: &str = "minecraft:air";
const DEAD_BUSH: &str = "minecraft:dead_bush";
/// `SoundEvents.WATER_AMBIENT`; the SRG `f_11911_` it is read as is the 1.20.1 name of it.
const WATER_AMBIENT: &str = "minecraft:block.water.ambient";
const THERMALILY_SOUND: &str = "botania:thermalily";

/// The eight horizontal neighbours a generator drinks from (`FluidGen:36`).
const OFFSETS: [[i32; 3]; 8] = [
    [0, 0, 1],
    [0, 0, -1],
    [1, 0, 0],
    [-1, 0, 0],
    [-1, 0, 1],
    [-1, 0, -1],
    [1, 0, 1],
    [1, 0, -1],
];

/// `Direction.values()`, for the water neighbour count.
const DIRECTIONS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

static WATER_TAG: OnceLock<TagKey> = OnceLock::new();
static LAVA_TAG: OnceLock<TagKey> = OnceLock::new();

static FLOATING_HYDROANGEAS: ManaBlock =
    ManaBlock::new(FLOATING_HYDROANGEAS_ID, "Hydroangeas", |nbt| {
        Box::new(read(Kind::Hydroangeas, nbt))
    });
static FLOATING_THERMALILY: ManaBlock =
    ManaBlock::new(FLOATING_THERMALILY_ID, "Thermalily", |nbt| {
        Box::new(read(Kind::Thermalily, nbt))
    });
pub static HYDROANGEAS: ManaBlock = ManaBlock::new(HYDROANGEAS_ID, "Hydroangeas", |nbt| {
    Box::new(read(Kind::Hydroangeas, nbt))
})
.with_sibling(&FLOATING_HYDROANGEAS);
pub static THERMALILY: ManaBlock = ManaBlock::new(THERMALILY_ID, "Thermalily", |nbt| {
    Box::new(read(Kind::Thermalily, nbt))
})
.with_sibling(&FLOATING_THERMALILY);

/// Which fluid generator a block is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Hydroangeas,
    Thermalily,
}

impl Kind {
    pub const ALL: [Self; 2] = [Self::Hydroangeas, Self::Thermalily];

    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Hydroangeas => HYDROANGEAS_ID,
            Self::Thermalily => THERMALILY_ID,
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Hydroangeas => "Hydroangeas",
            Self::Thermalily => "Thermalily",
        }
    }

    /// `getMaxMana`.
    #[must_use]
    pub const fn max_mana(self) -> i32 {
        match self {
            Self::Hydroangeas => 150,
            Self::Thermalily => 750,
        }
    }

    /// `getColor`, the wand HUD's colour.
    #[must_use]
    pub const fn colour(self) -> u32 {
        match self {
            Self::Hydroangeas => 0x53_2FE0,
            Self::Thermalily => 0xD0_3C00,
        }
    }

    /// The constructor's `startBurnTime`.
    #[must_use]
    pub const fn start_burn_time(self) -> i32 {
        match self {
            Self::Hydroangeas => 40,
            Self::Thermalily => 600,
        }
    }

    /// The constructor's `manaPerTick`.
    #[must_use]
    pub const fn mana_per_tick(self) -> i32 {
        match self {
            Self::Hydroangeas => 1,
            Self::Thermalily => 45,
        }
    }

    /// `getGenerationDelay` (`Hydro:91–94`; the base's is 1): Hydroangeas runs faster in rain.
    #[must_use]
    pub const fn generation_delay(self, raining: bool) -> i32 {
        match self {
            Self::Hydroangeas if raining => 2,
            Self::Hydroangeas => 3,
            Self::Thermalily => 1,
        }
    }

    fn block(self) -> &'static ManaBlock {
        match self {
            Self::Hydroangeas => &HYDROANGEAS,
            Self::Thermalily => &THERMALILY,
        }
    }

    fn fluid_tag(self) -> Option<&'static TagKey> {
        match self {
            Self::Hydroangeas => WATER_TAG.get(),
            Self::Thermalily => LAVA_TAG.get(),
        }
    }

    const fn drinks_water(self) -> bool {
        matches!(self, Self::Hydroangeas)
    }
}

/// The state only one of the two flowers has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Specific {
    /// `passiveDecayTicks`.
    Hydroangeas { decay: i32 },
    /// `cooldownStrength`.
    Thermalily { strength: i32 },
}

/// A saved fluid generator: the generating-flower base, the fluid generator's burn and its flower's own state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedFluid {
    pub flower: GeneratingFlower,
    pub burn_time: i32,
    pub cooldown: i32,
    pub specific: Specific,
}

/// What a generator reads and does around itself, so a tick runs without a level; offsets are from the flower.
pub trait Surroundings {
    /// The biome rains here and it is raining or thundering (`Hydro:91–94`).
    fn raining(&self) -> bool;

    /// `Some(is_source)` where the fluid at `offset` is in the generator's tag.
    fn fluid(&self, offset: [i32; 3]) -> Option<bool>;

    /// A lava source is replaced by air (`FluidGen:83–90`).
    fn clear(&mut self, offset: [i32; 3]);

    /// A water source is drained as a bucket would (`FluidGen:90–94`).
    fn drain(&mut self, offset: [i32; 3]);

    /// `RandomSource.nextInt(bound)`.
    fn next_int(&mut self, bound: i32) -> i32;
}

/// What one tick asks of its caller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tick {
    pub sync: bool,
    /// A fluid was consumed: play the flower's sound.
    pub sound: bool,
    /// Hydroangeas passed its decay time.
    pub decayed: bool,
}

/// `Collections.shuffle(list, rnd)`: from the last position down, swap with a random earlier one.
fn shuffle<T>(items: &mut [T], mut next_int: impl FnMut(i32) -> i32) {
    for i in (2..=items.len()).rev() {
        let j = next_int(i as i32).clamp(0, i as i32 - 1) as usize;
        items.swap(i - 1, j);
    }
}

/// `rollNewCooldownStrength` (`Therm:51–57`): walk the weights down from a roll below 40; the strength is the index plus one.
#[must_use]
pub fn roll_strength(mut roll: i32) -> i32 {
    let mut i = 0;
    while roll >= COOLDOWN_ROLL_PDF[i] {
        roll -= COOLDOWN_ROLL_PDF[i];
        i += 1;
        if i == COOLDOWN_ROLL_PDF.len() {
            break;
        }
    }
    i as i32 + 1
}

impl SavedFluid {
    #[must_use]
    pub const fn kind(&self) -> Kind {
        match self.specific {
            Specific::Hydroangeas { .. } => Kind::Hydroangeas,
            Specific::Thermalily { .. } => Kind::Thermalily,
        }
    }

    /// `getComparatorSignal` (`Therm:78`): 0 while burning, else the cooldown strength; Hydroangeas gives none.
    #[must_use]
    pub const fn comparator(&self) -> i32 {
        match self.specific {
            Specific::Thermalily { strength } if self.burn_time <= 0 => strength,
            _ => 0,
        }
    }

    /// `getCooldownTime(fresh)` (`Hydro:51`, `Therm:43–48`): Hydroangeas none; Thermalily 400 × a strength, rolled anew when `fresh`.
    fn cooldown_time(&mut self, fresh: bool, world: &mut dyn Surroundings) -> i32 {
        match &mut self.specific {
            Specific::Hydroangeas { .. } => 0,
            Specific::Thermalily { strength } => {
                if fresh {
                    *strength = roll_strength(world.next_int(COOLDOWN_ROLL_TOTAL));
                }
                COOLDOWN_TICKS_MULTIPLIER * *strength
            }
        }
    }

    /// `FluidGeneratorBlockEntity.tickFlower` after the generating base (`FluidGen:52–123`), then Hydroangeas' decay (`Hydro:38–44`).
    pub fn tick(&mut self, world: &mut dyn Surroundings) -> Tick {
        let kind = self.kind();
        let mut tick = Tick::default();
        if self.burn_time == 0 && self.cooldown > 0 {
            self.cooldown -= 1;
        }
        if self.burn_time > 0 {
            let delay = kind.generation_delay(world.raining());
            if self.flower.ticks_existed.cast_signed() % delay == 0 {
                self.flower.add_mana(kind.mana_per_tick());
                tick.sync = true;
            }
        }
        if self.burn_time == 0 {
            if self.flower.mana < self.flower.max_mana && self.drink(world) {
                tick.sync = true;
                tick.sound = true;
            }
        } else {
            self.burn_time -= 1;
            tick.sync |= self.burn_time == 0;
        }
        if let Specific::Hydroangeas { decay } = &mut self.specific {
            *decay = decay.saturating_add(1);
            tick.decayed = *decay > DECAY_TIME;
        }
        tick
    }

    /// The scan (`FluidGen:77–101`): the first shuffled neighbour holding a source of the tag is consumed; answers whether one was.
    fn drink(&mut self, world: &mut dyn Surroundings) -> bool {
        let mut order = OFFSETS;
        shuffle(&mut order, |bound| world.next_int(bound));
        let Some(at) = order
            .into_iter()
            .find(|offset| world.fluid(*offset) == Some(true))
        else {
            return false;
        };
        if self.kind().drinks_water() {
            let around = DIRECTIONS
                .iter()
                .filter(|dir| world.fluid(state::add(at, **dir)).is_some())
                .count();
            if around < 2 {
                world.drain(at);
            }
        } else {
            world.clear(at);
        }
        if self.cooldown == 0 {
            self.burn_time += self.kind().start_burn_time();
            self.cooldown = self.cooldown_time(true, world);
        } else {
            self.cooldown = self.cooldown_time(false, world);
        }
        true
    }

    fn extras(&self) -> Vec<(&'static str, Tag)> {
        let mut fields = vec![
            (KEY_BURN_TIME, Tag::Int(self.burn_time)),
            (KEY_COOLDOWN, Tag::Int(self.cooldown)),
        ];
        fields.push(match self.specific {
            Specific::Hydroangeas { decay } => (KEY_PASSIVE_DECAY_TICKS, Tag::Int(decay)),
            Specific::Thermalily { strength } => (KEY_COOLDOWN_STRENGTH, Tag::Int(strength)),
        });
        fields
    }

    /// The fields [`read`] reads.
    #[must_use]
    pub fn fields(&self) -> Vec<(&'static str, Tag)> {
        let mut fields = self.flower.fields();
        fields.extend(self.extras());
        fields
    }

    /// `writeToPacketNBT`: [`Self::fields`] with `binding` always present, for the wand HUD.
    #[must_use]
    pub fn update_fields(&self) -> Vec<(&'static str, Tag)> {
        let mut fields = self.flower.update_fields();
        fields.extend(self.extras());
        fields
    }

    /// `/botania info` extras (s5.md §9.1 item 5).
    #[must_use]
    pub fn extra(&self) -> String {
        let specific = match self.specific {
            Specific::Hydroangeas { decay } => format!("decay {decay}"),
            Specific::Thermalily { strength } => format!("strength {strength}"),
        };
        format!(
            "burn {}, cooldown {}, {specific}",
            self.burn_time, self.cooldown
        )
    }
}

/// A saved flower of `kind`; absent keys read as 0 (`getInt`), a Thermalily's strength as a fresh flower's 15.
#[must_use]
pub fn read(kind: Kind, nbt: &Compound) -> SavedFluid {
    let specific = match kind {
        Kind::Hydroangeas => Specific::Hydroangeas {
            decay: read_int(nbt, KEY_PASSIVE_DECAY_TICKS),
        },
        Kind::Thermalily => Specific::Thermalily {
            strength: if nbt.get(&key(KEY_COOLDOWN_STRENGTH)).is_some() {
                read_int(nbt, KEY_COOLDOWN_STRENGTH)
            } else {
                INITIAL_STRENGTH
            },
        },
    };
    SavedFluid {
        flower: GeneratingFlower::read(nbt, kind.max_mana()),
        burn_time: read_int(nbt, KEY_BURN_TIME).max(0),
        cooldown: read_int(nbt, KEY_COOLDOWN).max(0),
        specific,
    }
}

impl ManaReceiver for SavedFluid {
    fn current_mana(&self) -> i32 {
        self.flower.mana
    }

    fn capacity(&self) -> i32 {
        self.flower.max_mana
    }

    fn receive(&mut self, mana: i32) -> i32 {
        let before = self.flower.mana;
        self.flower.add_mana(mana);
        self.flower.mana - before
    }

    fn readout(&self, pos: [i32; 3], time: i64) -> String {
        flowers::flower_readout(
            self.kind().name(),
            pos,
            self.flower.mana,
            self.flower.max_mana,
            self.flower.binding(),
            &self.extra(),
            time,
        )
    }
}

/// The fluid generator at `pos`, if any.
#[must_use]
pub fn kind_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<Kind> {
    Kind::ALL
        .into_iter()
        .find(|kind| kind.block().is_at(host, level, pos))
}

/// A generator's surroundings in a live level.
struct Live<'a> {
    host: &'a mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    kind: Kind,
}

const UPDATE_ALL: BlockUpdateFlags = BlockUpdateFlags::from_bits_retain(3);

fn default_state(host: &dyn Host, id: &str) -> Option<BlockState> {
    BlockState::of(&host.block_states(), host.block_key(id)?, &[]).ok()
}

impl Live<'_> {
    fn at(&self, offset: [i32; 3]) -> [i32; 3] {
        state::add(self.pos, offset)
    }

    fn set_air(&mut self, at: [i32; 3]) {
        if let Some(air) = default_state(&*self.host, AIR) {
            let _ = self.level.set_block(self.host, at, air, UPDATE_ALL);
        }
    }
}

impl Surroundings for Live<'_> {
    /// `Hydro:91–94`: the biome's precipitation here is rain (`Biome.getPrecipitationAt`) and the level rains or thunders.
    fn raining(&self) -> bool {
        let host = &*self.host;
        let rain_biome = self
            .level
            .biome_at(host, self.pos)
            .and_then(|biome| self.level.biome_properties(host, &biome))
            .is_some_and(|biome| biome.has_precipitation && biome.temperature >= 0.15);
        rain_biome
            && (self.level.is_raining(host) == Some(true)
                || self.level.is_thundering(host) == Some(true))
    }

    fn fluid(&self, offset: [i32; 3]) -> Option<bool> {
        let tag = self.kind.fluid_tag()?;
        let fluid = self.level.fluid_state(&*self.host, self.at(offset))?;
        (!fluid.is_empty()
            && fluid.is_in_tag(self.host.tags(), tag.typed::<FluidKey>()) == Some(true))
        .then(|| fluid.is_source())
    }

    fn clear(&mut self, offset: [i32; 3]) {
        self.set_air(self.at(offset));
    }

    /// `BucketPickup.pickupBlock`, else air for a block that is not a bucket pickup (`FluidGen:90–94`).
    fn drain(&mut self, offset: [i32; 3]) {
        let (level, at) = (self.level, self.at(offset));
        let picked = self.host.transaction(|host, tx| {
            level
                .pickup_fluid(host, at, None, tx)
                .ok()
                .flatten()
                .ok_or(())
        });
        if picked.is_err() {
            self.set_air(at);
        }
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        self.level
            .with_random(self.host, |random| random.next_int_bound(bound))
            .unwrap_or(0)
    }
}

/// `Hydro:64`, `Therm:73`: the sound of a fluid being drunk, at the flower.
fn play_sound(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], kind: Kind) {
    let centre = pos.map(|c| f64::from(c) + 0.5);
    let (sound, volume, pitch) = match kind {
        Kind::Hydroangeas => (WATER_AMBIENT, 0.01, 0.5 + math_random() as f32 * 0.5),
        Kind::Thermalily => (THERMALILY_SOUND, 1.0, 1.0),
    };
    let _ = level.play_sound(
        host,
        sound,
        centre,
        SoundSource::Blocks,
        volume,
        pitch,
        None,
    );
}

/// Hydroangeas' decay (`Hydro:40–44`): break without drops, then a dead bush where one can survive.
fn decay(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let _ = level.destroy_block(host, pos, false, None, None, false);
    if let Some(bush) = default_state(&*host, DEAD_BUSH)
        && level.can_survive(&*host, pos, bush) == Ok(true)
    {
        let _ = level.set_block(host, pos, bush, UPDATE_ALL);
    }
}

pub struct FluidModule;

impl BotaniaModule for FluidModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&FluidWand)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&FluidWand)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let kind = kind_at(host, level, pos)?;
        let nbt = host.block_entity(level, pos)?.data(host)?;
        let time = level.game_time(host).unwrap_or(0);
        Some(read(kind, &nbt).readout(pos, time))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = WATER_TAG.set(r.tag_key(WATER));
        let _ = LAVA_TAG.set(r.tag_key(LAVA));
        for (kind, ty, floating_id) in [
            (Kind::Hydroangeas, HYDROANGEAS_TYPE, FLOATING_HYDROANGEAS_ID),
            (Kind::Thermalily, THERMALILY_TYPE, FLOATING_THERMALILY_ID),
        ] {
            kind.block().register(r);
            let ty = r
                .block_entity_type(ty)
                .blocks(&[kind.id(), floating_id])
                .build();
            let _ = r.block_entity_part(&ty, FluidPart(kind));
        }
        let key = r.block_key(THERMALILY_ID);
        r.block_part(key, ThermalilyComparator);
        let floating_key = r.block_key(FLOATING_THERMALILY_ID);
        r.block_part(floating_key, ThermalilyComparator);
    }
}

/// The wand side of both flowers: `BindableSpecialFlowerBlockEntity` and its `BindableFlowerWandHud`.
struct FluidWand;

impl BindableBlock for FluidWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        kind_at(host, level, pos).is_some()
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
        flowers::bind_to(host, level, pos, flowers::BindTarget::Collector, target)
    }
}

impl WandHudBlock for FluidWand {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        kind_at(host, level, pos).is_some()
    }

    /// `BindableFlowerWandHud.renderHUD` (`Bindable:210–220`): its box, then the complex mana HUD with the spreader icon.
    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        let Some(kind) = kind_at(host, level, pos) else {
            return;
        };
        if data.get(&key(KEY_MANA)).is_none() {
            return;
        }
        let saved = read(kind, data);
        let name = hud::block_name(kind.id());
        let [cx, cy] = hud::centre(draw);
        let left = (102.max(hud::width(draw, &name)) + 4) / 2;
        hud::hud_box(draw, [cx - left, cy + 8, cx + left + 20, cy + 30]);
        let valid = saved
            .flower
            .binding()
            .is_some_and(|at| flowers::would_be_valid(host, level, pos, saved.flower.target(), at));
        hud::complex_mana_hud(
            draw,
            kind.colour(),
            saved.flower.mana,
            kind.max_mana(),
            &name,
            spreader::item(),
            valid,
        );
    }
}

/// `SpecialFlowerBlockEntity.commonTick` for a fluid generator: tick, bind, transfer, drink.
struct FluidPart(Kind);

#[mod_api::sunrise_part]
impl BlockPart for FluidPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for FluidPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let kind = self.0;
        let Some((level, pos, mut saved)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), read(kind, view.nbt())))
        else {
            return;
        };
        let host = event.subject.host();
        let mut sync = saved.flower.tick_binding(&*host, level, pos);
        sync |= saved.flower.empty_into_collector(host, level) > 0;
        let tick = saved.tick(&mut Live {
            host,
            level,
            pos,
            kind,
        });
        if tick.sound {
            play_sound(event.subject.host(), level, pos, kind);
        }
        if tick.decayed {
            decay(event.subject.host(), level, pos);
            return;
        }
        state::write_back(event, saved.fields());
        if (sync || tick.sync)
            && let Some(handle) = event.subject.with_view(|view| view.handle())
        {
            let _ = handle.sync(event.subject.host());
        }
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(crate::content::flowers::floating::with_floating(
            event.entity.nbt(),
            compound(read(self.0, event.entity.nbt()).update_fields()),
        ))
    }
}

/// `Therm:78`: the block answers comparators with the cooldown strength.
struct ThermalilyComparator;

#[mod_api::sunrise_part]
impl BlockPart for ThermalilyComparator {
    fn has_analog_output(&self, _: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {
        event.output = true;
    }

    fn analog_output(&self, level: &mut dyn LevelRandomHost, event: &mut AnalogOutputEvent) {
        let pos = event.pos;
        event.output = level
            .block_entity([pos.x, pos.y, pos.z])
            .and_then(|entity| level.block_entity_data(entity))
            .map_or(0, |nbt| read(Kind::Thermalily, &nbt).comparator());
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, VecDeque};

    use super::*;
    use crate::content::flowers::{KEY_BINDING, KEY_TICKS_EXISTED};

    /// A scripted neighbourhood: cells of the generator's tag, the calls made on them and a queue of `next_int` answers.
    #[derive(Default)]
    struct Fake {
        raining: bool,
        cells: HashMap<[i32; 3], bool>,
        cleared: Vec<[i32; 3]>,
        drained: Vec<[i32; 3]>,
        ints: VecDeque<i32>,
        asked: Vec<i32>,
    }

    impl Fake {
        fn with(cells: &[([i32; 3], bool)]) -> Self {
            Self {
                cells: cells.iter().copied().collect(),
                ..Self::default()
            }
        }
    }

    impl Surroundings for Fake {
        fn raining(&self) -> bool {
            self.raining
        }

        fn fluid(&self, offset: [i32; 3]) -> Option<bool> {
            self.cells.get(&offset).copied()
        }

        fn clear(&mut self, offset: [i32; 3]) {
            self.cleared.push(offset);
            self.cells.remove(&offset);
        }

        fn drain(&mut self, offset: [i32; 3]) {
            self.drained.push(offset);
            self.cells.remove(&offset);
        }

        fn next_int(&mut self, bound: i32) -> i32 {
            self.asked.push(bound);
            self.ints.pop_front().unwrap_or(0)
        }
    }

    fn hydroangeas(mana: i32, ticks_existed: u32) -> SavedFluid {
        SavedFluid {
            flower: GeneratingFlower {
                mana,
                max_mana: 150,
                binding: None,
                ticks_existed,
            },
            burn_time: 0,
            cooldown: 0,
            specific: Specific::Hydroangeas { decay: 0 },
        }
    }

    fn thermalily(mana: i32, strength: i32) -> SavedFluid {
        SavedFluid {
            flower: GeneratingFlower {
                mana,
                max_mana: 750,
                binding: None,
                ticks_existed: 1,
            },
            burn_time: 0,
            cooldown: 0,
            specific: Specific::Thermalily { strength },
        }
    }

    /// One server tick as the part runs it: the counter first, then the flower.
    fn step(flower: &mut SavedFluid, world: &mut Fake) -> Tick {
        flower.flower.ticks_existed = flower.flower.ticks_existed.wrapping_add(1);
        flower.tick(world)
    }

    const SIDE: [i32; 3] = [1, 0, 0];

    #[test]
    fn the_cooldown_table_sums_to_its_total_and_rolls_by_walking_it() {
        assert_eq!(COOLDOWN_ROLL_PDF.iter().sum::<i32>(), COOLDOWN_ROLL_TOTAL);
        let mut seen = [0; 15];
        for roll in 0..COOLDOWN_ROLL_TOTAL {
            seen[roll_strength(roll) as usize - 1] += 1;
        }
        assert_eq!(seen, COOLDOWN_ROLL_PDF);
        assert_eq!(roll_strength(0), 1);
        assert_eq!(roll_strength(9), 1);
        assert_eq!(roll_strength(10), 2);
        assert_eq!(roll_strength(14), 2);
        assert_eq!(roll_strength(15), 3);
        assert_eq!(roll_strength(39), 15);
    }

    #[test]
    fn the_shuffle_is_javas_and_always_a_permutation() {
        let mut order = [0, 1, 2, 3, 4, 5, 6, 7];
        shuffle(&mut order, |_| 0);
        assert_eq!(order, [1, 2, 3, 4, 5, 6, 7, 0]);
        let mut order = [0, 1, 2, 3, 4, 5, 6, 7];
        let mut asked = Vec::new();
        shuffle(&mut order, |bound| {
            asked.push(bound);
            bound - 1
        });
        assert_eq!(order, [0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(asked, [8, 7, 6, 5, 4, 3, 2]);
        for seed in 0..64 {
            let mut order = [0, 1, 2, 3, 4, 5, 6, 7];
            let mut state = seed;
            shuffle(&mut order, |bound| {
                state = (state * 31 + 7) % 1009;
                state % bound
            });
            let mut sorted = order;
            sorted.sort_unstable();
            assert_eq!(sorted, [0, 1, 2, 3, 4, 5, 6, 7]);
        }
    }

    #[test]
    fn the_kinds_carry_the_spec_numbers() {
        assert_eq!(Kind::Hydroangeas.max_mana(), 150);
        assert_eq!(Kind::Thermalily.max_mana(), 750);
        assert_eq!(Kind::Hydroangeas.colour(), 0x532FE0);
        assert_eq!(Kind::Thermalily.colour(), 0xD03C00);
        assert_eq!(
            (
                Kind::Hydroangeas.start_burn_time(),
                Kind::Hydroangeas.mana_per_tick()
            ),
            (40, 1)
        );
        assert_eq!(
            (
                Kind::Thermalily.start_burn_time(),
                Kind::Thermalily.mana_per_tick()
            ),
            (600, 45)
        );
        assert_eq!(Kind::Hydroangeas.generation_delay(false), 3);
        assert_eq!(Kind::Hydroangeas.generation_delay(true), 2);
        assert_eq!(Kind::Thermalily.generation_delay(false), 1);
        assert_eq!(Kind::Thermalily.generation_delay(true), 1);
        assert_eq!(Kind::Hydroangeas.id(), "botania:hydroangeas");
        assert_eq!(Kind::Thermalily.id(), "botania:thermalily");
    }

    #[test]
    fn a_lone_water_source_is_drunk_for_forty_ticks_and_thirteen_or_fourteen_mana() {
        for start in 0..6 {
            let mut flower = hydroangeas(0, start);
            let mut world = Fake::with(&[(SIDE, true)]);
            let first = step(&mut flower, &mut world);
            assert_eq!(world.drained, [SIDE]);
            assert!(world.cleared.is_empty());
            assert_eq!(flower.burn_time, 40);
            assert_eq!(flower.cooldown, 0);
            assert!(first.sound && first.sync);
            assert_eq!(flower.flower.mana, 0, "the start tick adds nothing");
            for _ in 0..40 {
                step(&mut flower, &mut world);
            }
            assert_eq!(flower.burn_time, 0);
            assert!(
                (13..=14).contains(&flower.flower.mana),
                "start {start}: {}",
                flower.flower.mana
            );
        }
    }

    #[test]
    fn rain_makes_it_one_mana_every_two_ticks() {
        let mut flower = hydroangeas(0, 0);
        let mut world = Fake::with(&[(SIDE, true)]);
        world.raining = true;
        step(&mut flower, &mut world);
        for _ in 0..40 {
            step(&mut flower, &mut world);
        }
        assert_eq!(flower.flower.mana, 20);
    }

    #[test]
    fn the_start_tick_does_not_burn_and_the_flower_looks_again_at_once() {
        let mut flower = hydroangeas(0, 0);
        let mut world = Fake::with(&[(SIDE, true), ([-1, 0, 0], true)]);
        step(&mut flower, &mut world);
        for _ in 0..39 {
            step(&mut flower, &mut world);
        }
        assert_eq!(flower.burn_time, 1);
        assert_eq!(world.drained.len(), 1);
        let last = step(&mut flower, &mut world);
        assert_eq!(flower.burn_time, 0);
        assert!(last.sync && !last.sound);
        let again = step(&mut flower, &mut world);
        assert!(again.sound);
        assert_eq!(world.drained.len(), 2);
        assert_eq!(flower.burn_time, 40);
    }

    #[test]
    fn water_with_two_water_neighbours_is_kept_but_still_burns() {
        let mut flower = hydroangeas(0, 0);
        let mut world = Fake::with(&[(SIDE, true), ([2, 0, 0], true), ([1, 1, 0], true)]);
        world.ints = VecDeque::from([0; 7]);
        let tick = step(&mut flower, &mut world);
        assert!(world.drained.is_empty() && world.cleared.is_empty());
        assert_eq!(flower.burn_time, 40);
        assert!(tick.sound);
    }

    #[test]
    fn one_water_neighbour_is_not_enough_to_keep_it() {
        let mut flower = hydroangeas(0, 0);
        let mut world = Fake::with(&[(SIDE, true), ([1, -1, 0], true)]);
        step(&mut flower, &mut world);
        assert_eq!(world.drained, [SIDE]);
    }

    #[test]
    fn flowing_water_counts_as_a_neighbour_as_the_jar_counts_it() {
        let mut flower = hydroangeas(0, 0);
        let mut world = Fake::with(&[(SIDE, true), ([2, 0, 0], false), ([1, 0, 1], false)]);
        step(&mut flower, &mut world);
        assert!(world.drained.is_empty());
        assert_eq!(flower.burn_time, 40);
    }

    #[test]
    fn flowing_water_is_never_drunk() {
        let mut flower = hydroangeas(0, 0);
        let mut world = Fake::with(&[(SIDE, false)]);
        let tick = step(&mut flower, &mut world);
        assert!(!tick.sound && !tick.sync);
        assert_eq!(flower.burn_time, 0);
        assert!(world.drained.is_empty());
    }

    #[test]
    fn only_the_eight_horizontal_neighbours_are_looked_at() {
        for offset in [[0, 1, 0], [0, -1, 0], [2, 0, 0], [0, 0, -2], [0, 0, 0]] {
            let mut flower = hydroangeas(0, 0);
            let mut world = Fake::with(&[(offset, true)]);
            assert!(!step(&mut flower, &mut world).sound, "{offset:?}");
        }
        for offset in OFFSETS {
            let mut flower = hydroangeas(0, 0);
            let mut world = Fake::with(&[(offset, true)]);
            assert!(step(&mut flower, &mut world).sound, "{offset:?}");
        }
        assert_eq!(OFFSETS.len(), 8);
        assert!(OFFSETS.iter().all(|o| o[1] == 0 && *o != [0, 0, 0]));
    }

    #[test]
    fn the_shuffle_picks_which_neighbour_goes_first() {
        let cells = [([0, 0, 1], true), ([1, 0, 0], true)];
        let mut flower = hydroangeas(0, 0);
        let mut world = Fake::with(&cells);
        step(&mut flower, &mut world);
        // All-zero answers rotate the order, so the second offset is tried first.
        assert_eq!(world.drained, [[1, 0, 0]]);
        assert_eq!(world.asked, [8, 7, 6, 5, 4, 3, 2]);
    }

    #[test]
    fn a_full_flower_drinks_nothing() {
        let mut flower = hydroangeas(150, 0);
        let mut world = Fake::with(&[(SIDE, true)]);
        let tick = step(&mut flower, &mut world);
        assert!(!tick.sound);
        assert!(world.drained.is_empty());
        assert_eq!(flower.burn_time, 0);
    }

    #[test]
    fn mana_clamps_to_the_buffer_while_burning() {
        let mut flower = hydroangeas(149, 0);
        flower.burn_time = 10;
        let mut world = Fake::default();
        for _ in 0..10 {
            step(&mut flower, &mut world);
        }
        assert_eq!(flower.flower.mana, 150);
    }

    #[test]
    fn a_burning_flower_does_not_look_for_more_fluid() {
        let mut flower = hydroangeas(0, 0);
        flower.burn_time = 5;
        let mut world = Fake::with(&[(SIDE, true)]);
        let tick = step(&mut flower, &mut world);
        assert!(!tick.sound);
        assert!(world.drained.is_empty());
        assert_eq!(flower.burn_time, 4);
    }

    #[test]
    fn hydroangeas_decays_only_past_seventy_two_thousand_ticks() {
        let mut flower = hydroangeas(0, 0);
        flower.specific = Specific::Hydroangeas { decay: 71_998 };
        let mut world = Fake::default();
        assert!(!step(&mut flower, &mut world).decayed);
        assert!(!step(&mut flower, &mut world).decayed);
        assert_eq!(flower.specific, Specific::Hydroangeas { decay: 72_000 });
        assert!(step(&mut flower, &mut world).decayed);
        assert_eq!(flower.specific, Specific::Hydroangeas { decay: 72_001 });
    }

    #[test]
    fn the_decay_counter_counts_every_tick_even_while_burning() {
        let mut flower = hydroangeas(0, 0);
        flower.burn_time = 3;
        let mut world = Fake::default();
        for _ in 0..5 {
            step(&mut flower, &mut world);
        }
        assert_eq!(flower.specific, Specific::Hydroangeas { decay: 5 });
    }

    #[test]
    fn the_decay_counter_does_not_overflow() {
        let mut flower = hydroangeas(0, 0);
        flower.specific = Specific::Hydroangeas { decay: i32::MAX };
        assert!(step(&mut flower, &mut Fake::default()).decayed);
        assert_eq!(flower.specific, Specific::Hydroangeas { decay: i32::MAX });
    }

    #[test]
    fn thermalily_never_decays() {
        let mut flower = thermalily(0, 15);
        let mut world = Fake::default();
        for _ in 0..10 {
            assert!(!step(&mut flower, &mut world).decayed);
        }
    }

    #[test]
    fn lava_is_replaced_by_air_without_a_neighbour_count() {
        let mut flower = thermalily(0, 15);
        let mut world = Fake::with(&[(SIDE, true), ([2, 0, 0], true), ([1, 1, 0], true)]);
        world.ints = VecDeque::from([0, 0, 0, 0, 0, 0, 0, 12]);
        let tick = step(&mut flower, &mut world);
        assert_eq!(world.cleared, [SIDE]);
        assert!(world.drained.is_empty());
        assert!(tick.sound && tick.sync);
        assert_eq!(flower.burn_time, 600);
    }

    #[test]
    fn a_fresh_burn_rolls_the_strength_and_sets_the_cooldown() {
        let mut flower = thermalily(0, 15);
        let mut world = Fake::with(&[(SIDE, true)]);
        // Seven shuffle answers, then the roll: 15 walks past 10 and 5 to index 2, so strength 3.
        world.ints = VecDeque::from([0, 0, 0, 0, 0, 0, 0, 15]);
        step(&mut flower, &mut world);
        assert_eq!(world.asked.last(), Some(&40));
        assert_eq!(flower.specific, Specific::Thermalily { strength: 2 + 1 });
        assert_eq!(flower.cooldown, 1200);
        assert_eq!(flower.burn_time, 600);
    }

    #[test]
    fn burning_makes_forty_five_mana_a_tick_up_to_the_buffer() {
        let mut flower = thermalily(0, 15);
        let mut world = Fake::with(&[(SIDE, true)]);
        step(&mut flower, &mut world);
        step(&mut flower, &mut world);
        assert_eq!(flower.flower.mana, 45);
        for _ in 0..30 {
            step(&mut flower, &mut world);
        }
        assert_eq!(flower.flower.mana, 750);
        assert_eq!(flower.burn_time, 600 - 31);
    }

    #[test]
    fn the_cooldown_runs_only_while_not_burning() {
        let mut flower = thermalily(750, 4);
        flower.cooldown = 10;
        flower.burn_time = 3;
        let mut world = Fake::default();
        for _ in 0..3 {
            step(&mut flower, &mut world);
        }
        assert_eq!(flower.cooldown, 10);
        assert_eq!(flower.burn_time, 0);
        step(&mut flower, &mut world);
        assert_eq!(flower.cooldown, 9);
        for _ in 0..20 {
            step(&mut flower, &mut world);
        }
        assert_eq!(flower.cooldown, 0);
    }

    #[test]
    fn lava_during_a_cooldown_is_used_up_and_restarts_it_at_the_old_strength() {
        let mut flower = thermalily(0, 5);
        flower.cooldown = 50;
        let mut world = Fake::with(&[(SIDE, true)]);
        let tick = step(&mut flower, &mut world);
        assert!(tick.sound);
        assert_eq!(world.cleared, [SIDE]);
        assert_eq!(flower.burn_time, 0);
        assert_eq!(flower.cooldown, 2000, "400 x the kept strength 5");
        assert_eq!(flower.specific, Specific::Thermalily { strength: 5 });
        assert_eq!(world.asked.iter().filter(|b| **b == 40).count(), 0);
    }

    #[test]
    fn the_cooldown_decrements_before_a_scan_so_the_last_tick_can_still_start_a_burn() {
        let mut flower = thermalily(0, 2);
        flower.cooldown = 1;
        let mut world = Fake::with(&[(SIDE, true)]);
        step(&mut flower, &mut world);
        assert_eq!(flower.burn_time, 600);
        assert_eq!(world.asked.last(), Some(&40), "a fresh roll");
    }

    #[test]
    fn hydroangeas_never_has_a_cooldown() {
        let mut flower = hydroangeas(0, 0);
        let mut world = Fake::with(&[(SIDE, true)]);
        step(&mut flower, &mut world);
        assert_eq!(flower.cooldown, 0);
        assert!(!world.asked.contains(&40));
    }

    #[test]
    fn the_comparator_is_zero_while_burning_and_the_strength_otherwise() {
        let mut flower = thermalily(0, 9);
        assert_eq!(flower.comparator(), 9);
        flower.burn_time = 1;
        assert_eq!(flower.comparator(), 0);
        flower.burn_time = 0;
        flower.cooldown = 800;
        assert_eq!(flower.comparator(), 9);
        assert_eq!(hydroangeas(0, 0).comparator(), 0);
        assert_eq!(read(Kind::Thermalily, &Compound::new()).comparator(), 15);
    }

    #[test]
    fn the_readouts_have_the_s5_formats() {
        let mut flower = hydroangeas(12, 4);
        flower.burn_time = 7;
        flower.cooldown = 0;
        flower.specific = Specific::Hydroangeas { decay: 5 };
        flower.flower.binding = Some([3, 64, -3]);
        assert_eq!(
            flower.readout([1, 64, -3], 99),
            "Hydroangeas at [1, 64, -3]: 12/150 mana, binding [3, 64, -3], burn 7, cooldown 0, decay 5, t=99"
        );
        let mut lily = thermalily(300, 6);
        lily.burn_time = 20;
        lily.cooldown = 2400;
        assert_eq!(
            lily.readout([0, 70, 0], 3),
            "Thermalily at [0, 70, 0]: 300/750 mana, binding none, burn 20, cooldown 2400, strength 6, t=3"
        );
    }

    #[test]
    fn the_blocks_load_their_own_compounds_for_the_readout() {
        let nbt = compound(thermalily(10, 3).fields());
        assert!(
            HYDROANGEAS
                .load(&nbt)
                .readout([0, 0, 0], 0)
                .starts_with("Hydroangeas at")
        );
        assert!(
            THERMALILY
                .load(&nbt)
                .readout([0, 0, 0], 0)
                .contains("strength 3")
        );
    }

    #[test]
    fn a_saved_flower_round_trips_through_its_compound() {
        let mut flower = hydroangeas(33, 41);
        flower.burn_time = 17;
        flower.cooldown = 4;
        flower.specific = Specific::Hydroangeas { decay: 12_345 };
        flower.flower.binding = Some([-30_000_000, -64, 29_999_999]);
        assert_eq!(read(Kind::Hydroangeas, &compound(flower.fields())), flower);
        let mut lily = thermalily(700, 11);
        lily.burn_time = 599;
        lily.cooldown = 4400;
        lily.flower.ticks_existed = 1;
        assert_eq!(read(Kind::Thermalily, &compound(lily.fields())), lily);
    }

    #[test]
    fn each_flower_saves_its_own_key_and_not_the_others() {
        let hydro = compound(hydroangeas(0, 0).fields());
        assert!(hydro.get(&key(KEY_PASSIVE_DECAY_TICKS)).is_some());
        assert!(hydro.get(&key(KEY_COOLDOWN_STRENGTH)).is_none());
        let lily = compound(thermalily(0, 3).fields());
        assert_eq!(lily.get(&key(KEY_COOLDOWN_STRENGTH)), Some(&Tag::Int(3)));
        assert!(lily.get(&key(KEY_PASSIVE_DECAY_TICKS)).is_none());
        for nbt in [&hydro, &lily] {
            for name in [KEY_BURN_TIME, KEY_COOLDOWN, KEY_MANA, KEY_TICKS_EXISTED] {
                assert!(nbt.get(&key(name)).is_some(), "{name}");
            }
        }
    }

    #[test]
    fn missing_keys_read_as_zero_and_a_fresh_thermalily_as_fifteen() {
        let empty = Compound::new();
        let hydro = read(Kind::Hydroangeas, &empty);
        assert_eq!(
            (hydro.burn_time, hydro.cooldown, hydro.specific),
            (0, 0, Specific::Hydroangeas { decay: 0 })
        );
        assert_eq!(hydro.flower.max_mana, 150);
        let lily = read(Kind::Thermalily, &empty);
        assert_eq!(lily.specific, Specific::Thermalily { strength: 15 });
        assert_eq!(lily.flower.max_mana, 750);
        let zero = compound(vec![(KEY_COOLDOWN_STRENGTH, Tag::Int(0))]);
        assert_eq!(
            read(Kind::Thermalily, &zero).specific,
            Specific::Thermalily { strength: 0 }
        );
    }

    #[test]
    fn reads_clamp_mana_to_the_buffer_and_refuse_negative_timers() {
        let nbt = compound(vec![
            (KEY_MANA, Tag::Int(5_000)),
            (KEY_BURN_TIME, Tag::Int(-4)),
            (KEY_COOLDOWN, Tag::Int(-9)),
        ]);
        let hydro = read(Kind::Hydroangeas, &nbt);
        assert_eq!(hydro.flower.mana, 150);
        assert_eq!((hydro.burn_time, hydro.cooldown), (0, 0));
        assert_eq!(read(Kind::Thermalily, &nbt).flower.mana, 750);
    }

    #[test]
    fn the_update_tag_clears_a_binding_and_carries_the_burn() {
        let mut flower = hydroangeas(0, 0);
        flower.burn_time = 9;
        let fields = flower.update_fields();
        assert!(fields.contains(&(KEY_BINDING, Tag::Compound(Compound::new()))));
        assert!(fields.contains(&(KEY_BURN_TIME, Tag::Int(9))));
        let mut client = compound(vec![(KEY_BINDING, flowers::pos_tag([1, 2, 3]))]);
        for (name, tag) in fields {
            client.insert(key(name), tag);
        }
        assert_eq!(read(Kind::Hydroangeas, &client).flower.binding, None);
    }

    #[test]
    fn receiving_mana_clamps_and_answers_the_change() {
        let mut flower = hydroangeas(140, 0);
        assert_eq!(flower.receive(30), 10);
        assert_eq!(flower.receive(-500), -150);
        assert!(!flower.can_receive_from_bursts());
        assert!(thermalily(750, 1).is_full());
    }

    #[test]
    fn ticks_existed_keeps_javas_int_bits_and_its_remainder() {
        let mut flower = hydroangeas(0, u32::MAX);
        flower.burn_time = 5;
        // -1 % 3 is -1 in Java, as in Rust: not a multiple, no mana.
        flower.tick(&mut Fake::default());
        assert_eq!(flower.flower.mana, 0);
        flower.flower.ticks_existed = (-3_i32).cast_unsigned();
        flower.tick(&mut Fake::default());
        assert_eq!(flower.flower.mana, 1);
        assert_eq!(
            compound(flower.fields()).get(&key(KEY_TICKS_EXISTED)),
            Some(&Tag::Int(-3))
        );
    }
}
