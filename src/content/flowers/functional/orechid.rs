//! Orechid, Orechid Ignem and Marimorphosis (`OrechidBlockEntity` and its subclasses; s9.md §3.10).
use std::collections::HashMap;
use std::sync::LazyLock;

use mod_api::{
    BlockState, BlockUpdateFlags, ClientHost, Compound, DrawContext, GameEventContext, Host,
    LevelRef, Registrar, RegistrationContext, ServerHost, SoundSource,
};

use super::{Act, FunctionalBlock, FunctionalPart};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::{FunctionalFlower, flower_readout, variant};
use crate::content::pool;
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;
use crate::recipes::core;
use crate::recipes::orechid::{OreKind, OreRecipe};

const SOUND: &str = "botania:orechid";
const BLOCK_CHANGE: &str = "minecraft:block_change";

/// The constants one upstream class overrides.
struct Stats {
    kind: OreKind,
    colour: u32,
    max_mana: i32,
    cost: i32,
    delay: i32,
    range: i32,
    range_y: i32,
}

const ORECHID: Stats = Stats {
    kind: OreKind::Orechid,
    colour: 0x81_8181,
    max_mana: 17_500,
    cost: 17_500,
    delay: 100,
    range: 5,
    range_y: 3,
};
const IGNEM: Stats = Stats {
    kind: OreKind::OrechidIgnem,
    colour: 0xAE_3030,
    max_mana: 20_000,
    cost: 20_000,
    ..ORECHID
};
const MARIMORPHOSIS: Stats = Stats {
    kind: OreKind::Marimorphosis,
    colour: 0x76_9897,
    max_mana: 1_000,
    cost: 12,
    delay: 2,
    range: 8,
    range_y: 5,
};
const PETITE: Stats = Stats {
    range: 2,
    range_y: 1,
    ..MARIMORPHOSIS
};

/// One upstream block entity type: a ground block and its floating twin.
struct Pair {
    stats: &'static Stats,
    blocks: [FunctionalBlock; 2],
}

impl Pair {
    fn new(
        stats: &'static Stats,
        ids: &[&'static str],
        names: [&'static str; 2],
        act: Act,
    ) -> Self {
        let block = |i: usize| {
            FunctionalBlock::new(ids[i], names[i], stats.colour, stats.max_mana, true, act)
        };
        Self {
            stats,
            blocks: [block(0), block(1)],
        }
    }
}

static PAIRS: LazyLock<[Pair; 4]> = LazyLock::new(|| {
    let marimorphosis = variant::ids("marimorphosis", true);
    [
        Pair::new(
            &ORECHID,
            variant::ids("orechid", false),
            ["Orechid", "Floating Orechid"],
            |flower, host, level, pos| act(&ORECHID, flower, host, level, pos),
        ),
        Pair::new(
            &IGNEM,
            variant::ids("orechid_ignem", false),
            ["Orechid Ignem", "Floating Orechid Ignem"],
            |flower, host, level, pos| act(&IGNEM, flower, host, level, pos),
        ),
        Pair::new(
            &MARIMORPHOSIS,
            &marimorphosis[..2],
            ["Marimorphosis", "Floating Marimorphosis"],
            |flower, host, level, pos| act(&MARIMORPHOSIS, flower, host, level, pos),
        ),
        Pair::new(
            &PETITE,
            &marimorphosis[2..],
            ["Marimorphosis Petite", "Floating Marimorphosis Petite"],
            |flower, host, level, pos| act(&PETITE, flower, host, level, pos),
        ),
    ]
});

fn block_at(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
) -> Option<(&'static Stats, &'static FunctionalBlock)> {
    PAIRS.iter().find_map(|pair| {
        let block = pair.blocks.iter().find(|b| b.holds(host, level, pos))?;
        Some((pair.stats, block))
    })
}

/// The wand's view of all eight blocks.
struct Blocks;

impl BindableBlock for Blocks {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        block_at(host, level, pos).is_some()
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
        block_at(&*host, level, pos)
            .is_some_and(|(_, block)| block.bind_to(host, level, pos, target))
    }
}

impl WandHudBlock for Blocks {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        block_at(host, level, pos).is_some()
    }

    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        if let Some((_, block)) = block_at(host, level, pos) {
            block.draw(host, draw, level, pos, data);
        }
    }
}

pub struct OrechidModule;

impl BotaniaModule for OrechidModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&Blocks)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&Blocks)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let (stats, block) = block_at(host, level, pos)?;
        let nbt = host.block_entity(level, pos)?.data(host)?;
        let mut flower = FunctionalFlower::read(&nbt, stats.max_mana);
        flower.redstone_signal = level.best_neighbor_signal(host, pos).unwrap_or(0);
        let time = level.game_time(host).unwrap_or(0);
        Some(line(stats, block.name, &flower, pos, time))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for pair in PAIRS.iter() {
            for block in &pair.blocks {
                let _ = block.key.set(r.block_key(block.id));
                let _ = block.pool_item.set(r.item_key(pool::ID));
            }
            let [ground, floating] = &pair.blocks;
            let path = ground
                .id
                .split_once(':')
                .map_or(ground.id, |(_, path)| path);
            let ty = r
                .block_entity_type(path)
                .blocks(&[ground.id, floating.id])
                .build();
            let _ = r.block_entity_part(&ty, FunctionalPart(ground));
        }
    }
}

fn line(stats: &Stats, name: &str, flower: &FunctionalFlower, pos: [i32; 3], time: i64) -> String {
    flower_readout(
        name,
        pos,
        flower.mana,
        stats.max_mana,
        flower.binding,
        &format!(
            "redstone {}, range {}/{}",
            flower.redstone_signal, stats.range, stats.range_y
        ),
        time,
    )
}

/// What `tickFlower` asks of the level.
trait Ground {
    type Output: Copy;

    /// `DimensionType.ultraWarm`.
    fn ultrawarm(&self) -> bool;

    /// Whether some recipe of the flower's type takes the block at `cell`.
    fn takes(&mut self, cell: [i32; 3]) -> bool;

    /// `level.random.nextInt(bound)`.
    fn roll(&mut self, bound: i32) -> Option<i32>;

    /// Each matching recipe's output and its weight at `cell`, in recipe order.
    fn outcomes(&mut self, cell: [i32; 3]) -> Vec<(Self::Output, i32)>;

    /// Set the block, with the effects of a success; answers whether it changed.
    fn convert(&mut self, cell: [i32; 3], output: Self::Output) -> bool;
}

/// `tickFlower`'s gates: no signal, `canOperate`, a full cost and the flower's own delay.
fn ready(stats: &Stats, flower: &FunctionalFlower, ultrawarm: impl FnOnce() -> bool) -> bool {
    flower.redstone_signal <= 0
        && flower.mana >= stats.cost
        && flower.ticks_existed.cast_signed() % stats.delay == 0
        && (stats.kind != OreKind::OrechidIgnem || ultrawarm())
}

/// `getCoordsToPut`'s box in `BlockPos.betweenClosed` order: x innermost, then y, then z.
fn cells(stats: &Stats, [ox, oy, oz]: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    let (range, range_y) = (stats.range, stats.range_y);
    (oz - range..=oz + range).flat_map(move |z| {
        (oy - range_y..=oy + range_y)
            .flat_map(move |y| (ox - range..=ox + range).map(move |x| [x, y, z]))
    })
}

/// `WeightedRandom.getRandomItem`: nothing, and no draw, when the weights sum to zero.
fn pick_weighted<T: Copy>(
    entries: &[(T, i32)],
    roll: impl FnOnce(i32) -> Option<i32>,
) -> Option<T> {
    let total = entries
        .iter()
        .try_fold(0_i32, |sum, &(_, weight)| sum.checked_add(weight))?;
    if total <= 0 {
        return None;
    }
    let mut left = roll(total)?;
    entries.iter().find_map(|&(entry, weight)| {
        left -= weight;
        (left < 0).then_some(entry)
    })
}

/// `OrechidBlockEntity.tickFlower`: one random takeable block becomes a weighted output.
fn transmute<G: Ground>(
    stats: &Stats,
    flower: &mut FunctionalFlower,
    origin: [i32; 3],
    ground: &mut G,
) -> bool {
    if !ready(stats, flower, || ground.ultrawarm()) {
        return false;
    }
    let found: Vec<[i32; 3]> = cells(stats, origin)
        .filter(|&cell| ground.takes(cell))
        .collect();
    if found.is_empty() {
        return false;
    }
    let Some(&cell) = ground
        .roll(found.len() as i32)
        .and_then(|i| found.get(usize::try_from(i).ok()?))
    else {
        return false;
    };
    let outcomes = ground.outcomes(cell);
    let Some(output) = pick_weighted(&outcomes, |total| ground.roll(total)) else {
        return false;
    };
    if !ground.convert(cell, output) {
        return false;
    }
    flower.add_mana(-stats.cost);
    true
}

struct LevelGround<'a> {
    host: &'a mut dyn ServerHost,
    level: LevelRef,
    kind: OreKind,
    recipes: &'a [OreRecipe],
    /// `OrechidManager`'s per-state match, kept for one scan.
    taken: HashMap<BlockState, bool>,
}

impl LevelGround<'_> {
    fn matching<'r>(
        recipes: &'r [OreRecipe],
        kind: OreKind,
        host: &'r dyn Host,
        state: BlockState,
    ) -> impl Iterator<Item = &'r OreRecipe> {
        recipes
            .iter()
            .filter(move |recipe| recipe.kind == kind && recipe.input.test(host, state))
    }
}

impl Ground for LevelGround<'_> {
    type Output = BlockState;

    fn ultrawarm(&self) -> bool {
        self.level
            .dimension_type(&*self.host)
            .is_some_and(|dimension| dimension.water_evaporates)
    }

    fn takes(&mut self, cell: [i32; 3]) -> bool {
        let host: &dyn Host = &*self.host;
        let Some(state) = self.level.block_state(host, cell) else {
            return false;
        };
        *self.taken.entry(state).or_insert_with(|| {
            Self::matching(self.recipes, self.kind, host, state)
                .next()
                .is_some()
        })
    }

    fn roll(&mut self, bound: i32) -> Option<i32> {
        self.level
            .with_random(self.host, |random| random.next_int_bound(bound))
    }

    fn outcomes(&mut self, cell: [i32; 3]) -> Vec<(BlockState, i32)> {
        let host: &dyn Host = &*self.host;
        let Some(state) = self.level.block_state(host, cell) else {
            return Vec::new();
        };
        Self::matching(self.recipes, self.kind, host, state)
            .map(|recipe| (recipe.output, recipe.weight(host, self.level, cell)))
            .collect()
    }

    fn convert(&mut self, cell: [i32; 3], output: BlockState) -> bool {
        let flags = BlockUpdateFlags::from_bits_retain(3);
        if self.level.set_block(self.host, cell, output, flags) != Ok(true) {
            return false;
        }
        let _ = self.level.block_break_effect(self.host, cell, output);
        let centre = cell.map(|c| f64::from(c) + 0.5);
        if self.kind != OreKind::Marimorphosis {
            self.level.play_sound(
                self.host,
                SOUND,
                centre,
                SoundSource::Blocks,
                1.0,
                1.0,
                None,
            );
        }
        self.level
            .game_event(self.host, BLOCK_CHANGE, centre, GameEventContext::default());
        true
    }
}

fn act(
    stats: &Stats,
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    let recipes = core::orechid();
    let mut ground = LevelGround {
        host,
        level,
        kind: stats.kind,
        recipes: &recipes,
        taken: HashMap::new(),
    };
    transmute(stats, flower, pos, &mut ground)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flower(stats: &Stats, mana: i32, ticks_existed: u32) -> FunctionalFlower {
        FunctionalFlower {
            mana,
            max_mana: stats.max_mana,
            binding: None,
            ticks_existed,
            redstone_signal: 0,
        }
    }

    /// Takes the listed cells, rolls from a script and records what was asked.
    #[derive(Default)]
    struct Script {
        ultrawarm: bool,
        takeable: Vec<[i32; 3]>,
        weights: Vec<(char, i32)>,
        rolls: Vec<i32>,
        refuses: bool,
        bounds: Vec<i32>,
        weighed: Vec<[i32; 3]>,
        converted: Vec<([i32; 3], char)>,
        scanned: usize,
    }

    impl Ground for Script {
        type Output = char;

        fn ultrawarm(&self) -> bool {
            self.ultrawarm
        }

        fn takes(&mut self, cell: [i32; 3]) -> bool {
            self.scanned += 1;
            self.takeable.contains(&cell)
        }

        fn roll(&mut self, bound: i32) -> Option<i32> {
            self.bounds.push(bound);
            (!self.rolls.is_empty()).then(|| self.rolls.remove(0))
        }

        fn outcomes(&mut self, cell: [i32; 3]) -> Vec<(char, i32)> {
            self.weighed.push(cell);
            self.weights.clone()
        }

        fn convert(&mut self, cell: [i32; 3], output: char) -> bool {
            self.converted.push((cell, output));
            !self.refuses
        }
    }

    fn stone_at(takeable: &[[i32; 3]], rolls: &[i32]) -> Script {
        Script {
            takeable: takeable.to_vec(),
            weights: vec![('a', 3), ('b', 1)],
            rolls: rolls.to_vec(),
            ..Script::default()
        }
    }

    #[test]
    fn each_flower_waits_for_its_own_cost_and_delay() {
        let never = || -> bool { panic!("only Ignem reads the dimension") };
        assert!(ready(&ORECHID, &flower(&ORECHID, 17_500, 100), never));
        assert!(!ready(&ORECHID, &flower(&ORECHID, 17_499, 100), never));
        assert!(!ready(&ORECHID, &flower(&ORECHID, 17_500, 99), never));
        assert!(ready(&MARIMORPHOSIS, &flower(&MARIMORPHOSIS, 12, 2), never));
        assert!(!ready(
            &MARIMORPHOSIS,
            &flower(&MARIMORPHOSIS, 11, 2),
            never
        ));
        assert!(!ready(
            &MARIMORPHOSIS,
            &flower(&MARIMORPHOSIS, 12, 3),
            never
        ));
        let mut powered = flower(&ORECHID, 17_500, 100);
        powered.redstone_signal = 1;
        assert!(!ready(&ORECHID, &powered, never));
    }

    #[test]
    fn ignem_works_only_where_the_dimension_is_ultrawarm() {
        let full = flower(&IGNEM, 20_000, 100);
        assert!(ready(&IGNEM, &full, || true));
        assert!(!ready(&IGNEM, &full, || false));
        let mut script = stone_at(&[[0, 64, 0]], &[0, 0]);
        let mut cold = full;
        assert!(!transmute(&IGNEM, &mut cold, [0, 64, 0], &mut script));
        assert_eq!((script.scanned, cold.mana), (0, 20_000));
        script.ultrawarm = true;
        assert!(transmute(&IGNEM, &mut cold, [0, 64, 0], &mut script));
        assert_eq!(cold.mana, 0);
    }

    #[test]
    fn the_boxes_are_the_jar_ranges() {
        let size = |stats| cells(stats, [0, 64, 0]).count();
        assert_eq!(size(&ORECHID), 11 * 7 * 11);
        assert_eq!(size(&IGNEM), 11 * 7 * 11);
        assert_eq!(size(&MARIMORPHOSIS), 17 * 11 * 17);
        assert_eq!(size(&PETITE), 5 * 3 * 5);
        let all: Vec<_> = cells(&PETITE, [10, 64, -3]).collect();
        assert_eq!(all[0], [8, 63, -5]);
        assert_eq!(all[1], [9, 63, -5]);
        assert_eq!(all[5], [8, 64, -5]);
        assert_eq!(all[5 * 3], [8, 63, -4]);
        assert_eq!(all.last(), Some(&[12, 65, -1]));
    }

    #[test]
    fn weighted_picks_split_the_roll_in_order() {
        let entries = [('a', 3), ('b', 0), ('c', 2)];
        let picked: Vec<_> = (0..5)
            .map(|roll| {
                pick_weighted(&entries, |total| {
                    assert_eq!(total, 5);
                    Some(roll)
                })
            })
            .collect();
        assert_eq!(picked, ['a', 'a', 'a', 'c', 'c'].map(Some));
        assert_eq!(
            pick_weighted(&[('a', 0)], |_| panic!("no draw for a zero total")),
            None
        );
        assert_eq!(pick_weighted::<char>(&[], |_| Some(0)), None);
        assert_eq!(
            pick_weighted(&[('a', i32::MAX), ('b', 1)], |_| Some(0)),
            None
        );
    }

    #[test]
    fn one_random_cell_is_converted_with_its_own_weights_for_one_cost() {
        let takeable = [[-5, 61, -5], [0, 64, 1], [5, 67, 5], [6, 64, 0]];
        let mut script = stone_at(&takeable, &[1, 3]);
        let mut full = flower(&ORECHID, 17_500, 200);
        assert!(transmute(&ORECHID, &mut full, [0, 64, 0], &mut script));
        assert_eq!(script.bounds, [3, 4]);
        assert_eq!(script.weighed, [[0, 64, 1]]);
        assert_eq!(script.converted, [([0, 64, 1], 'b')]);
        assert_eq!(full.mana, 0);
    }

    #[test]
    fn nothing_is_paid_when_nothing_changes() {
        let mut full = flower(&MARIMORPHOSIS, 1_000, 2);
        let mut bare = stone_at(&[], &[0, 0]);
        assert!(!transmute(&MARIMORPHOSIS, &mut full, [0, 64, 0], &mut bare));
        assert!(bare.bounds.is_empty());
        let mut refused = stone_at(&[[0, 64, 0]], &[0, 0]);
        refused.refuses = true;
        assert!(!transmute(
            &MARIMORPHOSIS,
            &mut full,
            [0, 64, 0],
            &mut refused
        ));
        assert_eq!(refused.converted, [([0, 64, 0], 'a')]);
        assert_eq!(full.mana, 1_000);
    }

    #[test]
    fn the_eight_blocks_pair_each_ground_id_with_its_floating_twin() {
        let found: Vec<_> = PAIRS
            .iter()
            .map(|pair| {
                pair.blocks
                    .each_ref()
                    .map(|block| (block.id, block.name, block.max_mana))
            })
            .collect();
        assert_eq!(
            found,
            [
                [
                    ("botania:orechid", "Orechid", 17_500),
                    ("botania:floating_orechid", "Floating Orechid", 17_500),
                ],
                [
                    ("botania:orechid_ignem", "Orechid Ignem", 20_000),
                    (
                        "botania:floating_orechid_ignem",
                        "Floating Orechid Ignem",
                        20_000
                    ),
                ],
                [
                    ("botania:marimorphosis", "Marimorphosis", 1_000),
                    (
                        "botania:floating_marimorphosis",
                        "Floating Marimorphosis",
                        1_000
                    ),
                ],
                [
                    ("botania:marimorphosis_chibi", "Marimorphosis Petite", 1_000),
                    (
                        "botania:floating_marimorphosis_chibi",
                        "Floating Marimorphosis Petite",
                        1_000
                    ),
                ],
            ]
        );
        assert_eq!(
            [ORECHID.colour, IGNEM.colour, MARIMORPHOSIS.colour],
            [8_487_297, 11_415_600, 7_772_311]
        );
    }

    #[test]
    fn the_readout_names_the_range() {
        let mut saved = flower(&PETITE, 400, 7);
        saved.binding = Some([4, 64, -3]);
        saved.redstone_signal = 3;
        assert_eq!(
            line(&PETITE, "Marimorphosis Petite", &saved, [1, 64, -3], 99),
            "Marimorphosis Petite at [1, 64, -3]: 400/1000 mana, binding [4, 64, -3], redstone 3, range 2/1, t=99"
        );
    }
}
