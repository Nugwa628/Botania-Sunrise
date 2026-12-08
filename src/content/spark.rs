//! The Spark (`botania:spark`) and spark-attachable seam (s6.md §1, §9.1; lane s6-spark).
use mod_api::{EntityRef, Host, LevelRef, ServerHost};

use crate::module::BotaniaModule;

/// Spark augment type, with ordinals matching upstream `SparkUpgradeType`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Upgrade {
    #[default]
    None = 0,
    Dispersive = 1,
    Dominant = 2,
    Recessive = 3,
    Isolated = 4,
}

impl Upgrade {
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::Dispersive,
        Self::Dominant,
        Self::Recessive,
        Self::Isolated,
    ];

    #[must_use]
    pub const fn ordinal(self) -> i32 {
        self as i32
    }

    #[must_use]
    pub const fn from_ordinal(ordinal: i32) -> Option<Self> {
        match ordinal {
            0 => Some(Self::None),
            1 => Some(Self::Dispersive),
            2 => Some(Self::Dominant),
            3 => Some(Self::Recessive),
            4 => Some(Self::Isolated),
            _ => None,
        }
    }
}

/// A block that a Spark can attach above (pool, plate, enchanter).
pub trait SparkAttachable: Sync {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool;

    fn can_attach(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        let _ = (host, level, pos);
        true
    }

    fn incoming_done(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool;

    fn available_space(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> i32;

    fn is_pool(&self) -> bool {
        false
    }
}

/// The spark-attachable block at `pos`, among the content modules.
#[must_use]
pub fn attachable_at(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
) -> Option<&'static dyn SparkAttachable> {
    crate::content::MODULES
        .iter()
        .filter_map(|module| module.spark_attachable())
        .find(|attachable| attachable.is_at(host, level, pos))
}

/// The single spark entity attached above `pos`, if any (stub until s6-spark).
#[must_use]
pub fn attached_spark(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<EntityRef> {
    let _ = (host, level, pos);
    None
}

/// Register `own` as an outbound target on every same-network pool spark in range (stub until s6-spark).
pub fn register_with_pool_sparks(host: &mut dyn ServerHost, level: LevelRef, own: EntityRef) {
    let _ = (host, level, own);
}

/// Read the augment currently installed on `spark` (stub until s6-spark).
#[must_use]
pub fn upgrade_of(host: &dyn Host, spark: EntityRef) -> Option<Upgrade> {
    let _ = (host, spark);
    None
}

/// Install `upgrade` on `spark`, rebuilding transfer lists and notifying the network (stub until s6-spark).
pub fn set_upgrade(host: &mut dyn ServerHost, level: LevelRef, spark: EntityRef, upgrade: Upgrade) {
    let _ = (host, level, spark, upgrade);
}

pub struct SparkModule;

impl BotaniaModule for SparkModule {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrade_ordinals_match_upstream() {
        let expected = [
            (0, Upgrade::None),
            (1, Upgrade::Dispersive),
            (2, Upgrade::Dominant),
            (3, Upgrade::Recessive),
            (4, Upgrade::Isolated),
        ];
        for (ordinal, upgrade) in expected {
            assert_eq!(upgrade.ordinal(), ordinal);
            assert_eq!(Upgrade::from_ordinal(ordinal), Some(upgrade));
        }
        assert_eq!(Upgrade::default(), Upgrade::None);
        assert_eq!(Upgrade::from_ordinal(-1), None);
        assert_eq!(Upgrade::from_ordinal(5), None);
    }
}
