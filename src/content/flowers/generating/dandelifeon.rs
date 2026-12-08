//! Dandelifeon (s9.md §2.4; lane s9-dandelifeon): Conway's Game of Life on cell blocks, paid in mana for each cell born in its centre.
use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockPart, Compound,
    Host, HostBlockStates, LevelRef, Registrar, RegistrationContext, ServerHost, Tag,
};

use super::gourmaryllis::{FlowerWand, run_tick};
use crate::client::hud::WandHudBlock;
use crate::content::cell_block::{self, DEAD, Verdict};
use crate::content::flowers::variant::{self, Variant};
use crate::content::flowers::{GeneratingFlower, flower_readout};
use crate::content::wand::BindableBlock;
use crate::mana::{ManaBlock, ManaReceiver};
use crate::module::BotaniaModule;
use crate::state::{self, compound, key};

pub const ID: &str = "botania:dandelifeon";
const FLOATING_ID: &str = "botania:floating_dandelifeon";
const TYPE: &str = "dandelifeon";
const NAME: &str = "Dandelifeon";
const HUD_COLOUR: u32 = 0x9C_0A7E;
pub const MAX_MANA: i32 = 50_000;

/// `RANGE`: the field's radius unless the saved `radius` says otherwise.
pub const RANGE: i32 = 12;
/// Upstream does not bound a saved `radius`; a tampered one would size the table out of memory.
const MAX_RADIUS: i32 = 64;
const KEY_RADIUS: &str = "radius";
/// `SPEED`: a generation every 10 ticks while the flower is powered.
const SPEED: i64 = 10;
/// `MAX_MANA_GENERATIONS`: a cell's stored generation stops here.
const MAX_GENERATION: i32 = 100;
const MANA_PER_GEN: i32 = 60;
/// `Cell.CONSUME`: a cell born in the centre, paid out and removed.
const CONSUME: i32 = -2;

/// `ADJACENT_BLOCKS`.
const NEIGHBOURS: [[i32; 2]; 8] = [
    [-1, -1],
    [-1, 0],
    [-1, 1],
    [0, 1],
    [1, 1],
    [1, 0],
    [1, -1],
    [0, -1],
];

pub static BLOCK: ManaBlock =
    ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt))).with_sibling(&FLOATING_BLOCK);
static FLOATING_BLOCK: ManaBlock = ManaBlock::new(FLOATING_ID, NAME, |nbt| Box::new(read(nbt)));
static WAND: FlowerWand = FlowerWand {
    block: &BLOCK,
    colour: HUD_COLOUR,
};

/// `Cell.isLive`.
#[must_use]
pub const fn is_live(generation: i32) -> bool {
    generation >= 0
}

/// `Cell.boundaryPunish`: a live cell on the border counts a quarter of its generation.
const fn boundary_punish(generation: i32) -> i32 {
    if is_live(generation) {
        generation / 4
    } else {
        generation
    }
}

/// `CellTable`: the field's generations with a one-cell border, indexed from -1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellTable {
    radius: i32,
    diameter: i32,
    cells: Vec<i32>,
}

impl CellTable {
    /// Fill the table from `sample(x, z, on_boundary)`, x outermost, over -1 ..= diameter on both axes.
    pub fn new(radius: i32, mut sample: impl FnMut(i32, i32, bool) -> i32) -> Self {
        let diameter = radius * 2 + 1;
        let side = (diameter + 2) as usize;
        let mut cells = Vec::with_capacity(side * side);
        for x in -1..=diameter {
            for z in -1..=diameter {
                let boundary = x == -1 || z == -1 || x == diameter || z == diameter;
                cells.push(sample(x, z, boundary));
            }
        }
        Self {
            radius,
            diameter,
            cells,
        }
    }

    #[must_use]
    pub const fn diameter(&self) -> i32 {
        self.diameter
    }

    /// `at`: the generation at `(x, z)`, -1 when it is off the padded table.
    #[must_use]
    pub fn at(&self, x: i32, z: i32) -> i32 {
        let side = self.diameter + 2;
        if !(-1..=self.diameter).contains(&x) || !(-1..=self.diameter).contains(&z) {
            return DEAD;
        }
        self.cells[((x + 1) * side + z + 1) as usize]
    }

    /// `getAdjCells`: how many of the eight neighbours are live.
    #[must_use]
    pub fn adjacent(&self, x: i32, z: i32) -> i32 {
        NEIGHBOURS
            .iter()
            .filter(|[dx, dz]| is_live(self.at(x + dx, z + dz)))
            .count() as i32
    }

    /// `getSpawnCellGeneration`: one more than the oldest neighbour.
    #[must_use]
    pub fn spawn_generation(&self, x: i32, z: i32) -> i32 {
        let oldest = NEIGHBOURS
            .iter()
            .map(|[dx, dz]| self.at(x + dx, z + dz))
            .fold(DEAD, i32::max);
        if oldest == DEAD { DEAD } else { oldest + 1 }
    }

    /// Whether `(x, z)` is in the centre 3 × 3, where life is paid for.
    fn in_centre(&self, x: i32, z: i32) -> bool {
        (x - self.radius).abs() <= 1 && (z - self.radius).abs() <= 1
    }
}

/// `LifeUpdate`: a cell whose generation changes, with the one it had (or, for a consumed cell, the one it was born with).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LifeUpdate {
    pub x: i32,
    pub z: i32,
    pub new_life: i32,
    pub old_life: i32,
}

/// One pass of the rule over the table (`runSimulation`'s first half): every change, and whether life reached the centre.
#[must_use]
pub fn step(table: &CellTable) -> (Vec<LifeUpdate>, bool) {
    let mut updates = Vec::new();
    let mut wipe = false;
    for x in 0..table.diameter {
        for z in 0..table.diameter {
            let mut old = table.at(x, z);
            let adjacent = table.adjacent(x, z);
            let mut new = if adjacent == 3 && old == DEAD {
                table.spawn_generation(x, z)
            } else if (adjacent == 2 || adjacent == 3) && is_live(old) {
                old + 1
            } else {
                DEAD
            };
            if table.in_centre(x, z) && is_live(new) {
                if old == 1 {
                    new = DEAD;
                } else {
                    old = new;
                    new = CONSUME;
                    wipe = true;
                }
            }
            if new != old {
                updates.push(LifeUpdate {
                    x,
                    z,
                    new_life: new,
                    old_life: old,
                });
            }
        }
    }
    (updates, wipe)
}

/// A write for one cell (`setBlockForGeneration`'s arguments): the generation to store, capped, and the previous one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Write {
    pub x: i32,
    pub z: i32,
    pub generation: i32,
    pub previous: i32,
}

/// `runSimulation`'s second half: while life is in the centre every cell but the consumed ones dies.
#[must_use]
pub fn writes(updates: &[LifeUpdate], wipe: bool) -> Vec<Write> {
    updates
        .iter()
        .map(|update| {
            let new = if update.new_life != CONSUME && wipe {
                DEAD
            } else {
                update.new_life
            };
            Write {
                x: update.x,
                z: update.z,
                generation: new.min(MAX_GENERATION),
                previous: update.old_life,
            }
        })
        .collect()
}

/// What stands where a write lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Site {
    Air,
    Cell,
    Other,
}

/// What `setBlockForGeneration` does there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Remove the block and take `mana`.
    Consume {
        mana: i32,
    },
    /// Give the cell block its next generation.
    Next(i32),
    /// Place a cell block and give it its first generation.
    Place(i32),
    Nothing,
}

/// `setBlockForGeneration` (`Dande:182–209`): a consumed cell pays only where the block is air, as the jar's `isAir` test has it.
#[must_use]
pub fn decide(site: Site, generation: i32, previous: i32) -> Action {
    if generation == CONSUME {
        return match site {
            Site::Air => Action::Consume {
                mana: previous.saturating_mul(MANA_PER_GEN),
            },
            _ => Action::Nothing,
        };
    }
    match site {
        Site::Cell => Action::Next(generation),
        Site::Air if is_live(generation) => Action::Place(generation),
        _ => Action::Nothing,
    }
}

/// `shouldTick`, with overgrowth (Slice 13) always off.
#[must_use]
pub fn should_tick(time: i64, powered: bool) -> bool {
    time.rem_euclid(SPEED) == 0 && powered
}

/// A saved Dandelifeon: the generating-flower base and its field's radius.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedDandelifeon {
    pub flower: GeneratingFlower,
    pub radius: i32,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedDandelifeon {
    let radius = match nbt.get(&key(KEY_RADIUS)) {
        Some(Tag::Int(radius)) => (*radius).clamp(0, MAX_RADIUS),
        _ => RANGE,
    };
    SavedDandelifeon {
        flower: GeneratingFlower::read(nbt, MAX_MANA),
        radius,
    }
}

#[must_use]
pub fn fields(saved: &SavedDandelifeon) -> Vec<(&'static str, Tag)> {
    let mut fields = saved.flower.fields();
    if saved.radius != RANGE {
        fields.push((KEY_RADIUS, Tag::Int(saved.radius)));
    }
    fields
}

impl ManaReceiver for SavedDandelifeon {
    fn current_mana(&self) -> i32 {
        self.flower.mana
    }

    fn capacity(&self) -> i32 {
        MAX_MANA
    }

    fn receive(&mut self, mana: i32) -> i32 {
        let before = self.flower.mana;
        self.flower.add_mana(mana);
        self.flower.mana - before
    }

    fn readout(&self, pos: [i32; 3], time: i64) -> String {
        let extra = format!("radius {}", self.radius);
        let flower = &self.flower;
        flower_readout(
            NAME,
            pos,
            flower.mana,
            MAX_MANA,
            flower.binding,
            &extra,
            time,
        )
    }
}

/// The field's corner cell for grid `(x, z)`: the flower's block shifted by the radius, at the flower's height.
fn cell_pos(centre: [i32; 3], radius: i32, x: i32, z: i32) -> [i32; 3] {
    state::add(centre, [x - radius, 0, z - radius])
}

/// The live level around the flower.
struct Field<'a> {
    host: &'a mut dyn ServerHost,
    level: LevelRef,
    centre: [i32; 3],
    radius: i32,
}

impl Field<'_> {
    /// `hasActiveParent`: the flower that claimed the cell still stands and is powered.
    fn has_active_parent(&self, owner: [i32; 3]) -> bool {
        let host: &dyn Host = &*self.host;
        BLOCK.is_at(host, self.level, owner) && self.level.has_neighbor_signal(host, owner)
    }

    /// `getCellGeneration`.
    fn sample(&self, x: i32, z: i32, boundary: bool) -> i32 {
        let at = cell_pos(self.centre, self.radius, x, z);
        let Some(cell) = cell_block::cell_at(&*self.host, self.level, at) else {
            return DEAD;
        };
        match (boundary, self.has_active_parent(cell.flower)) {
            (false, _) => cell.generation,
            (true, true) => boundary_punish(cell.generation),
            (true, false) => DEAD,
        }
    }

    fn table(&self) -> CellTable {
        CellTable::new(self.radius, |x, z, boundary| self.sample(x, z, boundary))
    }

    fn site(&self, at: [i32; 3]) -> Site {
        let host: &dyn Host = &*self.host;
        if cell_block::is_cell(host, self.level, at) {
            return Site::Cell;
        }
        let air = self
            .level
            .block_state(host, at)
            .is_some_and(|state| host.block_states().is_air(state) == Some(true));
        if air { Site::Air } else { Site::Other }
    }

    /// `CellularBlockEntity.setNextGeneration`.
    fn next_generation(&mut self, at: [i32; 3], generation: i32, now: i64) {
        let Some(mut cell) = cell_block::cell_at(&*self.host, self.level, at) else {
            return;
        };
        match cell.set_next(self.centre, at, generation, now) {
            Verdict::Remove => {
                self.level.remove_block(self.host, at, false);
            }
            Verdict::Keep => cell_block::save(self.host, self.level, at, &cell),
        }
    }

    /// Apply one write; answers the mana a consumed cell paid.
    fn write(&mut self, write: Write, now: i64) -> Option<i32> {
        let at = cell_pos(self.centre, self.radius, write.x, write.z);
        match decide(self.site(at), write.generation, write.previous) {
            Action::Consume { mana } => {
                self.level.remove_block(self.host, at, true);
                return Some(mana);
            }
            Action::Next(generation) => self.next_generation(at, generation, now),
            Action::Place(generation) => {
                if cell_block::place(self.host, self.level, at) {
                    self.next_generation(at, generation, now);
                    if let Some(mut cell) = cell_block::cell_at(&*self.host, self.level, at) {
                        cell.generation = DEAD;
                        cell_block::save(self.host, self.level, at, &cell);
                    }
                }
            }
            Action::Nothing => {}
        }
        None
    }

    /// `runSimulation`: answers the mana taken.
    fn simulate(&mut self, now: i64) -> i32 {
        let (updates, wipe) = step(&self.table());
        let mut mana: i32 = 0;
        for write in writes(&updates, wipe) {
            if let Some(paid) = self.write(write, now) {
                mana = mana.saturating_add(paid);
            }
        }
        mana
    }

    /// The `shouldTick(time + 1)` branch: every cell block in the square learns whose it will be.
    fn claim_cells(&mut self) {
        let diameter = self.radius * 2;
        for x in 0..=diameter {
            for z in 0..=diameter {
                let at = cell_pos(self.centre, self.radius, x, z);
                let Some(mut cell) = cell_block::cell_at(&*self.host, self.level, at) else {
                    continue;
                };
                let before = cell;
                cell.claim(self.centre, at);
                if cell != before {
                    cell_block::save(self.host, self.level, at, &cell);
                }
            }
        }
    }
}

impl SavedDandelifeon {
    /// One server tick (`Dande:59–93`); answers whether to sync.
    fn tick(&mut self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
        let mut sync = self.flower.tick_binding(&*host, level, pos);
        sync |= self.flower.empty_into_collector(host, level) > 0;
        let Some(time) = level.game_time(&*host) else {
            return sync;
        };
        let powered = level.has_neighbor_signal(&*host, pos);
        let mut field = Field {
            host,
            level,
            centre: variant::effective_pos(pos, Variant::Normal),
            radius: self.radius,
        };
        if should_tick(time, powered) {
            let mana = field.simulate(time);
            if mana > 0 {
                self.flower.add_mana(mana);
                sync = true;
            }
        } else if should_tick(time + 1, powered) {
            field.claim_cells();
        }
        sync
    }
}

pub struct DandelifeonModule;

impl BotaniaModule for DandelifeonModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&WAND)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&WAND)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let ty = r
            .block_entity_type(TYPE)
            .blocks(variant::ids(ID, false))
            .build();
        let _ = r.block_entity_part(&ty, DandelifeonPart);
    }
}

struct DandelifeonPart;

#[mod_api::sunrise_part]
impl BlockPart for DandelifeonPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for DandelifeonPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        run_tick(event, read, fields, SavedDandelifeon::tick);
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let saved = read(event.entity.nbt());
        let mut fields = saved.flower.update_fields();
        if saved.radius != RANGE {
            fields.push((KEY_RADIUS, Tag::Int(saved.radius)));
        }
        Some(compound(fields))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// A table over `radius` with each `(x, z)` in `live` at its generation and everything else dead.
    fn table(radius: i32, live: &[(i32, i32, i32)]) -> CellTable {
        let cells: HashMap<_, _> = live.iter().map(|&(x, z, g)| ((x, z), g)).collect();
        CellTable::new(radius, |x, z, _| {
            cells.get(&(x, z)).copied().unwrap_or(DEAD)
        })
    }

    /// The generations a step stores, as `(x, z) -> generation`, over the cells that change.
    fn stored(table: &CellTable) -> HashMap<(i32, i32), i32> {
        let (updates, wipe) = step(table);
        writes(&updates, wipe)
            .into_iter()
            .map(|w| ((w.x, w.z), w.generation))
            .collect()
    }

    /// The table after a step, with consumed cells gone: what the world shows once every write has landed.
    fn advance(table: &CellTable) -> CellTable {
        let mut next: HashMap<(i32, i32), i32> = (0..table.diameter())
            .flat_map(|x| (0..table.diameter()).map(move |z| (x, z)))
            .filter(|&(x, z)| is_live(table.at(x, z)))
            .map(|(x, z)| ((x, z), table.at(x, z)))
            .collect();
        let (updates, wipe) = step(table);
        for w in writes(&updates, wipe) {
            if w.generation == CONSUME {
                next.remove(&(w.x, w.z));
            } else if is_live(w.generation) {
                next.insert((w.x, w.z), w.generation);
            } else {
                next.remove(&(w.x, w.z));
            }
        }
        CellTable::new(table.radius, |x, z, _| {
            next.get(&(x, z)).copied().unwrap_or(DEAD)
        })
    }

    fn live_cells(table: &CellTable) -> Vec<(i32, i32)> {
        let mut live: Vec<_> = (0..table.diameter())
            .flat_map(|x| (0..table.diameter()).map(move |z| (x, z)))
            .filter(|&(x, z)| is_live(table.at(x, z)))
            .collect();
        live.sort_unstable();
        live
    }

    #[test]
    fn the_default_field_is_25_wide_with_a_border() {
        let table = table(RANGE, &[]);
        assert_eq!(table.diameter(), 25);
        assert_eq!(table.cells.len(), 27 * 27);
        assert_eq!(table.at(-1, -1), DEAD);
        assert_eq!(table.at(25, 25), DEAD);
        assert_eq!(table.at(26, 0), DEAD);
        assert_eq!(table.at(0, -2), DEAD);
    }

    #[test]
    fn the_sample_visits_x_outermost_over_the_border_too() {
        let mut seen = Vec::new();
        let _ = CellTable::new(0, |x, z, boundary| {
            seen.push((x, z, boundary));
            DEAD
        });
        assert_eq!(seen.len(), 9);
        assert_eq!(seen[0], (-1, -1, true));
        assert_eq!(seen[1], (-1, 0, true));
        assert_eq!(seen[4], (0, 0, false));
        assert_eq!(seen[8], (1, 1, true));
    }

    #[test]
    fn a_border_cell_counts_as_a_live_neighbour() {
        let t = table(RANGE, &[(-1, 0, 4)]);
        assert_eq!(t.adjacent(0, 0), 1);
        assert_eq!(t.adjacent(0, 1), 1);
        assert_eq!(t.adjacent(0, 2), 0);
    }

    #[test]
    fn adjacency_counts_all_eight_neighbours_and_not_the_cell() {
        let ring: Vec<_> = NEIGHBOURS
            .iter()
            .map(|[dx, dz]| (5 + dx, 5 + dz, 0))
            .collect();
        let mut live = ring.clone();
        live.push((5, 5, 0));
        assert_eq!(table(RANGE, &live).adjacent(5, 5), 8);
        assert_eq!(table(RANGE, &[(5, 5, 0)]).adjacent(5, 5), 0);
    }

    #[test]
    fn a_birth_takes_one_more_than_the_oldest_parent() {
        let t = table(RANGE, &[(2, 2, 3), (2, 4, 9), (4, 3, 6)]);
        assert_eq!(t.adjacent(3, 3), 3);
        assert_eq!(t.spawn_generation(3, 3), 10);
        let stored = stored(&t);
        assert_eq!(stored[&(3, 3)], 10);
    }

    #[test]
    fn a_cell_with_two_or_three_neighbours_lives_one_generation_older() {
        let two = table(RANGE, &[(2, 2, 7), (2, 3, 1), (2, 4, 1)]);
        assert_eq!(two.adjacent(2, 3), 2);
        assert_eq!(stored(&two)[&(2, 3)], 2);
        let three = table(RANGE, &[(2, 2, 1), (2, 3, 5), (2, 4, 1), (3, 3, 1)]);
        assert_eq!(three.adjacent(2, 3), 3);
        assert_eq!(stored(&three)[&(2, 3)], 6);
    }

    #[test]
    fn lonely_and_crowded_cells_die() {
        let lonely = table(RANGE, &[(2, 2, 4), (2, 3, 4)]);
        assert_eq!(stored(&lonely)[&(2, 2)], DEAD);
        let crowded = table(
            RANGE,
            &[(2, 3, 4), (1, 3, 1), (3, 3, 1), (2, 2, 1), (2, 4, 1)],
        );
        assert_eq!(crowded.adjacent(2, 3), 4);
        assert_eq!(stored(&crowded)[&(2, 3)], DEAD);
    }

    #[test]
    fn a_still_life_ages_and_empty_space_is_quiet() {
        let block = table(RANGE, &[(2, 2, 1), (2, 3, 1), (3, 2, 1), (3, 3, 1)]);
        let (updates, _) = step(&block);
        assert_eq!(updates.len(), 4);
        assert!(updates.iter().all(|u| u.new_life == 2 && u.old_life == 1));
        assert!(step(&table(RANGE, &[])).0.is_empty());
    }

    #[test]
    fn a_blinker_flips_and_flips_back() {
        let blinker = table(RANGE, &[(2, 3, 1), (3, 3, 1), (4, 3, 1)]);
        let flipped = advance(&blinker);
        assert_eq!(live_cells(&flipped), [(3, 2), (3, 3), (3, 4)]);
        assert_eq!(flipped.at(3, 3), 2);
        assert_eq!(flipped.at(3, 2), 2);
        let back = advance(&flipped);
        assert_eq!(live_cells(&back), [(2, 3), (3, 3), (4, 3)]);
        assert_eq!(back.at(3, 3), 3);
    }

    #[test]
    fn a_glider_walks_one_cell_diagonally_every_four_steps() {
        let glider = [(2, 3), (3, 4), (4, 2), (4, 3), (4, 4)];
        let mut field = table(
            RANGE,
            &glider.iter().map(|&(x, z)| (x, z, 1)).collect::<Vec<_>>(),
        );
        for _ in 0..4 {
            field = advance(&field);
        }
        let moved: Vec<_> = glider.iter().map(|&(x, z)| (x + 1, z + 1)).collect();
        let mut expected = moved;
        expected.sort_unstable();
        assert_eq!(live_cells(&field), expected);
    }

    #[test]
    fn the_border_ring_is_never_written() {
        let edge = table(RANGE, &[(-1, 3, 8), (-1, 4, 8), (-1, 5, 8)]);
        let stored = stored(&edge);
        assert!(
            stored
                .keys()
                .all(|&(x, z)| (0..25).contains(&x) && (0..25).contains(&z))
        );
        assert_eq!(stored[&(0, 4)], 9);
    }

    #[test]
    fn a_cell_born_in_the_centre_is_consumed_and_remembers_its_generation() {
        let t = table(RANGE, &[(11, 11, 3), (11, 12, 5), (11, 13, 2)]);
        let (updates, wipe) = step(&t);
        assert!(wipe);
        let born = updates.iter().find(|u| (u.x, u.z) == (12, 12)).copied();
        assert_eq!(
            born,
            Some(LifeUpdate {
                x: 12,
                z: 12,
                new_life: CONSUME,
                old_life: 6
            })
        );
    }

    #[test]
    fn a_surviving_centre_cell_is_consumed_too_unless_it_is_generation_one() {
        let ring = [(11, 12, 4), (12, 11, 4), (13, 12, 4)];
        let mut live = ring.to_vec();
        live.push((12, 12, 4));
        let (updates, wipe) = step(&table(RANGE, &live));
        assert!(wipe);
        let centre = updates.iter().find(|u| (u.x, u.z) == (12, 12)).unwrap();
        assert_eq!((centre.new_life, centre.old_life), (CONSUME, 5));
        let mut young = ring.to_vec();
        young.push((12, 12, 1));
        let (updates, wipe) = step(&table(RANGE, &young));
        let centre = updates.iter().find(|u| (u.x, u.z) == (12, 12)).unwrap();
        assert_eq!((centre.new_life, centre.old_life), (DEAD, 1));
        assert!(wipe, "the neighbours still reach the centre");
    }

    #[test]
    fn a_newborn_beside_the_centre_is_not_consumed() {
        let t = table(RANGE, &[(9, 9, 1), (9, 10, 1), (9, 11, 1)]);
        let (updates, wipe) = step(&t);
        assert!(!wipe);
        assert!(
            updates
                .iter()
                .any(|u| (u.x, u.z) == (10, 10) && u.new_life == 2)
        );
    }

    #[test]
    fn the_centre_is_the_three_by_three_around_the_radius() {
        let t = table(RANGE, &[]);
        for x in 0..25 {
            for z in 0..25 {
                let inside = (11..=13).contains(&x) && (11..=13).contains(&z);
                assert_eq!(t.in_centre(x, z), inside, "({x}, {z})");
            }
        }
    }

    #[test]
    fn life_in_the_centre_wipes_every_other_cell() {
        let t = table(
            RANGE,
            &[(11, 11, 3), (11, 12, 5), (11, 13, 2), (2, 2, 9), (2, 3, 9)],
        );
        let stored = stored(&t);
        assert_eq!(stored[&(12, 12)], CONSUME);
        assert_eq!(stored[&(2, 2)], DEAD);
        assert_eq!(stored[&(2, 3)], DEAD);
        assert_eq!(stored[&(11, 11)], DEAD);
        assert!(stored.values().all(|&g| g == CONSUME || g == DEAD));
    }

    #[test]
    fn writes_cap_a_stored_generation_at_100_but_pay_for_the_real_one() {
        let updates = [
            LifeUpdate {
                x: 1,
                z: 1,
                new_life: 150,
                old_life: 149,
            },
            LifeUpdate {
                x: 2,
                z: 2,
                new_life: CONSUME,
                old_life: 120,
            },
        ];
        let out = writes(&updates, false);
        assert_eq!(out[0].generation, 100);
        assert_eq!(out[1].generation, CONSUME);
        assert_eq!(out[1].previous, 120);
        assert_eq!(
            decide(Site::Air, out[1].generation, out[1].previous),
            Action::Consume { mana: 7_200 }
        );
    }

    #[test]
    fn a_consumed_cell_pays_sixty_mana_a_generation_only_over_air() {
        assert_eq!(decide(Site::Air, CONSUME, 4), Action::Consume { mana: 240 });
        assert_eq!(decide(Site::Cell, CONSUME, 4), Action::Nothing);
        assert_eq!(decide(Site::Other, CONSUME, 4), Action::Nothing);
        assert_eq!(
            decide(Site::Air, CONSUME, i32::MAX),
            Action::Consume { mana: i32::MAX }
        );
    }

    #[test]
    fn a_cell_block_takes_its_generation_and_air_takes_a_live_one() {
        assert_eq!(decide(Site::Cell, 7, 6), Action::Next(7));
        assert_eq!(decide(Site::Cell, DEAD, 6), Action::Next(DEAD));
        assert_eq!(decide(Site::Air, 7, DEAD), Action::Place(7));
        assert_eq!(decide(Site::Air, 0, DEAD), Action::Place(0));
        assert_eq!(decide(Site::Air, DEAD, 3), Action::Nothing);
        assert_eq!(decide(Site::Other, 7, DEAD), Action::Nothing);
        assert_eq!(decide(Site::Other, DEAD, 3), Action::Nothing);
    }

    #[test]
    fn it_runs_every_ten_ticks_while_powered() {
        assert!(should_tick(0, true));
        assert!(should_tick(10, true));
        assert!(should_tick(1_000_000_010, true));
        assert!(!should_tick(10, false));
        assert!(!should_tick(5, true));
        assert!(!should_tick(11, true));
        assert!(should_tick(-10, true));
    }

    #[test]
    fn the_claim_runs_the_tick_before() {
        assert!(!should_tick(9, true) && should_tick(9 + 1, true));
    }

    #[test]
    fn boundary_cells_count_a_quarter_of_their_generation() {
        assert_eq!(boundary_punish(9), 2);
        assert_eq!(boundary_punish(3), 0);
        assert_eq!(boundary_punish(0), 0);
        assert_eq!(boundary_punish(DEAD), DEAD);
        assert_eq!(boundary_punish(100), 25);
    }

    #[test]
    fn the_radius_is_saved_only_when_it_is_not_twelve() {
        let mut saved = read(&Compound::new());
        assert_eq!(saved.radius, 12);
        assert!(!fields(&saved).iter().any(|(name, _)| *name == "radius"));
        saved.radius = 9;
        assert_eq!(read(&compound(fields(&saved))).radius, 9);
        assert!(fields(&saved).iter().any(|(name, _)| *name == "radius"));
    }

    #[test]
    fn a_tampered_radius_cannot_size_the_table_out_of_memory() {
        let wide = compound(vec![("radius", Tag::Int(i32::MAX))]);
        assert_eq!(read(&wide).radius, MAX_RADIUS);
        let negative = compound(vec![("radius", Tag::Int(-5))]);
        assert_eq!(read(&negative).radius, 0);
        assert_eq!(table(0, &[(0, 0, 3)]).diameter(), 1);
    }

    #[test]
    fn the_saved_flower_round_trips() {
        let mut saved = read(&Compound::new());
        saved.flower.mana = 1234;
        saved.flower.binding = Some([1, 2, 3]);
        saved.flower.ticks_existed = 77;
        saved.radius = 5;
        assert_eq!(read(&compound(fields(&saved))), saved);
    }

    #[test]
    fn the_flower_holds_fifty_thousand_mana() {
        let mut saved = read(&Compound::new());
        assert_eq!(saved.capacity(), 50_000);
        assert_eq!(saved.receive(60_000), 50_000);
        assert!(saved.is_full());
        assert!(!saved.can_receive_from_bursts());
    }

    #[test]
    fn the_readout_shows_the_radius() {
        assert_eq!(
            read(&Compound::new()).readout([0, 64, 0], 7),
            "Dandelifeon at [0, 64, 0]: 0/50000 mana, binding none, radius 12, t=7"
        );
    }

    #[test]
    fn the_cells_map_to_blocks_around_the_flower_at_its_height() {
        assert_eq!(cell_pos([100, 64, 50], 12, 0, 0), [88, 64, 38]);
        assert_eq!(cell_pos([100, 64, 50], 12, 12, 12), [100, 64, 50]);
        assert_eq!(cell_pos([100, 64, 50], 12, 24, 24), [112, 64, 62]);
        assert_eq!(cell_pos([100, 64, 50], 12, -1, 25), [87, 64, 63]);
    }

    #[test]
    fn it_answers_for_the_ground_and_floating_ids() {
        assert_eq!(variant::ids(ID, false), [ID, FLOATING_ID]);
    }

    #[test]
    fn the_centre_cell_of_a_default_field_is_the_flowers_own_column() {
        let radius = RANGE;
        assert_eq!(cell_pos([7, 70, 7], radius, radius, radius), [7, 70, 7]);
    }

    #[test]
    fn the_manifest_ships_the_flower_and_its_tag() {
        let manifest = include_str!("../../../../content/s9-dandelifeon.toml");
        for needle in [
            "data/botania/sunrise/block/dandelifeon.json",
            "botania:generating_special_flowers",
            "block.botania.dandelifeon",
            "\"dandelifeon\"",
        ] {
            assert!(manifest.contains(needle), "{needle}");
        }
        assert!(!manifest.contains("petal_apothecary/dandelifeon\""));
    }
}
