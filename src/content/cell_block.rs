//! The cellular block (`botania:cell_block`; s9.md §2.4; lane s9-dandelifeon): one live cell of a Dandelifeon's field.
use std::sync::OnceLock;

use mod_api::{
    BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockKey, BlockPart,
    BlockState, BlockUpdateFlags, Compound, Host, HostBlockStates, LevelRef,
    PistonPushReactionEvent, PushReaction, Registrar, RegistrationContext, ServerHost, Tag,
};

use crate::module::BotaniaModule;
use crate::state::{compound, key, read_bool, read_int};

pub const ID: &str = "botania:cell_block";
const TYPE: &str = "cell_block";

/// `Cell.DEAD`: what a cell block holds before its first generation, and what removes it.
pub const DEAD: i32 = -1;
/// `Bound.UNBOUND_POS` (`ManaBurst.NO_SOURCE`): the flower a fresh cell block belongs to.
pub const UNBOUND: [i32; 3] = [0, i32::MIN, 0];

const KEY_GENERATION: &str = "generation";
const KEY_TICKED: &str = "ticked";
const FLOWER_KEYS: [&str; 3] = ["flowerX", "flowerY", "flowerZ"];
const VALID_KEYS: [&str; 3] = ["validX", "validY", "validZ"];
/// Upstream's `nextGeneration` and its scheduled block tick, saved here because a block tick cannot write block entity data.
const KEY_NEXT: &str = "nextGeneration";
const KEY_DUE: &str = "applyAt";
/// `Level.scheduleTick(pos, block, 1)`: the generation lands one game tick after the flower sets it.
const UPDATE_DELAY: i64 = 1;
const PLACE_FLAGS: BlockUpdateFlags = BlockUpdateFlags::from_bits_retain(3);

static BLOCK: OnceLock<BlockKey> = OnceLock::new();

/// The generation a flower asked for and the game time it lands (`nextGeneration` and its block tick).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pending {
    pub next: i32,
    pub due: i64,
}

/// What `setNextGeneration` decides about the block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Keep,
    /// The cell was moved, or another flower owns it: upstream removes it at once.
    Remove,
}

/// A saved cell block (`CellularBlockEntity`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub generation: i32,
    pub ticked: bool,
    pub flower: [i32; 3],
    pub valid: [i32; 3],
    pub pending: Option<Pending>,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            generation: 0,
            ticked: false,
            flower: UNBOUND,
            valid: UNBOUND,
            pending: None,
        }
    }
}

fn read_axes(nbt: &Compound, keys: [&str; 3]) -> Option<[i32; 3]> {
    let mut out = [0; 3];
    for (slot, name) in out.iter_mut().zip(keys) {
        let Some(Tag::Int(value)) = nbt.get(&key(name)) else {
            return None;
        };
        *slot = *value;
    }
    Some(out)
}

impl Cell {
    /// `readPacketNBT`; the coordinates are read whenever they are saved, so a claim survives until the first generation.
    #[must_use]
    pub fn read(nbt: &Compound) -> Self {
        let pending = match (nbt.get(&key(KEY_NEXT)), nbt.get(&key(KEY_DUE))) {
            (Some(Tag::Int(next)), Some(Tag::Long(due))) => Some(Pending {
                next: *next,
                due: *due,
            }),
            _ => None,
        };
        Self {
            generation: read_int(nbt, KEY_GENERATION),
            ticked: read_bool(nbt, KEY_TICKED, false),
            flower: read_axes(nbt, FLOWER_KEYS).unwrap_or(UNBOUND),
            valid: read_axes(nbt, VALID_KEYS).unwrap_or(UNBOUND),
            pending,
        }
    }

    fn claimed(&self) -> bool {
        self.flower != UNBOUND || self.valid != UNBOUND
    }

    /// `writePacketNBT`, each key with `None` for what is not saved, so a write can clear it.
    #[must_use]
    pub fn writes(&self) -> Vec<(&'static str, Option<Tag>)> {
        let mut writes = vec![
            (KEY_GENERATION, Some(Tag::Int(self.generation))),
            (KEY_TICKED, Some(Tag::Byte(i8::from(self.ticked)))),
        ];
        let claimed = self.claimed();
        for (names, pos) in [(FLOWER_KEYS, self.flower), (VALID_KEYS, self.valid)] {
            for (name, axis) in names.into_iter().zip(pos) {
                writes.push((name, claimed.then_some(Tag::Int(axis))));
            }
        }
        writes.push((KEY_NEXT, self.pending.map(|p| Tag::Int(p.next))));
        writes.push((KEY_DUE, self.pending.map(|p| Tag::Long(p.due))));
        writes
    }

    /// What a merge into the block entity needs: [`Self::writes`] without the keys to clear.
    #[must_use]
    pub fn fields(&self) -> Compound {
        compound(
            self.writes()
                .into_iter()
                .filter_map(|(name, tag)| Some((name, tag?)))
                .collect(),
        )
    }

    /// What clients get (`writePacketNBT`): no pending generation.
    #[must_use]
    pub fn update_fields(&self) -> Compound {
        let mut fields = self.fields();
        fields.remove(&key(KEY_NEXT));
        fields.remove(&key(KEY_DUE));
        fields
    }

    /// `claim`: the first flower to reach an untouched cell owns it.
    pub fn claim(&mut self, flower: [i32; 3], pos: [i32; 3]) {
        if !self.ticked {
            self.flower = flower;
            self.valid = pos;
        }
    }

    /// `setNextGeneration` at game time `now`.
    pub fn set_next(&mut self, flower: [i32; 3], pos: [i32; 3], next: i32, now: i64) -> Verdict {
        self.pending = Some(Pending {
            next,
            due: now.saturating_add(UPDATE_DELAY),
        });
        if !self.ticked {
            self.claim(flower, pos);
            self.ticked = true;
            Verdict::Keep
        } else if self.valid != pos || self.flower != flower {
            Verdict::Remove
        } else {
            Verdict::Keep
        }
    }

    /// `update`, the scheduled tick: answers true when the block is to be removed.
    pub fn land(&mut self, now: i64) -> Option<bool> {
        let pending = self.pending.filter(|p| p.due <= now)?;
        self.pending = None;
        self.generation = pending.next;
        Some(pending.next == DEAD)
    }
}

/// Whether `pos` holds a cell block.
#[must_use]
pub fn is_cell(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    BLOCK.get().is_some() && level.block(host, pos).as_ref() == BLOCK.get()
}

/// The cell block at `pos`, as saved.
#[must_use]
pub fn cell_at(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<Cell> {
    if !is_cell(host, level, pos) {
        return None;
    }
    let nbt = host.block_entity(level, pos)?.data(host)?;
    Some(Cell::read(&nbt))
}

/// Save `cell` into the block entity at `pos` without a client update (no cell is drawn by its data).
pub fn save(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], cell: &Cell) {
    if let Some(entity) = host.block_entity(level, pos) {
        let _ = entity.merge_data_quiet(host, cell.fields());
    }
}

/// `BotaniaBlocks.cellBlock.defaultBlockState()`, set at `pos`; answers whether it was placed.
pub fn place(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
    let Some(block) = BLOCK.get().copied() else {
        return false;
    };
    let Ok(state) = BlockState::of(&host.block_states(), block, &[]) else {
        return false;
    };
    level.set_block(host, pos, state, PLACE_FLAGS) == Ok(true)
}

pub struct CellBlockModule;

impl BotaniaModule for CellBlockModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let block = r.block_key(ID);
        let _ = BLOCK.set(block);
        let ty = r.block_entity_type(TYPE).blocks(&[ID]).build();
        // The engine also installs a block entity part as the block part of its type's blocks.
        let _ = r.block_entity_part(&ty, CellPart);
    }
}

struct CellPart;

#[mod_api::sunrise_part]
impl BlockPart for CellPart {
    /// `Properties.pushReaction(PushReaction.DESTROY)`.
    fn piston_push_reaction(&self, _: &mut PistonPushReactionEvent) -> Option<PushReaction> {
        Some(PushReaction::Popped)
    }
}

#[mod_api::sunrise_part]
impl BlockEntityPart for CellPart {
    /// The scheduled block tick: lands the generation a flower asked for, or removes the block.
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, nbt)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), view.nbt().clone()))
        else {
            return;
        };
        if !nbt.contains_key(&key(KEY_NEXT)) {
            return;
        }
        let host = event.subject.host();
        let Some(now) = level.game_time(&*host) else {
            return;
        };
        let mut cell = Cell::read(&nbt);
        let Some(remove) = cell.land(now) else {
            return;
        };
        if remove {
            level.remove_block(host, pos, false);
            return;
        }
        let writes = cell.writes();
        let handle = event.subject.with_view(|mut view| {
            for (name, tag) in writes {
                view.set_nbt(key(name), tag);
            }
            view.handle()
        });
        if let Some(handle) = handle {
            let _ = handle.set_changed(event.subject.host());
        }
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(Cell::read(event.entity.nbt()).update_fields())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POS: [i32; 3] = [4, 70, -2];
    const FLOWER: [i32; 3] = [0, 70, 0];

    #[test]
    fn a_fresh_cell_is_generation_zero_and_unbound() {
        let cell = Cell::read(&Compound::new());
        assert_eq!(cell, Cell::default());
        assert_eq!((cell.generation, cell.ticked), (0, false));
        assert_eq!((cell.flower, cell.valid), (UNBOUND, UNBOUND));
        assert_eq!(UNBOUND, [0, i32::MIN, 0]);
    }

    #[test]
    fn the_first_next_generation_claims_and_ticks_the_cell() {
        let mut cell = Cell::default();
        assert_eq!(cell.set_next(FLOWER, POS, 3, 100), Verdict::Keep);
        assert!(cell.ticked);
        assert_eq!((cell.flower, cell.valid), (FLOWER, POS));
        assert_eq!(cell.pending, Some(Pending { next: 3, due: 101 }));
        assert_eq!(cell.generation, 0);
    }

    #[test]
    fn claim_does_nothing_once_the_cell_has_ticked() {
        let mut cell = Cell::default();
        cell.claim(FLOWER, POS);
        assert!(!cell.ticked);
        assert_eq!((cell.flower, cell.valid), (FLOWER, POS));
        cell.ticked = true;
        cell.claim([9, 9, 9], [8, 8, 8]);
        assert_eq!((cell.flower, cell.valid), (FLOWER, POS));
    }

    #[test]
    fn a_ticked_cell_goes_when_moved_or_taken_by_another_flower() {
        let mut cell = Cell::default();
        cell.set_next(FLOWER, POS, 1, 0);
        assert_eq!(cell.set_next(FLOWER, POS, 2, 10), Verdict::Keep);
        assert_eq!(cell.set_next(FLOWER, [5, 70, -2], 2, 10), Verdict::Remove);
        assert_eq!(cell.set_next([1, 70, 0], POS, 2, 10), Verdict::Remove);
    }

    #[test]
    fn the_generation_lands_one_tick_later_and_not_before() {
        let mut cell = Cell::default();
        cell.set_next(FLOWER, POS, 7, 100);
        assert_eq!(cell.land(100), None);
        assert_eq!(cell.generation, 0);
        assert_eq!(cell.land(101), Some(false));
        assert_eq!(cell.generation, 7);
        assert_eq!(cell.pending, None);
        assert_eq!(cell.land(102), None);
    }

    #[test]
    fn a_dead_next_generation_removes_the_block() {
        let mut cell = Cell::default();
        cell.set_next(FLOWER, POS, DEAD, 5);
        assert_eq!(cell.land(6), Some(true));
        assert_eq!(cell.generation, DEAD);
    }

    #[test]
    fn the_last_request_in_a_tick_wins() {
        let mut cell = Cell::default();
        cell.set_next(FLOWER, POS, 4, 20);
        cell.set_next(FLOWER, POS, 9, 20);
        assert_eq!(cell.land(21), Some(false));
        assert_eq!(cell.generation, 9);
    }

    #[test]
    fn the_saved_cell_round_trips() {
        let mut cell = Cell::default();
        cell.set_next(FLOWER, POS, 12, 1_000_000_000_000);
        cell.generation = 5;
        assert_eq!(Cell::read(&cell.fields()), cell);
    }

    fn names(fields: &Compound) -> Vec<String> {
        let mut names: Vec<_> = [
            "generation",
            "ticked",
            "flowerX",
            "flowerY",
            "flowerZ",
            "validX",
            "validY",
            "validZ",
            "nextGeneration",
            "applyAt",
        ]
        .into_iter()
        .filter(|name| fields.contains_key(&key(name)))
        .map(str::to_owned)
        .collect();
        names.sort();
        assert_eq!(fields.len(), names.len(), "no other keys");
        names
    }

    #[test]
    fn an_unclaimed_cell_saves_only_generation_and_ticked() {
        assert_eq!(names(&Cell::default().fields()), ["generation", "ticked"]);
    }

    #[test]
    fn a_ticked_cell_saves_upstreams_keys() {
        let mut cell = Cell::default();
        cell.set_next(FLOWER, POS, 3, 0);
        cell.land(1);
        assert_eq!(
            names(&cell.fields()),
            [
                "flowerX",
                "flowerY",
                "flowerZ",
                "generation",
                "ticked",
                "validX",
                "validY",
                "validZ"
            ]
        );
    }

    #[test]
    fn clients_never_see_the_pending_generation() {
        let mut cell = Cell::default();
        cell.set_next(FLOWER, POS, 3, 0);
        let update = cell.update_fields();
        assert!(!update.contains_key(&key(KEY_NEXT)));
        assert!(!update.contains_key(&key(KEY_DUE)));
        assert!(update.contains_key(&key(KEY_GENERATION)));
    }

    #[test]
    fn writes_clear_the_pending_keys_once_landed() {
        let mut cell = Cell::default();
        cell.set_next(FLOWER, POS, 3, 0);
        cell.land(1);
        let writes = cell.writes();
        for name in [KEY_NEXT, KEY_DUE] {
            let (_, tag) = writes.iter().find(|(n, _)| *n == name).unwrap();
            assert!(tag.is_none(), "{name}");
        }
    }

    #[test]
    fn a_saved_cell_without_a_due_time_has_nothing_pending() {
        let nbt = compound(vec![(KEY_NEXT, Tag::Int(3))]);
        assert_eq!(Cell::read(&nbt).pending, None);
    }

    #[test]
    fn the_manifest_ships_the_block_item_loot_and_recipe() {
        let manifest = include_str!("../../content/s9-dandelifeon.toml");
        for needle in [
            "data/botania/sunrise/block/cell_block.json",
            "data/botania/loot_table/blocks/cell_block.json",
            "\"cell_block\"",
            "block.botania.cell_block",
            "minecraft:white_wool",
        ] {
            assert!(manifest.contains(needle), "{needle}");
        }
    }
}
