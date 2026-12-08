//! The mana pool (`ManaPoolBlockEntity`): receives bursts, infuses thrown items, charges or drains thrown mana items and toggles `outputting` under the wand.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use mod_api::text::TextStyle;
use mod_api::{
    AnalogOutputEvent, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockHit,
    BlockPart, ClientHost, Compound, DrawContext, GameEventContext, HasAnalogOutputEvent, Host,
    Identifier, ItemEntityRef, ItemKey, ItemPart, ItemStack, LevelHost, LevelRandomHost, LevelRef,
    PreRemoveSideEffectsEvent, Registrar, RegistrationContext, ServerHost, SoundSource, StatType,
    Tag, Text, TooltipEvent, TransactionError,
};

use crate::client::hud::WandHudBlock;
use crate::client::pool_render;
use crate::content::particles::{SPARKLE, SparkleData, math_random};
use crate::content::spark::SparkAttachable;
use crate::content::wand::WandableBlock;
use crate::mana::{ManaBlock, ManaProvider, ManaReceiver, hud};
use crate::mana_item::{self, ManaData, ManaItem, ManaItemComponent};
use crate::module::BotaniaModule;
use crate::recipes::core::{self, InfusionRecipe, Machine};
use crate::recipes::infusion;
use crate::runtime::{POOL_CAPACITY, Pool};
use crate::state::{self, KEY_MANA, compound, key, mana_field, read_bool, read_int};

/// `BotaniaBlocks.MANA_POOL`.
pub const ID: &str = "botania:mana_pool";
/// `BotaniaBlocks.DILUTED_POOL`.
pub const DILUTED_ID: &str = "botania:diluted_pool";
/// `BotaniaBlocks.FABULOUS_POOL`.
pub const FABULOUS_ID: &str = "botania:fabulous_pool";
/// `BotaniaBlocks.CREATIVE_POOL`.
pub const CREATIVE_ID: &str = "botania:creative_pool";
const TYPE: &str = "mana_pool";

/// Upstream's saved key (`PoolBE:17`).
pub const KEY_OUTPUTTING: &str = "outputting";
/// Upstream's saved capacity key (`PoolBE:492`), `-1` until the first tick sets it.
pub const KEY_MANA_CAP: &str = "manaCap";

/// A diluted pool's capacity (`PoolBE:253–254`).
pub const DILUTED_CAPACITY: i32 = 10_000;
/// What a creative pool always reports as held (`PoolBE:582`).
pub const CREATIVE_MANA: i32 = 1_000_000;

/// `ManaPoolBlockEntity$WandHud`'s colour.
const HUD_COLOUR: u32 = 0x00_95FF;
/// The item the wand HUD draws beside the arrow (`PoolBE:549`).
const TABLET_ID: &str = "botania:mana_tablet";

/// Mana a pool moves to or from a thrown item each tick (`PoolBE:379`); bellows, which multiply it, are not ported.
pub const ITEM_TRANSFER_RATE: i32 = 1_000;

/// `ManaPoolBlock$Variant` (`PoolBlock:73–77`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Variant {
    #[default]
    Default,
    Diluted,
    Fabulous,
    Creative,
}

impl Variant {
    pub const ALL: [Self; 4] = [Self::Default, Self::Diluted, Self::Fabulous, Self::Creative];

    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Default => ID,
            Self::Diluted => DILUTED_ID,
            Self::Fabulous => FABULOUS_ID,
            Self::Creative => CREATIVE_ID,
        }
    }

    /// The jar's English block name (`block.botania.*`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Default => "Mana Pool",
            Self::Diluted => "Diluted Mana Pool",
            Self::Fabulous => "Fabulous Mana Pool",
            Self::Creative => "The Everlasting Guilty Pool",
        }
    }

    /// `initManaCapAndNetwork` (`PoolBE:253–254`): a diluted pool holds 10 000, every other 1 000 000.
    #[must_use]
    pub const fn default_capacity(self) -> i32 {
        match self {
            Self::Diluted => DILUTED_CAPACITY,
            _ => POOL_CAPACITY,
        }
    }

    #[must_use]
    pub const fn is_creative(self) -> bool {
        matches!(self, Self::Creative)
    }

    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|variant| variant.id() == id)
    }

    /// The block's mana-lookup entry.
    #[must_use]
    pub fn block(self) -> &'static ManaBlock {
        match self {
            Self::Default => &BLOCK,
            Self::Diluted => &DILUTED_BLOCK,
            Self::Fabulous => &FABULOUS_BLOCK,
            Self::Creative => &CREATIVE_BLOCK,
        }
    }

    /// The `botaniamisc.creativePool*` lines `ManaPoolBlock.appendHoverText` adds (`PoolBlock:97–99`).
    #[must_use]
    pub const fn tooltip_keys(self) -> &'static [&'static str] {
        match self {
            Self::Creative => &["botaniamisc.creativePool0", "botaniamisc.creativePool1"],
            _ => &[],
        }
    }
}

pub static BLOCK: ManaBlock =
    ManaBlock::new(ID, Variant::Default.name(), |nbt| Box::new(read(nbt)));
static DILUTED_BLOCK: ManaBlock = ManaBlock::new(DILUTED_ID, Variant::Diluted.name(), |nbt| {
    Box::new(read_variant(nbt, Variant::Diluted))
});
static FABULOUS_BLOCK: ManaBlock = ManaBlock::new(FABULOUS_ID, Variant::Fabulous.name(), |nbt| {
    Box::new(read_variant(nbt, Variant::Fabulous))
});
static CREATIVE_BLOCK: ManaBlock = ManaBlock::new(CREATIVE_ID, Variant::Creative.name(), |nbt| {
    Box::new(read_variant(nbt, Variant::Creative))
});

/// The pool variant of the block at `pos`, if it is one.
#[must_use]
pub fn variant_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<Variant> {
    Variant::ALL
        .into_iter()
        .find(|variant| variant.block().is_at(host, level, pos))
}

/// Whether `pos` holds any of the four pools.
#[must_use]
pub fn is_pool_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    variant_at(host, level, pos).is_some()
}

/// A saved pool: its mana ([`Pool`]), its capacity and variant, and whether it is outputting (the wand's toggle).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SavedPool {
    pub pool: Pool,
    pub outputting: bool,
    pub variant: Variant,
    /// `manaCap`: what the pool holds at most.
    pub cap: i32,
}

impl SavedPool {
    /// A pool of `variant` holding `mana` at the variant's own capacity.
    #[must_use]
    pub fn new(variant: Variant, mana: i32) -> Self {
        let cap = variant.default_capacity();
        Self {
            pool: Pool {
                mana: if variant.is_creative() {
                    CREATIVE_MANA
                } else {
                    mana.clamp(0, cap)
                },
            },
            outputting: false,
            variant,
            cap,
        }
    }

    /// Pay `cost` for an infusion; a creative pool pays without losing any.
    fn charge(&mut self, cost: i32) -> bool {
        if self.pool.mana < cost {
            return false;
        }
        if !self.variant.is_creative() {
            self.pool.mana -= cost;
        }
        true
    }
}

/// A pool of the default variant, as slice 1 saved it.
#[must_use]
pub fn read(nbt: &Compound) -> SavedPool {
    read_variant(nbt, Variant::Default)
}

/// `readPacketNBT` (`PoolBE:492–493`): a missing or non-positive `manaCap` is the variant's own capacity, so earlier saves load unchanged.
#[must_use]
pub fn read_variant(nbt: &Compound, variant: Variant) -> SavedPool {
    let cap = match read_int(nbt, KEY_MANA_CAP) {
        saved if saved > 0 => saved,
        _ => variant.default_capacity(),
    };
    let mana = if variant.is_creative() {
        CREATIVE_MANA
    } else {
        read_int(nbt, KEY_MANA).clamp(0, cap)
    };
    SavedPool {
        pool: Pool { mana },
        outputting: read_bool(nbt, KEY_OUTPUTTING, false),
        variant,
        cap,
    }
}

/// The fields [`read`] reads, which are also what clients get.
#[must_use]
pub fn fields(saved: &SavedPool) -> Vec<(&'static str, Tag)> {
    vec![
        (KEY_MANA, Tag::Int(saved.pool.mana)),
        (KEY_OUTPUTTING, Tag::Byte(i8::from(saved.outputting))),
        (KEY_MANA_CAP, Tag::Int(saved.cap)),
    ]
}

impl ManaReceiver for SavedPool {
    fn current_mana(&self) -> i32 {
        self.pool.mana
    }

    fn capacity(&self) -> i32 {
        self.cap
    }

    fn receive(&mut self, mana: i32) -> i32 {
        if self.variant.is_creative() {
            return 0;
        }
        let before = self.pool.mana;
        self.pool.mana = before.saturating_add(mana).clamp(0, self.cap);
        self.pool.mana - before
    }

    fn can_receive_from_bursts(&self) -> bool {
        true
    }

    fn readout(&self, pos: [i32; 3], time: i64) -> String {
        format!(
            "{} at {pos:?}: {}/{} mana, outputting {}, t={time}",
            self.variant.name(),
            self.pool.mana,
            self.cap,
            self.outputting
        )
    }
}

impl ManaProvider for SavedPool {
    fn extract(&mut self, max: i32) -> i32 {
        let taken = max.clamp(0, self.pool.mana);
        if !self.variant.is_creative() {
            self.pool.mana -= taken;
        }
        taken
    }
}

/// `Direction.values()` order: down, up, north, south, west, east.
const NEIGHBOURS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

/// The blocks beside `pos` a spreader may pull from, in upstream's order, without its `receiver`.
fn pull_candidates(pos: [i32; 3], receiver: Option<[i32; 3]>) -> impl Iterator<Item = [i32; 3]> {
    NEIGHBOURS
        .into_iter()
        .map(move |offset| state::add(pos, offset))
        .filter(move |at| Some(*at) != receiver)
}

/// `commonTick`'s pull: take up to `room` from the pools beside the spreader at `pos`, skipping `receiver`.
pub fn pull_adjacent(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    receiver: Option<[i32; 3]>,
    room: i32,
) -> i32 {
    let mut pulled = 0;
    for at in pull_candidates(pos, receiver) {
        if pulled >= room {
            break;
        }
        let taken = extract_at(host, level, at, room - pulled);
        // The caller writes the spreader's side, so count only what left the pool.
        pulled += taken;
    }
    pulled
}

/// Take up to `room` out of the pool at `at` and answer what left it (0 for no pool); a creative pool keeps its mana.
pub fn extract_at(host: &mut dyn ServerHost, level: LevelRef, at: [i32; 3], room: i32) -> i32 {
    let Some(variant) = variant_at(&*host, level, at) else {
        return 0;
    };
    let Some(nbt) = host
        .block_entity(level, at)
        .and_then(|entity| entity.data(&*host))
    else {
        return 0;
    };
    let mut pool = read_variant(&nbt, variant);
    let taken = pool.extract(room);
    if taken <= 0 {
        return 0;
    }
    if variant.is_creative() || state::merge_data(host, level, at, mana_field(pool.pool.mana)) {
        taken
    } else {
        0
    }
}

/// `ManaPoolBlockEntity.calculateComparatorLevel` (`ManaPoolBlockEntity:142–146`, read from the jar).
#[must_use]
pub fn comparator_level(mana: i32, capacity: i32) -> i32 {
    let level = (f64::from(mana) / f64::from(capacity) * 15.0) as i32;
    if mana > 0 { level.max(1) } else { level }
}

/// `ManaPoolBlock.hasAnalogOutputSignal` / `getAnalogOutputSignal` (`ManaPoolBlock:201`, `:206–208`).
struct PoolComparatorPart(Variant);

#[mod_api::sunrise_part]
impl BlockPart for PoolComparatorPart {
    fn has_analog_output(&self, _: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {
        event.output = true;
    }

    fn analog_output(&self, level: &mut dyn LevelRandomHost, event: &mut AnalogOutputEvent) {
        let pos = event.pos;
        event.output = level
            .block_entity([pos.x, pos.y, pos.z])
            .and_then(|entity| level.block_entity_data(entity))
            .map_or(0, |nbt| {
                let saved = read_variant(&nbt, self.0);
                comparator_level(saved.pool.mana, saved.cap)
            });
    }
}

/// `BotaniaSounds.manaPoolCraft`.
const CRAFT_SOUND: &str = "botania:mana_pool_craft";
/// `GameEvent.f_223702_`, `BLOCK_ACTIVATE` in the 1.20.1 Mojang mappings, sent by `craftingEffect` (`PoolBE:215`).
const CRAFT_GAME_EVENT: &str = "minecraft:block_activate";
/// `craftingEffect` sets `soundTicks = 6` (`PoolBE:212`) and `serverTick` counts it down by one a tick (`PoolBE:357–358`).
const CRAFT_SOUND_TICKS: i64 = 6;
/// Block event 0 (`PoolBE:221–233`): 25 sparkles on the client.
const CRAFT_SPARKLES: usize = 25;

type QuietTimes = HashMap<(LevelRef, [i32; 3]), i64>;

/// Per pool, the game time from which `craftingEffect` may play its sound again; upstream keeps `soundTicks` unsaved too.
static SOUND_QUIET_UNTIL: LazyLock<Mutex<QuietTimes>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Whether the craft sound plays now, starting its quiet time if so; finished quiet times are dropped.
fn sound_ready<K: Eq + std::hash::Hash>(quiet: &mut HashMap<K, i64>, at: K, now: i64) -> bool {
    quiet.retain(|_, until| *until > now);
    if quiet.contains_key(&at) {
        return false;
    }
    quiet.insert(at, now + CRAFT_SOUND_TICKS);
    true
}

/// One block-event-0 sparkle (`PoolBE:224–229`): random size and colour, `m` 10, at the pool's centre ± 0.2, y + 0.75.
fn craft_sparkle(pos: [i32; 3], mut random: impl FnMut() -> f64) -> ([f64; 3], SparkleData) {
    let (r, g, b) = (random() as f32, random() as f32, random() as f32);
    let size = random() as f32;
    let [x, y, z] = pos.map(f64::from);
    let x = x + 0.5 + random() * 0.4 - 0.2;
    let z = z + 0.5 + random() * 0.4 - 0.2;
    (
        [x, y + 0.75, z],
        SparkleData {
            size,
            r,
            g,
            b,
            m: 10,
        },
    )
}

/// `craftingEffect(true)` (`PoolBE:210–216`): the sound unless still quiet, the game event, and the sparkles sent from the server.
fn crafting_effect(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let centre = pos.map(|c| f64::from(c) + 0.5);
    let now = level.game_time(&*host).unwrap_or(0);
    let ready = sound_ready(
        &mut SOUND_QUIET_UNTIL
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
        (level, pos),
        now,
    );
    if ready {
        level.play_sound(
            host,
            CRAFT_SOUND,
            centre,
            SoundSource::Blocks,
            1.0,
            1.0,
            None,
        );
    }
    level.game_event(host, CRAFT_GAME_EVENT, centre, GameEventContext::default());
    let Some(sparkle) = SPARKLE.get() else {
        return;
    };
    for _ in 0..CRAFT_SPARKLES {
        let (at, data) = craft_sparkle(pos, math_random);
        level.send_particles(host, &sparkle.options(data), None, at, [0.0; 3], 0.0, 0);
    }
}

/// `collideEntityItem` (`PoolBE:168–202`) up to the spawn: pick `item`'s recipe, pay from `pool`, take one item; the caller writes and spawns.
pub fn infuse<'a>(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    pool: &mut SavedPool,
    item: ItemEntityRef,
    recipes: &'a [InfusionRecipe],
) -> Option<&'a InfusionRecipe> {
    if core::flags(host, item).infusion_spawned {
        return None;
    }
    let stack = item.with_stack(&*host, |stack| stack.project()).flatten()?;
    let below = level.block_state(&*host, state::add(pos, [0, -1, 0]));
    let recipe = infusion::find(&*host, recipes, &stack, below)?;
    if pool.pool.mana < recipe.mana {
        return None;
    }
    // EntityHelper.shrinkItem; the following `setOnGround(false)` (`m_6853_`) has no setter here.
    if !item.set_stack(host, stack.shrink(1)).unwrap_or(false) {
        return None;
    }
    pool.charge(recipe.mana);
    Some(recipe)
}

/// What a committed infusion leaves to do outside the transaction.
struct Infused<'a> {
    item: ItemEntityRef,
    recipe: &'a InfusionRecipe,
}

/// Why an infusion's transaction rolled back: the pool's view is gone, or the output did not spawn.
struct Refused;

/// One thrown item's infusion: [`infuse`], the pool's mana write (which notifies comparators) and the output, atomically.
fn infuse_one<'a>(
    event: &mut BlockEntityTickEvent<'_>,
    level: LevelRef,
    pos: [i32; 3],
    variant: Variant,
    item: ItemEntityRef,
    recipes: &'a [InfusionRecipe],
) -> Option<Infused<'a>> {
    let mut spawned = None;
    let outcome = event.subject.transaction(|scope, _| {
        let mut pool = scope
            .with_view(|view| read_variant(view.nbt(), variant))
            .ok_or(Refused)?;
        let Some(recipe) = infuse(scope.host(), level, pos, &mut pool, item, recipes) else {
            return Ok::<_, Refused>(None);
        };
        let handle = scope
            .with_view(|mut view| {
                if !variant.is_creative() {
                    view.set_nbt(key(KEY_MANA), Some(Tag::Int(pool.pool.mana)));
                }
                view.handle()
            })
            .ok_or(Refused)?;
        let _ = handle.set_changed(scope.host());
        let output = core::spawn_output(
            scope.host(),
            level,
            pos,
            recipe.output.clone(),
            Machine::Infusion,
        )
        .ok_or(Refused)?;
        spawned = Some(output);
        Ok(Some(Infused { item, recipe }))
    });
    match outcome {
        Ok(done) => done,
        Err(TransactionError::CommitRefused) => {
            // A spawn is outside the item journal, so a refused commit must take the output back itself.
            if let Some(output) = spawned {
                output.entity().discard(event.subject.host());
            }
            None
        }
        Err(_) => None,
    }
}

/// `serverTick`'s item transfer (`PoolBE:375–405`): charge `data` while outputting, else drain it; true when upstream counts it as work.
pub fn transfer(
    pool: &mut SavedPool,
    item: &dyn ManaItem,
    data: &mut ManaData,
    count: i32,
) -> bool {
    let (held, max) = (item.mana(data, count), item.max_mana(data, count));
    if pool.outputting {
        if !item.can_receive_from_pool(data) {
            return false;
        }
        let working = pool.current_mana() > 0 && held < max;
        let moved = ITEM_TRANSFER_RATE.min(pool.current_mana().min(max.saturating_sub(held)));
        item.add_mana(data, count, moved);
        pool.receive(-moved);
        working
    } else {
        if !item.can_export_to_pool(data) {
            return false;
        }
        let working = held > 0 && !pool.is_full();
        let moved = ITEM_TRANSFER_RATE.min(available_space(pool).min(held));
        item.add_mana(data, count, -moved);
        pool.receive(moved);
        working
    }
}

/// One thrown mana item's tick: its stack and the pool's mana change atomically; `Some(outputting)` when there was work.
fn transfer_one(
    event: &mut BlockEntityTickEvent<'_>,
    variant: Variant,
    item: ItemEntityRef,
) -> Option<bool> {
    let host = &*event.subject.host();
    let mut stack = item.with_stack(host, |stack| stack.project()).flatten()?;
    let handler = mana_item::mana_item(stack.item().id(host)?)?;
    let count = i32::try_from(stack.count()).unwrap_or(i32::MAX);
    let outcome = event.subject.transaction(|scope, _| {
        let mut pool = scope
            .with_view(|view| read_variant(view.nbt(), variant))
            .ok_or(Refused)?;
        let held = pool.pool.mana;
        let before = mana_item::read(&stack);
        let mut data = before.clone();
        let working = transfer(&mut pool, handler, &mut data, count);
        if data != before {
            stack.set(&ManaItemComponent, data).map_err(|_| Refused)?;
            if item.set_stack(scope.host(), Some(stack)) != Ok(true) {
                return Err(Refused);
            }
        }
        if pool.pool.mana != held {
            let handle = scope
                .with_view(|mut view| {
                    view.set_nbt(key(KEY_MANA), Some(Tag::Int(pool.pool.mana)));
                    view.handle()
                })
                .ok_or(Refused)?;
            let _ = handle.set_changed(scope.host());
        }
        Ok::<_, Refused>(working.then_some(pool.outputting))
    });
    outcome.ok().flatten()
}

/// `ItemStack.onCraftedBy` for the thrower (`PoolBE:197`): the vanilla crafted-item statistic.
fn count_crafted(host: &mut dyn ServerHost, item: ItemEntityRef, recipe: &InfusionRecipe) {
    let player = item
        .owner(&*host)
        .and_then(|owner| host.living(owner))
        .and_then(|living| living.player(&*host));
    let id = recipe.output.item().id(&*host).map(str::to_owned);
    if let (Some(player), Some(id)) = (player, id) {
        let count = i32::try_from(recipe.output.count()).unwrap_or(i32::MAX);
        player.award_stat(host, StatType::Crafted, &id, count);
    }
}

/// `serverTick`'s dispatch (`PoolBE:361–363`): every 10 game ticks, and only when the mana changed since the last send.
const SYNC_PERIOD: i64 = 10;

type SentMana = HashMap<(LevelRef, [i32; 3]), i32>;

/// Per pool, the mana its last periodic sync carried; unsaved, as upstream's `sendPacket` flag.
static SENT_MANA: LazyLock<Mutex<SentMana>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Whether the pool at `at` syncs now, recording `mana` as sent if so.
fn sync_due<K: Eq + std::hash::Hash>(
    sent: &mut HashMap<K, i32>,
    at: K,
    mana: i32,
    now: i64,
) -> bool {
    if now % SYNC_PERIOD != 0 || sent.get(&at) == Some(&mana) {
        return false;
    }
    sent.insert(at, mana);
    true
}

/// The pool's tick: the periodic sync, infusion over its cell (not upstream's `entityInside`, whose view cannot spawn, flag or write mana; s3.md §4.1, route a), then mana items.
struct PoolPart;

#[mod_api::sunrise_part]
impl BlockPart for PoolPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for PoolPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, mana, has_cap, handle)) = event.subject.with_view(|view| {
            let nbt = view.nbt();
            let has_cap = read_int(nbt, KEY_MANA_CAP) > 0;
            (
                view.level(),
                view.position(),
                read_int(nbt, KEY_MANA),
                has_cap,
                view.handle(),
            )
        }) else {
            return;
        };
        let Some(variant) = variant_at(&*event.subject.host(), level, pos) else {
            return;
        };
        if !has_cap {
            // `initManaCapAndNetwork`, on the first tick.
            let cap = Tag::Int(variant.default_capacity());
            let _ = event.subject.with_view(|mut view| {
                view.set_nbt(key(KEY_MANA_CAP), Some(cap));
            });
            let _ = handle.set_changed(event.subject.host());
        }
        let now = level.game_time(&*event.subject.host()).unwrap_or(0);
        let due = sync_due(
            &mut SENT_MANA.lock().unwrap_or_else(PoisonError::into_inner),
            (level, pos),
            mana,
            now,
        );
        if due {
            let _ = handle.sync(event.subject.host());
        }
        let [x, y, z] = pos.map(f64::from);
        let items = core::thrown_items(
            &*event.subject.host(),
            level,
            [x, y, z],
            [x + 1.0, y + 1.0, z + 1.0],
        );
        let recipes = core::infusion();
        if !recipes.is_empty() {
            for &item in &items {
                let Some(done) = infuse_one(event, level, pos, variant, item, &recipes) else {
                    continue;
                };
                let host = event.subject.host();
                core::award(host, done.item, &done.recipe.id);
                count_crafted(host, done.item, done.recipe);
                crafting_effect(host, level, pos);
            }
        }
        for item in items {
            let Some(charging) = transfer_one(event, variant, item) else {
                continue;
            };
            if let Some(at) = item.entity().position(&*event.subject.host()) {
                pool_render::start_flow(level, pos, at, charging, now);
            }
        }
        let Some(saved) = event
            .subject
            .with_view(|view| read_variant(view.nbt(), variant))
        else {
            return;
        };
        pool_render::tick_flows(event.subject.host(), level, pos, saved.pool.mana, saved.cap);
    }

    /// `writePacketNBT`: the mana and `outputting`, for the wand HUD.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(compound(fields(&read(event.entity.nbt()))))
    }

    /// A pool placed here later syncs afresh and starts with no effects.
    fn pre_remove_side_effects(
        &self,
        level: &mut dyn LevelRandomHost,
        event: &mut PreRemoveSideEffectsEvent<'_>,
    ) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let dimension = level.dimension();
        let elsewhere = |(at_level, at): &(LevelRef, [i32; 3])| {
            *at != pos || dimension.is_some_and(|d| at_level.dimension() != d)
        };
        SENT_MANA
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|at, _| elsewhere(at));
        pool_render::retain_flows(elsewhere);
    }
}

/// Registers one variant's block key and comparator output.
fn register_variant(variant: Variant, r: &mut dyn Registrar) {
    variant.block().register(r);
    let key = r.block_key(variant.id());
    r.block_part(key, PoolComparatorPart(variant));
}

/// The pool's wand side for `variant`.
const fn wand_of(variant: Variant) -> &'static PoolWand {
    match variant {
        Variant::Default => &PoolWand(Variant::Default),
        Variant::Diluted => &PoolWand(Variant::Diluted),
        Variant::Fabulous => &PoolWand(Variant::Fabulous),
        Variant::Creative => &PoolWand(Variant::Creative),
    }
}

/// The pool's spark-attachable side for `variant`.
const fn spark_of(variant: Variant) -> &'static PoolSpark {
    match variant {
        Variant::Default => &PoolSpark(Variant::Default),
        Variant::Diluted => &PoolSpark(Variant::Diluted),
        Variant::Fabulous => &PoolSpark(Variant::Fabulous),
        Variant::Creative => &PoolSpark(Variant::Creative),
    }
}

/// Mana space left in a pool for spark transfers (`PoolBE`: `max(0, cap - mana)`).
#[must_use]
pub fn available_space(saved: &SavedPool) -> i32 {
    (saved.cap - saved.pool.mana).max(0)
}

struct PoolSpark(Variant);

impl SparkAttachable for PoolSpark {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        self.0.block().is_at(host, level, pos)
    }

    fn incoming_done(&self, _: &dyn Host, _: LevelRef, _: [i32; 3]) -> bool {
        false
    }

    fn available_space(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> i32 {
        let Some(nbt) = host
            .block_entity(level, pos)
            .and_then(|entity| entity.data(host))
        else {
            return 0;
        };
        available_space(&read_variant(&nbt, self.0))
    }

    fn is_pool(&self) -> bool {
        true
    }
}

/// The default pool; one block entity type serves all four variants (`BotaniaBlockEntities.POOL`), so this module registers it.
pub struct PoolModule;

impl BotaniaModule for PoolModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn wandable(&self) -> Option<&'static dyn WandableBlock> {
        Some(wand_of(Variant::Default))
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(wand_of(Variant::Default))
    }

    fn spark_attachable(&self) -> Option<&'static dyn SparkAttachable> {
        Some(spark_of(Variant::Default))
    }

    /// A block entity of its own type that saves its mana, syncs and ticks infusion; the block answers comparators.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        register_variant(Variant::Default, r);
        let ids = Variant::ALL.map(Variant::id);
        let ty = r.block_entity_type(TYPE).blocks(&ids).build();
        let _ = r.block_entity_part(&ty, PoolPart);
    }
}

/// Everything a variant's module shares: its mana entry, wand side and block registration.
macro_rules! variant_module {
    ($module:ident, $variant:expr, $extras:path, $doc:literal) => {
        #[doc = $doc]
        pub struct $module;

        impl BotaniaModule for $module {
            fn mana_block(&self) -> Option<&'static ManaBlock> {
                Some($variant.block())
            }

            fn wandable(&self) -> Option<&'static dyn WandableBlock> {
                Some(wand_of($variant))
            }

            fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
                Some(wand_of($variant))
            }

            fn spark_attachable(&self) -> Option<&'static dyn SparkAttachable> {
                Some(spark_of($variant))
            }

            fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
                register_variant($variant, r);
                $extras(r);
            }
        }
    };
}

variant_module!(
    DilutedPoolModule,
    Variant::Diluted,
    no_extras,
    "`botania:diluted_pool`: a pool of 10 000."
);
variant_module!(
    FabulousPoolModule,
    Variant::Fabulous,
    no_extras,
    "`botania:fabulous_pool`: a mana pool drawn with a rainbow tint by `client::pool_render`."
);
variant_module!(
    CreativePoolModule,
    Variant::Creative,
    register_creative_tooltip,
    "`botania:creative_pool`: always full and never drained."
);

fn no_extras(_: &mut dyn Registrar) {}

/// The creative pool's two gray tooltip lines.
fn register_creative_tooltip(r: &mut dyn Registrar) {
    let item = r.item_key(CREATIVE_ID);
    r.item_part(item, CreativePoolTooltip);
}

/// `ManaPoolBlock.appendHoverText` (`PoolBlock:96–100`): the creative pool's `botaniamisc.creativePool0/1`, in gray.
struct CreativePoolTooltip;

#[mod_api::sunrise_part]
impl ItemPart for CreativePoolTooltip {
    fn tooltip(&self, _: &dyn ClientHost, event: &mut TooltipEvent<'_, '_>) {
        let mut style = TextStyle::default();
        style.color = Some("gray".into());
        for line in Variant::Creative.tooltip_keys() {
            let text = Text::translate(*line, Vec::new()).with_style(style.clone());
            let _ = event.lines.push((text, u32::MAX));
        }
    }
}

/// `ManaTabletItem.setStackCreative` on a new tablet, the wand HUD's icon (`PoolBE:549–550`).
fn creative_tablet(tablet: ItemKey) -> Option<ItemStack> {
    let mut stack = ItemStack::of(tablet);
    let data = ManaData {
        creative: true,
        ..ManaData::default()
    };
    stack.set(&ManaItemComponent, data).ok()?;
    Some(stack)
}

/// The pool's wand side: `Wandable` and `ManaPoolBlockEntity$WandHud`.
struct PoolWand(Variant);

impl WandableBlock for PoolWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        self.0.block().is_at(host, level, pos)
    }

    /// `onUsedByWand` (`PoolBE:513–517`): no player or sneaking toggles `outputting` and syncs; always true.
    fn on_used_by_wand(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        player: Option<u128>,
        sneaking: bool,
        _: BlockHit,
    ) -> bool {
        if player.is_some() && !sneaking {
            return true;
        }
        let Some(entity) = host.block_entity(level, pos) else {
            return true;
        };
        let Some(nbt) = entity.data(&*host) else {
            return true;
        };
        let outputting = !read_variant(&nbt, self.0).outputting;
        let toggle = compound(vec![(KEY_OUTPUTTING, Tag::Byte(i8::from(outputting)))]);
        if state::merge_data(host, level, pos, toggle) {
            let _ = entity.sync(host);
        }
        true
    }
}

impl WandHudBlock for PoolWand {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        self.0.block().is_at(host, level, pos)
    }

    /// `ManaPoolBlockEntity$WandHud.renderHUD` (`PoolBE:529–556`): box, simple HUD, a creative tablet, the `outputting` arrow and the pool's icon.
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
        let saved = read_variant(data, self.0);
        let name = hud::block_name(self.0.id());
        let [cx, cy] = hud::centre(draw);
        let width = 102.max(hud::width(draw, &name)) + 4;
        hud::hud_box(draw, [cx - width / 2, cy + 8, cx + width / 2, cy + 48]);
        hud::simple_mana_hud(draw, HUD_COLOUR, saved.pool.mana, saved.cap, &name);
        let u = if saved.outputting { 22 } else { 0 };
        hud::blit(draw, [cx - 11, cy + 30], [u, 38], [22, 15], 0xFFFF_FFFF);
        let tablet = Identifier::parse(TABLET_ID)
            .ok()
            .and_then(|id| host.item_key(&id))
            .and_then(creative_tablet);
        if let Some(tablet) = tablet {
            draw.item_stack(&tablet, [(cx - 31) as f32, (cy + 30) as f32], 16.0);
        }
        if let Some(item) = level
            .block(host, pos)
            .and_then(|block| host.block_item(block))
        {
            draw.item(item, [(cx + 15) as f32, (cy + 30) as f32], 16.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparator_reads_empty_any_half_and_full() {
        assert_eq!(comparator_level(0, POOL_CAPACITY), 0);
        assert_eq!(comparator_level(1, POOL_CAPACITY), 1);
        assert_eq!(comparator_level(POOL_CAPACITY / 2, POOL_CAPACITY), 7);
        assert_eq!(comparator_level(POOL_CAPACITY - 1, POOL_CAPACITY), 14);
        assert_eq!(comparator_level(POOL_CAPACITY, POOL_CAPACITY), 15);
    }

    #[test]
    fn pull_visits_down_up_north_south_west_east() {
        let order: Vec<_> = pull_candidates([0, 64, 0], None).collect();
        assert_eq!(
            order,
            [
                [0, 63, 0],
                [0, 65, 0],
                [0, 64, -1],
                [0, 64, 1],
                [-1, 64, 0],
                [1, 64, 0]
            ]
        );
    }

    #[test]
    fn pull_skips_the_receiver() {
        let order: Vec<_> = pull_candidates([0, 64, 0], Some([0, 64, 1])).collect();
        assert_eq!(order.len(), 5);
        assert!(!order.contains(&[0, 64, 1]));
    }

    #[test]
    fn craft_sound_is_quiet_for_six_ticks() {
        let (here, there) = ([0, 64, 0], [5, 64, 0]);
        let mut quiet = HashMap::new();
        assert!(sound_ready(&mut quiet, here, 100));
        assert!(sound_ready(&mut quiet, there, 101));
        for now in 101..106 {
            assert!(!sound_ready(&mut quiet, here, now), "{now}");
        }
        assert!(sound_ready(&mut quiet, here, 106));
        assert!(!sound_ready(&mut quiet, there, 106));
        assert!(sound_ready(&mut quiet, there, 107));
    }

    #[test]
    fn craft_sparkles_stay_over_the_pool() {
        let mut draws = [0.25, 0.5, 0.75, 0.9, 0.0, 1.0].into_iter();
        let (at, data) = craft_sparkle([10, 64, -3], || draws.next().unwrap());
        let expected = [10.3, 64.75, -2.3];
        assert!(
            at.iter().zip(expected).all(|(a, e)| (a - e).abs() < 1e-9),
            "{at:?}"
        );
        assert_eq!(
            data,
            SparkleData {
                size: 0.9,
                r: 0.25,
                g: 0.5,
                b: 0.75,
                m: 10
            }
        );
    }

    #[test]
    fn extract_clamps_to_room_and_to_the_pool() {
        let mut pool = SavedPool::new(Variant::Default, 300);
        assert_eq!(pool.extract(200), 200);
        assert_eq!(pool.pool.mana, 100);
        assert_eq!(pool.extract(200), 100);
        assert_eq!(pool.pool.mana, 0);
        assert_eq!(pool.extract(-5), 0);
    }

    #[test]
    fn outputting_round_trips_and_defaults_off() {
        assert!(!read(&mana_field(5)).outputting);
        for outputting in [false, true] {
            let saved = SavedPool {
                outputting,
                ..SavedPool::new(Variant::Default, 4242)
            };
            assert_eq!(read(&compound(fields(&saved))), saved);
        }
    }

    #[test]
    fn the_readout_shows_outputting() {
        let saved = SavedPool {
            outputting: true,
            ..SavedPool::new(Variant::Default, 320)
        };
        assert_eq!(
            saved.readout([1, 64, -3], 7),
            "Mana Pool at [1, 64, -3]: 320/1000000 mana, outputting true, t=7"
        );
    }

    #[test]
    fn a_pool_syncs_every_ten_ticks_and_only_after_a_change() {
        let mut sent = HashMap::new();
        assert!(!sync_due(&mut sent, 0, 5, 9));
        assert!(sync_due(&mut sent, 0, 5, 10));
        assert!(!sync_due(&mut sent, 0, 5, 20));
        assert!(!sync_due(&mut sent, 0, 6, 25));
        assert!(sync_due(&mut sent, 0, 6, 30));
        assert!(sync_due(&mut sent, 1, 6, 30));
    }

    fn saved_at(variant: Variant, mana: i32) -> SavedPool {
        read_variant(&mana_field(mana), variant)
    }

    #[test]
    fn variants_have_the_jar_ids_names_and_capacities() {
        let table = [
            (
                Variant::Default,
                "botania:mana_pool",
                "Mana Pool",
                1_000_000,
            ),
            (
                Variant::Diluted,
                "botania:diluted_pool",
                "Diluted Mana Pool",
                10_000,
            ),
            (
                Variant::Fabulous,
                "botania:fabulous_pool",
                "Fabulous Mana Pool",
                1_000_000,
            ),
            (
                Variant::Creative,
                "botania:creative_pool",
                "The Everlasting Guilty Pool",
                1_000_000,
            ),
        ];
        for (variant, id, name, capacity) in table {
            assert_eq!(variant.id(), id);
            assert_eq!(variant.name(), name);
            assert_eq!(variant.default_capacity(), capacity);
            assert_eq!(Variant::from_id(id), Some(variant));
            assert_eq!(variant.block().id, id);
            assert_eq!(variant.block().name, name);
        }
        assert_eq!(Variant::from_id("botania:mana_spreader"), None);
        assert_eq!(Variant::ALL.len(), 4);
    }

    #[test]
    fn a_slice_one_save_without_a_cap_loads_at_the_variants_capacity() {
        let old = compound(vec![
            (KEY_MANA, Tag::Int(777)),
            (KEY_OUTPUTTING, Tag::Byte(1)),
        ]);
        let pool = read(&old);
        assert_eq!(pool.cap, 1_000_000);
        assert_eq!(pool.pool.mana, 777);
        assert!(pool.outputting);
        assert_eq!(read_variant(&old, Variant::Diluted).cap, 10_000);
    }

    #[test]
    fn a_saved_cap_wins_and_a_non_positive_one_means_unset() {
        let mut nbt = mana_field(500);
        nbt.insert(key(KEY_MANA_CAP), Tag::Int(2_000));
        assert_eq!(read_variant(&nbt, Variant::Default).cap, 2_000);
        for unset in [-1, 0] {
            nbt.insert(key(KEY_MANA_CAP), Tag::Int(unset));
            assert_eq!(read_variant(&nbt, Variant::Diluted).cap, 10_000, "{unset}");
        }
    }

    #[test]
    fn mana_cap_round_trips_for_every_variant() {
        for variant in Variant::ALL {
            let saved = SavedPool::new(variant, 1_234);
            let nbt = compound(fields(&saved));
            assert_eq!(read_int(&nbt, KEY_MANA_CAP), variant.default_capacity());
            assert_eq!(read_variant(&nbt, variant), saved, "{variant:?}");
        }
    }

    #[test]
    fn a_diluted_pool_stops_at_ten_thousand() {
        let mut pool = saved_at(Variant::Diluted, 9_000);
        assert_eq!(pool.receive(5_000), 1_000);
        assert_eq!(pool.pool.mana, 10_000);
        assert!(pool.is_full());
        assert_eq!(pool.receive(160), 0);
        assert_eq!(pool.receive(-4_000), -4_000);
        assert_eq!(pool.pool.mana, 6_000);
        assert_eq!(pool.receive(-100_000), -6_000);
        assert_eq!(pool.pool.mana, 0);
    }

    #[test]
    fn a_diluted_pool_loaded_over_its_cap_is_clamped() {
        assert_eq!(saved_at(Variant::Diluted, 900_000).pool.mana, 10_000);
        assert_eq!(saved_at(Variant::Diluted, -5).pool.mana, 0);
    }

    #[test]
    fn default_and_fabulous_pools_fill_to_a_million() {
        for variant in [Variant::Default, Variant::Fabulous] {
            let mut pool = saved_at(variant, 999_900);
            assert!(!pool.is_full());
            assert_eq!(pool.receive(1_000), 100);
            assert!(pool.is_full(), "{variant:?}");
            assert_eq!(pool.pool.mana, 1_000_000);
        }
    }

    #[test]
    fn a_creative_pool_always_reports_a_million_whatever_it_holds() {
        for stored in [0, 1, 123_456, 1_000_000] {
            let pool = saved_at(Variant::Creative, stored);
            assert_eq!(pool.current_mana(), 1_000_000, "{stored}");
            assert_eq!(pool.capacity(), 1_000_000);
            assert!(pool.is_full());
        }
        assert_eq!(
            SavedPool::new(Variant::Creative, 0).pool.mana,
            CREATIVE_MANA
        );
    }

    #[test]
    fn a_creative_pool_never_drains_and_takes_no_bursts_worth() {
        let mut pool = saved_at(Variant::Creative, 0);
        for _ in 0..5 {
            assert_eq!(pool.extract(18_144), 18_144);
        }
        assert_eq!(pool.current_mana(), 1_000_000);
        assert_eq!(pool.extract(2_000_000), 1_000_000);
        assert_eq!(pool.current_mana(), 1_000_000);
        assert_eq!(pool.receive(-5_000), 0);
        assert_eq!(pool.receive(160), 0);
        assert_eq!(pool.current_mana(), 1_000_000);
        assert_eq!(pool.extract(-3), 0);
    }

    #[test]
    fn a_creative_pool_reads_full_on_the_comparator() {
        let pool = saved_at(Variant::Creative, 0);
        assert_eq!(comparator_level(pool.pool.mana, pool.cap), 15);
    }

    #[test]
    fn comparators_follow_each_variants_capacity() {
        let diluted = saved_at(Variant::Diluted, 5_000);
        assert_eq!(comparator_level(diluted.pool.mana, diluted.cap), 7);
        let default = saved_at(Variant::Default, 5_000);
        assert_eq!(comparator_level(default.pool.mana, default.cap), 1);
        assert_eq!(comparator_level(1, 10_000), 1);
        assert_eq!(comparator_level(9_999, 10_000), 14);
        assert_eq!(comparator_level(10_000, 10_000), 15);
        assert_eq!(comparator_level(0, 10_000), 0);
    }

    #[test]
    fn readouts_name_the_variant_and_show_its_capacity() {
        let at = [4, 70, -2];
        assert_eq!(
            saved_at(Variant::Diluted, 320).readout(at, 9),
            "Diluted Mana Pool at [4, 70, -2]: 320/10000 mana, outputting false, t=9"
        );
        assert_eq!(
            saved_at(Variant::Fabulous, 320).readout(at, 9),
            "Fabulous Mana Pool at [4, 70, -2]: 320/1000000 mana, outputting false, t=9"
        );
        assert_eq!(
            saved_at(Variant::Creative, 320).readout(at, 9),
            "The Everlasting Guilty Pool at [4, 70, -2]: 1000000/1000000 mana, outputting false, t=9"
        );
        assert_eq!(
            Variant::Diluted
                .block()
                .load(&mana_field(77))
                .readout(at, 1),
            "Diluted Mana Pool at [4, 70, -2]: 77/10000 mana, outputting false, t=1"
        );
    }

    #[test]
    fn every_variant_takes_bursts() {
        for variant in Variant::ALL {
            assert!(
                saved_at(variant, 0).can_receive_from_bursts(),
                "{variant:?}"
            );
        }
    }

    #[test]
    fn infusion_is_paid_from_the_pool_and_needs_the_mana_in_it() {
        let mut diluted = saved_at(Variant::Diluted, 9_999);
        assert!(!diluted.charge(10_000));
        assert_eq!(diluted.pool.mana, 9_999);
        diluted.receive(1);
        assert!(diluted.charge(10_000));
        assert_eq!(diluted.pool.mana, 0);
        assert!(!diluted.charge(1));
        let mut default = saved_at(Variant::Default, 7_000);
        assert!(default.charge(3_000));
        assert_eq!(default.pool.mana, 4_000);
    }

    #[test]
    fn a_creative_pool_pays_for_infusion_without_losing_mana() {
        let mut creative = saved_at(Variant::Creative, 0);
        for _ in 0..200 {
            assert!(creative.charge(10_000));
        }
        assert_eq!(creative.pool.mana, 1_000_000);
    }

    /// A tablet by `ManaTabletItem`'s rules, with each pool flag switchable.
    struct Tablet {
        receives: bool,
        exports: bool,
    }

    const TABLET: Tablet = Tablet {
        receives: true,
        exports: true,
    };

    impl ManaItem for Tablet {
        fn id(&self) -> &'static str {
            TABLET_ID
        }
        fn mana(&self, d: &ManaData, count: i32) -> i32 {
            if d.creative {
                self.max_mana(d, count)
            } else {
                d.mana * count
            }
        }
        fn max_mana(&self, d: &ManaData, count: i32) -> i32 {
            count * if d.creative { 501_000 } else { 500_000 }
        }
        fn add_mana(&self, d: &mut ManaData, count: i32, n: i32) {
            if !d.creative {
                d.mana = (d.mana + n).clamp(0, self.max_mana(d, count));
            }
        }
        fn can_receive_from_pool(&self, _: &ManaData) -> bool {
            self.receives
        }
        fn can_receive_from(&self, _: &ManaData, _: mana_item::Source<'_>) -> bool {
            self.receives
        }
        fn can_export_to_pool(&self, _: &ManaData) -> bool {
            self.exports
        }
        fn can_export_to_item(&self, _: &ManaData) -> bool {
            true
        }
        fn bar_visible(&self, d: &ManaData) -> bool {
            !d.creative
        }
    }

    fn pool_set(variant: Variant, mana: i32, outputting: bool) -> SavedPool {
        SavedPool {
            outputting,
            ..SavedPool::new(variant, mana)
        }
    }

    fn holding(mana: i32) -> ManaData {
        ManaData {
            mana,
            ..ManaData::default()
        }
    }

    #[test]
    fn an_outputting_pool_fills_an_empty_tablet_in_five_hundred_ticks() {
        let mut pool = pool_set(Variant::Default, 1_000_000, true);
        let mut data = holding(0);
        assert!(transfer(&mut pool, &TABLET, &mut data, 1));
        assert_eq!((data.mana, pool.pool.mana), (1_000, 999_000));
        for tick in 1..500 {
            assert!(transfer(&mut pool, &TABLET, &mut data, 1), "{tick}");
        }
        assert_eq!((data.mana, pool.pool.mana), (500_000, 500_000));
        assert!(!transfer(&mut pool, &TABLET, &mut data, 1));
        assert_eq!((data.mana, pool.pool.mana), (500_000, 500_000));
    }

    #[test]
    fn charging_stops_at_what_the_pool_holds_and_what_the_item_lacks() {
        let mut pool = pool_set(Variant::Default, 300, true);
        let mut data = holding(0);
        assert!(transfer(&mut pool, &TABLET, &mut data, 1));
        assert_eq!((data.mana, pool.pool.mana), (300, 0));
        assert!(!transfer(&mut pool, &TABLET, &mut data, 1));
        assert_eq!((data.mana, pool.pool.mana), (300, 0));
        let mut pool = pool_set(Variant::Default, 5_000, true);
        let mut nearly = holding(499_900);
        assert!(transfer(&mut pool, &TABLET, &mut nearly, 1));
        assert_eq!((nearly.mana, pool.pool.mana), (500_000, 4_900));
    }

    #[test]
    fn a_pool_that_is_not_outputting_drains_the_item_until_empty_or_full() {
        let mut pool = pool_set(Variant::Default, 0, false);
        let mut data = holding(1_500);
        assert!(transfer(&mut pool, &TABLET, &mut data, 1));
        assert_eq!((data.mana, pool.pool.mana), (500, 1_000));
        assert!(transfer(&mut pool, &TABLET, &mut data, 1));
        assert_eq!((data.mana, pool.pool.mana), (0, 1_500));
        assert!(!transfer(&mut pool, &TABLET, &mut data, 1));
        let mut diluted = pool_set(Variant::Diluted, 9_600, false);
        let mut data = holding(5_000);
        assert!(transfer(&mut diluted, &TABLET, &mut data, 1));
        assert_eq!((data.mana, diluted.pool.mana), (4_600, 10_000));
        assert!(!transfer(&mut diluted, &TABLET, &mut data, 1));
        assert_eq!((data.mana, diluted.pool.mana), (4_600, 10_000));
    }

    #[test]
    fn a_creative_tablet_fills_a_pool_without_losing_mana() {
        let mut pool = pool_set(Variant::Default, 0, false);
        let mut data = ManaData {
            creative: true,
            ..ManaData::default()
        };
        for _ in 0..1_000 {
            assert!(transfer(&mut pool, &TABLET, &mut data, 1));
        }
        assert_eq!(pool.pool.mana, 1_000_000);
        assert!(!transfer(&mut pool, &TABLET, &mut data, 1));
        assert_eq!(TABLET.mana(&data, 1), 501_000);
        let mut outputting = pool_set(Variant::Default, 5_000, true);
        assert!(!transfer(&mut outputting, &TABLET, &mut data, 1));
        assert_eq!(outputting.pool.mana, 5_000);
    }

    #[test]
    fn a_creative_pool_charges_without_draining_and_takes_nothing_back() {
        let mut pool = pool_set(Variant::Creative, 0, true);
        let mut data = holding(0);
        assert!(transfer(&mut pool, &TABLET, &mut data, 1));
        assert_eq!((data.mana, pool.pool.mana), (1_000, CREATIVE_MANA));
        pool.outputting = false;
        assert!(!transfer(&mut pool, &TABLET, &mut data, 1));
        assert_eq!((data.mana, pool.pool.mana), (1_000, CREATIVE_MANA));
    }

    #[test]
    fn each_direction_asks_only_its_own_flag() {
        let no_receive = Tablet {
            receives: false,
            exports: true,
        };
        let no_export = Tablet {
            receives: true,
            exports: false,
        };
        for (item, outputting, moves) in [
            (&no_receive, true, false),
            (&no_receive, false, true),
            (&no_export, true, true),
            (&no_export, false, false),
        ] {
            let mut pool = pool_set(Variant::Default, 50_000, outputting);
            let mut data = holding(50_000);
            assert_eq!(transfer(&mut pool, item, &mut data, 1), moves);
            assert_eq!(pool.pool.mana != 50_000, moves);
            assert_eq!(data.mana != 50_000, moves);
        }
    }

    #[test]
    fn only_the_creative_pool_has_tooltip_lines() {
        assert_eq!(
            Variant::Creative.tooltip_keys(),
            ["botaniamisc.creativePool0", "botaniamisc.creativePool1"]
        );
        for variant in [Variant::Default, Variant::Diluted, Variant::Fabulous] {
            assert!(variant.tooltip_keys().is_empty());
        }
    }

    #[test]
    fn a_pool_of_another_variant_is_not_a_default_pool() {
        assert!(!Variant::Default.is_creative());
        assert!(Variant::Creative.is_creative());
        assert_ne!(Variant::Diluted.block().id, Variant::Default.block().id);
    }

    #[test]
    fn every_pool_variant_exposes_spark_attachable_and_space() {
        let modules: [&dyn BotaniaModule; 4] = [
            &PoolModule,
            &DilutedPoolModule,
            &FabulousPoolModule,
            &CreativePoolModule,
        ];
        for module in modules {
            let attachable = module.spark_attachable().expect("pool spark attachable");
            assert!(attachable.is_pool());
        }
        assert_eq!(available_space(&saved_at(Variant::Default, 0)), 1_000_000);
        assert_eq!(
            available_space(&saved_at(Variant::Default, 250_000)),
            750_000
        );
        assert_eq!(available_space(&saved_at(Variant::Default, 1_000_000)), 0);
        assert_eq!(available_space(&saved_at(Variant::Diluted, 3_000)), 7_000);
        assert_eq!(available_space(&saved_at(Variant::Diluted, 10_000)), 0);
        assert_eq!(
            available_space(&saved_at(Variant::Fabulous, 400_000)),
            600_000
        );
        assert_eq!(available_space(&saved_at(Variant::Creative, 0)), 0);
    }
}
