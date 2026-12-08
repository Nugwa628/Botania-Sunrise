//! Mana lenses and burst property modifiers (s5.md §5.4; lane s5-lens).
use crate::module::BotaniaModule;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LensKind {
    Normal,
    Velocity,
    Potency,
    Resistance,
    Efficiency,
    Bounce,
    Gravity,
}

impl LensKind {
    #[must_use]
    pub const fn item_id(self) -> &'static str {
        match self {
            Self::Normal => "botania:lens_normal",
            Self::Velocity => "botania:lens_speed",
            Self::Potency => "botania:lens_power",
            Self::Resistance => "botania:lens_time",
            Self::Efficiency => "botania:lens_efficiency",
            Self::Bounce => "botania:lens_bounce",
            Self::Gravity => "botania:lens_gravity",
        }
    }
}

/// Map a Botania lens item id to its [`LensKind`].
#[must_use]
pub fn from_item(id: &str) -> Option<LensKind> {
    match id {
        "botania:lens_normal" => Some(LensKind::Normal),
        "botania:lens_speed" => Some(LensKind::Velocity),
        "botania:lens_power" => Some(LensKind::Potency),
        "botania:lens_time" => Some(LensKind::Resistance),
        "botania:lens_efficiency" => Some(LensKind::Efficiency),
        "botania:lens_bounce" => Some(LensKind::Bounce),
        "botania:lens_gravity" => Some(LensKind::Gravity),
        _ => None,
    }
}

/// Burst spawn properties modified by a spreader's lens (`BurstProperties`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BurstProps {
    pub mana: i32,
    pub pre_loss: i32,
    pub loss: f32,
    pub gravity: f32,
    pub motion: f32,
    pub color: u32,
}

/// Stub lens modifier (identity until lane s5-lens lands).
pub fn apply(kind: LensKind, props: &mut BurstProps) {
    let _ = (kind, props);
}

/// Whether a burst carrying `kind` bounces off non-receiver blocks (stub false until lane s5-lens lands).
#[must_use]
pub fn bounces(kind: LensKind) -> bool {
    let _ = kind;
    false
}

pub struct LensModule;

impl BotaniaModule for LensModule {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lens_item_ids_round_trip() {
        let all = [
            LensKind::Normal,
            LensKind::Velocity,
            LensKind::Potency,
            LensKind::Resistance,
            LensKind::Efficiency,
            LensKind::Bounce,
            LensKind::Gravity,
        ];
        for kind in all {
            assert_eq!(from_item(kind.item_id()), Some(kind));
        }
        assert_eq!(from_item("botania:mana_lens"), None);
        assert_eq!(from_item("minecraft:stone"), None);
    }

    #[test]
    fn seam_stubs_are_identity_and_non_bouncing() {
        let base = BurstProps {
            mana: 160,
            pre_loss: 60,
            loss: 4.0,
            gravity: 0.0,
            motion: 1.0,
            color: 0x0020_FF20,
        };
        let mut props = base;
        apply(LensKind::Velocity, &mut props);
        assert_eq!(props, base);
        assert!(!bounces(LensKind::Bounce));
    }
}
