//! Manasteel tools and the Vitreous Pickaxe (docs/slices/s7.md §7; lane s7-tools).
use std::sync::OnceLock;

use mod_api::{
    BlockDropsEvent, BlockFace, BlockPos, CanPerformActionEvent, DamageItemEvent, DataLoadContext,
    Direction, Flow, Hand, Host, HostBlockStates, HostSide, HostTransaction, InteractionResult,
    InventoryTickEvent, ItemAbilityContext, ItemDrop, ItemKey, ItemPart, ItemPlace, ItemStack,
    ItemStackView, LevelHost, LivingRef, LootTableLoadEvent, PlacementContext, PlacementSource,
    Registrar, RegistrationContext, ServerHost, SoundSource, TagKey, UseOnEvent,
    serde_json::{Value, json},
};

use crate::mana_item::{self, ARMOR_SLOTS, OFFHAND_SLOT};
use crate::module::BotaniaModule;

/// `ManasteelPickaxeItem.MANA_PER_DAMAGE` and the other manasteel tools'.
const MANASTEEL_MANA: i32 = 60;
/// `ManasteelShearsItem.MANA_PER_DAMAGE`.
const SHEARS_MANA: i32 = 30;
/// `VitreousPickaxeItem.MANA_PER_DAMAGE`.
const GLASS_MANA: i32 = 160;
/// `MPick:80`: the pick's cooldown after placing a torch.
const PLACE_COOLDOWN_TICKS: i32 = 5;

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
    Shears,
}

struct ToolSpec {
    id: &'static str,
    mana_per_damage: i32,
    role: Role,
}

const TOOLS: [ToolSpec; 7] = [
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
];

/// `botania:glass_pickaxe`, the Vitreous Pickaxe.
const GLASS_PICK_ID: &str = "botania:glass_pickaxe";

static GLASS_PICK: OnceLock<ItemKey> = OnceLock::new();
/// The vanilla glass blocks' item keys by block id (a glass block's item shares its id).
static GLASS_ITEMS: OnceLock<Vec<(String, ItemKey)>> = OnceLock::new();
static GLASS_BLOCKS: OnceLock<TagKey> = OnceLock::new();
static GLASS_PANES: OnceLock<TagKey> = OnceLock::new();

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
    let rotation = player.entity().rotation(&*host).unwrap_or_default();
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

/// A manasteel tool's item Part: mana-paid wear, mana repair and the tool's own right-click.
struct ToolPart {
    mana_per_damage: i32,
    role: Role,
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
            Role::Plain | Role::Shears => return None,
        };
        match host {
            HostSide::Client(host) => {
                let player = host.local_player()?;
                let off_hand_places =
                    LivingRef::new(player.entity()).with_hand_item(&*host, Hand::Off, |view| {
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
                let off_hand_places =
                    LivingRef::new(player.entity()).with_hand_item(&*host, Hand::Off, |view| {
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

/// The seven tools' item Parts and the Vitreous Pickaxe's glass drops.
pub struct ToolsModule;

impl BotaniaModule for ToolsModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for tool in &TOOLS {
            let key = r.item_key(tool.id);
            if tool.id == GLASS_PICK_ID {
                let _ = GLASS_PICK.set(key);
            }
            r.item_part(
                key,
                ToolPart {
                    mana_per_damage: tool.mana_per_damage,
                    role: tool.role,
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
    }

    fn block_drops(&self, level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) -> Flow {
        drop_glass(level, event);
        Flow::Continue
    }

    fn loot_table_load(&self, _: &dyn DataLoadContext, event: &mut LootTableLoadEvent<'_>) {
        widen_shears_loot(event.table);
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
    }

    #[test]
    fn only_the_pick_and_axe_place_things() {
        let roles: Vec<_> = TOOLS.iter().map(|tool| (tool.id, tool.role)).collect();
        assert!(roles.contains(&("botania:manasteel_pick", Role::Torch)));
        assert!(roles.contains(&("botania:manasteel_axe", Role::Sapling)));
        assert!(roles.contains(&(GLASS_PICK_ID, Role::Torch)));
        assert_eq!(
            roles
                .iter()
                .filter(|(_, role)| *role == Role::Shears)
                .count(),
            1
        );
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
            assert!(
                MANIFEST.contains(&format!(
                    "[authored.\"data/botania/sunrise/item/{name}.json\"]"
                )),
                "{name}"
            );
            let lang = format!("item.botania.{name}");
            assert!(MANIFEST.contains(&format!("\"{lang}\"")), "{lang}");
            assert!(MANIFEST.contains(&format!("\"{name}\"")), "{name}");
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
}
