//! The apothecary's block-entity renderer (`PetalApothecaryBlockEntityRenderer`): the fluid surface and the floating items.
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntitySubmitEvent, BlockPart, ClientHost, FluidBoxOptions,
    FluidKey, FluidStack, ItemDisplayContext, ItemStack, Registrar, RegistrationContext,
};

use crate::content::apothecary::{self, Fluid, Slots};
use crate::module::BotaniaModule;

/// Plain water's colour at upstream's 0.7 alpha; the biome's water colour is not used (a difference).
const WATER_ARGB: u32 = 0xB23F_76E4;
const FULL_BRIGHT: u32 = 0x00F0_00F0;
/// The bowl's inside (3/16 to 13/16) at the surface height, 15/16.
const SURFACE: [f32; 6] = [
    3.0 / 16.0,
    15.0 / 16.0 - 0.001,
    3.0 / 16.0,
    13.0 / 16.0,
    15.0 / 16.0,
    13.0 / 16.0,
];
const ITEM_PIVOT: [f32; 3] = [0.0625; 3];
/// A bucket's worth, the amount `fluid_box` is shown.
const AMOUNT: u32 = 1000;

static FLUIDS: OnceLock<(FluidKey, FluidKey)> = OnceLock::new();

/// Item `i` of `n`'s turn in degrees and offset at `t` (half the animation clock).
#[must_use]
pub fn item_orbit(t: f64, n: usize, i: usize) -> (f32, [f32; 3]) {
    let degrees = ((t / 0.25) % 360.0 + 360.0 / n as f64 * i as f64) as i32;
    let rad = f64::from(degrees).to_radians();
    let x = (1.2 + 0.1 * (t / 6.0).sin()) * rad.cos();
    let z = (1.2 + 0.1 * (t / 6.0).cos()) * rad.sin();
    let y = ((t + 50.0 * i as f64) / 5.0).cos() / 10.0;
    (degrees as f32, [x as f32, y as f32, z as f32])
}

/// The normalised axis the items turn about at `t`.
#[must_use]
pub fn item_axis(t: f64) -> [f32; 3] {
    let axis = [
        (t * 0.25).sin() / 2.0,
        ((t * 0.1).sin() / 2.0 + 0.5).max(0.6),
        (t * 0.25).cos() / 2.0,
    ];
    let length = axis.iter().map(|c| c * c).sum::<f64>().sqrt();
    axis.map(|c| (c / length) as f32)
}

pub struct ApothecaryRenderModule;

impl BotaniaModule for ApothecaryRenderModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = FLUIDS.set((
            r.fluid_key("minecraft:water"),
            r.fluid_key("minecraft:lava"),
        ));
        let ty = r.block_entity_type_key(apothecary::ID);
        let _ = r.block_entity_part(&ty, ApothecaryRenderPart);
    }
}

struct ApothecaryRenderPart;

#[mod_api::sunrise_part]
impl BlockPart for ApothecaryRenderPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for ApothecaryRenderPart {
    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let Some(fluid) = Fluid::of(host, event.state) else {
            return;
        };
        let Some(&(water, lava)) = FLUIDS.get() else {
            return;
        };
        let items: Vec<ItemStack> = Slots::read(event.entity.nbt())
            .0
            .iter()
            .flatten()
            .filter_map(|item| ItemStack::from_nbt(host, item))
            .collect();
        let draw = &mut *event.draw;
        let options = FluidBoxOptions::new(false, 0.0);
        match fluid {
            Fluid::Empty => return,
            Fluid::Water => {
                draw.fluid_box(
                    &FluidStack::new(water, AMOUNT),
                    SURFACE,
                    options.with_argb(WATER_ARGB),
                );
            }
            Fluid::Lava => {
                draw.push();
                draw.set_light(FULL_BRIGHT);
                draw.fluid_box(&FluidStack::new(lava, AMOUNT), SURFACE, options);
                draw.pop();
                return;
            }
        }
        if items.is_empty() {
            return;
        }
        let t = draw.animation_time() * 0.5;
        let axis = item_axis(t);
        draw.push();
        draw.translate([0.5, 1.25, 0.5]);
        draw.translate([-0.05, -0.38, 0.0]);
        draw.scale([0.125; 3]);
        for (i, stack) in items.iter().enumerate() {
            let (degrees, offset) = item_orbit(t, items.len(), i);
            draw.push();
            draw.translate(offset);
            draw.rotate_about(axis, degrees, ITEM_PIVOT);
            let _ = draw.item(stack, ItemDisplayContext::Ground, None, i as i32);
            draw.pop();
        }
        draw.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::{item_axis, item_orbit};

    #[test]
    fn items_share_the_circle_and_bob() {
        let (first, at) = item_orbit(0.0, 4, 0);
        assert_eq!(first, 0.0);
        assert!((at[0] - 1.2).abs() < 1e-6 && at[2].abs() < 1e-6, "{at:?}");
        assert!((at[1] - 0.1).abs() < 1e-6, "{at:?}");
        assert_eq!(item_orbit(0.0, 4, 1).0, 90.0);
        assert_eq!(item_orbit(100.0, 4, 0).0, 40.0);
    }

    #[test]
    fn the_axis_is_unit_and_never_below_0_6_before_normalising() {
        for t in [0.0, 3.0, 17.5, 400.0] {
            let axis = item_axis(t);
            let length: f32 = axis.iter().map(|c| c * c).sum::<f32>().sqrt();
            assert!((length - 1.0).abs() < 1e-5, "{axis:?}");
            assert!(axis[1] > 0.0);
        }
    }
}
