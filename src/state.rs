//! The saved state of the three block entities, and the harness's text.
//!
//! Every field a block entity keeps lives in its own saved compound, under upstream's NBT key
//! (`saveAdditional` / `writeToPacketNBT`), so a chunk save carries it and a reload reads it back:
//! the flower's mana, burn and age, the spreader's mana, aim and the burst in flight, the pool's
//! mana. This module turns a [`Compound`] into the [`runtime`] structs and back, and formats the
//! `/botania` readouts. It has no host calls, so `cargo test` covers it.
use mod_api::{Compound, JavaString, Tag};

use crate::runtime::{
    self, ENDOFLAME_MAX_MANA, Endoflame, POOL_CAPACITY, Pool, SPREADER_CAPACITY, Spreader,
    aim_direction,
};

/// Upstream's saved keys.
pub const KEY_MANA: &str = "mana";
pub const KEY_BURN_TIME: &str = "burnTime";
pub const KEY_AGE: &str = "age";
pub const KEY_ROTATION_X: &str = "rotationX";
pub const KEY_ROTATION_Y: &str = "rotationY";
pub const KEY_CAN_SHOOT: &str = "canShootBurst";
pub const KEY_TICKS_LEFT: &str = "ticksLeft";
pub const KEY_PAYLOAD: &str = "payload";
pub const KEY_ARRIVAL: &str = "arrival";

/// A saved spreader: its mana and burst ([`Spreader`]) plus the aim upstream keeps as a degree
/// pair.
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

// ---------------------------------------------------------------------------
// Compound <-> runtime
// ---------------------------------------------------------------------------

#[must_use]
pub fn read_endoflame(nbt: &Compound) -> Endoflame {
    Endoflame {
        mana: read_int(nbt, KEY_MANA).clamp(0, ENDOFLAME_MAX_MANA),
        burn_time: non_negative(read_int(nbt, KEY_BURN_TIME)),
        age: non_negative(read_int(nbt, KEY_AGE)),
    }
}

/// The fields [`read_endoflame`] reads, in key order.
#[must_use]
pub fn endoflame_fields(flower: &Endoflame) -> Vec<(&'static str, Tag)> {
    vec![
        (KEY_MANA, Tag::Int(flower.mana)),
        (KEY_BURN_TIME, Tag::Int(saturating_i32(flower.burn_time))),
        // The age only feeds a `% 2` gate; wrap it so a long-lived flower never saturates.
        (KEY_AGE, Tag::Int((flower.age % (1 << 30)) as i32)),
    ]
}

#[must_use]
pub fn read_spreader(nbt: &Compound) -> SavedSpreader {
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

/// The spreader's mana and burst fields. The aim is written only by placement and
/// `/botania aim` ([`aim_fields`]), so a tick never rewrites it.
#[must_use]
pub fn spreader_fields(spreader: &Spreader) -> Vec<(&'static str, Tag)> {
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
    let mut data = Compound::new();
    data.insert(key(KEY_ROTATION_X), Tag::Float(rotation_x.to_bits()));
    data.insert(key(KEY_ROTATION_Y), Tag::Float(rotation_y.to_bits()));
    data
}

#[must_use]
pub fn read_pool(nbt: &Compound) -> Pool {
    Pool {
        mana: read_int(nbt, KEY_MANA).clamp(0, POOL_CAPACITY),
    }
}

/// A one-field compound `{mana: n}`, merged into a neighbour's saved data.
#[must_use]
pub fn mana_field(mana: i32) -> Compound {
    let mut data = Compound::new();
    data.insert(key(KEY_MANA), Tag::Int(mana));
    data
}

// ---------------------------------------------------------------------------
// The harness surface
// ---------------------------------------------------------------------------

/// Which of the three blocks a position holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Endoflame,
    Spreader,
    Pool,
}

impl Kind {
    /// The block's mana capacity.
    #[must_use]
    pub fn capacity(self) -> i32 {
        match self {
            Self::Endoflame => ENDOFLAME_MAX_MANA,
            Self::Spreader => SPREADER_CAPACITY,
            Self::Pool => POOL_CAPACITY,
        }
    }

    /// The block's English name, as the readout starts.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Endoflame => "Endoflame",
            Self::Spreader => "Mana Spreader",
            Self::Pool => "Mana Pool",
        }
    }
}

/// `/botania info`'s line for a block, from its saved compound and the level's game time.
///
/// - `Endoflame at [x, y, z]: M/300 mana, burn B ticks, t=T`
/// - `Mana Spreader at [x, y, z]: M/1000 mana, aim [dx, dy, dz], in flight F, ticks left L, arrival A, t=T`
/// - `Mana Pool at [x, y, z]: M/1000000 mana, t=T`
#[must_use]
pub fn readout(kind: Kind, pos: [i32; 3], nbt: &Compound, time: i64) -> String {
    let name = kind.name();
    let capacity = kind.capacity();
    match kind {
        Kind::Endoflame => {
            let flower = read_endoflame(nbt);
            format!(
                "{name} at {pos:?}: {}/{capacity} mana, burn {} ticks, t={time}",
                flower.mana, flower.burn_time
            )
        }
        Kind::Spreader => {
            let saved = read_spreader(nbt);
            let spreader = saved.spreader;
            format!(
                "{name} at {pos:?}: {}/{capacity} mana, aim {:?}, in flight {}, ticks left {}, arrival {}, t={time}",
                spreader.mana,
                saved.aim(),
                !spreader.can_shoot,
                spreader.ticks_left,
                spreader.arrival,
            )
        }
        Kind::Pool => format!(
            "{name} at {pos:?}: {}/{capacity} mana, t={time}",
            read_pool(nbt).mana
        ),
    }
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

/// The nearest of `candidates` (offsets from the flower) within the link range, by squared
/// distance; the first found wins a tie, as the scan order of `ManaNetwork.getClosestCollector`.
#[must_use]
pub fn nearest_offset(candidates: impl IntoIterator<Item = [i32; 3]>) -> Option<[i32; 3]> {
    let mut best: Option<(i32, [i32; 3])> = None;
    for offset in candidates {
        if !runtime::within_link_range(offset) {
            continue;
        }
        let squared: i32 = offset.iter().map(|d| d * d).sum();
        if best.is_none_or(|(best, _)| squared < best) {
            best = Some((squared, offset));
        }
    }
    best.map(|(_, offset)| offset)
}

// ---------------------------------------------------------------------------
// Tag reads
// ---------------------------------------------------------------------------

#[must_use]
pub fn key(name: &str) -> JavaString {
    name.into()
}

fn read_int(nbt: &Compound, name: &str) -> i32 {
    match nbt.get(&key(name)) {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

/// `Tag::Float` holds the value's bits, as Java's NBT float does.
fn read_float(nbt: &Compound, name: &str) -> f32 {
    match nbt.get(&key(name)) {
        Some(Tag::Float(bits)) => f32::from_bits(*bits),
        _ => 0.0,
    }
}

fn read_bool(nbt: &Compound, name: &str, default: bool) -> bool {
    match nbt.get(&key(name)) {
        Some(Tag::Byte(value)) => *value != 0,
        _ => default,
    }
}

fn non_negative(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

fn saturating_i32(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compound(fields: Vec<(&'static str, Tag)>) -> Compound {
        let mut nbt = Compound::new();
        for (name, tag) in fields {
            nbt.insert(key(name), tag);
        }
        nbt
    }

    #[test]
    fn an_empty_compound_is_a_fresh_block() {
        let empty = Compound::new();
        assert_eq!(read_endoflame(&empty), Endoflame::new());
        assert_eq!(read_spreader(&empty).spreader, Spreader::new());
        assert_eq!(read_pool(&empty), Pool::new());
        // A spreader nobody aimed fires west, upstream's (0, 0) rotation.
        assert_eq!(read_spreader(&empty).aim(), [-1, 0, 0]);
    }

    #[test]
    fn the_flower_round_trips_through_its_compound() {
        let flower = Endoflame {
            mana: 123,
            burn_time: 799,
            age: 41,
        };
        assert_eq!(read_endoflame(&compound(endoflame_fields(&flower))), flower);
    }

    #[test]
    fn a_burst_in_flight_survives_a_save() {
        let mut spreader = Spreader {
            mana: 200,
            ..Spreader::new()
        };
        let target = runtime::BurstTarget {
            distance: 13.0,
            full: false,
            pos: None,
        };
        assert!(spreader.tick(Some(target)).fired);
        let mut nbt = compound(spreader_fields(&spreader));
        for (name, tag) in aim_fields([1, 0, 0]).iter() {
            nbt.insert(name.clone(), tag.clone());
        }
        let saved = read_spreader(&nbt);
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
            let saved = read_spreader(&aim_fields(aim));
            assert_eq!(saved.aim(), aim, "{name}");
        }
        assert_eq!(axis_from_name("sideways"), None);
    }

    #[test]
    fn reads_clamp_to_capacity_and_refuse_negatives() {
        let nbt = compound(vec![
            (KEY_MANA, Tag::Int(5_000_000)),
            (KEY_BURN_TIME, Tag::Int(-4)),
        ]);
        assert_eq!(read_endoflame(&nbt).mana, 300);
        assert_eq!(read_endoflame(&nbt).burn_time, 0);
        assert_eq!(read_spreader(&nbt).spreader.mana, 1000);
        assert_eq!(read_pool(&nbt).mana, 1_000_000);
        assert_eq!(read_pool(&mana_field(-1)).mana, 0);
    }

    #[test]
    fn readouts_have_the_harness_format() {
        let pos = [1, 64, -3];
        let flower = compound(endoflame_fields(&Endoflame {
            mana: 12,
            burn_time: 800,
            age: 0,
        }));
        assert_eq!(
            readout(Kind::Endoflame, pos, &flower, 7),
            "Endoflame at [1, 64, -3]: 12/300 mana, burn 800 ticks, t=7"
        );
        let mut spreader = compound(spreader_fields(&Spreader {
            mana: 40,
            can_shoot: false,
            ticks_left: 9,
            payload: 160,
            arrival: 160,
        }));
        for (name, tag) in aim_fields([0, 0, 1]).iter() {
            spreader.insert(name.clone(), tag.clone());
        }
        assert_eq!(
            readout(Kind::Spreader, pos, &spreader, 7),
            "Mana Spreader at [1, 64, -3]: 40/1000 mana, aim [0, 0, 1], in flight true, ticks left 9, arrival 160, t=7"
        );
        assert_eq!(
            readout(Kind::Pool, pos, &mana_field(320), 7),
            "Mana Pool at [1, 64, -3]: 320/1000000 mana, t=7"
        );
    }

    #[test]
    fn the_nearest_spreader_wins_and_range_is_six() {
        assert_eq!(nearest_offset([[0, 0, 7]]), None);
        assert_eq!(nearest_offset([[0, 0, 6]]), Some([0, 0, 6]));
        assert_eq!(
            nearest_offset([[4, 0, 0], [0, 2, 1], [1, 2, 0]]),
            Some([0, 2, 1])
        );
    }

    #[test]
    fn a_huge_age_wraps_instead_of_saturating() {
        let flower = Endoflame {
            mana: 0,
            burn_time: 0,
            age: u32::MAX,
        };
        let back = read_endoflame(&compound(endoflame_fields(&flower)));
        assert_eq!(back.age % 2, flower.age % 2);
    }
}
