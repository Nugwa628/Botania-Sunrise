//! Mana item tint source, tooltip bar and tablet hip layer (docs/slices/s7.md §1.4, §4.1; lane s7-mana-client).
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Instant;

use mod_api::{
    BlockEntityDrawContext, ClientHost, ClientTickPostEvent, ClientTooltipComponent, DrawContext,
    EntityRenderLayer, EntityRenderState, FrameModel, Identifier, ItemDisplayContext, ItemKey,
    ItemStack, ItemTintInput, LayerTarget, PlayerModel,
    RegisterClientTooltipComponentFactoriesEvent, RegisterEntityLayersEvent,
    RegisterItemTintSourcesEvent, RegistrationContext, StockLayerDraw, TooltipComponentData,
    TooltipFont,
};

use crate::mana::hsv_to_rgb;
use crate::mana_item::{self, MANA_ITEMS, ManaData, ManaItem};
use crate::module::BotaniaModule;

/// The item tint source id: layer colour `hsv(0.528, mana / max, 1)` (`Colors` lambdas 8 and 9).
pub const TINT_SOURCE: &str = "botania:mana_fraction";

const TABLET: &str = "botania:mana_tablet";
const TINT_HUE: f32 = 0.528;

const BAR_HEIGHT: i32 = 4;
const BAR_GAP: i32 = 4;
const BAR_BORDER: u32 = 0xFF00_0000;
const BAR_EMPTY: u32 = 0xFF55_5555;
const PULSE_RATE: f32 = 0.2;

/// Highest vanilla `Inventory.getItem` index the hip loop reads: 36 feet, 37 legs, 38 chest, 39 head, 40 offhand.
const LAST_CARRIED_SLOT: u32 = 40;
const MAX_HIPS: usize = 2;
const HIP_Y: f32 = 0.65;
const HIP_X: f32 = 0.25;
const HIP_X_LEGGINGS: f32 = 0.3;
const HIP_TURN: f32 = 90.0;
const HIP_SCALE: f32 = 0.375;
const MODEL_ORIGIN_Y: f32 = 1.501;
const TEXELS: f32 = 16.0;

/// The `ManaBarTooltip` payload `ItemPart::tooltip_image` hands over as `TooltipComponent::custom(..)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ManaBarTooltip {
    pub fraction: f32,
}

impl TooltipComponentData for ManaBarTooltip {}

impl ManaBarTooltip {
    /// `ManaBarTooltip.fromManaItem`: the bar of `item`'s stack holding `data`, `count` deep.
    #[must_use]
    pub fn of(item: &dyn ManaItem, data: &ManaData, count: i32) -> Self {
        Self {
            fraction: fraction(item, data, count),
        }
    }
}

/// `getMana() / getMaxMana()`, 0 for an item with no capacity.
#[must_use]
pub fn fraction(item: &dyn ManaItem, data: &ManaData, count: i32) -> f32 {
    let max = item.max_mana(data, count);
    if max <= 0 {
        return 0.0;
    }
    item.mana(data, count) as f32 / max as f32
}

/// `Colors` lambdas 8 and 9: `hsvToRgb(0.528, mana / max, 1)`, opaque.
#[must_use]
pub fn tint(fraction: f32) -> u32 {
    0xFF00_0000 | hsv_to_rgb(TINT_HUE, fraction.clamp(0.0, 1.0), 1.0)
}

/// The width of the filled part of the tooltip bar: `ceil(total × fraction)`, within `0..=total`.
#[must_use]
pub fn bar_fill(total: i32, fraction: f32) -> i32 {
    ((total as f32 * fraction).ceil() as i32).clamp(0, total.max(0))
}

/// The bar's pulsing fill: `hsv(0.528, (sin(t × 0.2) + 1) × 0.3 + 0.4, 1)` with `t` in client ticks.
#[must_use]
pub fn bar_colour(ticks: f32) -> u32 {
    let saturation = ((ticks * PULSE_RATE).sin() + 1.0) * 0.3 + 0.4;
    0xFF00_0000 | hsv_to_rgb(TINT_HUE, saturation, 1.0)
}

fn ticks_now() -> f32 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f32() * 20.0
}

/// Every registered mana item with its item key, resolved once the registry is complete.
fn mana_item_keys(host: &dyn ClientHost) -> &'static [(ItemKey, &'static dyn ManaItem)] {
    static KEYS: OnceLock<Vec<(ItemKey, &'static dyn ManaItem)>> = OnceLock::new();
    KEYS.get_or_init(|| {
        MANA_ITEMS
            .iter()
            .filter_map(|item| {
                let key = host.item_key(&Identifier::parse(item.id()).ok()?)?;
                Some((key, *item))
            })
            .collect()
    })
}

fn stack_fraction(host: &dyn ClientHost, stack: &ItemStack) -> f32 {
    let Some((_, item)) = mana_item_keys(host)
        .iter()
        .find(|(key, _)| *key == stack.item())
    else {
        return 0.0;
    };
    let count = i32::try_from(stack.count()).unwrap_or(i32::MAX);
    fraction(*item, &mana_item::read(stack), count)
}

/// `BarTip`'s client component: a one-pixel-framed bar as wide as the tooltip, under its text.
struct ManaBarComponent {
    fraction: f32,
}

impl ClientTooltipComponent for ManaBarComponent {
    fn height(&self, _: &dyn TooltipFont) -> i32 {
        BAR_HEIGHT + BAR_GAP
    }

    fn width(&self, _: &dyn TooltipFont) -> i32 {
        0
    }

    fn draw_image(
        &self,
        _: &dyn TooltipFont,
        x: i32,
        y: i32,
        width: i32,
        _: i32,
        draw: &mut dyn DrawContext,
    ) {
        let filled = bar_fill(width, self.fraction);
        let (inner_top, inner_h) = ((y + 1) as f32, (BAR_HEIGHT - 1) as f32);
        draw.fill(
            [
                (x - 1) as f32,
                y as f32,
                (width + 2) as f32,
                BAR_HEIGHT as f32,
            ],
            BAR_BORDER,
        );
        draw.fill(
            [x as f32, inner_top, filled as f32, inner_h],
            bar_colour(ticks_now()),
        );
        draw.fill(
            [
                (x + filled) as f32,
                inner_top,
                (width - filled) as f32,
                inner_h,
            ],
            BAR_EMPTY,
        );
    }
}

/// The local player's carried tablets, snapshotted each client tick: the layer has no host to read an inventory with.
struct Carried {
    entity: u32,
    invisible: bool,
    tablets: Vec<ItemStack>,
}

static CARRIED: Mutex<Option<Carried>> = Mutex::new(None);

/// `HipLayer`'s loop: the first two tablets in `Inventory.getItem` order (main, armour, offhand).
fn first_hips(slots: impl IntoIterator<Item = (u32, bool)>) -> Vec<u32> {
    slots
        .into_iter()
        .take_while(|(slot, _)| *slot <= LAST_CARRIED_SLOT)
        .filter_map(|(slot, is_tablet)| is_tablet.then_some(slot))
        .take(MAX_HIPS)
        .collect()
}

fn snapshot(host: &dyn ClientHost) -> Option<Carried> {
    let player = host.local_player()?;
    let tablet = host.item_key(&Identifier::parse(TABLET).ok()?)?;
    let tablets = player.with_inventory(host, |inventory| {
        let wanted = first_hips(
            inventory
                .iter()
                .map(|(slot, stack)| (slot, stack.item() == tablet)),
        );
        wanted
            .into_iter()
            .filter_map(|slot| inventory.get(slot)?.project())
            .collect::<Vec<_>>()
    })?;
    Some(Carried {
        entity: player.entity().id(),
        invisible: player.entity().is_invisible(host).unwrap_or(false),
        tablets,
    })
}

/// Where hip `index` sits on the body, as `HipLayer` offsets it: x and the turn about y, in model space.
fn hip_placement(index: usize, leggings: bool) -> ([f32; 3], f32) {
    let x = if leggings { HIP_X_LEGGINGS } else { HIP_X };
    if index == 0 {
        ([x, HIP_Y, 0.0], -HIP_TURN)
    } else {
        ([-x, HIP_Y, 0.0], HIP_TURN)
    }
}

/// Moves `draw` to `part`'s place in the model, as `ModelPart.translateAndRotate` chains do from the root.
fn follow_parts(model: &dyn FrameModel, name: &str, draw: &mut dyn BlockEntityDrawContext) -> bool {
    let mut chain = Vec::new();
    let mut next = model.part(name).map(|part| part.index);
    while let Some(index) = next {
        let Some(part) = model.part_at(index) else {
            return false;
        };
        chain.push(*part.local_pose);
        next = part.parent;
    }
    if chain.is_empty() {
        return false;
    }
    for [x, y, z, rx, ry, rz, sx, sy, sz] in chain.into_iter().rev() {
        draw.translate([x / TEXELS, y / TEXELS, z / TEXELS]);
        for (axis, radians) in [
            ([0.0, 0.0, 1.0], rz),
            ([0.0, 1.0, 0.0], ry),
            ([1.0, 0.0, 0.0], rx),
        ] {
            if radians != 0.0 {
                draw.rotate_about(axis, radians.to_degrees(), [0.0; 3]);
            }
        }
        if [sx, sy, sz] != [1.0; 3] {
            draw.scale([sx, sy, sz]);
        }
    }
    true
}

/// `ManaTabletRenderHandler`: up to two carried Mana Tablets on a player's hips.
struct HipLayer;

impl EntityRenderLayer for HipLayer {
    fn submit(
        &self,
        entity: &EntityRenderState,
        model: Option<&dyn FrameModel>,
        draw: &mut dyn BlockEntityDrawContext,
        _: &mut dyn StockLayerDraw,
    ) -> Result<(), String> {
        let Some(model) = model else {
            return Ok(());
        };
        let guard = CARRIED.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(carried) = guard
            .as_ref()
            .filter(|carried| carried.entity == entity.id && !carried.invisible)
        else {
            return Ok(());
        };
        let leggings = entity.legs_equipment().is_some();
        for (index, stack) in carried.tablets.iter().enumerate().take(MAX_HIPS) {
            draw.push();
            draw.scale([1.0, -1.0, -1.0]);
            draw.translate([0.0, -MODEL_ORIGIN_Y, 0.0]);
            if follow_parts(model, "body", draw) {
                let ([x, y, z], turn) = hip_placement(index, leggings);
                draw.translate([x, y, z]);
                draw.rotate_about([0.0, 1.0, 0.0], turn, [0.0; 3]);
                draw.scale([HIP_SCALE, -HIP_SCALE, -HIP_SCALE]);
                draw.item(stack, ItemDisplayContext::None, None, entity.id as i32);
            }
            draw.pop();
        }
        Ok(())
    }
}

pub struct ManaItemRenderModule;

impl BotaniaModule for ManaItemRenderModule {
    fn register_item_tint_sources(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterItemTintSourcesEvent<'_>,
    ) {
        let Ok(id) = Identifier::parse(TINT_SOURCE) else {
            return;
        };
        event.register(id, |_| {
            Ok(|host: &dyn ClientHost, input: &ItemTintInput<'_>| {
                tint(stack_fraction(host, input.stack))
            })
        });
    }

    fn register_client_tooltip_component_factories(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterClientTooltipComponentFactoriesEvent<'_>,
    ) {
        event
            .factories
            .register::<ManaBarTooltip, ManaBarComponent>(|data| ManaBarComponent {
                fraction: data.fraction,
            });
    }

    fn register_entity_layers(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterEntityLayersEvent<'_>,
    ) {
        let layer = Arc::new(HipLayer);
        for model in [PlayerModel::Wide, PlayerModel::Slim] {
            let _ = event.layers.add(LayerTarget::Player(model), layer.clone());
        }
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        *CARRIED.lock().unwrap_or_else(PoisonError::into_inner) = snapshot(&*host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(argb: u32) -> [u32; 3] {
        [argb >> 16 & 0xFF, argb >> 8 & 0xFF, argb & 0xFF]
    }

    #[test]
    fn tint_is_hue_0528_with_the_fraction_as_saturation() {
        assert_eq!(tint(0.0), 0xFFFF_FFFF);
        assert_eq!(rgb(tint(1.0)), [0, 0xD4, 0xFF]);
        let half = rgb(tint(0.5));
        assert!(half[0] > 0 && half[0] < 0xFF && half[2] == 0xFF);
        assert_eq!(tint(2.0), tint(1.0));
        assert_eq!(tint(-1.0), tint(0.0));
    }

    #[test]
    fn bar_fill_rounds_up_and_stays_in_the_bar() {
        assert_eq!(bar_fill(50, 0.0), 0);
        assert_eq!(bar_fill(50, 0.001), 1);
        assert_eq!(bar_fill(50, 0.5), 25);
        assert_eq!(bar_fill(50, 1.0), 50);
        assert_eq!(bar_fill(50, 3.0), 50);
        assert_eq!(bar_fill(0, 0.5), 0);
    }

    #[test]
    fn bar_pulse_stays_between_its_saturations() {
        let low = rgb(bar_colour(3.0 * std::f32::consts::PI / 2.0 / PULSE_RATE));
        let high = rgb(bar_colour(std::f32::consts::PI / 2.0 / PULSE_RATE));
        assert_eq!(low[2], 0xFF);
        assert_eq!(high[2], 0xFF);
        assert!(low[0] > high[0], "saturation 0.4 is nearer white than 1.0");
        assert_eq!(bar_colour(0.0) >> 24, 0xFF);
    }

    struct Fixed(i32, i32);

    impl ManaItem for Fixed {
        fn id(&self) -> &'static str {
            "botania:test"
        }
        fn mana(&self, _: &ManaData, _: i32) -> i32 {
            self.0
        }
        fn max_mana(&self, _: &ManaData, _: i32) -> i32 {
            self.1
        }
        fn add_mana(&self, _: &mut ManaData, _: i32, _: i32) {}
        fn can_receive_from_pool(&self, _: &ManaData) -> bool {
            true
        }
        fn can_receive_from(&self, _: &ManaData, _: mana_item::Source<'_>) -> bool {
            true
        }
        fn can_export_to_pool(&self, _: &ManaData) -> bool {
            true
        }
        fn can_export_to_item(&self, _: &ManaData) -> bool {
            true
        }
        fn bar_visible(&self, _: &ManaData) -> bool {
            true
        }
    }

    #[test]
    fn fraction_is_mana_over_max_and_zero_without_capacity() {
        let data = ManaData::default();
        assert_eq!(fraction(&Fixed(250_000, 500_000), &data, 1), 0.5);
        assert_eq!(fraction(&Fixed(5, 0), &data, 1), 0.0);
        assert_eq!(ManaBarTooltip::of(&Fixed(1, 4), &data, 1).fraction, 0.25);
    }

    #[test]
    fn hips_take_the_first_two_tablets_in_inventory_order() {
        let slots = |tablets: &[u32]| {
            (0..42)
                .map(|slot| (slot, tablets.contains(&slot)))
                .collect::<Vec<_>>()
        };
        assert_eq!(first_hips(slots(&[])), Vec::<u32>::new());
        assert_eq!(first_hips(slots(&[7])), vec![7]);
        assert_eq!(first_hips(slots(&[30, 2, 12])), vec![2, 12]);
        assert_eq!(first_hips(slots(&[40, 38])), vec![38, 40]);
        assert_eq!(first_hips(slots(&[41, 42])), Vec::<u32>::new());
    }

    #[test]
    fn hips_sit_at_the_upstream_offsets_and_widen_over_leggings() {
        assert_eq!(hip_placement(0, false), ([0.25, 0.65, 0.0], -90.0));
        assert_eq!(hip_placement(0, true), ([0.3, 0.65, 0.0], -90.0));
        assert_eq!(hip_placement(1, false), ([-0.25, 0.65, 0.0], 90.0));
        assert_eq!(hip_placement(1, true), ([-0.3, 0.65, 0.0], 90.0));
    }
}
