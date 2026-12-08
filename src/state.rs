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

/// Any numeric tag holding a whole number: a client stack's components and JSON configs widen or float NBT's types.
#[must_use]
pub fn whole_number(tag: &Tag) -> Option<i64> {
    let float =
        |value: f64| (value.fract() == 0.0 && value.abs() <= 2f64.powi(53)).then_some(value as i64);
    match tag {
        Tag::Byte(v) => Some(i64::from(*v)),
        Tag::Short(v) => Some(i64::from(*v)),
        Tag::Int(v) => Some(i64::from(*v)),
        Tag::Long(v) => Some(*v),
        Tag::Float(bits) => float(f64::from(f32::from_bits(*bits))),
        Tag::Double(bits) => float(f64::from_bits(*bits)),
        _ => None,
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

/// Keys earlier saves wrote that no codec reads now: slice 1's endoflame `age`, now `ticksExisted`.
const RETIRED_KEYS: &[&str] = &["age"];

/// The writes that bring `nbt` to `fields`: each field set, each retired key it still holds removed.
#[must_use]
pub fn writes(
    nbt: &Compound,
    fields: Vec<(&'static str, Tag)>,
) -> Vec<(&'static str, Option<Tag>)> {
    let retired: Vec<_> = RETIRED_KEYS
        .iter()
        .filter(|name| nbt.get(&key(name)).is_some() && fields.iter().all(|(f, _)| f != *name))
        .map(|name| (*name, None))
        .collect();
    fields
        .into_iter()
        .map(|(name, tag)| (name, Some(tag)))
        .chain(retired)
        .collect()
}

/// Write a tick's fields into the ticker's compound and mark it changed (view writes do not).
pub fn write_back(event: &mut BlockEntityTickEvent<'_>, fields: Vec<(&'static str, Tag)>) {
    let Some((handle, changed)) = event.subject.with_view(|mut view| {
        let mut changed = false;
        for (name, tag) in writes(view.nbt(), fields) {
            changed |= view.set_nbt(key(name), tag);
        }
        (view.handle(), changed)
    }) else {
        return;
    };
    if changed {
        let _ = handle.set_changed(event.subject.host());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_back_drops_a_retired_age_and_keeps_the_rest() {
        let old = compound(vec![
            ("mana", Tag::Int(12)),
            ("age", Tag::Int(7)),
            ("burnTime", Tag::Int(800)),
        ]);
        let fields = vec![("mana", Tag::Int(12)), ("ticksExisted", Tag::Int(1))];
        let mut nbt = old.clone();
        for (name, tag) in writes(&old, fields.clone()) {
            match tag {
                Some(tag) => nbt.insert(key(name), tag),
                None => nbt.remove(&key(name)),
            };
        }
        assert_eq!(nbt.get(&key("age")), None);
        assert_eq!(nbt.get(&key("burnTime")), Some(&Tag::Int(800)));
        assert_eq!(nbt.get(&key("ticksExisted")), Some(&Tag::Int(1)));
        assert!(
            writes(&compound(vec![("mana", Tag::Int(1))]), fields)
                .iter()
                .all(|(_, t)| t.is_some())
        );
        assert_eq!(
            writes(&old, vec![("age", Tag::Int(3))]),
            vec![("age", Some(Tag::Int(3)))]
        );
    }
}
