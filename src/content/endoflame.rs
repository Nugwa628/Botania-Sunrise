//! The endoflame (`EndoflameBlockEntity`): burns dropped fuel into mana and hands it to the nearest spreader.
use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockPart, Compound, EntityRef, Host,
    ItemEntityRef, ItemStack, LevelRef, Registrar, RegistrationContext, RemovalReason, ServerHost,
    Tag,
};

use crate::content::spreader;
use crate::mana::{ManaBlock, ManaReceiver};
use crate::module::BotaniaModule;
use crate::runtime::{self, ENDOFLAME_MAX_MANA, Endoflame, FuelSource, SPREADER_CAPACITY};
use crate::state::{self, KEY_MANA, non_negative, read_int, saturating_i32};

/// `BotaniaFlowerBlocks.ENDOFLAME`.
pub const ID: &str = "botania:endoflame";
const TYPE: &str = "endoflame";
const NAME: &str = "Endoflame";

/// Upstream's saved keys.
pub const KEY_BURN_TIME: &str = "burnTime";
pub const KEY_AGE: &str = "age";

pub static BLOCK: ManaBlock = ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt)));

#[must_use]
pub fn read(nbt: &Compound) -> Endoflame {
    Endoflame {
        mana: read_int(nbt, KEY_MANA).clamp(0, ENDOFLAME_MAX_MANA),
        burn_time: non_negative(read_int(nbt, KEY_BURN_TIME)),
        age: non_negative(read_int(nbt, KEY_AGE)),
    }
}

/// The fields [`read`] reads, in key order.
#[must_use]
pub fn fields(flower: &Endoflame) -> Vec<(&'static str, Tag)> {
    vec![
        (KEY_MANA, Tag::Int(flower.mana)),
        (KEY_BURN_TIME, Tag::Int(saturating_i32(flower.burn_time))),
        // The age only feeds a `% 2` gate; wrap it so a long-lived flower never saturates.
        (KEY_AGE, Tag::Int((flower.age % (1 << 30)) as i32)),
    ]
}

impl ManaReceiver for Endoflame {
    fn current_mana(&self) -> i32 {
        self.mana
    }

    fn capacity(&self) -> i32 {
        ENDOFLAME_MAX_MANA
    }

    fn receive(&mut self, mana: i32) -> i32 {
        let before = self.mana;
        self.mana = self.mana.saturating_add(mana).clamp(0, ENDOFLAME_MAX_MANA);
        self.mana - before
    }

    fn readout(&self, pos: [i32; 3], time: i64) -> String {
        format!(
            "{NAME} at {pos:?}: {}/{ENDOFLAME_MAX_MANA} mana, burn {} ticks, t={time}",
            self.mana, self.burn_time
        )
    }
}

pub struct EndoflameModule;

impl BotaniaModule for EndoflameModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let ty = r.block_entity_type(TYPE).blocks(&[ID]).build();
        let _ = r.block_entity_part(&ty, EndoflamePart);
    }
}

/// `EndoflameBlockEntity.tickFlower` plus `emptyManaIntoCollector`.
struct EndoflamePart;

#[mod_api::sunrise_part]
impl BlockPart for EndoflamePart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for EndoflamePart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, mut flower)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), read(view.nbt())))
        else {
            return;
        };
        let host = event.subject.host();
        // A flower with no room takes no fuel, so it does not even look for any.
        let mut fuel = if flower.room() > 0 {
            dropped_fuel(host, level, pos)
        } else {
            DroppedFuel::default()
        };
        flower.tick(&mut fuel);
        if let Some(item) = fuel.taken {
            consume_one(host, item);
        }
        if flower.mana > 0
            && let Some(collector) = nearest_spreader(host, level, pos)
            && let Some(mut target) = spreader_at(host, level, collector)
            && target.room() > 0
        {
            let moved = flower.empty_into(target.mana, SPREADER_CAPACITY);
            target.receive(moved);
            state::merge_data(host, level, collector, state::mana_field(target.mana));
        }
        state::write_back(event, fields(&flower));
    }
}

/// `ManaNetwork.getClosestCollector`: the nearest mana spreader within `LINK_RANGE` of `pos`.
fn nearest_spreader(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<[i32; 3]> {
    let range = runtime::FLOWER_LINK_RANGE;
    let mut found = Vec::new();
    for dx in -range..=range {
        for dy in -range..=range {
            for dz in -range..=range {
                let offset = [dx, dy, dz];
                if runtime::within_link_range(offset)
                    && spreader::BLOCK.is_at(host, level, state::add(pos, offset))
                {
                    found.push(offset);
                }
            }
        }
    }
    nearest_offset(found).map(|offset| state::add(pos, offset))
}

/// The nearest of `candidates` within the link range by squared distance; the first found wins a tie.
#[must_use]
pub fn nearest_offset(candidates: impl IntoIterator<Item = [i32; 3]>) -> Option<[i32; 3]> {
    let mut best: Option<(i32, [i32; 3])> = None;
    for offset in candidates {
        if !runtime::within_link_range(offset) {
            continue;
        }
        let squared: i32 = offset.iter().map(|d| d * d).sum();
        if best.is_none_or(|(best, _)| squared < best) {
            best = Some((squared, offset));
        }
    }
    best.map(|(_, offset)| offset)
}

/// A neighbouring spreader's mana, as its own tick would read it.
fn spreader_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<runtime::Spreader> {
    if !spreader::BLOCK.is_at(host, level, pos) {
        return None;
    }
    let nbt = host.block_entity(level, pos)?.data(host)?;
    Some(spreader::read(&nbt).spreader)
}

/// The dropped item the flower may burn: the first in its 7x7x7 box with a positive burn time.
#[derive(Default)]
struct DroppedFuel {
    burn_time: Option<u32>,
    item: Option<ItemEntityRef>,
    taken: Option<ItemEntityRef>,
}

impl FuelSource for DroppedFuel {
    fn peek(&self) -> Option<u32> {
        self.burn_time
    }

    fn take(&mut self) {
        self.taken = self.item;
    }
}

fn dropped_fuel(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> DroppedFuel {
    let range = runtime::ENDOFLAME_RANGE;
    let min = pos.map(|c| f64::from(c - range));
    let max = pos.map(|c| f64::from(c + range + 1));
    let mut entities: Vec<EntityRef> = Vec::new();
    let _ = level.visit_entities_in(host, min, max, &mut |entity| {
        entities.push(entity);
        std::ops::ControlFlow::Continue(())
    });
    for entity in entities {
        let Some(item) = host.item_entity(entity) else {
            continue;
        };
        let Some(stack) = item_stack(host, item) else {
            continue;
        };
        if let Some(burn_time) = burn_time_of(host, &stack) {
            return DroppedFuel {
                burn_time: Some(burn_time),
                item: Some(item),
                taken: None,
            };
        }
    }
    DroppedFuel::default()
}

fn item_stack(host: &dyn Host, item: ItemEntityRef) -> Option<ItemStack> {
    item.with_stack(host, |stack| stack.project()).flatten()
}

/// `EndoflameBlockEntity.getBurnTime`: a smelting burn time, no crafting remainder, not a spreader.
fn burn_time_of(host: &dyn Host, stack: &ItemStack) -> Option<u32> {
    if stack.count() == 0 || Some(stack.item()) == spreader::item() {
        return None;
    }
    if host.item_crafting_remainder(stack).is_some() {
        return None;
    }
    let burn = host.item_burn_time(stack.item())?;
    u32::try_from(burn).ok().filter(|burn| *burn > 0)
}

/// `EntityHelper.shrinkItem`: take one item; the last removes the entity (an empty stack write is refused).
fn consume_one(host: &mut dyn ServerHost, item: ItemEntityRef) {
    let Some(mut stack) = item_stack(&*host, item) else {
        return;
    };
    let count = stack.count();
    if count > 1 {
        if stack.set_count(count - 1).is_ok() {
            let _ = item.set_stack(host, Some(stack));
        }
    } else {
        let _ = item.entity().remove(host, RemovalReason::Discarded);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::compound;

    #[test]
    fn the_flower_round_trips_through_its_compound() {
        let flower = Endoflame {
            mana: 123,
            burn_time: 799,
            age: 41,
        };
        assert_eq!(read(&compound(fields(&flower))), flower);
    }

    #[test]
    fn the_nearest_spreader_wins_and_range_is_six() {
        assert_eq!(nearest_offset([[0, 0, 7]]), None);
        assert_eq!(nearest_offset([[0, 0, 6]]), Some([0, 0, 6]));
        assert_eq!(
            nearest_offset([[4, 0, 0], [0, 2, 1], [1, 2, 0]]),
            Some([0, 2, 1])
        );
    }

    #[test]
    fn a_huge_age_wraps_instead_of_saturating() {
        let flower = Endoflame {
            mana: 0,
            burn_time: 0,
            age: u32::MAX,
        };
        let back = read(&compound(fields(&flower)));
        assert_eq!(back.age % 2, flower.age % 2);
    }
}
