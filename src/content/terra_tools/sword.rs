//! Terra Blade burst firing, C2S swing payload and burst hit callback (docs/slices/s10.md §1.2, §7.1; lane s10-terra-sword).
use std::ops::ControlFlow;
use std::sync::Arc;

use mod_api::{
    AttackEntityEvent, ClientHost, EntityRef, EntityUuid, EquipmentSlot, Flow, Hand,
    IPayloadContext, IPayloadHandler, Identifier, ItemStack, LeftClickEmptyEvent, LevelRef,
    LivingRef, PayloadBytes, PayloadHandleError, PayloadId, PayloadWork, PlayerRef, Registrar,
    RegistrationContext, ServerHost, SoundSource,
};

use crate::content::burst::{self, BurstState};
use crate::content::lens::BurstProps;
use crate::module::BotaniaModule;

pub const ID: &str = "botania:terra_sword";
pub const SWING_PAYLOAD: &str = "botania:terra_blade_swing";
/// `BotaniaSounds.terraBlade`.
pub const SOUND: &str = "botania:terrablade";

/// `TerraBladeItem.getBurst`: the burst's colour, mana, starting mana, minimum mana loss, loss per tick and gravity.
const COLOR: u32 = 0x20FF20;
const BURST_MANA: i32 = 100;
const MIN_MANA_LOSS: i32 = 40;
const LOSS_PER_TICK: f32 = 4.0;
const GRAVITY: f32 = 0.0;
/// `getBurst`'s `Vec3.scale` of the player-look velocity.
const SPEED_SCALE: f32 = 7.0;
/// `ThrowableProjectile(type, owner, level)` puts the projectile at `getEyeY() - 0.1F`.
const EYE_DROP: f32 = 0.1;
/// `updateBurst`'s `AABB.inflate` and `hurt` mana cost.
const HIT_INFLATE: f64 = 1.0;
const HIT_MANA: i32 = 33;
/// `4.0F + terrasteelItemTier.getAttackDamageBonus()`.
const TIER_BONUS: f32 = 4.0;
const HIT_DAMAGE: f32 = 4.0 + TIER_BONUS;
/// `hurtTime` has no accessor; its 10-tick flash ends when the 20-tick damage cooldown drops to 10.
const HURT_FLASH_COOLDOWN: i32 = 10;

/// `trySpawnBurst`'s gate: not a spectator, the main hand holds the blade and the attack strength is exactly full.
#[must_use]
pub fn may_swing(spectator: bool, holds_blade: bool, attack_strength: f32) -> bool {
    !spectator && holds_blade && attack_strength == 1.0
}

/// The burst's properties as `getBurst` sets them.
#[must_use]
pub fn blade_props() -> BurstProps {
    BurstProps {
        mana: BURST_MANA,
        pre_loss: MIN_MANA_LOSS,
        loss: LOSS_PER_TICK,
        gravity: GRAVITY,
        motion: 1.0,
        color: COLOR,
    }
}

/// Where the burst starts: the player's eye, dropped by 0.1.
#[must_use]
pub fn burst_origin(eye: [f64; 3]) -> [f64; 3] {
    [eye[0], eye[1] - f64::from(EYE_DROP), eye[2]]
}

/// `calculateBurstVelocity` of the player's look, times 7: yaw and pitch in degrees.
#[must_use]
pub fn swing_velocity(yaw: f32, pitch: f32) -> [f64; 3] {
    let (yaw, pitch) = (
        yaw / 180.0 * std::f32::consts::PI,
        pitch / 180.0 * std::f32::consts::PI,
    );
    let look = [
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    ];
    look.map(|c| f64::from(c * 0.4) / 2.0 * f64::from(SPEED_SCALE))
}

/// The box `updateBurst` searches: the burst's step from its previous position, inflated by 1.
#[must_use]
pub fn hit_box(pos: [f64; 3], previous: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (
        std::array::from_fn(|i| pos[i].min(previous[i]) - HIT_INFLATE),
        std::array::from_fn(|i| pos[i].max(previous[i]) + HIT_INFLATE),
    )
}

/// Whether the burst's thrower may hit the target: only a player hitting a player needs `canHarmPlayer`.
#[must_use]
pub fn may_hit(thrower_is_player: bool, target_is_player: bool, can_harm: bool) -> bool {
    !(thrower_is_player && target_is_player) || can_harm
}

/// The burst's mana after a hit, or `None` when it cannot pay for one.
#[must_use]
pub fn mana_after_hit(mana: i32) -> Option<i32> {
    (mana >= HIT_MANA).then(|| mana - HIT_MANA)
}

/// Who the damage is attributed to, as `hurt`'s damage type, direct and causing entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Player(EntityRef),
    Mob(EntityRef),
    Generic,
}

impl Source {
    #[must_use]
    pub fn damage_type(self) -> &'static str {
        match self {
            Self::Player(_) => "minecraft:player_attack",
            Self::Mob(_) => "minecraft:mob_attack",
            Self::Generic => "minecraft:generic",
        }
    }

    #[must_use]
    pub fn entity(self) -> Option<EntityRef> {
        match self {
            Self::Player(entity) | Self::Mob(entity) => Some(entity),
            Self::Generic => None,
        }
    }
}

fn is_player(host: &dyn ServerHost, entity: EntityRef) -> bool {
    LivingRef::new(entity).player(host).is_some()
}

fn thrower_of(host: &mut dyn ServerHost, level: LevelRef, burst: EntityRef) -> Option<EntityRef> {
    let uuid = burst::thrower_of(host, burst)?;
    level.entity_by_uuid(&*host, EntityUuid(uuid))
}

fn source_of(host: &dyn ServerHost, thrower: Option<EntityRef>) -> Source {
    match thrower {
        Some(entity) if is_player(host, entity) => Source::Player(entity),
        Some(entity) if host.living(entity).is_some() => Source::Mob(entity),
        _ => Source::Generic,
    }
}

fn candidates(host: &mut dyn ServerHost, level: LevelRef, burst: EntityRef) -> Vec<EntityRef> {
    let (Some(pos), Some(previous)) = (burst.position(&*host), burst.previous_position(&*host))
    else {
        return Vec::new();
    };
    let (min, max) = hit_box(pos, previous);
    let mut found = Vec::new();
    let _ = level.visit_entities_in(&*host, min, max, &mut |entity| {
        found.push(entity);
        ControlFlow::Continue(())
    });
    found
}

fn hittable(host: &dyn ServerHost, target: EntityRef, thrower: Option<EntityRef>) -> bool {
    if host.living(target).is_none() || Some(target) == thrower {
        return false;
    }
    let target_player = LivingRef::new(target).player(host);
    if target_player.is_some_and(|player| player.is_spectator(host) == Some(true)) {
        return false;
    }
    let thrower_player = thrower.and_then(|entity| LivingRef::new(entity).player(host));
    let can_harm = match (thrower_player, target_player) {
        (Some(thrower), Some(target)) => thrower.can_harm(host, target).unwrap_or(false),
        _ => true,
    };
    if !may_hit(thrower_player.is_some(), target_player.is_some(), can_harm) {
        return false;
    }
    target
        .damage_cooldown_time(host)
        .is_none_or(|cooldown| cooldown <= HURT_FLASH_COOLDOWN)
}

/// Called each tick by [`crate::content::burst`] when the burst's lens stack is `botania:terra_sword`.
pub fn update_burst(
    host: &mut dyn ServerHost,
    level: LevelRef,
    burst: EntityRef,
    state: &mut BurstState,
) -> bool {
    let thrower = thrower_of(host, level, burst);
    for target in candidates(host, level, burst) {
        if !hittable(&*host, target, thrower) {
            continue;
        }
        let Some(mana) = mana_after_hit(state.mana) else {
            continue;
        };
        state.mana = mana;
        let source = source_of(&*host, thrower);
        let _ = target.hurt(
            host,
            source.damage_type(),
            HIT_DAMAGE,
            source.entity(),
            source.entity(),
        );
        return true;
    }
    false
}

fn blade_key(host: &dyn mod_api::Host) -> Option<mod_api::ItemKey> {
    host.item_key(&Identifier::parse(ID).ok()?)
}

fn held_blade(host: &dyn mod_api::Host, player: PlayerRef) -> Option<ItemStack> {
    let blade = blade_key(host)?;
    LivingRef::new(player.body(host)?.entity())
        .with_hand_item(host, Hand::Main, |stack| {
            (stack.item() == blade).then(|| stack.project()).flatten()
        })
        .flatten()
}

/// `TerraBladeItem.trySpawnBurst`: fire the burst, wear the blade by 1 and play the sound; answers whether it fired.
pub fn try_spawn_burst(host: &mut dyn ServerHost, player: PlayerRef) -> bool {
    let spectator = player.is_spectator(&*host).unwrap_or(false);
    let strength = player.attack_strength_scale(&*host, 0.0).unwrap_or(0.0);
    let stack = held_blade(&*host, player);
    if !may_swing(spectator, stack.is_some(), strength) {
        return false;
    }
    let Some(body) = player.body(&*host) else {
        return false;
    };
    let entity = body.entity();
    let (Some(level), Some(eye), Some([yaw, pitch])) = (
        player.level(&*host),
        entity.eye_position(&*host),
        entity.rotation(&*host),
    ) else {
        return false;
    };
    let origin = burst_origin(eye);
    let fired = burst::spawn_from_entity(
        host,
        level,
        origin,
        swing_velocity(yaw, pitch),
        blade_props(),
        stack,
        entity,
    );
    if fired.is_none() {
        return false;
    }
    let _ = LivingRef::new(entity).hurt_and_break(host, EquipmentSlot::MainHand, 1);
    let at = entity.position(&*host).unwrap_or(origin);
    level.play_sound(host, SOUND, at, SoundSource::Players, 1.0, 1.0, None);
    true
}

struct SwingWork;

impl PayloadWork for SwingWork {
    fn run(&self, context: &mut dyn IPayloadContext) -> Result<(), String> {
        let player = context.player().map_err(|error| format!("{error:?}"))?;
        let host = context
            .server_host()
            .map_err(|error| format!("{error:?}"))?;
        try_spawn_burst(host, player);
        Ok(())
    }
}

struct SwingHandler;

impl IPayloadHandler for SwingHandler {
    fn handle(
        &self,
        _payload: PayloadBytes,
        context: &mut dyn IPayloadContext,
    ) -> Result<(), PayloadHandleError> {
        context
            .enqueue_work(Arc::new(SwingWork))
            .map(|_| ())
            .map_err(|error| PayloadHandleError::Failed(format!("{error:?}")))
    }
}

/// `TerraBladeItem.leftClick`: a left click on air with the blade in hand asks the server to swing.
fn left_click(host: &mut dyn ClientHost) {
    let Some(player) = host.local_player() else {
        return;
    };
    if held_blade(&*host, player).is_none() {
        return;
    }
    let _ = host.send_payload_to_server(
        &PayloadId(SWING_PAYLOAD.to_owned()),
        PayloadBytes(Vec::new()),
    );
}

pub struct SwordModule;

impl BotaniaModule for SwordModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        r.payload_handlers()
            .registrar("1")
            .play_to_server(PayloadId(SWING_PAYLOAD.to_owned()), Arc::new(SwingHandler));
    }

    fn left_click_empty(&self, host: &mut dyn ClientHost, _: &mut LeftClickEmptyEvent) {
        left_click(host);
    }

    fn attack_entity(&self, host: &mut dyn ServerHost, _: &mut AttackEntityEvent<'_>) -> Flow {
        if let Some(player) = host.players().acting_player() {
            try_spawn_burst(host, player);
        }
        Flow::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime;

    fn close(a: [f64; 3], b: [f64; 3]) {
        for i in 0..3 {
            assert!((a[i] - b[i]).abs() < 1e-6, "{a:?} != {b:?}");
        }
    }

    #[test]
    fn ids_match_the_jar() {
        assert_eq!(ID, "botania:terra_sword");
        assert_eq!(SWING_PAYLOAD, "botania:terra_blade_swing");
        assert_eq!(SOUND, "botania:terrablade");
    }

    #[test]
    fn props_are_getburst_s() {
        let p = blade_props();
        assert_eq!(p.color, 2_162_464);
        assert_eq!((p.mana, p.pre_loss), (100, 40));
        assert_eq!((p.loss, p.gravity, p.motion), (4.0, 0.0, 1.0));
    }

    #[test]
    fn swing_needs_all_three_conditions() {
        assert!(may_swing(false, true, 1.0));
        assert!(!may_swing(true, true, 1.0));
        assert!(!may_swing(false, false, 1.0));
        assert!(!may_swing(false, true, 0.99));
        assert!(!may_swing(false, true, 0.0));
        assert!(!may_swing(false, true, 1.0001));
    }

    #[test]
    fn spawn_origin_drops_a_tenth_below_the_eye() {
        let o = burst_origin([1.5, 65.62, -3.0]);
        assert_eq!(o[0], 1.5);
        assert_eq!(o[2], -3.0);
        assert!((o[1] - 65.52).abs() < 1e-6);
    }

    #[test]
    fn velocity_is_the_look_times_one_point_four() {
        close(swing_velocity(0.0, 0.0), [0.0, 0.0, 1.4]);
        close(swing_velocity(90.0, 0.0), [-1.4, 0.0, 0.0]);
        close(swing_velocity(180.0, 0.0), [0.0, 0.0, -1.4]);
        close(swing_velocity(-90.0, 0.0), [1.4, 0.0, 0.0]);
        close(swing_velocity(0.0, 90.0), [0.0, -1.4, 0.0]);
        close(swing_velocity(0.0, -90.0), [0.0, 1.4, 0.0]);
    }

    #[test]
    fn velocity_has_constant_speed_in_every_direction() {
        for yaw in [-170.0_f32, -45.0, 0.0, 33.0, 120.0] {
            for pitch in [-80.0_f32, -20.0, 0.0, 45.0, 89.0] {
                let v = swing_velocity(yaw, pitch);
                let speed = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                assert!((speed - 1.4).abs() < 1e-5, "{yaw} {pitch} {speed}");
            }
        }
    }

    #[test]
    fn velocity_matches_the_burst_axes_scaled_by_seven() {
        let axis = runtime::burst_velocity([0, 0, 1]);
        close(swing_velocity(0.0, 0.0), axis.map(|v| v * 7.0));
    }

    #[test]
    fn hit_box_spans_the_step_and_inflates_by_one() {
        let (min, max) = hit_box([10.0, 5.0, 0.0], [8.0, 5.5, -1.0]);
        assert_eq!(min, [7.0, 4.0, -2.0]);
        assert_eq!(max, [11.0, 6.5, 1.0]);
    }

    #[test]
    fn hit_box_is_a_two_block_cube_at_rest() {
        let (min, max) = hit_box([1.0, 2.0, 3.0], [1.0, 2.0, 3.0]);
        assert_eq!(min, [0.0, 1.0, 2.0]);
        assert_eq!(max, [2.0, 3.0, 4.0]);
    }

    #[test]
    fn hit_box_ignores_the_order_of_its_corners() {
        assert_eq!(
            hit_box([0.0; 3], [3.0, -2.0, 1.0]),
            hit_box([3.0, -2.0, 1.0], [0.0; 3])
        );
    }

    #[test]
    fn only_player_versus_player_asks_can_harm() {
        assert!(may_hit(true, false, false));
        assert!(may_hit(false, true, false));
        assert!(may_hit(false, false, false));
        assert!(may_hit(true, true, true));
        assert!(!may_hit(true, true, false));
    }

    #[test]
    fn a_hit_costs_thirty_three_mana() {
        assert_eq!(mana_after_hit(100), Some(67));
        assert_eq!(mana_after_hit(67), Some(34));
        assert_eq!(mana_after_hit(34), Some(1));
        assert_eq!(mana_after_hit(33), Some(0));
        assert_eq!(mana_after_hit(32), None);
        assert_eq!(mana_after_hit(0), None);
        assert_eq!(mana_after_hit(-5), None);
    }

    #[test]
    fn a_fresh_burst_pays_for_three_hits() {
        let mut mana = BURST_MANA;
        let mut hits = 0;
        while let Some(left) = mana_after_hit(mana) {
            mana = left;
            hits += 1;
        }
        assert_eq!((hits, mana), (3, 1));
    }

    #[test]
    fn the_hit_is_four_plus_the_tier_bonus() {
        assert_eq!(HIT_DAMAGE, 8.0);
    }

    #[test]
    fn damage_types_follow_the_thrower() {
        let mut host = mod_api::testing::FakeHost::new();
        host.level.entity(7, "minecraft:pig");
        let e = <dyn mod_api::Host>::entity(&host, 7).unwrap();
        assert_eq!(Source::Player(e).damage_type(), "minecraft:player_attack");
        assert_eq!(Source::Mob(e).damage_type(), "minecraft:mob_attack");
        assert_eq!(Source::Generic.damage_type(), "minecraft:generic");
        assert_eq!(Source::Player(e).entity(), Some(e));
        assert_eq!(Source::Mob(e).entity(), Some(e));
        assert_eq!(Source::Generic.entity(), None);
    }
}
