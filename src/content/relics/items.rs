//! Eye of the Flügel, Fruit of Grisaia and Dice of Fate (docs/slices/s10.md §5.5–5.7; lane s10-relic-items).
use std::sync::OnceLock;

use mod_api::text::{TextContent, TextStyle};
use mod_api::{
    ClientHost, Component, Compound, Hand, Host, HostSide, InteractionResult, ItemKey, ItemPart,
    ItemStack, LivingEntityUseItemFinishEvent, LivingRef, OnUseTickEvent, PlayerRef, Registrar,
    RegistrationContext, ServerHost, SoundSource, Tag, Text, TooltipEvent, UseAnimation,
    UseAnimationEvent, UseDurationEvent, UseItemEvent, UseOnEvent,
};

use super::relic;
use crate::content::particles::{WISP, WispData, math_random};
use crate::mana_item;
use crate::module::BotaniaModule;
use crate::state::key;

const KEY_TARGET_PREFIX: &str = "target_";

const EYE_BIND_SOUND: &str = "botania:flugel_eye_bind";
const EYE_TELEPORT_SOUND: &str = "botania:flugel_eye_teleport";
const DICE_SOUND: &str = "botania:dice_of_fate";
const TELEPORT_EVENT: &str = "minecraft:teleport";
const EAT_EVENT: &str = "minecraft:eat";

/// `EyeOfTheFlugelItem.getUseDuration`.
pub const EYE_USE_TICKS: i32 = 40;
/// `EyeOfTheFlugelItem.finishUsingItem`: mana per block of distance.
pub const EYE_MANA_PER_BLOCK: f32 = 10.0;
/// `FruitOfGrisaiaItem.getUseDuration`.
pub const FRUIT_USE_TICKS: i32 = 32;
/// `FruitOfGrisaiaItem.onUseTick`: mana drawn on every use tick.
pub const FRUIT_MANA: i32 = 500;
/// The remaining-use period at which the fruit feeds.
pub const FRUIT_FEED_PERIOD: i32 = 5;
/// `FoodData.eat(2, 2.4F)`.
pub const FRUIT_NUTRITION: i32 = 2;
pub const FRUIT_SATURATION: f32 = 2.4;
/// The remaining use a still-hungry eater is set back to.
pub const FRUIT_RESET_TICKS: i32 = 20;
/// `FruitOfGrisaiaItem.isBoot`: the name that turns eating into drinking.
const BOOT_NAME: &str = "das boot";

/// Upstream's `ItemNBTHelper.getString`-free `inventory.items` size plus the offhand, as the mana handler scans.
const INVENTORY_SLOTS: i32 = 36;
const OFFHAND_SLOT: i32 = -106;

const DICE_ROLL_KEY: &str = "botaniamisc.diceRoll";
const DICE_DUD_KEY: &str = "botaniamisc.dudDiceRoll";
const DICE_POEM_LINES: usize = 4;
const DICE_FALLBACK_ROLLS: i32 = 6;
const FLUGEL_BOUND_KEY: &str = "botaniamisc.flugelBound";
const FLUGEL_UNBOUND_KEY: &str = "botaniamisc.flugelUnbound";

struct CustomData;

impl Component for CustomData {
    type Value = Compound;

    fn id(&self) -> &str {
        "minecraft:custom_data"
    }

    fn decode(&self, value: &Tag) -> Option<Compound> {
        match value {
            Tag::Compound(nbt) => Some(nbt.clone()),
            _ => None,
        }
    }

    fn encode(&self, value: Compound) -> Tag {
        Tag::Compound(value)
    }
}

/// What the Eye's `target_<dimension>` entry says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Missing,
    Invalid,
    Bound([i32; 3]),
}

fn target_key(dimension: &str) -> String {
    format!("{KEY_TARGET_PREFIX}{dimension}")
}

/// `BlockPos.CODEC` is an int array of three.
fn read_target(nbt: &Compound, dimension: &str) -> Target {
    match nbt.get(&key(&target_key(dimension))) {
        None => Target::Missing,
        Some(Tag::IntArray(pos)) if pos.len() == 3 => Target::Bound([pos[0], pos[1], pos[2]]),
        Some(_) => Target::Invalid,
    }
}

fn write_target(nbt: &mut Compound, dimension: &str, pos: [i32; 3]) {
    nbt.insert(key(&target_key(dimension)), Tag::IntArray(pos.to_vec()));
}

fn clear_target(nbt: &mut Compound, dimension: &str) {
    nbt.remove(&key(&target_key(dimension)));
}

/// `(int) (MathHelper.pointDistanceSpace(target + 0.5, from) * 10)`.
fn teleport_cost(target: [i32; 3], from: [f64; 3]) -> i32 {
    let squared: f64 = (0..3)
        .map(|axis| (f64::from(target[axis]) + 0.5 - from[axis]).powi(2))
        .sum();
    ((squared.sqrt() as f32) * EYE_MANA_PER_BLOCK) as i32
}

/// Where the Eye puts its user: the target's middle, a block and a half up.
fn teleport_destination(target: [i32; 3]) -> [f64; 3] {
    [
        f64::from(target[0]) + 0.5,
        f64::from(target[1]) + 1.5,
        f64::from(target[2]) + 0.5,
    ]
}

/// `DiceOfFateItem.use`: the indices of the relics a player does not hold yet.
fn dice_candidates(held: &[bool; 6]) -> Vec<usize> {
    (0..held.len()).filter(|&index| !held[index]).collect()
}

/// `0.4 / (random * 0.4 + 0.8)`.
fn dice_pitch(random: f32) -> f32 {
    0.4 / (random * 0.4 + 0.8)
}

fn dice_table(roll: i32) -> String {
    format!("botania:dice/roll_{roll}")
}

/// Whether the fruit feeds on a use tick with `remaining` ticks left.
const fn fruit_feeds(remaining: i32) -> bool {
    remaining % FRUIT_FEED_PERIOD == 0
}

/// Whether a still-hungry eater's use is set back at `remaining`.
const fn fruit_resets(remaining: i32, can_eat: bool) -> bool {
    remaining == FRUIT_FEED_PERIOD && can_eat
}

fn is_boot(name: &str) -> bool {
    name.to_lowercase().trim() == BOOT_NAME
}

/// The plain text of a literal name and its literal children.
fn plain(text: &Text) -> String {
    let mut out = match &text.content {
        TextContent::Literal(value) => value.clone(),
        _ => String::new(),
    };
    for child in &text.children {
        out.push_str(&plain(child));
    }
    out
}

fn colored(text: Text, color: &str) -> Text {
    let mut style = TextStyle::default();
    style.color = Some(color.into());
    text.with_style(style)
}

/// `[x, y, z]` as the Eye's tooltip draws it: white brackets, gold numbers.
fn coordinates_text(pos: [i32; 3]) -> Text {
    let number = |value: i32| colored(Text::literal(value.to_string()), "gold");
    colored(Text::literal("["), "white")
        .append(number(pos[0]))
        .append(Text::literal(","))
        .append(number(pos[1]))
        .append(Text::literal(","))
        .append(number(pos[2]))
        .append(Text::literal("]"))
}

/// `EyeOfTheFlugelItem.appendHoverText`'s binding line.
fn eye_tooltip(dimension: &str, target: Target) -> Text {
    let dimension_text = colored(Text::literal(dimension), "green");
    match target {
        Target::Bound(pos) => colored(
            Text::translate(
                FLUGEL_BOUND_KEY,
                vec![dimension_text, coordinates_text(pos)],
            ),
            "gray",
        ),
        _ => colored(
            Text::translate(FLUGEL_UNBOUND_KEY, vec![dimension_text]),
            "gray",
        ),
    }
}

/// `DiceOfFateItem.appendHoverText`: a blank line, then the poem on shift.
fn dice_tooltip(shift: bool) -> Vec<Text> {
    let mut lines = vec![Text::literal("")];
    if !shift {
        let key = colored(Text::literal("SHIFT"), "aqua");
        lines.push(colored(
            Text::translate("botaniamisc.shiftinfo", vec![key]),
            "gray",
        ));
        return lines;
    }
    let mut style = TextStyle::default();
    style.color = Some("gray".into());
    style.italic = Some(true);
    lines.extend((0..DICE_POEM_LINES).map(|line| {
        Text::translate(format!("item.botania.dice.poem{line}"), Vec::new())
            .with_style(style.clone())
    }));
    lines
}

fn roll_message(key: &str, roll: i32) -> Text {
    colored(
        Text::translate(key, vec![Text::literal(roll.to_string())]),
        "dark_green",
    )
}

#[derive(Clone, Copy)]
struct Keys {
    eye: ItemKey,
    fruit: ItemKey,
    dice: ItemKey,
}

static KEYS: OnceLock<Keys> = OnceLock::new();

fn clicker(host: &dyn Host, player: u128) -> Option<PlayerRef> {
    host.player(player)
}

fn write_hand(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand, stack: Option<ItemStack>) {
    if let Some(body) = player.body(&*host) {
        let _ = LivingRef::new(body.entity()).set_hand_item(host, hand, stack);
    }
}

fn wisp_options(data: WispData) -> Option<mod_api::ParticleOptions> {
    WISP.get().map(|wisp| wisp.options(data))
}

/// `MathHelper`-less random wisp: size up to `size`, any colour.
fn random_wisp(size: f32) -> WispData {
    let channel = || math_random() as f32;
    WispData::new(channel() * size, channel(), channel(), channel())
}

/// The ten wisps `useOn` raises over a freshly bound block, on the client.
fn bind_particles(host: &mut dyn ClientHost, pos: [i32; 3]) {
    for _ in 0..10 {
        let Some(options) = wisp_options(random_wisp(0.5)) else {
            return;
        };
        let at = [
            f64::from(pos[0]) + math_random(),
            f64::from(pos[1]) + 1.0,
            f64::from(pos[2]) + math_random(),
        ];
        let rise = f64::from(0.05 - (math_random() as f32) * 0.05);
        host.add_particle(&options, at, [0.0, rise, 0.0]);
    }
}

/// `EyeOfTheFlugelItem.moveParticlesAndSound`: fifteen wisps about `at` and the teleport sound.
fn flugel_effect(host: &mut dyn ServerHost, player: PlayerRef, at: [f64; 3]) {
    let Some(level) = player.level(&*host) else {
        return;
    };
    for _ in 0..15 {
        let Some(options) = wisp_options(random_wisp(1.0)) else {
            break;
        };
        let spot = at.map(|c| c + math_random());
        level.send_particles(host, &options, None, spot, [0.0; 3], 0.0, 1);
    }
    level.play_sound(
        host,
        EYE_TELEPORT_SOUND,
        at,
        SoundSource::Players,
        1.0,
        1.0,
        None,
    );
}

/// `FruitOfGrisaiaItem.use`'s gate: only a hungry owner starts eating.
fn fruit_gate(host: &dyn Host, event: &UseItemEvent<'_>) -> Option<InteractionResult> {
    let player = clicker(host, event.player)?;
    let hungry = player.can_eat(host, false) == Some(true);
    if hungry && relic::is_right_player_stack(host, event.stack, player) {
        None
    } else {
        Some(InteractionResult::Fail)
    }
}

/// `FruitOfGrisaiaItem.onUseTick` on the server.
fn fruit_use_tick(host: &mut dyn ServerHost, event: &OnUseTickEvent<'_>) {
    let Some(entity) = event.entity.and_then(|id| host.entity(id.cast_unsigned())) else {
        return;
    };
    let Some(living) = host.living(entity) else {
        return;
    };
    let Some(player) = living.player(&*host) else {
        return;
    };
    if !mana_item::request_mana_exact(host, None, player, FRUIT_MANA, true) {
        return;
    }
    if fruit_feeds(event.remaining) {
        entity.game_event(host, EAT_EVENT);
        player.feed(host, FRUIT_NUTRITION, FRUIT_SATURATION);
    }
    if fruit_resets(event.remaining, player.can_eat(&*host, false) == Some(true)) {
        living.set_item_use_remaining(host, FRUIT_RESET_TICKS);
    }
}

struct FruitPart;

#[mod_api::sunrise_part]
impl ItemPart for FruitPart {
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Server(host) => fruit_gate(&*host, event),
            HostSide::Client(host) => fruit_gate(&*host, event),
        }
    }

    fn use_duration(&self, _: &dyn Host, event: &mut UseDurationEvent<'_>) {
        event.duration = FRUIT_USE_TICKS;
    }

    fn use_animation(&self, host: &dyn Host, event: &mut UseAnimationEvent<'_>) {
        let boot = event
            .stack
            .custom_name(host)
            .ok()
            .flatten()
            .is_some_and(|name| is_boot(&plain(&name)));
        *event.animation = if boot {
            UseAnimation::Drink
        } else {
            UseAnimation::Eat
        };
    }

    fn on_use_tick(&self, host: HostSide, event: &mut OnUseTickEvent<'_>) {
        if let HostSide::Server(host) = host {
            fruit_use_tick(host, event);
        }
    }
}

/// `EyeOfTheFlugelItem.useOn`: sneaking binds the clicked block in this dimension.
fn eye_bind(host: &mut dyn ServerHost, event: &UseOnEvent<'_>) -> Option<InteractionResult> {
    let player = clicker(&*host, event.player)?;
    if player.is_secondary_use_active(&*host) != Some(true) {
        return None;
    }
    let dimension = player.dimension(&*host)?.to_string();
    let mut stack = event.stack.clone();
    let mut data = stack.get(&CustomData).unwrap_or_default();
    write_target(&mut data, &dimension, event.pos);
    if stack.set(&CustomData, data).is_ok() {
        write_hand(host, player, event.hand, Some(stack));
    }
    if let (Some(level), Some(at)) = (
        player.level(&*host),
        player
            .body(&*host)
            .and_then(|b| b.entity().position(&*host)),
    ) {
        level.play_sound(
            host,
            EYE_BIND_SOUND,
            at,
            SoundSource::Players,
            1.0,
            1.0,
            None,
        );
    }
    Some(InteractionResult::Success)
}

/// `EyeOfTheFlugelItem.onUseTick`: the client's drifting wisps around the user.
fn eye_use_tick(host: &mut dyn ClientHost, event: &OnUseTickEvent<'_>) {
    let Some(entity) = event.entity.and_then(|id| host.entity(id.cast_unsigned())) else {
        return;
    };
    let (Some([x, y, z]), Some([width, _])) = (entity.position(&*host), entity.dimensions(&*host))
    else {
        return;
    };
    let Some(options) = wisp_options(random_wisp(0.7)) else {
        return;
    };
    let at = [
        x - math_random() * width,
        y + math_random(),
        z - math_random() * width,
    ];
    let rise = f64::from(0.05 + (math_random() as f32) * 0.05);
    host.add_particle(&options, at, [0.0, rise, 0.0]);
}

struct EyePart;

#[mod_api::sunrise_part]
impl ItemPart for EyePart {
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Server(host) => eye_bind(host, event),
            HostSide::Client(host) => {
                let player = clicker(&*host, event.player)?;
                if player.is_secondary_use_active(&*host) != Some(true) {
                    return None;
                }
                bind_particles(host, event.pos);
                Some(InteractionResult::Success)
            }
        }
    }

    fn use_duration(&self, _: &dyn Host, event: &mut UseDurationEvent<'_>) {
        event.duration = EYE_USE_TICKS;
    }

    fn use_animation(&self, _: &dyn Host, event: &mut UseAnimationEvent<'_>) {
        *event.animation = UseAnimation::Bow;
    }

    fn on_use_tick(&self, host: HostSide, event: &mut OnUseTickEvent<'_>) {
        if let HostSide::Client(host) = host {
            eye_use_tick(host, event);
        }
    }

    fn tooltip(&self, host: &dyn ClientHost, event: &mut TooltipEvent<'_, '_>) {
        let Some(dimension) = host
            .player(event.context.player)
            .and_then(|player| player.dimension(host))
            .map(|id| id.to_string())
        else {
            return;
        };
        let target = event
            .stack
            .get(&CustomData)
            .map_or(Target::Missing, |nbt| read_target(&nbt, &dimension));
        let _ = event
            .lines
            .push((eye_tooltip(&dimension, target), u32::MAX));
    }
}

/// `EyeOfTheFlugelItem.finishUsingItem`: pay by distance, then teleport to the bound block.
fn eye_finish(host: &mut dyn ServerHost, event: &LivingEntityUseItemFinishEvent<'_>) {
    let Some(entity) = event.entity.and_then(|id| host.entity(id.cast_unsigned())) else {
        return;
    };
    let Some(player) = host.living(entity).and_then(|living| living.player(&*host)) else {
        return;
    };
    let Some(dimension) = player.dimension(&*host).map(|id| id.to_string()) else {
        return;
    };
    let mut data = event.stack.get(&CustomData).unwrap_or_default();
    let target = match read_target(&data, &dimension) {
        Target::Missing => return,
        Target::Invalid => {
            clear_target(&mut data, &dimension);
            let mut stack = event.stack.clone();
            if stack.set(&CustomData, data).is_ok() {
                write_hand(host, player, event.hand, Some(stack));
            }
            return;
        }
        Target::Bound(pos) => pos,
    };
    let Some(from) = entity.position(&*host) else {
        return;
    };
    let cost = teleport_cost(target, from);
    if !mana_item::request_mana_exact(host, None, player, cost, true) {
        return;
    }
    flugel_effect(host, player, from);
    if entity.teleport_to(host, teleport_destination(target), None) {
        entity.game_event(host, TELEPORT_EVENT);
    }
    let arrived = entity.position(&*host).unwrap_or(from);
    flugel_effect(host, player, arrived);
}

/// Which of the six relics `player` already carries, in [`relic::RELICS`] order.
fn held_relics(host: &mut dyn ServerHost, player: PlayerRef) -> [bool; 6] {
    let items: Vec<Option<ItemKey>> = (0..relic::RELICS.len())
        .map(|index| relic::relic_stack(index).map(|stack| stack.item()))
        .collect();
    let mut held = [false; 6];
    let slots = (0..INVENTORY_SLOTS).chain(std::iter::once(OFFHAND_SLOT));
    for slot in slots {
        let place = mod_api::ItemPlace::PlayerSlot {
            player: player.uuid(),
            slot,
        };
        let Some(item) = place.with_stack(host, |view| view.item()) else {
            continue;
        };
        for (flag, relic_item) in held.iter_mut().zip(&items) {
            *flag |= *relic_item == Some(item);
        }
    }
    held
}

/// `DiceOfFateItem.use` on the server for the owner.
fn dice_roll(host: &mut dyn ServerHost, event: &UseItemEvent<'_>) -> Option<InteractionResult> {
    let player = clicker(&*host, event.player)?;
    let level = player.level(&*host)?;
    let entity = player.body(&*host)?.entity();
    let at = entity.position(&*host)?;
    let pitch = level.with_random(host, |random| dice_pitch(random.next_float()))?;
    level.play_sound(host, DICE_SOUND, at, SoundSource::Players, 1.0, pitch, None);
    let candidates = dice_candidates(&held_relics(host, player));
    if !candidates.is_empty() {
        let pick = level.with_random(host, |random| {
            random.next_int_bound(i32::try_from(candidates.len()).unwrap_or(1))
        })?;
        let index = candidates[usize::try_from(pick).unwrap_or(0)];
        let mut stack = relic::relic_stack(index)?;
        relic::bind_stack(&mut stack, player.uuid());
        let _ = player.tell(
            host,
            roll_message(DICE_ROLL_KEY, i32::try_from(index).ok()? + 1),
        );
        write_hand(host, player, event.hand, Some(stack));
        return Some(InteractionResult::Success);
    }
    let roll = level.with_random(host, |random| {
        random.next_int_bound(DICE_FALLBACK_ROLLS) + 1
    })?;
    let drops = level
        .roll_loot(host, &dice_table(roll), at, None, Some(entity), 0.0)
        .ok()
        .flatten()
        .unwrap_or_default();
    let message = if drops.is_empty() {
        DICE_DUD_KEY
    } else {
        DICE_ROLL_KEY
    };
    for stack in drops {
        if let Ok(Some(rest)) = player.give_stack(host, stack) {
            let _ = player.drop_stack(host, rest, false);
        }
    }
    let _ = player.tell(host, roll_message(message, roll));
    write_hand(host, player, event.hand, event.stack.clone().shrink(1));
    Some(InteractionResult::Success)
}

struct DicePart;

#[mod_api::sunrise_part]
impl ItemPart for DicePart {
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Server(host) => {
                let player = clicker(&*host, event.player)?;
                if !relic::is_right_player_stack(&*host, event.stack, player) {
                    return Some(InteractionResult::Fail);
                }
                dice_roll(host, event)
            }
            HostSide::Client(host) => {
                let player = clicker(&*host, event.player)?;
                if relic::is_right_player_stack(&*host, event.stack, player) {
                    Some(InteractionResult::Consume)
                } else {
                    Some(InteractionResult::Fail)
                }
            }
        }
    }

    fn tooltip(&self, host: &dyn ClientHost, event: &mut TooltipEvent<'_, '_>) {
        for line in dice_tooltip(host.modifiers().shift()) {
            let _ = event.lines.push((line, u32::MAX));
        }
    }
}

pub struct RelicItemsModule;

impl BotaniaModule for RelicItemsModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let keys = Keys {
            eye: r.item_key(relic::FLUGEL_EYE_ID),
            fruit: r.item_key(relic::INFINITE_FRUIT_ID),
            dice: r.item_key(relic::DICE_ID),
        };
        let _ = KEYS.set(keys);
        r.item_part(keys.eye, EyePart);
        r.item_part(keys.fruit, FruitPart);
        r.item_part(keys.dice, DicePart);
    }

    fn living_entity_use_item_finish(
        &self,
        host: HostSide<'_>,
        event: &mut LivingEntityUseItemFinishEvent<'_>,
    ) {
        let (HostSide::Server(host), Some(keys)) = (host, KEYS.get()) else {
            return;
        };
        if event.stack.item() == keys.eye {
            eye_finish(host, event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::compound;

    const OVERWORLD: &str = "minecraft:overworld";
    const NETHER: &str = "minecraft:the_nether";

    fn translate_key(text: &Text) -> &str {
        match &text.content {
            TextContent::Translatable { key, .. } => key,
            other => panic!("not a translation: {other:?}"),
        }
    }

    fn translate_args(text: &Text) -> &[Text] {
        match &text.content {
            TextContent::Translatable { arguments, .. } => arguments,
            other => panic!("not a translation: {other:?}"),
        }
    }

    #[test]
    fn target_keys_are_per_dimension() {
        assert_eq!(target_key(OVERWORLD), "target_minecraft:overworld");
        assert_ne!(target_key(OVERWORLD), target_key(NETHER));
    }

    #[test]
    fn a_bound_target_round_trips_as_an_int_array() {
        let mut nbt = Compound::new();
        assert_eq!(read_target(&nbt, OVERWORLD), Target::Missing);
        write_target(&mut nbt, OVERWORLD, [10, -4, 300]);
        assert_eq!(read_target(&nbt, OVERWORLD), Target::Bound([10, -4, 300]));
        assert_eq!(
            nbt.get(&key("target_minecraft:overworld")),
            Some(&Tag::IntArray(vec![10, -4, 300]))
        );
    }

    #[test]
    fn dimensions_keep_their_own_targets() {
        let mut nbt = Compound::new();
        write_target(&mut nbt, OVERWORLD, [1, 2, 3]);
        write_target(&mut nbt, NETHER, [4, 5, 6]);
        assert_eq!(read_target(&nbt, OVERWORLD), Target::Bound([1, 2, 3]));
        assert_eq!(read_target(&nbt, NETHER), Target::Bound([4, 5, 6]));
        assert_eq!(read_target(&nbt, "minecraft:the_end"), Target::Missing);
    }

    #[test]
    fn rebinding_replaces_the_target() {
        let mut nbt = Compound::new();
        write_target(&mut nbt, OVERWORLD, [1, 2, 3]);
        write_target(&mut nbt, OVERWORLD, [7, 8, 9]);
        assert_eq!(read_target(&nbt, OVERWORLD), Target::Bound([7, 8, 9]));
    }

    #[test]
    fn a_malformed_target_is_invalid_and_clears() {
        let mut nbt = compound(vec![
            ("target_minecraft:overworld", Tag::IntArray(vec![1, 2])),
            ("target_minecraft:the_nether", Tag::String("x".into())),
        ]);
        assert_eq!(read_target(&nbt, OVERWORLD), Target::Invalid);
        assert_eq!(read_target(&nbt, NETHER), Target::Invalid);
        clear_target(&mut nbt, OVERWORLD);
        assert_eq!(read_target(&nbt, OVERWORLD), Target::Missing);
        assert_eq!(read_target(&nbt, NETHER), Target::Invalid);
    }

    #[test]
    fn teleport_costs_ten_mana_per_block_from_the_block_middle() {
        assert_eq!(teleport_cost([0, 0, 0], [0.5, 0.5, 0.5]), 0);
        assert_eq!(teleport_cost([10, 0, 0], [0.5, 0.5, 0.5]), 100);
        assert_eq!(teleport_cost([3, 4, 0], [0.5, 0.5, 0.5]), 50);
        assert_eq!(teleport_cost([0, -20, 0], [0.5, 0.5, 0.5]), 200);
    }

    #[test]
    fn the_cost_truncates_toward_zero() {
        assert_eq!(teleport_cost([0, 0, 0], [0.5, 0.55, 0.5]), 0);
        assert_eq!(teleport_cost([0, 0, 0], [0.5, 0.69, 0.5]), 1);
    }

    #[test]
    fn the_destination_is_the_block_middle_one_and_a_half_up() {
        assert_eq!(teleport_destination([0, 0, 0]), [0.5, 1.5, 0.5]);
        assert_eq!(teleport_destination([-3, 64, 9]), [-2.5, 65.5, 9.5]);
    }

    #[test]
    fn dice_candidates_are_the_relics_not_held() {
        assert_eq!(dice_candidates(&[false; 6]), vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(
            dice_candidates(&[true, false, true, false, false, true]),
            vec![1, 3, 4]
        );
        assert!(dice_candidates(&[true; 6]).is_empty());
    }

    #[test]
    fn dice_pitch_spans_half_to_one_third() {
        assert!((dice_pitch(0.0) - 0.5).abs() < 1e-6);
        assert!((dice_pitch(1.0) - 1.0 / 3.0).abs() < 1e-6);
    }

    #[test]
    fn the_fallback_roll_names_one_of_six_tables() {
        assert_eq!(dice_table(1), "botania:dice/roll_1");
        assert_eq!(dice_table(6), "botania:dice/roll_6");
        assert_eq!(DICE_FALLBACK_ROLLS, 6);
    }

    #[test]
    fn the_relic_roll_message_is_dark_green_and_one_based() {
        let text = roll_message(DICE_ROLL_KEY, 3);
        assert_eq!(translate_key(&text), "botaniamisc.diceRoll");
        assert_eq!(text.style.color.as_deref(), Some("dark_green"));
        assert_eq!(translate_args(&text), [Text::literal("3")]);
        assert_eq!(
            translate_key(&roll_message(DICE_DUD_KEY, 2)),
            "botaniamisc.dudDiceRoll"
        );
    }

    #[test]
    fn the_fruit_feeds_every_fifth_remaining_tick() {
        let feeds: Vec<i32> = (1..=FRUIT_USE_TICKS).filter(|r| fruit_feeds(*r)).collect();
        assert_eq!(feeds, vec![5, 10, 15, 20, 25, 30]);
    }

    #[test]
    fn the_fruit_resets_only_at_five_left_and_hungry() {
        assert!(fruit_resets(5, true));
        assert!(!fruit_resets(5, false));
        assert!(!fruit_resets(10, true));
        assert!(!fruit_resets(4, true));
        assert_eq!(FRUIT_RESET_TICKS, 20);
    }

    #[test]
    fn das_boot_is_case_and_space_insensitive() {
        assert!(is_boot("das boot"));
        assert!(is_boot("  Das Boot "));
        assert!(is_boot("DAS BOOT"));
        assert!(!is_boot("das  boot"));
        assert!(!is_boot("Fruit of Grisaia"));
        assert!(!is_boot(""));
    }

    #[test]
    fn plain_joins_literal_names_and_children() {
        let name = Text::literal("das ").append(Text::literal("boot"));
        assert_eq!(plain(&name), "das boot");
        assert_eq!(plain(&Text::translate("k", Vec::new())), "");
    }

    #[test]
    fn the_unbound_tooltip_names_only_the_dimension() {
        let text = eye_tooltip(OVERWORLD, Target::Missing);
        assert_eq!(translate_key(&text), "botaniamisc.flugelUnbound");
        assert_eq!(translate_args(&text).len(), 1);
        assert_eq!(text.style.color.as_deref(), Some("gray"));
        let invalid = eye_tooltip(OVERWORLD, Target::Invalid);
        assert_eq!(translate_key(&invalid), "botaniamisc.flugelUnbound");
    }

    #[test]
    fn the_bound_tooltip_adds_the_coordinates() {
        let text = eye_tooltip(NETHER, Target::Bound([1, -2, 3]));
        assert_eq!(translate_key(&text), "botaniamisc.flugelBound");
        let args = translate_args(&text);
        assert_eq!(args.len(), 2);
        assert_eq!(args[0].style.color.as_deref(), Some("green"));
        assert_eq!(plain(&args[0]), NETHER);
        assert_eq!(plain(&args[1]), "[1,-2,3]");
    }

    #[test]
    fn the_dice_poem_shows_on_shift_and_a_hint_otherwise() {
        let hint = dice_tooltip(false);
        assert_eq!(hint.len(), 2);
        assert_eq!(translate_key(&hint[1]), "botaniamisc.shiftinfo");
        let poem = dice_tooltip(true);
        assert_eq!(poem.len(), 1 + DICE_POEM_LINES);
        for (line, text) in poem[1..].iter().enumerate() {
            assert_eq!(translate_key(text), format!("item.botania.dice.poem{line}"));
            assert_eq!(text.style.italic, Some(true));
            assert_eq!(text.style.color.as_deref(), Some("gray"));
        }
    }

    #[test]
    fn use_times_match_upstream() {
        assert_eq!(EYE_USE_TICKS, 40);
        assert_eq!(FRUIT_USE_TICKS, 32);
        assert_eq!(FRUIT_MANA, 500);
        assert_eq!((FRUIT_NUTRITION, FRUIT_SATURATION), (2, 2.4));
    }
}
