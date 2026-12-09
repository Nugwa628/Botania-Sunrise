//! Labellia (`LabelliaBlockEntity`): names the mobs and items around it from a name tag dropped on it (s9.md §3.8; lane s9-items).
use std::sync::OnceLock;

use mod_api::{
    EntityRef, ItemEntityRef, ItemKey, LevelRef, ParticleKey, ParticleOptions, Registrar,
    RegistrationContext, ServerHost, SoundSource, Text,
};

use super::exoflame::Variants;
use super::hopperhock::shared;
use crate::client::hud::WandHudBlock;
use crate::content::flowers::FunctionalFlower;
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;

/// `BotaniaFlowerBlocks.LABELLIA`.
pub const ID: &str = "botania:labellia";
const FLOWER: &str = "labellia";
const NAME: &str = "Labellia";
const FLOATING_NAME: &str = "Floating Labellia";
/// `LabelliaBlockEntity.getColor`.
const COLOUR: u32 = 0xFF_EE83;
/// `LabelliaBlockEntity.getMaxMana`.
const MAX_MANA: i32 = 6000;
/// One tag costs this once, however many entities it names (`Label:129`).
const COST: i32 = 500;
/// `RENAME_RANGE`: the box is `pos ± 2` across, one block tall (`Label:75–76`). The pickup range is the flower's own block.
const RENAME_RANGE: i32 = 2;
const NAME_TAG: &str = "minecraft:name_tag";
/// `ParticleTypes.INSTANT_EFFECT`, three per renamed item.
const PARTICLE: &str = "minecraft:instant_effect";
const PARTICLES: i32 = 3;
/// `BotaniaSounds.labellia`.
const SOUND: &str = "botania:labellia";

static BLOCKS: Variants = Variants::new(
    FLOWER,
    [NAME, FLOATING_NAME],
    COLOUR,
    MAX_MANA,
    true,
    rename,
);
static NAME_TAG_ITEM: OnceLock<ItemKey> = OnceLock::new();
static PARTICLE_KEY: OnceLock<ParticleKey> = OnceLock::new();

pub struct LabelliaModule;

impl BotaniaModule for LabelliaModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&BLOCKS)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&BLOCKS)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        BLOCKS.readout(host, level, pos)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = NAME_TAG_ITEM.set(r.item_key(NAME_TAG));
        let _ = PARTICLE_KEY.set(r.particle_key(PARTICLE));
        BLOCKS.register(r);
    }
}

/// The tag's pickup box: the flower's own block, `[pos, pos + 1)`.
fn pickup_box(pos: [i32; 3]) -> ([f64; 3], [f64; 3]) {
    (pos.map(f64::from), pos.map(|c| f64::from(c + 1)))
}

/// The renaming box (`Label:75–76`): `pos - 2 … pos + 3` on x and z, but only `[y, y + 1)` up and down.
fn rename_box([x, y, z]: [i32; 3]) -> ([f64; 3], [f64; 3]) {
    (
        [x - RENAME_RANGE, y, z - RENAME_RANGE].map(f64::from),
        [x + RENAME_RANGE + 1, y + 1, z + RENAME_RANGE + 1].map(f64::from),
    )
}

/// Whether `current` is not already `name` (`Component.equals`, with no name at all counting as different).
fn needs_name(current: Option<&Text>, name: &Text) -> bool {
    current != Some(name)
}

/// The custom name of the name tag `item` holds, when it is one a flower may use.
fn tag_name(host: &dyn ServerHost, item: ItemEntityRef) -> Option<Text> {
    let stack = shared::item_stack(host, item)?;
    if NAME_TAG_ITEM.get() != Some(&stack.item()) {
        return None;
    }
    stack.custom_name(host).ok().flatten()
}

fn entities_in(
    host: &mut dyn ServerHost,
    level: LevelRef,
    (min, max): ([f64; 3], [f64; 3]),
) -> Vec<EntityRef> {
    let mut found = Vec::new();
    let _ = level.visit_entities_in(&*host, min, max, &mut |entity| {
        found.push(entity);
        std::ops::ControlFlow::Continue(())
    });
    found
}

/// The living non-players in the box that do not already carry `name`.
fn unnamed_mobs(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    name: &Text,
) -> Vec<EntityRef> {
    let found = entities_in(host, level, rename_box(pos));
    found
        .into_iter()
        .filter(|entity| {
            entity.is_alive(&*host) == Some(true)
                && host
                    .living(*entity)
                    .is_some_and(|living| living.player(&*host).is_none())
                && needs_name(entity.custom_name(&*host).ok().flatten().as_ref(), name)
        })
        .collect()
}

/// The other items in the box that can be touched and do not already carry `name`.
fn unnamed_items(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    tag: ItemEntityRef,
    name: &Text,
    delay: i32,
) -> Vec<ItemEntityRef> {
    let (min, max) = rename_box(pos);
    shared::item_entities_in(host, level, min, max)
        .into_iter()
        .filter(|item| {
            item.entity() != tag.entity()
                && shared::can_interact(&*host, *item, delay)
                && shared::item_stack(&*host, *item).is_some_and(|stack| {
                    needs_name(stack.custom_name(&*host).ok().flatten().as_ref(), name)
                })
        })
        .collect()
}

/// `LabelliaBlockEntity.tickFlower` (`Label:56–132`): the first name tag on the flower with something to name is spent on all of it.
fn rename(
    flower: &mut FunctionalFlower,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    if flower.redstone_signal > 0 || flower.mana < COST {
        return false;
    }
    let delay = shared::modulated_delay(&*host, level, pos);
    let (min, max) = pickup_box(pos);
    for tag in shared::item_entities_in(host, level, min, max) {
        if !shared::can_interact(&*host, tag, delay) {
            continue;
        }
        let Some(name) = tag_name(host, tag) else {
            continue;
        };
        let mobs = unnamed_mobs(host, level, pos, &name);
        let items = unnamed_items(host, level, pos, tag, &name, delay);
        if mobs.is_empty() && items.is_empty() {
            continue;
        }
        for mob in mobs {
            name_mob(host, mob, &name);
        }
        for item in items {
            name_item(host, level, item, &name);
        }
        flower.add_mana(-COST);
        shared::take_from_item(host, tag, 1);
        let at = pos.map(|c| f64::from(c) + 0.5);
        level.play_sound(host, SOUND, at, SoundSource::Blocks, 1.0, 1.0, None);
        return true;
    }
    false
}

/// `setCustomName`, and a mob stays loaded once named (`setPersistenceRequired`).
fn name_mob(host: &mut dyn ServerHost, entity: EntityRef, name: &Text) {
    let _ = entity.set_custom_name(host, Some(name.clone()));
    if let Some(mob) = host.mob(entity) {
        mob.set_persistence_required(host);
    }
}

/// `setHoverName`, `EntityHelper.syncItem`, then three sparkles at the item.
fn name_item(host: &mut dyn ServerHost, level: LevelRef, item: ItemEntityRef, name: &Text) {
    let Some(mut stack) = shared::item_stack(&*host, item) else {
        return;
    };
    if stack.set_custom_name(&*host, Some(name)).is_err() {
        return;
    }
    let _ = item.set_stack(host, Some(stack));
    let (Some(key), Some(at)) = (PARTICLE_KEY.get(), item.entity().position(&*host)) else {
        return;
    };
    let options = ParticleOptions::simple(*key);
    level.send_particles(host, &options, None, at, [0.0; 3], 0.0, PARTICLES);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::flowers::variant::{self, Variant};

    #[test]
    fn the_flower_registers_its_ground_and_floating_ids() {
        assert_eq!(
            variant::ids(FLOWER, false),
            &["botania:labellia", "botania:floating_labellia"]
        );
        assert_eq!(ID, variant::ids(FLOWER, false)[0]);
        assert_eq!(
            variant::variant_of("botania:floating_labellia"),
            Some((FLOWER, Variant::Floating))
        );
    }

    #[test]
    fn the_constants_are_the_jar_s() {
        assert_eq!((MAX_MANA, COST, RENAME_RANGE), (6000, 500, 2));
        assert_eq!(COLOUR, 16_772_739);
    }

    #[test]
    fn the_tag_is_picked_up_from_the_flower_s_own_block() {
        assert_eq!(
            pickup_box([4, 70, -3]),
            ([4.0, 70.0, -3.0], [5.0, 71.0, -2.0])
        );
    }

    #[test]
    fn the_rename_box_is_five_by_five_and_one_block_tall() {
        assert_eq!(
            rename_box([10, 64, 20]),
            ([8.0, 64.0, 18.0], [13.0, 65.0, 23.0])
        );
        let (min, max) = rename_box([0, 0, 0]);
        assert_eq!(
            [max[0] - min[0], max[1] - min[1], max[2] - min[2]],
            [5.0, 1.0, 5.0]
        );
    }

    #[test]
    fn a_thing_with_the_name_already_is_left_alone() {
        let name = Text::literal("Bessie");
        assert!(!needs_name(Some(&Text::literal("Bessie")), &name));
        assert!(needs_name(Some(&Text::literal("Daisy")), &name));
        assert!(needs_name(None, &name));
    }
}
