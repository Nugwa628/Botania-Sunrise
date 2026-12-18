//! The six Ancient Wills attached to a Terrasteel helmet (docs/slices/s10.md §7.4; lane s10-wills).
use std::sync::Mutex;

use mod_api::text::TextStyle;
use mod_api::{
    ActiveEffect, ClientHost, Component, ComponentType, ComponentTypesEvent, Compound,
    EquipmentSlot, Flow, HitHost, HostSide, ItemKey, ItemPart, ItemStackView,
    LivingIncomingDamageEvent, LivingRef, PlayerRef, Reduction, Registrar, RegistrationContext,
    ServerHost, Tag, Text, TooltipEvent,
};
use mod_api::{AttackEntityEvent, CriticalHitEvent, EntityTickPostEvent};

use crate::content::armor::{self, ArmorSet};
use crate::content::terrasteel_armor;
use crate::module::BotaniaModule;
use crate::state::{key, whole_number};

/// The component that carries a helmet's wills, a compound of `AncientWill_<name>` booleans like the jar's tag.
pub const COMPONENT: &str = "botania:ancient_wills";

const FULL_SET: usize = 4;
const PLAYER_ATTACK: &str = "minecraft:player_attack";
const PLAYER_KIND: &str = "minecraft:player";
const HEAL_FRACTION: f32 = 0.25;
const DHAROK_SCALE: f32 = 0.5;

/// One Ancient Will, in the jar's `AncientWillType` order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Will {
    Ahrim,
    Dharok,
    Guthan,
    Torag,
    Verac,
    Karil,
}

impl Will {
    pub const ALL: [Self; 6] = [
        Self::Ahrim,
        Self::Dharok,
        Self::Guthan,
        Self::Torag,
        Self::Verac,
        Self::Karil,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ahrim => "ahrim",
            Self::Dharok => "dharok",
            Self::Guthan => "guthan",
            Self::Torag => "torag",
            Self::Verac => "verac",
            Self::Karil => "karil",
        }
    }

    #[must_use]
    pub const fn item_id(self) -> &'static str {
        match self {
            Self::Ahrim => "botania:ancient_will_ahrim",
            Self::Dharok => "botania:ancient_will_dharok",
            Self::Guthan => "botania:ancient_will_guthan",
            Self::Torag => "botania:ancient_will_torag",
            Self::Verac => "botania:ancient_will_verac",
            Self::Karil => "botania:ancient_will_karil",
        }
    }

    /// `TerrasteelHelmItem.TAG_ANCIENT_WILL + "_" + name`.
    #[must_use]
    pub fn tag_key(self) -> String {
        format!("AncientWill_{}", self.name())
    }

    /// The lang key of the line the helmet's tooltip shows for this will.
    #[must_use]
    pub fn description_key(self) -> String {
        format!("botania.armorset.will_{}.desc", self.name())
    }

    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// The wills attached to one helmet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wills(u8);

impl Wills {
    #[must_use]
    pub const fn has(self, will: Will) -> bool {
        self.0 & will.bit() != 0
    }

    #[must_use]
    pub const fn with(self, will: Will) -> Self {
        Self(self.0 | will.bit())
    }

    #[must_use]
    pub const fn any(self) -> bool {
        self.0 != 0
    }

    pub fn iter(self) -> impl Iterator<Item = Will> {
        Will::ALL.into_iter().filter(move |will| self.has(*will))
    }
}

/// The `botania:ancient_wills` component's codec.
pub struct WillsComponent;

impl Component for WillsComponent {
    type Value = Wills;

    fn id(&self) -> &str {
        COMPONENT
    }

    fn decode(&self, value: &Tag) -> Option<Wills> {
        let Tag::Compound(nbt) = value else {
            return None;
        };
        Some(Will::ALL.into_iter().fold(Wills::default(), |wills, will| {
            let on = nbt
                .get(&key(&will.tag_key()))
                .and_then(whole_number)
                .is_some_and(|v| v != 0);
            if on { wills.with(will) } else { wills }
        }))
    }

    fn encode(&self, value: Wills) -> Tag {
        let mut nbt = Compound::new();
        for will in value.iter() {
            nbt.insert(key(&will.tag_key()), Tag::Byte(1));
        }
        Tag::Compound(nbt)
    }
}

/// `/botania info` readout for a Terrasteel helmet's attached Ancient Wills.
#[must_use]
pub fn readout(stack: &ItemStackView<'_>) -> String {
    describe(stack.get(&WillsComponent).unwrap_or_default())
}

fn describe(wills: Wills) -> String {
    if !wills.any() {
        return "Terrasteel Helmet: wills none".to_owned();
    }
    let names: Vec<&str> = wills.iter().map(Will::name).collect();
    format!("Terrasteel Helmet: wills {}", names.join(", "))
}

/// `TerrasteelHelmItem.getCritDamageMult` for a helmet with `wills` on a wearer at `health` of `max_health`.
#[must_use]
pub fn crit_multiplier(wills: Wills, health: f32, max_health: f32) -> f32 {
    if wills.has(Will::Dharok) {
        1.0 + (1.0 - health / max_health) * DHAROK_SCALE
    } else {
        1.0
    }
}

/// A potion effect a will puts on the target of a critical hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetEffect {
    pub id: &'static str,
    pub ticks: i32,
    pub amplifier: i32,
}

/// The effects `TerrasteelHelmItem.onEntityAttacked` queues, in its order.
#[must_use]
pub fn target_effects(wills: Wills) -> Vec<TargetEffect> {
    [
        (Will::Ahrim, "minecraft:weakness", 20),
        (Will::Torag, "minecraft:slowness", 60),
        (Will::Karil, "minecraft:wither", 60),
    ]
    .into_iter()
    .filter(|(will, ..)| wills.has(*will))
    .map(|(_, id, ticks)| TargetEffect {
        id,
        ticks,
        amplifier: 1,
    })
    .collect()
}

/// Guthan's heal for a blow that dealt `damage`.
#[must_use]
pub fn guthan_heal(wills: Wills, damage: f32) -> f32 {
    if wills.has(Will::Guthan) {
        damage * HEAL_FRACTION
    } else {
        0.0
    }
}

/// What a critical hit carries to the end of the blow.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Crit {
    wills: Wills,
    damage: Option<f32>,
}

/// The attack record (D2): who struck what, and how the blow turned out, from `attack_entity` to the next server hook.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Attack<P> {
    player: P,
    player_id: i32,
    target: i32,
    crit: Option<Crit>,
}

impl<P> Attack<P> {
    const fn new(player: P, player_id: i32, target: i32) -> Self {
        Self {
            player,
            player_id,
            target,
            crit: None,
        }
    }

    /// The blow's own hit: the player's melee damage landing on the recorded target.
    fn is_blow(&self, victim: i32, causing: i32, damage_type: &str) -> bool {
        victim == self.target && causing == self.player_id && damage_type == PLAYER_ATTACK
    }

    fn crit_wills(&self) -> Option<Wills> {
        self.crit.map(|crit| crit.wills)
    }

    fn pierces(&self) -> bool {
        self.crit_wills()
            .is_some_and(|wills| wills.has(Will::Verac))
    }

    /// Notes the hit's damage the first time the blow is seen; a later hit of the same tick keeps the first.
    fn record_damage(&mut self, damage: f32) {
        if let Some(crit) = &mut self.crit {
            crit.damage.get_or_insert(damage);
        }
    }

    /// The heal and effects the blow earned, if it crit.
    fn aftermath(&self) -> Option<(f32, Vec<TargetEffect>)> {
        let crit = self.crit?;
        let heal = crit
            .damage
            .map_or(0.0, |damage| guthan_heal(crit.wills, damage));
        Some((heal, target_effects(crit.wills)))
    }
}

static ATTACK: Mutex<Option<Attack<PlayerRef>>> = Mutex::new(None);

fn record() -> std::sync::MutexGuard<'static, Option<Attack<PlayerRef>>> {
    ATTACK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Wills on the helmet of `player`, only while the whole Terrasteel set is worn.
fn worn_wills(host: &dyn mod_api::Host, player: PlayerRef) -> Option<Wills> {
    if armor::pieces_worn(host, player, ArmorSet::Terrasteel) != FULL_SET {
        return None;
    }
    LivingRef::new(player.body(host)?.entity())
        .with_equipment(host, EquipmentSlot::Head, |stack| {
            stack.get(&WillsComponent)
        })
        .flatten()
        .filter(|wills| wills.any())
}

/// Applies what the finished blow earned: the target's effects and Guthan's heal.
fn flush(host: &mut dyn ServerHost) {
    let Some(attack) = record().take() else {
        return;
    };
    let Some((heal, effects)) = attack.aftermath() else {
        return;
    };
    if heal > 0.0
        && let Some(body) = attack.player.body(&*host)
    {
        LivingRef::new(body.entity()).heal(host, heal);
    }
    let Some(target) = u32::try_from(attack.target)
        .ok()
        .and_then(|id| host.entity(id))
        .and_then(|entity| host.living(entity))
    else {
        return;
    };
    for effect in effects {
        if let Some(key) = host.effect_key(effect.id) {
            let instance =
                ActiveEffect::new(key, effect.ticks, effect.amplifier, false, true, true);
            target.add_effect(host, &instance);
        }
    }
}

fn colored(text: Text, color: &str) -> Text {
    let mut style = TextStyle::default();
    style.color = Some(color.into());
    text.with_style(style)
}

struct HelmetPart;

#[mod_api::sunrise_part]
impl ItemPart for HelmetPart {
    /// `TerrasteelHelmItem.addArmorSetDescription`: a gray line per attached will, under the set's description.
    fn tooltip(&self, host: &dyn ClientHost, event: &mut TooltipEvent<'_, '_>) {
        if !host.modifiers().shift() {
            return;
        }
        let wills = event.stack.get(&WillsComponent).unwrap_or_default();
        for will in wills.iter() {
            let line = colored(Text::translate(will.description_key(), Vec::new()), "gray");
            let _ = event.lines.push((line, u32::MAX));
        }
    }
}

pub struct WillsModule;

impl BotaniaModule for WillsModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let helmet: ItemKey = r.item_key(terrasteel_armor::HELMET_ID);
        r.item_part(helmet, HelmetPart);
    }

    fn component_types(&self, _: &RegistrationContext, event: &mut ComponentTypesEvent<'_>) {
        event.register(ComponentType::new(COMPONENT));
    }

    fn attack_entity(&self, host: &mut dyn ServerHost, event: &mut AttackEntityEvent<'_>) -> Flow {
        flush(host);
        if let Some(player) = host.players().acting_player()
            && let Some(body) = player.body(&*host)
        {
            let player_id = body.wire_id();
            *record() = Some(Attack::new(player, player_id, event.entity));
        }
        Flow::Continue
    }

    fn critical_hit(&self, host: HostSide<'_>, event: &mut CriticalHitEvent<'_>) {
        let HostSide::Server(host) = host else {
            return;
        };
        if !event.critical {
            return;
        }
        let mut guard = record();
        let Some(attack) = guard.as_mut().filter(|attack| attack.crit.is_none()) else {
            return;
        };
        let host = &*host;
        let Some(wills) = worn_wills(host, attack.player) else {
            return;
        };
        let Some(body) = attack.player.body(host) else {
            return;
        };
        let wearer = LivingRef::new(body.entity());
        if let (Some(health), Some(max)) = (wearer.health(host), wearer.max_health(host)) {
            event.damage_multiplier *= crit_multiplier(wills, health, max);
        }
        attack.crit = Some(Crit {
            wills,
            damage: None,
        });
    }

    fn living_incoming_damage(
        &self,
        _: &mut dyn HitHost,
        event: &mut LivingIncomingDamageEvent<'_>,
    ) -> Flow {
        let mut guard = record();
        let Some(attack) = guard.as_mut() else {
            return Flow::Continue;
        };
        if !attack.is_blow(event.entity, event.source.causing, event.source.damage_type) {
            return Flow::Continue;
        }
        attack.record_damage(event.container.original());
        if attack.pierces() {
            event
                .container
                .add_reduction_modifier(Reduction::Armor, |_, _| 0.0);
        }
        Flow::Continue
    }

    fn entity_tick_post(&self, host: HostSide<'_>, event: &mut EntityTickPostEvent<'_>) {
        if let HostSide::Server(host) = host
            && event.kind == PLAYER_KIND
        {
            flush(host);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYER: i32 = 7;
    const TARGET: i32 = 42;

    fn wills(of: &[Will]) -> Wills {
        of.iter()
            .fold(Wills::default(), |wills, will| wills.with(*will))
    }

    fn attack(of: &[Will]) -> Attack<u32> {
        let mut attack = Attack::new(1_u32, PLAYER, TARGET);
        attack.crit = Some(Crit {
            wills: wills(of),
            damage: None,
        });
        attack
    }

    #[test]
    fn there_are_six_wills_in_the_jars_order() {
        let names: Vec<_> = Will::ALL.iter().map(|will| will.name()).collect();
        assert_eq!(
            names,
            ["ahrim", "dharok", "guthan", "torag", "verac", "karil"]
        );
    }

    #[test]
    fn each_will_has_distinct_bits_ids_and_keys() {
        for (i, will) in Will::ALL.into_iter().enumerate() {
            assert_eq!(will.bit(), 1 << i);
            assert_eq!(
                will.item_id(),
                format!("botania:ancient_will_{}", will.name())
            );
            assert_eq!(will.tag_key(), format!("AncientWill_{}", will.name()));
            assert_eq!(
                will.description_key(),
                format!("botania.armorset.will_{}.desc", will.name())
            );
        }
    }

    #[test]
    fn wills_start_empty_and_accumulate() {
        let none = Wills::default();
        assert!(!none.any());
        let mut have = none;
        for (i, will) in Will::ALL.into_iter().enumerate() {
            assert!(!have.has(will));
            have = have.with(will);
            assert!(have.has(will));
            assert_eq!(have.iter().count(), i + 1);
        }
        assert!(have.any());
    }

    #[test]
    fn attaching_a_will_twice_changes_nothing() {
        let once = Wills::default().with(Will::Karil);
        assert_eq!(once.with(Will::Karil), once);
    }

    #[test]
    fn the_component_round_trips_every_subset() {
        for bits in 0_u8..64 {
            let value = Wills(bits);
            let tag = WillsComponent.encode(value);
            assert_eq!(WillsComponent.decode(&tag), Some(value));
        }
    }

    #[test]
    fn the_component_writes_only_the_attached_wills_as_the_jars_keys() {
        let Tag::Compound(nbt) = WillsComponent.encode(wills(&[Will::Dharok, Will::Verac])) else {
            panic!("not a compound");
        };
        assert_eq!(nbt.len(), 2);
        assert!(nbt.get(&key("AncientWill_dharok")).is_some());
        assert!(nbt.get(&key("AncientWill_verac")).is_some());
        assert!(nbt.get(&key("AncientWill_ahrim")).is_none());
    }

    #[test]
    fn the_component_reads_a_jar_made_helmet_and_ignores_false_or_other_keys() {
        let mut nbt = Compound::new();
        nbt.insert(key("AncientWill_ahrim"), Tag::Byte(1));
        nbt.insert(key("AncientWill_torag"), Tag::Byte(0));
        nbt.insert(key("Damage"), Tag::Int(3));
        assert_eq!(
            WillsComponent.decode(&Tag::Compound(nbt)),
            Some(wills(&[Will::Ahrim]))
        );
    }

    #[test]
    fn the_component_refuses_a_tag_that_is_not_a_compound() {
        assert_eq!(WillsComponent.decode(&Tag::Byte(1)), None);
        assert_eq!(WillsComponent.decode(&Tag::Int(1)), None);
    }

    #[test]
    fn the_component_id_is_botanias() {
        assert_eq!(WillsComponent.id(), "botania:ancient_wills");
    }

    #[test]
    fn the_readout_says_none_without_wills() {
        assert_eq!(describe(Wills::default()), "Terrasteel Helmet: wills none");
    }

    #[test]
    fn the_readout_lists_wills_in_the_jars_order() {
        assert_eq!(
            describe(wills(&[Will::Karil, Will::Ahrim])),
            "Terrasteel Helmet: wills ahrim, karil"
        );
        assert_eq!(
            describe(wills(&Will::ALL)),
            "Terrasteel Helmet: wills ahrim, dharok, guthan, torag, verac, karil"
        );
    }

    #[test]
    fn dharok_scales_the_crit_by_missing_health() {
        let dharok = wills(&[Will::Dharok]);
        assert_eq!(crit_multiplier(dharok, 20.0, 20.0), 1.0);
        assert_eq!(crit_multiplier(dharok, 10.0, 20.0), 1.25);
        assert_eq!(crit_multiplier(dharok, 0.0, 20.0), 1.5);
        assert_eq!(crit_multiplier(dharok, 5.0, 20.0), 1.375);
    }

    #[test]
    fn dharok_scales_with_the_maximum_health() {
        let dharok = wills(&[Will::Dharok]);
        assert_eq!(crit_multiplier(dharok, 20.0, 40.0), 1.25);
        assert_eq!(crit_multiplier(dharok, 1.0, 2.0), 1.25);
    }

    #[test]
    fn without_dharok_the_crit_is_unchanged() {
        for will in Will::ALL.into_iter().filter(|will| *will != Will::Dharok) {
            assert_eq!(crit_multiplier(wills(&[will]), 1.0, 20.0), 1.0);
        }
        assert_eq!(crit_multiplier(Wills::default(), 1.0, 20.0), 1.0);
    }

    #[test]
    fn the_half_health_dharok_crit_on_a_zombie_is_one_and_a_quarter() {
        let wills = wills(&[Will::Dharok, Will::Karil]);
        assert_eq!(crit_multiplier(wills, 10.0, 20.0), 1.25);
    }

    #[test]
    fn ahrim_weakens_for_twenty_ticks_at_amplifier_one() {
        assert_eq!(
            target_effects(wills(&[Will::Ahrim])),
            [TargetEffect {
                id: "minecraft:weakness",
                ticks: 20,
                amplifier: 1
            }]
        );
    }

    #[test]
    fn torag_slows_for_sixty_ticks_at_amplifier_one() {
        assert_eq!(
            target_effects(wills(&[Will::Torag])),
            [TargetEffect {
                id: "minecraft:slowness",
                ticks: 60,
                amplifier: 1
            }]
        );
    }

    #[test]
    fn karil_withers_for_sixty_ticks_at_amplifier_one() {
        assert_eq!(
            target_effects(wills(&[Will::Karil])),
            [TargetEffect {
                id: "minecraft:wither",
                ticks: 60,
                amplifier: 1
            }]
        );
    }

    #[test]
    fn dharok_guthan_and_verac_put_no_effect_on_the_target() {
        for will in [Will::Dharok, Will::Guthan, Will::Verac] {
            assert!(target_effects(wills(&[will])).is_empty());
        }
        assert!(target_effects(Wills::default()).is_empty());
    }

    #[test]
    fn all_wills_queue_the_three_effects_in_the_jars_order() {
        let ids: Vec<_> = target_effects(wills(&Will::ALL))
            .iter()
            .map(|effect| effect.id)
            .collect();
        assert_eq!(
            ids,
            [
                "minecraft:weakness",
                "minecraft:slowness",
                "minecraft:wither"
            ]
        );
    }

    #[test]
    fn guthan_heals_a_quarter_of_the_damage() {
        let guthan = wills(&[Will::Guthan]);
        assert_eq!(guthan_heal(guthan, 8.0), 2.0);
        assert_eq!(guthan_heal(guthan, 0.0), 0.0);
        assert_eq!(guthan_heal(guthan, 10.0), 2.5);
    }

    #[test]
    fn only_guthan_heals() {
        for will in Will::ALL.into_iter().filter(|will| *will != Will::Guthan) {
            assert_eq!(guthan_heal(wills(&[will]), 8.0), 0.0);
        }
    }

    #[test]
    fn a_new_attack_has_not_crit() {
        let attack = Attack::new(1_u32, PLAYER, TARGET);
        assert_eq!(attack.crit_wills(), None);
        assert!(!attack.pierces());
        assert_eq!(attack.aftermath(), None);
    }

    #[test]
    fn the_blow_is_the_players_melee_on_the_recorded_target() {
        let attack = attack(&[Will::Verac]);
        assert!(attack.is_blow(TARGET, PLAYER, "minecraft:player_attack"));
        assert!(!attack.is_blow(TARGET + 1, PLAYER, "minecraft:player_attack"));
        assert!(!attack.is_blow(TARGET, PLAYER + 1, "minecraft:player_attack"));
        assert!(!attack.is_blow(TARGET, PLAYER, "minecraft:arrow"));
        assert!(!attack.is_blow(TARGET, PLAYER, "minecraft:mob_attack"));
    }

    #[test]
    fn only_a_verac_crit_pierces_armour() {
        assert!(attack(&[Will::Verac]).pierces());
        assert!(attack(&[Will::Verac, Will::Karil]).pierces());
        assert!(!attack(&[Will::Karil]).pierces());
        assert!(!attack(&[]).pierces());
    }

    #[test]
    fn the_first_damage_of_the_blow_is_the_one_kept() {
        let mut attack = attack(&[Will::Guthan]);
        attack.record_damage(8.0);
        attack.record_damage(100.0);
        assert_eq!(attack.crit.and_then(|crit| crit.damage), Some(8.0));
    }

    #[test]
    fn damage_before_a_crit_is_not_recorded() {
        let mut attack = Attack::new(1_u32, PLAYER, TARGET);
        attack.record_damage(8.0);
        assert_eq!(attack.crit, None);
    }

    #[test]
    fn the_aftermath_of_a_guthan_crit_heals_a_quarter_of_the_damage() {
        let mut attack = attack(&[Will::Guthan]);
        attack.record_damage(12.0);
        assert_eq!(attack.aftermath(), Some((3.0, Vec::new())));
    }

    #[test]
    fn the_aftermath_before_any_damage_heals_nothing() {
        let attack = attack(&[Will::Guthan, Will::Karil]);
        let (heal, effects) = attack.aftermath().expect("a crit");
        assert_eq!(heal, 0.0);
        assert_eq!(effects.len(), 1);
    }

    #[test]
    fn the_aftermath_of_a_full_helmet_carries_every_effect_and_the_heal() {
        let mut attack = attack(&Will::ALL);
        attack.record_damage(20.0);
        let (heal, effects) = attack.aftermath().expect("a crit");
        assert_eq!(heal, 5.0);
        assert_eq!(effects.len(), 3);
    }
}
