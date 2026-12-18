//! Rings of Thor and Odin (docs/slices/s10.md §5.1–5.2; lane s10-rings).
use std::sync::OnceLock;

use mod_api::{
    AttachmentDescriptor, AttachmentKey, AttributeModifier, AttributeOperation, DamageTypeKey,
    EntityTickPostEvent, Flow, HitHost, Holder, Host, HostSide, Identifier, ItemKey,
    LivingIncomingDamageEvent, LivingRef, ModifierLifetime, PlayerRef, Registrar,
    RegistrationContext, ServerHost, TagKey,
};

use super::relic::{self, ODIN_RING_ID, THOR_RING_ID};
use crate::module::BotaniaModule;

/// `RingOfOdinItem`: +20 `ADDITION` on `generic.max_health`.
pub const ODIN_HEALTH_BONUS: f64 = 20.0;
pub const ODIN_MODIFIER_ID: &str = "botania:odin_ring";
pub const ODIN_IMMUNE_TAG: &str = "botania:ring_of_odin_immune";
const MAX_HEALTH: &str = "minecraft:max_health";
const ODIN_ACTIVE_ID: &str = "botania:odin_ring_active";

static THOR: OnceLock<ItemKey> = OnceLock::new();
static ODIN: OnceLock<ItemKey> = OnceLock::new();
static IMMUNE: OnceLock<TagKey<DamageTypeKey>> = OnceLock::new();
static ACTIVE: OnceLock<AttachmentKey<bool>> = OnceLock::new();

/// What the per-tick check does to the max-health modifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModifierStep {
    Add,
    Remove,
    Keep,
}

/// Whether any stack is `wanted` and soulbound to `owner`.
fn holds_bound<K: PartialEq>(
    stacks: impl IntoIterator<Item = (K, Option<u128>)>,
    wanted: &K,
    owner: u128,
) -> bool {
    stacks
        .into_iter()
        .any(|(item, bound)| item == *wanted && bound == Some(owner))
}

/// Whether the player's inventory holds `ring` bound to them.
fn holds_ring(host: &dyn Host, player: PlayerRef, ring: Option<&ItemKey>) -> bool {
    let Some(ring) = ring else {
        return false;
    };
    player
        .with_inventory(host, |inventory| {
            holds_bound(
                inventory
                    .iter()
                    .map(|(_, stack)| (stack.item(), relic::soulbind_view(&stack))),
                ring,
                player.uuid(),
            )
        })
        .unwrap_or(false)
}

/// Whether `player` carries their own Ring of Thor (`RingOfThorItem.getThorRing` found, `RelicImpl.isRightPlayer`).
#[must_use]
pub fn has_thor(host: &dyn Host, player: PlayerRef) -> bool {
    holds_ring(host, player, THOR.get())
}

/// Whether `player` carries their own Ring of Odin.
#[must_use]
pub fn has_odin(host: &dyn Host, player: PlayerRef) -> bool {
    holds_ring(host, player, ODIN.get())
}

fn modifier_step(active: bool, present: bool) -> ModifierStep {
    match (active, present) {
        (true, false) => ModifierStep::Add,
        (false, true) => ModifierStep::Remove,
        _ => ModifierStep::Keep,
    }
}

/// `onPlayerAttacked`: the hit is cancelled when the victim wears the ring and the damage type is in the immune tag.
const fn cancels_damage(active: bool, in_immune_tag: Option<bool>) -> bool {
    matches!((active, in_immune_tag), (true, Some(true)))
}

fn modifier_present(host: &dyn Host, player: PlayerRef) -> bool {
    let Some(body) = player.body(host) else {
        return false;
    };
    let mut present = false;
    let _ = LivingRef::new(body.entity()).visit_attribute_modifiers(
        host,
        MAX_HEALTH,
        &mut |modifier| {
            present |= modifier.id == ODIN_MODIFIER_ID;
            core::ops::ControlFlow::Continue(())
        },
    );
    present
}

fn apply_modifier(host: &mut dyn ServerHost, player: PlayerRef, active: bool) {
    let Some(body) = player.body(&*host) else {
        return;
    };
    let living = LivingRef::new(body.entity());
    let Ok(id) = Identifier::parse(ODIN_MODIFIER_ID) else {
        return;
    };
    match modifier_step(active, modifier_present(&*host, player)) {
        ModifierStep::Add => {
            let modifier =
                AttributeModifier::new(id, ODIN_HEALTH_BONUS, AttributeOperation::AddValue);
            let _ = living.add_attribute_modifier(
                host,
                MAX_HEALTH,
                modifier,
                ModifierLifetime::Transient,
            );
        }
        ModifierStep::Remove => {
            let _ = living.remove_attribute_modifier(host, MAX_HEALTH, &id);
        }
        ModifierStep::Keep => {}
    }
}

fn publish_active(host: &mut dyn ServerHost, player: PlayerRef, active: bool) {
    let Some(key) = ACTIVE.get() else {
        return;
    };
    let holder = Holder::Player(player.uuid());
    let current = key.get(host, holder, |value| *value).unwrap_or(false);
    if current != active {
        let _ = key.set(host, holder, active);
    }
}

fn tick_odin(host: &mut dyn ServerHost, player: PlayerRef) {
    let active = has_odin(&*host, player);
    publish_active(host, player, active);
    apply_modifier(host, player, active);
    if active
        && let Some(body) = player.body(&*host)
        && body.entity().is_on_fire(&*host) == Some(true)
    {
        let _ = body.entity().extinguish_fire(host);
    }
}

pub struct RingsModule;

impl BotaniaModule for RingsModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = THOR.set(r.item_key(THOR_RING_ID));
        let _ = ODIN.set(r.item_key(ODIN_RING_ID));
        let _ = IMMUNE.set(r.tag_key(ODIN_IMMUNE_TAG).typed());
        if let Ok(key) =
            r.register_attachment_type(AttachmentDescriptor::new(ODIN_ACTIVE_ID, || false))
        {
            let _ = ACTIVE.set(key);
        }
    }

    fn entity_tick_post(&self, host: HostSide<'_>, event: &mut EntityTickPostEvent<'_>) {
        let HostSide::Server(host) = host else {
            return;
        };
        if event.kind != "minecraft:player" {
            return;
        }
        let player = host
            .entity(event.entity)
            .and_then(|entity| host.living(entity))
            .and_then(|living| living.player(&*host));
        if let Some(player) = player {
            tick_odin(host, player);
        }
    }

    fn living_incoming_damage(
        &self,
        level: &mut dyn HitHost,
        event: &mut LivingIncomingDamageEvent<'_>,
    ) -> Flow {
        let (Some(key), Some(tag)) = (ACTIVE.get(), IMMUNE.get()) else {
            return Flow::Continue;
        };
        let Some(holder) = level.victim().and_then(|victim| victim.holder()) else {
            return Flow::Continue;
        };
        if !matches!(holder, Holder::Player(_)) {
            return Flow::Continue;
        }
        let active = key
            .get_existing_in(level, holder, |value| value.copied().unwrap_or(false))
            .unwrap_or(false);
        let in_tag = level
            .tags()
            .damage_type_in_tag(event.source.damage_type, *tag);
        if cancels_damage(active, in_tag) {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALICE: u128 = 1;
    const BOB: u128 = 2;

    #[test]
    fn constants_match_the_jar() {
        assert!((ODIN_HEALTH_BONUS - 20.0).abs() < f64::EPSILON);
        assert_eq!(ODIN_MODIFIER_ID, "botania:odin_ring");
        assert_eq!(ODIN_IMMUNE_TAG, "botania:ring_of_odin_immune");
        assert_eq!(MAX_HEALTH, "minecraft:max_health");
        assert_eq!(THOR_RING_ID, "botania:thor_ring");
        assert_eq!(ODIN_RING_ID, "botania:odin_ring");
    }

    #[test]
    fn holds_bound_needs_the_item_and_the_owner() {
        let stacks = [(10, Some(BOB)), (11, Some(ALICE)), (12, None)];
        assert!(holds_bound(stacks, &11, ALICE));
        assert!(holds_bound(stacks, &10, BOB));
    }

    #[test]
    fn holds_bound_rejects_other_owners_unbound_and_other_items() {
        let stacks = [(10, Some(BOB)), (11, Some(ALICE)), (12, None)];
        assert!(!holds_bound(stacks, &10, ALICE));
        assert!(!holds_bound(stacks, &12, ALICE));
        assert!(!holds_bound(stacks, &13, ALICE));
        assert!(!holds_bound(Vec::<(i32, Option<u128>)>::new(), &10, ALICE));
    }

    #[test]
    fn modifier_is_added_once_and_removed_when_the_ring_leaves() {
        assert_eq!(modifier_step(true, false), ModifierStep::Add);
        assert_eq!(modifier_step(true, true), ModifierStep::Keep);
        assert_eq!(modifier_step(false, true), ModifierStep::Remove);
        assert_eq!(modifier_step(false, false), ModifierStep::Keep);
    }

    #[test]
    fn damage_is_cancelled_only_for_a_ring_holder_and_a_tagged_type() {
        assert!(cancels_damage(true, Some(true)));
        assert!(!cancels_damage(true, Some(false)));
        assert!(!cancels_damage(true, None));
        assert!(!cancels_damage(false, Some(true)));
        assert!(!cancels_damage(false, None));
    }
}
