//! Key of the King's Law (docs/slices/s10.md §5.4; lane s10-king-key).
use std::f64::consts::PI;
use std::sync::OnceLock;

use mod_api::{
    Component, Compound, Hand, Host, HostSide, HostTransaction, InteractionResult, ItemKey,
    ItemPart, ItemPlace, ItemStackView, LevelTickPostEvent, LivingRef, OnUseTickEvent, PlayerRef,
    Registrar, RegistrationContext, ReleaseUsingEvent, ServerHost, Tag, UseAnimation,
    UseAnimationEvent, UseDurationEvent, UseItemEvent,
};

use crate::content::relics::babylon_weapon::{self, WeaponState};
use crate::mana_item;
use crate::module::BotaniaModule;
use crate::state::{key, read_bool, read_int};

pub const ID: &str = "botania:king_key";
/// `KeyOfTheKingsLawItem.WEAPON_TYPES`.
pub const WEAPON_TYPES: i32 = 12;
/// The most weapons one charge raises (`spawned < 20`).
pub const MAX_WEAPONS: i32 = 20;
/// Mana each weapon costs, paid exactly.
pub const MANA_COST: i32 = 150;
/// `getUseDuration`; the first use tick (remaining == this) spawns nothing.
pub const USE_DURATION: i32 = 72_000;

const KEY_CHARGING: &str = "charging";
const KEY_SPAWNED: &str = "weaponsSpawned";

static KEY_ITEM: OnceLock<ItemKey> = OnceLock::new();

/// The key's two saved fields in `minecraft:custom_data` (`ItemNBTHelper`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyState {
    pub charging: bool,
    pub spawned: i32,
}

impl KeyState {
    #[must_use]
    pub fn read(nbt: &Compound) -> Self {
        Self {
            charging: read_bool(nbt, KEY_CHARGING, false),
            spawned: read_int(nbt, KEY_SPAWNED),
        }
    }

    pub fn write(self, nbt: &mut Compound) {
        nbt.insert(key(KEY_CHARGING), Tag::Byte(i8::from(self.charging)));
        nbt.insert(key(KEY_SPAWNED), Tag::Int(self.spawned));
    }

    /// `use`: the key starts charging; the spawned count carries over from an earlier release.
    #[must_use]
    pub const fn begin(self) -> Self {
        Self {
            charging: true,
            ..self
        }
    }

    /// One more weapon in the ring.
    #[must_use]
    pub const fn spawned_one(self) -> Self {
        Self {
            spawned: self.spawned + 1,
            ..self
        }
    }

    /// `releaseUsing`: only a full ring of twenty lets go; an early release changes nothing (`Key:54–59`).
    #[must_use]
    pub const fn released(self) -> Self {
        if self.spawned == MAX_WEAPONS {
            Self {
                charging: false,
                spawned: 0,
            }
        } else {
            self
        }
    }

    #[must_use]
    pub const fn may_spawn(self) -> bool {
        self.spawned < MAX_WEAPONS
    }
}

struct CustomData;

impl Component for CustomData {
    type Value = Compound;

    fn id(&self) -> &str {
        "minecraft:custom_data"
    }

    fn decode(&self, value: &Tag) -> Option<Compound> {
        match value {
            Tag::Compound(nbt) => Some(nbt.clone()),
            _ => None,
        }
    }

    fn encode(&self, value: Compound) -> Tag {
        Tag::Compound(value)
    }
}

/// The key's state in a stack's custom data; no data reads as a fresh key.
#[must_use]
pub fn read_state(stack: &ItemStackView<'_>) -> KeyState {
    stack
        .get(&CustomData)
        .map_or_else(KeyState::default, |nbt| KeyState::read(&nbt))
}

/// `KeyOfTheKingsLawItem.isCharging`.
#[must_use]
pub fn read_charging(stack: &ItemStackView<'_>) -> bool {
    read_state(stack).charging
}

fn write_state(
    place: &ItemPlace,
    host: &mut dyn ServerHost,
    change: impl FnOnce(KeyState) -> KeyState,
) -> bool {
    host.transaction(|host, tx| {
        place.edit(host, tx, |editor| {
            let mut nbt = editor.get(&CustomData).unwrap_or_default();
            change(KeyState::read(&nbt)).write(&mut nbt);
            let _ = editor.set(&CustomData, nbt);
        })
    })
    .is_ok()
}

fn vec_add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(v: [f64; 3], by: f64) -> [f64; 3] {
    v.map(|c| c * by)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// `Vec3.normalize`: a vector shorter than 1e-5 becomes zero.
fn normalize(v: [f64; 3]) -> [f64; 3] {
    let length = dot(v, v).sqrt();
    if length < 1.0e-5 {
        [0.0; 3]
    } else {
        scale(v, 1.0 / length)
    }
}

/// `VecHelper.rotate`: `v` turned by `angle` radians about `axis` (Rodrigues' formula).
#[must_use]
pub fn rotate(v: [f64; 3], angle: f64, axis: [f64; 3]) -> [f64; 3] {
    if angle.abs() < 1.0e-5 {
        return v;
    }
    let axis = normalize(axis);
    let (sin, cos) = (
        f64::from((angle as f32).sin()),
        f64::from((angle as f32).cos()),
    );
    let parallel = scale(axis, dot(axis, v) * (1.0 - cos));
    vec_add(vec_add(scale(v, cos), scale(cross(axis, v), sin)), parallel)
}

/// `Mth.wrapDegrees`.
#[must_use]
pub fn wrap_degrees(degrees: f32) -> f32 {
    let mut wrapped = degrees % 360.0;
    if wrapped >= 180.0 {
        wrapped -= 360.0;
    }
    if wrapped < -180.0 {
        wrapped += 360.0;
    }
    wrapped
}

/// The weapon's yaw-opposed turn the renderer reads (`setRotation(wrapDegrees(-yaw + 180))`).
#[must_use]
pub fn weapon_rotation(yaw: f32) -> f32 {
    wrap_degrees(-yaw + 180.0)
}

/// Where weapon number `spawned` appears: a ring behind the player, five to a row, each row wider and higher.
#[must_use]
pub fn weapon_position(look: [f64; 3], yaw: f32, centre: [f64; 3], spawned: i32) -> [f64; 3] {
    let player_rotation = f64::from(yaw + 90.0).to_radians();
    let mut flat = [look[0], 0.0, look[2]];
    if flat[0] == 0.0 && flat[2] == 0.0 {
        flat = [player_rotation.cos(), 0.0, player_rotation.sin()];
    }
    let back = scale(normalize(flat), -2.0);
    let row = spawned / 5;
    let column = spawned % 5;
    let anchor = vec_add(
        vec_add(back, centre),
        [0.0, 1.6 + f64::from(row) * 0.1, 0.0],
    );
    let axis = normalize(cross(normalize(back), [-1.0, 0.0, -1.0]));
    let angle = f64::from(column) * PI / 4.0 - PI / 2.0;
    let mut spoke = rotate(scale(axis, f64::from(row) * 3.5 + 5.0), angle, back);
    if spoke[1] < 0.0 {
        spoke[1] = -spoke[1];
    }
    vec_add(anchor, spoke)
}

/// The held key to read and write, preferring the hand that is using it (`PlayerHelper.getFirstHeldItem` otherwise).
fn key_place(
    host: &dyn Host,
    player: PlayerRef,
    prefer: Option<Hand>,
) -> Option<(ItemPlace, KeyState)> {
    let item = *KEY_ITEM.get()?;
    let living = LivingRef::new(player.body(host)?.entity());
    let hands = prefer
        .into_iter()
        .chain([Hand::Main, Hand::Off])
        .collect::<Vec<_>>();
    hands.into_iter().find_map(|hand| {
        let state = living
            .with_hand_item(host, hand, |view| {
                (view.item() == item).then(|| read_state(&view))
            })
            .flatten()?;
        Some((
            ItemPlace::PlayerHand {
                player: player.uuid(),
                hand,
            },
            state,
        ))
    })
}

/// `KeyOfTheKingsLawItem.use`: the key starts charging.
fn begin_charge(host: &mut dyn ServerHost, event: &UseItemEvent<'_>) {
    let place = ItemPlace::PlayerHand {
        player: event.player,
        hand: event.hand,
    };
    write_state(&place, host, KeyState::begin);
}

/// `onUseTick`: pay for and raise the next weapon.
fn raise_weapon(host: &mut dyn ServerHost, event: &OnUseTickEvent<'_>) {
    if event.remaining == USE_DURATION {
        return;
    }
    let Some(entity) = event.entity.and_then(|id| host.entity(id.cast_unsigned())) else {
        return;
    };
    let Some(player) = entity.uuid(host).and_then(|uuid| host.player(uuid)) else {
        return;
    };
    let using = LivingRef::new(entity).used_item_hand(&*host);
    let Some((place, state)) = key_place(&*host, player, using) else {
        return;
    };
    if !state.may_spawn() {
        return;
    }
    let Some(level) = entity.level(&*host) else {
        return;
    };
    if !mana_item::request_mana_exact(host, Some(&place), player, MANA_COST, true) {
        return;
    }
    let (Some(look), Some([yaw, _]), Some(feet), Some([_, height])) = (
        entity.view_vector(&*host),
        entity.rotation(&*host),
        entity.position(&*host),
        entity.dimensions(&*host),
    ) else {
        return;
    };
    let centre = [feet[0], feet[1] + height / 2.0, feet[2]];
    let at = weapon_position(look, yaw, centre, state.spawned);
    let Some(variety) = level.with_random(host, |random| random.next_int_bound(WEAPON_TYPES))
    else {
        return;
    };
    let weapon = WeaponState {
        variety,
        delay: state.spawned,
        rotation: weapon_rotation(yaw),
        ..WeaponState::default()
    };
    let Some(spawned) = babylon_weapon::spawn(host, level, player, at, yaw, weapon) else {
        return;
    };
    let pitch = babylon_weapon::random_pitch(host, level, 1.0);
    spawned.play_sound(host, babylon_weapon::SPAWN_SOUND, 1.0, pitch);
    write_state(&place, host, KeyState::spawned_one);
}

/// `releaseUsing`: a full ring ends the charge.
fn release(host: &mut dyn ServerHost, event: &ReleaseUsingEvent<'_>) {
    let Some(entity) = event.entity.and_then(|id| host.entity(id.cast_unsigned())) else {
        return;
    };
    let Some(player) = entity.uuid(host).and_then(|uuid| host.player(uuid)) else {
        return;
    };
    let using = LivingRef::new(entity).used_item_hand(&*host);
    if let Some((place, _)) = key_place(&*host, player, using) {
        write_state(&place, host, KeyState::released);
    }
}

/// `KeyOfTheKingsLawItem`.
struct KingKeyPart;

#[mod_api::sunrise_part]
impl ItemPart for KingKeyPart {
    fn use_animation(&self, _: &dyn Host, event: &mut UseAnimationEvent<'_>) {
        *event.animation = UseAnimation::Bow;
    }

    fn use_duration(&self, _: &dyn Host, event: &mut UseDurationEvent<'_>) {
        event.duration = USE_DURATION;
    }

    /// Charging is set; the engine starts the use itself, as `ItemUtils.startUsingInstantly` does.
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        if let HostSide::Server(host) = host {
            begin_charge(host, event);
        }
        None
    }

    fn on_use_tick(&self, host: HostSide, event: &mut OnUseTickEvent<'_>) {
        if let HostSide::Server(host) = host {
            raise_weapon(host, event);
        }
    }

    fn release_using(&self, host: HostSide, event: &mut ReleaseUsingEvent<'_>) {
        if let HostSide::Server(host) = host {
            release(host, event);
        }
    }
}

pub struct KingKeyModule;

impl BotaniaModule for KingKeyModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let item = r.item_key(ID);
        let _ = KEY_ITEM.set(item);
        r.item_part(item, KingKeyPart);
        babylon_weapon::register(r);
    }

    fn level_tick_post(&self, host: &mut dyn ServerHost, _: &mut LevelTickPostEvent) {
        babylon_weapon::flush(host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::compound;

    fn near(got: [f64; 3], want: [f64; 3]) {
        for axis in 0..3 {
            assert!((got[axis] - want[axis]).abs() < 1e-6, "{got:?} != {want:?}");
        }
    }

    const SOUTH: [f64; 3] = [0.0, 0.0, 1.0];
    const CENTRE: [f64; 3] = [0.0, 0.9, 0.0];

    #[test]
    fn a_fresh_key_has_nothing_spawned_and_is_not_charging() {
        assert_eq!(
            KeyState::default(),
            KeyState {
                charging: false,
                spawned: 0
            }
        );
        assert_eq!(KeyState::read(&Compound::new()), KeyState::default());
    }

    #[test]
    fn the_state_round_trips_through_custom_data_keys() {
        let state = KeyState {
            charging: true,
            spawned: 13,
        };
        let mut nbt = compound(vec![("unrelated", Tag::Int(5))]);
        state.write(&mut nbt);
        assert_eq!(KeyState::read(&nbt), state);
        assert_eq!(nbt.get(&key("weaponsSpawned")), Some(&Tag::Int(13)));
        assert_eq!(nbt.get(&key("charging")), Some(&Tag::Byte(1)));
        assert_eq!(nbt.get(&key("unrelated")), Some(&Tag::Int(5)));
    }

    #[test]
    fn using_the_key_starts_charging_and_keeps_the_count() {
        let state = KeyState {
            charging: false,
            spawned: 7,
        };
        assert_eq!(
            state.begin(),
            KeyState {
                charging: true,
                spawned: 7
            }
        );
    }

    #[test]
    fn each_weapon_adds_one_until_twenty() {
        let mut state = KeyState::default().begin();
        for expected in 1..=MAX_WEAPONS {
            assert!(state.may_spawn());
            state = state.spawned_one();
            assert_eq!(state.spawned, expected);
        }
        assert!(!state.may_spawn());
    }

    #[test]
    fn a_full_ring_released_resets_the_key() {
        let full = KeyState {
            charging: true,
            spawned: 20,
        };
        assert_eq!(full.released(), KeyState::default());
    }

    #[test]
    fn an_early_release_changes_nothing() {
        for spawned in [0, 1, 7, 19] {
            let state = KeyState {
                charging: true,
                spawned,
            };
            assert_eq!(state.released(), state);
        }
    }

    #[test]
    fn the_first_weapon_hangs_left_of_the_player_five_blocks_out_and_behind() {
        near(weapon_position(SOUTH, 0.0, CENTRE, 0), [-5.0, 2.5, -2.0]);
    }

    #[test]
    fn the_five_weapons_of_a_row_fan_out_over_the_top() {
        near(weapon_position(SOUTH, 0.0, CENTRE, 2), [0.0, 7.5, -2.0]);
        near(weapon_position(SOUTH, 0.0, CENTRE, 4), [5.0, 2.5, -2.0]);
        let mid = weapon_position(SOUTH, 0.0, CENTRE, 1);
        let half = 5.0 * (std::f64::consts::FRAC_PI_4).sin();
        near(mid, [-half, 2.5 + half, -2.0]);
    }

    #[test]
    fn each_row_is_wider_and_a_tenth_higher() {
        near(weapon_position(SOUTH, 0.0, CENTRE, 5), [-8.5, 2.6, -2.0]);
        near(weapon_position(SOUTH, 0.0, CENTRE, 17), [0.0, 18.3, -2.0]);
        near(weapon_position(SOUTH, 0.0, CENTRE, 12), [0.0, 14.7, -2.0]);
    }

    #[test]
    fn the_ring_sits_behind_the_player_whatever_way_they_face() {
        let east = weapon_position([1.0, 0.0, 0.0], -90.0, CENTRE, 2);
        near(east, [-2.0, 7.5, 0.0]);
        let tilted = weapon_position([0.0, -0.7, 0.7], 0.0, CENTRE, 2);
        near(tilted, [0.0, 7.5, -2.0]);
    }

    #[test]
    fn a_player_looking_straight_down_uses_their_yaw_for_behind() {
        let down = weapon_position([0.0, -1.0, 0.0], 0.0, CENTRE, 2);
        near(down, [0.0, 7.5, -2.0]);
    }

    #[test]
    fn a_spoke_that_would_dip_below_the_anchor_is_mirrored_up() {
        for spawned in 0..MAX_WEAPONS {
            let at = weapon_position(SOUTH, 33.0, CENTRE, spawned);
            let anchor_y = CENTRE[1] + 1.6 + f64::from(spawned / 5) * 0.1;
            assert!(at[1] >= anchor_y - 1e-9, "{spawned}: {at:?}");
        }
    }

    #[test]
    fn rotate_leaves_a_zero_angle_alone_and_turns_a_quarter_about_an_axis() {
        assert_eq!(
            rotate([1.0, 2.0, 3.0], 0.0, [0.0, 1.0, 0.0]),
            [1.0, 2.0, 3.0]
        );
        near(
            rotate(
                [1.0, 0.0, 0.0],
                std::f64::consts::FRAC_PI_2,
                [0.0, 0.0, 1.0],
            ),
            [0.0, 1.0, 0.0],
        );
        near(
            rotate(
                [0.0, 5.0, 0.0],
                std::f64::consts::FRAC_PI_2,
                [0.0, 0.0, -3.0],
            ),
            [5.0, 0.0, 0.0],
        );
    }

    #[test]
    fn the_weapon_turns_to_face_away_from_the_player() {
        assert_eq!(weapon_rotation(0.0), -180.0);
        assert_eq!(weapon_rotation(180.0), 0.0);
        assert_eq!(weapon_rotation(-90.0), -90.0);
        assert!((weapon_rotation(90.0) - 90.0).abs() < 1e-4);
        assert_eq!(weapon_rotation(-181.0), 1.0);
    }

    #[test]
    fn wrap_degrees_lands_in_minus_180_to_180() {
        assert_eq!(wrap_degrees(190.0), -170.0);
        assert_eq!(wrap_degrees(-190.0), 170.0);
        assert_eq!(wrap_degrees(540.0), -180.0);
        assert_eq!(wrap_degrees(0.0), 0.0);
        assert_eq!(wrap_degrees(179.0), 179.0);
    }

    #[test]
    fn the_numbers_are_upstream_s() {
        assert_eq!(MANA_COST, 150);
        assert_eq!(MAX_WEAPONS, 20);
        assert_eq!(WEAPON_TYPES, 12);
        assert_eq!(USE_DURATION, 72_000);
        assert_eq!(ID, "botania:king_key");
    }
    #[test]
    fn all_twenty_weapons_get_their_own_spot_in_one_plane_behind_the_player() {
        let spots: Vec<_> = (0..MAX_WEAPONS)
            .map(|spawned| weapon_position(SOUTH, 0.0, CENTRE, spawned))
            .collect();
        for (index, spot) in spots.iter().enumerate() {
            assert!((spot[2] + 2.0).abs() < 1e-6, "{index}: {spot:?}");
            for other in &spots[index + 1..] {
                let apart: f64 = (0..3).map(|a| (spot[a] - other[a]).abs()).sum();
                assert!(apart > 0.5, "{spot:?} {other:?}");
            }
        }
    }

    #[test]
    fn whichever_way_the_player_faces_the_ring_lies_two_blocks_behind_them() {
        for yaw in [0.0_f32, 45.0, 90.0, 135.0, 180.0, -90.0, -33.0] {
            let radians = f64::from(yaw).to_radians();
            let look = [-radians.sin(), 0.0, radians.cos()];
            for spawned in 0..MAX_WEAPONS {
                let at = weapon_position(look, yaw, CENTRE, spawned);
                let behind = -(at[0] * look[0] + at[2] * look[2]);
                assert!((behind - 2.0).abs() < 1e-6, "{yaw} {spawned}: {at:?}");
            }
        }
    }

    #[test]
    fn the_charge_goes_from_fresh_to_ring_to_reset() {
        let mut state = KeyState::default().begin();
        for _ in 0..MAX_WEAPONS {
            assert_eq!(state.released(), state);
            state = state.spawned_one();
        }
        assert_eq!(
            state,
            KeyState {
                charging: true,
                spawned: 20
            }
        );
        assert_eq!(state.released(), KeyState::default());
    }

    #[test]
    fn an_early_release_then_another_use_continues_the_ring() {
        let state = KeyState {
            charging: true,
            spawned: 6,
        };
        let resumed = state.released().begin();
        assert_eq!(resumed, state);
        assert!(resumed.may_spawn());
    }
}
