//! The Runic Altar HUD layer (`RunicAltarBlockEntity$Hud`; s5.md §4.6; lane s5-altar).
use mod_api::{
    ClientHost, CrosshairTarget, DrawContext, GuiLayerPlacement, GuiVertex, Hand, Host, HudMode,
    Identifier, ItemKey, ItemStack, LevelRef, LivingRef, PlayerRef, RegisterGuiLayersEvent,
    RegistrationContext, Text,
};

use crate::content::apothecary::Slots;
use crate::content::lexicon;
use crate::content::runic_altar::{self, LIVINGROCK, SavedAltar};
use crate::content::wand;
use crate::mana::hud;
use crate::module::BotaniaModule;
use crate::recipes::core;

/// The layer's id.
pub const LAYER: &str = "botania:runic_altar_hud";

const RADIUS: f64 = 24.0;
const PIE_RADIUS: f32 = 10.0;
/// The most one slice of the pie turns, in degrees.
const PIE_STEP: f32 = 10.0;
const WHITE: u32 = 0xFFFF_FFFF;

/// How many items the ring shows: the filled slots before the first empty one (`Altar$Hud:399–404`).
#[must_use]
pub fn ring_len(slots: &Slots) -> usize {
    slots.0.iter().take_while(|item| item.is_some()).count()
}

/// The top left of each ring icon, from straight up, clockwise (`Altar$Hud:439–447`).
#[must_use]
pub fn ring([cx, cy]: [i32; 2], len: usize) -> Vec<[f32; 2]> {
    (0..len)
        .map(|index| {
            let angle = (-90.0 + 360.0 * index as f64 / len as f64).to_radians();
            [
                (f64::from(cx) + angle.cos() * RADIUS - 8.0) as f32,
                (f64::from(cy) + angle.sin() * RADIUS - 8.0) as f32,
            ]
        })
        .collect()
}

/// `renderProgressPie`'s fan about `centre`: `progress` of a turn from straight up, pulsing with `time`.
#[must_use]
pub fn pie([cx, cy]: [f32; 2], progress: f32, time: f32) -> Vec<[GuiVertex; 3]> {
    let sweep = 360.0 * progress.clamp(0.0, 1.0);
    let steps = (sweep / PIE_STEP).ceil() as u16;
    let pulse = (time / 10.0).cos() * 0.5 + 0.5;
    let alpha = ((0.5 + 0.2 * pulse) * 255.0) as u32;
    let middle = GuiVertex {
        pos: [cx, cy],
        argb: alpha << 24 | 0x0000_7F7F,
    };
    let rim = |step: u16| {
        let degrees = -90.0 + sweep * f32::from(step) / f32::from(steps);
        let (sin, cos) = degrees.to_radians().sin_cos();
        GuiVertex {
            pos: [cx + cos * PIE_RADIUS, cy + sin * PIE_RADIUS],
            argb: alpha << 24 | 0x0000_FF7F,
        }
    };
    (0..steps)
        .map(|step| [middle, rim(step + 1), rim(step)])
        .collect()
}

fn item_key(host: &dyn Host, id: &str) -> Option<ItemKey> {
    host.item_key(&Identifier::parse(id).ok()?)
}

/// The first stack matching any of `items` in a hand, else in the inventory.
fn carried_any(host: &dyn Host, player: PlayerRef, items: &[ItemKey]) -> Option<ItemStack> {
    let held = player.body(host).and_then(|body| {
        let entity = body.entity();
        [Hand::Main, Hand::Off].into_iter().find_map(|hand| {
            LivingRef::new(entity)
                .with_hand_item(host, hand, |stack| {
                    items
                        .contains(&stack.item())
                        .then(|| stack.project())
                        .flatten()
                })
                .flatten()
        })
    });
    held.or_else(|| {
        player
            .with_inventory(host, |inventory| {
                inventory
                    .iter()
                    .find(|(_, stack)| items.contains(&stack.item()))
                    .and_then(|(_, stack)| stack.project())
            })
            .flatten()
    })
}

fn holds(host: &dyn Host, player: PlayerRef, item: ItemKey) -> bool {
    let Some(body) = player.body(host) else {
        return false;
    };
    let entity = body.entity();
    [Hand::Main, Hand::Off].into_iter().any(|hand| {
        LivingRef::new(entity)
            .with_hand_item(host, hand, |stack| stack.item() == item)
            .unwrap_or(false)
    })
}

/// The arrow, the output under its progress pie and, when charged, what finishes the craft (`Altar$Hud:408–436`).
fn draw_recipe(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    player: PlayerRef,
    level: LevelRef,
    altar: &SavedAltar,
    output: &ItemStack,
) {
    let [cx, cy] = hud::centre(draw);
    let full = altar.ready();
    let u = if full { 0 } else { 22 };
    hud::blit(draw, [cx + 33, cy - 8], [u, 8], [22, 15], WHITE);
    if full {
        if let Some(livingrock) = item_key(host, LIVINGROCK) {
            draw.item(livingrock, [(cx + 40) as f32, (cy + 8) as f32], 16.0);
        }
        let wand_keys: Vec<ItemKey> = wand::WandKind::ALL
            .into_iter()
            .filter_map(|kind| item_key(host, kind.id()))
            .collect();
        let wand = carried_any(host, player, &wand_keys)
            .or_else(|| item_key(host, wand::ID).map(ItemStack::of));
        if let Some(wand) = wand {
            draw.item_stack(&wand, [(cx + 48) as f32, (cy + 8) as f32], 16.0);
        }
        draw.text("+", [(cx + 38) as f32, (cy + 12) as f32], WHITE, false);
    }
    let at = [(cx + 56) as f32, (cy - 8) as f32];
    draw.item_stack(output, at, 16.0);
    let progress = altar.mana as f32 / altar.mana_to_get as f32;
    let time = level.game_time(host).unwrap_or(0) as f32;
    let fan = pie([at[0] + 8.0, at[1] + 8.0], progress, time);
    let _ = draw.draw_gui(&mut |canvas| canvas.triangles(&fan));
}

/// `HUDHandler:135–138`: the crosshair on an altar, no item needed, hidden only by a held Lexica.
fn draw_altar_hud(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    if host.hud_mode() != HudMode::AllVisible {
        return;
    }
    let Some(player) = host.local_player() else {
        return;
    };
    let Some(CrosshairTarget::Block { pos, .. }) = host.crosshair_target() else {
        return;
    };
    let pos = [pos.x, pos.y, pos.z];
    let Some(level) = player.level(host) else {
        return;
    };
    if !runic_altar::BLOCK.is_at(host, level, pos)
        || item_key(host, lexicon::ID).is_some_and(|book| holds(host, player, book))
    {
        return;
    }
    let Some(data) = host
        .block_entity(level, pos)
        .and_then(|entity| entity.data(host))
    else {
        return;
    };
    let altar = runic_altar::read(&data);
    let centre = hud::centre(draw);
    let len = ring_len(&altar.slots);
    if len > 0 && altar.mana_to_get > 0 {
        let stacks: Vec<ItemStack> = altar
            .slots
            .0
            .iter()
            .flatten()
            .filter_map(|item| ItemStack::from_nbt(host, item))
            .collect();
        // Recipes are cached where the server's data loads, so a remote client shows only the ring.
        if let Some(recipe) = core::runic()
            .iter()
            .find(|recipe| recipe.matches(host, &stacks))
        {
            let output = recipe.assemble(host, &stacks);
            draw_recipe(host, draw, player, level, &altar, &output);
        }
        for (stack, at) in stacks.iter().zip(ring(centre, len)) {
            draw.item_stack(stack, at, 16.0);
        }
    }
    let now = level.game_time(host).unwrap_or(0);
    if altar.keeps(now) && altar.slots.is_empty() {
        for (line, down) in [
            ("botaniamisc.altarRefill0", 10),
            ("botaniamisc.altarRefill1", 20),
        ] {
            let text = Text::translate(line, Vec::new());
            let x = centre[0] - hud::width(draw, &text) / 2;
            hud::text(draw, &text, [x, centre[1] + down], WHITE);
        }
    }
}

pub struct AltarHudModule;

impl BotaniaModule for AltarHudModule {
    fn register_gui_layers(&self, _: &RegistrationContext, event: &mut RegisterGuiLayersEvent<'_>) {
        event.layers.register(
            LAYER.to_owned(),
            GuiLayerPlacement::Above("minecraft:hotbar".to_owned()),
            Box::new(draw_altar_hud),
        );
    }
}

#[cfg(test)]
mod tests {
    use mod_api::Compound;

    use super::*;

    fn near(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 0.001 && (a[1] - b[1]).abs() < 0.001
    }

    #[test]
    fn the_ring_counts_the_filled_slots_before_the_first_gap() {
        let mut slots = Slots::default();
        assert_eq!(ring_len(&slots), 0);
        slots.0[0] = Some(Compound::new());
        slots.0[1] = Some(Compound::new());
        slots.0[3] = Some(Compound::new());
        assert_eq!(ring_len(&slots), 2);
    }

    #[test]
    fn the_ring_starts_above_the_crosshair_and_goes_clockwise() {
        let at = ring([100, 100], 4);
        assert_eq!(at.len(), 4);
        assert!(near(at[0], [92.0, 68.0]));
        assert!(near(at[1], [116.0, 92.0]));
        assert!(near(at[2], [92.0, 116.0]));
        assert!(near(at[3], [68.0, 92.0]));
        assert!(ring([0, 0], 0).is_empty());
    }

    #[test]
    fn the_pie_turns_with_the_progress() {
        assert!(pie([0.0, 0.0], 0.0, 0.0).is_empty());
        assert_eq!(pie([0.0, 0.0], 1.0, 0.0).len(), 36);
        let half = pie([0.0, 0.0], 0.5, 0.0);
        assert_eq!(half.len(), 18);
        assert!(near(half[0][2].pos, [0.0, -10.0]));
        assert!(near(half[17][1].pos, [0.0, 10.0]));
        assert_eq!(half[0][0].argb, 0xB200_7F7F);
        assert_eq!(half[0][1].argb, 0xB200_FF7F);
    }
}
