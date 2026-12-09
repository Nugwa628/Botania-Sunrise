//! Mana in a Bottle (`BottledManaItem`, docs/slices/s7.md §5); the Biscuit of Totality is data only.
use std::sync::OnceLock;

use mod_api::{
    ActiveEffect, ClientHost, Component, ComponentType, ComponentTypesEvent, Compound,
    ExplosionInteraction, ExplosionSettings, Hand, HostBlockStates, HostSide, HostTransaction,
    Identifier, ItemKey, ItemPart, ItemStack, LegacyRandomSource, LevelRef,
    LivingEntityUseItemFinishEvent, LivingRef, PlayerRef, RandomSource,
    RegisterRangeSelectItemModelPropertyEvent, Registrar, RegistrationContext, ServerHost, Tag,
    Text, TooltipEvent,
};

use crate::content::pixie::{self, PixieSpawn};
use crate::module::BotaniaModule;
use crate::state::{key, whole_number};

pub const ID: &str = "botania:mana_bottle";
pub const COMPONENT: &str = "botania:mana_bottle";
pub const SWIGS_TAKEN_PROPERTY: &str = "botania:swigs_taken";
pub const SWIGS: i32 = 6;

const UNSEEDED: i64 = -1;
const KEY_SWIGS_LEFT: &str = "swigsLeft";
const KEY_SEED: &str = "randomSeed";
const TOOLTIP_KEY: &str = "botaniamisc.bottleTooltip";

/// The unbound pixie of `BottledManaItem`, 1.5 blocks above the drinker (s8.md §4.6).
fn pixie_friend_spawn([x, y, z]: [f64; 3]) -> PixieSpawn {
    PixieSpawn {
        at: [x, y + 1.5, z],
        target: None,
        summoner: None,
        damage: 0.0,
        effect: None,
        pixie_type: 0,
    }
}

/// The data of `botania:mana_bottle`, with upstream's NBT keys and defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BottleData {
    pub swigs_left: i32,
    pub seed: i64,
}

impl Default for BottleData {
    fn default() -> Self {
        Self {
            swigs_left: SWIGS,
            seed: UNSEEDED,
        }
    }
}

impl BottleData {
    /// What stays in the bottle after one swig, or `None` once it is empty.
    #[must_use]
    pub fn after_swig(self, next_seed: i64) -> Option<Self> {
        (self.swigs_left > 1).then(|| Self {
            swigs_left: self.swigs_left - 1,
            seed: next_seed,
        })
    }
}

/// The `botania:mana_bottle` component's codec.
pub struct BottleComponent;

impl Component for BottleComponent {
    type Value = BottleData;

    fn id(&self) -> &str {
        COMPONENT
    }

    fn decode(&self, value: &Tag) -> Option<BottleData> {
        let Tag::Compound(nbt) = value else {
            return None;
        };
        let number = |name: &str| nbt.get(&key(name)).and_then(whole_number);
        let default = BottleData::default();
        Some(BottleData {
            swigs_left: number(KEY_SWIGS_LEFT)
                .and_then(|v| i32::try_from(v).ok())
                .unwrap_or(default.swigs_left),
            seed: number(KEY_SEED).unwrap_or(default.seed),
        })
    }

    fn encode(&self, value: BottleData) -> Tag {
        let mut nbt = Compound::new();
        nbt.insert(key(KEY_SWIGS_LEFT), Tag::Int(value.swigs_left));
        if value.seed != UNSEEDED {
            nbt.insert(key(KEY_SEED), Tag::Long(value.seed));
        }
        Tag::Compound(nbt)
    }
}

/// `BottledManaItem.EFFECT_ACTIONS`, in the jar's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    RandomMotion,
    Water,
    SetOnFire,
    MiniExplosion,
    MegaJump,
    SetRandomHp,
    LotsOfHearts,
    DropAllItems,
    BreakNeck,
    HighestPossible,
    Hyperspeed,
    NightVision,
    PixieFriend,
    NauseaBlindness,
    DropOwnHead,
}

const EFFECTS: [Effect; 15] = [
    Effect::RandomMotion,
    Effect::Water,
    Effect::SetOnFire,
    Effect::MiniExplosion,
    Effect::MegaJump,
    Effect::SetRandomHp,
    Effect::LotsOfHearts,
    Effect::DropAllItems,
    Effect::BreakNeck,
    Effect::HighestPossible,
    Effect::Hyperspeed,
    Effect::NightVision,
    Effect::PixieFriend,
    Effect::NauseaBlindness,
    Effect::DropOwnHead,
];

impl Effect {
    /// `new Random(seed).nextInt(15)`.
    #[must_use]
    pub fn of_seed(seed: i64) -> Self {
        let index = LegacyRandomSource::new(seed).next_int_bound(EFFECTS.len() as i32);
        EFFECTS[index as usize]
    }

    /// The `MobEffectInstance`s the action adds: id, ticks, amplifier.
    #[must_use]
    pub const fn status_effects(self) -> &'static [(&'static str, i32, i32)] {
        match self {
            Self::MegaJump => &[("minecraft:resistance", 300, 5)],
            Self::LotsOfHearts => &[("minecraft:absorption", 2400, 9)],
            Self::Hyperspeed => &[("minecraft:speed", 60, 200)],
            Self::NightVision => &[("minecraft:night_vision", 6000, 0)],
            Self::NauseaBlindness => &[
                ("minecraft:nausea", 160, 3),
                ("minecraft:blindness", 160, 0),
            ],
            _ => &[],
        }
    }
}

/// The `botania:swigs_taken` item property: `nextUp` keeps each fifth at or above its threshold.
#[must_use]
pub fn swigs_taken(swigs_left: i32) -> f32 {
    if swigs_left == SWIGS {
        0.0
    } else {
        ((SWIGS - swigs_left) as f32 / (SWIGS - 1) as f32).next_up()
    }
}

/// `Hooks::register_range_select_item_model_property` (client), wired by the root at integration.
pub fn register_range_select_item_model_property(
    _: &RegistrationContext,
    event: &mut RegisterRangeSelectItemModelPropertyEvent<'_>,
) {
    let Ok(id) = Identifier::parse(SWIGS_TAKEN_PROPERTY) else {
        return;
    };
    event.register(id, |_| {
        Ok(
            |_: &dyn ClientHost, input: &mod_api::ItemModelPropertyInput<'_>| {
                swigs_taken(
                    input
                        .stack
                        .get(&BottleComponent)
                        .unwrap_or_default()
                        .swigs_left,
                )
            },
        )
    });
}

#[derive(Clone, Copy)]
struct Keys {
    bottle: ItemKey,
    glass_bottle: ItemKey,
    player_head: ItemKey,
}

static KEYS: OnceLock<Keys> = OnceLock::new();

pub struct BottleModule;

impl BotaniaModule for BottleModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let keys = Keys {
            bottle: r.item_key(ID),
            glass_bottle: r.item_key("minecraft:glass_bottle"),
            player_head: r.item_key("minecraft:player_head"),
        };
        let _ = KEYS.set(keys);
        r.item_part(keys.bottle, BottlePart);
    }

    fn component_types(&self, _: &RegistrationContext, event: &mut ComponentTypesEvent<'_>) {
        event.register(ComponentType::new(COMPONENT));
    }

    fn living_entity_use_item_finish(
        &self,
        host: HostSide<'_>,
        event: &mut LivingEntityUseItemFinishEvent<'_>,
    ) {
        let Some(&keys) = KEYS.get() else {
            return;
        };
        if event.stack.item() != keys.bottle {
            return;
        }
        let data = event.stack.get(&BottleComponent).unwrap_or_default();
        match host {
            HostSide::Server(host) => {
                let Some(drinker) = event.entity.and_then(|id| Drinker::find(host, id)) else {
                    return;
                };
                drinker.swig(host, keys, data, event.hand, event.stack, event.result);
            }
            HostSide::Client(_) => {
                *event.result = match data.after_swig(UNSEEDED) {
                    Some(next) => refill(event.stack, next),
                    None => Some(ItemStack::of(keys.glass_bottle)),
                };
            }
        }
    }
}

fn refill(stack: &ItemStack, data: BottleData) -> Option<ItemStack> {
    let mut stack = stack.clone();
    stack.set(&BottleComponent, data).ok()?;
    Some(stack)
}

/// `BottledManaItem.appendHoverText`.
struct BottlePart;

#[mod_api::sunrise_part]
impl ItemPart for BottlePart {
    fn tooltip(&self, _: &dyn ClientHost, event: &mut TooltipEvent<'_, '_>) {
        let _ = event
            .lines
            .push((Text::translate(TOOLTIP_KEY, Vec::new()), u32::MAX));
    }
}

#[derive(Clone, Copy)]
struct Drinker {
    living: LivingRef,
    level: LevelRef,
    player: Option<PlayerRef>,
}

/// `Math.abs(random.nextLong())`.
fn new_seed(host: &mut dyn ServerHost, level: LevelRef) -> Option<i64> {
    level.with_random(host, |random| random.next_long().wrapping_abs())
}

impl Drinker {
    fn find(host: &mut dyn ServerHost, id: i32) -> Option<Self> {
        let entity = host.entity(id.cast_unsigned())?;
        let living = host.living(entity)?;
        Some(Self {
            living,
            level: entity.level(&*host)?,
            player: living.player(&*host),
        })
    }

    /// `BottledManaItem.finishUsingItem`.
    fn swig(
        self,
        host: &mut dyn ServerHost,
        keys: Keys,
        mut data: BottleData,
        hand: Hand,
        stack: &ItemStack,
        result: &mut Option<ItemStack>,
    ) {
        if data.seed == UNSEEDED {
            let Some(seed) = new_seed(host, self.level) else {
                return;
            };
            data.seed = seed;
        }
        let Some(next_seed) = new_seed(host, self.level) else {
            return;
        };
        let next = data.after_swig(next_seed);
        // Upstream's effect sees the bottle still held; an unchanged `result` is not written back over it.
        if let Some(next) = next {
            let _ = self.living.set_hand_item(host, hand, refill(stack, next));
        }
        self.apply(host, keys, Effect::of_seed(data.seed));
        if next.is_none() {
            *result = Some(ItemStack::of(keys.glass_bottle));
        }
    }

    fn apply(self, host: &mut dyn ServerHost, keys: Keys, effect: Effect) {
        match effect {
            Effect::RandomMotion => self.random_motion(host),
            Effect::Water => self.water(host),
            Effect::SetOnFire => self.set_on_fire(host),
            Effect::MiniExplosion => self.mini_explosion(host),
            Effect::MegaJump => self.mega_jump(host),
            Effect::SetRandomHp => self.random_health(host),
            Effect::DropAllItems => self.drop_all_items(host),
            Effect::BreakNeck => self.break_neck(host),
            Effect::HighestPossible => self.highest_possible(host),
            Effect::LotsOfHearts
            | Effect::Hyperspeed
            | Effect::NightVision
            | Effect::NauseaBlindness => self.add_status_effects(host, effect),
            Effect::PixieFriend => self.pixie_friend(host),
            Effect::DropOwnHead => self.drop_own_head(host, keys),
        }
    }

    fn add_status_effects(self, host: &mut dyn ServerHost, effect: Effect) {
        for &(id, ticks, amplifier) in effect.status_effects() {
            if let Some(key) = host.effect_key(id) {
                let instance = ActiveEffect::new(key, ticks, amplifier, false, true, true);
                self.living.add_effect(host, &instance);
            }
        }
    }

    fn dry(self, host: &dyn ServerHost) -> Option<bool> {
        Some(self.level.dimension_type(host)?.water_evaporates)
    }

    fn set_velocity(self, host: &mut dyn ServerHost, velocity: [f64; 3]) {
        let entity = self.living.entity();
        if entity.set_delta_movement(host, velocity).is_ok() {
            let _ = entity.sync_velocity(host);
        }
    }

    fn random_motion(self, host: &mut dyn ServerHost) {
        let Some([_, y, _]) = self.living.entity().delta_movement(&*host) else {
            return;
        };
        let Some([x, z]) = self.level.with_random(host, |random| {
            [(); 2].map(|()| (random.next_double() - 0.5) * 3.0)
        }) else {
            return;
        };
        self.set_velocity(host, [x, y, z]);
    }

    fn water(self, host: &mut dyn ServerHost) {
        if self.dry(&*host) != Some(false) {
            return;
        }
        let Some(water) = host.fluid_key("minecraft:water") else {
            return;
        };
        let Some([x, y, z]) = self.living.entity().block_position(&*host) else {
            return;
        };
        for pos in [[x, y, z], [x, y + 1, z]] {
            let placed = host.transaction(|host, tx| {
                match self
                    .level
                    .place_fluid(host, pos, water, self.player, false, tx)
                {
                    Ok(true) => Ok(()),
                    _ => Err(()),
                }
            });
            if placed.is_ok() {
                return;
            }
        }
    }

    /// `setSecondsOnFire(4)`, scaled by 26.3's burning time attribute.
    fn set_on_fire(self, host: &mut dyn ServerHost) {
        let scale = self
            .living
            .attribute_value(&*host, "minecraft:burning_time")
            .unwrap_or(1.0);
        let ticks = (80.0 * scale).ceil() as i32;
        let entity = self.living.entity();
        if entity.fire_ticks(&*host).is_some_and(|now| now < ticks) {
            entity.set_remaining_fire_ticks(host, ticks);
        }
    }

    fn pixie_friend(self, host: &mut dyn ServerHost) {
        let Some(at) = self.living.entity().position(&*host) else {
            return;
        };
        pixie::spawn(host, self.level, pixie_friend_spawn(at));
    }

    fn mini_explosion(self, host: &mut dyn ServerHost) {
        let Some(at) = self.living.entity().position(&*host) else {
            return;
        };
        let _ = self.level.explode(
            host,
            None,
            at,
            0.25,
            false,
            ExplosionInteraction::None,
            ExplosionSettings::default(),
        );
    }

    fn mega_jump(self, host: &mut dyn ServerHost) {
        if self.dry(&*host) != Some(false) {
            return;
        }
        self.add_status_effects(host, Effect::MegaJump);
        if let Some([x, _, z]) = self.living.entity().delta_movement(&*host) {
            self.set_velocity(host, [x, 6.0, z]);
        }
    }

    fn random_health(self, host: &mut dyn ServerHost) {
        let Some(max) = self.living.max_health(&*host) else {
            return;
        };
        let Some(roll) = self.level.with_random(host, |random| random.next_double()) else {
            return;
        };
        self.living
            .set_health(host, random_health(roll, f64::from(max)));
    }

    /// `Inventory.dropAll`: main, armour (feet to head), then the offhand, scattered.
    fn drop_all_items(self, host: &mut dyn ServerHost) {
        let Some(player) = self.player else {
            return;
        };
        let Some(stacks) = player.with_inventory(&*host, |inventory| {
            inventory
                .iter()
                .filter(|(slot, _)| *slot <= 40)
                .filter_map(|(slot, stack)| Some((slot, stack.project()?)))
                .collect::<Vec<_>>()
        }) else {
            return;
        };
        for (slot, stack) in stacks {
            if player.set_inventory_slot(host, slot, None).is_ok() {
                let _ = self.living.drop(host, stack, true, false);
            }
        }
    }

    /// Turned in place; the game clamps the pitch to 90 degrees.
    fn break_neck(self, host: &mut dyn ServerHost) {
        let entity = self.living.entity();
        let Some(at) = entity.position(&*host) else {
            return;
        };
        let Some((pitch, yaw)) = self.level.with_random(host, |random| {
            let pitch = random.next_double() as f32 * 360.0;
            (pitch, random.next_double() as f32 * 180.0)
        }) else {
            return;
        };
        entity.teleport_to(host, at, Some([yaw, pitch]));
    }

    /// Teleports to the `y` of the highest non-air block of the column, as upstream (not above it).
    fn highest_possible(self, host: &mut dyn ServerHost) {
        let entity = self.living.entity();
        let Some([x, _, z]) = entity.position(&*host) else {
            return;
        };
        let Some((min_y, height)) = self.level.height(&*host) else {
            return;
        };
        let column = [x.floor() as i32, z.floor() as i32];
        let top = (min_y + 1..min_y + height).rev().find(|&y| {
            self.level
                .block_state(&*host, [column[0], y, column[1]])
                .is_some_and(|state| host.block_states().is_air(state) == Some(false))
        });
        if let Some(y) = top {
            entity.teleport_to(host, [x, f64::from(y), z], None);
        }
    }

    fn drop_own_head(self, host: &mut dyn ServerHost, keys: Keys) {
        let Some(player) = self.player else {
            return;
        };
        let Some(name) = player.profile(&*host).map(|p| p.name.to_owned()) else {
            return;
        };
        let Some(health) = self.living.health(&*host) else {
            return;
        };
        let entity = self.living.entity();
        entity.hurt(host, "minecraft:magic", health - 1.0, None, None);
        if let Some(head) = player_head(keys.player_head, &name) {
            let _ = entity.spawn_at_location(host, head, 0.0);
        }
    }
}

/// `Math.random() * getMaxHealth()`, a result `Mth.equal` to 0 raised to 0.5 health.
fn random_health(roll: f64, max: f64) -> f32 {
    let health = (roll * max) as f32;
    if health.abs() < 1.0e-5 { 0.5 } else { health }
}

/// 1.20.1's `SkullOwner` name as 26.3's `minecraft:profile`.
fn player_head(item: ItemKey, name: &str) -> Option<ItemStack> {
    let mut profile = Compound::new();
    profile.insert(key("name"), Tag::String(name.into()));
    let mut patch = Compound::new();
    patch.insert(key("minecraft:profile"), Tag::Compound(profile));
    let mut head = ItemStack::of(item);
    head.set_components(patch).ok()?;
    Some(head)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compound(entries: Vec<(&str, Tag)>) -> Tag {
        Tag::Compound(entries.into_iter().map(|(k, v)| (key(k), v)).collect())
    }

    #[test]
    fn an_empty_component_is_a_full_unseeded_bottle() {
        let data = BottleComponent.decode(&compound(vec![])).expect("decodes");
        assert_eq!(data, BottleData::default());
        assert_eq!((data.swigs_left, data.seed), (6, -1));
        assert_eq!(
            BottleComponent.encode(data),
            compound(vec![(KEY_SWIGS_LEFT, Tag::Int(6))])
        );
    }

    #[test]
    fn component_round_trips_upstream_keys() {
        let data = BottleData {
            swigs_left: 3,
            seed: 1 << 40,
        };
        let tag = BottleComponent.encode(data);
        assert_eq!(
            tag,
            compound(vec![
                ("swigsLeft", Tag::Int(3)),
                ("randomSeed", Tag::Long(1 << 40)),
            ])
        );
        assert_eq!(BottleComponent.decode(&tag), Some(data));
        assert_eq!(BottleComponent.decode(&Tag::Int(3)), None);
    }

    #[test]
    fn six_swigs_empty_the_bottle() {
        let mut data = Some(BottleData::default());
        let mut swigs = 0;
        while let Some(current) = data {
            data = current.after_swig(i64::from(swigs));
            swigs += 1;
        }
        assert_eq!(swigs, 6);
        assert_eq!(
            BottleData::default().after_swig(9),
            Some(BottleData {
                swigs_left: 5,
                seed: 9
            })
        );
    }

    // Reference values from `new java.util.Random(seed).nextInt(15)`.
    #[test]
    fn effect_follows_java_random() {
        let first_seed_per_index = [0, 6, 4, 10, 8, 14, 12, 13, 20, 26, 24, 25, 28, 2, 3];
        for (index, seed) in first_seed_per_index.into_iter().enumerate() {
            assert_eq!(Effect::of_seed(seed), EFFECTS[index], "seed {seed}");
        }
        for (seed, index) in [(42, 5), (100, 10), (1_234_567_890_123, 5), (i64::MAX, 8)] {
            assert_eq!(Effect::of_seed(seed), EFFECTS[index], "seed {seed}");
        }
    }

    #[test]
    fn status_effects_match_the_jar() {
        let all: Vec<_> = EFFECTS
            .into_iter()
            .flat_map(|e| e.status_effects().iter().map(move |s| (e, *s)))
            .collect();
        assert_eq!(
            all,
            [
                (Effect::MegaJump, ("minecraft:resistance", 300, 5)),
                (Effect::LotsOfHearts, ("minecraft:absorption", 2400, 9)),
                (Effect::Hyperspeed, ("minecraft:speed", 60, 200)),
                (Effect::NightVision, ("minecraft:night_vision", 6000, 0)),
                (Effect::NauseaBlindness, ("minecraft:nausea", 160, 3)),
                (Effect::NauseaBlindness, ("minecraft:blindness", 160, 0)),
            ]
        );
    }

    #[test]
    fn swigs_taken_reaches_each_model_threshold() {
        assert_eq!(swigs_taken(6), 0.0);
        for (swigs_left, threshold) in [(5, 0.2_f32), (4, 0.4), (3, 0.6), (2, 0.8), (1, 1.0)] {
            let value = swigs_taken(swigs_left);
            assert!(value >= threshold, "{swigs_left}: {value}");
            assert!(value < threshold + 0.001, "{swigs_left}: {value}");
        }
    }

    #[test]
    fn pixie_friend_spawns_unbound_above_the_drinker() {
        assert_eq!(
            pixie_friend_spawn([1.0, 64.0, -3.5]),
            PixieSpawn {
                at: [1.0, 65.5, -3.5],
                target: None,
                summoner: None,
                damage: 0.0,
                effect: None,
                pixie_type: 0,
            }
        );
    }

    #[test]
    fn seed_28_selects_pixie_friend() {
        assert_eq!(Effect::of_seed(28), Effect::PixieFriend);
    }

    #[test]
    fn random_health_never_rolls_zero() {
        assert_eq!(random_health(0.0, 20.0), 0.5);
        assert_eq!(random_health(0.5, 20.0), 10.0);
    }
}
