//! Botania for Sunrise: slice 1, the mana loop (endoflame -> mana spreader -> mana pool).
//!
//! A port of AdLf0208's Horizon port (github.com/AdLf0208/botania, 0e2c4b6) of Botania 1.20.1-456 by Vazkii
//! (Botania License). This project is an alteration of Botania, not Botania itself. See NOTICE.
//!
//! The three blocks are block entities of the types this mod declares, so their moments are
//! [`BlockEntityPart`]s, not global hooks: the endoflame burns a dropped fuel item into its 300-mana
//! buffer and hands it to the nearest mana spreader within six blocks; the spreader fires a 160-mana
//! burst along the axis it was placed facing and lands it on the first pool in its path; the pool
//! only receives. The spreader's aim is written on placement by the spreader item's [`ItemPart`].
//! The `/botania` commands and the pool's click readout are the port's harness surface (upstream
//! reads a pool with a wand).
//!
//! The numbers, and every rule that decides mana, live in [`runtime`]; the saved-compound codec
//! and the readout text live in [`state`]. Neither calls the game, so `cargo test` covers both.
//! Every value a block keeps is a field of its saved compound, so a save and reload keeps it.
pub mod runtime;
pub mod state;

use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockKey, BlockPart, Command,
    CommandArgumentValue, CommandInvocation, CommandSource, Compound, EntityRef, Flow, Hand, Hooks,
    Host, HostSide, InteractionResult, ItemEntityRef, ItemKey, ItemPart, ItemStack, LevelRef,
    OnBlockPlacedByEvent, RegisterCommandsEvent, Registrar, RegistrationContext, RemovalReason,
    RightClickBlockEvent, ServerHost, Tag, Text,
};
use runtime::{BurstTarget, FuelSource, SPREADER_CAPACITY, aim_away_from};
use state::Kind;

/// The three blocks and their items (`BotaniaFlowerBlocks.ENDOFLAME`,
/// `BotaniaBlocks.MANA_SPREADER`, `BotaniaBlocks.MANA_POOL`).
const ENDOFLAME: &str = "botania:endoflame";
const MANA_SPREADER: &str = "botania:mana_spreader";
const MANA_POOL: &str = "botania:mana_pool";

/// The block entity types this mod declares, one per block, in its own namespace.
const ENDOFLAME_TYPE: &str = "endoflame";
const SPREADER_TYPE: &str = "mana_spreader";
const POOL_TYPE: &str = "mana_pool";

/// How far a spreader looks for its receiver along its aim (upstream's burst simulates until it
/// hits something; sixteen blocks is past every burst's useful range at 0.2 blocks a tick).
const RECEIVER_SCAN: i32 = 16;

/// The registration keys, so a hot tick compares block identity instead of allocating a string
/// per block read. Registration runs before any tick.
static ENDOFLAME_KEY: OnceLock<BlockKey> = OnceLock::new();
static SPREADER_KEY: OnceLock<BlockKey> = OnceLock::new();
static POOL_KEY: OnceLock<BlockKey> = OnceLock::new();
static SPREADER_ITEM: OnceLock<ItemKey> = OnceLock::new();

// ---------------------------------------------------------------------------
// The block entities (Parts, one per type)
// ---------------------------------------------------------------------------

/// `EndoflameBlockEntity.tickFlower` plus `emptyManaIntoCollector`.
struct EndoflamePart;

#[mod_api::sunrise_part]
impl BlockPart for EndoflamePart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for EndoflamePart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, mut flower)) = event.subject.with_view(|view| {
            (
                view.level(),
                view.position(),
                state::read_endoflame(view.nbt()),
            )
        }) else {
            return;
        };
        let host = event.subject.host();
        // A flower with no room takes no fuel, so it does not even look for any.
        let mut fuel = if flower.room() > 0 {
            dropped_fuel(host, level, pos)
        } else {
            DroppedFuel::default()
        };
        flower.tick(&mut fuel);
        if let Some(item) = fuel.taken {
            consume_one(host, item);
        }
        // `emptyManaIntoCollector`: the nearest spreader within `LINK_RANGE`.
        if flower.mana > 0
            && let Some(collector) = nearest_spreader(host, level, pos)
            && let Some(mut target) = spreader_at(host, level, collector)
            && target.room() > 0
        {
            let moved = flower.empty_into(target.mana, SPREADER_CAPACITY);
            target.receive(moved);
            merge_data(host, level, collector, state::mana_field(target.mana));
        }
        write_back(event, state::endoflame_fields(&flower));
    }
}

/// `ManaSpreaderBlockEntity.commonTick` + `tryShootBurst`: land the burst in flight on the
/// receiver it was fired at, or fire a new one.
struct SpreaderPart;

#[mod_api::sunrise_part]
impl BlockPart for SpreaderPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for SpreaderPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, saved)) = event.subject.with_view(|view| {
            (
                view.level(),
                view.position(),
                state::read_spreader(view.nbt()),
            )
        }) else {
            return;
        };
        let host = event.subject.host();
        let mut spreader = saved.spreader;
        // The receiver this tick: a pool along the aim, as `checkForReceiver`'s simulated burst
        // finds one. A spreader with no pool in its path fires nothing.
        let receiver = find_receiver(host, level, pos, saved.aim());
        let tick = spreader.tick(receiver);
        if tick.arrived > 0
            && let Some(pool_pos) = receiver.and_then(|target| target.pos)
            && let Some(mut pool) = pool_at(host, level, pool_pos)
            && pool.room() > 0
        {
            pool.receive(tick.arrived);
            merge_data(host, level, pool_pos, state::mana_field(pool.mana));
        }
        write_back(event, state::spreader_fields(&spreader));
    }
}

// The pool has no server tick: it only receives bursts and answers a click. It is still a block
// entity of its own type, so it saves its mana.

/// Write a tick's fields into the ticking entity's saved compound, and mark its chunk unsaved
/// when one changed (a ticker's view writes do not mark it themselves).
fn write_back(event: &mut BlockEntityTickEvent<'_>, fields: Vec<(&'static str, Tag)>) {
    let Some((handle, changed)) = event.subject.with_view(|mut view| {
        let mut changed = false;
        for (name, tag) in fields {
            changed |= view.set_nbt(state::key(name), Some(tag));
        }
        (view.handle(), changed)
    }) else {
        return;
    };
    if changed {
        let _ = handle.set_changed(event.subject.host());
    }
}

// ---------------------------------------------------------------------------
// The item part: a placed spreader keeps the aim the placer looked along
// ---------------------------------------------------------------------------

/// `ManaSpreaderBlock.setPlacedBy`: the spreader fires the way its placer looked, saved as
/// upstream's `rotationX` / `rotationY` degree pair.
struct SpreaderPlacementPart;

#[mod_api::sunrise_part]
impl ItemPart for SpreaderPlacementPart {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        if !is_block(&*host, event.level, event.pos, &SPREADER_KEY) {
            return;
        }
        let Some(placer) = event.placer else {
            return;
        };
        let [yaw, pitch] = placer.entity().rotation(&*host).unwrap_or([0.0, 0.0]);
        merge_data(
            host,
            event.level,
            event.pos,
            state::aim_fields(aim_away_from(yaw, pitch)),
        );
    }
}

// ---------------------------------------------------------------------------
// The one impl Hooks
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Botania;

#[mod_api::sunrise_mod]
impl Hooks for Botania {
    /// Declare the three block entity types (each held by its own block), the flower's and the
    /// spreader's ticking Parts, and the spreader item's placement Part.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = ENDOFLAME_KEY.set(r.block_key(ENDOFLAME));
        let _ = SPREADER_KEY.set(r.block_key(MANA_SPREADER));
        let _ = POOL_KEY.set(r.block_key(MANA_POOL));
        let spreader_item = r.item_key(MANA_SPREADER);
        let _ = SPREADER_ITEM.set(spreader_item);

        let endoflame = r
            .block_entity_type(ENDOFLAME_TYPE)
            .blocks(&[ENDOFLAME])
            .build();
        let _ = r.block_entity_part(&endoflame, EndoflamePart);

        let spreader = r
            .block_entity_type(SPREADER_TYPE)
            .blocks(&[MANA_SPREADER])
            .build();
        let _ = r.block_entity_part(&spreader, SpreaderPart);

        let _ = r.block_entity_type(POOL_TYPE).blocks(&[MANA_POOL]).build();

        r.item_part(spreader_item, SpreaderPlacementPart);
    }

    /// An empty-hand right click on a mana pool shows its mana on the action bar. Upstream reads
    /// a pool with a wand or a mana tablet; this slice has neither, so the pool answers with the
    /// numbers the wand HUD shows, and claims the click.
    fn right_click_block(&self, host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
        let HostSide::Server(host) = host else {
            return Flow::Continue;
        };
        // The main hand only: an empty main hand also fires an off-hand click, which must not
        // answer a second time.
        if event.click.hand != Hand::Main
            || event.click.stack.is_some_and(|stack| stack.count() > 0)
        {
            return Flow::Continue;
        }
        let Some(player) = host.player(event.click.player) else {
            return Flow::Continue;
        };
        let Some(level) = player.level(&*host) else {
            return Flow::Continue;
        };
        let Some(pool) = pool_at(&*host, level, event.click.pos) else {
            return Flow::Continue;
        };
        let line = Text::translate(
            "botania.mana_pool.readout",
            vec![
                Text::literal(pool.mana.to_string()),
                Text::literal(runtime::POOL_CAPACITY.to_string()),
            ],
        );
        let _ = player.action_bar(host, line);
        // Claimed: a cancel answers `cancellation_result` in place of the block's and the item's
        // use, and its default `Pass` would go on to the item and the other hand.
        *event.cancellation_result = InteractionResult::Success;
        Flow::Cancel
    }

    /// `/botania info|mana|aim`. Upstream has no commands; these exist so the harness can read
    /// and set a block without a lexicon (precedent: `/powah info|set`). Each answers its own
    /// command source: the player who ran it, the console, or a command block.
    fn register_commands(&self, _: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event
            .commands
            .push(Command::new("botania info <pos:block_pos>").executes(run_info));
        event.commands.push(
            Command::op("botania mana <pos:block_pos> <amount:integer>", 2).executes(run_mana),
        );
        event
            .commands
            .push(Command::op("botania aim <pos:block_pos> <axis:word>", 2).executes(run_aim));
    }
}

// ---------------------------------------------------------------------------
// The commands
// ---------------------------------------------------------------------------

type CommandResult = Result<i32, Box<Text>>;

const AIM_USAGE: &str = "usage: /botania aim <x> <y> <z> <north|south|east|west|up|down>";

/// `/botania info <pos>`: the block's readout, to whoever ran it.
fn run_info(
    host: &mut dyn ServerHost,
    _: &CommandSource,
    invocation: &CommandInvocation,
) -> CommandResult {
    let (level, pos) = target(host, invocation)?;
    let Some((kind, nbt)) = mana_block(&*host, level, pos) else {
        return Err(not_a(pos, "Botania mana block"));
    };
    let time = level.game_time(&*host).unwrap_or(0);
    let line = state::readout(kind, pos, &nbt, time);
    feedback(host, line, false);
    Ok(1)
}

/// `/botania mana <pos> <amount>`: set a block's mana, clamped to its capacity.
fn run_mana(
    host: &mut dyn ServerHost,
    _: &CommandSource,
    invocation: &CommandInvocation,
) -> CommandResult {
    let (level, pos) = target(host, invocation)?;
    let Some(CommandArgumentValue::Integer(amount)) = invocation.argument("amount") else {
        return Err(failure(
            "usage: /botania mana <x> <y> <z> <amount>".to_owned(),
        ));
    };
    let Some((kind, _)) = mana_block(&*host, level, pos) else {
        return Err(not_a(pos, "Botania mana block"));
    };
    let mana = (*amount).clamp(0, kind.capacity());
    merge_data(host, level, pos, state::mana_field(mana));
    feedback(
        host,
        format!("{} at {pos:?}: set to {mana} mana.", kind.name()),
        true,
    );
    Ok(mana)
}

/// `/botania aim <pos> <axis>`: turn a spreader to one of the six axes.
fn run_aim(
    host: &mut dyn ServerHost,
    _: &CommandSource,
    invocation: &CommandInvocation,
) -> CommandResult {
    let (level, pos) = target(host, invocation)?;
    let aim = match invocation.argument("axis") {
        Some(CommandArgumentValue::String(axis)) => state::axis_from_name(axis),
        _ => None,
    };
    let Some(aim) = aim else {
        return Err(failure(AIM_USAGE.to_owned()));
    };
    if !matches!(mana_block(&*host, level, pos), Some((Kind::Spreader, _))) {
        return Err(not_a(pos, "mana spreader"));
    }
    merge_data(host, level, pos, state::aim_fields(aim));
    feedback(
        host,
        format!("Mana Spreader at {pos:?}: aim set to {aim:?}."),
        true,
    );
    Ok(1)
}

/// The level the command executes in and its `pos` argument.
fn target(
    host: &dyn ServerHost,
    invocation: &CommandInvocation,
) -> Result<(LevelRef, [i32; 3]), Box<Text>> {
    let Some(CommandArgumentValue::BlockPos(pos)) = invocation.argument("pos") else {
        return Err(failure("missing <pos>".to_owned()));
    };
    let pos = *pos;
    let level = invocation
        .dimension
        .id(host)
        .and_then(|id| host.level(id))
        .ok_or_else(|| failure(format!("{pos:?}: the command's level is not loaded.")))?;
    Ok((level, pos))
}

fn not_a(pos: [i32; 3], what: &str) -> Box<Text> {
    failure(format!("{pos:?} is not a {what}."))
}

fn failure(line: String) -> Box<Text> {
    Box::new(Text::literal(line))
}

/// A success line to the command's source (`CommandSourceStack.sendSuccess`).
fn feedback(host: &mut dyn ServerHost, line: String, broadcast_to_admins: bool) {
    let _ = host
        .commands()
        .feedback(Text::literal(line), broadcast_to_admins);
}

// ---------------------------------------------------------------------------
// Neighbours: spreaders, pools and receivers
// ---------------------------------------------------------------------------

/// Which of the three blocks `pos` holds, with its saved compound.
fn mana_block(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<(Kind, Compound)> {
    let found = level.block(host, pos)?;
    let kind = [
        (&ENDOFLAME_KEY, Kind::Endoflame),
        (&SPREADER_KEY, Kind::Spreader),
        (&POOL_KEY, Kind::Pool),
    ]
    .into_iter()
    .find(|(key, _)| key.get() == Some(&found))?
    .1;
    let nbt = host.block_entity(level, pos)?.data(host)?;
    Some((kind, nbt))
}

/// The spreader's receiver: the first mana pool along its aim, with the distance the burst flies
/// and whether the pool is full.
fn find_receiver(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
    aim: [i32; 3],
) -> Option<BurstTarget> {
    (1..=RECEIVER_SCAN).find_map(|step| {
        let at = [
            pos[0] + aim[0] * step,
            pos[1] + aim[1] * step,
            pos[2] + aim[2] * step,
        ];
        let pool = pool_at(host, level, at)?;
        Some(BurstTarget {
            distance: f64::from(step),
            full: pool.is_full(),
            pos: Some(at),
        })
    })
}

/// The nearest mana spreader within `LINK_RANGE` of `pos` (upstream's
/// `ManaNetwork.getClosestCollector`).
fn nearest_spreader(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<[i32; 3]> {
    let range = runtime::FLOWER_LINK_RANGE;
    let mut found = Vec::new();
    for dx in -range..=range {
        for dy in -range..=range {
            for dz in -range..=range {
                let offset = [dx, dy, dz];
                if runtime::within_link_range(offset)
                    && is_block(host, level, add(pos, offset), &SPREADER_KEY)
                {
                    found.push(offset);
                }
            }
        }
    }
    state::nearest_offset(found).map(|offset| add(pos, offset))
}

/// A neighbouring spreader's mana, as its own tick would read it.
fn spreader_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<runtime::Spreader> {
    match mana_block(host, level, pos)? {
        (Kind::Spreader, nbt) => Some(state::read_spreader(&nbt).spreader),
        _ => None,
    }
}

fn pool_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<runtime::Pool> {
    if !is_block(host, level, pos, &POOL_KEY) {
        return None;
    }
    let nbt = host.block_entity(level, pos)?.data(host)?;
    Some(state::read_pool(&nbt))
}

// ---------------------------------------------------------------------------
// The dropped fuel
// ---------------------------------------------------------------------------

/// The dropped item the flower may burn, as `EndoflameBlockEntity` reads it: the first item in
/// its 7x7x7 box whose smelting burn time is positive, that leaves no crafting remainder and is
/// not a mana spreader.
#[derive(Default)]
struct DroppedFuel {
    burn_time: Option<u32>,
    item: Option<ItemEntityRef>,
    taken: Option<ItemEntityRef>,
}

impl FuelSource for DroppedFuel {
    fn peek(&self) -> Option<u32> {
        self.burn_time
    }

    fn take(&mut self) {
        self.taken = self.item;
    }
}

/// Pick the first burnable dropped item in the flower's range.
fn dropped_fuel(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> DroppedFuel {
    let range = runtime::ENDOFLAME_RANGE;
    let min = pos.map(|c| f64::from(c - range));
    let max = pos.map(|c| f64::from(c + range + 1));
    let mut entities: Vec<EntityRef> = Vec::new();
    let _ = level.visit_entities_in(host, min, max, &mut |entity| {
        entities.push(entity);
        std::ops::ControlFlow::Continue(())
    });
    for entity in entities {
        let Some(item) = host.item_entity(entity) else {
            continue;
        };
        let Some(stack) = item_stack(host, item) else {
            continue;
        };
        if let Some(burn_time) = burn_time_of(host, &stack) {
            return DroppedFuel {
                burn_time: Some(burn_time),
                item: Some(item),
                taken: None,
            };
        }
    }
    DroppedFuel::default()
}

/// An owned copy of a dropped item's stack.
fn item_stack(host: &dyn Host, item: ItemEntityRef) -> Option<ItemStack> {
    item.with_stack(host, |stack| stack.project()).flatten()
}

/// `EndoflameBlockEntity.getBurnTime`: an item with a smelting burn time, no crafting remainder
/// and no mana spreader block.
fn burn_time_of(host: &dyn Host, stack: &ItemStack) -> Option<u32> {
    if stack.count() == 0 || Some(stack.item()) == SPREADER_ITEM.get().copied() {
        return None;
    }
    if host.item_crafting_remainder(stack).is_some() {
        return None;
    }
    let burn = host.item_burn_time(stack.item())?;
    u32::try_from(burn).ok().filter(|burn| *burn > 0)
}

/// `EntityHelper.shrinkItem`: take one item out of the dropped stack; the last item removes the
/// entity (`ItemEntity.discard`), as an empty stack write is refused.
fn consume_one(host: &mut dyn ServerHost, item: ItemEntityRef) {
    let Some(mut stack) = item_stack(&*host, item) else {
        return;
    };
    let count = stack.count();
    if count > 1 {
        if stack.set_count(count - 1).is_ok() {
            let _ = item.set_stack(host, Some(stack));
        }
    } else {
        let _ = item.entity().remove(host, RemovalReason::Discarded);
    }
}

// ---------------------------------------------------------------------------
// Level helpers
// ---------------------------------------------------------------------------

fn add(pos: [i32; 3], offset: [i32; 3]) -> [i32; 3] {
    [pos[0] + offset[0], pos[1] + offset[1], pos[2] + offset[2]]
}

/// Whether `pos` holds the block registered under `key`.
fn is_block(host: &dyn Host, level: LevelRef, pos: [i32; 3], key: &OnceLock<BlockKey>) -> bool {
    let Some(found) = level.block(host, pos) else {
        return false;
    };
    key.get().is_some_and(|wanted| *wanted == found)
}

/// Merge `data` into the block entity at `pos` (`BlockDataAccessor.setData`: load, `setChanged`
/// and a client update). Answers whether it changed.
fn merge_data(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], data: Compound) -> bool {
    host.block_entity(level, pos)
        .is_some_and(|entity| entity.merge_data(host, data).unwrap_or(false))
}
