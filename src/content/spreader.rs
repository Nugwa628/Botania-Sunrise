//! The mana spreader (`ManaSpreaderBlockEntity`): fires 160-mana bursts along the axis it was placed facing.
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockPart, Compound,
    ItemKey, ItemPart, LevelRef, OnBlockPlacedByEvent, Registrar, RegistrationContext, ServerHost,
    Tag,
};

use crate::content::pool;
use crate::mana::{self, ManaBlock, ManaReceiver};
use crate::module::BotaniaModule;
use crate::runtime::{
    self, BurstTarget, SPREADER_CAPACITY, Spreader, aim_away_from, aim_direction,
};
use crate::state::{
    self, KEY_MANA, key, non_negative, read_bool, read_float, read_int, saturating_i32,
};

/// `BotaniaBlocks.MANA_SPREADER`, the block and its item.
pub const ID: &str = "botania:mana_spreader";
const TYPE: &str = "mana_spreader";
const NAME: &str = "Mana Spreader";

/// Upstream's saved keys.
pub const KEY_ROTATION_X: &str = "rotationX";
pub const KEY_ROTATION_Y: &str = "rotationY";
pub const KEY_CAN_SHOOT: &str = "canShootBurst";
pub const KEY_TICKS_LEFT: &str = "ticksLeft";
pub const KEY_PAYLOAD: &str = "payload";
pub const KEY_ARRIVAL: &str = "arrival";

/// How far a spreader looks for its receiver along its aim (past every burst's useful range).
const RECEIVER_SCAN: i32 = 16;

pub static BLOCK: ManaBlock = ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt)));

static ITEM: OnceLock<ItemKey> = OnceLock::new();

/// The spreader item's key, once registered.
#[must_use]
pub fn item() -> Option<ItemKey> {
    ITEM.get().copied()
}

/// A saved spreader: its mana and burst ([`Spreader`]) plus upstream's aim degree pair.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SavedSpreader {
    pub spreader: Spreader,
    pub rotation_x: f32,
    pub rotation_y: f32,
}

impl SavedSpreader {
    /// The axis the spreader fires along.
    #[must_use]
    pub fn aim(&self) -> [i32; 3] {
        aim_direction(self.rotation_x, self.rotation_y)
    }
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedSpreader {
    SavedSpreader {
        spreader: Spreader {
            mana: read_int(nbt, KEY_MANA).clamp(0, SPREADER_CAPACITY),
            can_shoot: read_bool(nbt, KEY_CAN_SHOOT, true),
            ticks_left: non_negative(read_int(nbt, KEY_TICKS_LEFT)),
            payload: read_int(nbt, KEY_PAYLOAD).max(0),
            arrival: read_int(nbt, KEY_ARRIVAL).max(0),
        },
        rotation_x: read_float(nbt, KEY_ROTATION_X),
        rotation_y: read_float(nbt, KEY_ROTATION_Y),
    }
}

/// The mana and burst fields; only placement and `/botania aim` write the aim ([`aim_fields`]).
#[must_use]
pub fn fields(spreader: &Spreader) -> Vec<(&'static str, Tag)> {
    vec![
        (KEY_MANA, Tag::Int(spreader.mana)),
        (KEY_CAN_SHOOT, Tag::Byte(i8::from(spreader.can_shoot))),
        (
            KEY_TICKS_LEFT,
            Tag::Int(saturating_i32(spreader.ticks_left)),
        ),
        (KEY_PAYLOAD, Tag::Int(spreader.payload)),
        (KEY_ARRIVAL, Tag::Int(spreader.arrival)),
    ]
}

/// The aim as upstream saves it (`rotationX`, `rotationY`), for an axis.
#[must_use]
pub fn aim_fields(aim: [i32; 3]) -> Compound {
    let (rotation_x, rotation_y) = runtime::rotation_for_aim(aim);
    rotation_fields(rotation_x, rotation_y)
}

fn rotation_fields(rotation_x: f32, rotation_y: f32) -> Compound {
    let mut data = Compound::new();
    data.insert(key(KEY_ROTATION_X), Tag::Float(rotation_x.to_bits()));
    data.insert(key(KEY_ROTATION_Y), Tag::Float(rotation_y.to_bits()));
    data
}

/// Turn the spreader at `pos` to `aim` and send the new aim to clients (the renderer reads it).
pub fn set_aim(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], aim: [i32; 3]) -> bool {
    let changed = state::merge_data(host, level, pos, aim_fields(aim));
    if let Some(entity) = host.block_entity(level, pos) {
        let _ = entity.sync(host);
    }
    changed
}

/// `/botania info`'s spreader line; `receiver` is the traced target, if any.
#[must_use]
pub fn readout_line(
    saved: &SavedSpreader,
    pos: [i32; 3],
    receiver: Option<[i32; 3]>,
    time: i64,
) -> String {
    let receiver = receiver.map_or_else(|| "none".to_owned(), |at| format!("{at:?}"));
    format!(
        "{NAME} at {pos:?}: {}/{SPREADER_CAPACITY} mana, aim {:?}, in flight {}, receiver {receiver}, t={time}",
        saved.spreader.mana,
        saved.aim(),
        !saved.spreader.can_shoot,
    )
}

/// `/botania aim`'s six axis words.
#[must_use]
pub fn axis_from_name(name: &str) -> Option<[i32; 3]> {
    match name {
        "north" => Some([0, 0, -1]),
        "south" => Some([0, 0, 1]),
        "east" => Some([1, 0, 0]),
        "west" => Some([-1, 0, 0]),
        "up" => Some([0, 1, 0]),
        "down" => Some([0, -1, 0]),
        _ => None,
    }
}

impl ManaReceiver for SavedSpreader {
    fn current_mana(&self) -> i32 {
        self.spreader.mana
    }

    fn capacity(&self) -> i32 {
        SPREADER_CAPACITY
    }

    fn receive(&mut self, mana: i32) -> i32 {
        self.spreader.receive(mana)
    }

    /// `canReceiveManaFromBursts`: a spreader takes bursts, so spreaders chain.
    fn can_receive_from_bursts(&self) -> bool {
        true
    }

    fn readout(&self, pos: [i32; 3], time: i64) -> String {
        readout_line(self, pos, None, time)
    }
}

pub struct SpreaderModule;

impl BotaniaModule for SpreaderModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let item = r.item_key(ID);
        let _ = ITEM.set(item);
        let ty = r.block_entity_type(TYPE).blocks(&[ID]).build();
        let _ = r.block_entity_part(&ty, SpreaderPart);
        r.item_part(item, SpreaderPlacementPart);
    }
}

/// `commonTick` + `tryShootBurst`: land the burst in flight on its receiver, or fire a new one.
struct SpreaderPart;

#[mod_api::sunrise_part]
impl BlockPart for SpreaderPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for SpreaderPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, saved)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), read(view.nbt())))
        else {
            return;
        };
        let host = event.subject.host();
        let mut spreader = saved.spreader;
        // `checkForReceiver`: a spreader with no receiver in its path fires nothing.
        let receiver = find_receiver(host, level, pos, saved.aim());
        let room = SPREADER_CAPACITY - spreader.mana;
        let pulled = pool::pull_adjacent(
            host,
            level,
            pos,
            receiver.and_then(|target| target.pos),
            room,
        );
        spreader.receive(pulled);
        let tick = spreader.tick(receiver);
        if tick.arrived > 0
            && let Some(at) = receiver.and_then(|target| target.pos)
            && let Some(mut target) = mana::receiver_at(host, level, at)
            && !target.is_full()
        {
            target.receive(tick.arrived);
            state::merge_data(host, level, at, state::mana_field(target.current_mana()));
        }
        state::write_back(event, fields(&spreader));
    }

    /// The aim, for the client's renderer; placement and `/botania aim` sync after writing it.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let nbt = event.entity.nbt();
        Some(rotation_fields(
            read_float(nbt, KEY_ROTATION_X),
            read_float(nbt, KEY_ROTATION_Y),
        ))
    }
}

/// The first burst receiver along the aim, with the distance the burst flies and whether it is full.
fn find_receiver(
    host: &dyn mod_api::Host,
    level: mod_api::LevelRef,
    pos: [i32; 3],
    aim: [i32; 3],
) -> Option<BurstTarget> {
    (1..=RECEIVER_SCAN).find_map(|step| {
        let at = state::add(pos, aim.map(|d| d * step));
        let receiver = mana::receiver_at(host, level, at)?;
        Some(BurstTarget {
            distance: f64::from(step),
            full: receiver.is_full(),
            pos: Some(at),
        })
    })
}

/// `ManaSpreaderBlock.setPlacedBy`: the spreader fires the way its placer looked.
struct SpreaderPlacementPart;

#[mod_api::sunrise_part]
impl ItemPart for SpreaderPlacementPart {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        if !BLOCK.is_at(&*host, event.level, event.pos) {
            return;
        }
        let Some(placer) = event.placer else {
            return;
        };
        let [yaw, pitch] = placer.entity().rotation(&*host).unwrap_or([0.0, 0.0]);
        set_aim(host, event.level, event.pos, aim_away_from(yaw, pitch));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::compound;

    #[test]
    fn a_burst_in_flight_survives_a_save() {
        let mut spreader = Spreader {
            mana: 200,
            ..Spreader::new()
        };
        let target = BurstTarget {
            distance: 13.0,
            full: false,
            pos: None,
        };
        assert!(spreader.tick(Some(target)).fired);
        let mut nbt = compound(fields(&spreader));
        for (name, tag) in aim_fields([1, 0, 0]).iter() {
            nbt.insert(name.clone(), tag.clone());
        }
        let saved = read(&nbt);
        assert_eq!(saved.spreader, spreader);
        assert_eq!(saved.aim(), [1, 0, 0]);
        // The reloaded burst still lands its 136 after the rest of its flight.
        let mut reloaded = saved.spreader;
        let mut arrived = 0;
        for _ in 0..runtime::travel_ticks(13.0) {
            arrived += reloaded.tick(None).arrived;
        }
        assert_eq!(arrived, 136);
        assert!(reloaded.can_shoot);
    }

    #[test]
    fn every_axis_round_trips_through_the_saved_aim() {
        for name in ["north", "south", "east", "west", "up", "down"] {
            let aim = axis_from_name(name).unwrap();
            let saved = read(&aim_fields(aim));
            assert_eq!(saved.aim(), aim, "{name}");
        }
        assert_eq!(axis_from_name("sideways"), None);
    }

    #[test]
    fn a_spreader_receives_bursts() {
        let saved = read(&Compound::new());
        assert!(saved.can_receive_from_bursts());
        assert!(BLOCK.load(&Compound::new()).can_receive_from_bursts());
    }
}
