//! The six relics and the Dice of Fate (docs/slices/s10.md §5).
pub mod babylon_weapon;
pub mod items;
pub mod king_key;
pub mod loki_ring;
pub mod relic;
pub mod rings;

use mod_api::{
    ClientHost, InventoryTickEvent, ItemPart, Registrar, RegistrationContext, ServerHost,
    TooltipEvent,
};

use crate::module::BotaniaModule;

struct RelicBindingPart;

#[mod_api::sunrise_part]
impl ItemPart for RelicBindingPart {
    fn inventory_tick(&self, host: &mut dyn ServerHost, event: &mut InventoryTickEvent<'_>) {
        relic::tick_binding(host, event);
    }

    fn tooltip(&self, host: &dyn ClientHost, event: &mut TooltipEvent<'_, '_>) {
        let mut lines = Vec::new();
        relic::tooltip(host, event.stack, &mut lines);
        for line in lines {
            let _ = event.lines.push((line, u32::MAX));
        }
    }
}

pub struct RelicsModule;

impl BotaniaModule for RelicsModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        relic::register_keys(r);
        for id in relic::ALL_SOULBOUND {
            let key = r.item_key(id);
            r.item_part(key, RelicBindingPart);
        }
    }
}
