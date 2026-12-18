//! The Gaia Guardian's magic landmine ("Gaia Trap") entity (docs/slices/s10.md §3.1; lane s10-gaia-entities).
//!
//! The mine's wisps are the client lane's (`src/client/gaia_fx.rs`); this file is the server's half.
use std::ops::ControlFlow;
use std::sync::OnceLock;

use mod_api::{
    ActiveEffect, AttachmentDescriptor, AttachmentKey, EntityPart, EntityRef, EntitySpawn,
    EntityUuid, GeneralEntityCategory, GeneralEntityTickEvent, GeneralSavePolicy, Holder, LevelRef,
    LivingRef, Registrar, RegistrationContext, ServerHost, SoundSource, SpawnBody,
};

use crate::module::BotaniaModule;

pub const ID: &str = "botania:magic_landmine";
/// The attachment holding the mine's age and summoner; nothing reaches the client.
pub const STATE_ID: &str = "botania:magic_landmine_state";

/// `BotaniaEntities.MAGIC_LANDMINE`: `sized(5, 0.1)`.
const WIDTH: f64 = 5.0;
const HEIGHT: f64 = 0.1;
/// `clientTrackingRange(8)` and `updateInterval(40)`.
const TRACKING_CHUNKS: i32 = 8;
const UPDATE_INTERVAL: i32 = 40;
/// `MagicLandmineEntity.tick`: the mine goes off once it has lived this many ticks.
const TRIGGER_AGE: u32 = 55;
const DAMAGE: f32 = 10.0;
const DAMAGE_TYPE: &str = "minecraft:indirect_magic";
const SOUND: &str = "botania:gaia_trap";
/// Blindness (`MobEffects.f_19610_`) 25 ticks at amplifier 0, then Wither (`f_19615_`) 120 ticks at amplifier 2.
const EFFECTS: [(&str, i32, i32); 2] =
    [("minecraft:blindness", 25, 0), ("minecraft:wither", 120, 2)];

/// `botania:magic_landmine_state`: how long the mine has lived and who set it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MineState {
    pub age: u32,
    pub summoner: Option<u128>,
}

static STATE: OnceLock<AttachmentKey<MineState>> = OnceLock::new();

/// Spawn a mine at `at`, set by `summoner` (the Guardian); answers the entity.
pub fn spawn(
    host: &mut dyn ServerHost,
    level: LevelRef,
    summoner: EntityRef,
    at: [f64; 3],
) -> Option<EntityRef> {
    let state = STATE.get()?;
    let summoner = summoner.uuid(host);
    let entity = level.spawn_entity(host, ID, at, &EntitySpawn::new(SpawnBody::General))?;
    let mine = MineState { age: 0, summoner };
    if state
        .set(host, Holder::Entity(entity.id().get()), mine)
        .is_err()
    {
        entity.discard(host);
        return None;
    }
    Some(entity)
}

/// `Entity.tickCount` after the level's increment: the first tick sees 1.
const fn goes_off(age: u32) -> bool {
    age >= TRIGGER_AGE
}

/// The mine's bounding box: 5 wide and 0.1 tall, centred on its feet.
fn trigger_box(at: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let half = WIDTH / 2.0;
    (
        [at[0] - half, at[1], at[2] - half],
        [at[0] + half, at[1] + HEIGHT, at[2] + half],
    )
}

fn players_in_box(host: &dyn ServerHost, level: LevelRef, at: [f64; 3]) -> Vec<EntityRef> {
    let (min, max) = trigger_box(at);
    let mut found = Vec::new();
    let _ = level.visit_entities_in(host, min, max, &mut |entity| {
        if LivingRef::new(entity).player(host).is_some() {
            found.push(entity);
        }
        ControlFlow::Continue(())
    });
    found
}

/// What the mine does to one player: 10 magic damage (direct = the mine, causing = the summoner), then both effects.
fn punish(
    host: &mut dyn ServerHost,
    victim: EntityRef,
    mine: EntityRef,
    summoner: Option<EntityRef>,
) {
    victim.hurt(host, DAMAGE_TYPE, DAMAGE, Some(mine), summoner);
    for (id, ticks, amplifier) in EFFECTS {
        if let Some(effect) = host.effect_key(id) {
            let instance = ActiveEffect::new(effect, ticks, amplifier, false, true, true);
            LivingRef::new(victim).add_effect(host, &instance);
        }
    }
}

fn detonate(
    host: &mut dyn ServerHost,
    level: LevelRef,
    mine: EntityRef,
    at: [f64; 3],
    state: &MineState,
) {
    level.play_sound(host, SOUND, at, SoundSource::Neutral, 1.0, 1.0, None);
    let summoner = state
        .summoner
        .and_then(|uuid| level.entity_by_uuid(&*host, EntityUuid(uuid)));
    for victim in players_in_box(&*host, level, at) {
        punish(host, victim, mine, summoner);
    }
    mine.discard(host);
}

struct MinePart;

#[mod_api::sunrise_part]
impl EntityPart for MinePart {
    /// `MagicLandmineEntity.tick`: stand still, and at age 55 sound, hurt the players in the box and vanish.
    fn general_entity_tick(&self, event: &mut GeneralEntityTickEvent<'_>) {
        let Some(key) = STATE.get() else {
            return;
        };
        let subject = &mut event.subject;
        let Some((entity, at)) = subject.with_view(|mut view| {
            view.set_delta_movement([0.0; 3]);
            (view.handle(), view.position())
        }) else {
            return;
        };
        let host = subject.host();
        let Some(level) = entity.level(&*host) else {
            return;
        };
        let holder = Holder::Entity(entity.id().get());
        let Ok(mut state) = key.get(host, holder, MineState::clone) else {
            entity.discard(host);
            return;
        };
        state.age += 1;
        if goes_off(state.age) {
            detonate(host, level, entity, at, &state);
        } else {
            let _ = key.set(host, holder, state);
        }
    }
}

pub struct LandmineModule;

impl BotaniaModule for LandmineModule {
    /// `BotaniaEntities.MAGIC_LANDMINE`: `sized(5, 0.1)`, tracking range 8, update interval 40; never saved, never picked.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = r.declare_general_entity(
            "magic_landmine",
            GeneralEntityCategory::Misc,
            WIDTH,
            HEIGHT,
            None,
            GeneralSavePolicy::NoSave,
            true,
            false,
            false,
            None,
            TRACKING_CHUNKS,
            UPDATE_INTERVAL,
            1,
            &[],
        );
        if let Ok(state) =
            r.register_attachment_type(AttachmentDescriptor::new(STATE_ID, MineState::default))
        {
            let _ = STATE.set(state);
        }
        r.entity_part(ID, MinePart);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_mine_has_lived_no_ticks_and_has_no_summoner() {
        assert_eq!(
            MineState::default(),
            MineState {
                age: 0,
                summoner: None
            }
        );
    }

    #[test]
    fn the_mine_goes_off_on_tick_fifty_five_and_not_before() {
        assert!(!goes_off(0));
        assert!(!goes_off(54));
        assert!(goes_off(55));
        assert!(goes_off(56));
    }

    #[test]
    fn the_trigger_box_is_five_wide_and_a_tenth_tall_from_the_feet() {
        let (min, max) = trigger_box([10.5, 64.0, -3.5]);
        assert_eq!(min, [8.0, 64.0, -6.0]);
        assert_eq!(max, [13.0, 64.1, -1.0]);
    }

    #[test]
    fn the_box_matches_the_entity_size_it_is_declared_with() {
        let (min, max) = trigger_box([0.0; 3]);
        assert_eq!(max[0] - min[0], WIDTH);
        assert_eq!(max[2] - min[2], WIDTH);
        assert!((max[1] - min[1] - HEIGHT).abs() < 1e-12);
    }

    #[test]
    fn the_punishment_is_ten_indirect_magic_damage_with_blindness_then_wither_three() {
        assert_eq!(DAMAGE, 10.0);
        assert_eq!(DAMAGE_TYPE, "minecraft:indirect_magic");
        assert_eq!(
            EFFECTS,
            [("minecraft:blindness", 25, 0), ("minecraft:wither", 120, 2)]
        );
    }

    #[test]
    fn the_sound_is_the_gaia_trap_under_the_mods_namespace() {
        assert_eq!(SOUND, "botania:gaia_trap");
        assert_eq!(ID, "botania:magic_landmine");
        assert!(STATE_ID.starts_with("botania:"));
    }

    #[test]
    fn the_tracking_and_update_numbers_are_upstreams() {
        assert_eq!(TRACKING_CHUNKS, 8);
        assert_eq!(UPDATE_INTERVAL, 40);
    }
}
