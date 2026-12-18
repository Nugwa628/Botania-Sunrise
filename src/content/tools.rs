//! Manasteel and Elementium tools and the Vitreous Pickaxe (docs/slices/s7.md §7, s8.md §5.1–5.4).
use std::cell::Cell;
use std::sync::OnceLock;

use mod_api::{
    BlockClass, BlockDropsEvent, BlockFace, BlockPos, BlockState, BlockUpdateFlags,
    BreakBlockEvent, CanPerformActionEvent, DamageItemEvent, DataLoadContext, Direction, EntityRef,
    Flow, GameRuleValue, Hand, Host, HostBlockStates, HostSide, HostTransaction, Identifier,
    InteractionResult, InventoryTickEvent, ItemAbilityContext, ItemDrop, ItemKey, ItemPart,
    ItemPlace, ItemStack, ItemStackView, LevelHost, LevelRef, LivingDropsEvent, LivingRef,
    LootDamageSource, LootDropsEvent, LootTableLoadEvent, PlacementContext, PlacementSource,
    Registrar, RegistrationContext, ServerHost, SoundSource, SupportsEnchantmentEvent, TagKey,
    UseOnEvent,
    serde_json::{Value, json},
};

use crate::content::terra_tools::pick;
use crate::mana_item::{self, ARMOR_SLOTS, OFFHAND_SLOT};
use crate::module::BotaniaModule;

/// `ManasteelPickaxeItem.MANA_PER_DAMAGE` and the other manasteel and elementium tools'.
const MANASTEEL_MANA: i32 = 60;
/// `ManasteelShearsItem.MANA_PER_DAMAGE`.
const SHEARS_MANA: i32 = 30;
/// `VitreousPickaxeItem.MANA_PER_DAMAGE`.
const GLASS_MANA: i32 = 160;
/// `TerraShattererItem` / `TerraTruncatorItem` / `TerraBladeItem` `MANA_PER_DAMAGE`.
const TERRA_MANA: i32 = 100;
/// `MPick:80`: the pick's cooldown after placing a torch.
const PLACE_COOLDOWN_TICKS: i32 = 5;

const ELEMENTIUM_PICK_ID: &str = "botania:elementium_pickaxe";
const ELEMENTIUM_SHOVEL_ID: &str = "botania:elementium_shovel";
const ELEMENTIUM_AXE_ID: &str = "botania:elementium_axe";

const BEHEADING_TABLE: &str = "botania:elementium_axe_beheading";
const LOOTING: &str = "minecraft:looting";
/// `ItemEntity.setDefaultPickUpDelay`.
const DROP_PICKUP_DELAY: i32 = 10;

const MOISTURE: &str = "moisture";
const WET: &str = "7";

/// `Fallable` blocks that are not `FallingBlock`s.
const NOT_FALLING_BLOCKS: [&str; 4] = [
    "minecraft:suspicious_sand",
    "minecraft:suspicious_gravel",
    "minecraft:pointed_dripstone",
    "minecraft:sulfur_spike",
];

/// Vanilla's shears loot predicate, which names `minecraft:shears` alone.
const CAN_SHEAR: &str = "minecraft:tool/can_shear";

/// `ManasteelPickaxeItem.TORCH_PATTERN`'s word.
const TORCH: &str = "torch";
/// `ManasteelAxeItem.SAPLING_PATTERN`'s word.
const SAPLING: &str = "sapling";

/// The 26.3 item abilities vanilla `minecraft:shears` answers (`item_abilities.rs`, the `can_perform_action` doc).
const SHEARS_ABILITIES: [&str; 6] = [
    "shears_dig",
    "shears_harvest",
    "shears_remove_armor",
    "shears_carve",
    "shears_disarm",
    "shears_trim",
];

const COLOURS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// What a tool does beyond paying for its wear with mana.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Plain,
    /// Right-click places the first torch in the inventory, then waits [`PLACE_COOLDOWN_TICKS`].
    Torch,
    /// Right-click places the first sapling in the inventory.
    Sapling,
    /// Farmland the hoe tills is moist at once.
    Moisten,
    Shears,
}

struct ToolSpec {
    id: &'static str,
    mana_per_damage: i32,
    role: Role,
}

const TOOLS: [ToolSpec; 16] = [
    ToolSpec {
        id: "botania:manasteel_pick",
        mana_per_damage: MANASTEEL_MANA,
        role: Role::Torch,
    },
    ToolSpec {
        id: "botania:manasteel_shovel",
        mana_per_damage: MANASTEEL_MANA,
        role: Role::Plain,
    },
    ToolSpec {
        id: "botania:manasteel_axe",
        mana_per_damage: MANASTEEL_MANA,
        role: Role::Sapling,
    },
    ToolSpec {
        id: "botania:manasteel_hoe",
        mana_per_damage: MANASTEEL_MANA,
        role: Role::Plain,
    },
    ToolSpec {
        id: "botania:manasteel_sword",
        mana_per_damage: MANASTEEL_MANA,
        role: Role::Plain,
    },
    ToolSpec {
        id: "botania:manasteel_shears",
        mana_per_damage: SHEARS_MANA,
        role: Role::Shears,
    },
    // Extends the manasteel pick upstream, so it keeps the torch use and the mana repair.
    ToolSpec {
        id: GLASS_PICK_ID,
        mana_per_damage: GLASS_MANA,
        role: Role::Torch,
    },
    ToolSpec {
        id: ELEMENTIUM_PICK_ID,
        mana_per_damage: MANASTEEL_MANA,
        role: Role::Torch,
    },
    ToolSpec {
        id: ELEMENTIUM_SHOVEL_ID,
        mana_per_damage: MANASTEEL_MANA,
        role: Role::Plain,
    },
    ToolSpec {
        id: ELEMENTIUM_AXE_ID,
        mana_per_damage: MANASTEEL_MANA,
        role: Role::Sapling,
    },
    ToolSpec {
        id: "botania:elementium_hoe",
        mana_per_damage: MANASTEEL_MANA,
        role: Role::Moisten,
    },
    ToolSpec {
        id: "botania:elementium_sword",
        mana_per_damage: MANASTEEL_MANA,
        role: Role::Plain,
    },
    ToolSpec {
        id: "botania:elementium_shears",
        mana_per_damage: SHEARS_MANA,
        role: Role::Shears,
    },
    ToolSpec {
        id: "botania:terra_pick",
        mana_per_damage: TERRA_MANA,
        role: Role::Torch,
    },
    ToolSpec {
        id: "botania:terra_axe",
        mana_per_damage: TERRA_MANA,
        role: Role::Torch,
    },
    ToolSpec {
        id: "botania:terra_sword",
        mana_per_damage: TERRA_MANA,
        role: Role::Plain,
    },
];

/// `botania:glass_pickaxe`, the Vitreous Pickaxe.
const GLASS_PICK_ID: &str = "botania:glass_pickaxe";

static GLASS_PICK: OnceLock<ItemKey> = OnceLock::new();
/// The vanilla glass blocks' item keys by block id (a glass block's item shares its id).
static GLASS_ITEMS: OnceLock<Vec<(String, ItemKey)>> = OnceLock::new();
static GLASS_BLOCKS: OnceLock<TagKey> = OnceLock::new();
static GLASS_PANES: OnceLock<TagKey> = OnceLock::new();
static ELEMENTIUM_PICK: OnceLock<ItemKey> = OnceLock::new();
static ELEMENTIUM_SHOVEL: OnceLock<ItemKey> = OnceLock::new();
static DISPOSABLE: OnceLock<TagKey> = OnceLock::new();
static SEMI_DISPOSABLE: OnceLock<TagKey> = OnceLock::new();
static MINEABLE_SHOVEL: OnceLock<TagKey> = OnceLock::new();

/// Java's `[A-Z-_.:]`: what may touch the lower-case spelling of a word.
fn before_lower(c: u8) -> bool {
    c.is_ascii_uppercase() || matches!(c, b'-' | b'_' | b'.' | b':')
}

/// Java's `[a-z-_.:]`: what may precede the capitalised spelling of a word.
fn before_capital(c: u8) -> bool {
    c.is_ascii_lowercase() || matches!(c, b'-' | b'_' | b'.' | b':')
}

/// `(?:(?:(?:[A-Z-_.:]|^)word)|(?:(?:[a-z-_.:]|^)Word))(?:[A-Z-_.:]|$)` found in `text`.
fn matches_word(text: &str, word: &str) -> bool {
    let bytes = text.as_bytes();
    let mut capital = word.as_bytes().to_vec();
    capital[0] = capital[0].to_ascii_uppercase();
    let found = |spelling: &[u8], before: fn(u8) -> bool| {
        (0..bytes.len()).any(|at| {
            let end = at + spelling.len();
            bytes[at..].starts_with(spelling)
                && (at == 0 || before(bytes[at - 1]))
                && (end == bytes.len() || before_lower(bytes[end]))
        })
    };
    found(word.as_bytes(), before_lower) || found(&capital, before_capital)
}

/// `Item.getDescriptionId` of a block item: `block.<namespace>.<path>` of the block it places.
fn block_description_id(host: &dyn Host, item: ItemKey) -> Option<String> {
    let block = host.item_block(item)?;
    let (namespace, path) = block.id(host)?.split_once(':')?;
    Some(format!("block.{namespace}.{path}"))
}

/// `Inventory.getItem` numbers (the view's) as the `ItemPlace::PlayerSlot` numbers.
fn place_slot(view_slot: u32) -> Option<i32> {
    match view_slot {
        0..=35 => i32::try_from(view_slot).ok(),
        36..=39 => ARMOR_SLOTS.get((view_slot - 36) as usize).copied(),
        40 => Some(OFFHAND_SLOT),
        _ => None,
    }
}

fn face_of(normal: [i32; 3]) -> Option<(Direction, BlockFace)> {
    Some(match normal {
        [0, -1, 0] => (Direction::Down, BlockFace::Down),
        [0, 1, 0] => (Direction::Up, BlockFace::Up),
        [0, 0, -1] => (Direction::North, BlockFace::North),
        [0, 0, 1] => (Direction::South, BlockFace::South),
        [-1, 0, 0] => (Direction::West, BlockFace::West),
        [1, 0, 0] => (Direction::East, BlockFace::East),
        _ => return None,
    })
}

/// `StandingAndWallBlockItem`: the wall block of a standing torch, when clicked on a horizontal face.
fn wall_variant(standing: &str) -> Option<&'static str> {
    match standing {
        "minecraft:torch" => Some("minecraft:wall_torch"),
        "minecraft:soul_torch" => Some("minecraft:soul_wall_torch"),
        "minecraft:redstone_torch" => Some("minecraft:redstone_wall_torch"),
        "minecraft:copper_torch" => Some("minecraft:copper_wall_torch"),
        _ => None,
    }
}

/// Every inventory stack (main, armour, then the off hand) whose block's description id has `word`.
fn find_substitutes(
    host: &dyn Host,
    player: mod_api::PlayerRef,
    word: &str,
) -> Vec<(i32, ItemKey)> {
    let Some(carried) = player.with_inventory(host, |view| {
        view.iter()
            .map(|(slot, stack)| (slot, stack.item()))
            .collect::<Vec<_>>()
    }) else {
        return Vec::new();
    };
    let ordered = carried
        .iter()
        .filter(|(slot, _)| *slot < 36)
        .chain(carried.iter().filter(|(slot, _)| (36..=40).contains(slot)));
    let mut found = Vec::new();
    for &(slot, item) in ordered {
        let matched = block_description_id(host, item).is_some_and(|id| matches_word(&id, word));
        if let (true, Some(place)) = (matched, place_slot(slot)) {
            found.push((place, item));
        }
    }
    found
}

/// `PlayerHelper.substituteUse` for a block item (G3): try each matching stack in order and place its block on `event`'s face.
fn place_substitute(host: &mut dyn ServerHost, event: &UseOnEvent<'_>, word: &str) -> Option<bool> {
    let player = host.player(event.player)?;
    let level = player.level(&*host)?;
    let candidates = find_substitutes(&*host, player, word);
    if candidates.is_empty() {
        return Some(false);
    }
    let (direction, face) = face_of(event.hit.face)?;
    let horizontal = matches!(
        direction,
        Direction::North | Direction::South | Direction::East | Direction::West
    );
    let clicked = level.block_state(&*host, event.pos)?;
    let replace_clicked = host.block_states().replaceable(clicked)?;
    let target = if replace_clicked {
        event.pos
    } else {
        [0, 1, 2].map(|axis| event.pos[axis] + event.hit.face[axis])
    };
    let target_state = level.block_state(&*host, target)?;
    if !host.block_states().replaceable(target_state)? {
        return Some(false);
    }
    let rotation = player
        .body(&*host)
        .and_then(|b| b.entity().rotation(&*host))
        .unwrap_or_default();
    let sneaking = player.is_secondary_use_active(&*host) == Some(true);
    for (slot, item) in candidates {
        let Some(standing) = host.item_block(item) else {
            continue;
        };
        let mut context = PlacementContext::new(
            BlockPos::new(target[0], target[1], target[2]),
            direction,
            Some(item),
        );
        context.hit_pos = BlockPos::new(event.pos[0], event.pos[1], event.pos[2]);
        context.hit = event.hit.point;
        context.inside = event.hit.inside;
        context.replace_clicked = replace_clicked;
        if let PlacementSource::Player {
            yaw,
            pitch,
            sneaking: sneak,
            ..
        } = &mut context.source
        {
            (*yaw, *pitch, *sneak) = (rotation[0], rotation[1], sneaking);
        }
        let wall = if horizontal {
            standing
                .id(&*host)
                .and_then(wall_variant)
                .and_then(|id| host.block_key(id))
        } else {
            None
        };
        // `StandingAndWallBlockItem.getPlacementState`: try the wall variant first on a horizontal face, then standing.
        let state = wall
            .into_iter()
            .chain(std::iter::once(standing))
            .find_map(|block| {
                let candidate = level.state_for_placement(&*host, block, &context).ok()??;
                level
                    .can_survive(&*host, target, candidate)
                    .unwrap_or(false)
                    .then_some(candidate)
            });
        let Some(state) = state else {
            continue;
        };
        if player
            .place_block(host, level, target, state, face, true)
            .is_err()
        {
            continue;
        }
        if let Some(sound) = host.block_states().sound(state) {
            let at = target.map(|c| f64::from(c) + 0.5);
            let (volume, pitch) = ((sound.volume + 1.0) / 2.0, sound.pitch * 0.8);
            level.play_sound(
                host,
                sound.place.as_str(),
                at,
                SoundSource::Blocks,
                volume,
                pitch,
                None,
            );
        }
        if player.is_creative(&*host) != Some(true) {
            let place = ItemPlace::PlayerSlot {
                player: event.player,
                slot,
            };
            let _ = host.transaction(|host, tx| {
                let resource = place.resource(host).ok_or(())?;
                place.extract(host, tx, &resource, 1).map_err(|_| ())
            });
        }
        return Some(true);
    }
    Some(false)
}

/// `ElementiumHoeItem.useOn`: vanilla tills after this returns, so the farmland is moistened by a task.
fn moisten_once_tilled(host: &mut dyn ServerHost, event: &UseOnEvent<'_>) {
    let Some(level) = host
        .player(event.player)
        .and_then(|player| player.level(&*host))
    else {
        return;
    };
    let pos = event.pos;
    let farmland_already = level
        .block_state(&*host, pos)
        .is_some_and(|state| matches!(state.property(&host.block_states(), MOISTURE), Ok(Some(_))));
    if farmland_already {
        return;
    }
    if let Err(why) = host.schedule_task(0, Box::new(move |host| moisten(host, level, pos))) {
        eprintln!("[botania] elementium hoe could not moisten {pos:?}: {why:?}");
    }
}

fn moisten(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let Some(state) = level.block_state(&*host, pos) else {
        return;
    };
    let Ok(wet) = state.with(&host.block_states(), MOISTURE, WET) else {
        return;
    };
    let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS;
    if let Err(why) = level.set_block(host, pos, wet, flags) {
        eprintln!("[botania] elementium hoe could not moisten {pos:?}: {why:?}");
    }
}

/// A manasteel or elementium tool's item Part: mana-paid wear, mana repair and the tool's own right-click.
struct ToolPart {
    mana_per_damage: i32,
    role: Role,
    /// The Terra Shatterer: a sneaking use at rank C or above is the pick's own toggle, not a torch.
    ranked_pick: bool,
}

#[mod_api::sunrise_part]
impl ItemPart for ToolPart {
    /// `CustomDamageItem.damageItem` (`ToolCommons:46–63`): mana pays each point it can; the rest wears the tool.
    fn damage_item(&self, host: &mut dyn ServerHost, event: &mut DamageItemEvent<'_>) -> Flow {
        event.amount = mana_item::tool_damage(
            host,
            event.stack,
            event.entity,
            event.amount,
            self.mana_per_damage,
        );
        Flow::Continue
    }

    /// `inventoryTick` (`MPick:93–96`): twice the wear cost in mana repairs one point of damage.
    fn inventory_tick(&self, host: &mut dyn ServerHost, event: &mut InventoryTickEvent<'_>) {
        let owner = match event.place {
            ItemPlace::PlayerSlot { player, .. } | ItemPlace::PlayerHand { player, .. } => *player,
            _ => return,
        };
        let damaged = event
            .place
            .with_stack(host, |view| {
                if view.damage() > 0 {
                    view.project()
                } else {
                    None
                }
            })
            .flatten();
        let (Some(stack), Some(player)) = (damaged, host.player(owner)) else {
            return;
        };
        let cost = self.mana_per_damage * 2;
        if !mana_item::request_mana_exact_for_tool(
            host,
            &stack,
            Some(event.place),
            player,
            cost,
            true,
        ) {
            return;
        }
        let place = event.place;
        let _ = host.transaction(|host, tx| {
            place.edit(host, tx, |editor| {
                editor.set_damage(editor.damage().saturating_sub(1));
            })
        });
    }

    /// `MPick:62–84` and `MAxe`: place a torch or sapling from the inventory; client avoids predicting a strip when a substitute is carried.
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let word = match self.role {
            Role::Torch => TORCH,
            Role::Sapling => SAPLING,
            Role::Moisten => {
                if let HostSide::Server(host) = host {
                    moisten_once_tilled(host, event);
                }
                return None;
            }
            Role::Plain | Role::Shears => return None,
        };
        match host {
            HostSide::Client(host) => {
                let player = host.local_player()?;
                let entity = player.body(&*host)?.entity();
                if self.ranked_pick
                    && entity.is_shift_key_down(&*host) == Some(true)
                    && pick::stack_rank(event.stack) > 0
                {
                    return None;
                }
                let off_hand_places =
                    LivingRef::new(entity).with_hand_item(&*host, Hand::Off, |view| {
                        host.item_block(view.item()).is_some()
                    }) == Some(true);
                if event.hand == Hand::Main && off_hand_places {
                    return Some(InteractionResult::Pass);
                }
                (!find_substitutes(&*host, player, word).is_empty())
                    .then_some(InteractionResult::Success)
            }
            HostSide::Server(host) => {
                let player = host.player(event.player)?;
                let entity = player.body(&*host)?.entity();
                if self.ranked_pick
                    && entity.is_shift_key_down(&*host) == Some(true)
                    && pick::stack_rank(event.stack) > 0
                {
                    return None;
                }
                let off_hand_places =
                    LivingRef::new(entity).with_hand_item(&*host, Hand::Off, |view| {
                        host.item_block(view.item()).is_some()
                    }) == Some(true);
                if event.hand == Hand::Main && off_hand_places {
                    return Some(InteractionResult::Pass);
                }
                if !place_substitute(host, event, word)? {
                    return None;
                }
                if self.role == Role::Torch
                    && let Some(group) = event.stack.item().id(&*host).map(str::to_owned)
                {
                    player.set_item_cooldown(host, &group, PLACE_COOLDOWN_TICKS);
                }
                Some(InteractionResult::Success)
            }
        }
    }

    /// `ShearsItem` abilities: the template's `minecraft:tool` mines, but vanilla's shears abilities answer for `minecraft:shears` alone.
    fn can_perform_action(
        &self,
        _: &ItemAbilityContext<'_>,
        event: &mut CanPerformActionEvent<'_>,
    ) {
        if self.role == Role::Shears && SHEARS_ABILITIES.contains(&event.ability) {
            event.can_perform = true;
        }
    }
}

/// `VitreousPickaxeItem.onBlockStartBreak` (`Glass:77–86`): glass blocks and panes drop themselves, no Silk Touch needed.
fn drop_glass(level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) {
    let (Some(pick), Some(glass_items)) = (GLASS_PICK.get(), GLASS_ITEMS.get()) else {
        return;
    };
    if event.tool.as_ref().map(ItemStackView::item) != Some(*pick) {
        return;
    }
    let in_tag = |tag: &OnceLock<TagKey>| {
        tag.get()
            .is_some_and(|tag| event.state.is_in_tag(level.tags(), tag.typed()) == Some(true))
    };
    if !in_tag(&GLASS_BLOCKS) && !in_tag(&GLASS_PANES) {
        return;
    }
    let Some(own) = level
        .state_block(event.state)
        .and_then(|id| glass_items.iter().find(|(block, _)| block == id))
        .map(|(_, item)| *item)
    else {
        return;
    };
    if event
        .drops
        .iter()
        .any(|drop| drop.stack().is_some_and(|stack| stack.item() == own))
    {
        return;
    }
    let centre = [
        f64::from(event.pos.x) + 0.5,
        f64::from(event.pos.y) + 0.375,
        f64::from(event.pos.z) + 0.5,
    ];
    event.drops.clear();
    let _ = event.drops.push(ItemDrop::new(
        ItemStack::of(own),
        centre,
        [0.0, 0.2, 0.0],
        10,
    ));
}

/// `ElementiumAxeItem.canApplyAtEnchantingTable`: unlike other axes, it also takes Looting.
struct LootingAxePart;

#[mod_api::sunrise_part]
impl ItemPart for LootingAxePart {
    fn supports_enchantment(
        &self,
        _: &dyn Host,
        event: &mut SupportsEnchantmentEvent<'_>,
    ) -> Option<bool> {
        (event.enchantment == LOOTING).then_some(true)
    }
}

/// `ElementiumPickaxeItem.shouldFilterOut`.
fn filtered_out(disposable: bool, semi_disposable: bool, sneaking: bool) -> bool {
    disposable || (semi_disposable && !sneaking)
}

/// `LootTableMixin.filterDisposables`, for `Hooks::loot_drops`.
pub(crate) fn on_loot_drops(host: &mut dyn ServerHost, event: &mut LootDropsEvent<'_, '_>) {
    let (Some(pick), Some(disposable), Some(semi_disposable)) = (
        ELEMENTIUM_PICK.get(),
        DISPOSABLE.get(),
        SEMI_DISPOSABLE.get(),
    ) else {
        return;
    };
    let context = event.context;
    if context.tool.map(ItemStack::item) != Some(*pick) {
        return;
    }
    let Some(breaker) = context.player.and_then(|uuid| host.player(uuid)) else {
        return;
    };
    let sneaking = breaker
        .body(&*host)
        .and_then(|b| b.entity().is_shift_key_down(&*host))
        == Some(true);
    for index in (0..event.drops.len()).rev() {
        let Some(item) = event.drops.get(index).map(|stack| stack.item()) else {
            continue;
        };
        let in_tag = |tag: &TagKey| item.is_in_tag(host.tags(), tag.typed()) == Some(true);
        if filtered_out(in_tag(disposable), in_tag(semi_disposable), sneaking) {
            event.drops.remove(index);
        }
    }
}

/// `BlockPos.betweenClosed(pos + (0, -12, 0), pos + (1, 12, 1))` without `pos` itself.
fn shovel_column(pos: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    (0..=1)
        .flat_map(move |z| {
            (-12..=12).flat_map(move |y| (0..=1).map(move |x| [pos[0] + x, pos[1] + y, pos[2] + z]))
        })
        .filter(move |cell| *cell != pos)
}

thread_local! {
    static BREAKING_COLUMN: Cell<bool> = const { Cell::new(false) };
}

/// `ToolCommons.recCall`: the column's own breaks must not start columns.
struct ColumnGuard;

impl ColumnGuard {
    fn enter() -> Option<Self> {
        (!BREAKING_COLUMN.replace(true)).then(|| Self)
    }
}

impl Drop for ColumnGuard {
    fn drop(&mut self) {
        BREAKING_COLUMN.set(false);
    }
}

/// A `FallingBlock` the shovel mines faster than a bare hand.
fn starts_column(host: &dyn Host, state: BlockState) -> bool {
    MINEABLE_SHOVEL
        .get()
        .is_some_and(|tag| state.is_in_tag(host.tags(), tag.typed()) == Some(true))
        && host.block_states().block_class(state, BlockClass::Fallable) == Ok(Some(true))
        && state
            .block()
            .id(host)
            .is_some_and(|id| !NOT_FALLING_BLOCKS.contains(&id))
}

/// `ElementiumShovelItem.onBlockStartBreak`, for `Hooks::break_block`.
pub(crate) fn on_break_block(host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) {
    let Some(player) = host.players().acting_player() else {
        return;
    };
    let held = player
        .body(&*host)
        .and_then(|b| host.living(b.entity()))
        .and_then(|living| living.with_hand_item(&*host, Hand::Main, |stack| stack.item()));
    if held.is_none() || held != ELEMENTIUM_SHOVEL.get().copied() {
        return;
    }
    if !starts_column(&*host, event.state) {
        return;
    }
    let (Some(level), Some(_guard)) = (player.level(&*host), ColumnGuard::enter()) else {
        return;
    };
    for cell in shovel_column(event.pos) {
        if !level.is_loaded(&*host, cell) {
            continue;
        }
        let Some(state) = level.block_state(&*host, cell) else {
            continue;
        };
        if state.block() != event.state.block()
            || player
                .destroy_progress(host, level, cell, state)
                .is_none_or(|progress| progress == 0.0)
        {
            continue;
        }
        // The break's own effect skips the breaker, so upstream sends it to them first.
        level.block_break_effect(host, cell, state);
        player.destroy_block(host, cell, false);
    }
}

/// The entity behind a `HurtSource` id, where 0 names none.
fn source_entity(host: &dyn Host, id: i32) -> Option<EntityRef> {
    (id != 0).then(|| host.entity(id.cast_unsigned())).flatten()
}

/// `LootHandler`: every entity's death also rolls the beheading table, whose conditions pick the axe and victim.
pub(crate) fn behead(host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) {
    if !event.recently_hit {
        return;
    }
    let Some(victim) = host.entity(event.entity) else {
        return;
    };
    let killer = host
        .living(victim)
        .and_then(|living| living.kill_credit(&*host))
        .and_then(|credit| host.living(credit))
        .and_then(|living| living.player(&*host));
    let (Some(killer), Some(level), Some(at)) =
        (killer, victim.level(&*host), victim.position(&*host))
    else {
        return;
    };
    if level.game_rule(&*host, "minecraft:mob_drops") == Ok(Some(GameRuleValue::Bool(false))) {
        return;
    }
    let (Ok(table), Ok(damage_type)) = (
        Identifier::parse(BEHEADING_TABLE),
        Identifier::parse(event.source.damage_type),
    ) else {
        return;
    };
    let source = LootDamageSource::new(
        &damage_type,
        source_entity(&*host, event.source.causing),
        source_entity(&*host, event.source.direct),
    );
    match victim.roll_death_loot(host, Some(&table), source, Some(killer)) {
        Ok(heads) => event.drops.extend(
            heads
                .into_iter()
                .map(|head| ItemDrop::new(head, at, [0.0, 0.2, 0.0], DROP_PICKUP_DELAY)),
        ),
        Err(why) => eprintln!("[botania] beheading roll for {}: {why}", event.kind),
    }
}

/// The tools' item Parts, the Vitreous Pickaxe's glass drops and the Elementium Axe's beheading.
pub struct ToolsModule;

impl BotaniaModule for ToolsModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for tool in &TOOLS {
            let key = r.item_key(tool.id);
            match tool.id {
                GLASS_PICK_ID => {
                    let _ = GLASS_PICK.set(key);
                }
                ELEMENTIUM_PICK_ID => {
                    let _ = ELEMENTIUM_PICK.set(key);
                }
                ELEMENTIUM_SHOVEL_ID => {
                    let _ = ELEMENTIUM_SHOVEL.set(key);
                }
                ELEMENTIUM_AXE_ID => r.item_part(key, LootingAxePart),
                _ => {}
            }
            r.item_part(
                key,
                ToolPart {
                    mana_per_damage: tool.mana_per_damage,
                    role: tool.role,
                    ranked_pick: tool.id == pick::ID,
                },
            );
        }
        let glass = ["glass", "tinted_glass", "glass_pane"]
            .map(str::to_owned)
            .into_iter()
            .chain(COLOURS.iter().flat_map(|colour| {
                [
                    format!("{colour}_stained_glass"),
                    format!("{colour}_stained_glass_pane"),
                ]
            }))
            .map(|name| {
                let id = format!("minecraft:{name}");
                let key = r.item_key(&id);
                (id, key)
            })
            .collect();
        let _ = GLASS_ITEMS.set(glass);
        let _ = GLASS_BLOCKS.set(r.tag_key("c:glass_blocks"));
        let _ = GLASS_PANES.set(r.tag_key("c:glass_panes"));
        let _ = DISPOSABLE.set(r.tag_key("botania:disposable"));
        let _ = SEMI_DISPOSABLE.set(r.tag_key("botania:semi_disposable"));
        let _ = MINEABLE_SHOVEL.set(r.tag_key("minecraft:mineable/shovel"));
    }

    fn block_drops(&self, level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) -> Flow {
        drop_glass(level, event);
        Flow::Continue
    }

    fn living_drops(&self, host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) -> Flow {
        // The Guardian's own drop pass rolls the beheading itself, after it has cleared the vanilla drops.
        if event.kind != crate::content::gaia::guardian::ID {
            behead(host, event);
        }
        Flow::Continue
    }

    fn loot_table_load(&self, _: &dyn DataLoadContext, event: &mut LootTableLoadEvent<'_>) {
        widen_shears_loot(event.table);
    }

    fn loot_drops(&self, host: &mut dyn ServerHost, event: &mut LootDropsEvent<'_, '_>) {
        on_loot_drops(host, event);
    }

    fn break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        on_break_block(host, event);
        Flow::Continue
    }
}

// Forge's rule: a stack with `shears_dig` takes whatever vanilla shears take.
fn widen_shears_loot(node: &mut Value) {
    match node {
        Value::String(id) if id == CAN_SHEAR => {
            *node = json!({"type": "minecraft:any_of", "terms": [
                CAN_SHEAR,
                {"type": "neoforge:can_item_perform_ability", "ability": "shears_dig"},
            ]});
        }
        Value::Array(values) => values.iter_mut().for_each(widen_shears_loot),
        Value::Object(fields) => fields.values_mut().for_each(widen_shears_loot),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = include_str!("../../content/s7-tools.toml");
    const ELEMENTIUM_MANIFEST: &str = include_str!("../../content/s8-tools.toml");
    const TERRA_MANIFEST: &str = include_str!("../../content/s10-terra.toml");

    fn manifest_of(id: &str) -> &'static str {
        if id.starts_with("botania:elementium_") {
            ELEMENTIUM_MANIFEST
        } else if id.starts_with("botania:terra_") {
            TERRA_MANIFEST
        } else {
            MANIFEST
        }
    }

    fn authored(manifest: &'static str, path: &str) -> &'static str {
        let (_, body) = manifest
            .split_once(&format!("[authored.\"{path}\"]"))
            .expect(path);
        body.split_once("\n[authored.").map_or(body, |(own, _)| own)
    }

    fn spec(id: &str) -> &'static ToolSpec {
        TOOLS.iter().find(|tool| tool.id == id).expect("a tool")
    }

    #[test]
    fn mana_costs_follow_the_tool_classes() {
        for id in ["pick", "shovel", "axe", "hoe", "sword"] {
            assert_eq!(spec(&format!("botania:manasteel_{id}")).mana_per_damage, 60);
        }
        assert_eq!(spec("botania:manasteel_shears").mana_per_damage, 30);
        assert_eq!(spec(GLASS_PICK_ID).mana_per_damage, 160);
        for id in ["pickaxe", "shovel", "axe", "hoe", "sword"] {
            assert_eq!(
                spec(&format!("botania:elementium_{id}")).mana_per_damage,
                60
            );
        }
        assert_eq!(spec("botania:elementium_shears").mana_per_damage, 30);
    }

    #[test]
    fn each_tool_keeps_its_right_click() {
        let roles: Vec<_> = TOOLS.iter().map(|tool| (tool.id, tool.role)).collect();
        assert!(roles.contains(&("botania:manasteel_pick", Role::Torch)));
        assert!(roles.contains(&("botania:manasteel_axe", Role::Sapling)));
        assert!(roles.contains(&(GLASS_PICK_ID, Role::Torch)));
        assert!(roles.contains(&(ELEMENTIUM_PICK_ID, Role::Torch)));
        assert!(roles.contains(&(ELEMENTIUM_AXE_ID, Role::Sapling)));
        assert!(roles.contains(&("botania:elementium_hoe", Role::Moisten)));
        assert!(roles.contains(&("botania:elementium_shears", Role::Shears)));
        assert!(roles.contains(&("botania:terra_pick", Role::Torch)));
        assert!(roles.contains(&("botania:terra_axe", Role::Torch)));
        assert!(roles.contains(&("botania:terra_sword", Role::Plain)));
        let placing = roles
            .iter()
            .filter(|(_, role)| matches!(role, Role::Torch | Role::Sapling));
        assert_eq!(placing.count(), 7);
    }

    #[test]
    fn the_torch_pattern_matches_upstream() {
        for id in [
            "block.minecraft.torch",
            "block.minecraft.soul_torch",
            "block.minecraft.redstone_torch",
            "block.botania.redstoneTorch",
            "block.mod.torchLarge",
            "torch",
        ] {
            assert!(matches_word(id, TORCH), "{id}");
        }
        for id in [
            "block.minecraft.torchflower",
            "item.minecraft.torchflower_seeds",
            "block.minecraft.wall_torchy",
            "block.minecraft.stone",
            "",
        ] {
            assert!(!matches_word(id, TORCH), "{id}");
        }
    }

    #[test]
    fn standing_torches_map_to_their_wall_blocks() {
        assert_eq!(
            wall_variant("minecraft:torch"),
            Some("minecraft:wall_torch")
        );
        assert_eq!(
            wall_variant("minecraft:soul_torch"),
            Some("minecraft:soul_wall_torch")
        );
        assert_eq!(
            wall_variant("minecraft:redstone_torch"),
            Some("minecraft:redstone_wall_torch")
        );
        assert_eq!(
            wall_variant("minecraft:copper_torch"),
            Some("minecraft:copper_wall_torch")
        );
        assert_eq!(wall_variant("minecraft:oak_sapling"), None);
    }

    #[test]
    fn the_sapling_pattern_matches_upstream() {
        for id in [
            "block.minecraft.oak_sapling",
            "block.minecraft.cherry_sapling",
            "block.mod.oakSapling",
            "block.mod.sapling.red",
        ] {
            assert!(matches_word(id, SAPLING), "{id}");
        }
        for id in [
            "block.minecraft.mangrove_propagule",
            "block.mod.saplings",
            "block.mod.unsapling",
        ] {
            assert!(!matches_word(id, SAPLING), "{id}");
        }
    }

    #[test]
    fn slots_map_to_item_place_numbers() {
        assert_eq!(place_slot(0), Some(0));
        assert_eq!(place_slot(35), Some(35));
        assert_eq!(place_slot(36), Some(100));
        assert_eq!(place_slot(39), Some(103));
        assert_eq!(place_slot(40), Some(-106));
        assert_eq!(place_slot(41), None);
    }

    #[test]
    fn faces_resolve_from_normals() {
        assert_eq!(face_of([0, 1, 0]), Some((Direction::Up, BlockFace::Up)));
        assert_eq!(
            face_of([-1, 0, 0]),
            Some((Direction::West, BlockFace::West))
        );
        assert_eq!(face_of([1, 1, 0]), None);
    }

    #[test]
    fn shears_abilities_are_the_26_3_list() {
        assert_eq!(SHEARS_ABILITIES.len(), 6);
        assert!(SHEARS_ABILITIES.iter().all(|a| a.starts_with("shears_")));
        assert!(!SHEARS_ABILITIES.contains(&"sword_sweep"));
    }

    #[test]
    fn the_manifest_authors_every_tool() {
        for tool in &TOOLS {
            let name = tool.id.trim_start_matches("botania:");
            let manifest = manifest_of(tool.id);
            assert!(
                manifest.contains(&format!(
                    "[authored.\"data/botania/sunrise/item/{name}.json\"]"
                )),
                "{name}"
            );
            let lang = format!("item.botania.{name}");
            assert!(manifest.contains(&format!("\"{lang}\"")), "{lang}");
            assert!(manifest.contains(&format!("\"{name}\"")), "{name}");
        }
    }

    #[test]
    fn the_manifest_carries_the_tier_stats() {
        for stat in [
            "\"minecraft:max_damage\" = 300",
            "\"minecraft:max_damage\" = 238",
            "\"minecraft:max_damage\" = 125",
            "speed = 6.2",
            "speed = 4.8",
            "\"minecraft:enchantable\" = { value = 20 }",
            "\"minecraft:enchantable\" = { value = 10 }",
            "#minecraft:incorrect_for_diamond_tool",
            "#minecraft:incorrect_for_wooden_tool",
            "#botania:manasteel_ingots",
        ] {
            assert!(MANIFEST.contains(stat), "{stat}");
        }
    }

    #[test]
    fn the_glass_tags_and_tool_tags_are_declared() {
        for tag in [
            "minecraft:pickaxes",
            "minecraft:axes",
            "minecraft:shovels",
            "minecraft:hoes",
            "minecraft:swords",
            "minecraft:cluster_max_harvestables",
            "c:tools/shear",
            "botania:mana_using_items",
        ] {
            assert!(MANIFEST.contains(&format!("tag = \"{tag}\"")), "{tag}");
        }
    }

    #[test]
    fn shears_loot_also_takes_any_stack_that_digs_as_shears() {
        let mut table = json!({"pools": [{"entries": [{"condition": {
            "type": "minecraft:any_of",
            "terms": [CAN_SHEAR, "minecraft:tool/can_silk_touch"],
        }}]}]});
        widen_shears_loot(&mut table);
        let terms = &table["pools"][0]["entries"][0]["condition"]["terms"];
        assert_eq!(terms[0]["terms"][0], CAN_SHEAR);
        assert_eq!(terms[0]["terms"][1]["ability"], "shears_dig");
        assert_eq!(terms[1], "minecraft:tool/can_silk_touch");
    }

    #[test]
    fn elementium_tools_carry_the_elementium_tier() {
        for name in ["pickaxe", "shovel", "axe", "hoe", "sword"] {
            let item = authored(
                ELEMENTIUM_MANIFEST,
                &format!("data/botania/sunrise/item/elementium_{name}.json"),
            );
            for stat in [
                "\"minecraft:max_damage\" = 720",
                "\"minecraft:enchantable\" = { value = 20 }",
                "#botania:elementium_ingots",
            ] {
                assert!(item.contains(stat), "{name}: {stat}");
            }
            if name != "sword" {
                assert!(item.contains("speed = 6.2"), "{name}");
                assert!(
                    item.contains("#minecraft:incorrect_for_diamond_tool"),
                    "{name}"
                );
            }
        }
        let shears = authored(
            ELEMENTIUM_MANIFEST,
            "data/botania/sunrise/item/elementium_shears.json",
        );
        assert!(shears.contains("\"minecraft:max_damage\" = 238"));
        assert!(shears.contains("\"botania:elementium_ingot\", \"botania:manasteel_ingot\""));
    }

    #[test]
    fn the_axe_wears_once_a_hit_and_the_sword_draws_pixies() {
        let axe = authored(
            ELEMENTIUM_MANIFEST,
            "data/botania/sunrise/item/elementium_axe.json",
        );
        assert!(axe.contains("item_damage_per_attack = 1"));
        assert!(axe.contains("disable_blocking_for_seconds = 5.0"));
        let sword = authored(
            ELEMENTIUM_MANIFEST,
            "data/botania/sunrise/item/elementium_sword.json",
        );
        for modifier in [
            "id = \"minecraft:base_attack_damage\", amount = 5.0",
            "id = \"minecraft:base_attack_speed\", amount = -2.4",
            "type = \"botania:pixie_spawn_chance\", id = \"botania:pixie_spawn_chance/mainhand\", amount = 0.05",
        ] {
            assert!(sword.contains(modifier), "{modifier}");
        }
    }

    #[test]
    fn the_elementium_tool_and_drop_tags_are_declared() {
        for tag in [
            "minecraft:pickaxes",
            "minecraft:axes",
            "minecraft:shovels",
            "minecraft:hoes",
            "minecraft:swords",
            "minecraft:cluster_max_harvestables",
            "c:tools/shear",
            "botania:mana_using_items",
            "botania:disposable",
            "botania:semi_disposable",
        ] {
            assert!(
                ELEMENTIUM_MANIFEST.contains(&format!("tag = \"{tag}\"")),
                "{tag}"
            );
        }
    }

    #[test]
    fn the_beheading_table_has_the_jar_chances() {
        let table = authored(
            ELEMENTIUM_MANIFEST,
            "data/botania/loot_table/elementium_axe_beheading.json",
        );
        let pools: Vec<_> = table.split("[[authored.").skip(1).collect();
        assert_eq!(pools.len(), 7);
        for (head, chance, per_level) in [
            ("wither_skeleton_skull", "0.1154", "0.0385"),
            ("skeleton_skull", "0.1154", "0.0385"),
            ("zombie_head", "0.0769", "0.0769"),
            ("piglin_head", "0.0769", "0.0769"),
            ("creeper_head", "0.0769", "0.0769"),
            ("player_head", "0.0909", "0.0909"),
        ] {
            let pool = pools
                .iter()
                .find(|pool| pool.contains(&format!("name = \"minecraft:{head}\"")))
                .expect(head);
            assert!(
                pool.contains(&format!("unenchanted_chance = {chance},")),
                "{head}"
            );
            assert!(
                pool.contains(&format!("per_level_above_first = {per_level} ")),
                "{head}"
            );
            assert!(
                pool.contains("items = \"botania:elementium_axe\""),
                "{head}"
            );
        }
        let gaia = pools
            .iter()
            .find(|pool| pool.contains("name = \"botania:gaia_head\""))
            .expect("gaia_head");
        assert!(gaia.contains("\"minecraft:entity_type\" = \"botania:doppleganger\""));
        assert!(gaia.contains("unenchanted_chance = 0.0769,"));
        assert!(gaia.contains("per_level_above_first = 0.0769 "));
    }

    #[test]
    fn the_pick_voids_semi_disposables_only_when_standing() {
        assert!(filtered_out(true, false, false));
        assert!(filtered_out(true, false, true));
        assert!(filtered_out(false, true, false));
        assert!(!filtered_out(false, true, true));
        assert!(!filtered_out(false, false, false));
    }

    #[test]
    fn the_shovel_column_is_two_by_two_and_twelve_each_way() {
        let cells: Vec<_> = shovel_column([10, 60, -5]).collect();
        assert_eq!(cells.len(), 2 * 25 * 2 - 1);
        assert!(!cells.contains(&[10, 60, -5]));
        assert!(cells.contains(&[10, 48, -5]));
        assert!(cells.contains(&[11, 72, -4]));
        assert!(!cells.contains(&[10, 73, -5]));
        assert!(!cells.contains(&[10, 47, -5]));
        assert!(!cells.contains(&[9, 60, -5]));
    }

    #[test]
    fn a_column_break_does_not_start_another() {
        let outer = ColumnGuard::enter().expect("idle");
        assert!(ColumnGuard::enter().is_none());
        assert!(ColumnGuard::enter().is_none());
        drop(outer);
        assert!(ColumnGuard::enter().is_some());
    }
}
