//! Jaded Amaranthus (`JadedAmaranthusBlockEntity`; s5.md §3), and the block side the lane's three flowers share.
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockKey, BlockPart,
    BlockState, BlockUpdateFlags, ClientHost, Compound, DrawContext, Host, HostBlockStates,
    ItemKey, LevelRef, Registrar, RegistrationContext, ServerHost, Tag,
};

use crate::client::hud::WandHudBlock;
use crate::content::flowers::{
    self, Bindable, FunctionalFlower, KEY_BINDING, KEY_TICKS_EXISTED, flower_readout,
};
use crate::content::wand::BindableBlock;
use crate::content::{petals, pool};
use crate::mana::hud;
use crate::module::BotaniaModule;
use crate::state::{KEY_MANA, compound, key};

/// `BotaniaFlowerBlocks.JADED_AMARANTHUS`.
pub const ID: &str = "botania:jaded_amaranthus";
const NAME: &str = "Jaded Amaranthus";
const COLOUR: u32 = 0x96_1283;
const MAX_MANA: i32 = 100;
const COST: i32 = 100;
const PERIOD: i32 = 30;
const RANGE: i32 = 4;
/// `Jaded:47–66`: the column is walked from five above the flower through eight cells.
const TOP: i32 = 5;
const CELLS: i32 = 8;

static BLOCK: FunctionalBlock = FunctionalBlock::new(ID, NAME, COLOUR, MAX_MANA, true, bloom);

/// A functional flower's own `tickFlower`, run after the base; answers whether to sync.
type Act = fn(&mut FunctionalFlower, &mut dyn ServerHost, LevelRef, [i32; 3]) -> bool;

/// One functional flower block: its tick, saved data, `/botania info` line, wand binding and wand HUD.
pub(super) struct FunctionalBlock {
    id: &'static str,
    name: &'static str,
    colour: u32,
    max_mana: i32,
    accepts_redstone: bool,
    act: Act,
    key: OnceLock<BlockKey>,
    pool_item: OnceLock<ItemKey>,
}

impl FunctionalBlock {
    pub(super) const fn new(
        id: &'static str,
        name: &'static str,
        colour: u32,
        max_mana: i32,
        accepts_redstone: bool,
        act: Act,
    ) -> Self {
        Self {
            id,
            name,
            colour,
            max_mana,
            accepts_redstone,
            act,
            key: OnceLock::new(),
            pool_item: OnceLock::new(),
        }
    }

    pub(super) fn register(&'static self, r: &mut dyn Registrar) {
        let _ = self.key.set(r.block_key(self.id));
        let _ = self.pool_item.set(r.item_key(pool::ID));
        let path = self.id.split_once(':').map_or(self.id, |(_, path)| path);
        let ty = r.block_entity_type(path).blocks(&[self.id]).build();
        let _ = r.block_entity_part(&ty, FunctionalPart(self));
    }

    fn holds(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        level
            .block(host, pos)
            .is_some_and(|found| self.key.get() == Some(&found))
    }

    /// The `/botania info` line, with the signal the next tick will read.
    pub(super) fn readout(
        &self,
        host: &dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
    ) -> Option<String> {
        if !self.holds(host, level, pos) {
            return None;
        }
        let nbt = host.block_entity(level, pos)?.data(host)?;
        let mut flower = FunctionalFlower::read(&nbt, self.max_mana);
        if self.accepts_redstone {
            flower.redstone_signal = level.best_neighbor_signal(host, pos).unwrap_or(0);
        }
        Some(self.line(&flower, pos, level.game_time(host).unwrap_or(0)))
    }

    pub(super) fn line(&self, flower: &FunctionalFlower, pos: [i32; 3], time: i64) -> String {
        flower_readout(
            self.name,
            pos,
            flower.mana,
            self.max_mana,
            flower.binding,
            &format!("redstone {}", flower.redstone_signal),
            time,
        )
    }
}

impl BindableBlock for FunctionalBlock {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        self.holds(host, level, pos)
    }

    /// `Bindable:140`: always.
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
        flowers::bind_to(host, level, pos, flowers::BindTarget::Pool, target)
    }
}

impl WandHudBlock for FunctionalBlock {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        self.holds(host, level, pos)
    }

    /// `BindableFlowerWandHud.renderHUD` with the mana pool as the icon (`Func:113`).
    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        if data.get(&key(KEY_MANA)).is_none() {
            return;
        }
        let flower = FunctionalFlower::read(data, self.max_mana);
        let name = hud::block_name(self.id);
        let [cx, cy] = hud::centre(draw);
        let left = (102.max(hud::width(draw, &name)) + 4) / 2;
        hud::hud_box(draw, [cx - left, cy + 8, cx + left + 20, cy + 30]);
        let valid = flower
            .binding
            .is_some_and(|at| flowers::would_be_valid(host, level, pos, flower.target(), at));
        hud::complex_mana_hud(
            draw,
            self.colour,
            flower.mana,
            self.max_mana,
            &name,
            self.pool_item.get().copied(),
            valid,
        );
    }
}

/// Every key [`FunctionalFlower::write`] owns, `None` for one the flower no longer holds.
fn saved(flower: &FunctionalFlower) -> [(&'static str, Option<Tag>); 3] {
    let mut nbt = Compound::new();
    flower.write(&mut nbt);
    [KEY_MANA, KEY_TICKS_EXISTED, KEY_BINDING].map(|name| (name, nbt.get(&key(name)).cloned()))
}

struct FunctionalPart(&'static FunctionalBlock);

#[mod_api::sunrise_part]
impl BlockPart for FunctionalPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for FunctionalPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let block = self.0;
        let Some((level, pos, mut flower)) = event.subject.with_view(|view| {
            let flower = FunctionalFlower::read(view.nbt(), block.max_mana);
            (view.level(), view.position(), flower)
        }) else {
            return;
        };
        let host = event.subject.host();
        let mut sync = flower.tick_base(host, level, pos, block.accepts_redstone);
        sync |= (block.act)(&mut flower, host, level, pos);
        let Some((handle, changed)) = event.subject.with_view(|mut view| {
            let mut changed = false;
            for (name, tag) in saved(&flower) {
                changed |= view.set_nbt(key(name), tag);
            }
            (view.handle(), changed)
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

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let flower = FunctionalFlower::read(event.entity.nbt(), self.0.max_mana);
        Some(compound(flower.update_fields()))
    }
}

pub struct JadedAmaranthusModule;

impl BotaniaModule for JadedAmaranthusModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&BLOCK)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&BLOCK)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        BLOCK.readout(host, level, pos)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
    }
}

/// `Jaded:37–40`.
fn ready(flower: &FunctionalFlower) -> bool {
    flower.redstone_signal <= 0
        && flower.ticks_existed.cast_signed() % PERIOD == 0
        && flower.mana >= COST
}

/// What the column walk asks of the level; `None` from `roll` ends the walk.
trait Garden {
    /// `level.random.nextInt(bound)`.
    fn roll(&mut self, bound: i32) -> Option<i32>;

    /// Whether `cell` is air and the mystical flower of `colour` survives there.
    fn takes(&mut self, cell: [i32; 3], colour: usize) -> bool;
}

/// `Jaded:41–66`: a random column, then the first cell from the top that takes a freshly rolled colour.
fn find_bloom(origin: [i32; 3], garden: &mut dyn Garden) -> Option<([i32; 3], usize)> {
    let x = origin[0] - RANGE + garden.roll(2 * RANGE + 1)?;
    let z = origin[2] - RANGE + garden.roll(2 * RANGE + 1)?;
    for down in 0..CELLS {
        let cell = [x, origin[1] + TOP - down, z];
        let colour = usize::try_from(garden.roll(petals::COLOURS.len() as i32)?).ok()?;
        if garden.takes(cell, colour) {
            return Some((cell, colour));
        }
    }
    None
}

fn mystical_flower_state(host: &dyn ServerHost, colour: usize) -> Option<BlockState> {
    host.block_state_id(&petals::mystical_flower(petals::COLOURS.get(colour)?))
}

struct LevelGarden<'a> {
    host: &'a mut dyn ServerHost,
    level: LevelRef,
}

impl Garden for LevelGarden<'_> {
    fn roll(&mut self, bound: i32) -> Option<i32> {
        self.level
            .with_random(self.host, |random| random.next_int_bound(bound))
    }

    fn takes(&mut self, cell: [i32; 3], colour: usize) -> bool {
        let host = &*self.host;
        let air = self
            .level
            .block_state(host, cell)
            .is_some_and(|found| host.block_states().is_air(found) == Some(true));
        air && mystical_flower_state(host, colour)
            .is_some_and(|state| self.level.can_survive(host, cell, state) == Ok(true))
    }
}

/// `JadedAmaranthusBlockEntity.tickFlower`.
fn bloom(
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    if !ready(flower) {
        return false;
    }
    let Some((cell, colour)) = find_bloom(pos, &mut LevelGarden { host, level }) else {
        return false;
    };
    let Some(state) = mystical_flower_state(host, colour) else {
        return false;
    };
    let _ = level.block_break_effect(host, cell, state);
    if level.set_block(host, cell, state, BlockUpdateFlags::from_bits_retain(3)) != Ok(true) {
        return false;
    }
    flower.add_mana(-COST);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flower(mana: i32, ticks_existed: u32, redstone_signal: i32) -> FunctionalFlower {
        FunctionalFlower {
            mana,
            max_mana: MAX_MANA,
            binding: None,
            ticks_existed,
            redstone_signal,
        }
    }

    /// Rolls from a script, takes one cell, and records what was asked.
    struct Script {
        rolls: Vec<i32>,
        takes: Option<[i32; 3]>,
        bounds: Vec<i32>,
        asked: Vec<([i32; 3], usize)>,
    }

    impl Script {
        fn new(rolls: Vec<i32>, takes: Option<[i32; 3]>) -> Self {
            Self {
                rolls,
                takes,
                bounds: Vec::new(),
                asked: Vec::new(),
            }
        }
    }

    impl Garden for Script {
        fn roll(&mut self, bound: i32) -> Option<i32> {
            self.bounds.push(bound);
            (!self.rolls.is_empty()).then(|| self.rolls.remove(0))
        }

        fn takes(&mut self, cell: [i32; 3], colour: usize) -> bool {
            self.asked.push((cell, colour));
            self.takes == Some(cell)
        }
    }

    #[test]
    fn it_blooms_every_thirty_ticks_with_a_full_buffer_and_no_signal() {
        assert!(ready(&flower(100, 30, 0)));
        assert!(ready(&flower(100, 60, 0)));
        assert!(!ready(&flower(99, 30, 0)));
        assert!(!ready(&flower(100, 29, 0)));
        assert!(!ready(&flower(100, 31, 0)));
        assert!(!ready(&flower(100, 30, 1)));
    }

    #[test]
    fn the_column_is_walked_from_five_above_to_two_below_with_a_new_colour_each_cell() {
        let mut rolls = vec![0, 8];
        rolls.extend(0..8);
        let mut script = Script::new(rolls, None);
        assert_eq!(find_bloom([10, 64, -3], &mut script), None);
        assert_eq!(script.bounds, [9, 9, 16, 16, 16, 16, 16, 16, 16, 16]);
        let expected: Vec<_> = (0..8usize).map(|i| ([6, 69 - i as i32, 1], i)).collect();
        assert_eq!(script.asked, expected);
    }

    #[test]
    fn the_first_cell_that_takes_the_flower_ends_the_walk() {
        let mut script = Script::new(vec![4, 4, 3, 15, 7], Some([0, 68, 0]));
        assert_eq!(find_bloom([0, 64, 0], &mut script), Some(([0, 68, 0], 15)));
        assert_eq!(script.asked, [([0, 69, 0], 3), ([0, 68, 0], 15)]);
        assert_eq!(script.rolls, [7]);
    }

    #[test]
    fn a_level_with_no_random_places_nothing() {
        let mut script = Script::new(vec![4], Some([0, 69, 0]));
        assert_eq!(find_bloom([0, 64, 0], &mut script), None);
        assert!(script.asked.is_empty());
    }

    #[test]
    fn the_readout_has_the_slice_five_format() {
        let mut saved = flower(40, 7, 12);
        assert_eq!(
            BLOCK.line(&saved, [1, 64, -3], 99),
            "Jaded Amaranthus at [1, 64, -3]: 40/100 mana, binding none, redstone 12, t=99"
        );
        saved.binding = Some([4, 64, -3]);
        saved.redstone_signal = 0;
        assert_eq!(
            BLOCK.line(&saved, [1, 64, -3], 100),
            "Jaded Amaranthus at [1, 64, -3]: 40/100 mana, binding [4, 64, -3], redstone 0, t=100"
        );
    }

    #[test]
    fn a_lost_binding_is_removed_from_the_saved_data() {
        let mut live = flower(40, 7, 12);
        live.binding = Some([2, 64, -5]);
        let writes = saved(&live);
        assert_eq!(writes[0], (KEY_MANA, Some(Tag::Int(40))));
        assert_eq!(writes[1], (KEY_TICKS_EXISTED, Some(Tag::Int(7))));
        assert_eq!(
            writes[2],
            (KEY_BINDING, Some(flowers::pos_tag([2, 64, -5])))
        );
        live.binding = None;
        assert_eq!(saved(&live)[2], (KEY_BINDING, None));
    }
}
