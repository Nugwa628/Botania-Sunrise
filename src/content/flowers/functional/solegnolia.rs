//! Solegnolia (`SolegnoliaBlockEntity`): marks where the Ring of Magnetization does not work (s9.md §3.14; lane s9-placer).
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use mod_api::{
    self, BlockEntityClientTickEvent, BlockEntityPart, BlockEntityRef, BlockEntityTickEvent,
    BlockEntityUpdateTagEvent, BlockPart, ClientHost, Compound, DrawContext, EntityRef, Host,
    HostSide, LevelRandomHost, LevelRef, OnChunkUnloadedEvent, PreRemoveSideEffectsEvent,
    Registrar, RegistrationContext, ServerHost,
};

use super::hopperhock::shared;
use super::rannuncarpus::{VariantBlocks, entity_types, packet};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::variant::{self, Variant};
use crate::content::flowers::{self, BindTarget, FunctionalFlower, flower_readout};
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;
use crate::state::{KEY_MANA, key};

pub const FLOWER: &str = "solegnolia";
const NAME: &str = "Solegnolia";

/// `getMaxMana` and `getColor`.
pub const MAX_MANA: i32 = 1;
const COLOUR: u32 = 0xC9_9C4D;
/// `RANGE` and `RANGE_MINI`.
const RANGE: f64 = 5.0;
const RANGE_MINI: f64 = 1.0;

static BLOCKS: VariantBlocks = VariantBlocks::new(FLOWER);

/// `existingFlowers`, one per side: every Solegnolia that has ticked and is still loaded.
type Flowers = HashMap<BlockEntityRef, (LevelRef, [i32; 3])>;

static SERVER: LazyLock<Mutex<Flowers>> = LazyLock::new(Mutex::default);
static CLIENT: LazyLock<Mutex<Flowers>> = LazyLock::new(Mutex::default);

fn lock(flowers: &'static LazyLock<Mutex<Flowers>>) -> MutexGuard<'static, Flowers> {
    flowers.lock().unwrap_or_else(PoisonError::into_inner)
}

#[must_use]
pub const fn range(variant: Variant) -> f64 {
    if variant.is_petite() {
        RANGE_MINI
    } else {
        RANGE
    }
}

/// `BlockPos.distToCenterSqr(point) <= range²`.
#[must_use]
pub fn in_range(flower: [i32; 3], at: [f64; 3], range: f64) -> bool {
    let squared: f64 = (0..3)
        .map(|axis| f64::from(flower[axis]) + 0.5 - at[axis])
        .map(|d| d * d)
        .sum();
    squared <= range * range
}

/// `hasSolegnoliaAround`: an unpowered flower of `level` reaches `at`; `probe` reads the live variant and signal.
pub fn any_working<L: PartialEq>(
    flowers: impl IntoIterator<Item = (L, [i32; 3])>,
    level: L,
    at: [f64; 3],
    mut probe: impl FnMut([i32; 3]) -> Option<(Variant, i32)>,
) -> bool {
    flowers
        .into_iter()
        .filter(|(found, pos)| *found == level && in_range(*pos, at, RANGE))
        .any(|(_, pos)| {
            probe(pos).is_some_and(|(variant, signal)| {
                signal == 0 && in_range(variant::effective_pos(pos, variant), at, range(variant))
            })
        })
}

fn working_at(
    flowers: &'static LazyLock<Mutex<Flowers>>,
    host: &dyn Host,
    level: LevelRef,
    at: [f64; 3],
) -> bool {
    let known: Vec<_> = lock(flowers).values().copied().collect();
    any_working(known, level, at, |pos| {
        let (_, variant) = BLOCKS.at(host, level, pos)?;
        Some((variant, level.best_neighbor_signal(host, pos)?))
    })
}

fn around(flowers: &'static LazyLock<Mutex<Flowers>>, host: &dyn Host, entity: EntityRef) -> bool {
    let (Some(level), Some(at)) = (entity.level(host), entity.position(host)) else {
        return false;
    };
    working_at(flowers, host, level, at)
}

/// Whether a Solegnolia stops magnets at `entity`, on the server (the Ring of Magnetization's question, Slice 13).
#[must_use]
pub fn has_solegnolia_around(host: &dyn ServerHost, entity: EntityRef) -> bool {
    around(&SERVER, host, entity)
}

/// [`has_solegnolia_around`] from the client's loaded flowers.
#[must_use]
pub fn has_solegnolia_around_client(host: &dyn ClientHost, entity: EntityRef) -> bool {
    around(&CLIENT, host, entity)
}

/// `/botania info`'s line; `suppressing` is the magnet query's answer at the flower itself.
#[must_use]
pub fn readout(
    flower: &FunctionalFlower,
    variant: Variant,
    pos: [i32; 3],
    redstone: i32,
    suppressing: bool,
    time: i64,
) -> String {
    flower_readout(
        NAME,
        pos,
        flower.mana,
        MAX_MANA,
        flower.binding,
        &format!(
            "range {}, redstone {redstone}, suppressing {suppressing}",
            range(variant)
        ),
        time,
    )
}

pub struct SolegnoliaModule;

impl BotaniaModule for SolegnoliaModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&SolegnoliaWand)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&SolegnoliaWand)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let (_, variant) = BLOCKS.at(host, level, pos)?;
        let nbt = host.block_entity(level, pos)?.data(host)?;
        let centre = pos.map(|c| f64::from(c) + 0.5);
        Some(readout(
            &FunctionalFlower::read(&nbt, MAX_MANA),
            variant,
            pos,
            level.best_neighbor_signal(host, pos).unwrap_or(0),
            working_at(&SERVER, host, level, centre),
            level.game_time(host).unwrap_or(0),
        ))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCKS.register(r);
        shared::register_shared(r);
        for (path, blocks) in entity_types(FLOWER) {
            let ty = r.block_entity_type(path).blocks(blocks).build();
            let _ = r.block_entity_part(&ty, SolegnoliaPart);
        }
    }
}

struct SolegnoliaWand;

impl BindableBlock for SolegnoliaWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCKS.at(host, level, pos).is_some()
    }

    fn can_select(&self, _: &dyn Host, _: LevelRef, _: [i32; 3], _: u128) -> bool {
        true
    }

    fn bind_to(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        target: [i32; 3],
    ) -> bool {
        flowers::bind_to(host, level, pos, BindTarget::Pool, target)
    }
}

impl WandHudBlock for SolegnoliaWand {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCKS.at(host, level, pos).is_some()
    }

    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        let Some((id, _)) = BLOCKS.at(host, level, pos) else {
            return;
        };
        if data.get(&key(KEY_MANA)).is_none() {
            return;
        }
        let flower = FunctionalFlower::read(data, MAX_MANA);
        let extra = shared::BoxExtra::default();
        shared::draw_hud(host, draw, level, pos, id, COLOUR, &flower, extra);
    }
}

struct SolegnoliaPart;

#[mod_api::sunrise_part]
impl BlockPart for SolegnoliaPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for SolegnoliaPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, handle, mut flower)) = event.subject.with_view(|view| {
            let flower = FunctionalFlower::read(view.nbt(), MAX_MANA);
            (view.level(), view.position(), view.handle(), flower)
        }) else {
            return;
        };
        let sync = flower.tick_base(event.subject.host(), level, pos, true);
        lock(&SERVER).insert(handle, (level, pos));
        let Some(changed) = event.subject.with_view(|mut view| {
            let mut changed = false;
            for (name, tag) in super::saved(&flower) {
                changed |= view.set_nbt(key(name), tag);
            }
            changed
        }) else {
            return;
        };
        if changed {
            let _ = handle.set_changed(event.subject.host());
        }
        if sync {
            let _ = handle.sync(event.subject.host());
        }
    }

    fn block_entity_client_tick(&self, event: &mut BlockEntityClientTickEvent<'_>) {
        let _ = event.subject.with_view(|view| {
            lock(&CLIENT).insert(view.handle(), (view.level(), view.position()));
        });
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let nbt = event.entity.nbt();
        let flower = FunctionalFlower::read(nbt, MAX_MANA);
        Some(packet(nbt, flower.update_fields()))
    }

    fn on_chunk_unloaded(&self, host: HostSide, event: &mut OnChunkUnloadedEvent<'_>) {
        let flowers = match host {
            HostSide::Server(_) => &SERVER,
            HostSide::Client(_) => &CLIENT,
        };
        lock(flowers).remove(&event.block_entity);
    }

    fn pre_remove_side_effects(
        &self,
        level: &mut dyn LevelRandomHost,
        event: &mut PreRemoveSideEffectsEvent<'_>,
    ) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let dimension = level.dimension();
        lock(&SERVER).retain(|_, (found, at)| {
            !(*at == pos && dimension.is_none_or(|d| found.dimension() == d))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOWER_AT: [i32; 3] = [0, 64, 0];

    fn east(distance: f64) -> [f64; 3] {
        [0.5 + distance, 64.5, 0.5]
    }

    fn query(at: [f64; 3], found: Option<(Variant, i32)>) -> bool {
        any_working([("overworld", FLOWER_AT)], "overworld", at, |_| found)
    }

    #[test]
    fn the_range_is_five_and_one_for_a_petite() {
        assert_eq!(range(Variant::Normal), 5.0);
        assert_eq!(range(Variant::Floating), 5.0);
        assert_eq!(range(Variant::Petite), 1.0);
        assert_eq!(range(Variant::FloatingPetite), 1.0);
    }

    #[test]
    fn the_range_is_a_sphere_around_the_block_centre() {
        assert!(in_range(FLOWER_AT, east(5.0), 5.0));
        assert!(!in_range(FLOWER_AT, east(5.001), 5.0));
        assert!(in_range(FLOWER_AT, [3.5, 68.5, 0.5], 5.0));
        assert!(!in_range(FLOWER_AT, [4.5, 68.5, 0.5], 5.0));
    }

    #[test]
    fn an_unpowered_flower_stops_magnets_within_its_range() {
        assert!(query(east(5.0), Some((Variant::Normal, 0))));
        assert!(!query(east(5.5), Some((Variant::Normal, 0))));
        assert!(query(east(1.0), Some((Variant::Petite, 0))));
        assert!(!query(east(1.5), Some((Variant::Petite, 0))));
    }

    #[test]
    fn a_powered_or_vanished_flower_stops_nothing() {
        assert!(!query(east(0.0), Some((Variant::Normal, 1))));
        assert!(!query(east(0.0), None));
    }

    #[test]
    fn a_flower_in_another_level_is_not_asked() {
        assert!(!any_working(
            [("nether", FLOWER_AT)],
            "overworld",
            east(0.0),
            |_| unreachable!()
        ));
    }

    #[test]
    fn one_working_flower_among_powered_ones_is_enough() {
        let flowers = [((), [0, 64, 0]), ((), [2, 64, 0])];
        let signal = |pos: [i32; 3]| Some((Variant::Normal, i32::from(pos[0] == 0)));
        assert!(any_working(flowers, (), east(0.0), signal));
    }

    #[test]
    fn the_two_block_entity_types_split_by_size() {
        let [(big, _), (small, small_blocks)] = entity_types(FLOWER);
        assert_eq!((big, small), ("solegnolia", "solegnolia_chibi"));
        assert_eq!(
            small_blocks,
            [
                "botania:solegnolia_chibi",
                "botania:floating_solegnolia_chibi"
            ]
        );
    }

    #[test]
    fn the_readout_reports_the_magnet_query() {
        let flower = FunctionalFlower {
            mana: 1,
            max_mana: MAX_MANA,
            ..FunctionalFlower::default()
        };
        assert_eq!(
            readout(&flower, Variant::Normal, [1, 64, 2], 0, true, 9),
            "Solegnolia at [1, 64, 2]: 1/1 mana, binding none, range 5, redstone 0, suppressing true, t=9"
        );
    }
}
