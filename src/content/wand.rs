//! Both Wands of the Forest (`WandOfTheForestItem`): binding, wand clicks and block rotation (s4.md §1, s8.md §3.3).
use std::sync::OnceLock;

use mod_api::text::TextStyle;
use mod_api::{
    BlockClass, BlockFace, BlockHit, BlockMetadata, BlockState, BlockUpdateFlags, ComponentType,
    ComponentTypesEvent, Compound, Hand, Host, HostSide, InteractionResult, InventoryTickEvent,
    ItemModelPropertyEvent, ItemNameEvent, ItemPart, ItemPlace, ItemStackView, LevelRef, LivingRef,
    LoopContext, PlayerRef, RegisterItemTintSourcesEvent, Registrar, RegistrationContext,
    ServerHost, SoundSource, Tag, TagKey, Text, UseItemEvent, UseOnEvent,
};
use mod_api::{HostBlockStates, HostTransaction, ItemTintInput};

use crate::content::particles::{self, SPARKLE, SparkleData};
use crate::content::petals::PETAL_COLOURS;
use crate::module::BotaniaModule;
use crate::state::{key, whole_number};

/// `botania:twig_wand`.
pub const ID: &str = "botania:twig_wand";

/// `botania:dreamwood_wand`.
pub const DREAMWOOD_ID: &str = "botania:dreamwood_wand";

/// The two wand items, which differ only in their name and its mode colour (`BotaniaItems`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WandKind {
    Livingwood,
    Dreamwood,
}

impl WandKind {
    /// In declaration order, so `kind as usize` indexes a `map` of it.
    pub const ALL: [Self; 2] = [Self::Livingwood, Self::Dreamwood];

    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Livingwood => ID,
            Self::Dreamwood => DREAMWOOD_ID,
        }
    }

    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    const fn name_key(self) -> &'static str {
        match self {
            Self::Livingwood => "item.botania.twig_wand",
            Self::Dreamwood => "item.botania.dreamwood_wand",
        }
    }

    /// `modeChatFormatting`.
    const fn mode_colour(self) -> &'static str {
        match self {
            Self::Livingwood => "dark_green",
            Self::Dreamwood => "light_purple",
        }
    }
}

/// Whether the item `id` is a wand.
#[must_use]
pub fn is_wand(id: &str) -> bool {
    WandKind::from_id(id).is_some()
}

/// The stack data component holding upstream's NBT keys.
pub const COMPONENT: &str = "botania:wand";

/// The item model property the bind layer switches on.
pub const BIND_MODE_PROPERTY: &str = "botania:bindmode";

/// The tint source colouring the wand's top (`slot` 1) and bottom (`slot` 2).
pub const COLOR_TINT: &str = "botania:wand_color";

/// `BotaniaSounds.ding`.
pub const DING: &str = "botania:ding";

/// `BotaniaTags.Blocks.UNWANDABLE`.
const UNWANDABLE: &str = "botania:unwandable";

const KEY_COLOR1: &str = "color1";
const KEY_COLOR2: &str = "color2";
const KEY_BIND_MODE: &str = "bindMode";
const KEY_BOUND: [&str; 3] = ["boundTileX", "boundTileY", "boundTileZ"];

/// `Bound.UNBOUND_POS`: `boundTileY` at `Integer.MIN_VALUE` means no binding attempt.
const UNBOUND_POS: [i32; 3] = [0, i32::MIN, 0];

/// `setBlockAndUpdate`: neighbours and clients.
const UPDATE_ALL: BlockUpdateFlags = BlockUpdateFlags::from_bits_retain(3);

static WANDS: OnceLock<[mod_api::ItemKey; 2]> = OnceLock::new();
static UNWANDABLE_TAG: OnceLock<TagKey> = OnceLock::new();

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

/// The `botania:wand` component: upstream's stack NBT (`Wand:493–526`), each key kept only once written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WandData {
    pub color1: i32,
    pub color2: i32,
    pub bind_mode: Option<bool>,
    pub bound_tile: Option<[i32; 3]>,
}

impl WandData {
    #[must_use]
    pub fn with_colors(color1: i32, color2: i32) -> Self {
        Self {
            color1,
            color2,
            ..Self::default()
        }
    }

    /// `getBindMode`: bind mode unless set otherwise.
    #[must_use]
    pub fn bind_mode(self) -> bool {
        self.bind_mode.unwrap_or(true)
    }

    /// `getBindingAttempt`.
    #[must_use]
    pub fn binding_attempt(self) -> Option<[i32; 3]> {
        self.bound_tile.filter(|pos| pos[1] != i32::MIN)
    }

    /// `setBindingAttempt`; `None` writes `UNBOUND_POS`.
    #[must_use]
    pub fn attempting(self, pos: Option<[i32; 3]>) -> Self {
        Self {
            bound_tile: Some(pos.unwrap_or(UNBOUND_POS)),
            ..self
        }
    }

    /// `getColor1`/`getColor2` for a tint `slot`, as a petal colour index.
    #[must_use]
    pub fn color(self, slot: i32) -> i32 {
        if slot == 2 { self.color2 } else { self.color1 }
    }

    #[must_use]
    pub fn read(nbt: &Compound) -> Self {
        let number = |name: &str| nbt.get(&key(name)).and_then(whole_number);
        let int = |name: &str| number(name).and_then(|value| i32::try_from(value).ok());
        let bound = KEY_BOUND.map(int);
        Self {
            color1: int(KEY_COLOR1).unwrap_or(0),
            color2: int(KEY_COLOR2).unwrap_or(0),
            bind_mode: number(KEY_BIND_MODE).map(|value| value != 0),
            bound_tile: bound.iter().any(Option::is_some).then(|| {
                [
                    bound[0].unwrap_or(0),
                    bound[1].unwrap_or(i32::MIN),
                    bound[2].unwrap_or(0),
                ]
            }),
        }
    }

    #[must_use]
    pub fn write(self) -> Compound {
        let mut nbt = Compound::new();
        nbt.insert(key(KEY_COLOR1), Tag::Int(self.color1));
        nbt.insert(key(KEY_COLOR2), Tag::Int(self.color2));
        if let Some(bind) = self.bind_mode {
            nbt.insert(key(KEY_BIND_MODE), Tag::Byte(i8::from(bind)));
        }
        if let Some(bound) = self.bound_tile {
            for (name, value) in KEY_BOUND.into_iter().zip(bound) {
                nbt.insert(key(name), Tag::Int(value));
            }
        }
        nbt
    }
}

/// The `botania:wand` component's codec: a compound with upstream's keys.
pub struct WandComponent;

impl mod_api::Component for WandComponent {
    type Value = WandData;

    fn id(&self) -> &str {
        COMPONENT
    }

    fn decode(&self, value: &Tag) -> Option<WandData> {
        match value {
            Tag::Compound(nbt) => Some(WandData::read(nbt)),
            _ => None,
        }
    }

    fn encode(&self, value: WandData) -> Tag {
        Tag::Compound(value.write())
    }
}

fn wand_data(stack: &mod_api::ItemStack) -> WandData {
    stack.get(&WandComponent).unwrap_or_default()
}

fn view_data(stack: &ItemStackView<'_>) -> WandData {
    stack.get(&WandComponent).unwrap_or_default()
}

pub use crate::mana::hsv_to_rgb;

/// One sparkle of the bind beam: where, and its options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeamSparkle {
    pub at: [f64; 3],
    pub data: SparkleData,
}

/// `doParticleBeam` (`Wand:408–430`): rainbow sparkles every 0.05 blocks from `from` towards `to`.
#[must_use]
pub fn beam(from: [f64; 3], to: [f64; 3], hue_start: f32) -> Vec<BeamSparkle> {
    const STEP: f64 = 0.05;
    let diff: [f64; 3] = std::array::from_fn(|i| to[i] - from[i]);
    let length = diff.iter().map(|c| c * c).sum::<f64>().sqrt();
    if length < 1.0e-4 {
        return Vec::new();
    }
    let movement = diff.map(|c| c / length * STEP);
    let movement_length = movement.iter().map(|c| c * c).sum::<f64>().sqrt();
    let iters = (length / movement_length) as i32;
    let hue_per = 1.0 / iters as f32;
    let mut at = from;
    (0..iters)
        .map(|i| {
            let hue = i as f32 * hue_per + hue_start;
            let color = hsv_to_rgb(hue - hue.floor(), 1.0, 1.0);
            let [r, g, b] = [16, 8, 0].map(|shift| ((color >> shift) & 0xFF) as f32 / 255.0);
            let sparkle = BeamSparkle {
                at,
                data: SparkleData {
                    size: 0.5,
                    r,
                    g,
                    b,
                    m: 4,
                },
            };
            at = std::array::from_fn(|k| at[k] + movement[k]);
            sparkle
        })
        .collect()
}

/// `doParticleBeamWithOffset`, sent from the server: block centre to block centre.
fn send_beam(host: &mut dyn ServerHost, level: LevelRef, from: [i32; 3], to: [i32; 3]) {
    let Some(sparkle) = SPARKLE.get() else {
        return;
    };
    let centre = |pos: [i32; 3]| pos.map(|c| f64::from(c) + 0.5);
    for spark in beam(centre(from), centre(to), particles::math_random() as f32) {
        level.send_particles(
            host,
            &sparkle.options(spark.data),
            None,
            spark.at,
            [0.0; 3],
            0.0,
            0,
        );
    }
}

/// `Direction`, with the clockwise turns `getClockWise(Axis)` and `getCounterClockWise(Axis)` make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Facing {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

/// `Direction.values()` order, which `BlockStateProperties.FACING` keeps.
pub const FACINGS: [Facing; 6] = [
    Facing::Down,
    Facing::Up,
    Facing::North,
    Facing::South,
    Facing::West,
    Facing::East,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Facing {
    #[must_use]
    pub fn from_normal(normal: [i32; 3]) -> Option<Self> {
        FACINGS.into_iter().find(|facing| facing.normal() == normal)
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        FACINGS.into_iter().find(|facing| facing.name() == name)
    }

    #[must_use]
    pub const fn normal(self) -> [i32; 3] {
        match self {
            Self::Down => [0, -1, 0],
            Self::Up => [0, 1, 0],
            Self::North => [0, 0, -1],
            Self::South => [0, 0, 1],
            Self::West => [-1, 0, 0],
            Self::East => [1, 0, 0],
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Up => "up",
            Self::North => "north",
            Self::South => "south",
            Self::West => "west",
            Self::East => "east",
        }
    }

    #[must_use]
    pub const fn axis(self) -> Axis {
        match self {
            Self::Down | Self::Up => Axis::Y,
            Self::North | Self::South => Axis::Z,
            Self::West | Self::East => Axis::X,
        }
    }

    #[must_use]
    pub const fn is_negative(self) -> bool {
        matches!(self, Self::Down | Self::North | Self::West)
    }

    #[must_use]
    pub const fn opposite(self) -> Self {
        match self {
            Self::Down => Self::Up,
            Self::Up => Self::Down,
            Self::North => Self::South,
            Self::South => Self::North,
            Self::West => Self::East,
            Self::East => Self::West,
        }
    }

    const fn block_face(self) -> BlockFace {
        match self {
            Self::Down => BlockFace::Down,
            Self::Up => BlockFace::Up,
            Self::North => BlockFace::North,
            Self::South => BlockFace::South,
            Self::West => BlockFace::West,
            Self::East => BlockFace::East,
        }
    }

    /// `Direction.getClockWise(Axis)`: a quarter turn about `axis`; a direction on the axis stays.
    #[must_use]
    pub const fn clockwise(self, axis: Axis) -> Self {
        use Facing::{Down, East, North, South, Up, West};
        match (axis, self) {
            (Axis::X, Down) => South,
            (Axis::X, South) => Up,
            (Axis::X, Up) => North,
            (Axis::X, North) => Down,
            (Axis::Y, North) => East,
            (Axis::Y, East) => South,
            (Axis::Y, South) => West,
            (Axis::Y, West) => North,
            (Axis::Z, Down) => West,
            (Axis::Z, West) => Up,
            (Axis::Z, Up) => East,
            (Axis::Z, East) => Down,
            (_, other) => other,
        }
    }

    /// `Direction.getCounterClockWise(Axis)`.
    #[must_use]
    pub const fn counter_clockwise(self, axis: Axis) -> Self {
        self.clockwise(axis).clockwise(axis).clockwise(axis)
    }

    /// `getClockwiseDirectionForSide` (`Wand:365–367`): clockwise as seen looking at `side`.
    #[must_use]
    pub const fn clockwise_for_side(self, side: Self) -> Self {
        if side.is_negative() {
            self.counter_clockwise(side.axis())
        } else {
            self.clockwise(side.axis())
        }
    }
}

/// The reads and edits block rotation needs from a state, by serialized property name and value.
pub trait StateView: Sized + PartialEq {
    fn get(&self, name: &str) -> Option<String>;
    /// The property's legal values in definition order.
    fn values(&self, name: &str) -> Option<Vec<String>>;
    fn with(&self, name: &str, value: &str) -> Option<Self>;
}

fn has_values<S: StateView>(state: &S, name: &str, expected: &[&str]) -> bool {
    state
        .values(name)
        .is_some_and(|values| expected.iter().all(|e| values.iter().any(|v| v == e)))
}

fn set_or_keep<S: StateView>(
    state: S,
    name: &str,
    value: &str,
    survives: &dyn Fn(&S) -> bool,
) -> S {
    match state.with(name, value) {
        Some(next) if survives(&next) => next,
        _ => state,
    }
}

/// `iterateToNextValidPropertyValue` (`Wand:371–396`): the first surviving value after the current one, wrapping.
fn next_valid<S: StateView>(
    state: S,
    name: &str,
    values: &[String],
    survives: &dyn Fn(&S) -> bool,
) -> S {
    let Some(current) = state.get(name) else {
        return state;
    };
    let start = values
        .iter()
        .position(|v| *v == current)
        .map_or(values.len(), |i| i + 1);
    let after = values[start.min(values.len())..].iter();
    let before = values.iter().take_while(|v| **v != current);
    for value in after.chain(before) {
        if let Some(next) = state.with(name, value).filter(|next| survives(next)) {
            return next;
        }
    }
    state
}

/// `rotateClockwiseAroundSide` (`Wand:354–360`): turn until a state survives, or back to the start.
fn turn_around_side<S: StateView>(
    side: Facing,
    start: Facing,
    state_for: &dyn Fn(Facing) -> Option<S>,
    survives: &dyn Fn(&S) -> bool,
) -> Option<S> {
    let mut dir = start;
    loop {
        dir = dir.clockwise_for_side(side);
        let candidate = state_for(dir);
        if dir == start {
            return candidate;
        }
        if let Some(candidate) = candidate.filter(|c| survives(c)) {
            return Some(candidate);
        }
    }
}

/// `rotateFacingDirection` (`Wand:285–343`).
fn rotate_facing<S: StateView>(state: S, side: Facing, survives: &dyn Fn(&S) -> bool) -> S {
    let double_chest = has_values(&state, "type", &["single", "left", "right"])
        && state.get("type").as_deref() != Some("single");
    let extended = has_values(&state, "extended", &["true", "false"])
        && state.get("extended").as_deref() == Some("true");
    let bed = has_values(&state, "part", &["head", "foot"]);
    if double_chest || extended || bed {
        return state;
    }
    let Some(facing) = state.get("facing").as_deref().and_then(Facing::from_name) else {
        return state;
    };
    let possible = state.values("facing").unwrap_or_default();
    let horizontal = possible.len() == 4
        && FACINGS[2..]
            .iter()
            .all(|f| possible.iter().any(|v| v == f.name()));
    let direct = |dir: Facing| state.with("facing", dir.name());
    if has_values(&state, "face", &["floor", "wall", "ceiling"]) && horizontal {
        if side.axis() == Axis::Y {
            return turn_around_side(side, facing, &direct, survives).unwrap_or(state);
        }
        let face = state.get("face").unwrap_or_default();
        if face == "wall" && facing.axis() == side.axis() {
            return set_or_keep(state, "facing", facing.opposite().name(), survives);
        }
        let effective = match face.as_str() {
            "floor" => Facing::Down,
            "ceiling" => Facing::Up,
            _ => facing,
        };
        let attached = |dir: Facing| match dir {
            Facing::Up => state.with("face", "ceiling"),
            Facing::Down => state.with("face", "floor"),
            _ => state.with("face", "wall")?.with("facing", dir.name()),
        };
        return turn_around_side(side, effective, &attached, survives).unwrap_or(state);
    }
    let all: Vec<String> = FACINGS
        .iter()
        .map(|f| f.name().to_owned())
        .filter(|name| possible.contains(name))
        .collect();
    if all.len() < FACINGS.len() {
        return if all.is_empty() {
            state
        } else {
            next_valid(state, "facing", &all, survives)
        };
    }
    if facing.axis() != side.axis() {
        return turn_around_side(side, facing, &direct, survives).unwrap_or(state);
    }
    set_or_keep(state, "facing", facing.opposite().name(), survives)
}

/// `manipulateBlockstate` (`Wand:226–281`) for a block outside `#botania:unwandable`. `slab` is `instanceof SlabBlock`.
///
/// Engine gaps: `RotatedPillarBlock` is read as "has an `axis` of x, y, z", and upstream's last fallback
/// (`BlockState.rotate` by 90/180/270) has no API, so a state with none of these properties stays.
pub fn manipulate<S: StateView>(
    state: S,
    side: Facing,
    slab: bool,
    survives: &dyn Fn(&S) -> bool,
) -> S {
    if has_values(&state, "axis", &["x", "y", "z"]) {
        let values = state.values("axis").unwrap_or_default();
        return next_valid(state, "axis", &values, survives);
    }
    let sixteen: Vec<String> = (0..16).map(|i| i.to_string()).collect();
    if state
        .values("rotation")
        .is_some_and(|values| values == sixteen)
    {
        return next_valid(state, "rotation", &sixteen, survives);
    }
    let pipe = FACINGS
        .iter()
        .all(|f| has_values(&state, f.name(), &["true", "false"]));
    if pipe {
        let toggled = if state.get(side.name()).as_deref() == Some("true") {
            "false"
        } else {
            "true"
        };
        return set_or_keep(state, side.name(), toggled, survives);
    }
    if side.axis() != Axis::Y {
        if slab {
            match state.get("type").as_deref() {
                Some("top") => return state.with("type", "bottom").unwrap_or(state),
                Some("bottom") => return state.with("type", "top").unwrap_or(state),
                _ => {}
            }
        } else if has_values(&state, "half", &["top", "bottom"]) {
            let values = state.values("half").unwrap_or_default();
            let current = state.get("half").unwrap_or_default();
            let at = values.iter().position(|v| *v == current).unwrap_or(0);
            let next = values[(at + 1) % values.len()].clone();
            return set_or_keep(state, "half", &next, survives);
        }
    }
    if state.values("facing").is_some() {
        return rotate_facing(state, side, survives);
    }
    state
}

/// A world state read through the block metadata.
struct GameState<'a> {
    state: BlockState,
    meta: &'a dyn BlockMetadata,
}

impl PartialEq for GameState<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.state == other.state
    }
}

impl StateView for GameState<'_> {
    fn get(&self, name: &str) -> Option<String> {
        self.meta
            .property(self.state, name)
            .ok()
            .flatten()
            .map(str::to_owned)
    }

    fn values(&self, name: &str) -> Option<Vec<String>> {
        let definition = self.meta.state_definition(self.state.block()).ok()?;
        definition
            .iter()
            .find(|property| property.name == name)
            .map(|property| property.values.to_vec())
    }

    fn with(&self, name: &str, value: &str) -> Option<Self> {
        Some(Self {
            state: self.meta.with(self.state, name, value).ok()?,
            meta: self.meta,
        })
    }
}

const COMMAND_BLOCKS: [&str; 3] = [
    "minecraft:command_block",
    "minecraft:chain_command_block",
    "minecraft:repeating_command_block",
];

/// The rotated state for a sneak-click on `side` (`Wand:177–181`), if the player may build and it changes anything.
fn rotated_state(
    host: &dyn Host,
    level: LevelRef,
    player: PlayerRef,
    event: &UseOnEvent<'_>,
    side: Facing,
) -> Option<BlockState> {
    let pos = event.pos;
    if player.may_use_item_at(host, pos, side.block_face(), event.stack) != Some(true) {
        return None;
    }
    let state = level.block_state(host, pos)?;
    let metadata = host.block_states().metadata()?;
    let meta: &dyn BlockMetadata = &*metadata;
    let command = meta
        .name(state.block())
        .is_ok_and(|name| COMMAND_BLOCKS.contains(&name));
    if command && player.can_use_game_master_blocks(host) != Some(true) {
        return None;
    }
    let unwandable = UNWANDABLE_TAG
        .get()
        .is_some_and(|tag| state.is_in_tag(host.tags(), tag.typed()) == Some(true));
    if unwandable {
        return None;
    }
    let slab = host
        .block_states()
        .block_class(state, BlockClass::Slab)
        .ok()
        .flatten()
        .unwrap_or(false);
    let survives = |s: &GameState<'_>| level.can_survive(host, pos, s.state).unwrap_or(false);
    let next = manipulate(GameState { state, meta }, side, slab, &survives).state;
    (next != state).then_some(next)
}

const LAPIS_BLOCK: &str = "minecraft:lapis_block";

fn is_lapis_block(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    level
        .block(host, pos)
        .and_then(|block| block.id(host))
        .is_some_and(|id| id == LAPIS_BLOCK)
}

/// The player, their level and whether they sneak (`isSecondaryUseActive`, `isShiftKeyDown`).
fn clicker(host: &dyn Host, player: u128) -> Option<(PlayerRef, LevelRef, bool, bool)> {
    let player = host.player(player)?;
    let level = player.level(host)?;
    let secondary = player.is_secondary_use_active(host) == Some(true);
    let shift = player
        .body(host)
        .and_then(|b| b.entity().is_shift_key_down(host))
        == Some(true);
    Some((player, level, secondary, shift))
}

/// `useOn` (`Wand:161–222`) on the server: binding, rotation, selection, then the block's own wand use.
fn server_use_on(host: &mut dyn ServerHost, event: &UseOnEvent<'_>) -> Option<InteractionResult> {
    let (player, level, secondary, shift) = clicker(&*host, event.player)?;
    let side = Facing::from_normal(event.face)?;
    let mut data = wand_data(event.stack);
    let attempt = data.binding_attempt();
    let save = |host: &mut dyn ServerHost, data: WandData| {
        let mut stack = event.stack.clone();
        if stack.set(&WandComponent, data).is_ok()
            && let Some(body) = player.body(&*host)
        {
            let _ = LivingRef::new(body.entity()).set_hand_item(host, event.hand, Some(stack));
        }
    };
    if secondary {
        if let Some(source) = attempt.filter(|source| *source != event.pos) {
            data = data.attempting(None);
            save(host, data);
            if let Some(bindable) = bindable_at(&*host, level, source) {
                if bindable.bind_to(host, level, source, event.pos) {
                    send_beam(host, level, source, event.pos);
                }
                return Some(InteractionResult::Success);
            }
        }
        if let Some(next) = rotated_state(&*host, level, player, event, side) {
            let _ = level.set_block(host, event.pos, next, UPDATE_ALL);
            if let Some(sound) = host.block_states().sound(next) {
                let at = event.pos.map(|c| f64::from(c) + 0.5);
                level.play_sound(
                    host,
                    sound.place.as_str(),
                    at,
                    SoundSource::Blocks,
                    1.0,
                    1.0,
                    None,
                );
            }
            return Some(InteractionResult::Success);
        }
    }
    if is_lapis_block(&*host, level, event.pos)
        && crate::content::enchanter::try_form(host, level, event.pos, player)
    {
        return Some(InteractionResult::Success);
    }
    if data.bind_mode() && shift {
        let selectable = bindable_at(&*host, level, event.pos)
            .filter(|block| block.can_select(&*host, level, event.pos, event.player));
        if selectable.is_some() {
            let again = attempt == Some(event.pos);
            save(host, data.attempting((!again).then_some(event.pos)));
            player.play_sound(host, DING, SoundSource::Players, 0.11, 1.0);
            return Some(InteractionResult::Success);
        }
    }
    let wandable = wandable_at(&*host, level, event.pos)?;
    let used =
        wandable.on_used_by_wand(host, level, event.pos, Some(event.player), shift, event.hit);
    Some(if used {
        InteractionResult::Success
    } else {
        InteractionResult::Fail
    })
}

/// The client's side of `useOn`: the same answer from reads alone, so the arm swings; the server acts.
fn client_use_on(host: &dyn Host, event: &UseOnEvent<'_>) -> Option<InteractionResult> {
    let (player, level, secondary, shift) = clicker(host, event.player)?;
    let side = Facing::from_normal(event.face)?;
    let data = wand_data(event.stack);
    let attempt = data.binding_attempt();
    let binds = attempt
        .is_some_and(|source| source != event.pos && bindable_at(host, level, source).is_some());
    let rotates = || rotated_state(host, level, player, event, side).is_some();
    let forms = || {
        is_lapis_block(host, level, event.pos)
            && crate::content::enchanter::can_form(host, level, event.pos)
    };
    let selects = || {
        data.bind_mode()
            && shift
            && bindable_at(host, level, event.pos)
                .is_some_and(|block| block.can_select(host, level, event.pos, event.player))
    };
    let succeeds = (secondary && (binds || rotates()))
        || forms()
        || selects()
        || wandable_at(host, level, event.pos).is_some();
    succeeds.then_some(InteractionResult::Success)
}

/// A wand's item Parts.
struct WandPart(WandKind);

#[mod_api::sunrise_part]
impl ItemPart for WandPart {
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Server(host) => server_use_on(host, event),
            HostSide::Client(host) => client_use_on(host, event),
        }
    }

    /// `use` (`Wand:445–454`): sneaking flips the mode on the server; the ding is the player's alone.
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Server(host) => {
                let (player, _, secondary, _) = clicker(&*host, event.player)?;
                if !secondary {
                    return None;
                }
                let data = wand_data(event.stack);
                let mut stack = event.stack.clone();
                let flipped = WandData {
                    bind_mode: Some(!data.bind_mode()),
                    ..data
                };
                if stack.set(&WandComponent, flipped).is_ok()
                    && let Some(body) = player.body(&*host)
                {
                    let _ =
                        LivingRef::new(body.entity()).set_hand_item(host, event.hand, Some(stack));
                }
                player.play_sound(host, DING, SoundSource::Players, 0.1, 1.0);
                Some(InteractionResult::Success)
            }
            HostSide::Client(host) => {
                let (_, _, secondary, _) = clicker(host, event.player)?;
                secondary.then_some(InteractionResult::Success)
            }
        }
    }

    /// `inventoryTick` (`Wand:434–440`): forget an attempt whose block is no longer bindable.
    fn inventory_tick(&self, host: &mut dyn ServerHost, event: &mut InventoryTickEvent<'_>) {
        let owner = match event.place {
            ItemPlace::PlayerSlot { player, .. } | ItemPlace::PlayerHand { player, .. } => *player,
            _ => return,
        };
        let Some(attempt) = event
            .place
            .with_stack(host, |stack| view_data(&stack).binding_attempt())
            .flatten()
        else {
            return;
        };
        let Some(level) = host.player(owner).and_then(|player| player.level(&*host)) else {
            return;
        };
        if bindable_at(&*host, level, attempt).is_some() {
            return;
        }
        let place = event.place;
        let _ = host.transaction(|host, tx| {
            place.edit(host, tx, |editor| {
                let data = editor.get(&WandComponent).unwrap_or_default();
                let _ = editor.set(&WandComponent, data.attempting(None));
            })
        });
    }

    /// `getName` (`Wand:486–489`): the name, then the mode in the kind's colour in brackets.
    fn item_name(&self, _: &dyn LoopContext, event: &mut ItemNameEvent<'_>) {
        *event.name = Some(wand_name(self.0, view_data(&event.stack).bind_mode()));
    }
}

fn wand_name(kind: WandKind, bind_mode: bool) -> Text {
    let mode = if bind_mode { "bind" } else { "function" };
    let mut style = TextStyle::default();
    style.color = Some(kind.mode_colour().into());
    Text::translate(kind.name_key(), Vec::new())
        .append(Text::literal(" ("))
        .append(
            Text::translate(format!("botaniamisc.wandMode.{mode}"), Vec::new()).with_style(style),
        )
        .append(Text::literal(")"))
}

/// The wand items, their component, model property, tint source and clicks.
pub struct WandModule;

impl BotaniaModule for WandModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = UNWANDABLE_TAG.set(r.tag_key(UNWANDABLE));
        let wands = WandKind::ALL.map(|kind| r.item_key(kind.id()));
        let _ = WANDS.set(wands);
        for (kind, wand) in WandKind::ALL.into_iter().zip(wands) {
            r.item_part(wand, WandPart(kind));
        }
    }

    fn component_types(&self, _: &RegistrationContext, event: &mut ComponentTypesEvent<'_>) {
        event.register(ComponentType::new(COMPONENT));
    }

    fn item_model_property(
        &self,
        _: &dyn mod_api::ClientHost,
        event: &mut ItemModelPropertyEvent<'_>,
    ) {
        if event.property == BIND_MODE_PROPERTY {
            event.value = wand_data(event.stack).bind_mode();
        }
    }

    /// `ColorHandler:125–127`: `getPetalLikeColor(DyeColor.byId(colorN))`.
    fn register_item_tint_sources(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterItemTintSourcesEvent<'_>,
    ) {
        let Ok(id) = mod_api::Identifier::parse(COLOR_TINT) else {
            return;
        };
        event.register(id, |config| {
            let slot = tint_slot(config)?;
            Ok(
                move |_host: &dyn mod_api::ClientHost, input: &ItemTintInput<'_>| {
                    0xFF00_0000 | petal_colour(wand_data(input.stack).color(slot))
                },
            )
        });
    }
}

/// The `slot` of a `botania:wand_color` tint entry: 1 (top) or 2 (bottom), as any whole numeric tag.
fn tint_slot(config: &Tag) -> Result<i32, String> {
    match config.get("slot").and_then(whole_number) {
        Some(slot @ (1 | 2)) => Ok(slot as i32),
        _ => Err(format!("{COLOR_TINT}: slot must be 1 or 2, got {config:?}")),
    }
}

/// `DyeColor.byId`: an unknown id is white.
#[must_use]
pub fn petal_colour(id: i32) -> u32 {
    usize::try_from(id)
        .ok()
        .and_then(|i| PETAL_COLOURS.get(i))
        .copied()
        .unwrap_or(PETAL_COLOURS[0])
}

/// Whether `hand`'s stack is either wand: the HUD's gate.
#[must_use]
pub fn holds_wand(host: &dyn Host, player: PlayerRef, hand: Hand) -> bool {
    let Some(wands) = WANDS.get() else {
        return false;
    };
    let Some(body) = player.body(host) else {
        return false;
    };
    LivingRef::new(body.entity())
        .with_hand_item(host, hand, |stack| wands.contains(&stack.item()))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    struct Fake {
        definition: Vec<(&'static str, Vec<&'static str>)>,
        values: BTreeMap<&'static str, String>,
    }

    impl Fake {
        fn new(
            definition: Vec<(&'static str, Vec<&'static str>)>,
            set: &[(&'static str, &str)],
        ) -> Self {
            let mut values: BTreeMap<_, _> = definition
                .iter()
                .map(|(n, v)| (*n, v[0].to_owned()))
                .collect();
            for (name, value) in set {
                values.insert(name, (*value).to_owned());
            }
            Self { definition, values }
        }

        fn at(&self, name: &str) -> &str {
            &self.values[name]
        }
    }

    impl StateView for Fake {
        fn get(&self, name: &str) -> Option<String> {
            self.values.get(name).cloned()
        }

        fn values(&self, name: &str) -> Option<Vec<String>> {
            self.definition
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.iter().map(|s| (*s).to_owned()).collect())
        }

        fn with(&self, name: &str, value: &str) -> Option<Self> {
            let (key, legal) = self.definition.iter().find(|(n, _)| *n == name)?;
            legal.contains(&value).then(|| {
                let mut next = self.clone();
                next.values.insert(key, value.to_owned());
                next
            })
        }
    }

    const SIX: [&str; 6] = ["north", "east", "south", "west", "up", "down"];
    const ALWAYS: &dyn Fn(&Fake) -> bool = &|_| true;

    fn pillar(axis: &str) -> Fake {
        Fake::new(vec![("axis", vec!["x", "y", "z"])], &[("axis", axis)])
    }

    #[test]
    fn the_component_round_trips_with_upstream_defaults() {
        let fresh = WandData::with_colors(0, 14);
        assert!(fresh.bind_mode());
        assert_eq!(fresh.binding_attempt(), None);
        assert_eq!(WandData::read(&fresh.write()), fresh);
        let busy = WandData {
            bind_mode: Some(false),
            ..fresh.attempting(Some([3, -7, 12]))
        };
        assert_eq!(WandData::read(&busy.write()), busy);
        assert_eq!(busy.binding_attempt(), Some([3, -7, 12]));
        let cleared = busy.attempting(None);
        assert_eq!(cleared.bound_tile, Some(UNBOUND_POS));
        assert_eq!(cleared.binding_attempt(), None);
        assert_eq!(WandData::read(&Compound::new()), WandData::default());
        let codec = WandComponent;
        assert_eq!(
            mod_api::Component::decode(&codec, &mod_api::Component::encode(&codec, busy)),
            Some(busy)
        );
        assert_eq!(mod_api::Component::decode(&codec, &Tag::Int(3)), None);
    }

    #[test]
    fn both_wands_count_as_a_wand_and_nothing_else_does() {
        assert!(is_wand("botania:twig_wand"));
        assert!(is_wand("botania:dreamwood_wand"));
        assert!(!is_wand("botania:dreamwood_twig"));
        assert!(!is_wand("botania:livingwood_twig"));
        for (index, kind) in WandKind::ALL.into_iter().enumerate() {
            assert_eq!(kind as usize, index);
            assert_eq!(WandKind::from_id(kind.id()), Some(kind));
        }
    }

    #[test]
    fn each_wand_is_named_by_its_id_with_its_own_mode_colour() {
        let expected = |item: &str, mode: &str, colour: &str| {
            let mut style = TextStyle::default();
            style.color = Some(colour.into());
            Text::translate(item, Vec::new())
                .append(Text::literal(" ("))
                .append(Text::translate(mode, Vec::new()).with_style(style))
                .append(Text::literal(")"))
        };
        assert_eq!(
            wand_name(WandKind::Livingwood, true),
            expected(
                "item.botania.twig_wand",
                "botaniamisc.wandMode.bind",
                "dark_green"
            )
        );
        assert_eq!(
            wand_name(WandKind::Dreamwood, false),
            expected(
                "item.botania.dreamwood_wand",
                "botaniamisc.wandMode.function",
                "light_purple"
            )
        );
    }

    #[test]
    fn colours_come_from_the_petal_table_and_unknown_ids_are_white() {
        let data = WandData::with_colors(14, 11);
        assert_eq!(petal_colour(data.color(1)), 0xDD_111F);
        assert_eq!(petal_colour(data.color(2)), 0x24_48EB);
        assert_eq!(petal_colour(99), 0xF0_FAFF);
        assert_eq!(petal_colour(-1), 0xF0_FAFF);
    }

    #[test]
    fn clockwise_turns_match_direction() {
        assert_eq!(Facing::North.clockwise(Axis::Y), Facing::East);
        assert_eq!(Facing::North.counter_clockwise(Axis::Y), Facing::West);
        assert_eq!(Facing::Up.clockwise(Axis::Y), Facing::Up);
        assert_eq!(Facing::Down.clockwise(Axis::X), Facing::South);
        assert_eq!(Facing::Down.clockwise(Axis::Z), Facing::West);
        assert_eq!(Facing::North.clockwise_for_side(Facing::Down), Facing::West);
        assert_eq!(Facing::North.clockwise_for_side(Facing::Up), Facing::East);
        for side in FACINGS {
            for dir in FACINGS {
                let four = (0..4).fold(dir, |d, _| d.clockwise_for_side(side));
                assert_eq!(four, dir);
            }
        }
    }

    #[test]
    fn pillars_and_rotations_go_to_the_next_surviving_value() {
        assert_eq!(
            manipulate(pillar("x"), Facing::Up, false, ALWAYS).at("axis"),
            "y"
        );
        assert_eq!(
            manipulate(pillar("z"), Facing::Up, false, ALWAYS).at("axis"),
            "x"
        );
        let not_y = |s: &Fake| s.at("axis") != "y";
        assert_eq!(
            manipulate(pillar("x"), Facing::Up, false, &not_y).at("axis"),
            "z"
        );
        let sixteen: Vec<&str> = vec![
            "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15",
        ];
        let sign = Fake::new(vec![("rotation", sixteen)], &[("rotation", "15")]);
        assert_eq!(
            manipulate(sign, Facing::Up, false, ALWAYS).at("rotation"),
            "0"
        );
        let stuck = |s: &Fake| s.at("axis") == "x";
        assert_eq!(
            manipulate(pillar("x"), Facing::Up, false, &stuck),
            pillar("x")
        );
    }

    #[test]
    fn pipe_blocks_toggle_the_clicked_face() {
        let definition = SIX.iter().map(|f| (*f, vec!["false", "true"])).collect();
        let lichen = Fake::new(definition, &[("up", "true")]);
        let toggled = manipulate(lichen.clone(), Facing::Up, false, ALWAYS);
        assert_eq!(toggled.at("up"), "false");
        assert_eq!(
            manipulate(lichen, Facing::East, false, ALWAYS).at("east"),
            "true"
        );
    }

    #[test]
    fn slabs_flip_on_a_side_click_and_halves_cycle() {
        let slab = |t| {
            Fake::new(
                vec![("type", vec!["top", "bottom", "double"])],
                &[("type", t)],
            )
        };
        assert_eq!(
            manipulate(slab("top"), Facing::North, true, ALWAYS).at("type"),
            "bottom"
        );
        assert_eq!(
            manipulate(slab("bottom"), Facing::West, true, ALWAYS).at("type"),
            "top"
        );
        assert_eq!(
            manipulate(slab("bottom"), Facing::Up, true, ALWAYS).at("type"),
            "bottom"
        );
        assert_eq!(
            manipulate(slab("double"), Facing::North, true, ALWAYS).at("type"),
            "double"
        );
        let stairs = Fake::new(
            vec![
                ("facing", vec!["north", "south", "west", "east"]),
                ("half", vec!["top", "bottom"]),
            ],
            &[("half", "bottom")],
        );
        assert_eq!(
            manipulate(stairs.clone(), Facing::South, false, ALWAYS).at("half"),
            "top"
        );
        let turned = manipulate(stairs, Facing::Up, false, ALWAYS);
        assert_eq!(
            (turned.at("half"), turned.at("facing")),
            ("bottom", "south")
        );
    }

    #[test]
    fn six_way_facings_turn_about_the_clicked_face_or_flip_on_its_axis() {
        let six = || vec![("facing", SIX.to_vec())];
        let observer = |f| Fake::new(six(), &[("facing", f)]);
        assert_eq!(
            manipulate(observer("north"), Facing::Up, false, ALWAYS).at("facing"),
            "east"
        );
        assert_eq!(
            manipulate(observer("north"), Facing::Down, false, ALWAYS).at("facing"),
            "west"
        );
        assert_eq!(
            manipulate(observer("north"), Facing::South, false, ALWAYS).at("facing"),
            "south"
        );
        assert_eq!(
            manipulate(observer("up"), Facing::East, false, ALWAYS).at("facing"),
            "north"
        );
        let piston = Fake::new(
            vec![
                ("extended", vec!["false", "true"]),
                ("facing", SIX.to_vec()),
            ],
            &[("extended", "true")],
        );
        assert_eq!(
            manipulate(piston.clone(), Facing::Up, false, ALWAYS),
            piston
        );
        let chest = Fake::new(
            vec![
                ("facing", vec!["north", "south", "west", "east"]),
                ("type", vec!["single", "left", "right"]),
            ],
            &[("type", "left")],
        );
        assert_eq!(manipulate(chest.clone(), Facing::Up, false, ALWAYS), chest);
    }

    #[test]
    fn horizontal_facings_cycle_in_direction_order() {
        let furnace = |f| {
            Fake::new(
                vec![("facing", vec!["north", "south", "west", "east"])],
                &[("facing", f)],
            )
        };
        assert_eq!(
            manipulate(furnace("north"), Facing::Up, false, ALWAYS).at("facing"),
            "south"
        );
        assert_eq!(
            manipulate(furnace("east"), Facing::North, false, ALWAYS).at("facing"),
            "north"
        );
        let hopper = Fake::new(
            vec![("facing", vec!["down", "north", "south", "west", "east"])],
            &[],
        );
        assert_eq!(
            manipulate(hopper, Facing::Up, false, ALWAYS).at("facing"),
            "north"
        );
    }

    #[test]
    fn attached_blocks_move_between_floor_wall_and_ceiling() {
        let button = |face, facing| {
            Fake::new(
                vec![
                    ("face", vec!["floor", "wall", "ceiling"]),
                    ("facing", vec!["north", "south", "west", "east"]),
                ],
                &[("face", face), ("facing", facing)],
            )
        };
        let wall = manipulate(button("wall", "north"), Facing::Up, false, ALWAYS);
        assert_eq!((wall.at("face"), wall.at("facing")), ("wall", "east"));
        let flipped = manipulate(button("wall", "north"), Facing::South, false, ALWAYS);
        assert_eq!(
            (flipped.at("face"), flipped.at("facing")),
            ("wall", "south")
        );
        let down = manipulate(button("wall", "north"), Facing::East, false, ALWAYS);
        assert_eq!((down.at("face"), down.at("facing")), ("floor", "north"));
        let lifted = manipulate(button("floor", "north"), Facing::East, false, ALWAYS);
        assert_eq!((lifted.at("face"), lifted.at("facing")), ("wall", "south"));
    }

    #[test]
    fn a_state_with_nothing_to_turn_stays() {
        let plain = Fake::new(vec![("lit", vec!["false", "true"])], &[]);
        assert_eq!(manipulate(plain.clone(), Facing::Up, false, ALWAYS), plain);
    }

    #[test]
    fn the_beam_steps_0_05_with_a_rainbow_of_half_size_sparkles() {
        let sparks = beam([0.5, 0.5, 0.5], [2.5, 0.5, 0.5], 0.0);
        assert_eq!(sparks.len(), 40);
        assert_eq!(sparks[0].at, [0.5, 0.5, 0.5]);
        assert!((sparks[1].at[0] - 0.55).abs() < 1e-9);
        assert_eq!(
            (sparks[0].data.r, sparks[0].data.g, sparks[0].data.b),
            (1.0, 0.0, 0.0)
        );
        assert!(sparks.iter().all(|s| s.data.size == 0.5 && s.data.m == 4));
        assert!(beam([1.0; 3], [1.0; 3], 0.3).is_empty());
    }

    #[test]
    fn hsv_matches_mth() {
        assert_eq!(hsv_to_rgb(0.0, 1.0, 1.0), 0xFF_0000);
        assert_eq!(hsv_to_rgb(1.0 / 3.0, 1.0, 1.0), 0x00_FF00);
        assert_eq!(hsv_to_rgb(0.5, 1.0, 1.0), 0x00_FFFF);
        assert_eq!(hsv_to_rgb(0.999, 1.0, 1.0) >> 16, 0xFF);
    }

    #[test]
    fn a_client_stack_with_int_widened_keys_keeps_function_mode() {
        let nbt = crate::state::compound(vec![
            (KEY_COLOR1, Tag::Int(14)),
            (KEY_COLOR2, Tag::Short(11)),
            (KEY_BIND_MODE, Tag::Int(0)),
        ]);
        let data = WandData::read(&nbt);
        assert!(!data.bind_mode());
        assert_eq!((data.color1, data.color2), (14, 11));
        let server = WandData::read(&crate::state::compound(vec![(KEY_BIND_MODE, Tag::Byte(0))]));
        assert_eq!(server.bind_mode, Some(false));
        assert_eq!(WandData::read(&data.write()), data);
    }

    #[test]
    fn a_tint_slot_reads_from_any_whole_numeric_tag() {
        let entry =
            |slot: Tag| Tag::compound([("type", Tag::String(COLOR_TINT.into())), ("slot", slot)]);
        for slot in [
            Tag::Byte(2),
            Tag::Short(2),
            Tag::Int(2),
            Tag::Long(2),
            Tag::Float(2.0f32.to_bits()),
            Tag::Double(2.0f64.to_bits()),
        ] {
            assert_eq!(tint_slot(&entry(slot.clone())), Ok(2), "{slot:?}");
        }
        assert_eq!(tint_slot(&entry(Tag::Double(1.0f64.to_bits()))), Ok(1));
        assert!(tint_slot(&entry(Tag::Double(1.5f64.to_bits()))).is_err());
        assert!(tint_slot(&entry(Tag::Int(3))).is_err());
        assert!(tint_slot(&entry(Tag::String("2".into()))).is_err());
        assert!(tint_slot(&Tag::compound([("type", Tag::String(COLOR_TINT.into()))])).is_err());
        let data = WandData::with_colors(14, 11);
        assert_eq!((data.color(1), data.color(2)), (14, 11));
    }
}
