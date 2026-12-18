//! Terra Shatterer ranks, area mining and tipping (docs/slices/s10.md §7.3; lane s10-terra-pick).
use std::cell::Cell;
use std::sync::OnceLock;

use mod_api::{
    BreakBlockEvent, ClientHost, Component, ComponentType, ComponentTypesEvent, Compound, Flow,
    Hand, Host, HostBlockStates, HostSide, HostTransaction, InteractionResult, InventoryTickEvent,
    ItemKey, ItemModelPropertyEvent, ItemPart, ItemPlace, ItemStack, ItemStackView, LevelRef,
    LivingRef, LootDropsEvent, PlayerRef, Registrar, RegistrationContext, ServerHost,
    ShouldCauseReequipAnimationEvent, SoundSource, Tag, TagKey, Text, TooltipComponent,
    TooltipEvent, TooltipImageEvent, UseItemEvent, UseOnEvent, text::TextStyle,
};

use crate::content::flowers::generating::rosa_arcana::read_enchantments;
use crate::content::mana_items::ManaBarTooltip;
use crate::content::relics::{loki_ring, rings};
use crate::mana_item;
use crate::module::BotaniaModule;
use crate::state::{key, whole_number};

pub const ID: &str = "botania:terra_pick";
pub const COMPONENT: &str = "botania:terra_pick";
pub const ENABLED_PROPERTY: &str = "botania:enabled";
pub const TIPPED_PROPERTY: &str = "botania:tipped";
pub const MODE_SOUND: &str = "botania:terra_pick_mode";

/// `TerraShattererItem.LEVELS`: the mana each rank starts at.
pub const LEVELS: [i32; 6] = [0, 10_000, 1_000_000, 10_000_000, 100_000_000, 1_000_000_000];
/// `TerraShattererItem.CREATIVE_MANA`: the mana of the creative tab's stacks.
pub const CREATIVE_MANA: [i32; 6] = [
    9_999,
    999_999,
    9_999_999,
    99_999_999,
    999_999_999,
    2_147_483_646,
];

const KEY_ENABLED: &str = "enabled";
const KEY_TIPPED: &str = "tipped";
const RANK_LINE: &str = "botaniamisc.toolRank";
const GET_A_LIFE_LINE: &str = "botaniamisc.getALife";
const RARITY: &str = "minecraft:rarity";
const ENCHANTMENTS: &str = "minecraft:enchantments";
const REACH: f64 = 5.0;
/// `swinging` lasts this many ticks of `attackStrengthTicker` after an arm swing (the engine exposes no swinging flag).
const SWING_TICKS: i32 = 6;

/// The saved `enabled` and `tipped` flags (the mana lives in `botania:mana_item`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PickState {
    pub enabled: bool,
    pub tipped: bool,
}

/// The `botania:terra_pick` data component.
pub struct PickComponent;

impl Component for PickComponent {
    type Value = PickState;

    fn id(&self) -> &str {
        COMPONENT
    }

    fn decode(&self, value: &Tag) -> Option<PickState> {
        let Tag::Compound(nbt) = value else {
            return None;
        };
        let flag = |name: &str| {
            nbt.get(&key(name))
                .and_then(whole_number)
                .is_some_and(|v| v != 0)
        };
        Some(PickState {
            enabled: flag(KEY_ENABLED),
            tipped: flag(KEY_TIPPED),
        })
    }

    fn encode(&self, value: PickState) -> Tag {
        let mut nbt = Compound::new();
        if value.enabled {
            nbt.insert(key(KEY_ENABLED), Tag::Byte(1));
        }
        if value.tipped {
            nbt.insert(key(KEY_TIPPED), Tag::Byte(1));
        }
        Tag::Compound(nbt)
    }
}

/// `TerraShattererItem.getLevel`: the highest rank whose threshold the mana reaches.
#[must_use]
pub fn rank(mana: i32) -> usize {
    (1..LEVELS.len())
        .rev()
        .find(|&i| mana >= LEVELS[i])
        .unwrap_or(0)
}

/// `getRarity`: the rank, one higher when enchanted, picks the colour.
#[must_use]
pub fn rarity(rank: usize, enchanted: bool) -> &'static str {
    match rank + usize::from(enchanted) {
        5.. => "epic",
        3.. => "rare",
        _ => "uncommon",
    }
}

/// `getTooltipImage`: mana over the next rank's threshold (the last rank over its own).
#[must_use]
pub fn bar_fraction(mana: i32) -> f32 {
    if mana == 0 {
        return 0.0;
    }
    let next = LEVELS[(rank(mana) + 1).min(LEVELS.len() - 1)];
    mana as f32 / next as f32
}

/// `inventoryTick`'s drain test: `player.swinging`, read from the ticks since the last swing.
#[must_use]
pub fn swinging(attack_strength_ticker: Option<i32>) -> bool {
    attack_strength_ticker.is_some_and(|ticks| ticks < SWING_TICKS)
}

/// The use passes to other handlers while the other hand holds something (main hand only) or while sneaking at rank above D.
#[must_use]
pub fn passes_use(hand: Hand, off_hand_filled: bool, sneaking: bool, rank: usize) -> bool {
    (hand == Hand::Main && off_hand_filled) || (sneaking && rank > 0)
}

/// `use`: sneaking toggles the ability at rank C and above, unless the off hand is filled and a block is in reach.
#[must_use]
pub fn toggles(
    hand: Hand,
    off_hand_filled: bool,
    block_in_reach: bool,
    sneaking: bool,
    rank: usize,
) -> bool {
    sneaking && rank > 0 && !(hand == Hand::Main && off_hand_filled && block_in_reach)
}

/// The corners of the area `breakOtherBlock` breaks around the origin, as offsets; none below level 1.
#[must_use]
pub fn area(level: usize, thor: bool, face: [i32; 3]) -> Option<([i32; 3], [i32; 3])> {
    let range = i32::try_from(level.checked_sub(1)?).ok()?;
    let range_y = range.max(1);
    let spans = |axis: usize, lo: i32, hi: i32| {
        if thor || face[axis] == 0 {
            (lo, hi)
        } else {
            (0, 0)
        }
    };
    let (x0, x1) = spans(0, -range, range);
    let (y0, y1) = spans(1, -1, range_y * 2 - 1);
    let (z0, z1) = spans(2, -range, range);
    Some(([x0, y0, z0], [x1, y1, z1]))
}

/// Every cell of [`area`] around `origin` but the origin itself.
#[must_use]
pub fn cells(origin: [i32; 3], level: usize, thor: bool, face: [i32; 3]) -> Vec<[i32; 3]> {
    let Some((start, end)) = area(level, thor, face) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for x in start[0]..=end[0] {
        for y in start[1]..=end[1] {
            for z in start[2]..=end[2] {
                if [x, y, z] != [0, 0, 0] {
                    out.push([origin[0] + x, origin[1] + y, origin[2] + z]);
                }
            }
        }
    }
    out
}

/// The block predicate of `breakOtherBlock`: harvestable by this tool and quick, or a shovel or hoe block.
#[must_use]
pub fn breakable(
    requires_tool: bool,
    correct_tool: bool,
    speed: f32,
    shovel: bool,
    hoe: bool,
) -> bool {
    (!requires_tool || correct_tool) && (speed > 1.0 || shovel || hoe)
}

/// The elementium pick's rule, kept by a tipped Shatterer: disposables always go, semi-disposables unless sneaking.
#[must_use]
pub fn voids(disposable: bool, semi_disposable: bool, sneaking: bool) -> bool {
    disposable || (semi_disposable && !sneaking)
}

fn rank_name(rank: usize) -> String {
    format!("botania.rank{rank}")
}

/// `/botania info` readout for a Terra Shatterer: mana, rank, enabled, tipped.
#[must_use]
pub fn readout(stack: &ItemStackView<'_>) -> String {
    let mana = mana_item::read_view(stack).mana;
    let state = stack.get(&PickComponent).unwrap_or_default();
    format!(
        "Terra Shatterer: mana {mana}, rank {}, enabled {}, tipped {}",
        ["D", "C", "B", "A", "S", "SS"][rank(mana)],
        state.enabled,
        state.tipped,
    )
}

/// The stack's rank, for the manasteel torch use that yields to a sneaking ranked pick.
#[must_use]
pub fn stack_rank(stack: &ItemStack) -> usize {
    read(stack).1
}

/// The stack's saved state and rank.
fn read(stack: &ItemStack) -> (PickState, usize) {
    (
        stack.get(&PickComponent).unwrap_or_default(),
        rank(mana_item::read(stack).mana),
    )
}

fn is_enchanted(stack: &ItemStack) -> bool {
    stack
        .components()
        .is_some_and(|components| !read_enchantments(components.as_nbt(), ENCHANTMENTS).is_empty())
}

struct RarityComponent;

impl Component for RarityComponent {
    type Value = String;

    fn id(&self) -> &str {
        RARITY
    }

    fn decode(&self, value: &Tag) -> Option<String> {
        match value {
            Tag::String(name) => name.to_string().ok(),
            _ => None,
        }
    }

    fn encode(&self, value: String) -> Tag {
        Tag::String(value.as_str().into())
    }
}

fn owner_of(place: &ItemPlace) -> Option<u128> {
    match place {
        ItemPlace::PlayerSlot { player, .. } | ItemPlace::PlayerHand { player, .. } => {
            Some(*player)
        }
        _ => None,
    }
}

fn off_hand_filled(host: &dyn Host, player: PlayerRef) -> bool {
    let Some(body) = player.body(host) else {
        return false;
    };
    LivingRef::new(body.entity())
        .with_hand_item(host, Hand::Off, |_| ())
        .is_some()
}

fn block_in_reach(host: &dyn Host, player: PlayerRef) -> bool {
    player
        .body(host)
        .and_then(|b| b.entity().pick(host, REACH, false))
        .is_some_and(|hit| !hit.miss)
}

struct PickPart;

#[mod_api::sunrise_part]
impl ItemPart for PickPart {
    /// `use` (`Pick:107–123`): a sneaking use at rank C or above flips the ability.
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        let (_, rank) = read(event.stack);
        match host {
            HostSide::Server(host) => {
                let player = host.player(event.player)?;
                let entity = player.body(&*host)?.entity();
                let sneaking = entity.is_shift_key_down(&*host) == Some(true);
                if !toggles(
                    event.hand,
                    off_hand_filled(&*host, player),
                    block_in_reach(&*host, player),
                    sneaking,
                    rank,
                ) {
                    return Some(InteractionResult::Pass);
                }
                let mut stack = event.stack.clone();
                let mut state = stack.get(&PickComponent).unwrap_or_default();
                state.enabled = !state.enabled;
                if stack.set(&PickComponent, state).is_ok() {
                    let _ = LivingRef::new(entity).set_hand_item(host, event.hand, Some(stack));
                }
                let at = entity.position(&*host)?;
                player.level(&*host)?.play_sound(
                    host,
                    MODE_SOUND,
                    at,
                    SoundSource::Players,
                    1.0,
                    1.0,
                    None,
                );
                Some(InteractionResult::SuccessServer)
            }
            HostSide::Client(host) => {
                let player = host.player(event.player)?;
                let entity = player.body(host)?.entity();
                let sneaking = entity.is_shift_key_down(host) == Some(true);
                let toggled = toggles(
                    event.hand,
                    off_hand_filled(host, player),
                    block_in_reach(host, player),
                    sneaking,
                    rank,
                );
                Some(if toggled {
                    InteractionResult::Success
                } else {
                    InteractionResult::Pass
                })
            }
        }
    }

    /// `useOn` (`Pick:129–140`): pass in the two cases, else the manasteel torch placement answers.
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let (_, rank) = read(event.stack);
        let (filled, sneaking) = match host {
            HostSide::Server(host) => {
                let player = host.player(event.player)?;
                (
                    off_hand_filled(&*host, player),
                    player
                        .body(&*host)
                        .and_then(|b| b.entity().is_shift_key_down(&*host))
                        == Some(true),
                )
            }
            HostSide::Client(host) => {
                let player = host.player(event.player)?;
                (
                    off_hand_filled(host, player),
                    player
                        .body(host)
                        .and_then(|b| b.entity().is_shift_key_down(host))
                        == Some(true),
                )
            }
        };
        passes_use(event.hand, filled, sneaking, rank).then_some(InteractionResult::Pass)
    }

    /// `inventoryTick` (`Pick:143–160`): rank D switches the ability off, otherwise it drains mana but not while swinging.
    fn inventory_tick(&self, host: &mut dyn ServerHost, event: &mut InventoryTickEvent<'_>) {
        let place = event.place;
        let Some(stack) = place.with_stack(host, |view| view.project()).flatten() else {
            return;
        };
        let (state, rank) = read(&stack);
        let want = rarity(rank, is_enchanted(&stack));
        let held = stack
            .get(&RarityComponent)
            .unwrap_or_else(|| "uncommon".to_owned());
        let owner = owner_of(place).and_then(|uuid| host.player(uuid));
        let drains = state.enabled
            && rank > 0
            && owner.is_some_and(|player| !swinging(player.attack_strength_ticker(&*host)));
        let disables = state.enabled && rank == 0;
        if !drains && !disables && held == want {
            return;
        }
        let item = mana_item::mana_item(ID);
        let _ = host.transaction(|host, tx| {
            place.edit(host, tx, |editor| {
                if disables {
                    let _ = editor.set(
                        &PickComponent,
                        PickState {
                            enabled: false,
                            ..state
                        },
                    );
                }
                if drains && let Some(item) = item {
                    let mut data = editor
                        .get(&mana_item::ManaItemComponent)
                        .unwrap_or_default();
                    item.add_mana(&mut data, 1, -i32::try_from(rank).unwrap_or(0));
                    let _ = editor.set(&mana_item::ManaItemComponent, data);
                }
                if held != want {
                    let _ = editor.set(&RarityComponent, want.to_owned());
                }
            })
        });
    }

    fn should_cause_reequip_animation(
        &self,
        _: &dyn ClientHost,
        event: &mut ShouldCauseReequipAnimationEvent<'_>,
    ) {
        let enabled = |stack: &ItemStack| stack.get(&PickComponent).unwrap_or_default().enabled;
        event.reequip =
            event.old.item() != event.stack.item() || enabled(event.old) != enabled(event.stack);
    }

    fn tooltip(&self, _: &dyn ClientHost, event: &mut TooltipEvent<'_, '_>) {
        let (_, rank) = read(event.stack);
        let mana = mana_item::read(event.stack).mana;
        let name = Text::translate(rank_name(rank), Vec::new());
        let _ = event
            .lines
            .push((Text::translate(RANK_LINE, vec![name]), u32::MAX));
        if mana == i32::MAX {
            let mut style = TextStyle::default();
            style.color = Some("red".into());
            let line = Text::translate(GET_A_LIFE_LINE, Vec::new()).with_style(style);
            let _ = event.lines.push((line, u32::MAX));
        }
    }

    fn tooltip_image(
        &self,
        _: &dyn ClientHost,
        event: &mut TooltipImageEvent<'_>,
    ) -> Option<TooltipComponent> {
        Some(TooltipComponent::custom(ManaBarTooltip {
            fraction: bar_fraction(mana_item::read(event.stack).mana),
        }))
    }
}

struct Keys {
    pick: ItemKey,
    disposable: TagKey,
    semi_disposable: TagKey,
    shovel: TagKey,
    hoe: TagKey,
}

static KEYS: OnceLock<Keys> = OnceLock::new();

thread_local! {
    static BREAKING_AREA: Cell<bool> = const { Cell::new(false) };
}

/// `ToolCommons.recCall`: the area's own breaks must not start areas.
struct AreaGuard;

impl AreaGuard {
    fn enter() -> Option<Self> {
        if BREAKING_AREA.replace(true) {
            None
        } else {
            Some(Self)
        }
    }
}

impl Drop for AreaGuard {
    fn drop(&mut self) {
        BREAKING_AREA.set(false);
    }
}

fn in_tag(host: &dyn Host, state: mod_api::BlockState, tag: &TagKey) -> bool {
    state.is_in_tag(host.tags(), tag.typed()) == Some(true)
}

fn tool_accepts(
    host: &dyn ServerHost,
    keys: &Keys,
    level: LevelRef,
    tool: &ItemStack,
    pos: [i32; 3],
    state: mod_api::BlockState,
) -> bool {
    let states = host.block_states();
    if states.is_air(state) != Some(false) {
        return false;
    }
    let speed = level
        .block_break_speed(host, pos, Some(tool))
        .unwrap_or(0.0);
    breakable(
        states.requires_correct_tool(state) == Some(true),
        states.is_correct_tool_for_drops(tool, state) == Some(true),
        speed,
        in_tag(host, state, &keys.shovel),
        in_tag(host, state, &keys.hoe),
    )
}

/// `breakOtherBlock` (`Pick:186–234`): the area around `origin` for the face the ray entered.
fn break_area(
    host: &mut dyn ServerHost,
    keys: &Keys,
    player: PlayerRef,
    level: LevelRef,
    tool: &ItemStack,
    origin: [i32; 3],
    face: [i32; 3],
) {
    let (state, rank) = read(tool);
    if !state.enabled {
        return;
    }
    let Some(centre) = level.block_state(&*host, origin) else {
        return;
    };
    if !tool_accepts(&*host, keys, level, tool, origin, centre) {
        return;
    }
    let thor = rings::has_thor(&*host, player);
    for cell in cells(origin, rank + usize::from(thor), thor, face) {
        if !level.is_loaded(&*host, cell) {
            continue;
        }
        let Some(target) = level.block_state(&*host, cell) else {
            continue;
        };
        if player
            .destroy_progress(host, level, cell, target)
            .is_none_or(|progress| progress == 0.0)
            || !tool_accepts(&*host, keys, level, tool, cell, target)
        {
            continue;
        }
        level.block_break_effect(host, cell, target);
        player.destroy_block(host, cell, false);
    }
}

fn face_normal(face: mod_api::BlockFace) -> [i32; 3] {
    use mod_api::BlockFace::{Down, East, North, South, Up, West};
    match face {
        Down => [0, -1, 0],
        Up => [0, 1, 0],
        North => [0, 0, -1],
        South => [0, 0, 1],
        West => [-1, 0, 0],
        East => [1, 0, 0],
        _ => [0, 0, 0],
    }
}

/// `onBlockStartBreak` (`Pick:174–184`), for `Hooks::break_block`: the area, then every Loki cursor when sneaking.
fn on_break_block(host: &mut dyn ServerHost, event: &BreakBlockEvent<'_>) {
    let Some(keys) = KEYS.get() else {
        return;
    };
    let Some(player) = host.players().acting_player() else {
        return;
    };
    let Some(body) = player.body(&*host) else {
        return;
    };
    let entity = body.entity();
    let held = host.living(entity).and_then(|living| {
        living.with_hand_item(&*host, Hand::Main, |view| (view.item(), view.project()))
    });
    let Some((item, Some(tool))) = held else {
        return;
    };
    if item != keys.pick {
        return;
    }
    let (Some(level), Some(_guard)) = (player.level(&*host), AreaGuard::enter()) else {
        return;
    };
    let Some(hit) = entity.pick(&*host, 10.0, false).filter(|hit| !hit.miss) else {
        return;
    };
    break_area(
        host,
        keys,
        player,
        level,
        &tool,
        event.pos,
        face_normal(hit.face),
    );
    if entity.is_shift_key_down(&*host) == Some(true) {
        loki_ring::break_on_all_cursors(host, player, event.pos, &ItemStackView::from_stack(&tool));
    }
}

pub struct PickModule;

impl BotaniaModule for PickModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let pick = r.item_key(ID);
        let _ = KEYS.set(Keys {
            pick,
            disposable: r.tag_key("botania:disposable"),
            semi_disposable: r.tag_key("botania:semi_disposable"),
            shovel: r.tag_key("minecraft:mineable/shovel"),
            hoe: r.tag_key("minecraft:mineable/hoe"),
        });
        r.item_part(pick, PickPart);
    }

    fn component_types(&self, _: &RegistrationContext, event: &mut ComponentTypesEvent<'_>) {
        event.register(ComponentType::new(COMPONENT));
    }

    fn item_model_property(&self, _: &dyn ClientHost, event: &mut ItemModelPropertyEvent<'_>) {
        let state = event.stack.get(&PickComponent);
        match event.property {
            ENABLED_PROPERTY => event.value = state.is_some_and(|state| state.enabled),
            TIPPED_PROPERTY => event.value = state.is_some_and(|state| state.tipped),
            _ => {}
        }
    }

    fn break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        on_break_block(host, event);
        Flow::Continue
    }

    /// A tipped Shatterer voids what the elementium pickaxe voids.
    fn loot_drops(&self, host: &mut dyn ServerHost, event: &mut LootDropsEvent<'_, '_>) {
        let Some(keys) = KEYS.get() else {
            return;
        };
        let context = event.context;
        let tipped = context.tool.is_some_and(|tool| {
            tool.item() == keys.pick && tool.get(&PickComponent).is_some_and(|state| state.tipped)
        });
        if !tipped {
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
            let tagged = |tag: &TagKey| item.is_in_tag(host.tags(), tag.typed()) == Some(true);
            if voids(
                tagged(&keys.disposable),
                tagged(&keys.semi_disposable),
                sneaking,
            ) {
                event.drops.remove(index);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_start_at_each_threshold() {
        assert_eq!(rank(0), 0);
        assert_eq!(rank(9_999), 0);
        assert_eq!(rank(10_000), 1);
        assert_eq!(rank(999_999), 1);
        assert_eq!(rank(1_000_000), 2);
        assert_eq!(rank(9_999_999), 2);
        assert_eq!(rank(10_000_000), 3);
        assert_eq!(rank(100_000_000), 4);
        assert_eq!(rank(999_999_999), 4);
        assert_eq!(rank(1_000_000_000), 5);
        assert_eq!(rank(i32::MAX), 5);
    }

    #[test]
    fn creative_stacks_sit_one_below_the_next_rank() {
        let ranks: Vec<usize> = CREATIVE_MANA.iter().map(|&mana| rank(mana)).collect();
        assert_eq!(ranks, [0, 1, 2, 3, 4, 5]);
        assert_eq!(rank(CREATIVE_MANA[0] + 1), 1);
    }

    #[test]
    fn rarity_follows_rank_and_enchantment() {
        assert_eq!(rarity(0, false), "uncommon");
        assert_eq!(rarity(1, false), "uncommon");
        assert_eq!(rarity(2, false), "uncommon");
        assert_eq!(rarity(2, true), "rare");
        assert_eq!(rarity(3, false), "rare");
        assert_eq!(rarity(4, false), "rare");
        assert_eq!(rarity(4, true), "epic");
        assert_eq!(rarity(5, false), "epic");
    }

    #[test]
    fn the_bar_fills_toward_the_next_rank() {
        assert_eq!(bar_fraction(0), 0.0);
        assert_eq!(bar_fraction(5_000), 0.5);
        assert_eq!(bar_fraction(10_000), 0.01);
        assert_eq!(bar_fraction(500_000), 0.5);
        assert_eq!(bar_fraction(1_000_000_000), 1.0);
    }

    #[test]
    fn a_swing_lasts_six_ticks() {
        assert!(swinging(Some(0)));
        assert!(swinging(Some(5)));
        assert!(!swinging(Some(6)));
        assert!(!swinging(None));
    }

    #[test]
    fn use_passes_for_a_filled_off_hand_or_a_sneaking_ranked_pick() {
        assert!(passes_use(Hand::Main, true, false, 0));
        assert!(!passes_use(Hand::Off, true, false, 3));
        assert!(passes_use(Hand::Off, false, true, 1));
        assert!(!passes_use(Hand::Off, false, true, 0));
        assert!(!passes_use(Hand::Main, false, false, 5));
    }

    #[test]
    fn only_a_sneaking_ranked_pick_toggles() {
        assert!(toggles(Hand::Main, false, true, true, 1));
        assert!(!toggles(Hand::Main, false, true, false, 1));
        assert!(!toggles(Hand::Main, false, true, true, 0));
        assert!(!toggles(Hand::Main, true, true, true, 3));
        assert!(toggles(Hand::Main, true, false, true, 3));
        assert!(toggles(Hand::Off, true, true, true, 3));
    }

    fn count(level: usize, thor: bool, face: [i32; 3]) -> usize {
        cells([0, 64, 0], level, thor, face).len() + 1
    }

    const UP: [i32; 3] = [0, 1, 0];
    const NORTH: [i32; 3] = [0, 0, -1];
    const EAST: [i32; 3] = [1, 0, 0];

    #[test]
    fn rank_c_breaks_a_column_through_a_side_face_only() {
        assert_eq!(count(1, false, UP), 1);
        assert_eq!(count(1, false, NORTH), 3);
        assert_eq!(count(1, false, EAST), 3);
    }

    #[test]
    fn rank_b_breaks_a_three_by_three_by_one_slab() {
        assert_eq!(count(2, false, UP), 9);
        assert_eq!(count(2, false, NORTH), 9);
        assert_eq!(area(2, false, UP), Some(([-1, 0, -1], [1, 0, 1])));
        assert_eq!(area(2, false, NORTH), Some(([-1, -1, 0], [1, 1, 0])));
    }

    #[test]
    fn higher_ranks_widen_the_slab() {
        assert_eq!(count(3, false, UP), 25);
        assert_eq!(count(4, false, UP), 49);
        assert_eq!(count(5, false, UP), 81);
        assert_eq!(count(6, false, UP), 121);
        assert_eq!(count(3, false, NORTH), 25);
        assert_eq!(area(3, false, NORTH), Some(([-2, -1, 0], [2, 3, 0])));
    }

    #[test]
    fn thor_makes_the_full_cube_one_level_up() {
        assert_eq!(area(2, true, UP), Some(([-1, -1, -1], [1, 1, 1])));
        assert_eq!(count(2, true, UP), 27);
        assert_eq!(count(2, true, NORTH), 27);
        assert_eq!(count(1, true, UP), 3);
        assert_eq!(area(4, true, EAST), Some(([-3, -1, -3], [3, 5, 3])));
        assert_eq!(count(4, true, EAST), 7 * 7 * 7);
    }

    #[test]
    fn there_is_no_area_without_a_level() {
        assert_eq!(area(0, false, UP), None);
        assert!(cells([0, 0, 0], 0, true, UP).is_empty());
    }

    #[test]
    fn cells_are_offset_from_the_origin_and_skip_it() {
        let cells = cells([10, 70, -5], 2, false, UP);
        assert_eq!(cells.len(), 8);
        assert!(!cells.contains(&[10, 70, -5]));
        assert!(cells.contains(&[9, 70, -6]));
        assert!(cells.contains(&[11, 70, -4]));
        assert!(cells.iter().all(|cell| cell[1] == 70));
    }

    #[test]
    fn a_block_needs_the_right_tool_and_speed_or_a_dig_tag() {
        assert!(breakable(true, true, 9.0, false, false));
        assert!(!breakable(true, false, 9.0, false, false));
        assert!(breakable(false, false, 9.0, false, false));
        assert!(!breakable(false, false, 1.0, false, false));
        assert!(breakable(false, false, 1.0, true, false));
        assert!(breakable(false, false, 1.0, false, true));
        assert!(!breakable(true, false, 1.0, true, true));
    }

    #[test]
    fn a_tipped_pick_voids_like_the_elementium_one() {
        assert!(voids(true, false, true));
        assert!(voids(false, true, false));
        assert!(!voids(false, true, true));
        assert!(!voids(false, false, false));
    }

    #[test]
    fn the_state_survives_the_codec() {
        for state in [
            PickState::default(),
            PickState {
                enabled: true,
                tipped: false,
            },
            PickState {
                enabled: false,
                tipped: true,
            },
            PickState {
                enabled: true,
                tipped: true,
            },
        ] {
            assert_eq!(
                PickComponent.decode(&PickComponent.encode(state)),
                Some(state)
            );
        }
    }

    #[test]
    fn default_state_writes_an_empty_compound_and_flags_read_any_nonzero_number() {
        assert_eq!(
            PickComponent.encode(PickState::default()),
            Tag::Compound(Compound::new())
        );
        let mut nbt = Compound::new();
        nbt.insert(key(KEY_ENABLED), Tag::Int(3));
        assert_eq!(
            PickComponent.decode(&Tag::Compound(nbt)),
            Some(PickState {
                enabled: true,
                tipped: false
            })
        );
        assert_eq!(PickComponent.decode(&Tag::Int(1)), None);
    }

    #[test]
    fn the_mana_item_takes_pool_mana_and_never_gives_it_back() {
        let item = mana_item::mana_item(ID).expect("the Shatterer is a mana item");
        let mut data = mana_item::ManaData::default();
        assert_eq!(item.max_mana(&data, 1), i32::MAX);
        item.add_mana(&mut data, 1, 50_000);
        assert_eq!(item.mana(&data, 1), 50_000);
        item.add_mana(&mut data, 1, -50_001);
        assert_eq!(item.mana(&data, 1), 0);
        assert!(item.can_receive_from_pool(&data));
        assert!(!item.can_export_to_pool(&data));
    }

    #[test]
    fn the_drain_cannot_push_mana_below_zero_and_rank_follows_it() {
        let item = mana_item::mana_item(ID).unwrap();
        let mut data = mana_item::ManaData {
            mana: 10_001,
            ..Default::default()
        };
        assert_eq!(rank(item.mana(&data, 1)), 1);
        item.add_mana(&mut data, 1, -2);
        assert_eq!(rank(item.mana(&data, 1)), 0);
    }

    #[test]
    fn the_face_normals_match_the_directions() {
        use mod_api::BlockFace::{Down, East, North, South, Up, West};
        assert_eq!(face_normal(Down), [0, -1, 0]);
        assert_eq!(face_normal(Up), [0, 1, 0]);
        assert_eq!(face_normal(North), [0, 0, -1]);
        assert_eq!(face_normal(South), [0, 0, 1]);
        assert_eq!(face_normal(West), [-1, 0, 0]);
        assert_eq!(face_normal(East), [1, 0, 0]);
    }

    #[test]
    fn an_area_does_not_start_another() {
        let outer = AreaGuard::enter().expect("the first area starts");
        assert!(AreaGuard::enter().is_none());
        drop(outer);
        assert!(AreaGuard::enter().is_some());
    }

    #[test]
    fn rank_names_are_the_lang_keys() {
        assert_eq!(rank_name(0), "botania.rank0");
        assert_eq!(rank_name(5), "botania.rank5");
    }
}
