//! Mystical flowers and petals (s3.md §1): the content is `content/s3-petals.toml`; here bone meal, fertilizer, tint.
use std::sync::OnceLock;

use mod_api::{
    BlockPart, BlockState, BlockUpdateFlags, HostSide, InteractionResult, IsBonemealSuccessEvent,
    IsValidBonemealTargetEvent, ItemPart, LevelRandomHost, LevelRef, LevelSide, LevelWriteHost,
    LivingRef, PerformBonemealEvent, RegisterBlockTintSourcesEvent, Registrar, RegistrationContext,
    ServerHost, TagKey, TagMembers, Tags, UseOnEvent, VanillaTint,
};

use crate::content::particles::{WISP, WispData};
use crate::module::BotaniaModule;

/// `DyeColor` in vanilla order.
pub const COLOURS: [&str; 16] = [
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

/// `MysticalPetalItem.getPetalLikeColor`, by colour.
pub const PETAL_COLOURS: [u32; 16] = [
    0xF0_FAFF, 0xF8_8A10, 0xDC_04D7, 0x72_C4FF, 0xFF_F048, 0x62_FF2C, 0xFB_8AC7, 0x71_747C,
    0x9D_A8A7, 0x34_B0D0, 0x95_0BA8, 0x24_48EB, 0x97_6405, 0x3A_AB0D, 0xDD_111F, 0x26_1E28,
];

/// `BotaniaItems.fertilizer`.
pub const FERTILIZER: &str = "botania:fertilizer";

/// `FloralFertilizerItem.RANGE` (x and z); y reaches two either way.
const RANGE: i32 = 3;
const RANGE_Y: i32 = 2;

/// `Block.UPDATE_ALL`: neighbours and clients.
const UPDATE_ALL: BlockUpdateFlags = BlockUpdateFlags::from_bits_retain(3);

static MYSTICAL_FLOWERS: OnceLock<TagKey> = OnceLock::new();
static AIR: OnceLock<TagKey> = OnceLock::new();
static SUBSTRATE: OnceLock<TagKey> = OnceLock::new();

#[must_use]
pub fn mystical_flower(colour: &str) -> String {
    format!("botania:{colour}_mystical_flower")
}

#[must_use]
pub fn double_flower(colour: &str) -> String {
    format!("botania:{colour}_double_flower")
}

#[must_use]
pub fn buried_petals(colour: &str) -> String {
    format!("botania:{colour}_buried_petals")
}

#[must_use]
pub fn petal_block(colour: &str) -> String {
    format!("botania:{colour}_petal_block")
}

/// The petal colour as an opaque ARGB tint.
#[must_use]
pub const fn petal_tint(index: usize) -> u32 {
    0xFF00_0000 | PETAL_COLOURS[index]
}

pub struct PetalsModule;

impl BotaniaModule for PetalsModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = MYSTICAL_FLOWERS.set(r.tag_key("botania:mystical_flowers"));
        let _ = AIR.set(r.tag_key("minecraft:air"));
        let _ = SUBSTRATE.set(r.tag_key("minecraft:substrate_overworld"));
        for colour in COLOURS {
            for block in [mystical_flower(colour), buried_petals(colour)] {
                let key = r.block_key(&block);
                r.block_part(key, GrowsTall { colour });
            }
            let key = r.block_key(&double_flower(colour));
            r.block_part(key, TallFlowerPart);
        }
        let fertilizer = r.item_key(FERTILIZER);
        r.item_part(fertilizer, FertilizerPart);
    }

    /// `ColorHandler`: each petal block's grey model takes its petal colour.
    fn register_block_tint_sources(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterBlockTintSourcesEvent<'_>,
    ) {
        for (index, colour) in COLOURS.into_iter().enumerate() {
            event.sources.register(
                vec![VanillaTint::Constant(petal_tint(index)).into()],
                vec![petal_block(colour)],
            );
        }
    }
}

fn in_tag(tags: &dyn Tags, tag: &OnceLock<TagKey>, state: BlockState) -> bool {
    tag.get()
        .is_some_and(|tag| state.is_in_tag(tags, tag.typed()) == Some(true))
}

/// `BotaniaFlowerBlock` and `BuriedPetalBlock` bone meal (`Flower:80–92`): with air above, the colour's tall flower.
struct GrowsTall {
    colour: &'static str,
}

#[mod_api::sunrise_part]
impl BlockPart for GrowsTall {
    fn is_valid_bonemeal_target(
        &self,
        level: LevelSide,
        event: &mut IsValidBonemealTargetEvent,
    ) -> Option<bool> {
        let (LevelSide::Server(host) | LevelSide::Client(host)) = level;
        let pos = event.pos;
        Some(
            host.block_state([pos.x, pos.y + 1, pos.z])
                .is_some_and(|above| in_tag(host.tags(), &AIR, above)),
        )
    }

    /// Upstream answers `isValidBonemealTarget` again, which just said yes.
    fn is_bonemeal_success(&self, _: &mut dyn LevelRandomHost, event: &mut IsBonemealSuccessEvent) {
        event.success = true;
    }

    /// `DoublePlantBlock.placeAt(level, tall.defaultBlockState(), pos, 3)`: the lower half here, the upper above.
    fn perform_bonemeal(&self, level: &mut dyn LevelWriteHost, event: &mut PerformBonemealEvent) {
        let tall = double_flower(self.colour);
        let (Some(lower), Some(upper)) = (
            level.block_state_id(&format!("{tall}[half=lower]")),
            level.block_state_id(&format!("{tall}[half=upper]")),
        ) else {
            return;
        };
        let pos = event.pos;
        level.set_block([pos.x, pos.y, pos.z], lower, UPDATE_ALL);
        level.set_block([pos.x, pos.y + 1, pos.z], upper, UPDATE_ALL);
    }
}

/// `BotaniaDoubleFlowerBlock.isValidBonemealTarget` is false, so bone meal does not pop a copy as the peony's would.
struct TallFlowerPart;

#[mod_api::sunrise_part]
impl BlockPart for TallFlowerPart {
    fn is_valid_bonemeal_target(
        &self,
        _: LevelSide,
        _: &mut IsValidBonemealTargetEvent,
    ) -> Option<bool> {
        Some(false)
    }
}

/// `FloralFertilizerItem.useOn`.
struct FertilizerPart;

#[mod_api::sunrise_part]
impl ItemPart for FertilizerPart {
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(_) => Some(InteractionResult::Success),
            HostSide::Server(host) => {
                fertilize(host, event);
                Some(InteractionResult::Consume)
            }
        }
    }
}

/// The cells around `origin` in `BlockPos.betweenClosed` order: x fastest, then y, then z.
fn fertilizer_area(origin: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    let [ox, oy, oz] = origin;
    (oz - RANGE..=oz + RANGE).flat_map(move |z| {
        (oy - RANGE_Y..=oy + RANGE_Y)
            .flat_map(move |y| (ox - RANGE..=ox + RANGE).map(move |x| [x, y, z]))
    })
}

/// `Fertilizer:42–99`, server side.
fn fertilize(host: &mut dyn ServerHost, event: &UseOnEvent<'_>) {
    let Some(player) = host.player(event.player) else {
        return;
    };
    let Some(level) = player.level(&*host) else {
        return;
    };
    let flowers = match MYSTICAL_FLOWERS
        .get()
        .map(|tag| host.tags().blocks(tag.typed()))
    {
        Some(TagMembers::Members(flowers)) => flowers,
        _ => Vec::new(),
    };
    let mut cells = if flowers.is_empty() {
        Vec::new()
    } else {
        candidates(&*host, level, event.pos)
    };
    let placed = level.with_random(host, |random| {
        let mut count = random.next_int_between_inclusive(5, 7);
        let mut placed = Vec::new();
        // Upstream decrements twice per flower (`:68`, `:80`), so 5–7 places 3–4.
        while count > 0 && !cells.is_empty() {
            count -= 1;
            let cell = cells.remove(random.next_int_bound(cells.len() as i32) as usize);
            let flower = flowers[random.next_int_bound(flowers.len() as i32) as usize];
            count -= 1;
            placed.push((cell, flower));
        }
        placed
    });
    for (cell, flower) in placed.unwrap_or_default() {
        if let Some(state) = host.block_state_default(flower) {
            let _ = level.set_block(host, cell, state, UPDATE_ALL);
        }
    }
    if let Some(body) = player.body(&*host) {
        let _ = LivingRef::new(body.entity()).set_hand_item(
            host,
            event.hand,
            event.stack.clone().shrink(1),
        );
    }
    send_wisps(host, level, event.pos);
}

/// Empty, loaded cells on `#minecraft:substrate_overworld` (1.20.1 `DIRT`); none where water evaporates (`ultraWarm`).
fn candidates(host: &dyn ServerHost, level: LevelRef, origin: [i32; 3]) -> Vec<[i32; 3]> {
    if level
        .dimension_type(host)
        .is_none_or(|dimension| dimension.water_evaporates)
    {
        return Vec::new();
    }
    let tags = host.tags();
    let state_at = |pos| level.block_state(host, pos);
    fertilizer_area(origin)
        .filter(|&[x, y, z]| {
            level.is_loaded(host, [x, y, z])
                && state_at([x, y, z]).is_some_and(|state| in_tag(tags, &AIR, state))
                && state_at([x, y - 1, z]).is_some_and(|below| in_tag(tags, &SUBSTRATE, below))
        })
        .collect()
}

/// `Fertilizer:91–99`: 15 wisps of random colour and size over the area, rising or sinking slowly.
fn send_wisps(host: &mut dyn ServerHost, level: LevelRef, origin: [i32; 3]) {
    let Some(wisp) = WISP.get() else {
        return;
    };
    let [ox, oy, oz] = origin.map(f64::from);
    // Upstream draws from `Math.random()` and the client's level random; the server's level random stands in.
    let wisps = level.with_random(host, |random| {
        (0..15)
            .map(|_| {
                let data = WispData::new(
                    0.15 + random.next_float() * 0.25,
                    random.next_float(),
                    random.next_float(),
                    random.next_float(),
                );
                let x = ox - 3.0 + f64::from(random.next_int_bound(7)) + random.next_double();
                let z = oz - 3.0 + f64::from(random.next_int_bound(7)) + random.next_double();
                let motion = random.next_double() * 0.1 - 0.05;
                (data, [x, oy + 1.0, z], motion)
            })
            .collect::<Vec<_>>()
    });
    for (data, at, motion) in wisps.unwrap_or_default() {
        // A zero count sends one particle moving along `spread` times `speed`: the wisp's own motion.
        level.send_particles(
            host,
            &wisp.options(data),
            None,
            at,
            [0.0, motion, 0.0],
            1.0,
            0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_area_is_seven_by_five_by_seven_in_between_closed_order() {
        let cells: Vec<_> = fertilizer_area([10, 64, -5]).collect();
        assert_eq!(cells.len(), 7 * 5 * 7);
        assert_eq!(cells[0], [7, 62, -8]);
        assert_eq!(cells[1], [8, 62, -8]);
        assert_eq!(cells[7], [7, 63, -8]);
        assert_eq!(cells[35], [7, 62, -7]);
        assert_eq!(*cells.last().unwrap(), [13, 66, -2]);
    }

    #[test]
    fn petal_tints_are_opaque_upstream_colours() {
        assert_eq!(petal_tint(0), 0xFFF0_FAFF);
        assert_eq!(petal_tint(14), 0xFFDD_111F);
        assert_eq!(PETAL_COLOURS[15], 2_498_088);
    }
}
