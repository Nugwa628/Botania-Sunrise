//! The Mana Enchanter (`botania:enchanter`; s6.md §5; lane s6-enchanter).
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};

use mod_api::{
    BlockClick, BlockEntityOnLoadEvent, BlockEntityPart, BlockEntitySideScope,
    BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockHit, BlockKey, BlockPart, BlockState,
    BlockUpdateFlags, Compound, Host, HostBlockStates, HostSide, Identifier, InteractionResult,
    ItemKey, ItemStack, LevelRandomHost, LevelRef, PlayerRef, PreRemoveSideEffectsEvent, Registrar,
    RegistrationContext, ServerHost, SoundSource, StateConstraint, Tag, TagKey, TagMembers,
    UseItemOnEvent, UseWithoutItemEvent,
};

use crate::content::flowers::generating::rosa_arcana::read_enchantments;
use crate::content::particles::{WISP, WispData, math_random};
use crate::content::spark::{self, SparkAttachable};
use crate::content::wand::{self, WandableBlock};
use crate::mana::{ManaBlock, ManaReceiver};
use crate::module::BotaniaModule;
use crate::state::{self, KEY_MANA, compound, key, whole_number};

/// `BotaniaBlocks.enchanter`, the block and its item.
pub const ID: &str = "botania:enchanter";
const TYPE: &str = "enchanter";
const NAME: &str = "Mana Enchanter";

/// `BotaniaStateProperties.ENCHANTER_DIRECTION`.
pub const AXIS_PROPERTY: &str = "axis";

/// Upstream's saved keys (`Ench:1160–1240`), plus the port's `axis`, which `/botania info` has no block state to read.
pub const KEY_MANA_REQUIRED: &str = "manaRequired";
pub const KEY_STAGE: &str = "stage";
pub const KEY_STAGE_TICKS: &str = "stageTicks";
pub const KEY_STAGE3_END_TICKS: &str = "stage3EndTicks";
pub const KEY_ITEM: &str = "item";
pub const KEY_ENCHANTS: &str = "enchantsToApply";
pub const KEY_AXIS: &str = "axis";

/// The pylon block entity's keys the enchanter writes each tick (read by `pylon.rs`).
pub const PYLON_ID: &str = "botania:mana_pylon";
pub const PYLON_ACTIVATED: &str = "activated";
pub const PYLON_CENTER: &str = "center";

const LAPIS: &str = "minecraft:lapis_block";
const OBSIDIAN: &str = "minecraft:obsidian";
const CRYING_OBSIDIAN: &str = "minecraft:crying_obsidian";
const BOOK: &str = "minecraft:book";
const ENCHANTED_BOOK: &str = "minecraft:enchanted_book";
const FLOWERS_TAG: &str = "botania:enchanter_flowers";
const COMPONENT_ENCHANTMENTS: &str = "minecraft:enchantments";
const COMPONENT_STORED: &str = "minecraft:stored_enchantments";
const COMPONENT_ENCHANTABLE: &str = "minecraft:enchantable";
const ENCHANTMENT_REGISTRY: &str = "minecraft:enchantment";
const TREASURE_TAG: &str = "minecraft:treasure";

const FORM_SOUND: &str = "botania:enchanter_form";
const FADE_SOUND: &str = "botania:enchanter_fade";
const ENCHANT_SOUND: &str = "botania:enchanter_enchant";

const UPDATE_ALL: BlockUpdateFlags = BlockUpdateFlags::from_bits_retain(3);

/// `gatherEnchants` reads books every 20 stage ticks (`Ench:235`).
const BOOK_INTERVAL: i32 = 20;
/// `DO_ENCHANT` lasts 100 ticks, `RESET` 20 (`Ench:344–350`, `:457–463`).
const ENCHANT_TICKS: i32 = 100;
const RESET_TICKS: i32 = 20;
/// An idle enchanter validates its pattern every 10 ticks (`Ench:168–173`).
const IDLE_CHECK_INTERVAL: u32 = 10;
const MANA_SYNC_INTERVAL: i32 = 5;
const ENCHANT_SPARKLES: usize = 25;
const WISP_BURST: usize = 50;

pub static BLOCK: ManaBlock = ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt)));

static FLOWERS: OnceLock<TagKey> = OnceLock::new();

/// `Direction.Axis` of the enchanter: X or Z (`ENCHANTER_DIRECTION`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Axis {
    #[default]
    X,
    Z,
}

impl Axis {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::Z => "z",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "x" => Some(Self::X),
            "z" => Some(Self::Z),
            _ => None,
        }
    }

    /// The pylons' offsets from the enchanter (`PYLON_LOCATIONS`, `Ench:105–112`).
    #[must_use]
    pub const fn pylons(self) -> [[i32; 3]; 6] {
        match self {
            Self::X => [
                [5, 1, 0],
                [-5, 1, 0],
                [4, 1, 3],
                [-4, 1, 3],
                [4, 1, -3],
                [-4, 1, -3],
            ],
            Self::Z => [
                [0, 1, 5],
                [0, 1, -5],
                [3, 1, 4],
                [3, 1, -4],
                [-3, 1, 4],
                [-3, 1, -4],
            ],
        }
    }
}

/// `ManaEnchanterBlockEntity$State`, ordinals as saved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Stage {
    #[default]
    Idle = 0,
    GatherEnchants = 1,
    GatherMana = 2,
    DoEnchant = 3,
    Reset = 4,
}

impl Stage {
    #[must_use]
    pub const fn ordinal(self) -> i32 {
        self as i32
    }

    #[must_use]
    pub const fn from_ordinal(ordinal: i32) -> Option<Self> {
        match ordinal {
            0 => Some(Self::Idle),
            1 => Some(Self::GatherEnchants),
            2 => Some(Self::GatherMana),
            3 => Some(Self::DoEnchant),
            4 => Some(Self::Reset),
            _ => None,
        }
    }

    /// `advanceStage`'s successor (`Ench:319–335`); the last stage wraps to idle.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Idle => Self::GatherEnchants,
            Self::GatherEnchants => Self::GatherMana,
            Self::GatherMana => Self::DoEnchant,
            Self::DoEnchant => Self::Reset,
            Self::Reset => Self::Idle,
        }
    }
}

/// The enchanter's saved data (`writePacketNBT`, `Ench:1160`).
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub mana: i32,
    /// −1 until `GATHER_MANA` computes it; 0 once the mana is in.
    pub mana_required: i32,
    pub stage: Stage,
    pub stage_ticks: i32,
    pub stage3_end_ticks: i32,
    /// The item in the slot, as `ItemStack.to_nbt` writes it; absent when empty.
    pub item: Option<Compound>,
    /// `enchantsToApply`: enchantment ids with the levels the books gave.
    pub enchants: Vec<(String, u32)>,
    pub axis: Axis,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            mana: 0,
            mana_required: -1,
            stage: Stage::Idle,
            stage_ticks: 0,
            stage3_end_ticks: 0,
            item: None,
            enchants: Vec::new(),
            axis: Axis::X,
        }
    }
}

fn read_i32(nbt: &Compound, name: &str) -> Option<i32> {
    let value = whole_number(nbt.get(&key(name))?)?;
    i32::try_from(value).ok()
}

/// `id=level,id=level` as `enchantsToApply` holds it; a malformed entry is skipped.
#[must_use]
pub fn parse_enchants(text: &str) -> Vec<(String, u32)> {
    text.split(',')
        .filter_map(|entry| {
            let (id, level) = entry.split_once('=')?;
            let level = level.trim().parse::<u32>().ok()?;
            (!id.is_empty()).then(|| (id.to_owned(), level))
        })
        .collect()
}

#[must_use]
pub fn format_enchants(enchants: &[(String, u32)]) -> String {
    enchants
        .iter()
        .map(|(id, level)| format!("{id}={level}"))
        .collect::<Vec<_>>()
        .join(",")
}

#[must_use]
pub fn read(nbt: &Compound) -> Saved {
    let item = match nbt.get(&key(KEY_ITEM)) {
        Some(Tag::Compound(item)) if !item.is_empty() => Some(item.clone()),
        _ => None,
    };
    let enchants = match nbt.get(&key(KEY_ENCHANTS)) {
        Some(Tag::String(text)) => parse_enchants(&text.to_string_lossy()),
        _ => Vec::new(),
    };
    let axis = match nbt.get(&key(KEY_AXIS)) {
        Some(Tag::String(name)) => Axis::from_name(&name.to_string_lossy()).unwrap_or_default(),
        _ => Axis::default(),
    };
    Saved {
        mana: read_i32(nbt, KEY_MANA).unwrap_or(0),
        mana_required: read_i32(nbt, KEY_MANA_REQUIRED).unwrap_or(-1),
        stage: read_i32(nbt, KEY_STAGE)
            .and_then(Stage::from_ordinal)
            .unwrap_or_default(),
        stage_ticks: read_i32(nbt, KEY_STAGE_TICKS).unwrap_or(0),
        stage3_end_ticks: read_i32(nbt, KEY_STAGE3_END_TICKS).unwrap_or(0),
        item,
        enchants,
        axis,
    }
}

/// An item's `id` string from its saved compound.
fn item_id(item: &Compound) -> Option<String> {
    match item.get(&key("id")) {
        Some(Tag::String(id)) => Some(id.to_string_lossy()),
        _ => None,
    }
}

impl Saved {
    /// Every saved field; `item` is written only when the slot is full (`Ench:1192`).
    #[must_use]
    pub fn fields(&self) -> Vec<(&'static str, Tag)> {
        let mut fields = vec![
            (KEY_MANA, Tag::Int(self.mana)),
            (KEY_MANA_REQUIRED, Tag::Int(self.mana_required)),
            (KEY_STAGE, Tag::Int(self.stage.ordinal())),
            (KEY_STAGE_TICKS, Tag::Int(self.stage_ticks)),
            (KEY_STAGE3_END_TICKS, Tag::Int(self.stage3_end_ticks)),
            (
                KEY_ENCHANTS,
                Tag::String(format_enchants(&self.enchants).as_str().into()),
            ),
            (KEY_AXIS, Tag::String(self.axis.name().into())),
        ];
        if let Some(item) = &self.item {
            fields.push((KEY_ITEM, Tag::Compound(item.clone())));
        }
        fields
    }

    /// The writes that bring a block entity's compound to this state: an empty slot removes `item`.
    #[must_use]
    pub fn writes(&self) -> Vec<(&'static str, Option<Tag>)> {
        let mut writes: Vec<_> = self
            .fields()
            .into_iter()
            .map(|(name, tag)| (name, Some(tag)))
            .collect();
        if self.item.is_none() {
            writes.push((KEY_ITEM, None));
        }
        writes
    }

    /// The first enchantment's `ResourceLocation`, for `/botania info`.
    fn item_name(&self) -> String {
        self.item
            .as_ref()
            .and_then(item_id)
            .unwrap_or_else(|| "none".to_owned())
    }

    /// `advanceStage` (`Ench:319–335`): the next stage, ticks reset, clients told.
    fn advance(&mut self, effects: &mut Vec<Effect>) {
        match self.stage {
            Stage::DoEnchant => self.stage3_end_ticks = self.stage_ticks,
            Stage::Reset => self.stage3_end_ticks = 0,
            _ => {}
        }
        self.stage = self.stage.next();
        self.stage_ticks = 0;
        effects.push(Effect::Sync);
    }

    /// `onUsedByWand` (`Ench:98–120`): an idle enchanter holding an enchantable item starts gathering once a book qualifies.
    pub fn start(&mut self, item_enchantable: bool, book: bool) -> bool {
        if self.stage != Stage::Idle || self.item.is_none() || !item_enchantable || !book {
            return false;
        }
        self.advance(&mut Vec::new());
        true
    }
}

/// What a tick asks the host layer to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Every pylon's `activated`, with the enchanter as `center` while active.
    Pylons(bool),
    /// The pattern broke: lapis block back, the break effect and `enchanter_fade`.
    Fade,
    /// A book's enchantment was taken: `botania:ding`.
    Ding,
    /// Register this enchanter's spark with every pool spark of its network.
    Register,
    /// Item enchanted: 25 sparkles and `enchanter_enchant`.
    EnchantFx,
    /// Send the block entity to clients.
    Sync,
}

/// The world a tick reads: the pattern, the books and the enchantment registry.
pub trait Surroundings {
    /// The formed pattern holds for `axis` (`FORMED_MULTIBLOCK.validate`).
    fn formed(&mut self, axis: Axis) -> bool;

    /// The first book in the scan box whose first enchantment is not in `listed` and is valid for the item.
    fn next_book(&mut self, listed: &[(String, u32)]) -> Option<(String, u32)>;

    /// `manaRequired` for `enchants`.
    fn required(&mut self, enchants: &[(String, u32)]) -> i32;
}

impl Saved {
    /// One server tick (`Ench:255–316`): `idle_ticks` is the unsaved counter that spaces an idle enchanter's checks.
    pub fn tick(&mut self, idle_ticks: &mut u32, world: &mut dyn Surroundings) -> Vec<Effect> {
        let mut effects = vec![Effect::Pylons(self.stage == Stage::GatherMana)];
        if self.stage == Stage::Idle {
            *idle_ticks = idle_ticks.wrapping_add(1);
            if !(*idle_ticks).is_multiple_of(IDLE_CHECK_INTERVAL) {
                return effects;
            }
        } else {
            self.stage_ticks += 1;
        }
        if !world.formed(self.axis) {
            effects.push(Effect::Fade);
            return effects;
        }
        match self.stage {
            Stage::Idle => {}
            Stage::GatherEnchants => self.gather_enchants(world, &mut effects),
            Stage::GatherMana => self.gather_mana(world, &mut effects),
            Stage::DoEnchant => {
                if self.stage_ticks >= ENCHANT_TICKS {
                    if let Some(item) = &mut self.item {
                        apply_enchantments(item, &self.enchants);
                    }
                    self.enchants.clear();
                    self.mana_required = -1;
                    self.mana = 0;
                    effects.push(Effect::EnchantFx);
                    self.advance(&mut effects);
                }
            }
            Stage::Reset => {
                if self.stage_ticks >= RESET_TICKS {
                    self.advance(&mut effects);
                }
            }
        }
        effects
    }

    /// `gatherEnchants` (`Ench:235–305`).
    fn gather_enchants(&mut self, world: &mut dyn Surroundings, effects: &mut Vec<Effect>) {
        if self.stage_ticks % BOOK_INTERVAL != 0 {
            return;
        }
        if let Some(enchant) = world.next_book(&self.enchants) {
            self.enchants.push(enchant);
            effects.push(Effect::Ding);
        } else if self.enchants.is_empty() {
            self.stage = Stage::Idle;
        } else {
            self.advance(effects);
        }
    }

    /// `gatherMana` (`Ench:407–617`).
    fn gather_mana(&mut self, world: &mut dyn Surroundings, effects: &mut Vec<Effect>) {
        if self.mana_required == -1 {
            self.mana_required = world.required(&self.enchants);
        } else if self.mana >= self.mana_required {
            self.mana_required = 0;
            effects.push(Effect::Pylons(false));
            self.advance(effects);
        } else {
            effects.push(Effect::Register);
            if self.stage_ticks % MANA_SYNC_INTERVAL == 0 {
                effects.push(Effect::Sync);
            }
        }
    }
}

impl ManaReceiver for Saved {
    fn current_mana(&self) -> i32 {
        self.mana
    }

    /// `manaRequired` for a receiver, 0 until it is computed (`/botania mana` clamps to it).
    fn capacity(&self) -> i32 {
        self.mana_required.max(0)
    }

    /// `receiveMana` (`Ench:1113`): clamped to `manaRequired`.
    fn receive(&mut self, mana: i32) -> i32 {
        let before = self.mana;
        self.mana = before.saturating_add(mana).clamp(0, self.capacity());
        self.mana - before
    }

    fn can_receive_from_bursts(&self) -> bool {
        self.mana_required > 0
    }

    /// s6.md §9.1 item 6; the stage is its ordinal.
    fn readout(&self, pos: [i32; 3], time: i64) -> String {
        let enchants = self
            .enchants
            .iter()
            .map(|(id, level)| format!("{id}={level}"))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "{NAME} at {pos:?}: stage {}, stageTicks {}, mana {}/{}, item {}, enchants [{enchants}], axis {}, t={time}",
            self.stage.ordinal(),
            self.stage_ticks,
            self.mana,
            self.mana_required,
            self.item_name(),
            self.axis.name()
        )
    }
}

/// What the mana formula needs of an enchantment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Facts {
    /// The registry's selection weight, which stands in for `Rarity.getWeight`.
    pub weight: u32,
    pub treasure: bool,
}

/// `gatherMana`'s `manaRequired` (`Ench:407–460`): each term an `f32` product left to right, truncated to int and summed.
#[must_use]
pub fn mana_required(enchants: &[(String, u32)], facts: impl Fn(&str) -> Option<Facts>) -> i32 {
    let mut required = 0i32;
    for (id, level) in enchants {
        let Some(facts) = facts(id) else {
            continue;
        };
        let weight = i32::try_from(facts.weight.min(15)).unwrap_or(15);
        let level = i32::try_from(*level).unwrap_or(i32::MAX);
        let count = enchants.len() as f32;
        let mut term = 5000.0f32 * ((15 - weight) as f32 * 1.05f32);
        term *= (3.0f32 + level.wrapping_mul(level) as f32) * 0.25f32;
        term *= 0.9f32 + count * 0.05f32;
        term *= if facts.treasure { 1.25f32 } else { 1.0f32 };
        required = required.wrapping_add(term as i32);
    }
    required
}

/// `ItemStack.enchant` for each enchantment the item has no level of (`Ench:353–420`), on the saved item compound.
pub fn apply_enchantments(item: &mut Compound, enchants: &[(String, u32)]) {
    let mut components = match item.get(&key("components")) {
        Some(Tag::Compound(components)) => components.clone(),
        _ => Compound::new(),
    };
    let mut levels = match components.get(&key(COMPONENT_ENCHANTMENTS)) {
        Some(Tag::Compound(levels)) => levels.clone(),
        _ => Compound::new(),
    };
    for (id, level) in enchants {
        let held = levels
            .get(&key(id))
            .and_then(whole_number)
            .is_some_and(|held| held > 0);
        if !held {
            levels.insert(key(id), Tag::Int(i32::try_from(*level).unwrap_or(i32::MAX)));
        }
    }
    components.insert(key(COMPONENT_ENCHANTMENTS), Tag::Compound(levels));
    item.insert(key("components"), Tag::Compound(components));
}

/// What a pattern cell holds, as far as the pattern cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Obsidian,
    Flower,
    Pylon,
    Lapis,
    Enchanter,
    Other,
}

/// What the pattern wants at an offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    Obsidian,
    Flower,
    Pylon,
    /// The core: lapis before forming, the enchanter after.
    Core,
}

/// `PATTERN` (`Ench`, Patchouli rows = x, chars = z, layers y+1, y, y−1; `_` is any block), rotation none = axis Z.
const LAYERS: [(i32, [&str; 7]); 3] = [
    (
        1,
        [
            "_P_______P_",
            "___________",
            "___________",
            "P_________P",
            "___________",
            "___________",
            "_P_______P_",
        ],
    ),
    (
        0,
        [
            "_F_______F_",
            "___________",
            "____F_F____",
            "F____L____F",
            "____F_F____",
            "___________",
            "_F_______F_",
        ],
    ),
    (
        -1,
        [
            "___________",
            "____BBB____",
            "___B_B_B___",
            "___BB0BB___",
            "___B_B_B___",
            "____BBB____",
            "___________",
        ],
    ),
];

/// The 34 required cells as offsets from the core, rotation none.
static PATTERN: LazyLock<Vec<([i32; 3], Wants)>> = LazyLock::new(|| {
    let mut cells = Vec::new();
    for (dy, rows) in LAYERS {
        for (row, line) in rows.iter().enumerate() {
            for (col, symbol) in line.chars().enumerate() {
                let wants = match symbol {
                    'P' => Wants::Pylon,
                    'F' => Wants::Flower,
                    'L' => Wants::Core,
                    'B' | '0' => Wants::Obsidian,
                    _ => continue,
                };
                cells.push(([row as i32 - 3, dy, col as i32 - 5], wants));
            }
        }
    }
    cells
});

/// `Rotation.CLOCKWISE_90` on an offset: `(x, z)` becomes `(−z, x)`.
const fn rotate(offset: [i32; 3], axis: Axis) -> [i32; 3] {
    match axis {
        Axis::Z => offset,
        Axis::X => [-offset[2], offset[1], offset[0]],
    }
}

/// `validate` for one orientation: every required cell holds what it wants (`formed` makes the core the enchanter).
pub fn pattern_holds(axis: Axis, formed: bool, mut cell_at: impl FnMut([i32; 3]) -> Cell) -> bool {
    PATTERN.iter().all(|(offset, wants)| {
        let cell = cell_at(rotate(*offset, axis));
        match wants {
            Wants::Obsidian => cell == Cell::Obsidian,
            Wants::Flower => cell == Cell::Flower,
            Wants::Pylon => cell == Cell::Pylon,
            Wants::Core if formed => cell == Cell::Enchanter,
            Wants::Core => cell == Cell::Lapis,
        }
    })
}

/// `canEnchanterExist` (`Ench:1455`): the axis of the first rotation (none, then 90°) the unformed pattern holds in.
pub fn find_axis(mut cell_at: impl FnMut([i32; 3]) -> Cell) -> Option<Axis> {
    [Axis::Z, Axis::X]
        .into_iter()
        .find(|axis| pattern_holds(*axis, false, &mut cell_at))
}

/// What a click on the block does (`EnchBlock:94–193`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    Nothing,
    Wand,
    /// A single item with `minecraft:enchantable` and no enchantments, not a book.
    Enchantable,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    /// The wand's own use, or an item the slot refuses.
    Pass,
    /// The held item goes into the slot and the hand empties.
    Insert,
    /// The slot's item goes to the player.
    GiveBack,
    /// A busy enchanter takes the click and does nothing.
    Swallow,
}

#[must_use]
pub fn click(saved: &Saved, held: Held) -> Click {
    if held == Held::Wand {
        return Click::Pass;
    }
    match (saved.item.is_some(), held) {
        (false, Held::Enchantable) => Click::Insert,
        (false, _) => Click::Pass,
        (true, _) if saved.stage == Stage::Idle => Click::GiveBack,
        (true, _) => Click::Swallow,
    }
}

/// `ItemStack.isEnchantable` from a stack's facts: the item's `enchantable` component, which the stack's patch can set or remove, and no enchantments yet.
#[must_use]
pub fn is_enchantable(default_has_component: bool, patch: &Compound) -> bool {
    let removed = patch.contains_key(&key(&format!("!{COMPONENT_ENCHANTABLE}")));
    let set = patch.contains_key(&key(COMPONENT_ENCHANTABLE));
    (set || (default_has_component && !removed))
        && read_enchantments(patch, COMPONENT_ENCHANTMENTS).is_empty()
}

fn stack_enchantable(host: &dyn Host, stack: &ItemStack) -> bool {
    let default = host
        .item_default_component(stack.item(), COMPONENT_ENCHANTABLE)
        .is_some();
    let patch = stack
        .components()
        .map(|components| components.as_nbt().clone())
        .unwrap_or_default();
    is_enchantable(default, &patch)
}

/// The first enchantment of a book's `stored_enchantments`, in the component's compound order (Java `HashMap` order of the ids).
#[must_use]
pub fn first_stored(patch: &Compound) -> Option<(String, u32)> {
    read_enchantments(patch, COMPONENT_STORED)
        .into_iter()
        .next()
}

fn centre(pos: [i32; 3]) -> [f64; 3] {
    pos.map(|c| f64::from(c) + 0.5)
}

fn play(host: &mut dyn ServerHost, level: LevelRef, sound: &str, at: [f64; 3]) {
    level.play_sound(host, sound, at, SoundSource::Blocks, 1.0, 1.0, None);
}

/// The blocks the pattern names, resolved once per scan.
struct Keys {
    obsidian: Option<BlockKey>,
    crying: Option<BlockKey>,
    lapis: Option<BlockKey>,
    enchanter: Option<BlockKey>,
    pylon: Option<BlockKey>,
}

impl Keys {
    fn of(host: &dyn Host) -> Self {
        Self {
            obsidian: host.block_key(OBSIDIAN),
            crying: host.block_key(CRYING_OBSIDIAN),
            lapis: host.block_key(LAPIS),
            enchanter: host.block_key(ID),
            pylon: host.block_key(PYLON_ID),
        }
    }

    fn cell(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Cell {
        let Some(found) = level.block(host, pos) else {
            return Cell::Other;
        };
        let is = |key: Option<BlockKey>| key == Some(found);
        if is(self.obsidian) || is(self.crying) {
            Cell::Obsidian
        } else if is(self.lapis) {
            Cell::Lapis
        } else if is(self.enchanter) {
            Cell::Enchanter
        } else if is(self.pylon) {
            Cell::Pylon
        } else if FLOWERS
            .get()
            .is_some_and(|tag| found.is_in_tag(host.tags(), tag.typed()) == Some(true))
        {
            Cell::Flower
        } else {
            Cell::Other
        }
    }
}

/// The axis the unformed pattern holds in around the lapis block at `pos`.
fn axis_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<Axis> {
    let keys = Keys::of(host);
    find_axis(|offset| keys.cell(host, level, state::add(pos, offset)))
}

/// Read-only pattern check for client-side wand use on a lapis block.
#[must_use]
pub fn can_form(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    axis_at(host, level, pos).is_some()
}

/// Attempt to form a Mana Enchanter from the lapis block at `pos` (`Wand:189–216`).
#[must_use]
pub fn try_form(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    _player: PlayerRef,
) -> bool {
    let Some(axis) = axis_at(&*host, level, pos) else {
        return false;
    };
    let next = host.block_key(ID).and_then(|block| {
        let constraint = StateConstraint::new(AXIS_PROPERTY, axis.name());
        BlockState::of(&host.block_states(), block, &[constraint]).ok()
    });
    let Some(next) = next else {
        return false;
    };
    if level.set_block(host, pos, next, UPDATE_ALL) != Ok(true) {
        return false;
    }
    let fresh = Saved {
        axis,
        ..Saved::default()
    };
    if let Some(entity) = host.block_entity(level, pos) {
        let _ = entity.replace_data(host, compound(fresh.fields()));
    }
    play(host, level, FORM_SOUND, centre(pos));
    form_wisps(host, level, pos);
    true
}

/// The 50 wisps of a formed enchanter (`Wand:218–250`): random colour, drawn in towards the core.
fn form_wisps(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let Some(wisp) = WISP.get() else {
        return;
    };
    let [x, y, z] = centre(pos);
    for _ in 0..WISP_BURST {
        let [r, g, b] = std::array::from_fn(|_| math_random() as f32);
        let size = math_random() as f32 * 0.15 + 0.15;
        let spread = [(); 3].map(|()| (math_random() - 0.5) * 6.0);
        let data = WispData::new(size, r, g, b);
        let at = [x + spread[0], y + spread[1], z + spread[2]];
        let motion = spread.map(|d| f64::from((-d) as f32 * 0.07));
        level.send_particles(host, &wisp.options(data), None, at, motion, 1.0, 0);
    }
}

/// `ENCHANTER_DESTROY`'s wisps (`EffectHandler`): random colour, drifting in every direction.
fn fade_wisps(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let Some(wisp) = WISP.get() else {
        return;
    };
    let at = centre(pos);
    for _ in 0..WISP_BURST {
        let [r, g, b] = std::array::from_fn(|_| math_random() as f32);
        let size = math_random() as f32 * 0.15 + 0.15;
        let motion = [(); 3].map(|()| f64::from((math_random() - 0.5) as f32 * 0.25));
        let data = WispData::new(size, r, g, b);
        level.send_particles(host, &wisp.options(data), None, at, motion, 1.0, 0);
    }
}

/// Block event 0 (`Ench:946–1000`): 25 sparkles over the block's corner and the enchant sound.
fn enchant_effect(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    use crate::content::particles::{SPARKLE, SparkleData};
    let [x, y, z] = pos.map(f64::from);
    if let Some(sparkle) = SPARKLE.get() {
        for _ in 0..ENCHANT_SPARKLES {
            let [size, r, g, b] = std::array::from_fn(|_| math_random() as f32);
            let options = sparkle.options(SparkleData {
                size,
                r,
                g,
                b,
                m: 10,
            });
            let at = [
                x + math_random() * 0.4 - 0.2,
                y,
                z + math_random() * 0.4 - 0.2,
            ];
            level.send_particles(host, &options, None, at, [0.0; 3], 0.0, 0);
        }
    }
    play(host, level, ENCHANT_SOUND, [x, y, z]);
}

/// What an enchanter keeps between ticks and never saves.
#[derive(Default)]
struct Memory {
    idle_ticks: u32,
    /// The slot's item decoded: `pre_remove_side_effects` has no Host to decode it with.
    item: Option<(Compound, ItemStack)>,
}

type Memories = HashMap<(LevelRef, [i32; 3]), Memory>;

static MEMORY: LazyLock<Mutex<Memories>> = LazyLock::new(Mutex::default);

fn with_memory<R>(f: impl FnOnce(&mut Memories) -> R) -> R {
    f(&mut MEMORY.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Decode `item` again only when it changed.
fn remember(host: &dyn Host, level: LevelRef, pos: [i32; 3], item: Option<&Compound>) {
    with_memory(|memory| {
        let entry = memory.entry((level, pos)).or_default();
        let current = entry.item.as_ref().map(|(nbt, _)| nbt);
        if current == item {
            return;
        }
        entry.item = item.and_then(|nbt| Some((nbt.clone(), ItemStack::from_nbt(host, nbt)?)));
    });
}

fn enchanter_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<Saved> {
    if !BLOCK.is_at(host, level, pos) {
        return None;
    }
    Some(read(&host.block_entity(level, pos)?.data(host)?))
}

/// Write the enchanter after a click or a wand use; the replace marks the chunk and sends clients.
fn store(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], saved: &Saved) -> bool {
    remember(&*host, level, pos, saved.item.as_ref());
    host.block_entity(level, pos)
        .is_some_and(|entity| entity.replace_data(host, compound(saved.fields())).is_ok())
}

/// The live world as a tick reads it.
struct Live<'a> {
    host: &'a dyn Host,
    level: LevelRef,
    pos: [i32; 3],
    item: Option<ItemKey>,
}

impl<'a> Live<'a> {
    fn new(host: &'a dyn Host, level: LevelRef, pos: [i32; 3], saved: &Saved) -> Self {
        let item = saved
            .item
            .as_ref()
            .and_then(item_id)
            .and_then(|id| Identifier::parse(&id).ok())
            .and_then(|id| host.item_key(&id));
        Self {
            host,
            level,
            pos,
            item,
        }
    }

    /// `isEnchantmentValid` (`Ench:1405`): it applies to the item and is compatible with each listed one.
    fn valid(&self, id: &str, listed: &[(String, u32)]) -> bool {
        self.item
            .is_some_and(|item| self.host.enchantment_supports(id, item))
            && listed
                .iter()
                .all(|(other, _)| self.host.enchantments_compatible(id, other))
    }

    /// The enchanted books in the box `(x − 2, y, z − 2)` to `(x + 3, y + 1, z + 3)` (`Ench:240`).
    fn books(&self) -> Vec<Compound> {
        let Some(book) = Identifier::parse(ENCHANTED_BOOK)
            .ok()
            .and_then(|id| self.host.item_key(&id))
        else {
            return Vec::new();
        };
        let [x, y, z] = self.pos.map(f64::from);
        crate::recipes::core::thrown_items(
            self.host,
            self.level,
            [x - 2.0, y, z - 2.0],
            [x + 3.0, y + 1.0, z + 3.0],
        )
        .into_iter()
        .filter_map(|item| {
            item.with_stack(self.host, |stack| stack.project())
                .flatten()
        })
        .filter(|stack| stack.item() == book)
        .map(|stack| {
            stack
                .components()
                .map(|components| components.as_nbt().clone())
                .unwrap_or_default()
        })
        .collect()
    }
}

impl Surroundings for Live<'_> {
    fn formed(&mut self, axis: Axis) -> bool {
        let keys = Keys::of(self.host);
        pattern_holds(axis, true, |offset| {
            keys.cell(self.host, self.level, state::add(self.pos, offset))
        })
    }

    fn next_book(&mut self, listed: &[(String, u32)]) -> Option<(String, u32)> {
        self.books().iter().find_map(|patch| {
            let (id, level) = first_stored(patch)?;
            let new = !listed.iter().any(|(held, _)| *held == id);
            (new && self.valid(&id, listed)).then_some((id, level))
        })
    }

    fn required(&mut self, enchants: &[(String, u32)]) -> i32 {
        let infos = self.host.enchantments();
        let treasure = treasure_ids(self.host);
        mana_required(enchants, |id| {
            let info = infos.iter().find(|info| info.id == id)?;
            Some(Facts {
                weight: info.weight,
                treasure: treasure.iter().any(|held| held == id),
            })
        })
    }
}

/// `#minecraft:treasure` (`Enchantment.isTreasureOnly`).
fn treasure_ids(host: &dyn Host) -> Vec<String> {
    let (Ok(registry), Ok(tag)) = (
        Identifier::parse(ENCHANTMENT_REGISTRY),
        Identifier::parse(TREASURE_TAG),
    ) else {
        return Vec::new();
    };
    match host.tags().registry_tag(&registry, &tag) {
        TagMembers::Members(ids) => ids.iter().map(ToString::to_string).collect(),
        _ => Vec::new(),
    }
}

/// The pylon block entity's `activated` and `center` for the enchanter at `pos` (`Ench:257–266`).
fn set_pylons(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], axis: Axis, active: bool) {
    let Some(pylon) = host.block_key(PYLON_ID) else {
        return;
    };
    for offset in axis.pylons() {
        let at = state::add(pos, offset);
        if level.block(&*host, at) != Some(pylon) {
            continue;
        }
        let Some(entity) = host.block_entity(level, at) else {
            continue;
        };
        let held = entity.data(&*host).unwrap_or_default();
        let on = matches!(held.get(&key(PYLON_ACTIVATED)), Some(Tag::Byte(1)));
        let centred =
            matches!(held.get(&key(PYLON_CENTER)), Some(Tag::IntArray(c)) if c[..] == pos);
        if on == active && (!active || centred) {
            continue;
        }
        let mut data = Compound::new();
        data.insert(key(PYLON_ACTIVATED), Tag::Byte(i8::from(active)));
        if active {
            data.insert(key(PYLON_CENTER), Tag::IntArray(pos.to_vec()));
        }
        let _ = entity.merge_data(host, data);
    }
}

/// The lapis block the enchanter reverts to, with the break effect and sound (`Ench:280–287`).
fn fade(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let lapis = host
        .block_key(LAPIS)
        .and_then(|block| BlockState::of(&host.block_states(), block, &[]).ok());
    if let Some(lapis) = lapis {
        let _ = level.set_block(host, pos, lapis, UPDATE_ALL);
    }
    fade_wisps(host, level, pos);
    play(host, level, FADE_SOUND, centre(pos));
}

/// The enchanter's own spark: the one attached above it, registered with every pool spark of its network.
fn register_spark(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    if let Some(own) = spark::attached_spark(&*host, level, pos) {
        spark::register_with_pool_sparks(host, level, own);
    }
}

/// The block state's axis, which the pattern check follows.
fn state_axis(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<Axis> {
    let state = level.block_state(host, pos)?;
    state
        .property(&host.block_states(), AXIS_PROPERTY)
        .ok()
        .flatten()
        .and_then(Axis::from_name)
}

/// The block entity: the stage machine, the client data and the drop of the slot.
struct EnchanterPart;

#[mod_api::sunrise_part]
impl BlockPart for EnchanterPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for EnchanterPart {
    /// A new instance has no decoded item; decoding now lets a removal before the first tick drop it.
    fn block_entity_on_load(&self, event: &mut BlockEntityOnLoadEvent<'_>) {
        let BlockEntitySideScope::Server(scope) = &mut event.subject else {
            return;
        };
        let Some((level, pos, saved)) =
            scope.with_view(|view| (view.level(), view.position(), read(view.nbt())))
        else {
            return;
        };
        with_memory(|memory| memory.remove(&(level, pos)));
        remember(&*scope.host(), level, pos, saved.item.as_ref());
    }

    /// `commonTick` (`Ench:255–316`).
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
        if !BLOCK.is_at(&*host, level, pos) {
            return;
        }
        let mut saved = before.clone();
        if let Some(axis) = state_axis(&*host, level, pos) {
            saved.axis = axis;
        }
        remember(&*host, level, pos, saved.item.as_ref());
        let mut idle = with_memory(|memory| memory.entry((level, pos)).or_default().idle_ticks);
        let effects = saved.tick(&mut idle, &mut Live::new(&*host, level, pos, &saved));
        with_memory(|memory| memory.entry((level, pos)).or_default().idle_ticks = idle);
        let mut sync = saved.stage != before.stage
            || saved.enchants != before.enchants
            || saved.mana_required != before.mana_required
            || saved.item != before.item;
        if saved != before {
            let writes = saved.writes();
            let _ = event.subject.with_view(|mut view| {
                for (name, tag) in writes {
                    view.set_nbt(key(name), tag);
                }
            });
            let _ = handle.set_changed(event.subject.host());
        }
        let host = event.subject.host();
        if saved.item != before.item {
            remember(&*host, level, pos, saved.item.as_ref());
        }
        for effect in effects {
            match effect {
                Effect::Pylons(active) => set_pylons(host, level, pos, saved.axis, active),
                Effect::Fade => {
                    fade(host, level, pos);
                    return;
                }
                Effect::Ding => play(host, level, wand::DING, centre(pos)),
                Effect::Register => register_spark(host, level, pos),
                Effect::EnchantFx => enchant_effect(host, level, pos),
                Effect::Sync => sync = true,
            }
        }
        if sync {
            let _ = handle.sync(event.subject.host());
        }
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(compound(read(event.entity.nbt()).fields()))
    }

    /// `onRemove`'s `Containers.dropContents` (`EnchBlock:222–233`), whatever removes the block.
    fn pre_remove_side_effects(
        &self,
        level: &mut dyn LevelRandomHost,
        event: &mut PreRemoveSideEffectsEvent<'_>,
    ) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let dimension = level.dimension();
        let held = read(event.entity.nbt()).item;
        let mut drop = None;
        with_memory(|memory| {
            memory.retain(|(at_level, at), entry| {
                let here = *at == pos && dimension.is_none_or(|d| at_level.dimension() == d);
                if here
                    && drop.is_none()
                    && entry.item.as_ref().map(|(nbt, _)| nbt) == held.as_ref()
                {
                    drop = entry.item.take().map(|(_, stack)| stack);
                }
                !here
            });
        });
        if let Some(stack) = drop {
            let _ = event.effects.drop_slot(Some(stack));
        }
    }
}

/// What the held stack is to the slot.
fn held_kind(host: &dyn Host, stack: Option<&ItemStack>) -> Held {
    let Some(stack) = stack else {
        return Held::Nothing;
    };
    let id = stack.item().id(host).unwrap_or_default();
    if wand::is_wand(id) {
        Held::Wand
    } else if stack.count() == 1 && id != BOOK && stack_enchantable(host, stack) {
        Held::Enchantable
    } else {
        Held::Other
    }
}

struct Planned {
    player: PlayerRef,
    level: LevelRef,
    saved: Saved,
    action: Click,
}

fn plan(host: &dyn Host, event: &BlockClick<'_>) -> Option<Planned> {
    let player = host.player(event.player)?;
    let level = player.level(host)?;
    let saved = enchanter_at(host, level, event.pos)?;
    let action = click(&saved, held_kind(host, event.stack));
    Some(Planned {
        player,
        level,
        saved,
        action,
    })
}

/// The server's half of a click that fills or empties the slot (`EnchBlock:121–193`).
fn apply_click(host: &mut dyn ServerHost, planned: Planned, event: &BlockClick<'_>) {
    let Planned {
        player,
        level,
        mut saved,
        action,
    } = planned;
    match action {
        Click::Insert => {
            let Some(item) = event.stack.and_then(|stack| stack.to_nbt(&*host)) else {
                return;
            };
            saved.item = Some(item);
            if store(host, level, event.pos, &saved)
                && let Some(living) = player.body(&*host).and_then(|b| host.living(b.entity()))
            {
                let _ = living.set_hand_item(host, event.hand, None);
            }
        }
        Click::GiveBack => {
            let Some(stack) = saved
                .item
                .as_ref()
                .and_then(|item| ItemStack::from_nbt(&*host, item))
            else {
                return;
            };
            if player.give_stack(host, stack).is_ok() {
                saved.item = None;
                store(host, level, event.pos, &saved);
            }
        }
        Click::Pass | Click::Swallow => {}
    }
}

fn interact(host: HostSide<'_>, event: &BlockClick<'_>) -> InteractionResult {
    let planned = match &host {
        HostSide::Server(host) => plan(&**host, event),
        HostSide::Client(host) => plan(&**host, event),
    };
    let Some(planned) = planned.filter(|planned| planned.action != Click::Pass) else {
        return InteractionResult::Pass;
    };
    if let HostSide::Server(host) = host {
        apply_click(host, planned, event);
    }
    InteractionResult::Success
}

/// The block's clicks.
struct EnchanterBlockPart;

#[mod_api::sunrise_part]
impl BlockPart for EnchanterBlockPart {
    fn use_item_on(
        &self,
        host: HostSide,
        event: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        // An empty hand goes on to `use_without_item`.
        event.click.stack?;
        Some(interact(host, event.click))
    }

    fn use_without_item(
        &self,
        host: HostSide,
        event: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        Some(interact(host, event.click))
    }
}

struct EnchanterWand;

impl WandableBlock for EnchanterWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCK.is_at(host, level, pos)
    }

    /// Start gathering books (`Ench:98–120`); false when the enchanter is busy, empty or finds no book.
    fn on_used_by_wand(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        _: Option<u128>,
        _: bool,
        _: BlockHit,
    ) -> bool {
        let Some(mut saved) = enchanter_at(&*host, level, pos) else {
            return false;
        };
        let enchantable = saved
            .item
            .as_ref()
            .and_then(|item| ItemStack::from_nbt(&*host, item))
            .is_some_and(|stack| stack_enchantable(&*host, &stack));
        let book = Live::new(&*host, level, pos, &saved)
            .next_book(&[])
            .is_some();
        saved.start(enchantable, book) && store(host, level, pos, &saved)
    }
}

/// The enchanter's spark-attachable side: it takes mana until its requirement is met, then no more.
struct EnchanterSpark;

impl SparkAttachable for EnchanterSpark {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCK.is_at(host, level, pos)
    }

    fn incoming_done(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        enchanter_at(host, level, pos).is_some_and(|saved| saved.stage == Stage::DoEnchant)
    }

    fn available_space(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> i32 {
        enchanter_at(host, level, pos).map_or(0, |saved| (saved.mana_required - saved.mana).max(0))
    }
}

static SPARK: EnchanterSpark = EnchanterSpark;
static WAND: EnchanterWand = EnchanterWand;

pub struct EnchanterModule;

impl BotaniaModule for EnchanterModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn wandable(&self) -> Option<&'static dyn WandableBlock> {
        Some(&WAND)
    }

    fn spark_attachable(&self) -> Option<&'static dyn SparkAttachable> {
        Some(&SPARK)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = FLOWERS.set(r.tag_key(FLOWERS_TAG));
        BLOCK.register(r);
        let ty = r.block_entity_type(TYPE).blocks(&[ID]).build();
        let _ = r.block_entity_part(&ty, EnchanterPart);
        let block = r.block_key(ID);
        r.block_part(block, EnchanterBlockPart);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enchant(id: &str, level: u32) -> (String, u32) {
        (id.to_owned(), level)
    }

    fn sharpness() -> Vec<(String, u32)> {
        vec![enchant("minecraft:sharpness", 1)]
    }

    fn sword() -> Compound {
        compound(vec![
            ("id", Tag::String("minecraft:diamond_sword".into())),
            ("count", Tag::Int(1)),
        ])
    }

    fn holding(stage: Stage) -> Saved {
        Saved {
            item: Some(sword()),
            stage,
            ..Saved::default()
        }
    }

    /// A scripted world: the pattern, the book queue and the cost.
    struct Script {
        formed: bool,
        books: Vec<(String, u32)>,
        cost: i32,
        checks: u32,
        reads: Vec<Vec<(String, u32)>>,
    }

    impl Script {
        fn new() -> Self {
            Self {
                formed: true,
                books: Vec::new(),
                cost: 24_937,
                checks: 0,
                reads: Vec::new(),
            }
        }
    }

    impl Surroundings for Script {
        fn formed(&mut self, _: Axis) -> bool {
            self.checks += 1;
            self.formed
        }

        fn next_book(&mut self, listed: &[(String, u32)]) -> Option<(String, u32)> {
            self.reads.push(listed.to_vec());
            self.books
                .iter()
                .find(|(id, _)| !listed.iter().any(|(held, _)| held == id))
                .cloned()
        }

        fn required(&mut self, _: &[(String, u32)]) -> i32 {
            self.cost
        }
    }

    fn run(saved: &mut Saved, idle: &mut u32, world: &mut Script, ticks: u32) -> Vec<Effect> {
        let mut all = Vec::new();
        for _ in 0..ticks {
            all.extend(saved.tick(idle, world));
        }
        all
    }

    // ---- the pattern ----

    /// The ideal structure for `axis` around the core at the origin.
    fn built(axis: Axis, core: Cell) -> HashMap<[i32; 3], Cell> {
        let mut world = HashMap::new();
        for (offset, wants) in PATTERN.iter() {
            let cell = match wants {
                Wants::Obsidian => Cell::Obsidian,
                Wants::Flower => Cell::Flower,
                Wants::Pylon => Cell::Pylon,
                Wants::Core => core,
            };
            world.insert(rotate(*offset, axis), cell);
        }
        world
    }

    fn holds(world: &HashMap<[i32; 3], Cell>, axis: Axis, formed: bool) -> bool {
        pattern_holds(axis, formed, |at| {
            world.get(&at).copied().unwrap_or(Cell::Other)
        })
    }

    fn axis_in(world: &HashMap<[i32; 3], Cell>) -> Option<Axis> {
        find_axis(|at| world.get(&at).copied().unwrap_or(Cell::Other))
    }

    #[test]
    fn the_pattern_has_17_obsidian_10_flowers_6_pylons_and_one_core() {
        let count = |wanted: Wants| PATTERN.iter().filter(|(_, wants)| *wants == wanted).count();
        assert_eq!(count(Wants::Obsidian), 17);
        assert_eq!(count(Wants::Flower), 10);
        assert_eq!(count(Wants::Pylon), 6);
        assert_eq!(count(Wants::Core), 1);
        assert_eq!(PATTERN.len(), 34);
        let core = PATTERN.iter().find(|(_, wants)| *wants == Wants::Core);
        assert_eq!(core.map(|(offset, _)| *offset), Some([0, 0, 0]));
    }

    #[test]
    fn the_pattern_layers_sit_at_the_documented_heights() {
        let heights = |wanted: Wants| {
            let mut ys: Vec<i32> = PATTERN
                .iter()
                .filter(|(_, wants)| *wants == wanted)
                .map(|(offset, _)| offset[1])
                .collect();
            ys.sort_unstable();
            ys.dedup();
            ys
        };
        assert_eq!(heights(Wants::Obsidian), vec![-1]);
        assert_eq!(heights(Wants::Flower), vec![0]);
        assert_eq!(heights(Wants::Pylon), vec![1]);
        assert!(
            PATTERN
                .iter()
                .any(|(offset, wants)| *offset == [0, -1, 0] && *wants == Wants::Obsidian)
        );
    }

    #[test]
    fn pylon_offsets_are_the_patterns_pylons_for_each_axis() {
        for axis in [Axis::X, Axis::Z] {
            let mut from_pattern: Vec<[i32; 3]> = PATTERN
                .iter()
                .filter(|(_, wants)| *wants == Wants::Pylon)
                .map(|(offset, _)| rotate(*offset, axis))
                .collect();
            let mut listed = axis.pylons().to_vec();
            from_pattern.sort_unstable();
            listed.sort_unstable();
            assert_eq!(from_pattern, listed, "{axis:?}");
        }
        assert!(Axis::X.pylons().contains(&[5, 1, 0]));
        assert!(Axis::X.pylons().contains(&[-4, 1, -3]));
        assert!(Axis::Z.pylons().contains(&[0, 1, -5]));
        assert!(Axis::Z.pylons().contains(&[-3, 1, 4]));
    }

    #[test]
    fn an_unformed_pattern_is_found_with_its_axis() {
        assert_eq!(axis_in(&built(Axis::Z, Cell::Lapis)), Some(Axis::Z));
        assert_eq!(axis_in(&built(Axis::X, Cell::Lapis)), Some(Axis::X));
        assert_eq!(axis_in(&HashMap::new()), None);
    }

    #[test]
    fn the_formed_pattern_wants_the_enchanter_and_the_unformed_the_lapis() {
        let lapis = built(Axis::Z, Cell::Lapis);
        let formed = built(Axis::Z, Cell::Enchanter);
        assert!(holds(&lapis, Axis::Z, false));
        assert!(!holds(&lapis, Axis::Z, true));
        assert!(holds(&formed, Axis::Z, true));
        assert!(!holds(&formed, Axis::Z, false));
        assert_eq!(axis_in(&formed), None);
    }

    #[test]
    fn a_pattern_held_in_the_other_orientation_fails_for_the_wrong_axis() {
        let z = built(Axis::Z, Cell::Enchanter);
        assert!(!holds(&z, Axis::X, true));
        let x = built(Axis::X, Cell::Enchanter);
        assert!(!holds(&x, Axis::Z, true));
        assert!(holds(&x, Axis::X, true));
    }

    #[test]
    fn removing_or_swapping_any_required_cell_breaks_the_pattern() {
        for axis in [Axis::X, Axis::Z] {
            let world = built(axis, Cell::Lapis);
            for (offset, wants) in PATTERN.iter() {
                let at = rotate(*offset, axis);
                let mut gone = world.clone();
                gone.remove(&at);
                assert!(!holds(&gone, axis, false), "{axis:?} {at:?} removed");
                assert_eq!(axis_in(&gone), None, "{axis:?} {at:?} removed");
                let wrong = match wants {
                    Wants::Obsidian => Cell::Flower,
                    _ => Cell::Obsidian,
                };
                let mut swapped = world.clone();
                swapped.insert(at, wrong);
                assert!(!holds(&swapped, axis, false), "{axis:?} {at:?} swapped");
            }
        }
    }

    #[test]
    fn blocks_outside_the_pattern_do_not_matter() {
        let mut world = built(Axis::Z, Cell::Lapis);
        world.insert([1, 0, 0], Cell::Obsidian);
        world.insert([0, 2, 0], Cell::Pylon);
        world.insert([7, -1, 7], Cell::Flower);
        assert_eq!(axis_in(&world), Some(Axis::Z));
    }

    // ---- the mana requirement ----

    fn facts(weight: u32, treasure: bool) -> impl Fn(&str) -> Option<Facts> {
        move |_| Some(Facts { weight, treasure })
    }

    #[test]
    fn scenario_n_sharpness_one_needs_24937() {
        assert_eq!(mana_required(&sharpness(), facts(10, false)), 24_937);
    }

    #[test]
    fn the_requirement_follows_the_f32_product_of_each_enchantment() {
        // Values from an f32 evaluation of 5000 * ((15 - min(15, w)) * 1.05) * ((3 + l^2) * 0.25) * (0.9 + n * 0.05) * t.
        assert_eq!(
            mana_required(&[enchant("a:a", 3)], facts(10, false)),
            74_812
        );
        assert_eq!(mana_required(&[enchant("a:a", 1)], facts(2, true)), 81_046);
        assert_eq!(
            mana_required(&[enchant("a:a", 5)], facts(5, false)),
            349_125
        );
        assert_eq!(mana_required(&[enchant("a:a", 1)], facts(1, false)), 69_824);
    }

    #[test]
    fn the_weight_caps_at_15_so_a_common_enchant_costs_nothing() {
        assert_eq!(mana_required(&sharpness(), facts(15, false)), 0);
        assert_eq!(mana_required(&sharpness(), facts(1024, false)), 0);
        assert_eq!(mana_required(&sharpness(), facts(14, false)), 4_987);
    }

    #[test]
    fn each_enchantment_is_truncated_then_summed_with_the_list_length_in_every_term() {
        let two = [enchant("a:a", 1), enchant("b:b", 1)];
        // 5000 * 5.25 * 1 * (0.9 + 0.1) = 26 250 each.
        assert_eq!(mana_required(&two, facts(10, false)), 52_500);
        let one = mana_required(&sharpness(), facts(10, false));
        assert!(mana_required(&two, facts(10, false)) > 2 * one);
    }

    #[test]
    fn treasure_enchantments_cost_a_quarter_more() {
        let plain = mana_required(&sharpness(), facts(10, false));
        let treasure = mana_required(&sharpness(), facts(10, true));
        assert_eq!(plain, 24_937);
        assert_eq!(treasure, 31_171);
    }

    #[test]
    fn an_unknown_enchantment_adds_nothing_and_an_empty_list_is_free() {
        assert_eq!(mana_required(&sharpness(), |_| None), 0);
        assert_eq!(mana_required(&[], facts(10, false)), 0);
    }

    // ---- saved data ----

    #[test]
    fn a_fresh_enchanter_reads_as_idle_with_no_requirement_computed() {
        let fresh = read(&Compound::new());
        assert_eq!(fresh, Saved::default());
        assert_eq!(fresh.mana_required, -1);
        assert_eq!(fresh.stage, Stage::Idle);
        assert!(fresh.item.is_none());
    }

    #[test]
    fn the_saved_fields_round_trip_under_upstream_keys() {
        let saved = Saved {
            mana: 120,
            mana_required: 24_937,
            stage: Stage::GatherMana,
            stage_ticks: 33,
            stage3_end_ticks: 7,
            item: Some(sword()),
            enchants: vec![
                enchant("minecraft:sharpness", 1),
                enchant("minecraft:looting", 3),
            ],
            axis: Axis::Z,
        };
        let nbt = compound(saved.fields());
        assert_eq!(read(&nbt), saved);
        assert_eq!(nbt.get(&key("mana")), Some(&Tag::Int(120)));
        assert_eq!(nbt.get(&key("manaRequired")), Some(&Tag::Int(24_937)));
        assert_eq!(nbt.get(&key("stage")), Some(&Tag::Int(2)));
        assert_eq!(nbt.get(&key("stageTicks")), Some(&Tag::Int(33)));
        assert_eq!(nbt.get(&key("stage3EndTicks")), Some(&Tag::Int(7)));
        assert_eq!(
            nbt.get(&key("enchantsToApply")),
            Some(&Tag::String(
                "minecraft:sharpness=1,minecraft:looting=3".into()
            ))
        );
        assert!(matches!(nbt.get(&key("item")), Some(Tag::Compound(_))));
    }

    #[test]
    fn the_item_key_is_written_only_when_the_slot_is_full() {
        let empty = compound(Saved::default().fields());
        assert!(!empty.contains_key(&key("item")));
        let writes = Saved::default().writes();
        assert!(writes.contains(&("item", None)));
        let full = holding(Stage::Idle).writes();
        assert!(
            full.iter()
                .any(|(name, tag)| *name == "item" && tag.is_some())
        );
        assert!(!full.contains(&("item", None)));
    }

    #[test]
    fn an_empty_item_compound_or_a_bad_stage_reads_as_empty_and_idle() {
        let mut nbt = compound(vec![("stage", Tag::Int(9))]);
        nbt.insert(key("item"), Tag::Compound(Compound::new()));
        let saved = read(&nbt);
        assert_eq!(saved.stage, Stage::Idle);
        assert!(saved.item.is_none());
    }

    #[test]
    fn the_enchant_list_parses_leniently() {
        assert_eq!(
            parse_enchants("minecraft:sharpness=1,minecraft:looting=3"),
            vec![
                enchant("minecraft:sharpness", 1),
                enchant("minecraft:looting", 3)
            ]
        );
        assert_eq!(parse_enchants(""), Vec::new());
        assert_eq!(
            parse_enchants("a:a=x,=3,b:b,c:c=2"),
            vec![enchant("c:c", 2)]
        );
        assert_eq!(
            format_enchants(&[enchant("a:a", 4), enchant("b:b", 5)]),
            "a:a=4,b:b=5"
        );
    }

    #[test]
    fn stage_ordinals_and_successors_match_upstream() {
        let order = [
            Stage::Idle,
            Stage::GatherEnchants,
            Stage::GatherMana,
            Stage::DoEnchant,
            Stage::Reset,
        ];
        for (ordinal, stage) in order.into_iter().enumerate() {
            assert_eq!(stage.ordinal(), ordinal as i32);
            assert_eq!(Stage::from_ordinal(ordinal as i32), Some(stage));
            assert_eq!(stage.next(), order[(ordinal + 1) % 5]);
        }
        assert_eq!(Stage::from_ordinal(5), None);
        assert_eq!(Stage::from_ordinal(-1), None);
    }

    // ---- the receiver ----

    #[test]
    fn an_idle_enchanter_is_full_and_takes_no_burst() {
        let mut idle = Saved::default();
        assert!(idle.is_full());
        assert!(!idle.can_receive_from_bursts());
        assert_eq!(idle.receive(160), 0);
        assert_eq!(idle.capacity(), 0);
        assert!(!BLOCK.load(&Compound::new()).can_receive_from_bursts());
    }

    #[test]
    fn a_gathering_enchanter_takes_bursts_up_to_its_requirement() {
        let mut gathering = Saved {
            mana_required: 24_937,
            stage: Stage::GatherMana,
            ..Saved::default()
        };
        let mut bursts = 0;
        while gathering.can_receive_from_bursts() && !gathering.is_full() {
            gathering.receive(160);
            bursts += 1;
        }
        assert_eq!(bursts, 156);
        assert_eq!(gathering.mana, 24_937);
        assert_eq!(gathering.receive(160), 0);
        assert_eq!(gathering.receive(-100), -100);
        assert_eq!(gathering.mana, 24_837);
        assert_eq!(gathering.receive(-99_999), -24_837);
    }

    #[test]
    fn a_met_requirement_stops_bursts_once_the_stage_moves_on() {
        let done = Saved {
            mana: 24_937,
            mana_required: 0,
            stage: Stage::DoEnchant,
            ..Saved::default()
        };
        assert!(!done.can_receive_from_bursts());
        assert!(done.is_full());
    }

    // ---- the stage machine ----

    #[test]
    fn the_wand_starts_gathering_only_idle_with_an_enchantable_item_and_a_book() {
        let mut ready = holding(Stage::Idle);
        assert!(!ready.clone().start(false, true));
        assert!(!ready.clone().start(true, false));
        assert!(!Saved::default().start(true, true));
        assert!(!holding(Stage::GatherMana).start(true, true));
        assert!(ready.start(true, true));
        assert_eq!(ready.stage, Stage::GatherEnchants);
        assert_eq!(ready.stage_ticks, 0);
    }

    #[test]
    fn gathering_takes_one_book_every_20_ticks_with_a_ding() {
        let mut saved = holding(Stage::GatherEnchants);
        let mut world = Script::new();
        world.books = vec![enchant("a:a", 1), enchant("b:b", 2)];
        let mut idle = 0;
        let effects = run(&mut saved, &mut idle, &mut world, 19);
        assert!(saved.enchants.is_empty());
        assert!(!effects.contains(&Effect::Ding));
        let effects = run(&mut saved, &mut idle, &mut world, 1);
        assert_eq!(saved.enchants, vec![enchant("a:a", 1)]);
        assert!(effects.contains(&Effect::Ding));
        run(&mut saved, &mut idle, &mut world, 20);
        assert_eq!(saved.enchants, vec![enchant("a:a", 1), enchant("b:b", 2)]);
        assert_eq!(world.reads, vec![vec![], vec![enchant("a:a", 1)]]);
        assert_eq!(saved.stage, Stage::GatherEnchants);
    }

    #[test]
    fn running_out_of_books_moves_on_with_a_list_and_back_to_idle_without() {
        let mut saved = holding(Stage::GatherEnchants);
        let mut world = Script::new();
        world.books = vec![enchant("a:a", 1)];
        let mut idle = 0;
        run(&mut saved, &mut idle, &mut world, 40);
        assert_eq!(saved.stage, Stage::GatherMana);
        assert_eq!(saved.stage_ticks, 0);
        let mut empty = holding(Stage::GatherEnchants);
        let mut none = Script::new();
        run(&mut empty, &mut idle, &mut none, 20);
        assert_eq!(empty.stage, Stage::Idle);
        assert!(empty.enchants.is_empty());
    }

    #[test]
    fn gather_mana_computes_the_requirement_first_then_asks_the_sparks_each_tick() {
        let mut saved = Saved {
            enchants: sharpness(),
            ..holding(Stage::GatherMana)
        };
        let mut world = Script::new();
        let mut idle = 0;
        let first = saved.tick(&mut idle, &mut world);
        assert_eq!(saved.mana_required, 24_937);
        assert!(!first.contains(&Effect::Register));
        let second = saved.tick(&mut idle, &mut world);
        assert!(second.contains(&Effect::Register));
        assert!(!second.contains(&Effect::Sync));
        let all = run(&mut saved, &mut idle, &mut world, 3);
        let registers = all.iter().filter(|e| **e == Effect::Register).count();
        assert_eq!(registers, 3);
        assert!(all.contains(&Effect::Sync), "tick 5 syncs");
        assert!(all.contains(&Effect::Pylons(true)));
    }

    #[test]
    fn a_met_requirement_zeroes_it_turns_the_pylons_off_and_moves_on() {
        let mut saved = Saved {
            mana: 24_937,
            mana_required: 24_937,
            enchants: sharpness(),
            stage_ticks: 50,
            ..holding(Stage::GatherMana)
        };
        let effects = saved.tick(&mut 0, &mut Script::new());
        assert_eq!(saved.stage, Stage::DoEnchant);
        assert_eq!(saved.mana_required, 0);
        assert_eq!(saved.mana, 24_937);
        assert_eq!(saved.stage_ticks, 0);
        assert!(effects.contains(&Effect::Pylons(false)));
        assert!(effects.contains(&Effect::Sync));
    }

    #[test]
    fn scenario_n_o_enchants_after_100_ticks_keeps_the_book_and_resets_after_20() {
        let mut saved = Saved {
            mana: 24_937,
            mana_required: 0,
            enchants: sharpness(),
            ..holding(Stage::DoEnchant)
        };
        let mut world = Script::new();
        let mut idle = 0;
        let before = run(&mut saved, &mut idle, &mut world, 99);
        assert!(!before.contains(&Effect::EnchantFx));
        assert_eq!(saved.stage, Stage::DoEnchant);
        let at = run(&mut saved, &mut idle, &mut world, 1);
        assert!(at.contains(&Effect::EnchantFx));
        assert_eq!(saved.stage, Stage::Reset);
        assert_eq!(saved.stage3_end_ticks, 100);
        assert_eq!(saved.mana, 0);
        assert_eq!(saved.mana_required, -1);
        assert!(saved.enchants.is_empty());
        let item = saved.item.clone().unwrap_or_default();
        let Some(Tag::Compound(components)) = item.get(&key("components")) else {
            panic!("the item has components");
        };
        let Some(Tag::Compound(levels)) = components.get(&key(COMPONENT_ENCHANTMENTS)) else {
            panic!("the item is enchanted");
        };
        assert_eq!(levels.get(&key("minecraft:sharpness")), Some(&Tag::Int(1)));
        run(&mut saved, &mut idle, &mut world, 19);
        assert_eq!(saved.stage, Stage::Reset);
        run(&mut saved, &mut idle, &mut world, 1);
        assert_eq!(saved.stage, Stage::Idle);
        assert_eq!(saved.stage3_end_ticks, 0);
        assert_eq!(saved.stage_ticks, 0);
    }

    #[test]
    fn the_whole_run_from_the_wand_to_idle_takes_the_documented_ticks() {
        let mut saved = holding(Stage::Idle);
        let mut world = Script::new();
        world.books = sharpness();
        assert!(saved.start(true, true));
        let mut idle = 0;
        let mut stages = vec![saved.stage];
        for tick in 1..=400 {
            saved.tick(&mut idle, &mut world);
            if saved.stage == Stage::GatherMana && saved.mana < saved.mana_required {
                saved.mana = saved.mana_required;
            }
            if stages.last() != Some(&saved.stage) {
                stages.push(saved.stage);
                if saved.stage == Stage::Idle {
                    // 40 gather + 1 + 1 for the requirement and the check + 100 + 20.
                    assert_eq!(tick, 40 + 2 + 100 + 20);
                    break;
                }
            }
        }
        assert_eq!(
            stages,
            vec![
                Stage::GatherEnchants,
                Stage::GatherMana,
                Stage::DoEnchant,
                Stage::Reset,
                Stage::Idle
            ]
        );
    }

    #[test]
    fn an_item_that_already_has_the_enchantment_keeps_its_level() {
        let mut item = sword();
        let levels = compound(vec![("minecraft:sharpness", Tag::Int(4))]);
        let components = compound(vec![(COMPONENT_ENCHANTMENTS, Tag::Compound(levels))]);
        item.insert(key("components"), Tag::Compound(components));
        apply_enchantments(
            &mut item,
            &[
                enchant("minecraft:sharpness", 1),
                enchant("minecraft:looting", 2),
            ],
        );
        let patch = match item.get(&key("components")) {
            Some(Tag::Compound(patch)) => patch.clone(),
            _ => Compound::new(),
        };
        let mut levels = read_enchantments(&patch, COMPONENT_ENCHANTMENTS);
        levels.sort();
        assert_eq!(
            levels,
            vec![
                enchant("minecraft:looting", 2),
                enchant("minecraft:sharpness", 4)
            ]
        );
    }

    #[test]
    fn a_broken_pattern_fades_in_every_stage_and_idle_checks_only_every_10_ticks() {
        for stage in [
            Stage::GatherEnchants,
            Stage::GatherMana,
            Stage::DoEnchant,
            Stage::Reset,
        ] {
            let mut saved = holding(stage);
            let mut world = Script::new();
            world.formed = false;
            let effects = saved.tick(&mut 0, &mut world);
            assert!(effects.contains(&Effect::Fade), "{stage:?}");
        }
        let mut idle_saved = holding(Stage::Idle);
        let mut world = Script::new();
        world.formed = false;
        let mut idle = 0;
        for tick in 1..=10 {
            let effects = idle_saved.tick(&mut idle, &mut world);
            assert_eq!(effects.contains(&Effect::Fade), tick == 10, "tick {tick}");
        }
        assert_eq!(world.checks, 1);
    }

    #[test]
    fn a_formed_idle_enchanter_does_nothing_but_set_the_pylons_off() {
        let mut saved = holding(Stage::Idle);
        let mut world = Script::new();
        let mut idle = 0;
        let effects = run(&mut saved, &mut idle, &mut world, 25);
        assert!(
            effects
                .iter()
                .all(|effect| *effect == Effect::Pylons(false))
        );
        assert_eq!(saved, holding(Stage::Idle));
        assert_eq!(world.checks, 2);
    }

    #[test]
    fn the_pylons_follow_the_stage_the_tick_started_in() {
        for stage in [
            Stage::Idle,
            Stage::GatherEnchants,
            Stage::GatherMana,
            Stage::DoEnchant,
            Stage::Reset,
        ] {
            let mut saved = holding(stage);
            let effects = saved.tick(&mut 0, &mut Script::new());
            assert_eq!(
                effects.first(),
                Some(&Effect::Pylons(stage == Stage::GatherMana))
            );
        }
    }

    // ---- clicks ----

    #[test]
    fn a_wand_click_is_the_wands_not_the_slots() {
        assert_eq!(click(&Saved::default(), Held::Wand), Click::Pass);
        assert_eq!(click(&holding(Stage::Idle), Held::Wand), Click::Pass);
    }

    #[test]
    fn an_empty_slot_takes_only_an_enchantable_single_item() {
        let empty = Saved::default();
        assert_eq!(click(&empty, Held::Enchantable), Click::Insert);
        assert_eq!(click(&empty, Held::Other), Click::Pass);
        assert_eq!(click(&empty, Held::Nothing), Click::Pass);
    }

    #[test]
    fn a_full_idle_slot_gives_the_item_back_to_any_hand() {
        for held in [Held::Nothing, Held::Other, Held::Enchantable] {
            assert_eq!(click(&holding(Stage::Idle), held), Click::GiveBack);
        }
    }

    #[test]
    fn a_busy_enchanter_swallows_clicks_and_keeps_its_item() {
        for stage in [
            Stage::GatherEnchants,
            Stage::GatherMana,
            Stage::DoEnchant,
            Stage::Reset,
        ] {
            assert_eq!(click(&holding(stage), Held::Nothing), Click::Swallow);
        }
    }

    #[test]
    fn enchantable_needs_the_component_and_no_enchantments() {
        let none = Compound::new();
        assert!(is_enchantable(true, &none));
        assert!(!is_enchantable(false, &none));
        let removed = compound(vec![(
            "!minecraft:enchantable",
            Tag::Compound(Compound::new()),
        )]);
        assert!(!is_enchantable(true, &removed));
        let set = compound(vec![(
            "minecraft:enchantable",
            Tag::Compound(Compound::new()),
        )]);
        assert!(is_enchantable(false, &set));
        let enchanted = compound(vec![(
            "minecraft:enchantments",
            Tag::Compound(compound(vec![("minecraft:mending", Tag::Int(1))])),
        )]);
        assert!(!is_enchantable(true, &enchanted));
        let none_left = compound(vec![(
            "minecraft:enchantments",
            Tag::Compound(Compound::new()),
        )]);
        assert!(is_enchantable(true, &none_left));
    }

    // ---- books ----

    #[test]
    fn a_book_gives_its_first_stored_enchantment_in_component_order() {
        let stored = compound(vec![
            ("minecraft:sharpness", Tag::Int(5)),
            ("minecraft:unbreaking", Tag::Int(3)),
        ]);
        let patch = compound(vec![(COMPONENT_STORED, Tag::Compound(stored))]);
        // `Compound` iterates in Java `HashMap` order: "minecraft:sharpness" hashes to bucket 1, "minecraft:unbreaking" to bucket 7.
        assert_eq!(
            first_stored(&patch),
            Some(enchant("minecraft:sharpness", 5))
        );
        assert_eq!(first_stored(&Compound::new()), None);
        let zero = compound(vec![(
            COMPONENT_STORED,
            Tag::Compound(compound(vec![("minecraft:sharpness", Tag::Int(0))])),
        )]);
        assert_eq!(first_stored(&zero), None);
    }

    // ---- the readout ----

    #[test]
    fn the_readout_has_the_harness_format() {
        let saved = Saved {
            mana: 120,
            mana_required: 24_937,
            stage: Stage::GatherMana,
            stage_ticks: 33,
            item: Some(sword()),
            enchants: vec![
                enchant("minecraft:sharpness", 1),
                enchant("minecraft:looting", 3),
            ],
            axis: Axis::Z,
            ..Saved::default()
        };
        assert_eq!(
            saved.readout([1, 64, -3], 90),
            "Mana Enchanter at [1, 64, -3]: stage 2, stageTicks 33, mana 120/24937, item minecraft:diamond_sword, enchants [minecraft:sharpness=1, minecraft:looting=3], axis z, t=90"
        );
        assert_eq!(
            BLOCK.load(&Compound::new()).readout([0, 64, 0], 7),
            "Mana Enchanter at [0, 64, 0]: stage 0, stageTicks 0, mana 0/-1, item none, enchants [], axis x, t=7"
        );
    }

    #[test]
    fn the_sounds_and_keys_use_the_jar_names() {
        assert_eq!(FORM_SOUND, "botania:enchanter_form");
        assert_eq!(FADE_SOUND, "botania:enchanter_fade");
        assert_eq!(ENCHANT_SOUND, "botania:enchanter_enchant");
        assert_eq!(ID, "botania:enchanter");
        assert_eq!(Axis::from_name("z"), Some(Axis::Z));
        assert_eq!(Axis::from_name("y"), None);
    }
}
