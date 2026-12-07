//! Saved-compound tag helpers and the level writes every block shares; each block's codec is in `content`.
use mod_api::{BlockEntityTickEvent, Compound, JavaString, LevelRef, ServerHost, Tag};

/// Upstream's mana key, which every mana block saves.
pub const KEY_MANA: &str = "mana";

/// A one-field compound `{mana: n}`, merged into a neighbour's saved data.
#[must_use]
pub fn mana_field(mana: i32) -> Compound {
    let mut data = Compound::new();
    data.insert(key(KEY_MANA), Tag::Int(mana));
    data
}

/// A compound of `fields`, as a block's codec lists them.
#[must_use]
pub fn compound(fields: Vec<(&'static str, Tag)>) -> Compound {
    let mut nbt = Compound::new();
    for (name, tag) in fields {
        nbt.insert(key(name), tag);
    }
    nbt
}

#[must_use]
pub fn key(name: &str) -> JavaString {
    name.into()
}

#[must_use]
pub fn read_int(nbt: &Compound, name: &str) -> i32 {
    match nbt.get(&key(name)) {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

/// `Tag::Float` holds the value's bits, as Java's NBT float does.
#[must_use]
pub fn read_float(nbt: &Compound, name: &str) -> f32 {
    match nbt.get(&key(name)) {
        Some(Tag::Float(bits)) => f32::from_bits(*bits),
        _ => 0.0,
    }
}

#[must_use]
pub fn read_bool(nbt: &Compound, name: &str, default: bool) -> bool {
    match nbt.get(&key(name)) {
        Some(Tag::Byte(value)) => *value != 0,
        _ => default,
    }
}

#[must_use]
pub fn non_negative(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

#[must_use]
pub fn saturating_i32(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

#[must_use]
pub fn add(pos: [i32; 3], offset: [i32; 3]) -> [i32; 3] {
    [pos[0] + offset[0], pos[1] + offset[1], pos[2] + offset[2]]
}

/// `BlockDataAccessor.setData`: merge `data` into the block entity at `pos`; answers whether it changed.
pub fn merge_data(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    data: Compound,
) -> bool {
    host.block_entity(level, pos)
        .is_some_and(|entity| entity.merge_data(host, data).unwrap_or(false))
}

/// Write a tick's fields into the ticker's compound and mark it changed (view writes do not).
pub fn write_back(event: &mut BlockEntityTickEvent<'_>, fields: Vec<(&'static str, Tag)>) {
    let Some((handle, changed)) = event.subject.with_view(|mut view| {
        let mut changed = false;
        for (name, tag) in fields {
            changed |= view.set_nbt(key(name), Some(tag));
        }
        (view.handle(), changed)
    }) else {
        return;
    };
    if changed {
        let _ = handle.set_changed(event.subject.host());
    }
}
