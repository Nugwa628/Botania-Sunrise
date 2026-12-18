//! The Gaia Guardian summoning ritual (docs/slices/s10.md §2.2; lane s10-ritual).
use std::ops::ControlFlow;
use std::sync::OnceLock;

use mod_api::text::TextStyle;
use mod_api::{
    BlockShapeKind, Host, HostSide, InteractionResult, ItemPart, LevelRef, LivingRef, PlayerRef,
    Registrar, RegistrationContext, ServerHost, SpawnReason, TagKey, Text, UseOnEvent,
};

use super::guardian::{self, GuardianState};
use crate::content::particles::{WISP, WispData};
use crate::module::BotaniaModule;

pub const TERRASTEEL_INGOT: &str = "botania:terrasteel_ingot";
pub const GAIA_INGOT: &str = "botania:gaia_ingot";
pub const BEACON: &str = "minecraft:beacon";
pub const GAIA_PYLON: &str = "botania:gaia_pylon";
pub const SUMMON_SOUND: &str = "botania:gaia_summon";

pub const ARENA_RANGE: i32 = 12;
pub const SPAWN_TICKS: i32 = 160;
pub const MOB_SPAWN_TICKS: i32 = 900;
pub const MAX_HEALTH: f64 = 320.0;
pub const HARD_ARMOR: f64 = 15.0;
/// `getArenaBB`: the box of the ritual's player count and guardian test, around the beacon centre.
pub const PLAYER_BOX: f64 = 15.0;
/// `PYLON_LOCATIONS`, in upstream's order.
pub const PYLON_OFFSETS: [[i32; 3]; 4] = [[4, 1, 4], [4, 1, -4], [-4, 1, 4], [-4, 1, -4]];

const MAX_HEALTH_ATTRIBUTE: &str = "minecraft:max_health";
const ARMOR_ATTRIBUTE: &str = "minecraft:armor";
const BLACKLIST_TAG: &str = "botania:gaia_break_blacklist";
const PEACEFUL_KEY: &str = "botaniamisc.peacefulNoob";
const CATALYSTS_KEY: &str = "botaniamisc.needsCatalysts";
const ARENA_KEY: &str = "botaniamisc.badArena";

static BLACKLIST: OnceLock<TagKey> = OnceLock::new();

/// Why the beacon refuses the ingot; the two lists are the blocks to flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Peaceful,
    NeedsCatalysts(Vec<[i32; 3]>),
    BadArena(Vec<[i32; 3]>),
}

impl Refusal {
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::Peaceful => PEACEFUL_KEY,
            Self::NeedsCatalysts(_) => CATALYSTS_KEY,
            Self::BadArena(_) => ARENA_KEY,
        }
    }

    /// The blocks the wisps mark (`warnInvalidBlocks`).
    #[must_use]
    pub fn flagged(&self) -> &[[i32; 3]] {
        match self {
            Self::Peaceful => &[],
            Self::NeedsCatalysts(blocks) | Self::BadArena(blocks) => blocks,
        }
    }
}

/// What a cell of the arena is, for the floor and obstruction tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    /// Its collision shape is not empty.
    pub solid: bool,
    /// Its block is in `#botania:gaia_break_blacklist`.
    pub blacklisted: bool,
}

/// The Guardian's initial state and attributes (`GaiaGuardianEntity.spawn:245–282`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnPlan {
    pub position: [f64; 3],
    pub invul_time: i32,
    pub health: f32,
    pub source: [i32; 3],
    pub mob_spawn_ticks: i32,
    pub hard_mode: bool,
    pub player_count: i32,
    pub max_health: f64,
    pub armor: Option<f64>,
}

#[must_use]
pub fn is_ritual_item(id: &str) -> bool {
    id == TERRASTEEL_INGOT || id == GAIA_INGOT
}

/// The Gaia Spirit Ingot summons Guardian II (`ManaResourceItem.useOn:39`).
#[must_use]
pub fn is_hard_mode(id: &str) -> bool {
    id == GAIA_INGOT
}

#[must_use]
pub const fn pylon_cells(beacon: [i32; 3]) -> [[i32; 3]; 4] {
    let [x, y, z] = beacon;
    let [a, b, c, d] = PYLON_OFFSETS;
    [
        [x + a[0], y + a[1], z + a[2]],
        [x + b[0], y + b[1], z + b[2]],
        [x + c[0], y + c[1], z + c[2]],
        [x + d[0], y + d[1], z + d[2]],
    ]
}

/// `checkPylons`: the pylon cells that do not hold a Gaia pylon.
pub fn missing_pylons(
    beacon: [i32; 3],
    mut is_pylon: impl FnMut([i32; 3]) -> bool,
) -> Vec<[i32; 3]> {
    pylon_cells(beacon)
        .into_iter()
        .filter(|cell| !is_pylon(*cell))
        .collect()
}

/// `checkArena`: x and z over [-12, 12] skipping the pylon columns and the corners beyond 12, y over [-2, 5].
pub fn bad_arena_blocks(
    beacon: [i32; 3],
    mut cell_at: impl FnMut([i32; 3]) -> Cell,
) -> Vec<[i32; 3]> {
    let mut bad = Vec::new();
    for dx in -ARENA_RANGE..=ARENA_RANGE {
        for dz in -ARENA_RANGE..=ARENA_RANGE {
            if dx.abs() == 4 && dz.abs() == 4 {
                continue;
            }
            if f32::hypot(dx as f32, dz as f32) > ARENA_RANGE as f32 {
                continue;
            }
            let mut floor = false;
            for dy in -2..=5 {
                if dx == 0 && dy == 0 && dz == 0 {
                    continue;
                }
                let pos = [beacon[0] + dx, beacon[1] + dy, beacon[2] + dz];
                let cell = cell_at(pos);
                if dy < 0 && cell.solid {
                    floor = true;
                }
                if dy == 0 && !floor {
                    bad.push([pos[0], pos[1] - 1, pos[2]]);
                }
                if dy >= 0 && cell.solid && !cell.blacklisted {
                    bad.push(pos);
                }
            }
        }
    }
    bad
}

/// `spawn:261–263`: no bonus for one player, else 1 + 0.25 per player (not per extra player).
#[must_use]
pub fn health_multiplier(player_count: i32) -> f32 {
    if player_count > 1 {
        1.0 + player_count as f32 * 0.25
    } else {
        1.0
    }
}

/// `getArenaBB`: min and max corners as `[x0, y0, z0, x1, y1, z1]`.
#[must_use]
pub fn arena_box(beacon: [i32; 3]) -> [f64; 6] {
    let [x, y, z] = beacon.map(|c| f64::from(c) + 0.5);
    [
        x - PLAYER_BOX,
        y - PLAYER_BOX,
        z - PLAYER_BOX,
        x + PLAYER_BOX,
        y + PLAYER_BOX,
        z + PLAYER_BOX,
    ]
}

#[must_use]
pub fn in_arena_box(beacon: [i32; 3], at: [f64; 3]) -> bool {
    let [x0, y0, z0, x1, y1, z1] = arena_box(beacon);
    (x0..=x1).contains(&at[0]) && (y0..=y1).contains(&at[1]) && (z0..=z1).contains(&at[2])
}

/// The Guardian's spawn point: beacon + (0.5, 3, 0.5).
#[must_use]
pub fn spawn_position(beacon: [i32; 3]) -> [f64; 3] {
    [
        f64::from(beacon[0]) + 0.5,
        f64::from(beacon[1] + 3),
        f64::from(beacon[2]) + 0.5,
    ]
}

#[must_use]
pub fn plan(beacon: [i32; 3], hard_mode: bool, player_count: usize) -> SpawnPlan {
    let player_count = i32::try_from(player_count).unwrap_or(i32::MAX);
    SpawnPlan {
        position: spawn_position(beacon),
        invul_time: SPAWN_TICKS,
        health: 1.0,
        source: beacon,
        mob_spawn_ticks: MOB_SPAWN_TICKS,
        hard_mode,
        player_count,
        max_health: f64::from(MAX_HEALTH as f32 * health_multiplier(player_count)),
        armor: hard_mode.then_some(HARD_ARMOR),
    }
}

/// The ritual's checks in `spawn`'s order; `players` is how many real players the arena box holds.
pub fn check(
    peaceful: bool,
    beacon: [i32; 3],
    is_pylon: impl FnMut([i32; 3]) -> bool,
    cell_at: impl FnMut([i32; 3]) -> Cell,
) -> Result<(), Refusal> {
    if peaceful {
        return Err(Refusal::Peaceful);
    }
    let missing = missing_pylons(beacon, is_pylon);
    if !missing.is_empty() {
        return Err(Refusal::NeedsCatalysts(missing));
    }
    let bad = bad_arena_blocks(beacon, cell_at);
    if bad.is_empty() {
        Ok(())
    } else {
        Err(Refusal::BadArena(bad))
    }
}

fn cell(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Cell {
    let Some(state) = level.block_state(host, pos) else {
        return Cell::default();
    };
    let mut solid = false;
    let _ = level.visit_block_shape(host, state, pos, BlockShapeKind::Collision, &mut |_| {
        solid = true;
        ControlFlow::Break(())
    });
    let blacklisted = BLACKLIST
        .get()
        .is_some_and(|tag| state.is_in_tag(host.tags(), tag.typed()) == Some(true));
    Cell { solid, blacklisted }
}

fn block_id(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<&str> {
    level.block_state(host, pos)?.block().id(host)
}

/// `PlayerHelper.getRealPlayersIn`: the non-spectator players in the arena box.
fn players_around(host: &dyn Host, level: LevelRef, beacon: [i32; 3]) -> Vec<PlayerRef> {
    let mut found = Vec::new();
    let _ = level.visit_online_players(host, &mut |player| {
        let inside = player
            .body(host)
            .and_then(|b| b.entity().position(host))
            .is_some_and(|at| in_arena_box(beacon, at));
        if inside && player.is_spectator(host) != Some(true) {
            found.push(player);
        }
        ControlFlow::Continue(())
    });
    found
}

/// `countGaiaGuardiansAround`.
fn guardian_near(host: &dyn Host, level: LevelRef, beacon: [i32; 3]) -> bool {
    let [x0, y0, z0, x1, y1, z1] = arena_box(beacon);
    let mut near = false;
    let _ = level.visit_entities_in(host, [x0, y0, z0], [x1, y1, z1], &mut |entity| {
        near = guardian::is_guardian(host, entity);
        if near {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    near
}

/// Everything `spawn` tests before it spends the ingot: `None` means the click is not a ritual click.
fn evaluate(host: &dyn Host, level: LevelRef, beacon: [i32; 3]) -> Option<Result<(), Refusal>> {
    if block_id(host, level, beacon) != Some(BEACON) || guardian_near(host, level, beacon) {
        return None;
    }
    let peaceful = level.difficulty(host) == Some("peaceful");
    Some(check(
        peaceful,
        beacon,
        |at| block_id(host, level, at) == Some(GAIA_PYLON),
        |at| cell(host, level, at),
    ))
}

fn red(key: &str) -> Text {
    let mut style = TextStyle::default();
    style.color = Some("red".into());
    Text::translate(key, Vec::new()).with_style(style)
}

fn mark(host: &mut dyn ServerHost, level: LevelRef, blocks: &[[i32; 3]]) {
    let Some(wisp) = WISP.get() else {
        return;
    };
    let options = wisp.options(WispData {
        size: 0.5,
        r: 1.0,
        g: 0.2,
        b: 0.2,
        max_age_mul: 8.0,
    });
    for block in blocks {
        let at = block.map(|c| f64::from(c) + 0.5);
        let _ = level.send_particles(host, &options, None, at, [0.0; 3], 0.0, 0);
    }
}

/// `GaiaGuardianEntity.spawn:245–282`, after the checks passed.
fn summon(host: &mut dyn ServerHost, level: LevelRef, beacon: [i32; 3], hard: bool) -> bool {
    let count = players_around(&*host, level, beacon).len();
    let plan = plan(beacon, hard, count);
    let Some(entity) = level.spawn_mob(host, guardian::ID, plan.position, SpawnReason::Event)
    else {
        return false;
    };
    guardian::set_state(
        host,
        entity,
        GuardianState {
            invul_time: plan.invul_time,
            aggro: false,
            source: plan.source,
            mob_spawn_ticks: plan.mob_spawn_ticks,
            hard_mode: plan.hard_mode,
            player_count: plan.player_count,
            ..GuardianState::default()
        },
    );
    let living = LivingRef::new(entity);
    let _ = living.set_health(host, plan.health);
    let _ = living.set_attribute_base(host, MAX_HEALTH_ATTRIBUTE, plan.max_health);
    if let Some(armor) = plan.armor {
        let _ = living.set_attribute_base(host, ARMOR_ATTRIBUTE, armor);
    }
    entity.play_sound(host, SUMMON_SOUND, 1.0, 1.0);
    true
}

fn server_use_on(host: &mut dyn ServerHost, event: &UseOnEvent<'_>) -> Option<InteractionResult> {
    let player = host.player(event.player)?;
    let level = player.level(&*host)?;
    let id = event.stack.item().id(&*host)?.to_owned();
    match evaluate(&*host, level, event.pos)? {
        Err(refusal) => {
            mark(host, level, refusal.flagged());
            let _ = player.tell(host, red(refusal.message_key()));
            Some(InteractionResult::Fail)
        }
        Ok(()) => {
            if !summon(host, level, event.pos, is_hard_mode(&id)) {
                return Some(InteractionResult::Fail);
            }
            // Creative keeps its stack: vanilla restores the count after `useOn`.
            if player.is_creative(&*host) != Some(true)
                && let Some(body) = player.body(&*host)
            {
                let _ = LivingRef::new(body.entity()).set_hand_item(
                    host,
                    event.hand,
                    event.stack.clone().shrink(1),
                );
            }
            Some(InteractionResult::Consume)
        }
    }
}

fn client_use_on(
    host: &dyn Host,
    local: Option<PlayerRef>,
    event: &UseOnEvent<'_>,
) -> Option<InteractionResult> {
    let level = local?.level(host)?;
    Some(match evaluate(host, level, event.pos)? {
        Ok(()) => InteractionResult::Success,
        Err(_) => InteractionResult::Fail,
    })
}

/// `ManaResourceItem.useOn`: the sacrifice on a beacon.
struct RitualPart;

#[mod_api::sunrise_part]
impl ItemPart for RitualPart {
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Server(host) => server_use_on(host, event),
            HostSide::Client(host) => client_use_on(&*host, host.local_player(), event),
        }
    }
}

pub struct RitualModule;

impl BotaniaModule for RitualModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = BLACKLIST.set(r.tag_key(BLACKLIST_TAG));
        for id in [TERRASTEEL_INGOT, GAIA_INGOT] {
            let item = r.item_key(id);
            r.item_part(item, RitualPart);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEACON_AT: [i32; 3] = [100, 64, -40];

    fn flat(pos: [i32; 3]) -> Cell {
        Cell {
            solid: pos[1] < BEACON_AT[1],
            blacklisted: false,
        }
    }

    #[test]
    fn pylons_stand_at_four_corners_one_up() {
        let cells = pylon_cells(BEACON_AT);
        assert_eq!(cells[0], [104, 65, -36]);
        assert_eq!(cells[3], [96, 65, -44]);
        assert!(cells.iter().all(|c| (c[0] - 100).abs() == 4 && c[1] == 65));
    }

    #[test]
    fn missing_pylons_lists_only_empty_corners() {
        let pylons = pylon_cells(BEACON_AT);
        let missing = missing_pylons(BEACON_AT, |at| at != pylons[1]);
        assert_eq!(missing, vec![pylons[1]]);
        assert!(missing_pylons(BEACON_AT, |_| true).is_empty());
        assert_eq!(missing_pylons(BEACON_AT, |_| false).len(), 4);
    }

    #[test]
    fn a_flat_arena_passes() {
        assert!(bad_arena_blocks(BEACON_AT, flat).is_empty());
    }

    #[test]
    fn a_block_in_the_arena_is_reported() {
        let dirt = [105, 64, -40];
        let bad = bad_arena_blocks(BEACON_AT, |at| {
            if at == dirt {
                Cell {
                    solid: true,
                    blacklisted: false,
                }
            } else {
                flat(at)
            }
        });
        assert_eq!(bad, vec![dirt]);
    }

    #[test]
    fn blacklisted_blocks_are_allowed_above_the_floor() {
        let pylon = [104, 65, -36];
        let bad = bad_arena_blocks(BEACON_AT, |at| {
            if at == pylon {
                Cell {
                    solid: true,
                    blacklisted: true,
                }
            } else {
                flat(at)
            }
        });
        assert!(bad.is_empty());
    }

    #[test]
    fn the_pylon_columns_are_not_scanned() {
        let bad = bad_arena_blocks(BEACON_AT, |at| {
            if at[0] == 104 && at[2] == -36 {
                Cell {
                    solid: true,
                    blacklisted: false,
                }
            } else {
                flat(at)
            }
        });
        assert!(bad.is_empty());
    }

    #[test]
    fn the_beacon_cell_is_skipped() {
        let bad = bad_arena_blocks(BEACON_AT, |at| {
            if at == BEACON_AT {
                Cell {
                    solid: true,
                    blacklisted: false,
                }
            } else {
                flat(at)
            }
        });
        assert!(bad.is_empty());
    }

    #[test]
    fn a_gap_in_the_floor_reports_the_cell_below_the_standing_layer() {
        let hole = [103, 63, -40];
        let bad = bad_arena_blocks(BEACON_AT, |at| {
            let cell = flat(at);
            if at[0] == 103 && at[2] == -40 {
                Cell {
                    solid: false,
                    ..cell
                }
            } else {
                cell
            }
        });
        assert_eq!(bad, vec![[103, 63, -40]]);
        assert_eq!(hole[1], BEACON_AT[1] - 1);
    }

    #[test]
    fn a_floor_two_below_is_enough() {
        let bad = bad_arena_blocks(BEACON_AT, |at| Cell {
            solid: at[1] == BEACON_AT[1] - 2,
            blacklisted: false,
        });
        assert!(bad.is_empty());
    }

    #[test]
    fn a_floor_three_below_is_not() {
        let bad = bad_arena_blocks(BEACON_AT, |at| Cell {
            solid: at[1] <= BEACON_AT[1] - 3,
            blacklisted: false,
        });
        assert!(!bad.is_empty());
        assert!(bad.iter().all(|b| b[1] == BEACON_AT[1] - 1));
    }

    #[test]
    fn the_arena_is_round() {
        let far = [112, 64, -40];
        let corner = [109, 64, -31];
        let wall = |at: [i32; 3]| Cell {
            solid: at == far || at == corner || at[1] < BEACON_AT[1],
            blacklisted: false,
        };
        assert_eq!(bad_arena_blocks(BEACON_AT, wall), vec![far]);
    }

    #[test]
    fn blocks_above_the_arena_height_are_ignored() {
        let bad = bad_arena_blocks(BEACON_AT, |at| Cell {
            solid: at[1] < BEACON_AT[1] || at[1] == BEACON_AT[1] + 6,
            blacklisted: false,
        });
        assert!(bad.is_empty());
    }

    #[test]
    fn the_top_layer_is_five_above() {
        let top = [101, 69, -40];
        let bad = bad_arena_blocks(BEACON_AT, |at| Cell {
            solid: at[1] < BEACON_AT[1] || at == top,
            blacklisted: false,
        });
        assert_eq!(bad, vec![top]);
    }

    #[test]
    fn peaceful_is_refused_before_the_pylons() {
        assert_eq!(
            check(true, BEACON_AT, |_| false, flat),
            Err(Refusal::Peaceful)
        );
    }

    #[test]
    fn missing_pylons_are_refused_before_the_arena() {
        let result = check(
            false,
            BEACON_AT,
            |_| false,
            |_| Cell {
                solid: true,
                blacklisted: false,
            },
        );
        assert!(matches!(result, Err(Refusal::NeedsCatalysts(blocks)) if blocks.len() == 4));
    }

    #[test]
    fn a_ready_ritual_passes() {
        assert_eq!(check(false, BEACON_AT, |_| true, flat), Ok(()));
    }

    #[test]
    fn a_bad_arena_is_the_last_refusal() {
        let result = check(false, BEACON_AT, |_| true, |_| Cell::default());
        assert!(matches!(result, Err(Refusal::BadArena(_))));
    }

    #[test]
    fn refusals_name_the_jar_messages() {
        assert_eq!(Refusal::Peaceful.message_key(), "botaniamisc.peacefulNoob");
        assert_eq!(
            Refusal::NeedsCatalysts(vec![]).message_key(),
            "botaniamisc.needsCatalysts"
        );
        assert_eq!(
            Refusal::BadArena(vec![]).message_key(),
            "botaniamisc.badArena"
        );
        assert!(Refusal::Peaceful.flagged().is_empty());
        assert_eq!(Refusal::BadArena(vec![[1, 2, 3]]).flagged(), &[[1, 2, 3]]);
    }

    #[test]
    fn health_scales_with_the_player_count() {
        assert!((health_multiplier(0) - 1.0).abs() < f32::EPSILON);
        assert!((health_multiplier(1) - 1.0).abs() < f32::EPSILON);
        assert!((health_multiplier(2) - 1.5).abs() < f32::EPSILON);
        assert!((health_multiplier(4) - 2.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_solo_guardian_plan() {
        let p = plan(BEACON_AT, false, 1);
        assert_eq!(p.position, [100.5, 67.0, -39.5]);
        assert_eq!((p.invul_time, p.mob_spawn_ticks), (160, 900));
        assert_eq!(p.source, BEACON_AT);
        assert!((p.health - 1.0).abs() < f32::EPSILON);
        assert!((p.max_health - 320.0).abs() < 1e-9);
        assert_eq!((p.player_count, p.hard_mode, p.armor), (1, false, None));
    }

    #[test]
    fn hard_mode_adds_armor() {
        let p = plan(BEACON_AT, true, 3);
        assert!(p.hard_mode);
        assert_eq!(p.armor, Some(15.0));
        assert!((p.max_health - 560.0).abs() < 1e-9);
    }

    #[test]
    fn the_ingots_pick_the_mode() {
        assert!(is_ritual_item(TERRASTEEL_INGOT) && is_ritual_item(GAIA_INGOT));
        assert!(!is_ritual_item("botania:life_essence"));
        assert!(!is_hard_mode(TERRASTEEL_INGOT));
        assert!(is_hard_mode(GAIA_INGOT));
    }

    #[test]
    fn the_player_box_is_fifteen_around_the_beacon_centre() {
        assert!(in_arena_box(BEACON_AT, [100.5, 64.5, -39.5]));
        assert!(in_arena_box(BEACON_AT, [115.5, 64.5, -39.5]));
        assert!(!in_arena_box(BEACON_AT, [115.6, 64.5, -39.5]));
        assert!(!in_arena_box(BEACON_AT, [100.5, 80.0, -39.5]));
        assert_eq!(arena_box(BEACON_AT)[0], 85.5);
    }
}
