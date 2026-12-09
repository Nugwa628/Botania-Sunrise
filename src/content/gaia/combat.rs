//! The Gaia Guardian hurt rules, death, per-player drops and boss bar lifecycle (docs/slices/s10.md §2.4–2.5; lane s10-guardian-combat).
use std::collections::HashMap;
use std::ops::ControlFlow;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use mod_api::{
    BossBarColor, BossBarOverlay, EntityRef, EntityUuid, Flow, HitHost, Holder, HostSide, LevelRef,
    LevelTickPostEvent, LivingDamagePostEvent, LivingDeathEvent, LivingDropsEvent,
    LivingIncomingDamageEvent, LivingRef, ParticleKey, ParticleOptions, Reduction, Registrar,
    RegistrationContext, ServerHost, SoundSource, Text,
};

use super::guardian;
use crate::content::pixie;
use crate::content::relics::relic;
use crate::module::BotaniaModule;

/// `GG.DAMAGE_CAP`.
pub const DAMAGE_CAP: f32 = 32.0;
/// `GG:459`: `invulnerableTime` never drops below this after a hit.
const MIN_HIT_INVUL: i32 = 20;
/// `GG:451–466`: the horizontal knockback speed.
const KNOCKBACK_SPEED: f64 = 0.75;
const KNOCKBACK_LIFT: f64 = 0.5;
/// `GG:451–466`: ticks before the teleport a hit schedules.
const HIT_TP_DELAY: i32 = 4;
const ARENA_RANGE: f64 = 12.0;
const ARENA_HEIGHT: f64 = 5.0;
/// `GG.getPlayersAround`: the player box half-size around the beacon centre.
const PLAYER_RANGE: f64 = 15.0;
const BAR_PREFIX: &str = "botania:gaia_";
const BAR_NAME: &str = "Guardian of Gaia";
/// A boss bar is 100 units per health point, so a half heart is not lost (`GG` `bossInfo.setProgress`, as ×100).
const BAR_SCALE: f32 = 100.0;
const WITHER: &str = "minecraft:wither";
const DEATH_SOUND: &str = "botania:gaia_death";
const LOOT_I: &str = "botania:gaia_guardian";
const LOOT_II: &str = "botania:gaia_guardian_2";
const SPIRIT: &str = "botania:life_essence";
/// The extra Gaia Spirit the true killer's loot gets over the table's flat count (`Loot`, 8 − 6 and 16 − 10).
const KILLER_SPIRIT_I: u32 = 2;
const KILLER_SPIRIT_II: u32 = 6;
const DROP_DELAY: i32 = 10;
/// Ticks without a Guardian tick after which its bar is stale, and how often stale bars are swept.
const BAR_STALE_STEPS: u64 = 100;
const SWEEP_PERIOD: u64 = 100;

static EXPLOSION_EMITTER: OnceLock<ParticleKey> = OnceLock::new();
static RUNTIME: Mutex<Runtime> = Mutex::new(Runtime::new());

/// The contract of `guardian::GuardianState` (s10-guardian-body); `s10-integrate` rewires `load_state` and `store_state` to it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct GuardianState {
    pub invul_time: i32,
    pub aggro: bool,
    pub source: [i32; 3],
    pub mob_spawn_ticks: i32,
    pub hard_mode: bool,
    pub player_count: i32,
    pub tp_delay: i32,
    pub spawn_pixies: bool,
    pub spawn_landmines: bool,
}

/// Integration seam: the Guardian's saved state, until `guardian::state` exists.
fn load_state(host: &dyn mod_api::Host, entity: EntityRef) -> Option<GuardianState> {
    let _ = (host, entity);
    None
}

/// Integration seam: write the Guardian's saved state, until `guardian::set_state` exists.
fn store_state(host: &mut dyn ServerHost, entity: EntityRef, state: &GuardianState) -> bool {
    let _ = (host, entity, state);
    false
}

/// A hit queued by the damage hooks (no host there) and applied at the next flush.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PendingHit {
    guardian: u32,
    attacker: u32,
    direct: Option<u32>,
    survived: bool,
}

/// What `GG.playersWhoAttacked` and the killing blow left for the drops.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Fight {
    attackers: Vec<u128>,
    killer: Option<u128>,
}

struct Runtime {
    now: u64,
    last_sweep: u64,
    swept_boot: bool,
    invul: Option<HashMap<u32, i32>>,
    stamps: Option<HashMap<u128, u64>>,
    fights: Option<HashMap<u32, Fight>>,
    pending: Vec<PendingHit>,
}

impl Runtime {
    const fn new() -> Self {
        Self {
            now: 0,
            last_sweep: 0,
            swept_boot: false,
            invul: None,
            stamps: None,
            fights: None,
            pending: Vec::new(),
        }
    }

    fn invul(&mut self) -> &mut HashMap<u32, i32> {
        self.invul.get_or_insert_with(HashMap::new)
    }

    fn stamps(&mut self) -> &mut HashMap<u128, u64> {
        self.stamps.get_or_insert_with(HashMap::new)
    }

    fn fights(&mut self) -> &mut HashMap<u32, Fight> {
        self.fights.get_or_insert_with(HashMap::new)
    }
}

fn runtime() -> MutexGuard<'static, Runtime> {
    RUNTIME.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `GG:436–446`: only a player's own damage hurts, and only once the spawn invulnerability is over.
#[must_use]
pub const fn accepts_hit(from_player: bool, invul: Option<i32>) -> bool {
    from_player && matches!(invul, Some(0))
}

/// `GG.hurt`, `actuallyHurt` and `getDamageAfterArmorAbsorb`: at most [`DAMAGE_CAP`].
#[must_use]
pub fn capped(damage: f32) -> f32 {
    damage.min(DAMAGE_CAP)
}

/// `GG.heal` (`:468`): healing is refused while the Guardian is invulnerable.
#[must_use]
pub const fn heal_refused(invul: i32) -> bool {
    invul != 0
}

/// `GG:451–466`: toward the direct entity, as upstream's `-(this - direct).normalize() * 0.75`.
#[must_use]
pub fn knockback(this_center: [f64; 3], direct_center: [f64; 3]) -> [f64; 3] {
    let d = [
        this_center[0] - direct_center[0],
        this_center[2] - direct_center[2],
    ];
    let len = (d[0] * d[0] + (this_center[1] - direct_center[1]).powi(2) + d[1] * d[1]).sqrt();
    if len < 1.0e-5 {
        return [0.0, KNOCKBACK_LIFT, 0.0];
    }
    [
        -d[0] / len * KNOCKBACK_SPEED,
        KNOCKBACK_LIFT,
        -d[1] / len * KNOCKBACK_SPEED,
    ]
}

/// What a surviving hit does to the saved state (`GG:451–466`).
pub(crate) fn apply_hit(state: &mut GuardianState) {
    state.tp_delay = HIT_TP_DELAY;
    state.spawn_pixies = true;
}

/// `GG:526–558`: Guardian II rolls the second table.
#[must_use]
pub const fn loot_table(hard: bool) -> &'static str {
    if hard { LOOT_II } else { LOOT_I }
}

/// The Gaia Spirit a true killer gets beyond the table's flat count.
#[must_use]
pub const fn killer_bonus(hard: bool) -> u32 {
    if hard {
        KILLER_SPIRIT_II
    } else {
        KILLER_SPIRIT_I
    }
}

/// `botania:gaia_<uuid>`, the Guardian's saved boss event.
#[must_use]
pub fn bar_id(uuid: u128) -> String {
    format!("{BAR_PREFIX}{}", relic::format_uuid(uuid))
}

/// The Guardian UUID a Gaia boss event belongs to, if `id` is one.
#[must_use]
pub fn bar_owner(id: &str) -> Option<u128> {
    relic::parse_uuid(id.strip_prefix(BAR_PREFIX)?)
}

/// A bar's value and maximum: health and max health ×100 (`§2.5`).
#[must_use]
pub fn bar_values(health: f32, max: f32) -> (i32, i32) {
    let scaled = |v: f32| (v.max(0.0) * BAR_SCALE).round() as i32;
    (scaled(health), scaled(max).max(1))
}

/// Whether a Gaia bar's Guardian has not ticked since `now − BAR_STALE_STEPS` (never, if unseen).
#[must_use]
pub fn bar_is_stale(last_tick: Option<u64>, now: u64) -> bool {
    last_tick.is_none_or(|seen| now.saturating_sub(seen) > BAR_STALE_STEPS)
}

/// `GG.getArenaBB` around the beacon.
#[must_use]
pub fn arena_box(source: [i32; 3]) -> ([f64; 3], [f64; 3]) {
    let [x, y, z] = source.map(f64::from);
    (
        [x - ARENA_RANGE, y - ARENA_HEIGHT, z - ARENA_RANGE],
        [x + ARENA_RANGE, y + ARENA_HEIGHT, z + ARENA_RANGE],
    )
}

/// `GG.getPlayersAround`: beacon centre ± 15.
#[must_use]
pub fn players_box(source: [i32; 3]) -> ([f64; 3], [f64; 3]) {
    let [x, y, z] = source.map(|c| f64::from(c) + 0.5);
    (
        [x - PLAYER_RANGE, y - PLAYER_RANGE, z - PLAYER_RANGE],
        [x + PLAYER_RANGE, y + PLAYER_RANGE, z + PLAYER_RANGE],
    )
}

fn is_guardian_kind(kind: &str) -> bool {
    kind == guardian::ID
}

fn entities_in(
    host: &dyn mod_api::Host,
    level: LevelRef,
    (min, max): ([f64; 3], [f64; 3]),
) -> Vec<EntityRef> {
    let mut found = Vec::new();
    let _ = level.visit_entities_in(host, min, max, &mut |entity| {
        found.push(entity);
        ControlFlow::Continue(())
    });
    found
}

fn players_in(
    host: &dyn mod_api::Host,
    level: LevelRef,
    area: ([f64; 3], [f64; 3]),
) -> Vec<mod_api::PlayerRef> {
    entities_in(host, level, area)
        .into_iter()
        .filter_map(|entity| LivingRef::new(entity).player(host))
        .collect()
}

fn entity_by_id(host: &dyn mod_api::Host, id: u32) -> Option<EntityRef> {
    host.entity(id)
}

fn true_player_uuid(host: &mut dyn ServerHost, entity: EntityRef) -> Option<u128> {
    LivingRef::new(entity).player(&*host)?;
    entity.uuid(host)
}

/// The Guardian's boss bar, found by id or created pink, progress style, "Guardian of Gaia".
fn ensure_bar(host: &mut dyn ServerHost, uuid: u128) -> Option<mod_api::BossBarRef> {
    let id = bar_id(uuid);
    if let Some(bar) = host.boss_bar(&id) {
        return Some(bar);
    }
    match host.create_boss_bar(&id, Text::literal(BAR_NAME)) {
        Ok(Some(bar)) => {
            bar.set_color(host, BossBarColor::Pink);
            bar.set_overlay(host, BossBarOverlay::Progress);
            Some(bar)
        }
        other => {
            eprintln!(
                "Gaia Guardian {}: its boss bar could not be created: {other:?}",
                relic::format_uuid(uuid)
            );
            None
        }
    }
}

/// Bar value, maximum and viewers (`§2.5`): the players around, refreshed each tick.
fn refresh_bar(host: &mut dyn ServerHost, guardian: EntityRef, state: &GuardianState) {
    let (Some(uuid), Some(level)) = (guardian.uuid(host), guardian.level(&*host)) else {
        return;
    };
    let living = LivingRef::new(guardian);
    let (Some(health), Some(max)) = (living.health(&*host), living.max_health(&*host)) else {
        return;
    };
    let Some(bar) = ensure_bar(host, uuid) else {
        return;
    };
    let (value, maximum) = bar_values(health, max);
    bar.set_max(host, maximum);
    bar.set_value(host, value);
    let around = players_in(&*host, level, players_box(state.source));
    let current = bar.players(&*host).unwrap_or_default();
    for player in &current {
        if !around.contains(player) {
            bar.remove_player(host, *player);
        }
    }
    for player in around {
        if !current.contains(&player) {
            bar.add_player(host, player);
        }
    }
}

fn remove_bar(host: &mut dyn ServerHost, uuid: u128) {
    if let Some(bar) = host.boss_bar(&bar_id(uuid)) {
        bar.remove(host);
    }
}

/// Apply what the damage hooks queued: the attackers for the drops, the knockback and the teleport schedule.
fn flush(host: &mut dyn ServerHost) {
    let hits = std::mem::take(&mut runtime().pending);
    for hit in hits {
        let Some(guardian) = entity_by_id(&*host, hit.guardian) else {
            continue;
        };
        if let Some(uuid) =
            entity_by_id(&*host, hit.attacker).and_then(|e| true_player_uuid(host, e))
        {
            let mut rt = runtime();
            let fight = rt.fights().entry(hit.guardian).or_default();
            if !fight.attackers.contains(&uuid) {
                fight.attackers.push(uuid);
            }
        }
        if !hit.survived {
            continue;
        }
        let Some(mut state) = load_state(&*host, guardian) else {
            continue;
        };
        if let Some(direct) = hit.direct.and_then(|id| entity_by_id(&*host, id))
            && let (Some(this), Some(other)) = (guardian.position(&*host), direct.position(&*host))
        {
            let velocity = knockback(this, other);
            if guardian.set_delta_movement(host, velocity).is_ok() {
                let _ = guardian.sync_velocity(host);
            }
        }
        apply_hit(&mut state);
        store_state(host, guardian, &state);
    }
}

/// `living_heal` (`GG:468`): cancel while invulnerable. `s10-integrate` forwards the hook here.
#[must_use]
pub fn on_living_heal(kind: &str, entity: u32) -> Flow {
    if !is_guardian_kind(kind) {
        return Flow::Continue;
    }
    match runtime().invul().get(&entity) {
        Some(invul) if !heal_refused(*invul) => Flow::Continue,
        _ => Flow::Cancel,
    }
}

fn on_hurt(level: &mut dyn HitHost, event: &mut LivingIncomingDamageEvent<'_>) -> Flow {
    let causing = level.causing().and_then(|view| match view.holder() {
        Some(Holder::Player(_)) => Some(view.id()),
        _ => None,
    });
    let invul = runtime().invul().get(&event.entity.unsigned_abs()).copied();
    let Some(attacker) = causing.filter(|_| accepts_hit(true, invul)) else {
        return Flow::Cancel;
    };
    let guardian = event.entity.unsigned_abs();
    runtime().pending.push(PendingHit {
        guardian,
        attacker,
        direct: u32::try_from(event.source.direct)
            .ok()
            .filter(|id| *id != 0),
        survived: false,
    });
    let damage = capped(event.container.new_damage());
    let _ = event.container.set_new_damage(damage);
    event
        .container
        .add_reduction_modifier(Reduction::Armor, |_, v| capped(v));
    let current = event.container.post_attack_invulnerability_ticks();
    let _ = event
        .container
        .set_post_attack_invulnerability_ticks(current.max(MIN_HIT_INVUL));
    Flow::Continue
}

fn on_damaged(level: &mut dyn HitHost, event: &LivingDamagePostEvent<'_>) {
    let alive = level
        .victim()
        .and_then(|view| view.health())
        .is_some_and(|health| health > 0.0);
    let guardian = event.entity.unsigned_abs();
    if let Some(hit) = runtime()
        .pending
        .iter_mut()
        .rev()
        .find(|hit| hit.guardian == guardian)
    {
        hit.survived = alive;
    }
}

/// Kill the arena's Gaia pixies and discard its landmines (`GG:475–517`).
fn clear_arena(host: &mut dyn ServerHost, level: LevelRef, source: [i32; 3]) {
    for entity in entities_in(&*host, level, arena_box(source)) {
        let kind = entity
            .kind(&*host)
            .and_then(|key| key.id(&*host))
            .map(|id| id.to_string());
        match kind.as_deref() {
            Some(super::landmine::ID) => {
                entity.discard(host);
            }
            Some(pixie::ID) if is_gaia_pixie(host, entity) => {
                entity.discard(host);
            }
            _ => {}
        }
    }
}

fn is_gaia_pixie(host: &mut dyn ServerHost, entity: EntityRef) -> bool {
    pixie::state_key()
        .and_then(|key| {
            key.get(host, Holder::Entity(entity.id()), |state| state.pixie_type)
                .ok()
        })
        .is_some_and(|ty| ty == 1)
}

fn on_death(host: &mut dyn ServerHost, event: &LivingDeathEvent<'_>) {
    flush(host);
    let Some(entity) = entity_by_id(&*host, event.entity) else {
        return;
    };
    let Some(uuid) = entity.uuid(host) else {
        return;
    };
    let killer = u32::try_from(event.source.causing)
        .ok()
        .filter(|id| *id != 0)
        .and_then(|id| entity_by_id(&*host, id))
        .and_then(|killer| true_player_uuid(host, killer));
    runtime().fights().entry(event.entity).or_default().killer = killer;
    runtime().invul().remove(&event.entity);
    runtime().stamps().remove(&uuid);
    remove_bar(host, uuid);
    let (Some(state), Some(level), Some(at)) = (
        load_state(&*host, entity),
        entity.level(&*host),
        entity.position(&*host),
    ) else {
        eprintln!(
            "Gaia Guardian {}: death without its state; the arena is not cleared",
            relic::format_uuid(uuid)
        );
        return;
    };
    if let Some(wither) = host.effect_key(WITHER) {
        for player in players_in(&*host, level, players_box(state.source)) {
            LivingRef::new(player.entity()).remove_effect(host, wither);
        }
    }
    clear_arena(host, level, state.source);
    let pitch = level
        .with_random(host, |random| {
            (1.0 + (random.next_float() - random.next_float()) * 0.2) * 0.7
        })
        .unwrap_or(0.7);
    level.play_sound(
        host,
        DEATH_SOUND,
        at,
        SoundSource::Hostile,
        1.0,
        pitch,
        None,
    );
    if let Some(emitter) = EXPLOSION_EMITTER.get() {
        level.send_particles(
            host,
            &ParticleOptions::simple(*emitter),
            None,
            at,
            [0.0; 3],
            0.0,
            1,
        );
    }
}

fn on_drops(host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) -> Flow {
    flush(host);
    let fight = runtime().fights().remove(&event.entity).unwrap_or_default();
    let Some(entity) = entity_by_id(&*host, event.entity) else {
        return Flow::Cancel;
    };
    let (Some(state), Some(level)) = (load_state(&*host, entity), entity.level(&*host)) else {
        eprintln!(
            "Gaia Guardian {}: no state or level for its drops",
            event.entity
        );
        return Flow::Cancel;
    };
    if state.mob_spawn_ticks > 0 {
        return Flow::Cancel;
    }
    for uuid in fight.attackers {
        let Some(player) = level
            .entity_by_uuid(&*host, EntityUuid(uuid))
            .filter(|e| LivingRef::new(*e).player(&*host).is_some())
        else {
            continue;
        };
        let Some(at) = player.position(&*host) else {
            continue;
        };
        let true_killer = fight.killer == Some(uuid);
        let stacks =
            match level.roll_loot(host, loot_table(state.hard_mode), at, None, Some(entity)) {
                Ok(Some(stacks)) => stacks,
                other => {
                    eprintln!(
                        "Gaia Guardian loot {} failed: {other:?}",
                        loot_table(state.hard_mode)
                    );
                    continue;
                }
            };
        for mut stack in stacks {
            let id = stack.item().id(&*host).map(str::to_owned);
            match id.as_deref() {
                Some(relic::DICE_ID) => relic::bind_stack(&mut stack, uuid),
                Some(SPIRIT) if true_killer => {
                    let _ = stack.grow(killer_bonus(state.hard_mode));
                }
                _ => {}
            }
            let _ = level.spawn_item(host, at[0], at[1], at[2], stack, DROP_DELAY);
        }
    }
    Flow::Cancel
}

/// Sync the invulnerability mirror the damage hooks read, and the bar, once per Guardian tick.
fn on_tick(host: &mut dyn ServerHost, entity: u32) {
    flush(host);
    let Some(guardian) = entity_by_id(&*host, entity) else {
        return;
    };
    let Some(state) = load_state(&*host, guardian) else {
        return;
    };
    let uuid = guardian.uuid(host);
    {
        let mut rt = runtime();
        rt.invul().insert(entity, state.invul_time);
        let now = rt.now;
        if let Some(uuid) = uuid {
            rt.stamps().insert(uuid, now);
        }
    }
    refresh_bar(host, guardian, &state);
}

/// Remove Gaia bars without a recently ticking Guardian: once after a load, then every [`SWEEP_PERIOD`] steps.
fn sweep_bars(host: &mut dyn ServerHost) {
    let (due, now) = {
        let mut rt = runtime();
        rt.now += 1;
        let now = rt.now;
        let due = !rt.swept_boot || now.saturating_sub(rt.last_sweep) >= SWEEP_PERIOD;
        if due {
            rt.swept_boot = true;
            rt.last_sweep = now;
        }
        (due, now)
    };
    if !due {
        return;
    }
    for bar in host.boss_bars() {
        let Some(owner) = bar.id(&*host).as_deref().and_then(bar_owner) else {
            continue;
        };
        let seen = runtime().stamps().get(&owner).copied();
        if bar_is_stale(seen, now) {
            bar.remove(host);
        }
    }
}

pub struct CombatModule;

impl BotaniaModule for CombatModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = EXPLOSION_EMITTER.set(r.particle_key("minecraft:explosion_emitter"));
    }

    fn living_incoming_damage(
        &self,
        level: &mut dyn HitHost,
        event: &mut LivingIncomingDamageEvent<'_>,
    ) -> Flow {
        if is_guardian_kind(event.kind) {
            on_hurt(level, event)
        } else {
            Flow::Continue
        }
    }

    fn living_damage_post(&self, level: &mut dyn HitHost, event: &mut LivingDamagePostEvent<'_>) {
        if is_guardian_kind(event.kind) {
            on_damaged(level, event);
        }
    }

    fn living_death(&self, host: &mut dyn ServerHost, event: &mut LivingDeathEvent<'_>) -> Flow {
        if is_guardian_kind(event.kind) {
            on_death(host, event);
        }
        Flow::Continue
    }

    fn living_drops(&self, host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) -> Flow {
        if is_guardian_kind(event.kind) {
            on_drops(host, event)
        } else {
            Flow::Continue
        }
    }

    fn entity_tick_post(&self, host: HostSide<'_>, event: &mut mod_api::EntityTickPostEvent<'_>) {
        if let HostSide::Server(host) = host
            && is_guardian_kind(event.kind)
        {
            on_tick(host, event.entity);
        }
    }

    fn level_tick_post(&self, host: &mut dyn ServerHost, _: &mut LevelTickPostEvent) {
        flush(host);
        sweep_bars(host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_player_with_spawn_invulnerability_over_hurts_it() {
        assert!(accepts_hit(true, Some(0)));
        assert!(!accepts_hit(true, Some(1)));
        assert!(!accepts_hit(true, Some(160)));
        assert!(!accepts_hit(false, Some(0)));
        assert!(!accepts_hit(true, None));
    }

    #[test]
    fn damage_is_capped_at_thirty_two() {
        assert_eq!(capped(100.0), 32.0);
        assert_eq!(capped(32.0), 32.0);
        assert_eq!(capped(7.5), 7.5);
        assert_eq!(capped(0.0), 0.0);
    }

    #[test]
    fn healing_is_refused_while_invulnerable() {
        assert!(heal_refused(1));
        assert!(heal_refused(159));
        assert!(!heal_refused(0));
    }

    #[test]
    fn knockback_goes_toward_the_direct_entity_at_three_quarters() {
        let v = knockback([0.0, 1.0, 0.0], [-4.0, 1.0, 0.0]);
        assert!((v[0] + 0.75).abs() < 1e-9);
        assert_eq!(v[1], 0.5);
        assert!(v[2].abs() < 1e-9);
        let v = knockback([0.0, 0.0, 0.0], [0.0, 0.0, 3.0]);
        assert!(v[0].abs() < 1e-9);
        assert!((v[2] - 0.75).abs() < 1e-9);
    }

    #[test]
    fn knockback_normalises_in_three_dimensions() {
        let v = knockback([0.0, 0.0, 0.0], [3.0, 4.0, 0.0]);
        assert!((v[0] - 0.45).abs() < 1e-9);
        assert_eq!(v[1], 0.5);
    }

    #[test]
    fn knockback_from_the_same_point_is_only_the_lift() {
        assert_eq!(knockback([1.0, 2.0, 3.0], [1.0, 2.0, 3.0]), [0.0, 0.5, 0.0]);
    }

    #[test]
    fn a_surviving_hit_schedules_the_teleport_and_pixies() {
        let mut state = GuardianState {
            tp_delay: 30,
            ..GuardianState::default()
        };
        apply_hit(&mut state);
        assert_eq!(state.tp_delay, 4);
        assert!(state.spawn_pixies);
        assert!(!state.spawn_landmines);
    }

    #[test]
    fn guardian_two_rolls_the_second_table() {
        assert_eq!(loot_table(false), "botania:gaia_guardian");
        assert_eq!(loot_table(true), "botania:gaia_guardian_2");
    }

    #[test]
    fn the_true_killer_gets_two_or_six_more_spirit() {
        assert_eq!(6 + killer_bonus(false), 8);
        assert_eq!(10 + killer_bonus(true), 16);
    }

    #[test]
    fn the_bar_id_round_trips_the_uuid() {
        let uuid = 0x0123_4567_89ab_cdef_0011_2233_4455_6677_u128;
        let id = bar_id(uuid);
        assert!(id.starts_with("botania:gaia_"));
        assert_eq!(bar_owner(&id), Some(uuid));
    }

    #[test]
    fn other_boss_bars_are_not_gaia_bars() {
        assert_eq!(bar_owner("minecraft:raid/1"), None);
        assert_eq!(bar_owner("botania:gaia_not-a-uuid"), None);
        assert_eq!(bar_owner("botania:other_0123"), None);
    }

    #[test]
    fn the_bar_is_health_times_one_hundred() {
        assert_eq!(bar_values(320.0, 320.0), (32000, 32000));
        assert_eq!(bar_values(1.0, 320.0), (100, 32000));
        assert_eq!(bar_values(-3.0, 320.0), (0, 32000));
        assert_eq!(bar_values(0.0, 0.0), (0, 1));
    }

    #[test]
    fn a_bar_without_a_recent_guardian_tick_is_stale() {
        assert!(bar_is_stale(None, 5));
        assert!(!bar_is_stale(Some(5), 5));
        assert!(!bar_is_stale(Some(5), 105));
        assert!(bar_is_stale(Some(5), 106));
        assert!(!bar_is_stale(Some(9), 5));
    }

    #[test]
    fn the_arena_box_is_twelve_wide_and_five_tall() {
        let (min, max) = arena_box([10, 70, -4]);
        assert_eq!(min, [-2.0, 65.0, -16.0]);
        assert_eq!(max, [22.0, 75.0, 8.0]);
    }

    #[test]
    fn the_player_box_is_fifteen_around_the_beacon_centre() {
        let (min, max) = players_box([0, 64, 0]);
        assert_eq!(min, [-14.5, 49.5, -14.5]);
        assert_eq!(max, [15.5, 79.5, 15.5]);
    }

    #[test]
    fn only_the_guardian_kind_is_handled() {
        assert!(is_guardian_kind("botania:doppleganger"));
        assert!(!is_guardian_kind("minecraft:zombie"));
        assert!(matches!(
            on_living_heal("minecraft:zombie", 3),
            Flow::Continue
        ));
    }

    #[test]
    fn heal_is_cancelled_until_the_mirror_says_invulnerability_is_over() {
        let id = 9_001;
        assert!(matches!(on_living_heal(guardian::ID, id), Flow::Cancel));
        runtime().invul().insert(id, 5);
        assert!(matches!(on_living_heal(guardian::ID, id), Flow::Cancel));
        runtime().invul().insert(id, 0);
        assert!(matches!(on_living_heal(guardian::ID, id), Flow::Continue));
        runtime().invul().remove(&id);
    }

    #[test]
    fn the_runtime_keeps_attackers_once_and_forgets_them_on_drops() {
        let mut rt = runtime();
        let fight = rt.fights().entry(9_002).or_default();
        fight.attackers.push(1);
        fight.killer = Some(1);
        assert_eq!(
            rt.fights().remove(&9_002).map(|f| f.attackers),
            Some(vec![1])
        );
        assert!(rt.fights().remove(&9_002).is_none());
    }

    #[test]
    fn constants_match_upstream() {
        assert_eq!(DAMAGE_CAP, 32.0);
        assert_eq!(MIN_HIT_INVUL, 20);
        assert_eq!(HIT_TP_DELAY, 4);
        assert_eq!(BAR_NAME, "Guardian of Gaia");
    }
}
