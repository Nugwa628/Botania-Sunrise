//! The Runic Altar (`RunicAltarBlockEntity`): 16 slots, mana from bursts, livingrock and wand crafting (s5.md §4; lane s5-altar).
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use mod_api::{
    AnalogOutputEvent, BlockClick, BlockEntityOnLoadEvent, BlockEntityPart, BlockEntitySideScope,
    BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockHit, BlockPart, Compound,
    GameEventContext, Hand, HasAnalogOutputEvent, Host, HostSide, InteractionResult, ItemEntityRef,
    ItemStack, LevelHost, LevelRandomHost, LevelRef, LivingRef, PlayerRef,
    PreRemoveSideEffectsEvent, Registrar, RegistrationContext, ServerHost, SoundSource, StatType,
    Tag, UseItemOnEvent, UseWithoutItemEvent,
};

use crate::content::apothecary::{Slots, take_one};
use crate::content::lexicon;
use crate::content::particles::{SPARKLE, SparkleData, WISP, WispData, math_random};
use crate::content::wand::{self, WandableBlock};
use crate::mana::{ManaBlock, ManaReceiver};
use crate::module::BotaniaModule;
use crate::recipes::core::{self, INVENTORY_KEY, Machine, RunicRecipe, flags, spawn_output};
use crate::state::{self, KEY_MANA, compound, key, read_int, whole_number};

/// `BotaniaBlocks.runeAltar`, the block and its item.
pub const ID: &str = "botania:runic_altar";
const TYPE: &str = "runic_altar";
const NAME: &str = "Runic Altar";
/// The reagent: dropped on the altar, never stored (`Altar:86–95`, `:274–283`).
pub const LIVINGROCK: &str = "botania:livingrock";

/// The items upstream's `instanceof RuneItem` takes: used as catalysts and given back (`Altar:300–306`).
pub const RUNES: [&str; 16] = [
    "botania:rune_water",
    "botania:rune_fire",
    "botania:rune_earth",
    "botania:rune_air",
    "botania:rune_spring",
    "botania:rune_summer",
    "botania:rune_autumn",
    "botania:rune_winter",
    "botania:rune_mana",
    "botania:rune_lust",
    "botania:rune_gluttony",
    "botania:rune_greed",
    "botania:rune_sloth",
    "botania:rune_wrath",
    "botania:rune_envy",
    "botania:rune_pride",
];

/// Upstream's saved key beside `mana` (`Altar:334–343`).
pub const KEY_MANA_TO_GET: &str = "manaToGet";
/// The port keeps `cooldown` and `recipeKeepTicks` as the game time they run out, which `/botania info` and clients read.
pub const KEY_COOLDOWN_UNTIL: &str = "cooldownUntil";
pub const KEY_KEEP_UNTIL: &str = "recipeKeepUntil";

const COOLDOWN_TICKS: i64 = 60;
const KEEP_TICKS: i64 = 400;
const CRAFT_SPARKLES: usize = 25;
const START_SOUND: &str = "botania:rune_altar_start";
const CRAFT_SOUND: &str = "botania:rune_altar_craft";
const BLOCK_CHANGE: &str = "minecraft:block_change";
const BLOCK_ACTIVATE: &str = "minecraft:block_activate";
/// The pickup delay of a livingrock dropped by hand (`Altar:90`).
const LIVINGROCK_DELAY: i32 = 40;

pub static BLOCK: ManaBlock = ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt)));

/// The altar's saved data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedAltar {
    pub slots: Slots,
    pub mana: i32,
    /// The matched recipe's cost; 0 while no recipe matches.
    pub mana_to_get: i32,
    pub cooldown_until: i64,
    pub keep_until: i64,
}

fn read_long(nbt: &Compound, name: &str) -> i64 {
    nbt.get(&key(name)).and_then(whole_number).unwrap_or(0)
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedAltar {
    SavedAltar {
        slots: Slots::read(nbt),
        mana: read_int(nbt, KEY_MANA),
        mana_to_get: read_int(nbt, KEY_MANA_TO_GET).max(0),
        cooldown_until: read_long(nbt, KEY_COOLDOWN_UNTIL),
        keep_until: read_long(nbt, KEY_KEEP_UNTIL),
    }
}

impl SavedAltar {
    /// Every saved field, which is also what clients get for the HUD and the click prediction.
    #[must_use]
    pub fn fields(&self) -> Vec<(&'static str, Tag)> {
        vec![
            (INVENTORY_KEY, self.slots.tag()),
            (KEY_MANA, Tag::Int(self.mana)),
            (KEY_MANA_TO_GET, Tag::Int(self.mana_to_get)),
            (KEY_COOLDOWN_UNTIL, Tag::Long(self.cooldown_until)),
            (KEY_KEEP_UNTIL, Tag::Long(self.keep_until)),
        ]
    }

    /// The comparator's `signal` (`Altar:179–189`): 0 idle, 1 charging, 2 full.
    #[must_use]
    pub fn signal(&self) -> i32 {
        match self.mana_to_get {
            0 => 0,
            target if self.mana < target => 1,
            _ => 2,
        }
    }

    /// The ticks of `cooldown` left at game time `now`.
    #[must_use]
    pub fn cooldown(&self, now: i64) -> i64 {
        (self.cooldown_until - now).clamp(0, COOLDOWN_TICKS)
    }

    /// `recipeKeepTicks > 0` at game time `now`.
    #[must_use]
    pub fn keeps(&self, now: i64) -> bool {
        now < self.keep_until
    }

    /// A matched, fully charged recipe (`Altar:273`).
    #[must_use]
    pub fn ready(&self) -> bool {
        self.mana_to_get > 0 && self.mana >= self.mana_to_get
    }

    /// The altar a craft of cost `mana` leaves behind (`Altar:285`, `:296–309`).
    #[must_use]
    pub fn crafted(&self, mana: i32, now: i64) -> Self {
        Self {
            slots: Slots::default(),
            mana: (self.mana - mana).min(self.mana_to_get),
            mana_to_get: self.mana_to_get,
            cooldown_until: now + COOLDOWN_TICKS,
            keep_until: now + KEEP_TICKS,
        }
    }
}

impl ManaReceiver for SavedAltar {
    fn current_mana(&self) -> i32 {
        self.mana
    }

    fn capacity(&self) -> i32 {
        self.mana_to_get
    }

    /// `receiveMana` (`Altar:378`): clamped to `manaToGet`, so an idle altar is full.
    fn receive(&mut self, mana: i32) -> i32 {
        let before = self.mana;
        self.mana = before.saturating_add(mana).min(self.mana_to_get);
        self.mana - before
    }

    fn can_receive_from_bursts(&self) -> bool {
        !self.is_full()
    }

    /// s5.md §9.1 item 5.
    fn readout(&self, pos: [i32; 3], time: i64) -> String {
        format!(
            "{NAME} at {pos:?}: {}/{} mana, items [{}], signal {}, cooldown {}, t={time}",
            self.mana,
            self.mana_to_get,
            self.slots.ids().join(", "),
            self.signal(),
            self.cooldown(time)
        )
    }
}

/// A held or thrown item as `addItem` sorts it (`Altar:82–99`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    Nothing,
    /// A wand or the Lexica, which the altar leaves to their own use.
    Refused,
    Livingrock,
    Other,
}

#[must_use]
pub fn held_kind(id: &str) -> Held {
    if wand::is_wand(id) || id == lexicon::ID {
        Held::Refused
    } else if id == LIVINGROCK {
        Held::Livingrock
    } else {
        Held::Other
    }
}

/// What a click or a thrown item does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    /// Put the last recipe back from the player's inventory.
    Refill,
    /// Give the last item back.
    Withdraw,
    DropLivingrock,
    /// One item into the first empty slot; a full altar swallows the click.
    Insert,
    Pass,
}

/// `addItem` (`Altar:82–123`).
#[must_use]
pub fn add(altar: &SavedAltar, held: Held, now: i64) -> Click {
    match held {
        Held::Nothing | Held::Refused => Click::Pass,
        _ if altar.cooldown(now) > 0 => Click::Pass,
        Held::Livingrock => Click::DropLivingrock,
        Held::Other if altar.mana_to_get != 0 => Click::Pass,
        Held::Other => Click::Insert,
    }
}

/// `RunicAltarBlock.use` (`AltarBlock:59–79`) for the hand holding `held`.
#[must_use]
pub fn click(altar: &SavedAltar, main_hand_empty: bool, held: Held, now: i64) -> Click {
    if main_hand_empty && altar.slots.is_empty() {
        Click::Refill
    } else if main_hand_empty && altar.mana_to_get == 0 {
        Click::Withdraw
    } else {
        add(altar, held, now)
    }
}

/// `serverTick`'s thrown-item filter (`Altar:166–176`): only what `addItem` would store.
#[must_use]
pub fn takes_thrown(altar: &SavedAltar, held: Held, spawned_by_altar: bool, now: i64) -> bool {
    !spawned_by_altar && add(altar, held, now) == Click::Insert
}

/// The slots a craft spits back out: the runes, unless a creative player crafted (`Altar:300–309`).
#[must_use]
pub fn returned_slots(slots: &Slots, creative: bool) -> Vec<usize> {
    if creative {
        return Vec::new();
    }
    slots
        .0
        .iter()
        .enumerate()
        .filter(|(_, item)| {
            item.as_ref()
                .and_then(|item| match item.get(&key("id")) {
                    Some(Tag::String(id)) => Some(id.to_string_lossy()),
                    _ => None,
                })
                .is_some_and(|id| RUNES.contains(&id.as_str()))
        })
        .map(|(slot, _)| slot)
        .collect()
}

/// What an altar keeps between ticks and never saves.
#[derive(Default)]
struct Memory {
    /// The decoded `slots`: `pre_remove_side_effects` has no Host to decode them with.
    slots: Slots,
    stacks: Vec<ItemStack>,
    /// `lastRecipe`, forgotten on reload as upstream's.
    last_recipe: Vec<ItemStack>,
}

type Memories = HashMap<(LevelRef, [i32; 3]), Memory>;

static MEMORY: LazyLock<Mutex<Memories>> = LazyLock::new(Mutex::default);

fn with_memory<R>(f: impl FnOnce(&mut Memories) -> R) -> R {
    f(&mut MEMORY.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The filled slots as stacks, in slot order, decoded again only when the slots changed.
fn stacks(host: &dyn Host, level: LevelRef, pos: [i32; 3], slots: &Slots) -> Vec<ItemStack> {
    with_memory(|memory| {
        let entry = memory.entry((level, pos)).or_default();
        if entry.slots != *slots {
            entry.stacks = slots
                .0
                .iter()
                .flatten()
                .filter_map(|item| ItemStack::from_nbt(host, item))
                .collect();
            entry.slots = slots.clone();
        }
        entry.stacks.clone()
    })
}

fn last_recipe(level: LevelRef, pos: [i32; 3]) -> Vec<ItemStack> {
    with_memory(|memory| {
        memory
            .get(&(level, pos))
            .map(|entry| entry.last_recipe.clone())
            .unwrap_or_default()
    })
}

fn set_last_recipe(level: LevelRef, pos: [i32; 3], inputs: Vec<ItemStack>) {
    with_memory(|memory| memory.entry((level, pos)).or_default().last_recipe = inputs);
}

/// The first loaded recipe the stacks match, as upstream takes the recipe manager's first (`Altar:216`).
fn matching<'a>(
    host: &dyn Host,
    recipes: &'a [RunicRecipe],
    inputs: &[ItemStack],
) -> Option<&'a RunicRecipe> {
    recipes.iter().find(|recipe| recipe.matches(host, inputs))
}

fn item_id(host: &dyn Host, stack: &ItemStack) -> String {
    stack.item().id(host).unwrap_or_default().to_owned()
}

fn one_of(stack: &ItemStack) -> Option<ItemStack> {
    let mut one = stack.clone();
    one.set_count(1).ok()?;
    Some(one)
}

fn centre(pos: [i32; 3]) -> [f64; 3] {
    pos.map(|c| f64::from(c) + 0.5)
}

fn game_event(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], event: &str) {
    level.game_event(host, event, centre(pos), GameEventContext::default());
}

fn play(host: &mut dyn ServerHost, level: LevelRef, sound: &str, at: [f64; 3]) {
    level.play_sound(host, sound, at, SoundSource::Blocks, 1.0, 1.0, None);
}

/// The item entities in the altar's own cell (`Altar:167`, `:274`).
fn items_on(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Vec<ItemEntityRef> {
    let min = pos.map(f64::from);
    core::thrown_items(host, level, min, min.map(|c| c + 1.0))
}

fn stack_on(host: &dyn Host, item: ItemEntityRef) -> Option<ItemStack> {
    item.with_stack(host, |stack| stack.project()).flatten()
}

/// Write the altar after a click or a craft; the merge marks the chunk, tells comparators and sends clients.
fn save(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], altar: &SavedAltar) {
    stacks(&*host, level, pos, &altar.slots);
    state::merge_data(host, level, pos, compound(altar.fields()));
}

fn altar_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<SavedAltar> {
    if !BLOCK.is_at(host, level, pos) {
        return None;
    }
    let nbt = host.block_entity(level, pos)?.data(host)?;
    Some(read(&nbt))
}

/// Thrown items go in, one a tick each (`Altar:166–176`).
fn take_thrown(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    altar: &mut SavedAltar,
    now: i64,
) {
    for item in items_on(&*host, level, pos) {
        let Some(stack) = stack_on(&*host, item) else {
            continue;
        };
        let kind = held_kind(&item_id(&*host, &stack));
        let spawned = flags(host, item).runic_altar_spawned;
        if !takes_thrown(altar, kind, spawned, now) {
            continue;
        }
        let Some(slot) = altar.slots.first_empty() else {
            break;
        };
        let Some(saved) = one_of(&stack).and_then(|one| one.to_nbt(&*host)) else {
            continue;
        };
        if item.set_stack(host, stack.shrink(1)).is_ok() {
            altar.slots.0[slot] = Some(saved);
            game_event(host, level, pos, BLOCK_CHANGE);
        }
    }
}

/// The smoke of a finished craft, one wisp a tick of the cooldown (`Altar:203–206`).
fn cooldown_wisp(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let Some(wisp) = WISP.get() else {
        return;
    };
    let [x, y, z] = pos.map(f64::from);
    let data = WispData::new(0.2, 0.2, 0.2, 0.2);
    let at = [x + math_random(), y + 0.8, z + math_random()];
    level.send_particles(
        host,
        &wisp.options(data),
        None,
        at,
        [0.0, 0.025, 0.0],
        1.0,
        0,
    );
}

/// Block event 2 (`Altar:136–144`): 25 sparkles and the craft sound.
fn craft_effect(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let [x, y, z] = pos.map(f64::from);
    if let Some(sparkle) = SPARKLE.get() {
        for _ in 0..CRAFT_SPARKLES {
            let [r, g, b, size] = std::array::from_fn(|_| math_random() as f32);
            let options = sparkle.options(SparkleData {
                size,
                r,
                g,
                b,
                m: 10,
            });
            let [dx, dz] = [math_random() * 0.4 - 0.2, math_random() * 0.4 - 0.2];
            let at = [x + 0.5 + dx, y + 1.0, z + 0.5 + dz];
            level.send_particles(host, &options, None, at, [0.0; 3], 0.0, 0);
        }
    }
    play(host, level, CRAFT_SOUND, [x, y, z]);
}

/// The recipe award and the crafted statistic (`Altar:289–292`).
fn credit(host: &mut dyn ServerHost, player: PlayerRef, recipe: &RunicRecipe) {
    let _ = player.award_recipes(host, &[recipe.id.as_str()]);
    if let Some(id) = recipe.output.item().id(&*host).map(str::to_owned) {
        let count = i32::try_from(recipe.output.count()).unwrap_or(i32::MAX);
        player.award_stat(host, StatType::Crafted, &id, count);
    }
}

/// `onUsedByWand` (`Altar:258–317`): a charged recipe and a livingrock on the altar craft.
fn craft(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], player: Option<PlayerRef>) {
    let Some(altar) = altar_at(&*host, level, pos).filter(SavedAltar::ready) else {
        return;
    };
    let inputs = stacks(&*host, level, pos, &altar.slots);
    let recipes = core::runic();
    let Some(recipe) = matching(&*host, &recipes, &inputs) else {
        return;
    };
    let rock = items_on(&*host, level, pos).into_iter().find_map(|item| {
        let stack = stack_on(&*host, item)?;
        (item_id(&*host, &stack) == LIVINGROCK).then_some((item, stack))
    });
    let Some((rock, rock_stack)) = rock else {
        return;
    };
    let output = recipe.assemble(&*host, &inputs);
    if spawn_output(host, level, pos, output, Machine::RunicAltar).is_none() {
        return;
    }
    let creative = player.is_some_and(|player| player.is_creative(&*host) == Some(true));
    for slot in returned_slots(&altar.slots, creative) {
        let rune = altar.slots.0[slot]
            .as_ref()
            .and_then(|item| ItemStack::from_nbt(&*host, item));
        if let Some(rune) = rune {
            spawn_output(host, level, pos, rune, Machine::RunicAltar);
        }
    }
    let now = level.game_time(&*host).unwrap_or(0);
    set_last_recipe(level, pos, inputs);
    save(host, level, pos, &altar.crafted(recipe.mana, now));
    let _ = rock.set_stack(host, rock_stack.shrink(1));
    if let Some(player) = player {
        credit(host, player, recipe);
    }
    game_event(host, level, pos, BLOCK_ACTIVATE);
    craft_effect(host, level, pos);
}

/// `trySetLastRecipe` (`Altar:243–253`): each remembered input from the inventory, copies in creative.
fn refill(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    player: PlayerRef,
    mut altar: SavedAltar,
) -> bool {
    if !altar.keeps(level.game_time(&*host).unwrap_or(0)) {
        return false;
    }
    let creative = player.is_creative(&*host) == Some(true);
    let mut placed = false;
    for input in last_recipe(level, pos) {
        let Some(slot) = altar.slots.first_empty() else {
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
        altar.slots.0[slot] = Some(saved);
        placed = true;
    }
    if placed {
        save(host, level, pos, &altar);
        game_event(host, level, pos, BLOCK_CHANGE);
    }
    placed
}

/// `InventoryHelper.withdrawFromInventory`: the last filled slot back to the player.
fn withdraw(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    player: PlayerRef,
    mut altar: SavedAltar,
) {
    let Some(slot) = altar.slots.last_filled() else {
        return;
    };
    let Some(stack) = altar.slots.0[slot]
        .as_ref()
        .and_then(|item| ItemStack::from_nbt(&*host, item))
    else {
        return;
    };
    if player.give_stack(host, stack).is_err() {
        return;
    }
    altar.slots.0[slot] = None;
    save(host, level, pos, &altar);
    game_event(host, level, pos, BLOCK_CHANGE);
}

/// What one click would do, from reads both sides can make.
struct Planned {
    player: PlayerRef,
    level: LevelRef,
    altar: SavedAltar,
    action: Click,
}

fn plan(host: &dyn Host, event: &BlockClick<'_>) -> Option<Planned> {
    let player = host.player(event.player)?;
    let level = player.level(host)?;
    let altar = altar_at(host, level, event.pos)?;
    let entity = player.body(host)?.entity();
    let main_hand_empty = LivingRef::new(entity)
        .with_hand_item(host, Hand::Main, |_| ())
        .is_none();
    let held = event
        .stack
        .map_or(Held::Nothing, |stack| held_kind(&item_id(host, stack)));
    let now = level.game_time(host).unwrap_or(0);
    let action = click(&altar, main_hand_empty, held, now);
    Some(Planned {
        player,
        level,
        altar,
        action,
    })
}

/// The server's half of a hand click that stores or drops the held item (`Altar:86–116`).
fn use_held(host: &mut dyn ServerHost, planned: Planned, event: &BlockClick<'_>) {
    let Planned {
        player,
        level,
        mut altar,
        action,
    } = planned;
    let pos = event.pos;
    let Some(held) = event.stack else {
        return;
    };
    let Some(one) = one_of(held) else {
        return;
    };
    if action == Click::DropLivingrock {
        let [x, y, z] = pos.map(f64::from);
        let spawned = level.spawn_item_with_motion(
            host,
            x + 0.5,
            y + 1.0,
            z + 0.5,
            one,
            [0.0; 3],
            LIVINGROCK_DELAY,
        );
        if !matches!(spawned, Ok(Some(_))) {
            return;
        }
    } else {
        let (Some(slot), Some(saved)) = (altar.slots.first_empty(), one.to_nbt(&*host)) else {
            return;
        };
        altar.slots.0[slot] = Some(saved);
        save(host, level, pos, &altar);
        game_event(host, level, pos, BLOCK_CHANGE);
    }
    if player.is_creative(&*host) != Some(true)
        && let Some(living) = player.body(&*host).and_then(|b| host.living(b.entity()))
    {
        let _ = living.set_hand_item(host, event.hand, held.clone().shrink(1));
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
    // The client claims the click too, so a held block is not also placed.
    let HostSide::Server(host) = host else {
        return InteractionResult::Success;
    };
    match planned.action {
        Click::Refill => {
            let Planned {
                player,
                level,
                altar,
                ..
            } = planned;
            if !refill(host, level, event.pos, player, altar) {
                return InteractionResult::Pass;
            }
        }
        Click::Withdraw => withdraw(
            host,
            planned.level,
            event.pos,
            planned.player,
            planned.altar,
        ),
        Click::DropLivingrock | Click::Insert => use_held(host, planned, event),
        Click::Pass => {}
    }
    InteractionResult::Success
}

/// The block entity: thrown items, the recipe match, the client data and the drops.
struct AltarPart;

#[mod_api::sunrise_part]
impl BlockPart for AltarPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for AltarPart {
    /// A new instance has no `lastRecipe`; decoding now lets a removal before the first tick drop the slots.
    fn block_entity_on_load(&self, event: &mut BlockEntityOnLoadEvent<'_>) {
        let BlockEntitySideScope::Server(scope) = &mut event.subject else {
            return;
        };
        let Some((level, pos, slots)) =
            scope.with_view(|view| (view.level(), view.position(), Slots::read(view.nbt())))
        else {
            return;
        };
        with_memory(|memory| memory.remove(&(level, pos)));
        stacks(&*scope.host(), level, pos, &slots);
    }

    /// `serverTick` (`Altar:166–193`).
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
        let now = level.game_time(&*host).unwrap_or(0);
        let mut altar = before.clone();
        if altar.mana_to_get == 0 {
            take_thrown(host, level, pos, &mut altar, now);
        }
        let inputs = stacks(&*host, level, pos, &altar.slots);
        let recipes = core::runic();
        let target = matching(&*host, &recipes, &inputs).map_or(0, |recipe| recipe.mana);
        // Any change plays the sound, the fall back to 0 after a craft included (`Altar:221–223`).
        if target != altar.mana_to_get {
            altar.mana_to_get = target;
            play(host, level, START_SOUND, centre(pos));
        }
        if altar.cooldown(now) > 0 {
            cooldown_wisp(host, level, pos);
        }
        if altar.keep_until != 0 && (!altar.keeps(now) || last_recipe(level, pos).is_empty()) {
            altar.keep_until = 0;
            set_last_recipe(level, pos, Vec::new());
        }
        if altar == before {
            return;
        }
        if event
            .subject
            .with_view(|mut view| {
                for (name, tag) in altar.fields() {
                    view.set_nbt(key(name), Some(tag));
                }
            })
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
        Some(compound(read(event.entity.nbt()).fields()))
    }

    /// `onRemove`'s `Containers.dropContents` (`AltarBlock:84–86`), whatever removes the block.
    fn pre_remove_side_effects(
        &self,
        level: &mut dyn LevelRandomHost,
        event: &mut PreRemoveSideEffectsEvent<'_>,
    ) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let dimension = level.dimension();
        let slots = Slots::read(event.entity.nbt());
        let mut drops = Vec::new();
        with_memory(|memory| {
            memory.retain(|(at_level, at), entry| {
                let here = *at == pos && dimension.is_none_or(|d| at_level.dimension() == d);
                if here && entry.slots == slots {
                    drops.append(&mut entry.stacks);
                }
                !here
            });
        });
        for stack in drops {
            let _ = event.effects.drop_slot(Some(stack));
        }
    }
}

/// The block's clicks and comparator output.
struct AltarBlockPart;

#[mod_api::sunrise_part]
impl BlockPart for AltarBlockPart {
    fn has_analog_output(&self, _: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {
        event.output = true;
    }

    fn analog_output(&self, level: &mut dyn LevelRandomHost, event: &mut AnalogOutputEvent) {
        let pos = event.pos;
        event.output = level
            .block_entity([pos.x, pos.y, pos.z])
            .and_then(|entity| level.block_entity_data(entity))
            .map_or(0, |nbt| read(&nbt).signal());
    }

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

struct AltarWand;

impl WandableBlock for AltarWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCK.is_at(host, level, pos)
    }

    /// Any mode, sneaking or not; always true (`Altar:317`).
    fn on_used_by_wand(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        player: Option<u128>,
        _: bool,
        _: BlockHit,
    ) -> bool {
        let player = player.and_then(|uuid| host.player(uuid));
        craft(host, level, pos, player);
        true
    }
}

pub struct RunicAltarModule;

impl BotaniaModule for RunicAltarModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn wandable(&self) -> Option<&'static dyn WandableBlock> {
        Some(&AltarWand)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let ty = r.block_entity_type(TYPE).blocks(&[ID]).build();
        let _ = r.block_entity_part(&ty, AltarPart);
        let block = r.block_key(ID);
        r.block_part(block, AltarBlockPart);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn altar(ids: &[&str], mana: i32, mana_to_get: i32) -> SavedAltar {
        SavedAltar {
            slots: slots(ids),
            mana,
            mana_to_get,
            ..SavedAltar::default()
        }
    }

    #[test]
    fn the_saved_fields_round_trip_under_upstream_keys() {
        let saved = SavedAltar {
            cooldown_until: 90,
            keep_until: 430,
            ..altar(&["minecraft:feather"], 40, 5200)
        };
        let nbt = compound(saved.fields());
        assert_eq!(read(&nbt), saved);
        assert_eq!(nbt.get(&key("mana")), Some(&Tag::Int(40)));
        assert_eq!(nbt.get(&key("manaToGet")), Some(&Tag::Int(5200)));
        assert!(matches!(nbt.get(&key("Items")), Some(Tag::List(items)) if items.len() == 1));
        assert_eq!(read(&Compound::new()), SavedAltar::default());
    }

    #[test]
    fn an_idle_altar_is_full_and_takes_no_burst() {
        let mut idle = altar(&[], 0, 0);
        assert!(idle.is_full());
        assert!(!idle.can_receive_from_bursts());
        assert_eq!(idle.receive(160), 0);
        assert_eq!(idle.mana, 0);
        let stored = BLOCK.load(&Compound::new());
        assert!(!stored.can_receive_from_bursts());
    }

    #[test]
    fn scenario_r_bursts_charge_up_to_the_recipe_cost() {
        let mut charging = altar(&["minecraft:feather"], 0, 5200);
        let mut bursts = 0;
        while charging.can_receive_from_bursts() {
            charging.receive(160);
            bursts += 1;
        }
        assert_eq!(bursts, 33);
        assert_eq!(charging.mana, 5200);
        assert!(charging.ready());
        assert_eq!(charging.receive(160), 0);
    }

    #[test]
    fn the_comparator_reads_idle_charging_and_full() {
        assert_eq!(altar(&[], 0, 0).signal(), 0);
        assert_eq!(altar(&["a:a"], 0, 5200).signal(), 1);
        assert_eq!(altar(&["a:a"], 5199, 5200).signal(), 1);
        assert_eq!(altar(&["a:a"], 5200, 5200).signal(), 2);
        assert!(!altar(&["a:a"], 5199, 5200).ready());
        assert!(!altar(&[], 0, 0).ready());
    }

    #[test]
    fn a_craft_pays_clears_and_starts_the_cooldown_and_keep_time() {
        let full = altar(&["botania:rune_fire", "minecraft:spider_eye"], 8000, 8000);
        let after = full.crafted(8000, 100);
        assert_eq!(after.mana, 0);
        assert!(after.slots.is_empty());
        assert_eq!(after.cooldown(100), 60);
        assert_eq!(after.cooldown(159), 1);
        assert_eq!(after.cooldown(160), 0);
        assert!(after.keeps(499));
        assert!(!after.keeps(500));
    }

    #[test]
    fn scenario_s_runes_come_back_except_in_creative() {
        let used = slots(&[
            "botania:rune_fire",
            "minecraft:oak_leaves",
            "botania:rune_air",
            "botania:mana_pearl",
        ]);
        assert_eq!(returned_slots(&used, false), vec![0, 2]);
        assert!(returned_slots(&used, true).is_empty());
        assert!(returned_slots(&Slots::default(), false).is_empty());
        assert_eq!(RUNES.len(), 16);
    }

    #[test]
    fn add_item_sorts_wands_livingrock_and_a_matched_recipe() {
        let idle = altar(&[], 0, 0);
        let matched = altar(&["a:a"], 0, 5200);
        assert_eq!(held_kind("botania:twig_wand"), Held::Refused);
        assert_eq!(held_kind("botania:lexicon"), Held::Refused);
        assert_eq!(held_kind(LIVINGROCK), Held::Livingrock);
        assert_eq!(add(&idle, Held::Other, 0), Click::Insert);
        assert_eq!(add(&idle, Held::Refused, 0), Click::Pass);
        assert_eq!(add(&matched, Held::Other, 0), Click::Pass);
        assert_eq!(add(&matched, Held::Livingrock, 0), Click::DropLivingrock);
    }

    #[test]
    fn nothing_goes_in_during_the_cooldown() {
        let cooling = altar(&[], 0, 0).crafted(0, 10);
        assert_eq!(add(&cooling, Held::Other, 20), Click::Pass);
        assert_eq!(add(&cooling, Held::Livingrock, 20), Click::Pass);
        assert_eq!(add(&cooling, Held::Other, 70), Click::Insert);
    }

    #[test]
    fn an_empty_main_hand_refills_or_withdraws() {
        let empty = altar(&[], 0, 0);
        let filled = altar(&["a:a"], 0, 0);
        let matched = altar(&["a:a"], 0, 5200);
        assert_eq!(click(&empty, true, Held::Nothing, 0), Click::Refill);
        assert_eq!(click(&filled, true, Held::Nothing, 0), Click::Withdraw);
        assert_eq!(click(&matched, true, Held::Nothing, 0), Click::Pass);
        assert_eq!(click(&empty, false, Held::Other, 0), Click::Insert);
        assert_eq!(click(&filled, false, Held::Other, 0), Click::Insert);
        // An offhand livingrock still drops while a recipe charges.
        assert_eq!(
            click(&matched, true, Held::Livingrock, 0),
            Click::DropLivingrock
        );
    }

    #[test]
    fn thrown_items_skip_livingrock_and_the_altars_own() {
        let idle = altar(&[], 0, 0);
        assert!(takes_thrown(&idle, Held::Other, false, 0));
        assert!(!takes_thrown(&idle, Held::Other, true, 0));
        assert!(!takes_thrown(&idle, Held::Livingrock, false, 0));
        assert!(!takes_thrown(&idle, Held::Refused, false, 0));
        assert!(!takes_thrown(
            &altar(&["a:a"], 0, 5200),
            Held::Other,
            false,
            0
        ));
    }

    #[test]
    fn the_readout_has_the_harness_format() {
        let saved = SavedAltar {
            cooldown_until: 100,
            ..altar(&["botania:mana_powder", "minecraft:feather"], 160, 5200)
        };
        assert_eq!(
            saved.readout([1, 64, -3], 90),
            "Runic Altar at [1, 64, -3]: 160/5200 mana, items [botania:mana_powder, minecraft:feather], signal 1, cooldown 10, t=90"
        );
        assert_eq!(
            BLOCK.load(&Compound::new()).readout([0, 64, 0], 7),
            "Runic Altar at [0, 64, 0]: 0/0 mana, items [], signal 0, cooldown 0, t=7"
        );
    }
}
