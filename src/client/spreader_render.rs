//! The spreader's block-entity renderer (`ManaSpreaderBlockEntityRenderer`): body turned to the aim, spinning core, lens, padding, scaffolding.
use std::sync::RwLock;

use mod_api::{
    self, BlockEntityPart, BlockEntitySubmitEvent, BlockPart, ClientHost, ClientReloadHost,
    ClientResourcesReloadedEvent, ClientSetupContext, ClientSetupEvent, Compound, Host,
    HostBlockStates, Identifier, ItemDisplayContext, ItemStack, ModelRef, Registrar,
    RegistrationContext, StandaloneModelsEvent, Tag,
};

use crate::content::spreader::{self, KEY_ROTATION_X, KEY_ROTATION_Y, SpreaderVariant};
use crate::module::BotaniaModule;
use crate::recipes::core::{INVENTORY_KEY, SLOT_KEY};
use crate::state::{key, read_float, read_int};

/// `MiscellaneousModels.manaSpreaderCore`, the 5..11 cube drawn inside the body.
pub const CORE_MODEL: &str = "botania:block/mana_spreader_core";
/// `MiscellaneousModels.redstoneSpreaderCore`.
pub const REDSTONE_CORE_MODEL: &str = "botania:block/redstone_spreader_core";
/// `MiscellaneousModels.elvenSpreaderCore`.
pub const ELVEN_CORE_MODEL: &str = "botania:block/elven_spreader_core";
/// `MiscellaneousModels.gaiaSpreaderCore`.
pub const GAIA_CORE_MODEL: &str = "botania:block/gaia_spreader_core";
/// `MiscellaneousModels.manaSpreaderScaffolding`; the pulse spreader draws it too (`getScaffoldingModel`).
pub const SCAFFOLDING_MODEL: &str = "botania:block/mana_spreader_scaffolding";
/// `MiscellaneousModels.elvenSpreaderScaffolding`.
pub const ELVEN_SCAFFOLDING_MODEL: &str = "botania:block/elven_spreader_scaffolding";
/// `MiscellaneousModels.gaiaSpreaderScaffolding`.
pub const GAIA_SCAFFOLDING_MODEL: &str = "botania:block/gaia_spreader_scaffolding";

/// The block state property upstream's `BotaniaStateProperties.HAS_SCAFFOLDING` is.
pub const SCAFFOLDING_PROPERTY: &str = "has_scaffolding";
/// The saved dye id of the padding, `-1` for none (`SpreaderBE:TAG_PADDING_COLOR`).
pub const KEY_PADDING_COLOR: &str = "paddingColor";

/// `DyeColor` names in id order; the padding models are `botania:block/<name>_spreader_padding`.
const DYE_NAMES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

const CENTRE: [f32; 3] = [0.5; 3];
const ORIGIN: [f32; 3] = [0.0; 3];
const UP: [f32; 3] = [0.0, 1.0, 0.0];
const EAST: [f32; 3] = [1.0, 0.0, 0.0];
const SOUTH: [f32; 3] = [0.0, 0.0, 1.0];
const WHITE: u32 = 0xFFFF_FFFF;

/// Where and how the lens item sits in the spreader's frame (`ManaSpreaderBlockEntityRenderer.render:364–402`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LensPose {
    pub translate: [f32; 3],
    pub roll: f32,
    pub flip: f32,
    pub scale: [f32; 3],
}

/// `translate(0.5, 0.5, 0.094)`, `rotateZ(180)`, `rotateX(180)`, `scale(0.997, 0.997, 1)`, drawn as `ItemDisplayContext.NONE`.
pub const LENS_POSE: LensPose = LensPose {
    translate: [0.5, 0.5, 0.094],
    roll: 180.0,
    flip: 180.0,
    scale: [0.997, 0.997, 1.0],
};

/// The padding's turn after the body's: `rotateX(-90)` then `rotateY(180)`, about the block centre.
pub const PADDING_TURNS: [([f32; 3], f32); 2] = [(EAST, -90.0), (UP, 180.0)];

/// The models the renderer draws, resolved for the current resources; a slot is `None` until `client_setup` or when it failed to bake.
#[derive(Clone, Copy, Default)]
struct Models {
    cores: [Option<ModelRef>; 4],
    paddings: [Option<ModelRef>; 16],
    scaffolding: [Option<ModelRef>; 3],
}

static MODELS: RwLock<Option<Models>> = RwLock::new(None);

/// The core's turn in degrees and its lift in blocks at `time` client ticks (`SpreaderBER:53`, `:69–78`).
#[must_use]
pub fn core_motion(time: f64) -> (f32, f32) {
    let spin = (time % 360.0) as f32;
    let bob = (time / 20.0).sin() as f32 * 0.05;
    (spin, bob)
}

/// The core model's id for `variant` (`getCoreModel`).
#[must_use]
pub const fn core_model_id(variant: SpreaderVariant) -> &'static str {
    match variant {
        SpreaderVariant::Mana => CORE_MODEL,
        SpreaderVariant::Redstone => REDSTONE_CORE_MODEL,
        SpreaderVariant::Elven => ELVEN_CORE_MODEL,
        SpreaderVariant::Gaia => GAIA_CORE_MODEL,
    }
}

const fn variant_slot(variant: SpreaderVariant) -> usize {
    match variant {
        SpreaderVariant::Mana => 0,
        SpreaderVariant::Redstone => 1,
        SpreaderVariant::Elven => 2,
        SpreaderVariant::Gaia => 3,
    }
}

/// The scaffolding model's id for `variant` (`getScaffoldingModel`): the pulse spreader shares the mana spreader's.
#[must_use]
pub const fn scaffolding_model_id(variant: SpreaderVariant) -> &'static str {
    match variant {
        SpreaderVariant::Mana | SpreaderVariant::Redstone => SCAFFOLDING_MODEL,
        SpreaderVariant::Elven => ELVEN_SCAFFOLDING_MODEL,
        SpreaderVariant::Gaia => GAIA_SCAFFOLDING_MODEL,
    }
}

const fn scaffolding_slot(variant: SpreaderVariant) -> usize {
    match variant {
        SpreaderVariant::Mana | SpreaderVariant::Redstone => 0,
        SpreaderVariant::Elven => 1,
        SpreaderVariant::Gaia => 2,
    }
}

/// The padding model's id for a saved dye id; `None` for none (`-1`) or an id out of range.
#[must_use]
pub fn padding_model_id(dye: i32) -> Option<String> {
    let name = DYE_NAMES.get(usize::try_from(dye).ok()?)?;
    Some(format!("botania:block/{name}_spreader_padding"))
}

/// The saved padding dye id, `None` without padding (`readPacketNBT`: `-1` is `null`).
#[must_use]
pub fn padding_dye(nbt: &Compound) -> Option<usize> {
    nbt.get(&key(KEY_PADDING_COLOR))?;
    usize::try_from(read_int(nbt, KEY_PADDING_COLOR))
        .ok()
        .filter(|dye| *dye < DYE_NAMES.len())
}

/// The lens slot's saved stack (`ExposedSimpleInventoryBlockEntity` slot 0 in the `Items` list), `None` when empty.
#[must_use]
pub fn lens_entry(nbt: &Compound) -> Option<Compound> {
    let Some(Tag::List(entries)) = nbt.get(&key(INVENTORY_KEY)) else {
        return None;
    };
    entries.iter().find_map(|entry| match entry {
        Tag::Compound(item) if matches!(item.get(&key(SLOT_KEY)), Some(Tag::Byte(0))) => {
            let mut item = item.clone();
            item.remove(&key(SLOT_KEY));
            Some(item)
        }
        _ => None,
    })
}

/// The lens stack the spreader's saved data holds, resolved against the host.
#[must_use]
pub fn lens_stack(host: &dyn Host, nbt: &Compound) -> Option<ItemStack> {
    ItemStack::from_nbt(host, &lens_entry(nbt)?)
}

/// The variant of the spreader block `state` is.
fn variant_of(host: &dyn Host, state: mod_api::BlockState) -> Option<SpreaderVariant> {
    SpreaderVariant::from_block_id(state.block().id(host)?)
}

fn has_scaffolding(host: &dyn Host, state: mod_api::BlockState) -> bool {
    state.property(&host.block_states(), SCAFFOLDING_PROPERTY) == Ok(Some("true"))
}

fn resolve_models(host: &dyn ClientReloadHost) {
    let resolve = |id: &str| {
        Identifier::parse(id)
            .ok()
            .and_then(|id| host.render_assets().model(&id).ok())
    };
    let mut models = Models::default();
    for variant in [
        SpreaderVariant::Mana,
        SpreaderVariant::Redstone,
        SpreaderVariant::Elven,
        SpreaderVariant::Gaia,
    ] {
        models.cores[variant_slot(variant)] = resolve(core_model_id(variant));
        models.scaffolding[scaffolding_slot(variant)] = resolve(scaffolding_model_id(variant));
    }
    for (dye, slot) in models.paddings.iter_mut().enumerate() {
        *slot = padding_model_id(dye as i32).and_then(|id| resolve(&id));
    }
    if let Ok(mut current) = MODELS.write() {
        *current = Some(models);
    }
}

fn models() -> Models {
    MODELS
        .read()
        .ok()
        .and_then(|models| *models)
        .unwrap_or_default()
}

pub struct SpreaderRenderModule;

impl BotaniaModule for SpreaderRenderModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let ty = r.block_entity_type_key(spreader::ID);
        let _ = r.block_entity_part(&ty, SpreaderRenderPart);
    }

    fn standalone_models(&self, _: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        event.register_model(CORE_MODEL);
        event.register_model(REDSTONE_CORE_MODEL);
        event.register_model(ELVEN_CORE_MODEL);
        event.register_model(GAIA_CORE_MODEL);
        event.register_model(SCAFFOLDING_MODEL);
        event.register_model(ELVEN_SCAFFOLDING_MODEL);
        event.register_model(GAIA_SCAFFOLDING_MODEL);
        for dye in 0..DYE_NAMES.len() {
            if let Some(id) = padding_model_id(dye as i32) {
                event.register_model(&id);
            }
        }
    }

    fn client_setup(&self, cx: &mut dyn ClientSetupContext, _: &mut ClientSetupEvent) {
        resolve_models(cx);
    }

    fn client_resources_reloaded(
        &self,
        cx: &dyn ClientReloadHost,
        _: &mut ClientResourcesReloadedEvent,
    ) {
        resolve_models(cx);
    }
}

struct SpreaderRenderPart;

#[mod_api::sunrise_part]
impl BlockPart for SpreaderRenderPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for SpreaderRenderPart {
    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let Some(variant) = variant_of(host, event.state) else {
            return;
        };
        let nbt = event.entity.nbt();
        let (rotation_x, rotation_y) = (
            read_float(nbt, KEY_ROTATION_X),
            read_float(nbt, KEY_ROTATION_Y),
        );
        let lens = lens_stack(host, nbt);
        let padding = padding_dye(nbt);
        let models = models();
        let scaffolding = has_scaffolding(host, event.state);
        let draw = &mut *event.draw;

        draw.push();
        draw.rotate_about(UP, rotation_x + 90.0, CENTRE);
        draw.rotate_about(EAST, rotation_y, CENTRE);
        draw.block(event.state);

        if let Some(core) = models.cores[variant_slot(variant)] {
            let (spin, bob) = core_motion(draw.animation_time());
            draw.push();
            draw.rotate_about(UP, spin, CENTRE);
            draw.translate([0.0, bob, 0.0]);
            let _ = draw.model(core, WHITE);
            draw.pop();
        }

        if let Some(lens) = lens {
            let pose = LENS_POSE;
            draw.push();
            draw.translate(pose.translate);
            draw.rotate_about(SOUTH, pose.roll, ORIGIN);
            draw.rotate_about(EAST, pose.flip, ORIGIN);
            draw.scale(pose.scale);
            let _ = draw.item(&lens, ItemDisplayContext::None, None, 0);
            draw.pop();
        }

        if let Some(model) = padding.and_then(|dye| models.paddings[dye]) {
            draw.push();
            for (axis, degrees) in PADDING_TURNS {
                draw.rotate_about(axis, degrees, CENTRE);
            }
            let _ = draw.model(model, WHITE);
            draw.pop();
        }
        draw.pop();

        if scaffolding && let Some(model) = models.scaffolding[scaffolding_slot(variant)] {
            let _ = draw.model(model, WHITE);
        }
    }
}

#[cfg(test)]
mod tests {
    use mod_api::{Compound, Tag};

    use super::*;
    use crate::state::compound;

    #[test]
    fn core_turns_a_degree_a_tick_and_wraps() {
        assert_eq!(core_motion(0.0).0, 0.0);
        assert_eq!(core_motion(45.5).0, 45.5);
        assert_eq!(core_motion(370.0).0, 10.0);
    }

    #[test]
    fn core_bobs_a_twentieth_of_a_block() {
        assert_eq!(core_motion(0.0).1, 0.0);
        let top = core_motion(10.0 * std::f64::consts::PI).1;
        assert!((top - 0.05).abs() < 1e-6, "{top}");
        let bottom = core_motion(30.0 * std::f64::consts::PI).1;
        assert!((bottom + 0.05).abs() < 1e-6, "{bottom}");
    }

    #[test]
    fn each_variant_draws_its_own_core() {
        assert_eq!(core_model_id(SpreaderVariant::Mana), CORE_MODEL);
        assert_eq!(
            core_model_id(SpreaderVariant::Redstone),
            "botania:block/redstone_spreader_core"
        );
        assert_ne!(
            variant_slot(SpreaderVariant::Mana),
            variant_slot(SpreaderVariant::Redstone)
        );
    }

    #[test]
    fn the_elven_spreader_draws_the_elven_core_and_scaffolding() {
        assert_eq!(
            core_model_id(SpreaderVariant::Elven),
            "botania:block/elven_spreader_core"
        );
        assert_eq!(
            scaffolding_model_id(SpreaderVariant::Elven),
            "botania:block/elven_spreader_scaffolding"
        );
        assert_eq!(
            scaffolding_model_id(SpreaderVariant::Redstone),
            scaffolding_model_id(SpreaderVariant::Mana),
            "the pulse spreader shares the mana scaffolding"
        );
    }

    #[test]
    fn every_variant_has_its_own_core_slot_in_range() {
        let slots = [
            SpreaderVariant::Mana,
            SpreaderVariant::Redstone,
            SpreaderVariant::Elven,
        ]
        .map(variant_slot);
        assert_eq!(slots, [0, 1, 2]);
        assert_eq!(scaffolding_slot(SpreaderVariant::Elven), 1);
        assert_eq!(scaffolding_slot(SpreaderVariant::Redstone), 0);
        assert!(
            slots
                .iter()
                .all(|slot| *slot < Models::default().cores.len())
        );
    }

    #[test]
    fn the_elven_block_id_is_a_spreader_variant() {
        assert_eq!(
            SpreaderVariant::from_block_id(spreader::ELVEN_ID),
            Some(SpreaderVariant::Elven)
        );
    }

    #[test]
    fn variants_are_read_from_block_ids() {
        assert_eq!(
            SpreaderVariant::from_block_id(spreader::REDSTONE_ID),
            Some(SpreaderVariant::Redstone)
        );
        assert_eq!(SpreaderVariant::from_block_id("botania:mana_pool"), None);
    }

    #[test]
    fn lens_sits_in_front_of_the_core_flipped_to_face_out() {
        assert_eq!(LENS_POSE.translate, [0.5, 0.5, 0.094]);
        assert_eq!((LENS_POSE.roll, LENS_POSE.flip), (180.0, 180.0));
        assert_eq!(LENS_POSE.scale, [0.997, 0.997, 1.0]);
    }

    fn slot(index: i8, id: &str) -> Tag {
        Tag::Compound(compound(vec![
            (SLOT_KEY, Tag::Byte(index)),
            ("id", Tag::String(id.into())),
            ("count", Tag::Int(1)),
        ]))
    }

    #[test]
    fn the_lens_is_slot_zero_of_the_items_list() {
        let nbt = compound(vec![(
            INVENTORY_KEY,
            Tag::List(vec![
                slot(1, "botania:lens_power"),
                slot(0, "botania:lens_normal"),
            ]),
        )]);
        let entry = lens_entry(&nbt).expect("slot 0");
        assert_eq!(
            entry.get(&key("id")),
            Some(&Tag::String("botania:lens_normal".into()))
        );
        assert!(
            entry.get(&key(SLOT_KEY)).is_none(),
            "the slot byte is dropped"
        );
    }

    #[test]
    fn an_empty_or_missing_inventory_has_no_lens() {
        assert_eq!(lens_entry(&Compound::new()), None);
        let nbt = compound(vec![(
            INVENTORY_KEY,
            Tag::List(vec![slot(2, "botania:lens_normal")]),
        )]);
        assert_eq!(lens_entry(&nbt), None);
    }

    #[test]
    fn padding_follows_the_dye_ids() {
        assert_eq!(
            padding_model_id(0).as_deref(),
            Some("botania:block/white_spreader_padding")
        );
        assert_eq!(
            padding_model_id(3).as_deref(),
            Some("botania:block/light_blue_spreader_padding")
        );
        assert_eq!(
            padding_model_id(15).as_deref(),
            Some("botania:block/black_spreader_padding")
        );
        assert_eq!(padding_model_id(-1), None);
        assert_eq!(padding_model_id(16), None);
    }

    #[test]
    fn saved_padding_minus_one_is_none() {
        let none = compound(vec![(KEY_PADDING_COLOR, Tag::Int(-1))]);
        assert_eq!(padding_dye(&none), None);
        assert_eq!(padding_dye(&Compound::new()), None, "no key, no padding");
        let red = compound(vec![(KEY_PADDING_COLOR, Tag::Int(14))]);
        assert_eq!(padding_dye(&red), Some(14));
        let bad = compound(vec![(KEY_PADDING_COLOR, Tag::Int(99))]);
        assert_eq!(padding_dye(&bad), None);
    }

    #[test]
    fn padding_turns_down_then_about_up() {
        assert_eq!(PADDING_TURNS, [(EAST, -90.0), (UP, 180.0)]);
    }

    #[test]
    fn the_gaia_spreader_draws_the_gaia_core_and_scaffolding() {
        assert_eq!(
            core_model_id(SpreaderVariant::Gaia),
            "botania:block/gaia_spreader_core"
        );
        assert_eq!(
            scaffolding_model_id(SpreaderVariant::Gaia),
            "botania:block/gaia_spreader_scaffolding"
        );
        assert_eq!(variant_slot(SpreaderVariant::Gaia), 3);
        assert_eq!(scaffolding_slot(SpreaderVariant::Gaia), 2);
        assert!(variant_slot(SpreaderVariant::Gaia) < Models::default().cores.len());
        assert!(scaffolding_slot(SpreaderVariant::Gaia) < Models::default().scaffolding.len());
    }

    #[test]
    fn the_gaia_block_id_is_a_spreader_variant() {
        assert_eq!(
            SpreaderVariant::from_block_id(spreader::GAIA_ID),
            Some(SpreaderVariant::Gaia)
        );
    }
}
