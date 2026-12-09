//! The endoflame (`EndoflameBlockEntity`): burns dropped fuel into mana and hands it to the spreader it is bound to.
use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockPart, ClientHost,
    Compound, DrawContext, EntityRef, Host, ItemEntityRef, ItemStack, LevelRef, Registrar,
    RegistrationContext, RemovalReason, ServerHost, Tag,
};

use crate::client::hud::WandHudBlock;
use crate::content::flowers::{self, Bindable, GeneratingFlower};
use crate::content::spreader;
use crate::content::wand::BindableBlock;
use crate::mana::{ManaBlock, ManaReceiver, hud};
use crate::module::BotaniaModule;
use crate::runtime::{self, ENDOFLAME_MAX_MANA, Endoflame, FuelSource};
use crate::state::{self, compound, non_negative, read_int, saturating_i32};

/// `BotaniaFlowerBlocks.ENDOFLAME`.
pub const ID: &str = "botania:endoflame";
const FLOATING_ID: &str = "botania:floating_endoflame";
const TYPE: &str = "endoflame";
const NAME: &str = "Endoflame";

/// Upstream's saved key.
pub const KEY_BURN_TIME: &str = "burnTime";

/// `EndoflameBlockEntity.getColor`.
const HUD_COLOUR: u32 = 0x78_5000;

static FLOATING_BLOCK: ManaBlock = ManaBlock::new(FLOATING_ID, NAME, |nbt| Box::new(read(nbt)));
pub static BLOCK: ManaBlock =
    ManaBlock::new(ID, NAME, |nbt| Box::new(read(nbt))).with_sibling(&FLOATING_BLOCK);

/// A saved endoflame: the generating-flower base and its burn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SavedEndoflame {
    pub flower: GeneratingFlower,
    pub burn_time: u32,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedEndoflame {
    SavedEndoflame {
        flower: GeneratingFlower::read(nbt, ENDOFLAME_MAX_MANA),
        burn_time: non_negative(read_int(nbt, KEY_BURN_TIME)),
    }
}

/// The fields [`read`] reads, in key order.
#[must_use]
pub fn fields(saved: &SavedEndoflame) -> Vec<(&'static str, Tag)> {
    let mut fields = saved.flower.fields();
    fields.push((KEY_BURN_TIME, Tag::Int(saturating_i32(saved.burn_time))));
    fields
}

impl SavedEndoflame {
    /// One server tick (`Special:143–144`, `Bindable:66–82`, `Gen:77–84`, then `tickFlower`'s burn); answers whether to sync.
    fn tick(&mut self, host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
        let mut sync = self.flower.tick_binding(&*host, level, pos);
        sync |= self.flower.empty_into_collector(host, level) > 0;
        let mut burn = Endoflame {
            mana: self.flower.mana,
            burn_time: self.burn_time,
            age: self.flower.ticks_existed,
        };
        let mut fuel = if burn.room() > 0 {
            dropped_fuel(&*host, level, pos)
        } else {
            DroppedFuel::default()
        };
        let tick = burn.tick(&mut fuel);
        if let Some(item) = fuel.taken {
            consume_one(host, item);
        }
        self.flower.mana = burn.mana;
        self.burn_time = burn.burn_time;
        sync || tick.taken > 0
    }
}

impl ManaReceiver for SavedEndoflame {
    fn current_mana(&self) -> i32 {
        self.flower.mana
    }

    fn capacity(&self) -> i32 {
        ENDOFLAME_MAX_MANA
    }

    fn receive(&mut self, mana: i32) -> i32 {
        let before = self.flower.mana;
        self.flower.mana = self
            .flower
            .mana
            .saturating_add(mana)
            .clamp(0, ENDOFLAME_MAX_MANA);
        self.flower.mana - before
    }

    fn readout(&self, pos: [i32; 3], time: i64) -> String {
        let binding = self
            .flower
            .binding()
            .map_or_else(|| "none".to_owned(), |at| format!("{at:?}"));
        format!(
            "{NAME} at {pos:?}: {}/{ENDOFLAME_MAX_MANA} mana, burn {} ticks, binding {binding}, t={time}",
            self.flower.mana, self.burn_time
        )
    }
}

pub struct EndoflameModule;

impl BotaniaModule for EndoflameModule {
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        Some(&BLOCK)
    }

    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&EndoflameWand)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&EndoflameWand)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        BLOCK.register(r);
        let ty = r.block_entity_type(TYPE).blocks(&[ID, FLOATING_ID]).build();
        let _ = r.block_entity_part(&ty, EndoflamePart);
    }
}

/// The endoflame's wand side: `BindableSpecialFlowerBlockEntity` and its `BindableFlowerWandHud`.
struct EndoflameWand;

impl BindableBlock for EndoflameWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCK.is_at(host, level, pos)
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
        flowers::bind_to(host, level, pos, flowers::BindTarget::Collector, target)
    }
}

impl WandHudBlock for EndoflameWand {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        BLOCK.is_at(host, level, pos)
    }

    /// `BindableFlowerWandHud.renderHUD` (`Bindable:210–220`): its box, then the complex mana HUD with the spreader icon.
    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        if data.get(&state::key(state::KEY_MANA)).is_none() {
            return;
        }
        let saved = read(data);
        let name = hud::block_name(ID);
        let [cx, cy] = hud::centre(draw);
        let left = (102.max(hud::width(draw, &name)) + 4) / 2;
        hud::hud_box(draw, [cx - left, cy + 8, cx + left + 20, cy + 30]);
        let valid = saved
            .flower
            .binding()
            .is_some_and(|at| flowers::would_be_valid(host, level, pos, saved.flower.target(), at));
        hud::complex_mana_hud(
            draw,
            HUD_COLOUR,
            saved.flower.mana,
            ENDOFLAME_MAX_MANA,
            &name,
            spreader::item(),
            valid,
        );
    }
}

/// `SpecialFlowerBlockEntity.commonTick` for the endoflame: tick, bind, transfer, burn.
struct EndoflamePart;

#[mod_api::sunrise_part]
impl BlockPart for EndoflamePart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for EndoflamePart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, mut saved)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), read(view.nbt())))
        else {
            return;
        };
        let sync = saved.tick(event.subject.host(), level, pos);
        state::write_back(event, fields(&saved));
        if sync && let Some(handle) = event.subject.with_view(|view| view.handle()) {
            let _ = handle.sync(event.subject.host());
        }
    }

    /// `writeToPacketNBT`: mana, `ticksExisted`, `binding` and `burnTime`, for the wand HUD.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let saved = read(event.entity.nbt());
        let mut out = saved.flower.update_fields();
        out.push((KEY_BURN_TIME, Tag::Int(saturating_i32(saved.burn_time))));
        Some(crate::content::flowers::floating::with_floating(
            event.entity.nbt(),
            compound(out),
        ))
    }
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
    use crate::content::flowers::{KEY_BINDING, KEY_TICKS_EXISTED};
    use crate::state::{KEY_MANA, key};

    fn saved(binding: Option<[i32; 3]>, ticks_existed: u32) -> SavedEndoflame {
        SavedEndoflame {
            flower: GeneratingFlower {
                mana: 123,
                max_mana: ENDOFLAME_MAX_MANA,
                binding,
                ticks_existed,
            },
            burn_time: 799,
        }
    }

    #[test]
    fn the_flower_and_its_binding_round_trip_through_its_compound() {
        for flower in [
            saved(Some([-30_000_000, -64, 29_999_999]), 41),
            saved(None, 0),
        ] {
            assert_eq!(read(&compound(fields(&flower))), flower);
        }
        let nbt = compound(fields(&saved(Some([1, 2, 3]), 5)));
        let Some(Tag::Compound(pos)) = nbt.get(&key(KEY_BINDING)) else {
            panic!("binding is not {{X, Y, Z}}");
        };
        assert_eq!(pos.get(&key("Y")), Some(&Tag::Int(2)));
    }

    #[test]
    fn an_int_array_binding_reads_and_a_short_one_does_not() {
        let mut nbt = compound(vec![(KEY_BINDING, Tag::IntArray(vec![4, 65, -2]))]);
        assert_eq!(read(&nbt).flower.binding, Some([4, 65, -2]));
        nbt.insert(key(KEY_BINDING), Tag::IntArray(vec![4, 65]));
        assert_eq!(read(&nbt).flower.binding, None);
    }

    #[test]
    fn a_slice_one_flower_loads_unbound_at_tick_zero() {
        let old = compound(vec![
            (KEY_MANA, Tag::Int(12)),
            ("age", Tag::Int(7)),
            (KEY_BURN_TIME, Tag::Int(800)),
        ]);
        let flower = read(&old).flower;
        assert_eq!((flower.ticks_existed, flower.binding), (0, None));
        assert!(compound(fields(&read(&old))).get(&key("age")).is_none());
    }

    #[test]
    fn ticks_existed_keeps_javas_int_bits() {
        let flower = saved(None, u32::MAX);
        let nbt = compound(fields(&flower));
        assert_eq!(nbt.get(&key(KEY_TICKS_EXISTED)), Some(&Tag::Int(-1)));
        assert_eq!(read(&nbt).flower.ticks_existed, u32::MAX);
    }

    #[test]
    fn the_update_tag_clears_a_binding_on_the_client() {
        let fields = saved(None, 3).flower.update_fields();
        assert!(fields.contains(&(KEY_BINDING, Tag::Compound(Compound::new()))));
        let mut client = compound(vec![(KEY_BINDING, flowers::pos_tag([1, 2, 3]))]);
        for (name, tag) in fields {
            client.insert(key(name), tag);
        }
        assert_eq!(read(&client).flower.binding, None);
    }
}
