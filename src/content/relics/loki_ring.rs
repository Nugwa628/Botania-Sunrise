//! Ring of Loki cursor editing, placement and multi-block breaking (docs/slices/s10.md §5.3; lane s10-loki).
use std::cell::Cell;

use mod_api::{
    BlockFace, BlockPos, Component, Compound, Direction, Flow, Hand, Host, HostBlockStates,
    HostSide, HostTransaction, InteractionResult, ItemKey, ItemPlace, ItemStackView, LevelRef,
    PlacementContext, PlacementSource, PlayerRef, RightClickBlockEvent, ServerHost, SoundSource,
    Tag, Text,
};

use crate::mana_item::{self, OFFHAND_SLOT};
use crate::module::BotaniaModule;
use crate::state::{add, key, read_int};

pub const ID: &str = super::relic::LOKI_RING_ID;

/// `RingOfLokiItem.MAX_NUM_CURSORS`.
pub const MAX_CURSORS: usize = 1023;

const KEY_CURSOR_LIST: &str = "cursorList";
const KEY_CURSOR_COUNT: &str = "cursorCount";
const KEY_X_OFFSET: &str = "xOffset";
const KEY_Y_OFFSET: &str = "yOffset";
const KEY_Z_OFFSET: &str = "zOffset";
const KEY_X_ORIGIN: &str = "xOrigin";
const KEY_Y_ORIGIN: &str = "yOrigin";
const KEY_Z_ORIGIN: &str = "zOrigin";
const LIMIT_REACHED: &str = "botaniamisc.lokiRingLimitReached";

/// `Bound.UNBOUND_POS`' y: an origin that is not set.
const UNBOUND_Y: i32 = i32::MIN;
const INVENTORY_SLOTS: u32 = 36;
const OFFHAND_VIEW_SLOT: u32 = 40;

struct CustomDataComponent;

impl Component for CustomDataComponent {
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

/// The ring's saved state: the cursor offsets and the origin they are edited around.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LokiData {
    pub cursors: Vec<[i32; 3]>,
    pub origin: Option<[i32; 3]>,
}

impl LokiData {
    /// `getCursorList` and `getBindingCenter` of the ring's `minecraft:custom_data`.
    #[must_use]
    pub fn read(nbt: &Compound) -> Self {
        Self {
            cursors: read_cursors(nbt),
            origin: read_origin(nbt),
        }
    }

    /// Write both into `nbt`, leaving every other key (the soulbind) alone.
    pub fn write_into(&self, nbt: &mut Compound) {
        write_cursors(nbt, &self.cursors);
        write_origin(nbt, self.origin);
    }
}

fn read_offset(nbt: &Compound) -> [i32; 3] {
    [KEY_X_OFFSET, KEY_Y_OFFSET, KEY_Z_OFFSET].map(|name| read_int(nbt, name))
}

fn read_cursors(nbt: &Compound) -> Vec<[i32; 3]> {
    let Some(Tag::Compound(list)) = nbt.get(&key(KEY_CURSOR_LIST)) else {
        return Vec::new();
    };
    let count = usize::try_from(read_int(list, KEY_CURSOR_COUNT)).map_or(0, |n| n.min(MAX_CURSORS));
    (0..count)
        .filter_map(|index| match list.get(&key(&format!("cursor{index}"))) {
            Some(Tag::Compound(entry)) => Some(read_offset(entry)),
            _ => None,
        })
        .collect()
}

fn write_cursors(nbt: &mut Compound, cursors: &[[i32; 3]]) {
    let mut list = Compound::new();
    list.insert(
        key(KEY_CURSOR_COUNT),
        Tag::Int(i32::try_from(cursors.len()).unwrap_or(i32::MAX)),
    );
    for (index, offset) in cursors.iter().enumerate() {
        let mut entry = Compound::new();
        for (name, value) in [KEY_X_OFFSET, KEY_Y_OFFSET, KEY_Z_OFFSET]
            .into_iter()
            .zip(offset)
        {
            entry.insert(key(name), Tag::Int(*value));
        }
        list.insert(key(&format!("cursor{index}")), Tag::Compound(entry));
    }
    nbt.insert(key(KEY_CURSOR_LIST), Tag::Compound(list));
}

/// `getBindingCenter`: x and z default 0, y defaults to the unbound marker.
fn read_origin(nbt: &Compound) -> Option<[i32; 3]> {
    let y = match nbt.get(&key(KEY_Y_ORIGIN)) {
        Some(Tag::Int(y)) => *y,
        _ => UNBOUND_Y,
    };
    (y != UNBOUND_Y).then(|| [read_int(nbt, KEY_X_ORIGIN), y, read_int(nbt, KEY_Z_ORIGIN)])
}

/// `setBindingCenter`: `None` writes `UNBOUND_POS`, `(0, MIN_VALUE, 0)`.
fn write_origin(nbt: &mut Compound, origin: Option<[i32; 3]>) {
    let [x, y, z] = origin.unwrap_or([0, UNBOUND_Y, 0]);
    for (name, value) in [(KEY_X_ORIGIN, x), (KEY_Y_ORIGIN, y), (KEY_Z_ORIGIN, z)] {
        nbt.insert(key(name), Tag::Int(value));
    }
}

/// `onPlayerInteract`'s mana per cursor: every cursor's price, from `n` cursors in all.
#[must_use]
pub fn mana_cost(cursors: usize) -> i32 {
    let n = i32::try_from(cursors).unwrap_or(i32::MAX);
    if n > 10 {
        n
    } else {
        n.min(std::f64::consts::E.powf(f64::from(n) * 0.25) as i32)
    }
}

/// What a sneaking right click on a block does with the ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Not the ring's business: the click goes on.
    Pass,
    /// An empty main hand edits the cursors.
    Edit,
    /// Anything else places the held block at every cursor.
    Place,
}

/// Which branch of `onPlayerInteract` a click takes.
#[must_use]
pub const fn classify(held_empty: bool, main_hand: bool, cursors: usize) -> Action {
    if held_empty && main_hand {
        Action::Edit
    } else if cursors > 0 {
        Action::Place
    } else {
        Action::Pass
    }
}

/// How an edit click changed the ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    OriginSet,
    OriginCleared,
    Added,
    Removed,
    LimitReached,
}

/// The server-side branch of `onPlayerInteract` for an empty main hand clicking `clicked`.
pub fn edit(data: &mut LokiData, clicked: [i32; 3]) -> Edit {
    let Some(origin) = data.origin else {
        data.origin = Some(clicked);
        data.cursors.clear();
        return Edit::OriginSet;
    };
    if origin == clicked {
        data.origin = None;
        return Edit::OriginCleared;
    }
    let offset = [0, 1, 2].map(|axis| clicked[axis] - origin[axis]);
    if let Some(index) = data.cursors.iter().position(|cursor| *cursor == offset) {
        data.cursors.remove(index);
        Edit::Removed
    } else if data.cursors.len() < MAX_CURSORS {
        data.cursors.push(offset);
        Edit::Added
    } else {
        Edit::LimitReached
    }
}

/// The blocks the cursors name around `clicked`.
pub fn targets(clicked: [i32; 3], cursors: &[[i32; 3]]) -> impl Iterator<Item = [i32; 3]> + '_ {
    cursors.iter().map(move |offset| add(clicked, *offset))
}

/// `getWireframesToDraw`: the cursors around the origin when set, otherwise around the looked-at block.
#[must_use]
pub fn wireframes(data: &LokiData, looked_at: [i32; 3]) -> Vec<[i32; 3]> {
    targets(data.origin.unwrap_or(looked_at), &data.cursors).collect()
}

fn frac(x: f64) -> f64 {
    x - x.floor()
}

/// `getUseOnContext`'s hit point: the cursor's block and the fraction of the clicked point.
#[must_use]
pub fn hit_point(target: [i32; 3], hit: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|axis| f64::from(target[axis]) + frac(hit[axis]))
}

/// `Inventory.getItem` numbers as `ItemPlace::PlayerSlot` numbers: the main inventory and the off hand.
const fn place_slot(view_slot: u32) -> Option<i32> {
    match view_slot {
        0..INVENTORY_SLOTS => Some(view_slot as i32),
        OFFHAND_VIEW_SLOT => Some(OFFHAND_SLOT),
        _ => None,
    }
}

/// The ring in `player`'s main inventory or off hand (row 10X6, O6-A) and its saved state, readable on either side.
#[must_use]
pub fn ring_of(host: &dyn Host, player: PlayerRef) -> Option<(i32, LokiData)> {
    player
        .with_inventory(host, |view| {
            view.iter().find_map(|(slot, stack)| {
                let slot = place_slot(slot)?;
                (stack.item().id(host) == Some(ID)).then(|| (slot, ring_data(&stack)))
            })
        })
        .flatten()
}

fn ring_data(stack: &ItemStackView<'_>) -> LokiData {
    stack
        .get(&CustomDataComponent)
        .map_or_else(LokiData::default, |nbt| LokiData::read(&nbt))
}

fn store(host: &mut dyn ServerHost, place: &ItemPlace, data: &LokiData) -> bool {
    host.transaction(|host, tx| {
        place.edit(host, tx, |editor| {
            let mut nbt = editor.get(&CustomDataComponent).unwrap_or_default();
            data.write_into(&mut nbt);
            let _ = editor.set(&CustomDataComponent, nbt);
        })
    })
    .is_ok()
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

/// One `ItemStack.useOn` of a block item on `clicked`'s `face`: places its block, answering whether it did.
fn place_at(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    level: LevelRef,
    item: ItemKey,
    clicked: [i32; 3],
    hit: [f64; 3],
    face_normal: [i32; 3],
) -> Option<bool> {
    let (direction, face) = face_of(face_normal)?;
    let horizontal = !matches!(direction, Direction::Up | Direction::Down);
    let standing = host.item_block(item)?;
    let clicked_state = level.block_state(&*host, clicked)?;
    let replace_clicked = host.block_states().replaceable(clicked_state)?;
    let target = if replace_clicked {
        clicked
    } else {
        add(clicked, face_normal)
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
    let mut context = PlacementContext::new(
        BlockPos::new(target[0], target[1], target[2]),
        direction,
        Some(item),
    );
    context.hit_pos = BlockPos::new(clicked[0], clicked[1], clicked[2]);
    context.hit = hit;
    context.inside = false;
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
        return Some(false);
    };
    if player
        .place_block(host, level, target, state, face, true)
        .is_err()
    {
        return Some(false);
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
    Some(true)
}

/// The stack in `hand`: its item and how many, or `None` for an empty hand.
fn held(host: &mut dyn ServerHost, place: &ItemPlace) -> Option<(ItemKey, u32)> {
    place
        .with_stack(host, |stack| (stack.item(), stack.count()))
        .filter(|(_, count)| *count > 0)
}

/// `onPlayerInteract`'s placing branch: the held block at every cursor, each paid for in mana.
fn place_on_cursors(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    ring: &ItemPlace,
    data: &LokiData,
    event: &RightClickBlockEvent<'_>,
) -> bool {
    let click = event.click;
    let hand_place = ItemPlace::PlayerHand {
        player: click.player,
        hand: click.hand,
    };
    let Some(level) = player.level(&*host) else {
        return false;
    };
    let Some((item, _)) = held(host, &hand_place) else {
        return false;
    };
    let creative = player.is_creative(&*host) == Some(true);
    let cost = mana_cost(data.cursors.len());
    let mut placed = 0u32;
    for target in targets(click.pos, &data.cursors) {
        if !mana_item::request_mana_exact(host, Some(ring), player, cost, false) {
            break;
        }
        if !creative && held(host, &hand_place).is_none() {
            break;
        }
        let hit = hit_point(target, click.hit.point);
        if place_at(host, player, level, item, target, hit, click.hit.face) != Some(true) {
            continue;
        }
        if !creative {
            let _ = host.transaction(|host, tx| {
                let resource = hand_place.resource(host).ok_or(())?;
                hand_place.extract(host, tx, &resource, 1).map_err(|_| ())
            });
        }
        mana_item::request_mana_exact(host, Some(ring), player, cost, true);
        placed += 1;
    }
    placed > 0
}

fn on_server(host: &mut dyn ServerHost, event: &mut RightClickBlockEvent<'_>) -> Flow {
    let click = event.click;
    let Some(player) = host.player(click.player) else {
        return Flow::Continue;
    };
    if player
        .body(&*host)
        .and_then(|b| b.entity().is_shift_key_down(&*host))
        != Some(true)
    {
        return Flow::Continue;
    }
    let Some((slot, mut data)) = ring_of(&*host, player) else {
        return Flow::Continue;
    };
    let ring = ItemPlace::PlayerSlot {
        player: click.player,
        slot,
    };
    let held_empty = click.stack.is_none_or(|stack| stack.count() == 0);
    let handled = match classify(held_empty, click.hand == Hand::Main, data.cursors.len()) {
        Action::Pass => false,
        Action::Edit => {
            if edit(&mut data, click.pos) == Edit::LimitReached {
                let _ = player.action_bar(host, Text::translate(LIMIT_REACHED, Vec::new()));
            } else {
                store(host, &ring, &data);
            }
            true
        }
        Action::Place => place_on_cursors(host, player, &ring, &data, event),
    };
    if handled {
        *event.cancellation_result = InteractionResult::Success;
        Flow::Cancel
    } else {
        Flow::Continue
    }
}

/// The client claims the same clicks, so the held block is not placed by prediction.
fn on_client(host: &dyn Host, event: &RightClickBlockEvent<'_>) -> Flow {
    let click = event.click;
    let Some(player) = host.player(click.player) else {
        return Flow::Continue;
    };
    if player
        .body(host)
        .and_then(|b| b.entity().is_shift_key_down(host))
        != Some(true)
    {
        return Flow::Continue;
    }
    let Some((_, data)) = ring_of(host, player) else {
        return Flow::Continue;
    };
    let held_empty = click.stack.is_none_or(|stack| stack.count() == 0);
    match classify(held_empty, click.hand == Hand::Main, data.cursors.len()) {
        Action::Pass => Flow::Continue,
        Action::Edit | Action::Place => Flow::Cancel,
    }
}

thread_local! {
    static BREAKING: Cell<bool> = const { Cell::new(false) };
}

/// `RingOfLokiItem.recCall`: the cursors' own breaks must not start more cursors.
struct BreakGuard;

impl BreakGuard {
    fn enter() -> Option<Self> {
        if BREAKING.replace(true) {
            None
        } else {
            Some(Self)
        }
    }
}

impl Drop for BreakGuard {
    fn drop(&mut self) {
        BREAKING.set(false);
    }
}

/// `RingOfLokiItem.breakOnAllCursors`: break the block at every cursor around `pos` with the holder's ring.
pub fn break_on_all_cursors(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    pos: [i32; 3],
    tool: &ItemStackView<'_>,
) {
    // The tool's own bookkeeping (mana, durability) is its caller's, as `SequentialBreaker.breakOtherBlock` is upstream's.
    let _ = tool;
    let Some((_, data)) = ring_of(&*host, player) else {
        return;
    };
    let (Some(level), Some(_guard)) = (player.level(&*host), BreakGuard::enter()) else {
        return;
    };
    for cell in targets(pos, &data.cursors) {
        if !level.is_loaded(&*host, cell) {
            continue;
        }
        let Some(state) = level.block_state(&*host, cell) else {
            continue;
        };
        if player
            .destroy_progress(host, level, cell, state)
            .is_none_or(|progress| progress == 0.0)
        {
            continue;
        }
        level.block_break_effect(host, cell, state);
        player.destroy_block(host, cell, false);
    }
}

pub struct LokiModule;

impl BotaniaModule for LokiModule {
    fn right_click_block(&self, host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
        match host {
            HostSide::Server(host) => on_server(host, event),
            HostSide::Client(host) => on_client(&*host, event),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::compound;

    fn data(origin: Option<[i32; 3]>, cursors: &[[i32; 3]]) -> LokiData {
        LokiData {
            cursors: cursors.to_vec(),
            origin,
        }
    }

    #[test]
    fn mana_cost_is_the_smaller_of_count_and_e_to_a_quarter_count_up_to_ten() {
        let table = [
            (0, 0),
            (1, 1),
            (2, 1),
            (3, 2),
            (4, 2),
            (5, 3),
            (6, 4),
            (7, 5),
            (8, 7),
            (9, 9),
            (10, 10),
        ];
        for (count, cost) in table {
            assert_eq!(mana_cost(count), cost, "{count} cursors");
        }
    }

    #[test]
    fn mana_cost_above_ten_is_the_count() {
        for count in [11, 12, 100, MAX_CURSORS] {
            assert_eq!(mana_cost(count), count as i32);
        }
    }

    #[test]
    fn mana_cost_never_exceeds_the_count() {
        for count in 0..=MAX_CURSORS {
            assert!(mana_cost(count) <= count as i32);
        }
    }

    #[test]
    fn mana_cost_never_decreases_with_more_cursors() {
        for count in 1..=MAX_CURSORS {
            assert!(mana_cost(count) >= mana_cost(count - 1), "{count}");
        }
    }

    #[test]
    fn classify_picks_the_branch_of_on_player_interact() {
        assert_eq!(classify(true, true, 0), Action::Edit);
        assert_eq!(classify(true, true, 5), Action::Edit);
        assert_eq!(classify(false, true, 5), Action::Place);
        assert_eq!(classify(false, false, 5), Action::Place);
        assert_eq!(classify(true, false, 5), Action::Place);
        assert_eq!(classify(false, true, 0), Action::Pass);
        assert_eq!(classify(false, false, 0), Action::Pass);
        assert_eq!(classify(true, false, 0), Action::Pass);
    }

    #[test]
    fn the_first_click_sets_the_origin_and_clears_the_cursors() {
        let mut ring = data(None, &[[1, 0, 0], [2, 0, 0]]);
        assert_eq!(edit(&mut ring, [10, 64, -3]), Edit::OriginSet);
        assert_eq!(ring, data(Some([10, 64, -3]), &[]));
    }

    #[test]
    fn clicking_the_origin_again_exits_and_keeps_the_cursors() {
        let mut ring = data(Some([5, 5, 5]), &[[1, 0, 0]]);
        assert_eq!(edit(&mut ring, [5, 5, 5]), Edit::OriginCleared);
        assert_eq!(ring, data(None, &[[1, 0, 0]]));
    }

    #[test]
    fn other_blocks_toggle_a_cursor_at_their_offset_from_the_origin() {
        let mut ring = data(Some([5, 5, 5]), &[]);
        assert_eq!(edit(&mut ring, [6, 5, 4]), Edit::Added);
        assert_eq!(ring.cursors, vec![[1, 0, -1]]);
        assert_eq!(edit(&mut ring, [5, 7, 5]), Edit::Added);
        assert_eq!(ring.cursors, vec![[1, 0, -1], [0, 2, 0]]);
        assert_eq!(edit(&mut ring, [6, 5, 4]), Edit::Removed);
        assert_eq!(ring.cursors, vec![[0, 2, 0]]);
    }

    #[test]
    fn the_limit_refuses_a_new_cursor_but_still_removes_one() {
        let full: Vec<[i32; 3]> = (0..MAX_CURSORS as i32).map(|x| [x + 1, 0, 0]).collect();
        let mut ring = data(Some([0, 0, 0]), &full);
        assert_eq!(edit(&mut ring, [0, 9, 0]), Edit::LimitReached);
        assert_eq!(ring.cursors.len(), MAX_CURSORS);
        assert_eq!(edit(&mut ring, [1, 0, 0]), Edit::Removed);
        assert_eq!(ring.cursors.len(), MAX_CURSORS - 1);
        assert_eq!(edit(&mut ring, [0, 9, 0]), Edit::Added);
        assert_eq!(ring.cursors.len(), MAX_CURSORS);
    }

    #[test]
    fn an_origin_at_a_negative_height_is_still_bound() {
        let mut ring = data(None, &[]);
        edit(&mut ring, [0, -64, 0]);
        assert_eq!(ring.origin, Some([0, -64, 0]));
        assert_eq!(edit(&mut ring, [0, -64, 0]), Edit::OriginCleared);
    }

    #[test]
    fn targets_offset_every_cursor_from_the_clicked_block() {
        let cursors = [[1, 0, 0], [0, -1, 2], [-3, 3, -3]];
        let got: Vec<_> = targets([10, 20, 30], &cursors).collect();
        assert_eq!(got, vec![[11, 20, 30], [10, 19, 32], [7, 23, 27]]);
        assert_eq!(targets([1, 2, 3], &[]).count(), 0);
    }

    #[test]
    fn wireframes_follow_the_origin_when_set_else_the_looked_at_block() {
        let ring = data(Some([100, 70, 100]), &[[1, 0, 0], [0, 1, 0]]);
        assert_eq!(
            wireframes(&ring, [0, 0, 0]),
            vec![[101, 70, 100], [100, 71, 100]]
        );
        let unbound = data(None, &[[1, 0, 0], [0, 1, 0]]);
        assert_eq!(
            wireframes(&unbound, [8, 9, 10]),
            vec![[9, 9, 10], [8, 10, 10]]
        );
        assert!(wireframes(&data(None, &[]), [8, 9, 10]).is_empty());
    }

    #[test]
    fn hit_point_keeps_the_fraction_inside_the_target_block() {
        assert_eq!(hit_point([4, 5, 6], [0.25, 1.5, 2.75]), [4.25, 5.5, 6.75]);
        assert_eq!(hit_point([4, 5, 6], [-0.25, -1.5, 3.0]), [4.75, 5.5, 6.0]);
    }

    #[test]
    fn place_slots_cover_the_main_inventory_and_the_off_hand_only() {
        assert_eq!(place_slot(0), Some(0));
        assert_eq!(place_slot(35), Some(35));
        assert_eq!(place_slot(36), None);
        assert_eq!(place_slot(39), None);
        assert_eq!(place_slot(40), Some(OFFHAND_SLOT));
        assert_eq!(place_slot(41), None);
    }

    #[test]
    fn faces_map_to_directions_and_reject_non_axis_normals() {
        assert_eq!(face_of([0, 1, 0]).map(|(d, _)| d), Some(Direction::Up));
        assert_eq!(face_of([0, -1, 0]).map(|(d, _)| d), Some(Direction::Down));
        assert_eq!(face_of([0, 0, -1]).map(|(d, _)| d), Some(Direction::North));
        assert_eq!(face_of([0, 0, 1]).map(|(d, _)| d), Some(Direction::South));
        assert_eq!(face_of([-1, 0, 0]).map(|(d, _)| d), Some(Direction::West));
        assert_eq!(face_of([1, 0, 0]).map(|(d, _)| d), Some(Direction::East));
        assert!(face_of([1, 1, 0]).is_none());
        assert!(face_of([0, 0, 0]).is_none());
    }

    #[test]
    fn torches_have_wall_variants_and_other_blocks_do_not() {
        assert_eq!(
            wall_variant("minecraft:torch"),
            Some("minecraft:wall_torch")
        );
        assert_eq!(
            wall_variant("minecraft:soul_torch"),
            Some("minecraft:soul_wall_torch")
        );
        assert_eq!(wall_variant("minecraft:stone"), None);
    }

    #[test]
    fn saved_state_round_trips_in_upstreams_layout() {
        let ring = data(Some([3, -4, 5]), &[[1, 0, 0], [0, -2, 7]]);
        let mut nbt = Compound::new();
        ring.write_into(&mut nbt);
        assert_eq!(LokiData::read(&nbt), ring);
        let Some(Tag::Compound(list)) = nbt.get(&key(KEY_CURSOR_LIST)) else {
            panic!("no cursorList");
        };
        assert_eq!(read_int(list, KEY_CURSOR_COUNT), 2);
        let Some(Tag::Compound(second)) = list.get(&key("cursor1")) else {
            panic!("no cursor1");
        };
        assert_eq!(read_offset(second), [0, -2, 7]);
        assert_eq!(read_int(&nbt, KEY_X_ORIGIN), 3);
        assert_eq!(read_int(&nbt, KEY_Y_ORIGIN), -4);
        assert_eq!(read_int(&nbt, KEY_Z_ORIGIN), 5);
    }

    #[test]
    fn writing_an_unbound_origin_stores_the_unbound_marker() {
        let mut nbt = Compound::new();
        write_origin(&mut nbt, None);
        assert_eq!(read_int(&nbt, KEY_X_ORIGIN), 0);
        assert_eq!(read_int(&nbt, KEY_Y_ORIGIN), i32::MIN);
        assert_eq!(read_int(&nbt, KEY_Z_ORIGIN), 0);
        assert_eq!(read_origin(&nbt), None);
    }

    #[test]
    fn writing_leaves_the_soulbind_and_other_keys_alone() {
        let mut nbt = compound(vec![
            ("soulbindUUID", Tag::String("abc".into())),
            ("other", Tag::Int(7)),
        ]);
        data(Some([1, 2, 3]), &[[1, 1, 1]]).write_into(&mut nbt);
        assert_eq!(
            nbt.get(&key("soulbindUUID")),
            Some(&Tag::String("abc".into()))
        );
        assert_eq!(read_int(&nbt, "other"), 7);
    }

    #[test]
    fn an_empty_compound_reads_as_an_unset_ring() {
        assert_eq!(LokiData::read(&Compound::new()), LokiData::default());
    }

    #[test]
    fn writing_an_empty_list_stores_a_zero_count() {
        let mut nbt = Compound::new();
        write_cursors(&mut nbt, &[]);
        let Some(Tag::Compound(list)) = nbt.get(&key(KEY_CURSOR_LIST)) else {
            panic!("no cursorList");
        };
        assert_eq!(read_int(list, KEY_CURSOR_COUNT), 0);
        assert!(read_cursors(&nbt).is_empty());
    }

    #[test]
    fn a_missing_cursor_entry_is_skipped_and_the_rest_are_kept() {
        let mut list = Compound::new();
        list.insert(key(KEY_CURSOR_COUNT), Tag::Int(3));
        let entry = |x| {
            compound(vec![
                (KEY_X_OFFSET, Tag::Int(x)),
                (KEY_Y_OFFSET, Tag::Int(0)),
                (KEY_Z_OFFSET, Tag::Int(0)),
            ])
        };
        list.insert(key("cursor0"), Tag::Compound(entry(1)));
        list.insert(key("cursor2"), Tag::Compound(entry(3)));
        let mut nbt = Compound::new();
        nbt.insert(key(KEY_CURSOR_LIST), Tag::Compound(list));
        assert_eq!(read_cursors(&nbt), vec![[1, 0, 0], [3, 0, 0]]);
    }

    #[test]
    fn a_count_past_the_limit_or_below_zero_cannot_read_more_than_the_limit() {
        for count in [-5, i32::MAX] {
            let mut list = Compound::new();
            list.insert(key(KEY_CURSOR_COUNT), Tag::Int(count));
            let mut nbt = Compound::new();
            nbt.insert(key(KEY_CURSOR_LIST), Tag::Compound(list));
            assert!(read_cursors(&nbt).len() <= MAX_CURSORS);
        }
    }

    #[test]
    fn a_cursor_list_of_the_wrong_type_reads_as_empty() {
        let nbt = compound(vec![(KEY_CURSOR_LIST, Tag::Int(4))]);
        assert!(read_cursors(&nbt).is_empty());
    }

    #[test]
    fn the_origin_needs_an_int_height() {
        let wrong = compound(vec![(KEY_Y_ORIGIN, Tag::String("64".into()))]);
        assert_eq!(read_origin(&wrong), None);
        let ok = compound(vec![(KEY_Y_ORIGIN, Tag::Int(64))]);
        assert_eq!(read_origin(&ok), Some([0, 64, 0]));
    }

    #[test]
    fn the_break_guard_blocks_re_entry_until_dropped() {
        let outer = BreakGuard::enter().expect("first entry");
        assert!(BreakGuard::enter().is_none());
        drop(outer);
        assert!(BreakGuard::enter().is_some());
    }

    #[test]
    fn the_break_guard_is_released_after_a_panic() {
        let result = std::panic::catch_unwind(|| {
            let _guard = BreakGuard::enter().expect("entry");
            panic!("break failed");
        });
        assert!(result.is_err());
        assert!(BreakGuard::enter().is_some());
    }

    #[test]
    fn the_ring_id_is_the_relic_tables() {
        assert_eq!(ID, "botania:loki_ring");
        assert!(super::super::relic::is_relic_id(ID));
    }

    #[test]
    fn the_custom_data_component_matches_the_relic_binding_codec() {
        assert_eq!(CustomDataComponent.id(), "minecraft:custom_data");
        let nbt = compound(vec![("a", Tag::Int(1))]);
        let tag = CustomDataComponent.encode(nbt.clone());
        assert_eq!(CustomDataComponent.decode(&tag), Some(nbt));
        assert_eq!(CustomDataComponent.decode(&Tag::Int(1)), None);
    }
}
