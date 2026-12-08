//! The Elven Gateway Core (`botania:alfheim_portal`, docs/slices/s8.md §1; lane s8-portal).
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};

use mod_api::{
    BlockEntityOnLoadEvent, BlockEntityPart, BlockEntitySideScope, BlockEntityTickEvent,
    BlockEntityUpdateTagEvent, BlockHit, BlockKey, BlockPart, BlockState, BlockUpdateFlags,
    Compound, ExplosionInteraction, ExplosionSettings, GameEventContext, Host, HostBlockStates,
    ItemStack, LevelRandomHost, LevelRef, LightEmissionEvent, PreRemoveSideEffectsEvent, Registrar,
    RegistrationContext, ServerHost, StateConstraint, Tag, TagKey,
};

use crate::content::particles::{SPARKLE, SparkleData, WISP, WispData, math_random};
use crate::content::pool;
use crate::content::pylon;
use crate::content::wand::WandableBlock;
use crate::module::BotaniaModule;
use crate::recipes::core::{self, Machine};
use crate::recipes::elven_trade;
use crate::state::{self, compound, key, read_int};

pub const ID: &str = "botania:alfheim_portal";
pub const NAME: &str = "Elven Gateway Core";
pub const STATE_PROPERTY: &str = "state";
pub const KEY_TICKS_OPEN: &str = "ticksOpen";
pub const KEY_TICKS_SINCE_LAST_ITEM: &str = "ticksSinceLastItem";
pub const KEY_STACK_COUNT: &str = "stackCount";
const KEY_STACK_PREFIX: &str = "portalStack";
const TYPE: &str = "alfheim_portal";
const LOGS_TAG: &str = "botania:livingwood_logs";
const GLIMMERING_TAG: &str = "botania:glimmering_livingwood_logs";
const BREAD: &str = "minecraft:bread";
const BLOCK_ACTIVATE: &str = "minecraft:block_activate";
const UPDATE_ALL: BlockUpdateFlags = BlockUpdateFlags::from_bits_retain(3);

/// `AlfheimPortalBlockEntity.MANA_COST_OPENING`, paid once at tick 50 across the pylons.
const MANA_COST_OPENING: i32 = 200_000;
/// `AlfheimPortalBlockEntity.MANA_COST`, paid per trade across the pylons.
const MANA_COST: i32 = 500;
const PYLONS_LIGHT_TICK: i32 = 50;
const OPEN_DELAY: i32 = 60;
const TRADE_DELAY: i32 = 4;
const PYLON_RANGE: i32 = 5;
const MIN_PYLONS: usize = 2;
const BURST_PARTICLES: usize = 36;
const EXPLOSION_POWER: f32 = 3.0;
const POOL_SPARKLES: usize = 25;
const LIGHT: u8 = 15;

static BLOCK: OnceLock<BlockKey> = OnceLock::new();
static NATURA_PYLON: OnceLock<BlockKey> = OnceLock::new();
static LOGS: OnceLock<TagKey> = OnceLock::new();
static GLIMMERING_LOGS: OnceLock<TagKey> = OnceLock::new();

/// `AlfheimPortalState`: the block state property's three values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PortalState {
    #[default]
    Off,
    OnX,
    OnZ,
}

impl PortalState {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::OnX => "on_x",
            Self::OnZ => "on_z",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Off, Self::OnX, Self::OnZ]
            .into_iter()
            .find(|state| state.name() == name)
    }

    /// `getStateRotation`: the rotation an open portal checks its frame with.
    const fn rotation(self) -> Option<Rotation> {
        match self {
            Self::Off => None,
            Self::OnX => Some(Rotation::Clockwise90),
            Self::OnZ => Some(Rotation::None),
        }
    }
}

/// `net.minecraft.world.level.block.Rotation`, in the order Patchouli tries them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rotation {
    None,
    Clockwise90,
    Clockwise180,
    Counterclockwise90,
}

impl Rotation {
    const ALL: [Self; 4] = [
        Self::None,
        Self::Clockwise90,
        Self::Clockwise180,
        Self::Counterclockwise90,
    ];

    /// `BlockPos.rotate`.
    const fn rotate(self, [x, y, z]: [i32; 3]) -> [i32; 3] {
        match self {
            Self::None => [x, y, z],
            Self::Clockwise90 => [-z, y, x],
            Self::Clockwise180 => [-x, y, -z],
            Self::Counterclockwise90 => [z, y, -x],
        }
    }

    /// `getValidState`'s switch: the frame along x opens as `on_z`, along z as `on_x`.
    const fn state(self) -> PortalState {
        match self {
            Self::None | Self::Clockwise180 => PortalState::OnZ,
            Self::Clockwise90 | Self::Counterclockwise90 => PortalState::OnX,
        }
    }
}

/// What the frame needs at one cell (`_` needs nothing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cell {
    Log,
    Glimmer,
    Air,
    Core,
}

/// What a block is, as the frame asks it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub log: bool,
    pub glimmer: bool,
    pub air: bool,
    pub core: bool,
}

impl Cell {
    const fn accepts(self, found: Found) -> bool {
        match self {
            Self::Log => found.log,
            Self::Glimmer => found.glimmer,
            Self::Air => found.air,
            Self::Core => found.core,
        }
    }
}

/// The `aIntro4` multiblock, top layer first, five columns along x with the core in the middle of the bottom row.
const LAYERS: [(i32, &str); 5] = [
    (4, "_wgw_"),
    (3, "W   W"),
    (2, "G   G"),
    (1, "W   W"),
    (0, "_w0w_"),
];

fn cells() -> impl Iterator<Item = ([i32; 3], Cell)> {
    LAYERS.into_iter().flat_map(|(y, row)| {
        row.chars().zip(-2..).filter_map(move |(ch, x)| {
            let cell = match ch {
                'w' | 'W' => Cell::Log,
                'g' | 'G' => Cell::Glimmer,
                ' ' => Cell::Air,
                '0' => Cell::Core,
                _ => return None,
            };
            Some(([x, y, 0], cell))
        })
    })
}

/// `IMultiblock.validate(level, pos, rotation)`: every cell, rotated about the core, holds what the frame wants.
pub fn pattern_holds(rotation: Rotation, mut found: impl FnMut([i32; 3]) -> Found) -> bool {
    cells().all(|(offset, cell)| cell.accepts(found(rotation.rotate(offset))))
}

/// `getPortalAABB`: corners of the trade box for `state` around the core at `pos`.
#[must_use]
pub fn trade_box(pos: [i32; 3], state: PortalState) -> ([f64; 3], [f64; 3]) {
    let [min, max] = match state {
        PortalState::OnX => [[0, 1, -1], [1, 4, 2]],
        _ => [[-1, 1, 0], [2, 4, 1]],
    };
    let at = |offset: [i32; 3]| state::add(pos, offset).map(f64::from);
    (at(min), at(max))
}

/// The saved core: the open counters and the trade inputs it holds, one count-1 item compound each.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saved {
    pub ticks_open: i32,
    pub ticks_since_last_item: i32,
    pub stacks: Vec<Compound>,
}

fn stack_key(index: usize) -> String {
    format!("{KEY_STACK_PREFIX}{index}")
}

/// `m_142466_` and `readPacketNBT`; a missing `portalStack<i>` ends the list.
#[must_use]
pub fn read(nbt: &Compound) -> Saved {
    let count = usize::try_from(read_int(nbt, KEY_STACK_COUNT)).unwrap_or(0);
    let stacks = (0..count)
        .map_while(|index| match nbt.get(&key(&stack_key(index))) {
            Some(Tag::Compound(item)) => Some(item.clone()),
            _ => None,
        })
        .collect();
    Saved {
        ticks_open: read_int(nbt, KEY_TICKS_OPEN),
        ticks_since_last_item: read_int(nbt, KEY_TICKS_SINCE_LAST_ITEM),
        stacks,
    }
}

impl Saved {
    /// The fields clients get (`writePacketNBT`).
    #[must_use]
    pub fn update_tag(&self) -> Compound {
        compound(vec![
            (KEY_TICKS_OPEN, Tag::Int(self.ticks_open)),
            (
                KEY_TICKS_SINCE_LAST_ITEM,
                Tag::Int(self.ticks_since_last_item),
            ),
        ])
    }

    /// The writes that bring a compound holding `before` to `self`, stale `portalStack<i>` keys removed.
    fn writes(&self, before: &Self) -> Vec<(String, Option<Tag>)> {
        let held = |index: usize| Some(Tag::Compound(self.stacks.get(index)?.clone()));
        let mut writes = vec![
            (KEY_TICKS_OPEN.to_owned(), Some(Tag::Int(self.ticks_open))),
            (
                KEY_TICKS_SINCE_LAST_ITEM.to_owned(),
                Some(Tag::Int(self.ticks_since_last_item)),
            ),
            (
                KEY_STACK_COUNT.to_owned(),
                Some(Tag::Int(
                    i32::try_from(self.stacks.len()).unwrap_or(i32::MAX),
                )),
            ),
        ];
        let longest = self.stacks.len().max(before.stacks.len());
        writes.extend((0..longest).map(|index| (stack_key(index), held(index))));
        writes
    }
}

/// `blockParticle`'s wisp, before the level sends it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swirl {
    pub at: [f64; 3],
    pub data: WispData,
    pub motion: [f64; 3],
}

/// `blockParticle(state)` at the core `pos`, with `random` as `Math.random()` and the level's `nextInt(9)` drawn from it too.
#[must_use]
pub fn swirl(pos: [i32; 3], state: PortalState, mut random: impl FnMut() -> f64) -> Swirl {
    let pick = ((random() * 9.0) as i32).clamp(0, 8);
    let across = f64::from(pick / 3 - 1);
    let height = f64::from(pick % 3 + 1);
    let dx = if state == PortalState::OnX {
        0.0
    } else {
        across
    };
    let dz = if state == PortalState::OnZ {
        0.0
    } else {
        across
    };
    let size = (random() * f64::from(0.15_f32) + f64::from(0.1_f32)) as f32;
    let r = (random() * 0.25) as f32;
    let g = (random() * 0.5 + 0.5) as f32;
    let b = (random() * 0.25) as f32;
    let motion = std::array::from_fn(|_| f64::from((random() - 0.5) as f32 * 0.2_f32));
    let [x, y, z] = pos.map(f64::from);
    Swirl {
        at: [x + dx, y + height, z + dz],
        data: WispData::new(size, r, g, b),
        motion,
    }
}

/// What a tick found in the trade box.
#[derive(Debug, Default)]
pub struct Intake {
    /// Whether any item was taken (each one resets `ticksSinceLastItem`).
    pub any: bool,
    /// Count-1 copies of the trade inputs.
    pub kept: Vec<Compound>,
    /// Whether bread was thrown in.
    pub bread: bool,
}

/// The level, as the core's tick reads and changes it.
pub trait World {
    /// Whether the frame holds under `rotation`.
    fn matches(&self, rotation: Rotation) -> bool;
    /// Every valid pylon within range, in scan order.
    fn scan_pylons(&self) -> Vec<[i32; 3]>;
    fn is_pylon(&self, at: [i32; 3]) -> bool;
    /// The mana of the pool under `pylon`; none without a pool block entity.
    fn pool_mana(&self, pylon: [i32; 3]) -> Option<i32>;
    /// Discard every unflagged item in the trade box and sort it.
    fn take_items(&mut self, state: PortalState) -> Intake;
    /// The first elven trade `held` satisfies: the indices it takes and the outputs.
    fn resolve(&self, held: &[Compound]) -> Option<(Vec<usize>, Vec<Compound>)>;
}

/// What a tick asks the level to do, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    SetState(PortalState),
    Particles { state: PortalState, count: usize },
    Activate([i32; 3]),
    Pay { pylons: Vec<[i32; 3]>, per: i32 },
    Spawn(Compound),
    Explode,
}

/// The fields upstream never saves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Transient {
    pub close_now: bool,
    pub explode: bool,
    pub pylons: Vec<[i32; 3]>,
}

/// The core's saved and transient state, which every rule of §1.3–1.5 acts on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Portal {
    pub saved: Saved,
    pub mem: Transient,
}

impl Portal {
    /// `commonTick` (`PortalBE:131–206`) on the server.
    pub fn tick(&mut self, state: PortalState, world: &mut dyn World) -> Vec<Effect> {
        let mut fx = Vec::new();
        if state == PortalState::Off {
            self.saved.ticks_open = 0;
            return fx;
        }
        let new = self.valid_state(state, world, &mut fx);
        self.saved.ticks_open = self.saved.ticks_open.saturating_add(1);
        if self.saved.ticks_open > OPEN_DELAY && !self.mem.close_now && new != PortalState::Off {
            self.saved.ticks_since_last_item = self.saved.ticks_since_last_item.saturating_add(1);
            fx.push(Effect::Particles { state, count: 1 });
            let intake = world.take_items(state);
            if intake.any {
                self.saved.ticks_since_last_item = 0;
            }
            self.saved.stacks.extend(intake.kept);
            self.mem.explode |= intake.bread;
            if !self.saved.stacks.is_empty() && self.saved.ticks_since_last_item >= TRADE_DELAY {
                self.resolve_recipes(world, &mut fx);
            }
        }
        if self.mem.close_now {
            fx.push(Effect::SetState(PortalState::Off));
            fx.push(Effect::Particles {
                state,
                count: BURST_PARTICLES,
            });
            self.mem.close_now = false;
        } else if new != state {
            if new == PortalState::Off {
                fx.push(Effect::Particles {
                    state,
                    count: BURST_PARTICLES,
                });
            }
            fx.push(Effect::SetState(new));
        } else if self.mem.explode {
            fx.push(Effect::Explode);
            self.mem.explode = false;
        }
        fx
    }

    /// `onUsedByWand`: the state an off core opens into, if its frame holds.
    pub fn wand(&mut self, world: &mut dyn World, fx: &mut Vec<Effect>) -> Option<PortalState> {
        let new = self.valid_state(PortalState::Off, world, fx);
        (new != PortalState::Off).then_some(new)
    }

    /// `getValidState`: an open core checks its own rotation, a closed one tries all four.
    fn valid_state(
        &mut self,
        old: PortalState,
        world: &mut dyn World,
        fx: &mut Vec<Effect>,
    ) -> PortalState {
        let rotation = match old.rotation() {
            Some(own) => world.matches(own).then_some(own),
            None => Rotation::ALL.into_iter().find(|r| world.matches(*r)),
        };
        let Some(rotation) = rotation else {
            return PortalState::Off;
        };
        self.light_pylons(world, fx);
        rotation.state()
    }

    /// `lightPylons`: from tick 50 on keep the pylons lit, and at tick 50 pay the opening cost.
    fn light_pylons(&mut self, world: &mut dyn World, fx: &mut Vec<Effect>) {
        if self.saved.ticks_open < PYLONS_LIGHT_TICK {
            return;
        }
        let first = self.saved.ticks_open == PYLONS_LIGHT_TICK;
        let pylons = self.locate_pylons(first, world);
        fx.extend(pylons.iter().copied().map(Effect::Activate));
        if first {
            self.consume_mana(&pylons, MANA_COST_OPENING, true, world, fx);
        }
    }

    /// `locatePylons`: the cached pylons while at least two still stand, else a fresh scan.
    fn locate_pylons(&mut self, rescan: bool, world: &dyn World) -> Vec<[i32; 3]> {
        if !rescan && self.mem.pylons.len() >= MIN_PYLONS {
            let standing: Vec<_> = self
                .mem
                .pylons
                .iter()
                .copied()
                .filter(|at| world.is_pylon(*at))
                .collect();
            if standing.len() >= MIN_PYLONS {
                return standing;
            }
        }
        self.mem.pylons = world.scan_pylons();
        self.mem.pylons.clone()
    }

    /// `consumeMana`: split `cost` over the pylons' pools, all or none.
    fn consume_mana(
        &mut self,
        pylons: &[[i32; 3]],
        cost: i32,
        close: bool,
        world: &dyn World,
        fx: &mut Vec<Effect>,
    ) -> bool {
        if pylons.len() < MIN_PYLONS {
            self.mem.close_now = true;
            return false;
        }
        let count = i32::try_from(pylons.len()).unwrap_or(i32::MAX);
        let per = (cost / count).max(1);
        let mut paying = Vec::new();
        for pylon in pylons {
            fx.push(Effect::Activate(*pylon));
            let Some(mana) = world.pool_mana(*pylon) else {
                continue;
            };
            if mana < per {
                self.mem.close_now = self.mem.close_now || close;
                return false;
            }
            paying.push(*pylon);
        }
        let consumed = per.saturating_mul(i32::try_from(paying.len()).unwrap_or(i32::MAX));
        if consumed < per.saturating_mul(count) {
            return false;
        }
        fx.push(Effect::Pay {
            pylons: paying,
            per,
        });
        true
    }

    /// `resolveRecipes`: the first trade the held stacks satisfy, for 500 mana.
    fn resolve_recipes(&mut self, world: &dyn World, fx: &mut Vec<Effect>) {
        let pylons = self.locate_pylons(true, world);
        let Some((taken, outputs)) = world.resolve(&self.saved.stacks) else {
            return;
        };
        if !self.consume_mana(&pylons, MANA_COST, false, world, fx) {
            return;
        }
        let mut taken = taken;
        taken.sort_unstable();
        for index in taken.into_iter().rev() {
            if index < self.saved.stacks.len() {
                self.saved.stacks.remove(index);
            }
        }
        for output in outputs {
            fx.push(Effect::Spawn(output));
            self.saved.ticks_since_last_item = 0;
        }
    }
}

/// The fixed `/botania info` line for an Elven Gateway Core (s8.md §10.3).
#[must_use]
pub fn readout(
    state: &str,
    ticks_open: i32,
    ticks_since_last_item: i32,
    stack_count: i32,
    pos: [i32; 3],
) -> String {
    format!(
        "{NAME} at {pos:?}: state {state}, ticksOpen {ticks_open}, ticksSinceLastItem {ticks_since_last_item}, stacks {stack_count}"
    )
}

/// The transient fields of every loaded core, as upstream's instance fields.
type Memories = HashMap<(LevelRef, [i32; 3]), Transient>;

static MEMORY: LazyLock<Mutex<Memories>> = LazyLock::new(Mutex::default);

fn with_memory<R>(f: impl FnOnce(&mut Memories) -> R) -> R {
    f(&mut MEMORY.lock().unwrap_or_else(PoisonError::into_inner))
}

fn state_of(host: &dyn Host, state: BlockState) -> PortalState {
    state
        .property(&host.block_states(), STATE_PROPERTY)
        .ok()
        .flatten()
        .and_then(PortalState::from_name)
        .unwrap_or_default()
}

fn state_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<PortalState> {
    let block_state = level.block_state(host, pos)?;
    (block_state.block() == *BLOCK.get()?).then(|| state_of(host, block_state))
}

fn set_state(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], state: PortalState) {
    let Some(block) = BLOCK.get().copied() else {
        return;
    };
    let constraint = StateConstraint::new(STATE_PROPERTY, state.name());
    if let Ok(next) = BlockState::of(&host.block_states(), block, &[constraint]) {
        let _ = level.set_block(host, pos, next, UPDATE_ALL);
    }
}

fn one_of(stack: &ItemStack) -> Option<ItemStack> {
    let mut one = stack.clone();
    one.set_count(1).ok()?;
    Some(one)
}

/// The live level around the core at `pos`.
struct Live<'a> {
    host: &'a mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
}

impl Live<'_> {
    fn found(&self, at: [i32; 3]) -> Found {
        let host: &dyn Host = &*self.host;
        let Some(state) = self.level.block_state(host, at) else {
            return Found::default();
        };
        let block = state.block();
        let in_tag = |tag: &OnceLock<TagKey>| {
            tag.get()
                .is_some_and(|tag| block.is_in_tag(host.tags(), tag.typed()) == Some(true))
        };
        Found {
            log: in_tag(&LOGS),
            glimmer: in_tag(&GLIMMERING_LOGS),
            air: host.block_states().is_air(state) == Some(true),
            core: BLOCK.get() == Some(&block),
        }
    }
}

impl World for Live<'_> {
    fn matches(&self, rotation: Rotation) -> bool {
        pattern_holds(rotation, |offset| self.found(state::add(self.pos, offset)))
    }

    fn scan_pylons(&self) -> Vec<[i32; 3]> {
        let range = -PYLON_RANGE..=PYLON_RANGE;
        let mut pylons = Vec::new();
        for z in range.clone() {
            for y in range.clone() {
                for x in range.clone() {
                    let at = state::add(self.pos, [x, y, z]);
                    if self.is_pylon(at) {
                        pylons.push(at);
                    }
                }
            }
        }
        pylons
    }

    fn is_pylon(&self, at: [i32; 3]) -> bool {
        let host: &dyn Host = &*self.host;
        self.level.is_loaded(host, at)
            && self
                .level
                .block(host, at)
                .is_some_and(|block| NATURA_PYLON.get() == Some(&block))
            && pool::is_pool_at(host, self.level, state::add(at, [0, -1, 0]))
    }

    fn pool_mana(&self, pylon: [i32; 3]) -> Option<i32> {
        let host: &dyn Host = &*self.host;
        let below = state::add(pylon, [0, -1, 0]);
        let variant = pool::variant_at(host, self.level, below)?;
        let nbt = host.block_entity(self.level, below)?.data(host)?;
        Some(pool::read_variant(&nbt, variant).pool.mana)
    }

    fn take_items(&mut self, state: PortalState) -> Intake {
        let (min, max) = trade_box(self.pos, state);
        let trades = core::elven_trade();
        let mut intake = Intake::default();
        for item in core::thrown_items(&*self.host, self.level, min, max) {
            let Some(stack) = item
                .with_stack(&*self.host, |stack| stack.project())
                .flatten()
            else {
                continue;
            };
            if core::flags(&mut *self.host, item).elven_portal_spawned {
                continue;
            }
            let _ = item.entity().discard(&mut *self.host);
            intake.any = true;
            if elven_trade::contains_item(&*self.host, &trades, &stack) {
                let one = one_of(&stack).and_then(|one| one.to_nbt(&*self.host));
                intake.kept.extend(
                    one.iter()
                        .flat_map(|one| (0..stack.count()).map(|_| one.clone())),
                );
            } else if stack.item().id(&*self.host) == Some(BREAD) {
                intake.bread = true;
            }
        }
        intake
    }

    fn resolve(&self, held: &[Compound]) -> Option<(Vec<usize>, Vec<Compound>)> {
        let host: &dyn Host = &*self.host;
        let (slots, stacks): (Vec<usize>, Vec<ItemStack>) = held
            .iter()
            .enumerate()
            .filter_map(|(slot, nbt)| Some((slot, ItemStack::from_nbt(host, nbt)?)))
            .unzip();
        let (taken, outputs) = elven_trade::resolve(host, &core::elven_trade(), &stacks)?;
        let taken = taken
            .into_iter()
            .filter_map(|at| slots.get(at).copied())
            .collect();
        Some((
            taken,
            outputs.iter().filter_map(|out| out.to_nbt(host)).collect(),
        ))
    }
}

/// `PoolBE.craftingEffect(false)`: the game event and 25 sparkles over the pool.
fn pool_effect(host: &mut dyn ServerHost, level: LevelRef, pool: [i32; 3]) {
    let [x, y, z] = pool.map(f64::from);
    level.game_event(
        host,
        BLOCK_ACTIVATE,
        [x + 0.5, y + 0.5, z + 0.5],
        GameEventContext::default(),
    );
    let Some(sparkle) = SPARKLE.get() else {
        return;
    };
    for _ in 0..POOL_SPARKLES {
        let [r, g, b, size] = std::array::from_fn(|_| math_random() as f32);
        let data = SparkleData {
            size,
            r,
            g,
            b,
            m: 10,
        };
        let at = [
            x + 0.5 + math_random() * 0.4 - 0.2,
            y + 0.75,
            z + 0.5 + math_random() * 0.4 - 0.2,
        ];
        level.send_particles(host, &sparkle.options(data), None, at, [0.0; 3], 0.0, 0);
    }
}

fn apply(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], fx: Vec<Effect>) {
    for effect in fx {
        match effect {
            Effect::SetState(state) => set_state(host, level, pos, state),
            Effect::Particles { state, count } => {
                if let Some(wisp) = WISP.get() {
                    for _ in 0..count {
                        let swirl = swirl(pos, state, math_random);
                        let options = wisp.options(swirl.data);
                        level.send_particles(host, &options, None, swirl.at, swirl.motion, 1.0, 0);
                    }
                }
            }
            Effect::Activate(at) => {
                pylon::set_active(host, level, at, true, pos);
            }
            Effect::Pay { pylons, per } => {
                for at in pylons {
                    let below = state::add(at, [0, -1, 0]);
                    pool::extract_at(host, level, below, per);
                    pool_effect(host, level, below);
                }
            }
            Effect::Spawn(nbt) => {
                if let Some(stack) = ItemStack::from_nbt(&*host, &nbt) {
                    core::spawn_output(host, level, pos, stack, Machine::ElvenPortal);
                }
            }
            Effect::Explode => {
                let [x, y, z] = pos.map(f64::from);
                let _ = level.explode(
                    host,
                    None,
                    [x + 0.5, y + 2.0, z + 0.5],
                    EXPLOSION_POWER,
                    false,
                    ExplosionInteraction::Tnt,
                    ExplosionSettings::default(),
                );
            }
        }
    }
}

/// The block entity: the tick, its saved fields and the client update tag.
struct PortalPart;

#[mod_api::sunrise_part]
impl BlockPart for PortalPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for PortalPart {
    /// A loaded core has not seen its pylons or flags yet.
    fn block_entity_on_load(&self, event: &mut BlockEntityOnLoadEvent<'_>) {
        let BlockEntitySideScope::Server(scope) = &mut event.subject else {
            return;
        };
        if let Some((level, pos)) = scope.with_view(|view| (view.level(), view.position())) {
            with_memory(|memory| memory.remove(&(level, pos)));
        }
    }

    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, handle, before)) = event.subject.with_view(|view| {
            (
                view.level(),
                view.position(),
                view.handle(),
                read(view.nbt()),
            )
        }) else {
            return;
        };
        let host = event.subject.host();
        let Some(state) = state_at(&*host, level, pos) else {
            return;
        };
        let mem = with_memory(|memory| memory.remove(&(level, pos))).unwrap_or_default();
        let mut portal = Portal {
            saved: before.clone(),
            mem,
        };
        let fx = portal.tick(
            state,
            &mut Live {
                host: &mut *host,
                level,
                pos,
            },
        );
        with_memory(|memory| memory.insert((level, pos), portal.mem));
        apply(host, level, pos, fx);
        let after = portal.saved;
        if after == before {
            return;
        }
        let writes = after.writes(&before);
        let _ = event.subject.with_view(|mut view| {
            for (name, tag) in writes {
                view.set_nbt(key(&name), tag);
            }
        });
        let host = event.subject.host();
        let stacks_changed = after.stacks != before.stacks;
        let opened_or_closed = (after.ticks_open == 0) != (before.ticks_open == 0);
        if stacks_changed || opened_or_closed {
            let _ = handle.set_changed(host);
        }
        let ramping = after.ticks_open != before.ticks_open && after.ticks_open <= OPEN_DELAY;
        let item_event = after.ticks_since_last_item == 0 && before.ticks_since_last_item != 0;
        if ramping || opened_or_closed || item_event {
            let _ = handle.sync(host);
        }
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(read(event.entity.nbt()).update_tag())
    }

    fn pre_remove_side_effects(
        &self,
        level: &mut dyn LevelRandomHost,
        event: &mut PreRemoveSideEffectsEvent<'_>,
    ) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let dimension = level.dimension();
        with_memory(|memory| {
            memory.retain(|(at_level, at), _| {
                !(*at == pos && dimension.is_none_or(|d| at_level.dimension() == d))
            });
        });
    }
}

/// `PortalBlock`'s light: 15 while open, 0 while off.
struct PortalLight;

#[mod_api::sunrise_part]
impl BlockPart for PortalLight {
    fn light_emission(&self, host: &dyn Host, event: &mut LightEmissionEvent) -> Option<u8> {
        Some(if state_of(host, event.state) == PortalState::Off {
            0
        } else {
            LIGHT
        })
    }
}

/// The wand opens an off core whose frame holds.
struct PortalWand;

impl WandableBlock for PortalWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        state_at(host, level, pos).is_some()
    }

    fn on_used_by_wand(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        _: Option<u128>,
        _: bool,
        _: BlockHit,
    ) -> bool {
        if state_at(&*host, level, pos) != Some(PortalState::Off) {
            return false;
        }
        let saved = host
            .block_entity(level, pos)
            .and_then(|entity| entity.data(&*host))
            .map_or_else(Saved::default, |nbt| read(&nbt));
        let mem = with_memory(|memory| memory.remove(&(level, pos))).unwrap_or_default();
        let mut portal = Portal { saved, mem };
        let mut fx = Vec::new();
        let opened = portal.wand(
            &mut Live {
                host: &mut *host,
                level,
                pos,
            },
            &mut fx,
        );
        with_memory(|memory| memory.insert((level, pos), portal.mem));
        apply(host, level, pos, fx);
        let Some(state) = opened else {
            return false;
        };
        set_state(host, level, pos, state);
        true
    }
}

static WAND: PortalWand = PortalWand;

pub struct PortalModule;

impl BotaniaModule for PortalModule {
    fn wandable(&self) -> Option<&'static dyn WandableBlock> {
        Some(&WAND)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let block_state = level.block_state(host, pos)?;
        if block_state.block().id(host)? != ID {
            return None;
        }
        let states = host.block_states();
        let state = block_state
            .property(&states, STATE_PROPERTY)
            .ok()
            .flatten()
            .unwrap_or("off");
        let nbt = host.block_entity(level, pos)?.data(host)?;
        Some(readout(
            state,
            read_int(&nbt, KEY_TICKS_OPEN),
            read_int(&nbt, KEY_TICKS_SINCE_LAST_ITEM),
            read_int(&nbt, KEY_STACK_COUNT),
            pos,
        ))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = LOGS.set(r.tag_key(LOGS_TAG));
        let _ = GLIMMERING_LOGS.set(r.tag_key(GLIMMERING_TAG));
        let _ = NATURA_PYLON.set(r.block_key(pylon::NATURA_ID));
        let block = r.block_key(ID);
        let _ = BLOCK.set(block);
        r.block_part(block, PortalLight);
        let ty = r.block_entity_type(TYPE).blocks(&[ID]).build();
        let _ = r.block_entity_part(&ty, PortalPart);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A `Math.random()` that answers `values` in turn, then the last again.
    fn sequence(values: &[f64]) -> impl FnMut() -> f64 + '_ {
        let mut next = 0;
        move || {
            let value = values[next.min(values.len() - 1)];
            next += 1;
            value
        }
    }

    fn item(id: &str) -> Compound {
        compound(vec![("id", Tag::String(id.into()))])
    }

    fn ids(stacks: &[Compound]) -> Vec<String> {
        stacks
            .iter()
            .map(|stack| match stack.get(&key("id")) {
                Some(Tag::String(id)) => id.to_string_lossy(),
                _ => "?".to_owned(),
            })
            .collect()
    }

    const POOL_A: [i32; 3] = [12, 64, 10];
    const POOL_B: [i32; 3] = [8, 64, 10];
    const POOL_C: [i32; 3] = [10, 64, 13];

    /// A scripted level: which frames hold, the pylons, their pools and what the box yields.
    #[derive(Default)]
    struct Fake {
        frames: Vec<Rotation>,
        pylons: Vec<[i32; 3]>,
        mana: HashMap<[i32; 3], i32>,
        gone: Vec<[i32; 3]>,
        intake: RefCell<Vec<Intake>>,
        trade: Option<(Vec<usize>, Vec<Compound>)>,
        scans: RefCell<u32>,
    }

    impl Fake {
        fn with_pylons(frames: &[Rotation], pools: &[([i32; 3], i32)]) -> Self {
            Self {
                frames: frames.to_vec(),
                pylons: pools
                    .iter()
                    .map(|(at, _)| state::add(*at, [0, 1, 0]))
                    .collect(),
                mana: pools.iter().map(|(at, mana)| (*at, *mana)).collect(),
                ..Self::default()
            }
        }

        fn two_pylons(mana: i32) -> Self {
            Self::with_pylons(
                &[Rotation::None, Rotation::Clockwise180],
                &[(POOL_A, mana), (POOL_B, mana)],
            )
        }
    }

    impl World for Fake {
        fn matches(&self, rotation: Rotation) -> bool {
            self.frames.contains(&rotation)
        }

        fn scan_pylons(&self) -> Vec<[i32; 3]> {
            *self.scans.borrow_mut() += 1;
            self.pylons
                .iter()
                .copied()
                .filter(|at| !self.gone.contains(at))
                .collect()
        }

        fn is_pylon(&self, at: [i32; 3]) -> bool {
            self.pylons.contains(&at) && !self.gone.contains(&at)
        }

        fn pool_mana(&self, pylon: [i32; 3]) -> Option<i32> {
            self.mana.get(&state::add(pylon, [0, -1, 0])).copied()
        }

        fn take_items(&mut self, _: PortalState) -> Intake {
            let mut queue = self.intake.borrow_mut();
            if queue.is_empty() {
                Intake::default()
            } else {
                queue.remove(0)
            }
        }

        fn resolve(&self, held: &[Compound]) -> Option<(Vec<usize>, Vec<Compound>)> {
            self.trade
                .clone()
                .filter(|(taken, _)| taken.iter().all(|at| *at < held.len()))
        }
    }

    fn open_portal(ticks_open: i32) -> Portal {
        Portal {
            saved: Saved {
                ticks_open,
                ..Saved::default()
            },
            mem: Transient::default(),
        }
    }

    fn run(portal: &mut Portal, state: PortalState, world: &mut Fake, ticks: usize) -> Vec<Effect> {
        (0..ticks).flat_map(|_| portal.tick(state, world)).collect()
    }

    fn pays(fx: &[Effect]) -> Vec<(Vec<[i32; 3]>, i32)> {
        fx.iter()
            .filter_map(|e| match e {
                Effect::Pay { pylons, per } => Some((pylons.clone(), *per)),
                _ => None,
            })
            .collect()
    }

    fn burst(state: PortalState) -> Effect {
        Effect::Particles { state, count: 36 }
    }

    #[test]
    fn readout_formats_portal_fields() {
        assert_eq!(
            readout("on_z", 65, 2, 3, [1, 64, -2]),
            "Elven Gateway Core at [1, 64, -2]: state on_z, ticksOpen 65, ticksSinceLastItem 2, stacks 3"
        );
    }

    #[test]
    fn the_state_names_are_the_property_values() {
        for state in [PortalState::Off, PortalState::OnX, PortalState::OnZ] {
            assert_eq!(PortalState::from_name(state.name()), Some(state));
        }
        assert_eq!(PortalState::default(), PortalState::Off);
        assert_eq!(PortalState::from_name("on"), None);
    }

    #[test]
    fn rotations_turn_the_frame_and_pick_the_state() {
        assert_eq!(Rotation::None.rotate([2, 3, 0]), [2, 3, 0]);
        assert_eq!(Rotation::Clockwise90.rotate([2, 3, 0]), [0, 3, 2]);
        assert_eq!(Rotation::Clockwise180.rotate([2, 3, 0]), [-2, 3, 0]);
        assert_eq!(Rotation::Counterclockwise90.rotate([2, 3, 0]), [0, 3, -2]);
        let states: Vec<_> = Rotation::ALL.map(Rotation::state).to_vec();
        assert_eq!(
            states,
            [
                PortalState::OnZ,
                PortalState::OnX,
                PortalState::OnZ,
                PortalState::OnX
            ]
        );
        assert_eq!(PortalState::OnZ.rotation(), Some(Rotation::None));
        assert_eq!(PortalState::OnX.rotation(), Some(Rotation::Clockwise90));
        assert_eq!(PortalState::Off.rotation(), None);
    }

    /// The frame as built in `rotation`, with `edit` applied before it is read.
    fn built(
        rotation: Rotation,
        edit: impl FnOnce(&mut HashMap<[i32; 3], Found>),
    ) -> HashMap<[i32; 3], Found> {
        let mut world = HashMap::new();
        for (offset, cell) in cells() {
            let found = match cell {
                Cell::Log => Found {
                    log: true,
                    ..Found::default()
                },
                Cell::Glimmer => Found {
                    log: true,
                    glimmer: true,
                    ..Found::default()
                },
                Cell::Air => Found {
                    air: true,
                    ..Found::default()
                },
                Cell::Core => Found {
                    core: true,
                    ..Found::default()
                },
            };
            world.insert(rotation.rotate(offset), found);
        }
        edit(&mut world);
        world
    }

    fn holds(world: &HashMap<[i32; 3], Found>, rotation: Rotation) -> bool {
        pattern_holds(rotation, |at| world.get(&at).copied().unwrap_or_default())
    }

    #[test]
    fn the_frame_has_8_wood_cells_3_glimmer_9_air_and_one_core() {
        let count = |wanted: Cell| cells().filter(|(_, cell)| *cell == wanted).count();
        assert_eq!(count(Cell::Log), 8);
        assert_eq!(count(Cell::Glimmer), 3);
        assert_eq!(count(Cell::Air), 9);
        assert_eq!(count(Cell::Core), 1);
        assert!(cells().any(|(offset, cell)| offset == [0, 0, 0] && cell == Cell::Core));
        assert!(
            cells().all(|([x, y, z], _)| (-2..=2).contains(&x) && (0..=4).contains(&y) && z == 0)
        );
    }

    #[test]
    fn a_frame_along_x_holds_for_none_and_180_and_not_90() {
        let world = built(Rotation::None, |_| {});
        assert!(holds(&world, Rotation::None));
        assert!(holds(&world, Rotation::Clockwise180));
        assert!(!holds(&world, Rotation::Clockwise90));
        assert!(!holds(&world, Rotation::Counterclockwise90));
    }

    #[test]
    fn a_frame_along_z_holds_for_90_and_270_and_not_none() {
        let world = built(Rotation::Clockwise90, |_| {});
        assert!(holds(&world, Rotation::Clockwise90));
        assert!(holds(&world, Rotation::Counterclockwise90));
        assert!(!holds(&world, Rotation::None));
    }

    #[test]
    fn removing_or_swapping_any_required_cell_breaks_the_frame() {
        for (offset, cell) in cells() {
            let missing = built(Rotation::None, |w| {
                w.insert(offset, Found::default());
            });
            assert!(!holds(&missing, Rotation::None), "{offset:?} {cell:?}");
        }
        let plain_for_glimmer = built(Rotation::None, |w| {
            w.insert(
                [0, 4, 0],
                Found {
                    log: true,
                    ..Found::default()
                },
            );
        });
        assert!(!holds(&plain_for_glimmer, Rotation::None));
        let filled = built(Rotation::None, |w| {
            w.insert(
                [0, 2, 0],
                Found {
                    log: true,
                    ..Found::default()
                },
            );
        });
        assert!(!holds(&filled, Rotation::None));
    }

    #[test]
    fn glimmering_logs_count_as_wood_and_the_corners_are_free() {
        let glimmering_wood = built(Rotation::None, |w| {
            w.insert(
                [2, 1, 0],
                Found {
                    log: true,
                    glimmer: true,
                    ..Found::default()
                },
            );
            w.insert([-2, 0, 0], Found::default());
            w.insert(
                [2, 4, 0],
                Found {
                    air: true,
                    ..Found::default()
                },
            );
        });
        assert!(holds(&glimmering_wood, Rotation::None));
    }

    #[test]
    fn a_closed_core_opens_into_the_state_of_the_first_rotation_that_holds() {
        for (rotation, state) in [
            (Rotation::None, PortalState::OnZ),
            (Rotation::Clockwise90, PortalState::OnX),
            (Rotation::Clockwise180, PortalState::OnZ),
            (Rotation::Counterclockwise90, PortalState::OnX),
        ] {
            let mut world = Fake {
                frames: vec![rotation],
                ..Fake::default()
            };
            let mut fx = Vec::new();
            assert_eq!(open_portal(0).wand(&mut world, &mut fx), Some(state));
        }
        let mut fx = Vec::new();
        assert_eq!(open_portal(0).wand(&mut Fake::default(), &mut fx), None);
    }

    #[test]
    fn an_open_core_checks_only_its_own_rotation() {
        let mut world = Fake {
            frames: vec![Rotation::Clockwise90],
            ..Fake::default()
        };
        let mut portal = open_portal(1);
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert_eq!(
            fx,
            [burst(PortalState::OnZ), Effect::SetState(PortalState::Off)]
        );
        let mut portal = open_portal(1);
        assert!(portal.tick(PortalState::OnX, &mut world).is_empty());
        assert_eq!(portal.saved.ticks_open, 2);
    }

    #[test]
    fn an_off_core_only_resets_its_counter() {
        let mut portal = open_portal(77);
        let fx = portal.tick(PortalState::Off, &mut Fake::two_pylons(1_000_000));
        assert!(fx.is_empty());
        assert_eq!(portal.saved.ticks_open, 0);
    }

    #[test]
    fn nothing_is_taken_before_tick_61() {
        let mut world = Fake::two_pylons(1_000_000);
        world.intake.get_mut().push(Intake {
            any: true,
            bread: true,
            ..Intake::default()
        });
        let mut portal = open_portal(0);
        for _ in 0..60 {
            let fx = portal.tick(PortalState::OnZ, &mut world);
            assert!(!fx.contains(&Effect::Particles {
                state: PortalState::OnZ,
                count: 1
            }));
        }
        assert_eq!(portal.saved.ticks_open, 60);
        assert_eq!(world.intake.borrow().len(), 1);
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert!(fx.contains(&Effect::Particles {
            state: PortalState::OnZ,
            count: 1
        }));
        assert!(world.intake.borrow().is_empty());
    }

    #[test]
    fn scenario_a_two_pylons_pay_100000_each_at_tick_50_only() {
        let mut world = Fake::two_pylons(150_000);
        let mut portal = open_portal(0);
        let fx = run(&mut portal, PortalState::OnZ, &mut world, 49);
        assert!(pays(&fx).is_empty());
        assert!(!fx.iter().any(|e| matches!(e, Effect::Activate(_))));
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert_eq!(portal.saved.ticks_open, 50);
        assert!(
            pays(&fx).is_empty(),
            "ticksOpen is 49 when tick 50 reads it"
        );
        let fx = portal.tick(PortalState::OnZ, &mut world);
        let paid = pays(&fx);
        assert_eq!(paid, [(vec![[12, 65, 10], [8, 65, 10]], 100_000)]);
        assert!(fx.contains(&Effect::Activate([12, 65, 10])));
        let fx = run(&mut portal, PortalState::OnZ, &mut world, 5);
        assert!(pays(&fx).is_empty());
        assert!(fx.contains(&Effect::Activate([12, 65, 10])));
        assert!(!portal.mem.close_now);
    }

    #[test]
    fn three_pylons_split_the_opening_cost_66666_each() {
        let mut world = Fake::with_pylons(
            &[Rotation::None],
            &[(POOL_A, 100_000), (POOL_B, 100_000), (POOL_C, 100_000)],
        );
        let mut portal = open_portal(50);
        let fx = portal.tick(PortalState::OnZ, &mut world);
        let paid = pays(&fx);
        assert_eq!(paid.len(), 1);
        assert_eq!((paid[0].0.len(), paid[0].1), (3, 66_666));
    }

    #[test]
    fn scenario_b_a_short_pool_closes_the_core_in_the_same_tick_and_nobody_pays() {
        let mut world =
            Fake::with_pylons(&[Rotation::None], &[(POOL_A, 150_000), (POOL_B, 50_000)]);
        let mut portal = open_portal(50);
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert!(pays(&fx).is_empty());
        assert_eq!(
            &fx[fx.len() - 2..],
            [Effect::SetState(PortalState::Off), burst(PortalState::OnZ)]
        );
        assert!(!portal.mem.close_now);
        assert_eq!(portal.saved.ticks_open, 51);
    }

    #[test]
    fn scenario_c_fewer_than_two_pylons_closes_the_core() {
        for pools in [vec![], vec![(POOL_A, 1_000_000)]] {
            let mut world = Fake::with_pylons(&[Rotation::None], &pools);
            let mut portal = open_portal(50);
            let fx = portal.tick(PortalState::OnZ, &mut world);
            assert!(pays(&fx).is_empty());
            assert_eq!(
                &fx[fx.len() - 2..],
                [Effect::SetState(PortalState::Off), burst(PortalState::OnZ)]
            );
        }
    }

    #[test]
    fn a_pylon_without_a_pool_entity_leaves_the_payment_short_without_closing() {
        let mut world = Fake::with_pylons(&[Rotation::None], &[(POOL_A, 500_000)]);
        world.pylons.push([8, 65, 10]);
        let mut portal = open_portal(50);
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert!(pays(&fx).is_empty());
        assert!(!fx.contains(&Effect::SetState(PortalState::Off)));
    }

    #[test]
    fn scenario_g_a_broken_frame_closes_the_core_with_the_burst() {
        let mut world = Fake::two_pylons(1_000_000);
        let mut portal = open_portal(10);
        world.frames.clear();
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert_eq!(
            fx,
            [burst(PortalState::OnZ), Effect::SetState(PortalState::Off)]
        );
        assert_eq!(portal.tick(PortalState::Off, &mut world), []);
    }

    #[test]
    fn scenario_d_items_are_kept_and_one_trade_resolves_four_ticks_after_the_last() {
        let ingot = item("botania:manasteel_ingot");
        let mut world = Fake::two_pylons(1_000_000);
        world.trade = Some((vec![0, 1], vec![item("botania:elementium_ingot")]));
        world.intake.get_mut().push(Intake {
            any: true,
            kept: vec![ingot.clone(), ingot.clone()],
            bread: false,
        });
        let mut portal = open_portal(60);
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert_eq!(portal.saved.stacks.len(), 2);
        assert_eq!(portal.saved.ticks_since_last_item, 0);
        assert!(pays(&fx).is_empty());
        for expected in 1..4 {
            let fx = portal.tick(PortalState::OnZ, &mut world);
            assert_eq!(portal.saved.ticks_since_last_item, expected);
            assert!(pays(&fx).is_empty(), "tick {expected}");
        }
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert_eq!(pays(&fx), [(vec![[12, 65, 10], [8, 65, 10]], 250)]);
        assert!(fx.contains(&Effect::Spawn(item("botania:elementium_ingot"))));
        assert!(portal.saved.stacks.is_empty());
        assert_eq!(portal.saved.ticks_since_last_item, 0);
        let fx = run(&mut portal, PortalState::OnZ, &mut world, 10);
        assert!(
            !fx.iter()
                .any(|e| matches!(e, Effect::Spawn(_) | Effect::Pay { .. }))
        );
    }

    #[test]
    fn a_trade_takes_only_its_matched_stacks_and_keeps_the_rest_in_order() {
        let mut world = Fake::two_pylons(1_000_000);
        world.trade = Some((vec![3, 1], vec![item("a"), item("b")]));
        let mut portal = open_portal(100);
        portal.saved.ticks_since_last_item = 9;
        portal.saved.stacks = ["w", "x", "y", "z"].map(item).to_vec();
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert_eq!(ids(&portal.saved.stacks), ["w", "y"]);
        let spawned: Vec<_> = fx
            .iter()
            .filter(|e| matches!(e, Effect::Spawn(_)))
            .collect();
        assert_eq!(spawned.len(), 2);
    }

    #[test]
    fn a_trade_that_cannot_be_paid_keeps_its_inputs_and_the_core_open_and_retries() {
        let mut world = Fake::with_pylons(&[Rotation::None], &[(POOL_A, 100), (POOL_B, 100_000)]);
        world.trade = Some((vec![0], vec![item("out")]));
        let mut portal = open_portal(100);
        portal.saved.stacks = vec![item("in")];
        portal.saved.ticks_since_last_item = 9;
        for _ in 0..3 {
            let fx = portal.tick(PortalState::OnZ, &mut world);
            assert!(
                !fx.iter()
                    .any(|e| matches!(e, Effect::Spawn(_) | Effect::SetState(_)))
            );
            assert_eq!(ids(&portal.saved.stacks), ["in"]);
        }
        world.mana.insert(POOL_A, 100_000);
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert!(fx.contains(&Effect::Spawn(item("out"))));
        assert!(portal.saved.stacks.is_empty());
    }

    #[test]
    fn a_trade_rescans_the_pylons_and_a_pylon_count_below_two_leaves_it_waiting() {
        let mut world = Fake::two_pylons(1_000_000);
        world.trade = Some((vec![0], vec![item("out")]));
        world.gone.push([8, 65, 10]);
        let mut portal = open_portal(100);
        portal.saved.stacks = vec![item("in")];
        portal.saved.ticks_since_last_item = 9;
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert!(*world.scans.borrow() >= 1);
        assert!(!fx.iter().any(|e| matches!(e, Effect::Spawn(_))));
        assert_eq!(ids(&portal.saved.stacks), ["in"]);
        assert_eq!(
            &fx[fx.len() - 2..],
            [Effect::SetState(PortalState::Off), burst(PortalState::OnZ)]
        );
    }

    #[test]
    fn pylon_lookups_reuse_the_cache_while_two_stand_and_rescan_otherwise() {
        let mut world =
            Fake::with_pylons(&[Rotation::None], &[(POOL_A, 1), (POOL_B, 1), (POOL_C, 1)]);
        let mut portal = open_portal(0);
        assert_eq!(portal.locate_pylons(true, &world).len(), 3);
        assert_eq!(portal.locate_pylons(false, &world).len(), 3);
        assert_eq!(*world.scans.borrow(), 1);
        world.gone.push([10, 65, 13]);
        assert_eq!(portal.locate_pylons(false, &world).len(), 2);
        assert_eq!(*world.scans.borrow(), 1);
        assert_eq!(portal.mem.pylons.len(), 3);
        world.gone.push([8, 65, 10]);
        assert_eq!(portal.locate_pylons(false, &world), [[12, 65, 10]]);
        assert_eq!(*world.scans.borrow(), 2);
        assert_eq!(portal.mem.pylons, [[12, 65, 10]]);
        assert_eq!(portal.locate_pylons(false, &world).len(), 1);
        assert_eq!(*world.scans.borrow(), 3);
    }

    #[test]
    fn scenario_e_nothing_kept_means_nothing_to_trade() {
        let mut world = Fake::two_pylons(1_000_000);
        world.intake.get_mut().push(Intake {
            any: true,
            ..Intake::default()
        });
        let mut portal = open_portal(60);
        portal.saved.ticks_since_last_item = 9;
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert!(portal.saved.stacks.is_empty());
        assert_eq!(portal.saved.ticks_since_last_item, 0);
        assert!(
            !fx.iter()
                .any(|e| matches!(e, Effect::Spawn(_) | Effect::Pay { .. } | Effect::Explode))
        );
    }

    #[test]
    fn scenario_f_bread_explodes_once_at_the_end_of_the_tick() {
        let mut world = Fake::two_pylons(1_000_000);
        world.intake.get_mut().push(Intake {
            any: true,
            bread: true,
            ..Intake::default()
        });
        let mut portal = open_portal(60);
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert_eq!(fx.last(), Some(&Effect::Explode));
        assert!(!portal.mem.explode);
        let fx = run(&mut portal, PortalState::OnZ, &mut world, 5);
        assert!(!fx.contains(&Effect::Explode));
    }

    #[test]
    fn a_pending_explosion_waits_while_the_core_closes() {
        let mut world = Fake::two_pylons(1_000_000);
        let mut portal = open_portal(70);
        portal.mem.explode = true;
        portal.mem.close_now = true;
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert!(!fx.contains(&Effect::Explode));
        assert!(portal.mem.explode);
        let fx = portal.tick(PortalState::Off, &mut world);
        assert!(fx.is_empty());
        let mut portal = open_portal(70);
        portal.mem.explode = true;
        world.frames.clear();
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert_eq!(
            fx,
            [burst(PortalState::OnZ), Effect::SetState(PortalState::Off)]
        );
        assert!(portal.mem.explode);
    }

    #[test]
    fn the_core_swirls_one_wisp_a_tick_once_open_and_not_closing() {
        let mut world = Fake::two_pylons(1_000_000);
        let mut portal = open_portal(60);
        let fx = portal.tick(PortalState::OnZ, &mut world);
        let swirls = Effect::Particles {
            state: PortalState::OnZ,
            count: 1,
        };
        assert_eq!(fx.iter().filter(|e| **e == swirls).count(), 1);
        assert!(!fx.iter().any(|e| matches!(e, Effect::SetState(_))));
        portal.mem.close_now = true;
        let fx = portal.tick(PortalState::OnZ, &mut world);
        assert!(!fx.contains(&swirls));
    }

    #[test]
    fn the_wand_opens_a_core_with_a_valid_frame_and_not_a_broken_one() {
        let mut world = Fake {
            frames: vec![Rotation::Clockwise90],
            ..Fake::default()
        };
        let mut fx = Vec::new();
        assert_eq!(
            open_portal(0).wand(&mut world, &mut fx),
            Some(PortalState::OnX)
        );
        assert!(fx.is_empty());
        world.frames.clear();
        assert_eq!(open_portal(0).wand(&mut world, &mut fx), None);
    }

    #[test]
    fn the_trade_box_follows_the_state() {
        assert_eq!(
            trade_box([10, 64, 10], PortalState::OnX),
            ([10.0, 65.0, 9.0], [11.0, 68.0, 12.0])
        );
        assert_eq!(
            trade_box([10, 64, 10], PortalState::OnZ),
            ([9.0, 65.0, 10.0], [12.0, 68.0, 11.0])
        );
    }

    #[test]
    fn the_swirl_sits_on_the_frame_plane_one_to_three_above_the_core() {
        let at = |pick: f64, state| swirl([10, 64, 10], state, sequence(&[pick, 0.5])).at;
        assert_eq!(at(0.0, PortalState::OnZ), [9.0, 65.0, 10.0]);
        assert_eq!(at(0.0, PortalState::OnX), [10.0, 65.0, 9.0]);
        assert_eq!(at(4.5 / 9.0, PortalState::OnZ), [10.0, 66.0, 10.0]);
        assert_eq!(at(8.99 / 9.0, PortalState::OnZ), [11.0, 67.0, 10.0]);
        assert_eq!(at(8.99 / 9.0, PortalState::OnX), [10.0, 67.0, 11.0]);
    }

    #[test]
    fn the_swirl_wisp_is_a_small_green_one_drifting_slowly() {
        let s = swirl(
            [0, 0, 0],
            PortalState::OnZ,
            sequence(&[0.5, 0.0, 1.0, 0.0, 0.75]),
        );
        let size = (0.0 * f64::from(0.15_f32) + f64::from(0.1_f32)) as f32;
        assert_eq!(
            (s.data.size, s.data.r, s.data.g, s.data.b),
            (size, 0.25, 0.5, 0.1875)
        );
        assert_eq!(s.motion, [f64::from(0.25_f32 * 0.2_f32); 3]);
        let full = swirl(
            [0, 0, 0],
            PortalState::OnZ,
            sequence(&[0.5, 1.0, 1.0, 1.0, 1.0, 0.0]),
        );
        assert_eq!((full.data.r, full.data.g, full.data.b), (0.25, 1.0, 0.25));
        assert!((f64::from(full.data.size) - 0.25).abs() < 1.0e-6);
        assert_eq!(full.motion, [f64::from(-0.5_f32 * 0.2_f32); 3]);
    }

    #[test]
    fn the_swirl_stays_in_its_slot_for_any_random() {
        for step in 0..=100 {
            let r = f64::from(step) / 100.0;
            let [x, y, z] = swirl([0, 0, 0], PortalState::OnZ, sequence(&[r])).at;
            assert!(
                (-1.0..=1.0).contains(&x) && (1.0..=3.0).contains(&y) && z == 0.0,
                "{r}"
            );
        }
    }

    #[test]
    fn the_saved_fields_round_trip_under_upstream_keys() {
        let saved = Saved {
            ticks_open: 65,
            ticks_since_last_item: 2,
            stacks: vec![item("a"), item("b"), item("a")],
        };
        let mut nbt = Compound::new();
        for (name, tag) in saved.writes(&Saved::default()) {
            nbt.insert(key(&name), tag.expect("a write"));
        }
        assert_eq!(read(&nbt), saved);
        for name in [
            "ticksOpen",
            "ticksSinceLastItem",
            "stackCount",
            "portalStack0",
            "portalStack1",
            "portalStack2",
        ] {
            assert!(nbt.get(&key(name)).is_some(), "{name}");
        }
        assert_eq!(nbt.get(&key("stackCount")), Some(&Tag::Int(3)));
    }

    #[test]
    fn a_shorter_list_removes_the_stale_stack_keys() {
        let before = Saved {
            stacks: vec![item("a"), item("b"), item("c")],
            ..Saved::default()
        };
        let after = Saved {
            stacks: vec![item("a")],
            ..Saved::default()
        };
        let writes = after.writes(&before);
        let stale: Vec<_> = writes
            .iter()
            .filter(|(_, tag)| tag.is_none())
            .map(|(n, _)| n.as_str())
            .collect();
        assert_eq!(stale, ["portalStack1", "portalStack2"]);
    }

    #[test]
    fn reading_stops_at_the_first_missing_stack_and_defaults_to_empty() {
        assert_eq!(read(&Compound::new()), Saved::default());
        let nbt = compound(vec![
            (KEY_STACK_COUNT, Tag::Int(5)),
            ("portalStack0", Tag::Compound(item("a"))),
            ("portalStack1", Tag::Int(7)),
            ("portalStack2", Tag::Compound(item("c"))),
        ]);
        assert_eq!(ids(&read(&nbt).stacks), ["a"]);
        let negative = compound(vec![(KEY_STACK_COUNT, Tag::Int(-3))]);
        assert!(read(&negative).stacks.is_empty());
    }

    #[test]
    fn clients_get_the_counters_and_not_the_stacks() {
        let saved = Saved {
            ticks_open: 12,
            ticks_since_last_item: 3,
            stacks: vec![item("a")],
        };
        let tag = saved.update_tag();
        assert_eq!(tag.get(&key("ticksOpen")), Some(&Tag::Int(12)));
        assert_eq!(tag.get(&key("ticksSinceLastItem")), Some(&Tag::Int(3)));
        assert!(tag.get(&key("stackCount")).is_none());
        assert!(tag.get(&key("portalStack0")).is_none());
    }

    #[test]
    fn the_costs_and_delays_are_upstreams() {
        assert_eq!((MANA_COST_OPENING, MANA_COST), (200_000, 500));
        assert_eq!((PYLONS_LIGHT_TICK, OPEN_DELAY, TRADE_DELAY), (50, 60, 4));
        assert_eq!((PYLON_RANGE, MIN_PYLONS, BURST_PARTICLES), (5, 2, 36));
    }
}
