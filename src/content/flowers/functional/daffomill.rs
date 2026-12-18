//! Daffomill (`DaffomillBlockEntity`): blows the items in front of it along (s5.md §3; lane s5-func-b).
use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockHit, BlockPart,
    ClientHost, Compound, Direction, DrawContext, Host, ItemKey, ItemPart, LevelRef,
    OnBlockPlacedByEvent, Registrar, RegistrationContext, ServerHost, Tag,
};

use super::hopperhock::shared::{self, FlowerBlock};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::{self, BindTarget, FunctionalFlower, flower_readout};
use crate::content::wand::{BindableBlock, WandableBlock};
use crate::module::BotaniaModule;
use crate::state::{self, compound, key, read_bool, read_int};

/// `BotaniaFlowerBlocks.DAFFOMILL`.
pub const ID: &str = "botania:daffomill";
const FLOATING_ID: &str = "botania:floating_daffomill";
const TYPE: &str = "daffomill";
const NAME: &str = "Daffomill";

/// `DaffomillBlockEntity.getMaxMana`.
pub const MAX_MANA: i32 = 100;
/// `DaffomillBlockEntity.getColor`.
const HUD_COLOUR: u32 = 0xD8_BA00;
/// A wind lasts this many ticks and costs one mana (`Daffo:90–96`).
pub const WIND_TICKS: i32 = 20;
/// What a wind tick adds to an item's motion along the flower's facing (`Daffo:106–111`).
const PUSH: f64 = 0.05;
/// The box `aabbForOrientation` builds: half-width 2, half-height 3, length 16.
const HALF_WIDTH: i32 = 2;
const HALF_HEIGHT: i32 = 3;
const LENGTH: i32 = 16;

/// Upstream's saved keys.
pub const KEY_ORIENTATION: &str = "orientation";
pub const KEY_WIND_TICKS: &str = "windTicks";
pub const KEY_POWERED: &str = "powered";

pub static BLOCK: FlowerBlock = FlowerBlock::new(ID);
static FLOATING_BLOCK: FlowerBlock = FlowerBlock::new(FLOATING_ID);
static ITEM: std::sync::OnceLock<ItemKey> = std::sync::OnceLock::new();

fn is_at_any(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    BLOCK.is_at(host, level, pos) || FLOATING_BLOCK.is_at(host, level, pos)
}

/// A saved Daffomill: the base, the way it blows, the wind left and the last redstone state seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedDaffomill {
    pub flower: FunctionalFlower,
    pub orientation: Direction,
    pub wind_ticks: i32,
    pub powered: bool,
}

impl Default for SavedDaffomill {
    /// The constructor's state (`Daffo:40–44`): north, no wind.
    fn default() -> Self {
        Self {
            flower: FunctionalFlower {
                max_mana: MAX_MANA,
                ..FunctionalFlower::default()
            },
            orientation: Direction::North,
            wind_ticks: 0,
            powered: false,
        }
    }
}

/// `Direction.from3DDataValue`: `abs(value % 6)` into down, up, north, south, west, east.
#[must_use]
pub fn from_3d_data(value: i32) -> Direction {
    Direction::ALL[(value % 6).unsigned_abs() as usize]
}

/// `Direction.get3DDataValue`.
#[must_use]
pub const fn to_3d_data(direction: Direction) -> i32 {
    direction as i32
}

/// A horizontal facing from `Entity.getDirection`'s name.
#[must_use]
pub fn facing_from_name(name: &str) -> Option<Direction> {
    shared::horizontal(name)
}

/// The lower-case name a readout prints.
#[must_use]
pub const fn facing_name(direction: Direction) -> &'static str {
    match direction {
        Direction::Down => "down",
        Direction::Up => "up",
        Direction::North => "north",
        Direction::South => "south",
        Direction::West => "west",
        Direction::East => "east",
    }
}

/// A fresh block entity faces north; a saved one reads `orientation` as an int, so a missing key is down (`getInt` is 0).
#[must_use]
pub fn read(nbt: &Compound) -> SavedDaffomill {
    let has_state = nbt.get(&key(KEY_ORIENTATION)).is_some();
    SavedDaffomill {
        flower: FunctionalFlower::read(nbt, MAX_MANA),
        orientation: if has_state {
            from_3d_data(read_int(nbt, KEY_ORIENTATION))
        } else {
            Direction::North
        },
        wind_ticks: read_int(nbt, KEY_WIND_TICKS),
        powered: read_bool(nbt, KEY_POWERED, false),
    }
}

/// The fields [`read`] reads, in key order.
#[must_use]
pub fn fields(saved: &SavedDaffomill) -> Vec<(&'static str, Tag)> {
    let mut fields = saved.flower.fields();
    fields.push((KEY_ORIENTATION, Tag::Int(to_3d_data(saved.orientation))));
    fields.push((KEY_WIND_TICKS, Tag::Int(saved.wind_ticks)));
    fields.push((KEY_POWERED, Tag::Byte(i8::from(saved.powered))));
    fields
}

/// `/botania info`'s line (s5.md §9.1 item 5).
#[must_use]
pub fn readout(saved: &SavedDaffomill, pos: [i32; 3], time: i64) -> String {
    flower_readout(
        NAME,
        pos,
        saved.flower.mana,
        MAX_MANA,
        saved.flower.binding,
        &format!(
            "facing {}, wind {}, powered {}",
            facing_name(saved.orientation),
            saved.wind_ticks,
            saved.powered
        ),
        time,
    )
}

/// `aabbForOrientation` (`Daffo:92–126`): the box in front of the flower, `min` and `max`; none facing up or down.
#[must_use]
pub fn wind_box(orientation: Direction, [x, y, z]: [i32; 3]) -> Option<([f64; 3], [f64; 3])> {
    let (w, h, l) = (HALF_WIDTH, HALF_HEIGHT, LENGTH);
    let (min, max) = match orientation {
        Direction::North => ([x - w, y - h, z - l], [x + w + 1, y + h, z]),
        Direction::South => ([x - w, y - h, z + 1], [x + w + 1, y + h, z + l + 1]),
        Direction::West => ([x - l, y - h, z - w], [x, y + h, z + w + 1]),
        Direction::East => ([x + 1, y - h, z - w], [x + l + 1, y + h, z + w + 1]),
        Direction::Down | Direction::Up => return None,
    };
    Some((min.map(f64::from), max.map(f64::from)))
}

/// `getClockWise` for the four faces a wand turns it through; a vertical flower stays.
#[must_use]
pub const fn turned(orientation: Direction) -> Direction {
    shared::clockwise(orientation)
}

/// An item's motion after one wind tick: `+ 0.05 × facing` on each axis.
#[must_use]
pub fn pushed(motion: [f64; 3], orientation: Direction) -> [f64; 3] {
    let normal = orientation.normal();
    [0, 1, 2].map(|axis| motion[axis] + f64::from(normal[axis]) * PUSH)
}

impl SavedDaffomill {
    /// `isRedstonePowered` (`Daffo:178–186`): the last `redstoneSignal` seen, kept and synced when it changes.
    fn redstone_powered(&mut self, sync: &mut bool) -> bool {
        let now = self.flower.redstone_signal != 0;
        if now != self.powered {
            self.powered = now;
            *sync = true;
        }
        self.powered
    }

    /// The wind's state machine (`Daffo:90–123`), before any item is touched: answers whether to sync and whether this tick blows.
    #[must_use]
    pub fn step(&mut self) -> (bool, bool) {
        let mut sync = false;
        if self.wind_ticks == 0 && self.flower.mana > 0 {
            self.wind_ticks = WIND_TICKS;
            self.flower.add_mana(-1);
            sync = true;
        }
        let mut blows = false;
        if self.wind_ticks > 0 && !self.redstone_powered(&mut sync) {
            blows = true;
            self.wind_ticks -= 1;
        }
        (sync, blows)
    }

    /// One server tick (`Daffo:55–123`); answers whether to sync.
    fn tick(&mut self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
        let sync = self.flower.tick_base(host, level, pos, true);
        let (stepped, blows) = self.step();
        if blows {
            self.blow(host, level, pos);
        }
        sync | stepped
    }

    /// The wind: every item in the box that `canInteractWithImmediate` gets pushed along the facing.
    fn blow(&self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
        let Some((min, max)) = wind_box(self.orientation, pos) else {
            return;
        };
        let delay = shared::modulated_delay(&*host, level, pos);
        for item in shared::item_entities_in(host, level, min, max) {
            if !shared::can_interact(&*host, item, delay) {
                continue;
            }
            let entity = item.entity();
            if let Some(motion) = entity.delta_movement(&*host) {
                let _ = entity.set_delta_movement(host, pushed(motion, self.orientation));
            }
        }
    }
}

pub struct DaffomillModule;

impl BotaniaModule for DaffomillModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&DaffomillWand)
    }

    fn wandable(&self) -> Option<&'static dyn WandableBlock> {
        Some(&DaffomillWand)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&DaffomillWand)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        if !is_at_any(host, level, pos) {
            return None;
        }
        let nbt = host.block_entity(level, pos)?.data(host)?;
        Some(readout(
            &read(&nbt),
            pos,
            level.game_time(host).unwrap_or(0),
        ))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        FLOATING_BLOCK.register(r);
        shared::register_shared(r);
        let item = r.item_key(ID);
        let _ = ITEM.set(item);
        let floating_item = r.item_key(FLOATING_ID);
        let ty = r.block_entity_type(TYPE).blocks(&[ID, FLOATING_ID]).build();
        let _ = r.block_entity_part(&ty, DaffomillPart);
        r.item_part(item, DaffomillPlacementPart);
        r.item_part(floating_item, DaffomillPlacementPart);
    }
}

/// The Daffomill's wand side: `WandBindable`, `Wandable` and the default `BindableFlowerWandHud`.
struct DaffomillWand;

impl BindableBlock for DaffomillWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        is_at_any(host, level, pos)
    }

    /// `Bindable:140`: always.
    fn can_select(&self, _: &dyn Host, _: LevelRef, _: [i32; 3], _: u128) -> bool {
        true
    }

    fn bind_to(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        target: [i32; 3],
    ) -> bool {
        flowers::bind_to(host, level, pos, BindTarget::Pool, target)
    }
}

impl WandableBlock for DaffomillWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        is_at_any(host, level, pos)
    }

    /// `onUsedByWand` (`Daffo:213–224`): a sneaking player turns it a quarter clockwise and syncs; no player or any other click fails.
    fn on_used_by_wand(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        player: Option<u128>,
        sneaking: bool,
        _: BlockHit,
    ) -> bool {
        if player.is_none() || !sneaking {
            return false;
        }
        let Some(entity) = host.block_entity(level, pos) else {
            return false;
        };
        let Some(nbt) = entity.data(&*host) else {
            return false;
        };
        let next = turned(read(&nbt).orientation);
        let turn = compound(vec![(KEY_ORIENTATION, Tag::Int(to_3d_data(next)))]);
        if state::merge_data(host, level, pos, turn) {
            let _ = entity.sync(host);
        }
        true
    }
}

impl WandHudBlock for DaffomillWand {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCK.is_at(host, level, pos)
    }

    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        if data.get(&key(state::KEY_MANA)).is_none() {
            return;
        }
        let saved = read(data);
        shared::draw_hud(
            host,
            draw,
            level,
            pos,
            ID,
            HUD_COLOUR,
            &saved.flower,
            shared::BoxExtra::default(),
        );
    }
}

/// `SpecialFlowerBlockEntity.commonTick` for the Daffomill: the base tick, then the wind.
struct DaffomillPart;

#[mod_api::sunrise_part]
impl BlockPart for DaffomillPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for DaffomillPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, mut saved)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), read(view.nbt())))
        else {
            return;
        };
        let sync = saved.tick(event.subject.host(), level, pos);
        state::write_back(event, fields(&saved));
        if sync && let Some(handle) = event.subject.with_view(|view| view.handle()) {
            let _ = handle.sync(event.subject.host());
        }
    }

    /// `writeToPacketNBT`: the flower's fields, `orientation`, `windTicks` and `powered`, for the wand HUD.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let saved = read(event.entity.nbt());
        let mut out = saved.flower.update_fields();
        out.push((KEY_ORIENTATION, Tag::Int(to_3d_data(saved.orientation))));
        out.push((KEY_WIND_TICKS, Tag::Int(saved.wind_ticks)));
        out.push((KEY_POWERED, Tag::Byte(i8::from(saved.powered))));
        Some(crate::content::flowers::floating::with_floating(
            event.entity.nbt(),
            compound(out),
        ))
    }
}

/// `setPlacedBy` (`Daffo:128–129`): the flower blows the way its placer faces.
struct DaffomillPlacementPart;

#[mod_api::sunrise_part]
impl ItemPart for DaffomillPlacementPart {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        if !is_at_any(&*host, event.level, event.pos) {
            return;
        }
        let Some(placer) = event.placer else {
            return;
        };
        let Some(facing) = placer
            .body(&*host)
            .and_then(|b| b.entity().direction(&*host))
            .and_then(facing_from_name)
        else {
            return;
        };
        let face = compound(vec![(KEY_ORIENTATION, Tag::Int(to_3d_data(facing)))]);
        if state::merge_data(host, event.level, event.pos, face)
            && let Some(entity) = host.block_entity(event.level, event.pos)
        {
            let _ = entity.sync(host);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::flowers::KEY_BINDING;
    use crate::state::KEY_MANA;

    fn saved(orientation: Direction) -> SavedDaffomill {
        SavedDaffomill {
            flower: FunctionalFlower {
                mana: 50,
                max_mana: MAX_MANA,
                binding: Some([4, 64, -2]),
                ticks_existed: 9,
                redstone_signal: 0,
            },
            orientation,
            wind_ticks: 13,
            powered: true,
        }
    }

    #[test]
    fn every_orientation_round_trips() {
        for direction in Direction::ALL {
            let flower = saved(direction);
            assert_eq!(read(&compound(fields(&flower))), flower);
        }
    }

    #[test]
    fn orientation_is_saved_as_the_three_d_data_value() {
        for (direction, value) in [
            (Direction::Down, 0),
            (Direction::Up, 1),
            (Direction::North, 2),
            (Direction::South, 3),
            (Direction::West, 4),
            (Direction::East, 5),
        ] {
            let nbt = compound(fields(&saved(direction)));
            assert_eq!(nbt.get(&key(KEY_ORIENTATION)), Some(&Tag::Int(value)));
            assert_eq!(from_3d_data(value), direction);
        }
        assert_eq!(from_3d_data(6), Direction::Down);
        assert_eq!(from_3d_data(-3), Direction::South);
    }

    #[test]
    fn the_saved_keys_are_upstream_s() {
        let nbt = compound(fields(&saved(Direction::West)));
        assert_eq!(nbt.get(&key(KEY_WIND_TICKS)), Some(&Tag::Int(13)));
        assert_eq!(nbt.get(&key(KEY_POWERED)), Some(&Tag::Byte(1)));
        assert_eq!(nbt.get(&key(KEY_MANA)), Some(&Tag::Int(50)));
        assert!(nbt.get(&key(KEY_BINDING)).is_some());
    }

    #[test]
    fn a_fresh_flower_faces_north_with_no_wind() {
        let fresh = read(&Compound::new());
        assert_eq!(fresh, SavedDaffomill::default());
        assert_eq!(fresh.orientation, Direction::North);
        assert_eq!((fresh.wind_ticks, fresh.powered), (0, false));
        assert_eq!(fresh.flower.max_mana, 100);
    }

    #[test]
    fn a_saved_flower_without_an_orientation_key_reads_as_getint_would() {
        let nbt = compound(vec![(KEY_WIND_TICKS, Tag::Int(3))]);
        assert_eq!(read(&nbt).orientation, Direction::North);
        let zero = compound(vec![(KEY_ORIENTATION, Tag::Int(0))]);
        assert_eq!(read(&zero).orientation, Direction::Down);
    }

    #[test]
    fn mana_reads_clamped_to_the_cap() {
        let nbt = compound(vec![(KEY_MANA, Tag::Int(900))]);
        assert_eq!(read(&nbt).flower.mana, 100);
    }

    #[test]
    fn the_wand_turns_clockwise_through_the_compass() {
        let mut facing = Direction::North;
        let mut seen = Vec::new();
        for _ in 0..4 {
            facing = turned(facing);
            seen.push(facing);
        }
        assert_eq!(
            seen,
            [
                Direction::East,
                Direction::South,
                Direction::West,
                Direction::North
            ]
        );
        assert_eq!(turned(Direction::Up), Direction::Up);
        assert_eq!(turned(Direction::Down), Direction::Down);
    }

    #[test]
    fn the_box_runs_sixteen_blocks_from_the_flower() {
        let at = [10, 64, 20];
        assert_eq!(
            wind_box(Direction::North, at),
            Some(([8.0, 61.0, 4.0], [13.0, 67.0, 20.0]))
        );
        assert_eq!(
            wind_box(Direction::South, at),
            Some(([8.0, 61.0, 21.0], [13.0, 67.0, 37.0]))
        );
        assert_eq!(
            wind_box(Direction::West, at),
            Some(([-6.0, 61.0, 18.0], [10.0, 67.0, 23.0]))
        );
        assert_eq!(
            wind_box(Direction::East, at),
            Some(([11.0, 61.0, 18.0], [27.0, 67.0, 23.0]))
        );
    }

    #[test]
    fn a_vertical_flower_blows_nowhere() {
        assert_eq!(wind_box(Direction::Up, [0, 0, 0]), None);
        assert_eq!(wind_box(Direction::Down, [0, 0, 0]), None);
    }

    #[test]
    fn the_box_starts_at_the_flower_s_face_and_is_sixteen_long() {
        let at = [0, 64, 0];
        for direction in [
            Direction::North,
            Direction::South,
            Direction::West,
            Direction::East,
        ] {
            let Some((min, max)) = wind_box(direction, at) else {
                panic!("a horizontal facing has a box");
            };
            let [nx, _, nz] = direction.normal();
            let axis = if nx == 0 { 2 } else { 0 };
            let step = f64::from(nx + nz);
            assert_eq!(max[axis] - min[axis], 16.0);
            assert_eq!(max[1] - min[1], 6.0);
            let across = 2 - axis;
            assert_eq!(max[across] - min[across], 5.0);
            let near = if step > 0.0 { min[axis] } else { max[axis] };
            assert_eq!(near, if step > 0.0 { 1.0 } else { 0.0 });
        }
    }

    #[test]
    fn the_wind_adds_five_hundredths_along_the_facing() {
        assert_eq!(pushed([0.0, 0.1, 0.0], Direction::North), [0.0, 0.1, -0.05]);
        assert_eq!(pushed([0.2, 0.0, 0.0], Direction::East), [0.25, 0.0, 0.0]);
        assert_eq!(pushed([0.0, 0.0, 0.0], Direction::West), [-0.05, 0.0, 0.0]);
        assert_eq!(pushed([0.0, 0.0, 0.3], Direction::South), [0.0, 0.0, 0.35]);
        assert_eq!(pushed([0.0, 0.0, 0.0], Direction::Up), [0.0, 0.05, 0.0]);
    }

    #[test]
    fn a_placer_s_facing_names_map_to_directions() {
        assert_eq!(facing_from_name("north"), Some(Direction::North));
        assert_eq!(facing_from_name("east"), Some(Direction::East));
        assert_eq!(facing_from_name("up"), None);
        assert_eq!(facing_from_name(""), None);
    }

    #[test]
    fn redstone_stops_the_wind_and_the_last_state_is_kept() {
        let mut flower = saved(Direction::North);
        flower.powered = false;
        flower.flower.redstone_signal = 9;
        let mut sync = false;
        assert!(flower.redstone_powered(&mut sync));
        assert!(sync && flower.powered);
        flower.flower.redstone_signal = 0;
        sync = false;
        assert!(!flower.redstone_powered(&mut sync));
        assert!(sync && !flower.powered);
        sync = false;
        assert!(!flower.redstone_powered(&mut sync));
        assert!(!sync);
    }

    fn winding(mana: i32, signal: i32) -> SavedDaffomill {
        let mut flower = SavedDaffomill::default();
        flower.flower.mana = mana;
        flower.flower.redstone_signal = signal;
        flower
    }

    #[test]
    fn a_wind_costs_one_mana_and_blows_twenty_ticks() {
        let mut flower = winding(3, 0);
        let mut blown = 0;
        let mut starts = 0;
        for _ in 0..20 {
            let (sync, blows) = flower.step();
            starts += i32::from(sync);
            blown += i32::from(blows);
        }
        assert_eq!((blown, starts), (20, 1));
        assert_eq!((flower.flower.mana, flower.wind_ticks), (2, 0));
    }

    #[test]
    fn the_next_wind_starts_on_the_tick_after_the_last_one_ends() {
        let mut flower = winding(2, 0);
        for _ in 0..20 {
            let _ = flower.step();
        }
        assert_eq!(flower.wind_ticks, 0);
        let (sync, blows) = flower.step();
        assert!(sync && blows);
        assert_eq!((flower.flower.mana, flower.wind_ticks), (0, 19));
    }

    #[test]
    fn with_no_mana_there_is_no_wind() {
        let mut flower = winding(0, 0);
        assert_eq!(flower.step(), (false, false));
        assert_eq!(flower.wind_ticks, 0);
    }

    #[test]
    fn a_wind_in_progress_outlives_the_mana() {
        let mut flower = winding(1, 0);
        let _ = flower.step();
        assert_eq!(flower.flower.mana, 0);
        let mut blown = 1;
        while flower.wind_ticks > 0 {
            blown += i32::from(flower.step().1);
        }
        assert_eq!(blown, 20);
        assert_eq!(flower.step(), (false, false));
    }

    #[test]
    fn redstone_pauses_the_wind_without_spending_it() {
        let mut flower = winding(1, 0);
        for _ in 0..5 {
            let _ = flower.step();
        }
        assert_eq!(flower.wind_ticks, 15);
        flower.flower.redstone_signal = 15;
        for _ in 0..10 {
            assert!(!flower.step().1);
        }
        assert_eq!(flower.wind_ticks, 15);
        assert!(flower.powered);
        flower.flower.redstone_signal = 0;
        assert!(flower.step().1);
        assert_eq!(flower.wind_ticks, 14);
    }

    #[test]
    fn redstone_before_the_first_wind_still_pays_for_it() {
        let mut flower = winding(5, 3);
        let (sync, blows) = flower.step();
        assert!(sync && !blows);
        assert_eq!((flower.flower.mana, flower.wind_ticks), (4, 20));
    }

    #[test]
    fn the_readout_matches_the_slice_five_format() {
        assert_eq!(
            readout(&saved(Direction::East), [1, 64, -3], 99),
            "Daffomill at [1, 64, -3]: 50/100 mana, binding [4, 64, -2], facing east, wind 13, powered true, t=99"
        );
        let mut idle = SavedDaffomill::default();
        idle.flower.mana = 0;
        assert_eq!(
            readout(&idle, [0, 70, 0], 7),
            "Daffomill at [0, 70, 0]: 0/100 mana, binding none, facing north, wind 0, powered false, t=7"
        );
    }

    #[test]
    fn the_update_tag_clears_a_binding_on_the_client() {
        let mut unbound = saved(Direction::North);
        unbound.flower.binding = None;
        let tag = compound(unbound.flower.update_fields());
        assert_eq!(
            tag.get(&key(KEY_BINDING)),
            Some(&Tag::Compound(Compound::new()))
        );
    }
}
