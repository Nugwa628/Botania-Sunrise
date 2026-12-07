//! The Petal Apothecary (`PetalApothecaryBlockEntity`): fluid, thrown items, crafting (s3.md §2; lane s3-apothecary).
use std::sync::OnceLock;

use mod_api::{
    self, AnalogOutputEvent, BlockEntityPart, BlockEntityUpdateTagEvent, BlockKey, BlockPart,
    BlockState, Compound, HasAnalogOutputEvent, Host, HostBlockStates, LevelHost, LevelRandomHost,
    LevelRef, Registrar, RegistrationContext, ServerHost, Tag,
};

use crate::module::BotaniaModule;
use crate::recipes::apothecary::MAX_INPUTS;
use crate::recipes::core::{INVENTORY_KEY, SLOT_KEY};
use crate::state::key;

/// `BotaniaBlocks.defaultAltar`, the block and its item.
pub const ID: &str = "botania:apothecary_default";
const TYPE: &str = "apothecary_default";
const NAME: &str = "Petal Apothecary";

/// The block-state property upstream's `PetalApothecaryBlock.FLUID` is.
pub const FLUID_PROPERTY: &str = "fluid";

/// `botania:altar_craft` (`BotaniaSounds.altarCraft`), played by the craft (`Apoth:279–289`).
pub const CRAFT_SOUND: &str = "botania:altar_craft";

static BLOCK: OnceLock<BlockKey> = OnceLock::new();

/// `PetalApothecary.State`, spelled as the `fluid` property's values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fluid {
    Empty,
    Water,
    Lava,
}

impl Fluid {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Water => "water",
            Self::Lava => "lava",
        }
    }

    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Empty, Self::Water, Self::Lava]
            .into_iter()
            .find(|fluid| fluid.name() == name)
    }

    /// The fluid a state of the apothecary holds; `None` for another block's state.
    #[must_use]
    pub fn of(host: &dyn Host, state: BlockState) -> Option<Self> {
        if Some(&state.block()) != BLOCK.get() {
            return None;
        }
        let states = host.block_states();
        state
            .property(&states, FLUID_PROPERTY)
            .ok()
            .flatten()
            .and_then(Self::parse)
    }

    /// `PetalApothecaryBlock.getAnalogOutputSignal` (`ApothBlock:226–231`).
    #[must_use]
    pub const fn comparator(self) -> i32 {
        if matches!(self, Self::Water) { 15 } else { 0 }
    }
}

/// The 16 one-item slots as saved (`Items`, each entry an item compound with a byte `Slot`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slots(pub [Option<Compound>; MAX_INPUTS]);

impl Slots {
    /// `ContainerHelper.loadAllItems`: entries out of range or without a compound are skipped.
    #[must_use]
    pub fn read(nbt: &Compound) -> Self {
        let mut slots = Self::default();
        let Some(Tag::List(entries)) = nbt.get(&key(INVENTORY_KEY)) else {
            return slots;
        };
        for entry in entries {
            let Tag::Compound(item) = entry else {
                continue;
            };
            let slot = match item.get(&key(SLOT_KEY)) {
                Some(Tag::Byte(slot)) => usize::try_from(*slot).ok(),
                _ => None,
            };
            if let Some(slot) = slot.filter(|slot| *slot < MAX_INPUTS) {
                let mut item = item.clone();
                item.remove(&key(SLOT_KEY));
                slots.0[slot] = Some(item);
            }
        }
        slots
    }

    /// `ContainerHelper.saveAllItems`: the filled slots, in order, each with its `Slot` byte.
    #[must_use]
    pub fn tag(&self) -> Tag {
        let entries = self
            .0
            .iter()
            .enumerate()
            .filter_map(|(slot, item)| {
                let mut item = item.clone()?;
                item.insert(key(SLOT_KEY), Tag::Byte(slot as i8));
                Some(Tag::Compound(item))
            })
            .collect();
        Tag::List(entries)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }

    /// Whether the last slot is taken: upstream then refuses any new item (`Apoth:135–152`).
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.0[MAX_INPUTS - 1].is_some()
    }

    /// The first empty slot, where a thrown item goes.
    #[must_use]
    pub fn first_empty(&self) -> Option<usize> {
        self.0.iter().position(Option::is_none)
    }

    /// The last filled slot, which an empty hand takes back (`InventoryHelper.withdrawFromInventory`).
    #[must_use]
    pub fn last_filled(&self) -> Option<usize> {
        self.0.iter().rposition(Option::is_some)
    }

    /// Each filled slot's item id, in slot order, for the readout.
    #[must_use]
    pub fn ids(&self) -> Vec<String> {
        self.0
            .iter()
            .flatten()
            .map(|item| match item.get(&key("id")) {
                Some(Tag::String(id)) => id.to_string_lossy(),
                _ => "?".to_owned(),
            })
            .collect()
    }
}

/// A thrown item as `collideEntityItem` sorts it (`Apoth:70–157`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thrown {
    /// A bucket that empties into an empty apothecary: water or lava; a container otherwise.
    FilledBucket(Fluid),
    /// Any other fluid container (`isFluidContainer`): never stored.
    Container,
    Other,
}

/// What one tick does with one thrown item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Fill with the bucket's fluid; the bucket becomes empty and flagged.
    Fill(Fluid),
    /// Lava: set the item on fire for 100 seconds.
    Ignite,
    /// Craft the matched recipe with this item as its reagent.
    Craft,
    /// Move one item into the first empty slot.
    Insert,
    Ignore,
}

/// `collideEntityItem`'s branches after the client, empty and dead checks; `craft` is whether a recipe matches the slots and this item is its reagent.
#[must_use]
pub fn decide(
    fluid: Fluid,
    thrown: Thrown,
    flagged: bool,
    slots: &Slots,
    craft: bool,
    last_reagent: bool,
) -> Decision {
    match fluid {
        Fluid::Empty => match thrown {
            Thrown::FilledBucket(with) => Decision::Fill(with),
            _ => Decision::Ignore,
        },
        Fluid::Lava => Decision::Ignite,
        Fluid::Water if craft => Decision::Craft,
        Fluid::Water => {
            if thrown != Thrown::Other || flagged || slots.is_full() || last_reagent {
                Decision::Ignore
            } else {
                Decision::Insert
            }
        }
    }
}

/// `/botania info`'s apothecary line (s3.md §9.1 item 2).
#[must_use]
pub fn readout_line(pos: [i32; 3], fluid: Fluid, slots: &Slots, time: i64) -> String {
    format!(
        "{NAME} at {pos:?}: fluid {}, items [{}], t={time}",
        fluid.name(),
        slots.ids().join(", ")
    )
}

/// The slots the renderer draws, sent to clients (`block_entity_update_tag`).
fn update_tag(nbt: &Compound) -> Compound {
    let mut out = Compound::new();
    out.insert(key(INVENTORY_KEY), Slots::read(nbt).tag());
    out
}

pub struct ApothecaryModule;

impl BotaniaModule for ApothecaryModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let block = r.block_key(ID);
        let _ = BLOCK.set(block);
        let ty = r.block_entity_type(TYPE).blocks(&[ID]).build();
        let _ = r.block_entity_part(&ty, ApothecaryPart);
        r.block_part(block, ApothecaryBlockPart);
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let fluid = Fluid::of(host, level.block_state(host, pos)?)?;
        let nbt = host.block_entity(level, pos)?.data(host)?;
        let time = level.game_time(host).unwrap_or(0);
        Some(readout_line(pos, fluid, &Slots::read(&nbt), time))
    }
}

/// The block entity: saves the slots and sends them to clients.
struct ApothecaryPart;

#[mod_api::sunrise_part]
impl BlockPart for ApothecaryPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for ApothecaryPart {
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(update_tag(event.entity.nbt()))
    }
}

/// `hasAnalogOutputSignal` / `getAnalogOutputSignal` (`ApothBlock:221–231`).
struct ApothecaryBlockPart;

#[mod_api::sunrise_part]
impl BlockPart for ApothecaryBlockPart {
    fn has_analog_output(&self, _: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {
        event.output = true;
    }

    fn analog_output(&self, level: &mut dyn LevelRandomHost, event: &mut AnalogOutputEvent) {
        let states = level.block_states();
        event.output = event
            .state
            .property(&states, FLUID_PROPERTY)
            .ok()
            .flatten()
            .and_then(Fluid::parse)
            .map_or(0, Fluid::comparator);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::compound;

    fn item(id: &str) -> Compound {
        compound(vec![("id", Tag::String(id.into())), ("count", Tag::Int(1))])
    }

    fn slots(ids: &[&str]) -> Slots {
        let mut slots = Slots::default();
        for (slot, id) in ids.iter().enumerate() {
            slots.0[slot] = Some(item(id));
        }
        slots
    }

    #[test]
    fn fluid_names_round_trip_and_only_water_signals() {
        for fluid in [Fluid::Empty, Fluid::Water, Fluid::Lava] {
            assert_eq!(Fluid::parse(fluid.name()), Some(fluid));
        }
        assert_eq!(Fluid::parse("milk"), None);
        assert_eq!(Fluid::Water.comparator(), 15);
        assert_eq!(Fluid::Lava.comparator(), 0);
        assert_eq!(Fluid::Empty.comparator(), 0);
    }

    #[test]
    fn slots_save_as_upstream_items_with_slot_bytes() {
        let mut saved = slots(&["botania:white_petal"]);
        saved.0[3] = Some(item("minecraft:wheat_seeds"));
        let nbt = compound(vec![(INVENTORY_KEY, saved.tag())]);
        let Some(Tag::List(entries)) = nbt.get(&key(INVENTORY_KEY)) else {
            panic!("Items list");
        };
        assert_eq!(entries.len(), 2);
        let Tag::Compound(second) = &entries[1] else {
            panic!("compound");
        };
        assert_eq!(second.get(&key(SLOT_KEY)), Some(&Tag::Byte(3)));
        assert_eq!(Slots::read(&nbt), saved);
        assert_eq!(Slots::read(&Compound::new()), Slots::default());
    }

    #[test]
    fn slots_out_of_range_are_dropped() {
        let mut bad = item("minecraft:dirt");
        bad.insert(key(SLOT_KEY), Tag::Byte(16));
        let nbt = compound(vec![(INVENTORY_KEY, Tag::List(vec![Tag::Compound(bad)]))]);
        assert!(Slots::read(&nbt).is_empty());
    }

    #[test]
    fn slot_helpers_find_first_empty_last_filled_and_full() {
        let some = slots(&["a:a", "b:b"]);
        assert_eq!(some.first_empty(), Some(2));
        assert_eq!(some.last_filled(), Some(1));
        assert!(!some.is_full());
        let full = slots(&["a:a"; MAX_INPUTS]);
        assert!(full.is_full());
        assert_eq!(full.first_empty(), None);
        assert_eq!(Slots::default().last_filled(), None);
    }

    #[test]
    fn scenario_e_a_water_bucket_fills_an_empty_apothecary() {
        let empty = Slots::default();
        let water = Thrown::FilledBucket(Fluid::Water);
        assert_eq!(
            decide(Fluid::Empty, water, false, &empty, false, false),
            Decision::Fill(Fluid::Water)
        );
        let lava = Thrown::FilledBucket(Fluid::Lava);
        assert_eq!(
            decide(Fluid::Empty, lava, false, &empty, false, false),
            Decision::Fill(Fluid::Lava)
        );
        assert_eq!(
            decide(Fluid::Empty, Thrown::Other, false, &empty, false, false),
            Decision::Ignore
        );
        // A flagged bucket still fills: only the insert step skips flagged items (s3.md §2.2).
        assert_eq!(
            decide(Fluid::Empty, water, true, &empty, false, false),
            Decision::Fill(Fluid::Water)
        );
    }

    #[test]
    fn scenario_h_lava_ignites_whatever_lands() {
        assert_eq!(
            decide(
                Fluid::Lava,
                Thrown::Other,
                false,
                &Slots::default(),
                false,
                false
            ),
            Decision::Ignite
        );
        assert_eq!(
            decide(
                Fluid::Lava,
                Thrown::Container,
                true,
                &Slots::default(),
                true,
                false
            ),
            Decision::Ignite
        );
    }

    #[test]
    fn scenarios_f_and_g_water_crafts_on_the_reagent_else_stores() {
        let petals = slots(&["botania:white_petal"; 4]);
        assert_eq!(
            decide(Fluid::Water, Thrown::Other, false, &petals, true, false),
            Decision::Craft
        );
        assert_eq!(
            decide(Fluid::Water, Thrown::Other, false, &petals, false, false),
            Decision::Insert
        );
    }

    #[test]
    fn water_refuses_containers_flagged_items_a_full_bowl_and_the_last_reagent() {
        let some = slots(&["a:a"]);
        let full = slots(&["a:a"; MAX_INPUTS]);
        assert_eq!(
            decide(Fluid::Water, Thrown::Container, false, &some, false, false),
            Decision::Ignore
        );
        assert_eq!(
            decide(
                Fluid::Water,
                Thrown::FilledBucket(Fluid::Water),
                false,
                &some,
                false,
                false
            ),
            Decision::Ignore
        );
        assert_eq!(
            decide(Fluid::Water, Thrown::Other, true, &some, false, false),
            Decision::Ignore
        );
        assert_eq!(
            decide(Fluid::Water, Thrown::Other, false, &full, false, false),
            Decision::Ignore
        );
        assert_eq!(
            decide(Fluid::Water, Thrown::Other, false, &some, false, true),
            Decision::Ignore
        );
    }

    #[test]
    fn readout_names_fluid_and_items_in_slot_order() {
        let saved = slots(&["botania:white_petal", "minecraft:wheat_seeds"]);
        assert_eq!(
            readout_line([1, -2, 3], Fluid::Water, &saved, 40),
            "Petal Apothecary at [1, -2, 3]: fluid water, items [botania:white_petal, minecraft:wheat_seeds], t=40"
        );
        assert_eq!(
            readout_line([0, 64, 0], Fluid::Empty, &Slots::default(), 0),
            "Petal Apothecary at [0, 64, 0]: fluid empty, items [], t=0"
        );
    }
}
