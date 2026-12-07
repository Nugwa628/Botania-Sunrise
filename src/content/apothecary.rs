//! The Petal Apothecary (`PetalApothecaryBlockEntity`): fluid, thrown items, crafting (s3.md §2; lane s3-apothecary).
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};

use mod_api::{
    self, AnalogOutputEvent, BlockEntityPart, BlockEntityRef, BlockEntityTickEvent,
    BlockEntityUpdateTagEvent, BlockKey, BlockPart, BlockState, BlockUpdateFlags, Compound,
    GameEventContext, Hand, HasAnalogOutputEvent, Host, HostBlockStates, HostSide, Identifier,
    InteractionResult, ItemEntityRef, ItemStack, LegacyRandomSource, LevelHost, LevelRandomHost,
    LevelRef, OnDestroyedByPlayerEvent, PlayerRef, RandomSource, Registrar, RegistrationContext,
    ServerHost, SoundSource, Tag, UseItemOnEvent, UseWithoutItemEvent,
};

use crate::client::fx::{SPARKLE, SparkleData};
use crate::module::BotaniaModule;
use crate::recipes::apothecary::MAX_INPUTS;
use crate::recipes::core::{
    self, ApothecaryRecipe, INVENTORY_KEY, Machine, SLOT_KEY, award, flags, set_flag, spawn_output,
    thrown_items,
};
use crate::state::{self as nbt_state, key};

/// `BotaniaBlocks.defaultAltar`, the block and its item.
pub const ID: &str = "botania:apothecary_default";
const TYPE: &str = "apothecary_default";
const NAME: &str = "Petal Apothecary";

/// The block-state property upstream's `PetalApothecaryBlock.FLUID` is.
pub const FLUID_PROPERTY: &str = "fluid";

/// `botania:altar_craft` (`BotaniaSounds.altarCraft`), played by the craft (`Apoth:279–289`).
pub const CRAFT_SOUND: &str = "botania:altar_craft";

const SPLASH_SOUND: &str = "minecraft:entity.generic.splash";
const FLUID_PLACE: &str = "minecraft:fluid_place";
const FLUID_PICKUP: &str = "minecraft:fluid_pickup";
const BLOCK_CHANGE: &str = "minecraft:block_change";
const BLOCK_ACTIVATE: &str = "minecraft:block_activate";
const BUCKET: &str = "minecraft:bucket";
const WATER_BUCKET: &str = "minecraft:water_bucket";
const LAVA_BUCKET: &str = "minecraft:lava_bucket";
/// Vanilla's buckets of water with a mob in them; the apothecary takes only their water.
const MOB_BUCKETS: [&str; 6] = [
    "minecraft:pufferfish_bucket",
    "minecraft:salmon_bucket",
    "minecraft:cod_bucket",
    "minecraft:tropical_fish_bucket",
    "minecraft:axolotl_bucket",
    "minecraft:tadpole_bucket",
];
/// Other fluid containers (`isFluidContainer`), which never go in.
const EMPTY_CONTAINERS: [&str; 3] = [
    BUCKET,
    "minecraft:milk_bucket",
    "minecraft:powder_snow_bucket",
];

/// `saveLastRecipe`'s 400 ticks.
const KEEP_TICKS: u32 = 400;
/// Lava sets a thrown item on fire for 100 seconds (`Apoth:100–102`).
const FIRE_TICKS: i32 = 2000;
/// Vanilla's precipitation pick (1/16 per chunk × 1/256 per cell) times Botania's 1/20 (s3.md §2.5).
const RAIN_CHANCE: i32 = 81_920;
/// The craft effect's sparkles (`Apoth:279–289`).
const CRAFT_SPARKLES: usize = 25;
/// Player inventory slots a refill takes from: main, armour and offhand.
const INVENTORY_SLOTS: std::ops::RangeInclusive<u32> = 0..=40;

static BLOCK: OnceLock<BlockKey> = OnceLock::new();

/// The last craft (`lastRecipe`, `recipeKeepTicks`), transient as upstream keeps it.
struct LastRecipe {
    inputs: Vec<ItemStack>,
    recipe: String,
    ticks: u32,
}

static LAST: LazyLock<Mutex<HashMap<BlockEntityRef, LastRecipe>>> = LazyLock::new(Mutex::default);

/// The craft effect's offsets come from `Math.random()` upstream, a stream apart from the level's.
static FX_RANDOM: LazyLock<Mutex<LegacyRandomSource>> = LazyLock::new(|| {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    Mutex::new(LegacyRandomSource::new(nanos as i64))
});

fn with_last<R>(f: impl FnOnce(&mut HashMap<BlockEntityRef, LastRecipe>) -> R) -> R {
    f(&mut LAST.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The bucket of fluid an item empties into an empty apothecary, if it is one.
#[must_use]
pub fn bucket_fluid(id: &str) -> Option<Fluid> {
    match id {
        WATER_BUCKET => Some(Fluid::Water),
        LAVA_BUCKET => Some(Fluid::Lava),
        _ if MOB_BUCKETS.contains(&id) => Some(Fluid::Water),
        _ => None,
    }
}

/// How `collideEntityItem` sorts a thrown item by its id.
#[must_use]
pub fn thrown_kind(id: &str) -> Thrown {
    if let Some(fluid) = bucket_fluid(id) {
        Thrown::FilledBucket(fluid)
    } else if EMPTY_CONTAINERS.contains(&id) {
        Thrown::Container
    } else {
        Thrown::Other
    }
}

/// A slot's saved item as a stack.
fn stack_of(host: &dyn Host, item: &Compound) -> Option<ItemStack> {
    ItemStack::from_nbt(host, item)
}

fn item_id(host: &dyn Host, stack: &ItemStack) -> String {
    stack.item().id(host).unwrap_or_default().to_owned()
}

fn item_named(host: &dyn Host, id: &str) -> Option<ItemStack> {
    let key = host.item_key(&Identifier::parse(id).ok()?)?;
    Some(ItemStack::of(key))
}

fn centre(pos: [i32; 3]) -> [f64; 3] {
    pos.map(|c| f64::from(c) + 0.5)
}

/// The first recipe the filled slots match, as upstream takes the recipe manager's first (`Apoth:105`).
fn matching(host: &dyn Host, inputs: &[ItemStack]) -> Option<usize> {
    core::apothecary()
        .iter()
        .position(|recipe| recipe.matches(host, inputs))
}

fn recipe_named(id: &str) -> Option<usize> {
    core::apothecary().iter().position(|recipe| recipe.id == id)
}

/// The apothecary's live state through one server call.
struct Apothecary {
    level: LevelRef,
    pos: [i32; 3],
    state: BlockState,
    fluid: Fluid,
    handle: BlockEntityRef,
    slots: Slots,
    dirty: bool,
}

impl Apothecary {
    fn at(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<Self> {
        let state = level.block_state(host, pos)?;
        let fluid = Fluid::of(host, state)?;
        let handle = host.block_entity(level, pos)?;
        let slots = Slots::read(&handle.data(host)?);
        Some(Self {
            level,
            pos,
            state,
            fluid,
            handle,
            slots,
            dirty: false,
        })
    }

    fn inputs(&self, host: &dyn Host) -> Vec<ItemStack> {
        self.slots
            .0
            .iter()
            .flatten()
            .filter_map(|item| stack_of(host, item))
            .collect()
    }

    fn game_event(&self, host: &mut dyn ServerHost, event: &str, source: Option<PlayerRef>) {
        let context = GameEventContext {
            source_entity: source.map(PlayerRef::entity),
            ..GameEventContext::default()
        };
        self.level
            .game_event(host, event, centre(self.pos), context);
    }

    fn play(&self, host: &mut dyn ServerHost, sound: &str, at: [f64; 3], volume: f32, pitch: f32) {
        self.level
            .play_sound(host, sound, at, SoundSource::Blocks, volume, pitch, None);
    }

    /// `setFluid`: the block state with flags 3, which clients see.
    fn set_fluid(&mut self, host: &mut dyn ServerHost, fluid: Fluid) -> bool {
        let next = {
            let states = host.block_states();
            self.state.with(&states, FLUID_PROPERTY, fluid.name()).ok()
        };
        let Some(next) = next else {
            return false;
        };
        let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS;
        if self.level.set_block(host, self.pos, next, flags) != Ok(true) {
            return false;
        }
        self.state = next;
        self.fluid = fluid;
        true
    }

    /// `collideEntityItem` for one thrown item (`Apoth:70–157`).
    fn collide(&mut self, host: &mut dyn ServerHost, item: ItemEntityRef) {
        let Some(stack) = item.with_stack(host, |stack| stack.project()).flatten() else {
            return;
        };
        let thrown = thrown_kind(&item_id(host, &stack));
        let flagged = flags(host, item).apothecary_spawned;
        let inputs = self.inputs(host);
        let recipes = core::apothecary();
        let craft = if self.fluid == Fluid::Water {
            matching(host, &inputs).filter(|&at| recipes[at].is_reagent(host, &stack))
        } else {
            None
        };
        let last_reagent = with_last(|last| {
            last.get(&self.handle)
                .and_then(|last| recipe_named(&last.recipe))
        })
        .is_some_and(|at| recipes[at].is_reagent(host, &stack));
        match decide(
            self.fluid,
            thrown,
            flagged,
            &self.slots,
            craft.is_some(),
            last_reagent,
        ) {
            Decision::Fill(fluid) => self.fill(host, item, fluid),
            Decision::Ignite => {
                let entity = item.entity();
                if entity
                    .fire_ticks(host)
                    .is_some_and(|ticks| ticks < FIRE_TICKS)
                {
                    entity.set_remaining_fire_ticks(host, FIRE_TICKS);
                }
            }
            Decision::Craft => {
                if let Some(at) = craft {
                    self.craft(host, item, stack, &recipes[at], inputs);
                }
            }
            Decision::Insert => self.insert(host, item, stack),
            Decision::Ignore => {}
        }
    }

    fn fill(&mut self, host: &mut dyn ServerHost, item: ItemEntityRef, fluid: Fluid) {
        let Some(bucket) = item_named(host, BUCKET) else {
            return;
        };
        if item.set_stack(host, Some(bucket)) != Ok(true) {
            return;
        }
        set_flag(host, item, Machine::Apothecary);
        if self.set_fluid(host, fluid) {
            self.game_event(host, FLUID_PLACE, None);
        }
    }

    fn craft(
        &mut self,
        host: &mut dyn ServerHost,
        item: ItemEntityRef,
        reagent: ItemStack,
        recipe: &ApothecaryRecipe,
        inputs: Vec<ItemStack>,
    ) {
        with_last(|last| {
            last.insert(
                self.handle,
                LastRecipe {
                    inputs,
                    recipe: recipe.id.clone(),
                    ticks: KEEP_TICKS,
                },
            )
        });
        self.slots = Slots::default();
        self.dirty = true;
        let _ = item.set_stack(host, reagent.shrink(1));
        let _ = spawn_output(
            host,
            self.level,
            self.pos,
            recipe.output.clone(),
            Machine::Apothecary,
        );
        award(host, item, &recipe.id);
        // No fluid game event for the craft's emptying (`Apoth:126`).
        self.set_fluid(host, Fluid::Empty);
        self.game_event(host, BLOCK_ACTIVATE, None);
        self.craft_effect(host);
    }

    /// The craft's block event 1: 25 sparkles of random size and colour, and the craft sound (`Apoth:279–289`).
    fn craft_effect(&self, host: &mut dyn ServerHost) {
        let [x, y, z] = self.pos.map(f64::from);
        if let Some(sparkle) = SPARKLE.get() {
            for _ in 0..CRAFT_SPARKLES {
                let [size, r, g, b] = self
                    .level
                    .with_random(host, |random| std::array::from_fn(|_| random.next_float()))
                    .unwrap_or([0.5; 4]);
                let options = sparkle.options(SparkleData {
                    size,
                    r,
                    g,
                    b,
                    m: 10,
                });
                let [dx, dz] = {
                    let mut random = FX_RANDOM.lock().unwrap_or_else(PoisonError::into_inner);
                    [
                        random.next_double() * 0.4 - 0.2,
                        random.next_double() * 0.4 - 0.2,
                    ]
                };
                let at = [x + 0.5 + dx, y + 1.0, z + 0.5 + dz];
                self.level
                    .send_particles(host, &options, None, at, [0.0; 3], 0.0, 0);
            }
        }
        self.play(host, CRAFT_SOUND, [x, y, z], 1.0, 1.0);
    }

    /// One item into the first empty slot (`Apoth:135–152`).
    fn insert(&mut self, host: &mut dyn ServerHost, item: ItemEntityRef, stack: ItemStack) {
        let Some(slot) = self.slots.first_empty() else {
            return;
        };
        let mut one = stack.clone();
        if one.set_count(1).is_err() {
            return;
        }
        let Some(saved) = one.to_nbt(host) else {
            return;
        };
        if item.set_stack(host, stack.shrink(1)).is_err() {
            return;
        }
        self.slots.0[slot] = Some(saved);
        self.dirty = true;
        item.entity().play_sound(host, SPLASH_SOUND, 0.1, 10.0);
        self.game_event(host, BLOCK_CHANGE, None);
        with_last(|last| last.remove(&self.handle));
    }

    /// `handlePrecipitation`, emulated in the tick (s3.md §2.5, engine gap 1).
    fn rain(&mut self, host: &mut dyn ServerHost) {
        let [x, y, z] = self.pos;
        if self.fluid == Fluid::Empty
            && self.level.is_raining_at(host, [x, y + 1, z]) == Some(true)
            && self
                .level
                .with_random(host, |random| random.next_int_bound(RAIN_CHANCE))
                == Some(0)
            && self.set_fluid(host, Fluid::Water)
        {
            self.game_event(host, BLOCK_CHANGE, None);
        }
    }

    /// Save changed slots and send them to clients.
    fn save(&mut self, host: &mut dyn ServerHost) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let mut data = Compound::new();
        data.insert(key(INVENTORY_KEY), self.slots.tag());
        nbt_state::merge_data(host, self.level, self.pos, data);
        let _ = self.handle.sync(host);
    }
}

/// `recipeKeepTicks`' countdown; the remembered recipe goes at zero.
fn count_down(handle: BlockEntityRef) {
    with_last(|last| {
        if let Some(entry) = last.get_mut(&handle) {
            entry.ticks = entry.ticks.saturating_sub(1);
            if entry.ticks == 0 {
                last.remove(&handle);
            }
        }
    });
}

/// `PetalApothecary.State`, spelled as the `fluid` property's values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fluid {
    Empty,
    Water,
    Lava,
}

impl Fluid {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Water => "water",
            Self::Lava => "lava",
        }
    }

    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Empty, Self::Water, Self::Lava]
            .into_iter()
            .find(|fluid| fluid.name() == name)
    }

    /// The fluid a state of the apothecary holds; `None` for another block's state.
    #[must_use]
    pub fn of(host: &dyn Host, state: BlockState) -> Option<Self> {
        if Some(&state.block()) != BLOCK.get() {
            return None;
        }
        let states = host.block_states();
        state
            .property(&states, FLUID_PROPERTY)
            .ok()
            .flatten()
            .and_then(Self::parse)
    }

    /// `PetalApothecaryBlock.getAnalogOutputSignal` (`ApothBlock:226–231`).
    #[must_use]
    pub const fn comparator(self) -> i32 {
        if matches!(self, Self::Water) { 15 } else { 0 }
    }
}

/// The 16 one-item slots as saved (`Items`, each entry an item compound with a byte `Slot`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slots(pub [Option<Compound>; MAX_INPUTS]);

impl Slots {
    /// `ContainerHelper.loadAllItems`: entries out of range or without a compound are skipped.
    #[must_use]
    pub fn read(nbt: &Compound) -> Self {
        let mut slots = Self::default();
        let Some(Tag::List(entries)) = nbt.get(&key(INVENTORY_KEY)) else {
            return slots;
        };
        for entry in entries {
            let Tag::Compound(item) = entry else {
                continue;
            };
            let slot = match item.get(&key(SLOT_KEY)) {
                Some(Tag::Byte(slot)) => usize::try_from(*slot).ok(),
                _ => None,
            };
            if let Some(slot) = slot.filter(|slot| *slot < MAX_INPUTS) {
                let mut item = item.clone();
                item.remove(&key(SLOT_KEY));
                slots.0[slot] = Some(item);
            }
        }
        slots
    }

    /// `ContainerHelper.saveAllItems`: the filled slots, in order, each with its `Slot` byte.
    #[must_use]
    pub fn tag(&self) -> Tag {
        let entries = self
            .0
            .iter()
            .enumerate()
            .filter_map(|(slot, item)| {
                let mut item = item.clone()?;
                item.insert(key(SLOT_KEY), Tag::Byte(slot as i8));
                Some(Tag::Compound(item))
            })
            .collect();
        Tag::List(entries)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }

    /// Whether the last slot is taken: upstream then refuses any new item (`Apoth:135–152`).
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.0[MAX_INPUTS - 1].is_some()
    }

    /// The first empty slot, where a thrown item goes.
    #[must_use]
    pub fn first_empty(&self) -> Option<usize> {
        self.0.iter().position(Option::is_none)
    }

    /// The last filled slot, which an empty hand takes back (`InventoryHelper.withdrawFromInventory`).
    #[must_use]
    pub fn last_filled(&self) -> Option<usize> {
        self.0.iter().rposition(Option::is_some)
    }

    /// Each filled slot's item id, in slot order, for the readout.
    #[must_use]
    pub fn ids(&self) -> Vec<String> {
        self.0
            .iter()
            .flatten()
            .map(|item| match item.get(&key("id")) {
                Some(Tag::String(id)) => id.to_string_lossy(),
                _ => "?".to_owned(),
            })
            .collect()
    }
}

/// A thrown item as `collideEntityItem` sorts it (`Apoth:70–157`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thrown {
    /// A bucket that empties into an empty apothecary: water or lava; a container otherwise.
    FilledBucket(Fluid),
    /// Any other fluid container (`isFluidContainer`): never stored.
    Container,
    Other,
}

/// What one tick does with one thrown item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Fill with the bucket's fluid; the bucket becomes empty and flagged.
    Fill(Fluid),
    /// Lava: set the item on fire for 100 seconds.
    Ignite,
    /// Craft the matched recipe with this item as its reagent.
    Craft,
    /// Move one item into the first empty slot.
    Insert,
    Ignore,
}

/// `collideEntityItem`'s branches after the client, empty and dead checks; `craft` is whether a recipe matches the slots and this item is its reagent.
#[must_use]
pub fn decide(
    fluid: Fluid,
    thrown: Thrown,
    flagged: bool,
    slots: &Slots,
    craft: bool,
    last_reagent: bool,
) -> Decision {
    match fluid {
        Fluid::Empty => match thrown {
            Thrown::FilledBucket(with) => Decision::Fill(with),
            _ => Decision::Ignore,
        },
        Fluid::Lava => Decision::Ignite,
        Fluid::Water if craft => Decision::Craft,
        Fluid::Water => {
            if thrown != Thrown::Other || flagged || slots.is_full() || last_reagent {
                Decision::Ignore
            } else {
                Decision::Insert
            }
        }
    }
}

/// `/botania info`'s apothecary line (s3.md §9.1 item 2).
#[must_use]
pub fn readout_line(pos: [i32; 3], fluid: Fluid, slots: &Slots, time: i64) -> String {
    format!(
        "{NAME} at {pos:?}: fluid {}, items [{}], t={time}",
        fluid.name(),
        slots.ids().join(", ")
    )
}

/// The slots the renderer draws, sent to clients (`block_entity_update_tag`).
fn update_tag(nbt: &Compound) -> Compound {
    let mut out = Compound::new();
    out.insert(key(INVENTORY_KEY), Slots::read(nbt).tag());
    out
}

pub struct ApothecaryModule;

impl BotaniaModule for ApothecaryModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let block = r.block_key(ID);
        let _ = BLOCK.set(block);
        let ty = r.block_entity_type(TYPE).blocks(&[ID]).build();
        let _ = r.block_entity_part(&ty, ApothecaryPart);
        r.block_part(block, ApothecaryBlockPart);
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let fluid = Fluid::of(host, level.block_state(host, pos)?)?;
        let nbt = host.block_entity(level, pos)?.data(host)?;
        let time = level.game_time(host).unwrap_or(0);
        Some(readout_line(pos, fluid, &Slots::read(&nbt), time))
    }
}

/// The block entity: saves the slots and sends them to clients.
struct ApothecaryPart;

#[mod_api::sunrise_part]
impl BlockPart for ApothecaryPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for ApothecaryPart {
    /// `PetalApothecaryBlockEntity.serverTick`: thrown items in its own cell and the one above, rain, the keep-ticks.
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, state, handle, slots)) = event.subject.with_view(|view| {
            (
                view.level(),
                view.position(),
                view.state(),
                view.handle(),
                Slots::read(view.nbt()),
            )
        }) else {
            return;
        };
        let host = event.subject.host();
        let Some(fluid) = Fluid::of(host, state) else {
            return;
        };
        let mut apothecary = Apothecary {
            level,
            pos,
            state,
            fluid,
            handle,
            slots,
            dirty: false,
        };
        let [x, y, z] = pos.map(f64::from);
        for item in thrown_items(host, level, [x, y, z], [x + 1.0, y + 2.0, z + 1.0]) {
            apothecary.collide(host, item);
        }
        apothecary.rain(host);
        count_down(handle);
        if !apothecary.dirty {
            return;
        }
        let tag = apothecary.slots.tag();
        if event
            .subject
            .with_view(|mut view| view.set_nbt(key(INVENTORY_KEY), Some(tag)))
            .is_some()
        {
            let host = event.subject.host();
            let _ = handle.set_changed(host);
            let _ = handle.sync(host);
        }
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(update_tag(event.entity.nbt()))
    }
}

/// `hasAnalogOutputSignal` / `getAnalogOutputSignal` (`ApothBlock:221–231`).
struct ApothecaryBlockPart;

#[mod_api::sunrise_part]
impl BlockPart for ApothecaryBlockPart {
    fn has_analog_output(&self, _: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {
        event.output = true;
    }

    fn analog_output(&self, level: &mut dyn LevelRandomHost, event: &mut AnalogOutputEvent) {
        let states = level.block_states();
        event.output = event
            .state
            .property(&states, FLUID_PROPERTY)
            .ok()
            .flatten()
            .and_then(Fluid::parse)
            .map_or(0, Fluid::comparator);
    }

    /// A held bucket takes the fluid out or puts it in (`ApothBlock:148–190`).
    fn use_item_on(
        &self,
        host: HostSide,
        event: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        let stack = event.click.stack?;
        let action = match &host {
            HostSide::Server(host) => bucket_action(&**host, event.state, stack),
            HostSide::Client(host) => bucket_action(&**host, event.state, stack),
        }?;
        // Claimed on the client too, so the bucket does not also empty above.
        let HostSide::Server(host) = host else {
            return Some(InteractionResult::Success);
        };
        let player = host.player(event.click.player)?;
        let level = player.level(&*host)?;
        let mut apothecary = Apothecary::at(host, level, event.click.pos)?;
        apothecary.use_bucket(host, player, event.click.hand, stack, action);
        Some(InteractionResult::Success)
    }

    /// An empty main hand refills from the last recipe or takes the last item back (`ApothBlock:119–134`).
    fn use_without_item(
        &self,
        host: HostSide,
        event: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else {
            return None;
        };
        let player = host.player(event.click.player)?;
        let level = player.level(&*host)?;
        let mut apothecary = Apothecary::at(host, level, event.click.pos)?;
        let used = if !apothecary.slots.is_empty() {
            apothecary.withdraw(host, player)
        } else if apothecary.fluid == Fluid::Water {
            apothecary.refill(host, player)
        } else {
            false
        };
        apothecary.save(host);
        used.then_some(InteractionResult::Success)
    }

    /// `onRemove`'s `Containers.dropContents` (`ApothBlock:213–216`), for a player's break only:
    /// `pre_remove_side_effects` has no Host to decode the slots, so explosions and pistons lose them (a difference).
    fn on_destroyed_by_player(
        &self,
        host: &mut dyn ServerHost,
        event: &mut OnDestroyedByPlayerEvent<'_>,
    ) -> Option<bool> {
        let level = host.player(event.player)?.level(&*host)?;
        let data = host.block_entity(level, event.pos)?.data(&*host)?;
        let [x, y, z] = event.pos.map(f64::from);
        for item in Slots::read(&data).0.iter().flatten() {
            let Some(stack) = stack_of(&*host, item) else {
                continue;
            };
            let [dx, dy, dz] = level
                .with_random(host, |random| {
                    std::array::from_fn(|_| random.next_double() * 0.75 + 0.125)
                })
                .unwrap_or([0.5; 3]);
            let _ = level.spawn_item(host, x + dx, y + dy, z + dz, stack, 10);
        }
        None
    }
}

/// What a held bucket does to the apothecary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BucketAction {
    Take(Fluid),
    Put(Fluid),
}

fn bucket_action(host: &dyn Host, state: BlockState, stack: &ItemStack) -> Option<BucketAction> {
    let fluid = Fluid::of(host, state)?;
    let id = item_id(host, stack);
    match fluid {
        Fluid::Empty => bucket_fluid(&id).map(BucketAction::Put),
        // Upstream refuses water only under Garden of Glass.
        Fluid::Water | Fluid::Lava if id == BUCKET => Some(BucketAction::Take(fluid)),
        _ => None,
    }
}

impl Apothecary {
    fn use_bucket(
        &mut self,
        host: &mut dyn ServerHost,
        player: PlayerRef,
        hand: Hand,
        held: &ItemStack,
        action: BucketAction,
    ) {
        let creative = player.is_creative(&*host) == Some(true);
        let Some(living) = host.living(player.entity()) else {
            return;
        };
        match action {
            BucketAction::Take(fluid) => {
                let (filled, sound) = match fluid {
                    Fluid::Lava => (LAVA_BUCKET, "minecraft:item.bucket.fill_lava"),
                    _ => (WATER_BUCKET, "minecraft:item.bucket.fill"),
                };
                let Some(filled) = item_named(&*host, filled) else {
                    return;
                };
                if !self.set_fluid(host, Fluid::Empty) {
                    return;
                }
                // `ItemUtils.createFilledResult`.
                if creative {
                    let has = player
                        .with_inventory(&*host, |inventory| {
                            inventory
                                .iter()
                                .any(|(_, stack)| stack.item() == filled.item())
                        })
                        .unwrap_or(true);
                    if !has {
                        let _ = player.give_stack(host, filled);
                    }
                } else if held.count() == 1 {
                    let _ = living.set_hand_item(host, hand, Some(filled));
                } else {
                    let _ = living.set_hand_item(host, hand, held.clone().shrink(1));
                    let _ = player.give_stack(host, filled);
                }
                self.game_event(host, FLUID_PICKUP, Some(player));
                self.play(host, sound, centre(self.pos), 1.0, 1.0);
            }
            BucketAction::Put(fluid) => {
                if !self.set_fluid(host, fluid) {
                    return;
                }
                // A mob bucket's mob is not released here, unlike placing it in the world (a difference).
                if !creative && let Some(bucket) = item_named(&*host, BUCKET) {
                    let _ = living.set_hand_item(host, hand, Some(bucket));
                }
                let sound = match fluid {
                    Fluid::Lava => "minecraft:item.bucket.empty_lava",
                    _ => "minecraft:item.bucket.empty",
                };
                self.game_event(host, FLUID_PLACE, Some(player));
                self.play(host, sound, centre(self.pos), 1.0, 1.0);
            }
        }
    }

    /// `InventoryHelper.withdrawFromInventory`: the last filled slot back to the player.
    fn withdraw(&mut self, host: &mut dyn ServerHost, player: PlayerRef) -> bool {
        let Some(slot) = self.slots.last_filled() else {
            return false;
        };
        let Some(stack) = self.slots.0[slot]
            .as_ref()
            .and_then(|item| stack_of(&*host, item))
        else {
            return false;
        };
        if player.give_stack(host, stack).is_err() {
            return false;
        }
        self.slots.0[slot] = None;
        self.dirty = true;
        self.game_event(host, BLOCK_CHANGE, Some(player));
        true
    }

    /// `trySetLastRecipe` (`Apoth:192–202`): each remembered input from the player's inventory, copies in creative.
    fn refill(&mut self, host: &mut dyn ServerHost, player: PlayerRef) -> bool {
        let Some(inputs) = with_last(|last| last.get(&self.handle).map(|last| last.inputs.clone()))
        else {
            return false;
        };
        let creative = player.is_creative(&*host) == Some(true);
        let mut placed = false;
        for input in inputs {
            let Some(slot) = self.slots.first_empty() else {
                break;
            };
            let taken = if creative {
                Some(input)
            } else {
                take_one(host, player, &input)
            };
            let Some(saved) = taken.and_then(|stack| stack.to_nbt(&*host)) else {
                continue;
            };
            self.slots.0[slot] = Some(saved);
            placed = true;
        }
        if placed {
            self.dirty = true;
            let at = player.entity().position(&*host).unwrap_or(centre(self.pos));
            self.play(host, SPLASH_SOUND, at, 0.1, 10.0);
        }
        placed
    }
}

/// One item like `like` (same item and components) out of the player's slots 0–40.
fn take_one(host: &mut dyn ServerHost, player: PlayerRef, like: &ItemStack) -> Option<ItemStack> {
    let (slot, stack) = player
        .with_inventory(&*host, |inventory| {
            inventory.iter().find_map(|(slot, view)| {
                let stack = view.project()?;
                (INVENTORY_SLOTS.contains(&slot)
                    && stack.same_item(like)
                    && stack.same_components(like))
                .then_some((slot, stack))
            })
        })
        .flatten()?;
    let mut one = stack.clone();
    one.set_count(1).ok()?;
    player
        .set_inventory_slot(host, slot, stack.shrink(1))
        .ok()?;
    Some(one)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::compound;

    fn item(id: &str) -> Compound {
        compound(vec![("id", Tag::String(id.into())), ("count", Tag::Int(1))])
    }

    fn slots(ids: &[&str]) -> Slots {
        let mut slots = Slots::default();
        for (slot, id) in ids.iter().enumerate() {
            slots.0[slot] = Some(item(id));
        }
        slots
    }

    #[test]
    fn fluid_names_round_trip_and_only_water_signals() {
        for fluid in [Fluid::Empty, Fluid::Water, Fluid::Lava] {
            assert_eq!(Fluid::parse(fluid.name()), Some(fluid));
        }
        assert_eq!(Fluid::parse("milk"), None);
        assert_eq!(Fluid::Water.comparator(), 15);
        assert_eq!(Fluid::Lava.comparator(), 0);
        assert_eq!(Fluid::Empty.comparator(), 0);
    }

    #[test]
    fn slots_save_as_upstream_items_with_slot_bytes() {
        let mut saved = slots(&["botania:white_petal"]);
        saved.0[3] = Some(item("minecraft:wheat_seeds"));
        let nbt = compound(vec![(INVENTORY_KEY, saved.tag())]);
        let Some(Tag::List(entries)) = nbt.get(&key(INVENTORY_KEY)) else {
            panic!("Items list");
        };
        assert_eq!(entries.len(), 2);
        let Tag::Compound(second) = &entries[1] else {
            panic!("compound");
        };
        assert_eq!(second.get(&key(SLOT_KEY)), Some(&Tag::Byte(3)));
        assert_eq!(Slots::read(&nbt), saved);
        assert_eq!(Slots::read(&Compound::new()), Slots::default());
    }

    #[test]
    fn slots_out_of_range_are_dropped() {
        let mut bad = item("minecraft:dirt");
        bad.insert(key(SLOT_KEY), Tag::Byte(16));
        let nbt = compound(vec![(INVENTORY_KEY, Tag::List(vec![Tag::Compound(bad)]))]);
        assert!(Slots::read(&nbt).is_empty());
    }

    #[test]
    fn slot_helpers_find_first_empty_last_filled_and_full() {
        let some = slots(&["a:a", "b:b"]);
        assert_eq!(some.first_empty(), Some(2));
        assert_eq!(some.last_filled(), Some(1));
        assert!(!some.is_full());
        let full = slots(&["a:a"; MAX_INPUTS]);
        assert!(full.is_full());
        assert_eq!(full.first_empty(), None);
        assert_eq!(Slots::default().last_filled(), None);
    }

    #[test]
    fn scenario_e_a_water_bucket_fills_an_empty_apothecary() {
        let empty = Slots::default();
        let water = Thrown::FilledBucket(Fluid::Water);
        assert_eq!(
            decide(Fluid::Empty, water, false, &empty, false, false),
            Decision::Fill(Fluid::Water)
        );
        let lava = Thrown::FilledBucket(Fluid::Lava);
        assert_eq!(
            decide(Fluid::Empty, lava, false, &empty, false, false),
            Decision::Fill(Fluid::Lava)
        );
        assert_eq!(
            decide(Fluid::Empty, Thrown::Other, false, &empty, false, false),
            Decision::Ignore
        );
        // A flagged bucket still fills: only the insert step skips flagged items (s3.md §2.2).
        assert_eq!(
            decide(Fluid::Empty, water, true, &empty, false, false),
            Decision::Fill(Fluid::Water)
        );
    }

    #[test]
    fn scenario_h_lava_ignites_whatever_lands() {
        assert_eq!(
            decide(
                Fluid::Lava,
                Thrown::Other,
                false,
                &Slots::default(),
                false,
                false
            ),
            Decision::Ignite
        );
        assert_eq!(
            decide(
                Fluid::Lava,
                Thrown::Container,
                true,
                &Slots::default(),
                true,
                false
            ),
            Decision::Ignite
        );
    }

    #[test]
    fn scenarios_f_and_g_water_crafts_on_the_reagent_else_stores() {
        let petals = slots(&["botania:white_petal"; 4]);
        assert_eq!(
            decide(Fluid::Water, Thrown::Other, false, &petals, true, false),
            Decision::Craft
        );
        assert_eq!(
            decide(Fluid::Water, Thrown::Other, false, &petals, false, false),
            Decision::Insert
        );
    }

    #[test]
    fn water_refuses_containers_flagged_items_a_full_bowl_and_the_last_reagent() {
        let some = slots(&["a:a"]);
        let full = slots(&["a:a"; MAX_INPUTS]);
        assert_eq!(
            decide(Fluid::Water, Thrown::Container, false, &some, false, false),
            Decision::Ignore
        );
        assert_eq!(
            decide(
                Fluid::Water,
                Thrown::FilledBucket(Fluid::Water),
                false,
                &some,
                false,
                false
            ),
            Decision::Ignore
        );
        assert_eq!(
            decide(Fluid::Water, Thrown::Other, true, &some, false, false),
            Decision::Ignore
        );
        assert_eq!(
            decide(Fluid::Water, Thrown::Other, false, &full, false, false),
            Decision::Ignore
        );
        assert_eq!(
            decide(Fluid::Water, Thrown::Other, false, &some, false, true),
            Decision::Ignore
        );
    }

    #[test]
    fn thrown_items_sort_by_bucket_and_container() {
        assert_eq!(
            thrown_kind(WATER_BUCKET),
            Thrown::FilledBucket(Fluid::Water)
        );
        assert_eq!(
            thrown_kind("minecraft:axolotl_bucket"),
            Thrown::FilledBucket(Fluid::Water)
        );
        assert_eq!(thrown_kind(LAVA_BUCKET), Thrown::FilledBucket(Fluid::Lava));
        assert_eq!(thrown_kind(BUCKET), Thrown::Container);
        assert_eq!(thrown_kind("minecraft:milk_bucket"), Thrown::Container);
        assert_eq!(thrown_kind("botania:white_petal"), Thrown::Other);
        assert_eq!(bucket_fluid("minecraft:milk_bucket"), None);
    }

    #[test]
    fn rain_fills_one_tick_in_81920() {
        assert_eq!(RAIN_CHANCE, 16 * 256 * 20);
    }

    #[test]
    fn readout_names_fluid_and_items_in_slot_order() {
        let saved = slots(&["botania:white_petal", "minecraft:wheat_seeds"]);
        assert_eq!(
            readout_line([1, -2, 3], Fluid::Water, &saved, 40),
            "Petal Apothecary at [1, -2, 3]: fluid water, items [botania:white_petal, minecraft:wheat_seeds], t=40"
        );
        assert_eq!(
            readout_line([0, 64, 0], Fluid::Empty, &Slots::default(), 0),
            "Petal Apothecary at [0, 64, 0]: fluid empty, items [], t=0"
        );
    }
}
