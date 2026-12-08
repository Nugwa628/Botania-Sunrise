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

/// Apply `kind` to a burst's spawn properties with Java's float arithmetic: `int × float` is computed in `f32` and truncated
/// toward zero (`BurstProperties` stores `maxMana` and `ticksBeforeManaLoss` as ints).
pub fn apply(kind: LensKind, props: &mut BurstProps) {
    match kind {
        LensKind::Normal | LensKind::Bounce => {}
        LensKind::Velocity => {
            props.motion *= 2.0;
            props.mana = scale(props.mana, 0.75);
            props.pre_loss = (props.pre_loss as f32 / 3.0) as i32;
            props.loss *= 2.0;
        }
        LensKind::Potency => {
            props.mana = props.mana.wrapping_mul(2);
            props.motion *= 0.85;
            props.loss *= 2.0;
        }
        LensKind::Resistance => {
            props.pre_loss = scale(props.pre_loss, 2.25);
            props.motion *= 0.8;
        }
        LensKind::Efficiency => {
            props.loss /= 5.0;
            props.pre_loss = scale(props.pre_loss, 1.1);
        }
        LensKind::Gravity => {
            props.gravity = 0.0015;
            props.pre_loss = scale(props.pre_loss, 1.2);
        }
    }
}

/// `(int) ((float) value * factor)`; `as` saturates and maps NaN to 0 like Java's `f2i`.
fn scale(value: i32, factor: f32) -> i32 {
    (value as f32 * factor) as i32
}

/// Whether a burst carrying `kind` reflects off a block it cannot deliver mana to instead of dying (`BounceLens`).
#[must_use]
pub const fn bounces(kind: LensKind) -> bool {
    matches!(kind, LensKind::Bounce)
}

/// The seven lenses are plain items defined by `content/s5-lens.toml`; the spreader and burst read [`apply`] and [`bounces`].
pub struct LensModule;

impl BotaniaModule for LensModule {}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [LensKind; 7] = [
        LensKind::Normal,
        LensKind::Velocity,
        LensKind::Potency,
        LensKind::Resistance,
        LensKind::Efficiency,
        LensKind::Bounce,
        LensKind::Gravity,
    ];

    /// The MANA spreader variant's spawn properties.
    const MANA: BurstProps = BurstProps {
        mana: 160,
        pre_loss: 60,
        loss: 4.0,
        gravity: 0.0,
        motion: 1.0,
        color: 0x0020_FF20,
    };

    fn applied(kind: LensKind, base: BurstProps) -> BurstProps {
        let mut props = base;
        apply(kind, &mut props);
        props
    }

    fn with(mana: i32, pre_loss: i32, loss: f32, gravity: f32, motion: f32) -> BurstProps {
        BurstProps {
            mana,
            pre_loss,
            loss,
            gravity,
            motion,
            ..MANA
        }
    }

    #[test]
    fn item_ids_are_the_upstream_names() {
        let ids: Vec<_> = ALL.iter().map(|k| k.item_id()).collect();
        assert_eq!(
            ids,
            [
                "botania:lens_normal",
                "botania:lens_speed",
                "botania:lens_power",
                "botania:lens_time",
                "botania:lens_efficiency",
                "botania:lens_bounce",
                "botania:lens_gravity",
            ]
        );
    }

    #[test]
    fn from_item_round_trips_every_lens() {
        for kind in ALL {
            assert_eq!(from_item(kind.item_id()), Some(kind));
        }
    }

    #[test]
    fn from_item_rejects_other_ids() {
        for id in [
            "botania:mana_lens",
            "botania:lens_weight",
            "botania:lens_mine",
            "botania:lens_normal ",
            "BOTANIA:LENS_NORMAL",
            "lens_normal",
            "minecraft:lens_normal",
            "minecraft:stone",
            "",
        ] {
            assert_eq!(from_item(id), None, "{id:?}");
        }
    }

    #[test]
    fn normal_lens_changes_nothing() {
        assert_eq!(applied(LensKind::Normal, MANA), MANA);
        let odd = with(-7, 13, 0.3, 0.02, 1.7);
        assert_eq!(applied(LensKind::Normal, odd), odd);
    }

    #[test]
    fn bounce_lens_changes_nothing_at_spawn() {
        assert_eq!(applied(LensKind::Bounce, MANA), MANA);
        let odd = with(-7, 13, 0.3, 0.02, 1.7);
        assert_eq!(applied(LensKind::Bounce, odd), odd);
    }

    #[test]
    fn velocity_on_mana_spreader() {
        assert_eq!(
            applied(LensKind::Velocity, MANA),
            with(120, 20, 8.0, 0.0, 2.0)
        );
    }

    #[test]
    fn potency_on_mana_spreader() {
        assert_eq!(
            applied(LensKind::Potency, MANA),
            with(320, 60, 8.0, 0.0, 0.85)
        );
    }

    #[test]
    fn resistance_on_mana_spreader() {
        assert_eq!(
            applied(LensKind::Resistance, MANA),
            with(160, 135, 4.0, 0.0, 0.8)
        );
    }

    #[test]
    fn efficiency_on_mana_spreader() {
        assert_eq!(
            applied(LensKind::Efficiency, MANA),
            with(160, 66, 0.8, 0.0, 1.0)
        );
    }

    #[test]
    fn gravity_on_mana_spreader() {
        assert_eq!(
            applied(LensKind::Gravity, MANA),
            with(160, 72, 4.0, 0.0015, 1.0)
        );
    }

    #[test]
    fn colour_is_never_touched() {
        for kind in ALL {
            assert_eq!(applied(kind, MANA).color, MANA.color, "{kind:?}");
        }
    }

    #[test]
    fn velocity_truncates_toward_zero() {
        assert_eq!(
            applied(LensKind::Velocity, with(161, 59, 1.0, 0.0, 1.0)),
            with(120, 19, 2.0, 0.0, 2.0)
        );
        assert_eq!(
            applied(LensKind::Velocity, with(1, 2, 1.0, 0.0, 1.0)).mana,
            0
        );
        assert_eq!(
            applied(LensKind::Velocity, with(1, 2, 1.0, 0.0, 1.0)).pre_loss,
            0
        );
        assert_eq!(
            applied(LensKind::Velocity, with(999, 999, 1.0, 0.0, 1.0)).mana,
            749
        );
        assert_eq!(
            applied(LensKind::Velocity, with(999, 999, 1.0, 0.0, 1.0)).pre_loss,
            333
        );
        let negative = applied(LensKind::Velocity, with(-5, -5, 1.0, 0.0, 1.0));
        assert_eq!((negative.mana, negative.pre_loss), (-3, -1));
    }

    #[test]
    fn potency_doubles_mana_exactly_and_scales_floats() {
        let out = applied(LensKind::Potency, with(161, 59, 0.5, 0.0, 0.5));
        assert_eq!(out.mana, 322);
        assert_eq!(out.pre_loss, 59);
        assert_eq!(out.loss, 1.0);
        assert_eq!(out.motion, 0.425_f32);
    }

    #[test]
    fn potency_mana_overflow_wraps_like_java_int_multiply() {
        assert_eq!(
            applied(LensKind::Potency, with(i32::MAX, 0, 1.0, 0.0, 1.0)).mana,
            -2
        );
    }

    #[test]
    fn resistance_truncates_toward_zero() {
        assert_eq!(
            applied(LensKind::Resistance, with(160, 61, 4.0, 0.0, 1.0)).pre_loss,
            137
        );
        assert_eq!(
            applied(LensKind::Resistance, with(160, 7, 4.0, 0.0, 1.0)).pre_loss,
            15
        );
        assert_eq!(
            applied(LensKind::Resistance, with(160, 1, 4.0, 0.0, 1.0)).pre_loss,
            2
        );
        assert_eq!(
            applied(LensKind::Resistance, with(160, 999, 4.0, 0.0, 1.0)).pre_loss,
            2247
        );
        assert_eq!(
            applied(LensKind::Resistance, with(160, -5, 4.0, 0.0, 1.0)).pre_loss,
            -11
        );
        assert_eq!(
            applied(LensKind::Resistance, with(160, 60, 4.0, 0.0, 0.5)).motion,
            0.4_f32
        );
    }

    #[test]
    fn efficiency_truncates_toward_zero() {
        assert_eq!(
            applied(LensKind::Efficiency, with(160, 59, 4.0, 0.0, 1.0)).pre_loss,
            64
        );
        assert_eq!(
            applied(LensKind::Efficiency, with(160, 33, 4.0, 0.0, 1.0)).pre_loss,
            36
        );
        assert_eq!(
            applied(LensKind::Efficiency, with(160, 999, 4.0, 0.0, 1.0)).pre_loss,
            1098
        );
        assert_eq!(
            applied(LensKind::Efficiency, with(160, 1, 4.0, 0.0, 1.0)).pre_loss,
            1
        );
        assert_eq!(
            applied(LensKind::Efficiency, with(160, -5, 4.0, 0.0, 1.0)).pre_loss,
            -5
        );
        assert_eq!(
            applied(LensKind::Efficiency, with(160, 100, 3.3, 0.0, 1.0)).loss,
            0.659_999_97_f32
        );
    }

    #[test]
    fn gravity_sets_rather_than_scales_gravity() {
        let out = applied(LensKind::Gravity, with(160, 33, 4.0, 0.5, 1.0));
        assert_eq!(out.gravity, 0.0015_f32);
        assert_eq!(out.pre_loss, 39);
        assert_eq!(
            applied(LensKind::Gravity, with(160, 7, 4.0, 0.0, 1.0)).pre_loss,
            8
        );
        assert_eq!(
            applied(LensKind::Gravity, with(160, -5, 4.0, 0.0, 1.0)).pre_loss,
            -6
        );
    }

    #[test]
    fn scale_matches_java_f2i() {
        assert_eq!(scale(i32::MAX, 2.0), i32::MAX);
        assert_eq!(scale(i32::MIN, 2.0), i32::MIN);
        assert_eq!(scale(0, f32::NAN), 0);
    }

    #[test]
    fn only_the_bounce_lens_bounces() {
        for kind in ALL {
            assert_eq!(bounces(kind), kind == LensKind::Bounce, "{kind:?}");
        }
    }
}
