//! Spectranthemum (`SpectranthemumBlockEntity`; s9.md §3.15; lane s9-movers): teleports items to its wand-bound block.
use std::sync::OnceLock;

use mod_api::{
    Compound, EntityRef, Host, ItemStack, LevelRef, ParticleKey, ParticleOptions, Registrar,
    RegistrationContext, ServerHost, Tag,
};

use super::FunctionalBlock;
use super::hopperhock::shared;
use super::tangleberrie::Group;
use crate::client::hud::WandHudBlock;
use crate::content::flowers::variant;
use crate::content::flowers::{FunctionalFlower, flower_readout};
use crate::content::particles::math_random;
use crate::content::wand::BindableBlock;
use crate::mana_item;
use crate::module::BotaniaModule;
use crate::state::{self, compound, key};

const MAX_MANA: i32 = 5000;
const COLOUR: u32 = 10_009_855;
/// `BASE_COST`.
const BASE_COST: i32 = 2;
/// `DelayHelper.FUNCTIONAL_INHERENT_DELAY`.
const INHERENT_DELAY: i32 = 60;
/// `ITEM_SMOKE` effect packets carry ten particles.
const SMOKE_COUNT: usize = 10;
const KEY_BIND: [&str; 3] = ["bindX", "bindY", "bindZ"];

static BLOCKS: [FunctionalBlock; 2] = [
    FunctionalBlock::new(
        "botania:spectranthemum",
        "Spectranthemum",
        COLOUR,
        MAX_MANA,
        true,
        teleport,
    ),
    FunctionalBlock::new(
        "botania:floating_spectranthemum",
        "Floating Spectranthemum",
        COLOUR,
        MAX_MANA,
        true,
        teleport,
    ),
];

static GROUP: Group = Group::new(&BLOCKS);
static SMOKE: OnceLock<ParticleKey> = OnceLock::new();

/// `bindPos`: the saved `bindX/Y/Z`, unbound when one is missing or `Bound.UNBOUND_POS`'s `Integer.MIN_VALUE` height.
fn bind_of(nbt: &Compound) -> Option<[i32; 3]> {
    let mut out = [0; 3];
    for (slot, name) in out.iter_mut().zip(KEY_BIND) {
        let Some(Tag::Int(value)) = nbt.get(&key(name)) else {
            return None;
        };
        *slot = *value;
    }
    (out[1] != i32::MIN).then_some(out)
}

fn bound(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<[i32; 3]> {
    let nbt = host.block_entity(level, pos)?.data(host)?;
    bind_of(&nbt)
}

/// `2 · count · √(distToCenterSqr)`: the mana a stack costs to move from `from` to the block `bind`.
fn cost(count: u32, bind: [i32; 3], from: [f64; 3]) -> f64 {
    let squared: f64 = (0..3)
        .map(|i| f64::from(bind[i]) + 0.5 - from[i])
        .map(|d| d * d)
        .sum();
    f64::from(BASE_COST) * f64::from(count) * squared.sqrt()
}

/// `getMana() >= cost` (`Spect:54–55`).
fn affordable(mana: i32, cost: f64) -> bool {
    f64::from(mana) >= cost
}

/// The spot an item lands on: the bound block's centre, one block up.
fn landing(bind: [i32; 3]) -> [f64; 3] {
    [
        f64::from(bind[0]) + 0.5,
        f64::from(bind[1]) + 1.5,
        f64::from(bind[2]) + 0.5,
    ]
}

/// The item query box: pos − 2 … pos + 3 per axis, exactly as `new AABB(BlockPos, BlockPos)`.
fn item_box(pos: [i32; 3]) -> ([f64; 3], [f64; 3]) {
    (pos.map(|c| f64::from(c - 2)), pos.map(|c| f64::from(c + 3)))
}

/// `findManaItem(stack) != null`: a mana item blocks the warp.
fn is_mana_item(host: &dyn Host, stack: &ItemStack) -> bool {
    stack
        .item()
        .id(host)
        .is_some_and(|id| mana_item::mana_item(id).is_some())
}

/// `tickFlower` (`Spect:44–89`): every item the flower may touch jumps to the bind while mana lasts.
fn teleport(
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    if flower.redstone_signal != 0 {
        return false;
    }
    let Some(bind) = bound(&*host, level, pos) else {
        return false;
    };
    if !level.is_loaded(&*host, bind) {
        return false;
    }
    let (min, max) = item_box(pos);
    let threshold = INHERENT_DELAY + shared::modulated_delay(&*host, level, pos);
    let mut synced = false;
    for item in shared::item_entities_in(host, level, min, max) {
        if !shared::can_interact(&*host, item, threshold) {
            continue;
        }
        let Some(stack) = shared::item_stack(&*host, item) else {
            continue;
        };
        if is_mana_item(&*host, &stack) {
            continue;
        }
        let entity = item.entity();
        let Some(from) = entity.position(&*host) else {
            continue;
        };
        let price = cost(stack.count(), bind, from);
        if !affordable(flower.mana, price) {
            continue;
        }
        smoke(host, level, entity);
        if !entity.teleport_to(host, landing(bind), None) {
            continue;
        }
        let _ = entity.set_delta_movement(host, [0.0; 3]);
        let _ = entity.sync_velocity(host);
        smoke(host, level, entity);
        flower.add_mana(-(price as i32));
        synced = true;
    }
    synced
}

/// `Box–Muller` stand-in for `RandomSource.nextGaussian`, drawn from the `Math.random()` stream like the client's particles.
fn gaussian() -> f64 {
    let (u, v) = (1.0 - math_random(), math_random());
    (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
}

/// `EffectType.ITEM_SMOKE`: ten large smoke puffs converging on the entity (`spawnExplosionParticles`).
fn smoke(host: &mut dyn ServerHost, level: LevelRef, entity: EntityRef) {
    let Some(kind) = SMOKE.get().copied() else {
        return;
    };
    let (Some([x, y, z]), Some([width, height])) =
        (entity.position(&*host), entity.dimensions(&*host))
    else {
        return;
    };
    let options = ParticleOptions::simple(kind);
    for _ in 0..SMOKE_COUNT {
        let motion = [0, 1, 2].map(|_| gaussian() * 0.01);
        let at = [
            x + math_random() * width * 2.0 - width - motion[0] * 10.0,
            y + math_random() * height - motion[1] * 10.0,
            z + math_random() * width * 2.0 - width - motion[2] * 10.0,
        ];
        let _ = level.send_particles(host, &options, None, at, motion, 1.0, 0);
    }
}

/// `bindTo` (`Spect:164–173`): a pool binds as for every functional flower, any other block becomes the bind.
struct SpectranthemumWand;

impl SpectranthemumWand {
    fn bind_block(
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        target: [i32; 3],
    ) -> bool {
        if bound(&*host, level, pos) == Some(target) || target == pos {
            return false;
        }
        let data = compound(
            KEY_BIND
                .into_iter()
                .zip(target)
                .map(|(name, c)| (name, Tag::Int(c)))
                .collect(),
        );
        if !state::merge_data(host, level, pos, data) {
            return false;
        }
        if let Some(entity) = host.block_entity(level, pos) {
            let _ = entity.sync(host);
        }
        true
    }
}

impl BindableBlock for SpectranthemumWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        BindableBlock::is_at(&GROUP, host, level, pos)
    }

    fn can_select(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3], player: u128) -> bool {
        BindableBlock::can_select(&GROUP, host, level, pos, player)
    }

    fn bind_to(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        target: [i32; 3],
    ) -> bool {
        BindableBlock::bind_to(&GROUP, host, level, pos, target)
            || Self::bind_block(host, level, pos, target)
    }
}

pub struct SpectranthemumModule;

impl BotaniaModule for SpectranthemumModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&SpectranthemumWand)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&GROUP)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let block = BLOCKS.iter().find(|block| block.holds(host, level, pos))?;
        let nbt = host.block_entity(level, pos)?.data(host)?;
        let mut flower = FunctionalFlower::read(&nbt, MAX_MANA);
        flower.redstone_signal = level.best_neighbor_signal(host, pos).unwrap_or(0);
        Some(readout_line(
            block.name,
            &flower,
            pos,
            bind_of(&nbt),
            level.game_time(host).unwrap_or(0),
        ))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        GROUP.register(r, variant::ids("spectranthemum", false));
        let _ = SMOKE.set(r.particle_key("minecraft:large_smoke"));
    }
}

fn readout_line(
    name: &str,
    flower: &FunctionalFlower,
    pos: [i32; 3],
    bind: Option<[i32; 3]>,
    time: i64,
) -> String {
    let bind = bind.map_or_else(|| "none".to_owned(), |at| format!("{at:?}"));
    flower_readout(
        name,
        pos,
        flower.mana,
        MAX_MANA,
        flower.binding,
        &format!("redstone {}, bind {bind}", flower.redstone_signal),
        time,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nbt(bind: Option<[i32; 3]>) -> Compound {
        let mut nbt = Compound::new();
        if let Some(at) = bind {
            for (name, c) in KEY_BIND.into_iter().zip(at) {
                nbt.insert(key(name), Tag::Int(c));
            }
        }
        nbt
    }

    #[test]
    fn a_bind_round_trips_through_its_three_keys() {
        assert_eq!(bind_of(&nbt(Some([4, 70, -9]))), Some([4, 70, -9]));
        assert_eq!(bind_of(&nbt(None)), None);
    }

    #[test]
    fn a_partial_bind_is_none() {
        let mut partial = nbt(Some([1, 2, 3]));
        partial.remove(&key("bindZ"));
        assert_eq!(bind_of(&partial), None);
    }

    #[test]
    fn the_unbound_sentinel_is_none() {
        assert_eq!(bind_of(&nbt(Some([0, i32::MIN, 0]))), None);
    }

    #[test]
    fn cost_is_twice_the_count_times_the_distance_to_the_block_centre() {
        // From the centre of the block above the bind: distance 1.
        assert_eq!(cost(1, [0, 64, 0], [0.5, 65.5, 0.5]), 2.0);
        assert_eq!(cost(64, [0, 64, 0], [0.5, 65.5, 0.5]), 128.0);
        assert_eq!(cost(3, [0, 64, 0], [3.5, 64.5, 4.5]), 30.0);
    }

    #[test]
    fn a_stack_on_the_bind_is_free() {
        assert_eq!(cost(16, [5, 70, 5], [5.5, 70.5, 5.5]), 0.0);
    }

    #[test]
    fn cost_grows_with_the_square_root_of_the_squared_distance() {
        let near = cost(1, [0, 0, 0], [10.5, 0.5, 0.5]);
        let far = cost(1, [0, 0, 0], [2000.5, 0.5, 0.5]);
        assert_eq!(near, 20.0);
        assert_eq!(far, 4000.0);
    }

    #[test]
    fn a_flower_pays_exactly_what_it_holds() {
        assert!(affordable(100, 100.0));
        assert!(!affordable(99, 100.0));
        assert!(affordable(0, 0.0));
        assert!(affordable(5000, 4999.9));
    }

    #[test]
    fn items_land_half_a_block_into_the_cell_above() {
        assert_eq!(landing([10, 64, -3]), [10.5, 65.5, -2.5]);
        assert_eq!(landing([-1, 0, -1]), [-0.5, 1.5, -0.5]);
    }

    #[test]
    fn the_item_box_runs_two_back_and_three_forward() {
        let (min, max) = item_box([10, 64, -3]);
        assert_eq!(min, [8.0, 62.0, -5.0]);
        assert_eq!(max, [13.0, 67.0, 0.0]);
    }

    #[test]
    fn the_cost_in_mana_truncates_toward_zero() {
        assert_eq!(-(30.9_f64 as i32), -30);
        assert_eq!(-(0.4_f64 as i32), 0);
    }

    #[test]
    fn mana_items_are_recognised_by_id() {
        for id in [
            "botania:mana_tablet",
            "botania:mana_mirror",
            "botania:mana_ring",
            "botania:mana_ring_greater",
        ] {
            assert!(mana_item::mana_item(id).is_some(), "{id}");
        }
        assert!(mana_item::mana_item("minecraft:stick").is_none());
        assert!(mana_item::mana_item("botania:mana_pearl").is_none());
    }

    #[test]
    fn the_blocks_are_the_variant_ids() {
        let held: Vec<&str> = BLOCKS.iter().map(|block| block.id).collect();
        assert_eq!(held, variant::ids("spectranthemum", false));
        assert!(BLOCKS.iter().all(|block| block.accepts_redstone));
        assert!(BLOCKS.iter().all(|block| block.max_mana == 5000));
        assert!(BLOCKS.iter().all(|block| block.colour == 10_009_855));
    }

    #[test]
    fn the_readout_names_the_bind() {
        let mut flower = FunctionalFlower {
            mana: 1200,
            max_mana: MAX_MANA,
            binding: Some([3, 64, 0]),
            ticks_existed: 9,
            redstone_signal: 0,
        };
        assert_eq!(
            readout_line("Spectranthemum", &flower, [0, 64, 0], Some([8, 70, -2]), 40),
            "Spectranthemum at [0, 64, 0]: 1200/5000 mana, binding [3, 64, 0], redstone 0, bind [8, 70, -2], t=40"
        );
        flower.binding = None;
        flower.redstone_signal = 7;
        assert_eq!(
            readout_line("Floating Spectranthemum", &flower, [0, 64, 0], None, 1),
            "Floating Spectranthemum at [0, 64, 0]: 1200/5000 mana, binding none, redstone 7, bind none, t=1"
        );
    }
}
