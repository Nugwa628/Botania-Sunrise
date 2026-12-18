//! The Spark renderer, network particles and entity wand HUD (s6.md §1.7; lane s6-spark-render).
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use mod_api::text::TextStyle;
use mod_api::{
    AttachmentError, AttachmentKey, BlockEntityDrawContext, ClientHost, ClientTickPostEvent,
    DrawContext, EntityRef, EntityRenderAttachments, EntityRenderState, EntityRenderer,
    EntityTypeKey, ItemDisplayContext, ItemKey, ItemStack, LevelRef, RegisterEntityRenderersEvent,
    Registrar, RegistrationContext, ServerHost, Text,
};

use crate::client::hud::WandHudEntity;
use crate::client::pool_render::{hsv_to_rgb, java_next_int};
use crate::content::particles::{self, SparkleData, WispData};
use crate::content::petals::COLOURS;
use crate::content::spark::Upgrade;
use crate::mana::hud as bars;
use crate::module::BotaniaModule;

const KIND: &str = "botania:spark";

/// The spark item, then each augment, indexed by `Upgrade::ordinal`.
const ITEMS: [&str; 5] = [
    "botania:spark",
    "botania:spark_upgrade_dispersive",
    "botania:spark_upgrade_dominant",
    "botania:spark_upgrade_recessive",
    "botania:spark_upgrade_isolated",
];

const STAR_SPRITE: &str = "botania:item/corporea_spark_star";

/// `BaseSparkRenderer.renderIcon`'s quad, in `BlockEntityDrawContext::quad`'s corner order.
const QUAD: [[f32; 3]; 4] = [
    [-0.5, 0.75, 0.0],
    [-0.5, -0.25, 0.0],
    [0.5, -0.25, 0.0],
    [0.5, 0.75, 0.0],
];

/// `DyeColor.getTextureDiffuseColors` by id: the star and the mana flow.
const DIFFUSE: [u32; 16] = [
    0xF9_FFFE, 0xF9_801D, 0xC7_4EBD, 0x3A_B3DA, 0xFE_D83D, 0x80_C71F, 0xF3_8BAA, 0x47_4F52,
    0x9D_9D97, 0x16_9C9C, 0x89_32B8, 0x3C_44AA, 0x83_5432, 0x5E_7C16, 0xB0_2E26, 0x1D_1D21,
];

/// `DyeColor.getTextColor` by id: the HUD's text.
const TEXT: [u32; 16] = [
    0xFF_FFFF, 0xFF_681F, 0xFF_00FF, 0x9A_C0CD, 0xFF_FF00, 0xBF_FF00, 0xFF_69B4, 0x80_8080,
    0xD3_D3D3, 0x00_FFFF, 0xA0_20F0, 0x00_00FF, 0x8B_4513, 0x00_FF00, 0xFF_0000, 0x00_0000,
];

/// The synced part of a spark that the client draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SparkLook {
    pub network: i32,
    pub upgrade: Upgrade,
    pub invis: bool,
}

type LookReader =
    dyn Fn(&EntityRenderAttachments) -> Result<Option<SparkLook>, AttachmentError> + Send + Sync;

static READER: OnceLock<Box<LookReader>> = OnceLock::new();
static TYPE: OnceLock<EntityTypeKey> = OnceLock::new();
static ITEM_KEYS: OnceLock<[ItemKey; 5]> = OnceLock::new();

/// Looks by entity id with the ticks left to keep them: the HUD has no access to synced attachments.
type Seen = BTreeMap<u32, (SparkLook, u8)>;

static SEEN: Mutex<Seen> = Mutex::new(BTreeMap::new());
const SEEN_TICKS: u8 = 20;

/// The spark entity's registration hands over its synced attachment here; without it no spark draws.
pub fn bind_look<T: Send + Sync + 'static>(key: AttachmentKey<T>, look: fn(&T) -> SparkLook) {
    let _ = READER.set(Box::new(move |attachments| {
        Ok(attachments.get(&key)?.map(look))
    }));
}

fn seen() -> MutexGuard<'static, Seen> {
    SEEN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn age(seen: &mut Seen) {
    seen.retain(|_, (_, ticks)| {
        *ticks = ticks.saturating_sub(1);
        *ticks > 0
    });
}

/// An out-of-range network reads as white.
fn dye(network: i32) -> usize {
    usize::try_from(network)
        .ok()
        .filter(|id| *id < 16)
        .unwrap_or(0)
}

/// A network's colour as `0xRRGGBB` (`ColorHelper.getColorValue`).
#[must_use]
pub fn network_rgb(network: i32) -> u32 {
    DIFFUSE[dye(network)]
}

/// `ColorHelper.getColorLegibleOnGrayBackground`: four dark dyes are lightened.
#[must_use]
pub fn legible_rgb(network: i32) -> u32 {
    match dye(network) {
        7 => 0xA0_A0A0,
        11 => 0x66_66FF,
        12 => 0x8B_6543,
        15 => 0x80_8080,
        id => TEXT[id],
    }
}

/// The translation key of a network's colour name.
#[must_use]
pub fn colour_key(network: i32) -> String {
    format!("color.minecraft.{}", COLOURS[dye(network)])
}

/// `ManaSparkRenderer.getSpinningIcon`: the augment's rune.
#[must_use]
pub const fn rune_sprite(upgrade: Upgrade) -> Option<&'static str> {
    match upgrade {
        Upgrade::None => None,
        Upgrade::Dispersive => Some("botania:item/spark_upgrade_rune_dispersive"),
        Upgrade::Dominant => Some("botania:item/spark_upgrade_rune_dominant"),
        Upgrade::Recessive => Some("botania:item/spark_upgrade_rune_recessive"),
        Upgrade::Isolated => Some("botania:item/spark_upgrade_rune_isolated"),
    }
}

/// What moves in one frame of `BaseSparkRenderer`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub scale: f32,
    pub alpha: u8,
    pub star: [f32; 3],
    pub rune: [f32; 3],
}

/// Each spark's clock is offset by `new Random(entityId).nextInt(200)` ticks.
#[must_use]
pub fn frame(game_time: i64, partial: f32, id: u32, invis: bool) -> Frame {
    let phase = java_next_int(i64::from(id), 200);
    let time = f64::from((game_time % 24_000) as f32 + partial + phase as f32);
    let strength: f32 = if invis { 0.1 } else { 0.1 + 0.8 };
    let pulse = (0.7 + 0.3 * ((time / 5.0).sin() + 0.5) * 2.0) * f64::from(strength) * 255.0;
    let (sin, cos) = (time / 20.0).sin_cos();
    let orbit = |side: f64| {
        [
            (-0.02 + side * sin) as f32,
            (0.24 + side * cos) as f32,
            0.005,
        ]
    };
    Frame {
        scale: 0.75 + 0.1 * (time / 10.0).sin() as f32,
        // Upstream shifts the whole int into the top byte, so a pulse past 255 wraps round.
        alpha: pulse as i32 as u8,
        star: orbit(0.2),
        rune: orbit(-0.2),
    }
}

fn layer(draw: &mut dyn BlockEntityDrawContext, at: [f32; 3], sprite: &str, tint: u32) {
    draw.push();
    draw.translate(at);
    draw.scale([0.2; 3]);
    let _ = draw.quad(sprite, QUAD, [0.0, 0.0, 16.0, 16.0], tint);
    draw.pop();
}

struct SparkRenderer;

impl EntityRenderer for SparkRenderer {
    fn submit(
        &self,
        entity: &EntityRenderState,
        draw: &mut dyn BlockEntityDrawContext,
    ) -> Result<(), String> {
        let read = READER.get().ok_or("no synced spark state is bound")?;
        let items = ITEM_KEYS
            .get()
            .ok_or("the spark items are not registered")?;
        let Some(attachments) = &entity.attachments else {
            return Ok(());
        };
        let look = read(attachments)
            .map_err(|error| format!("spark state: {error:?}"))?
            .unwrap_or_default();
        seen().insert(entity.id, (look, SEEN_TICKS));

        let frame = frame(draw.game_time(), entity.partial, entity.id, look.invis);
        let [yaw, pitch, roll] = draw.view().camera_rotation();
        draw.push();
        draw.scale([frame.scale; 3]);
        draw.rotate_about([0.0, 1.0, 0.0], 180.0 - yaw, [0.0; 3]);
        draw.rotate_about([1.0, 0.0, 0.0], -pitch, [0.0; 3]);
        draw.rotate_about([0.0, 0.0, 1.0], -roll, [0.0; 3]);
        draw.unlit(true);

        draw.push();
        draw.translate([0.0, 0.25, 0.0]);
        // Only the item draw blends alpha; flattened so the extruded sides do not show.
        draw.scale([1.0, 1.0, 0.01]);
        let _ = draw.item_tinted(
            &ItemStack::of(items[0]),
            ItemDisplayContext::None,
            None,
            0,
            u32::from(frame.alpha) << 24 | 0xFF_FFFF,
        );
        draw.pop();

        // A sprite quad is always opaque, so the layers upstream fades to a tenth are left out.
        if !look.invis {
            layer(draw, frame.star, STAR_SPRITE, network_rgb(look.network));
            if let Some(sprite) = rune_sprite(look.upgrade) {
                layer(draw, frame.rune, sprite, 0xFF_FFFF);
            }
        }
        draw.pop();
        Ok(())
    }
}

fn channels(rgb: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| ((rgb >> shift) & 0xFF) as f32 / 255.0)
}

/// Box-Muller, standing in for `RandomSource.nextGaussian`.
fn gaussian(random: &mut impl FnMut() -> f64) -> f64 {
    (-2.0 * (1.0 - random()).ln()).sqrt() * (std::f64::consts::TAU * random()).cos()
}

/// `Eff` case 5: where one transfer's wisp starts, how it moves toward its target and how it looks.
fn flow_wisp(
    from: [f64; 3],
    to: [f64; 3],
    network: i32,
    mut random: impl FnMut() -> f64,
) -> ([f64; 3], [f64; 3], WispData) {
    let mut near = |at: [f64; 3]| at.map(|c| c + (random() - 0.5) * 0.45);
    let (start, end) = (near(from), near(to));
    let motion = std::array::from_fn(|i| (end[i] - start[i]) * f64::from(0.04_f32));
    let mut rgb = channels(network_rgb(network));
    if random() < 0.25 {
        rgb = rgb.map(|c| c + 0.2 * gaussian(&mut random) as f32);
    }
    let [r, g, b] = rgb;
    let size = 0.125 + 0.125 * random() as f32;
    (start, motion, WispData::new(size, r, g, b))
}

/// Mana moving between the entity centres `from` and `to`, sent to the players nearby.
pub fn mana_flow(
    host: &mut dyn ServerHost,
    level: LevelRef,
    from: [f64; 3],
    to: [f64; 3],
    network: i32,
) {
    let Some(wisp) = particles::WISP.get() else {
        return;
    };
    let (at, motion, data) = flow_wisp(from, to, network, particles::math_random);
    level.send_particles(host, &wisp.options(data), None, at, motion, 1.0, 0);
}

/// `Eff` case 4: a sparkle every 0.1 block from `from` toward `to`, one turn of the hue from `phase`.
fn indicator_sparkles(
    from: [f64; 3],
    to: [f64; 3],
    phase: f32,
) -> impl Iterator<Item = ([f64; 3], SparkleData)> {
    let diff: [f64; 3] = std::array::from_fn(|i| to[i] - from[i]);
    let length = diff.iter().map(|c| c * c).sum::<f64>().sqrt();
    let count = (length / 0.1) as i32;
    (0..count).map(move |step| {
        let at = std::array::from_fn(|i| from[i] + diff[i] / length * 0.1 * f64::from(step));
        let hue = step as f32 * (1.0 / count as f32) + phase;
        let [r, g, b] =
            channels(hsv_to_rgb(hue - hue.floor(), 1.0, 1.0)).map(|c| (c + 0.4).min(1.0));
        let data = SparkleData {
            size: 1.0,
            r,
            g,
            b,
            m: 12,
        };
        (at, data)
    })
}

/// The wand's network line between two spark centres; level-wide, not to the clicker only (row 6X3).
pub fn network_indicator(host: &mut dyn ServerHost, level: LevelRef, from: [f64; 3], to: [f64; 3]) {
    let Some(sparkle) = particles::SPARKLE.get() else {
        return;
    };
    for (at, data) in indicator_sparkles(from, to, particles::math_random() as f32) {
        level.send_particles(host, &sparkle.options(data), None, at, [0.0; 3], 0.0, 0);
    }
}

/// `ManaSparkEntity$WandHud`'s box and rows, as offsets from the GUI centre's y.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SparkLayout {
    pub width: i32,
    pub height: i32,
    pub augment_y: Option<i32>,
    pub colour_y: i32,
}

impl SparkLayout {
    pub const SPARK_Y: i32 = 10;

    /// The item widths are `itemWithNameWidth`; the augment row is there only with an augment.
    #[must_use]
    pub fn of(colour_width: i32, spark_width: i32, augment_width: Option<i32>) -> Self {
        let augment = augment_width.is_some();
        Self {
            width: 4 + colour_width
                .max(spark_width)
                .max(augment_width.unwrap_or(0)),
            height: if augment { 50 } else { 30 },
            augment_y: augment.then_some(28),
            colour_y: if augment { 46 } else { 28 },
        }
    }

    /// The box `[x0, y0, x1, y1]` around a GUI centred at `[cx, cy]`.
    #[must_use]
    pub const fn rect(self, [cx, cy]: [i32; 2]) -> [i32; 4] {
        [
            cx - self.width / 2,
            cy + 8,
            cx + self.width / 2,
            cy + 8 + self.height,
        ]
    }
}

struct SparkHud;

impl WandHudEntity for SparkHud {
    fn is(&self, kind: EntityTypeKey) -> bool {
        TYPE.get() == Some(&kind)
    }

    fn draw(&self, _: &dyn ClientHost, draw: &mut dyn DrawContext, _: LevelRef, entity: EntityRef) {
        let Some(look) = seen().get(&entity.id().get()).map(|(look, _)| *look) else {
            return;
        };
        let Some(items) = ITEM_KEYS.get() else {
            return;
        };
        let row = |slot: usize| (items[slot], bars::item_name(ITEMS[slot]));
        let (spark, spark_name) = row(0);
        let augment = (look.upgrade != Upgrade::None).then(|| row(look.upgrade as usize));
        let mut italic = TextStyle::default();
        italic.italic = Some(true);
        let colour_name = Text::translate(colour_key(look.network), Vec::new()).with_style(italic);

        let layout = SparkLayout::of(
            bars::width(draw, &colour_name),
            bars::item_with_name_width(draw, &spark_name),
            augment
                .as_ref()
                .map(|(_, name)| bars::item_with_name_width(draw, name)),
        );
        let [cx, cy] = bars::centre(draw);
        let colour = legible_rgb(look.network);
        bars::hud_box(draw, layout.rect([cx, cy]));
        let spark_y = cy + SparkLayout::SPARK_Y;
        bars::item_with_name_centered(draw, spark, &spark_name, spark_y, colour);
        if let (Some((item, name)), Some(y)) = (augment, layout.augment_y) {
            bars::item_with_name_centered(draw, item, &name, cy + y, colour);
        }
        let x = cx - bars::width(draw, &colour_name) / 2;
        bars::text(draw, &colour_name, [x, cy + layout.colour_y], colour);
    }
}

pub struct SparkRenderModule;

impl BotaniaModule for SparkRenderModule {
    fn wand_hud_entity(&self) -> Option<&'static dyn WandHudEntity> {
        Some(&SparkHud)
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = TYPE.set(r.entity_type_key(KIND));
        let _ = ITEM_KEYS.set(ITEMS.map(|id| r.item_key(id)));
    }

    fn register_entity_renderers(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterEntityRenderersEvent<'_>,
    ) {
        event
            .renderers
            .register(KIND.to_owned(), Arc::new(SparkRenderer));
    }

    fn client_tick_post(&self, _: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        age(&mut seen());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_augment_has_its_rune_and_item() {
        assert_eq!(rune_sprite(Upgrade::None), None);
        for (upgrade, name) in [
            (Upgrade::Dispersive, "dispersive"),
            (Upgrade::Dominant, "dominant"),
            (Upgrade::Recessive, "recessive"),
            (Upgrade::Isolated, "isolated"),
        ] {
            assert_eq!(
                rune_sprite(upgrade),
                Some(format!("botania:item/spark_upgrade_rune_{name}").as_str())
            );
            assert_eq!(
                ITEMS[upgrade as usize],
                format!("botania:spark_upgrade_{name}")
            );
        }
        assert_eq!(ITEMS[Upgrade::None as usize], KIND);
    }

    #[test]
    fn networks_map_to_dye_colours_and_out_of_range_reads_white() {
        assert_eq!(network_rgb(0), 0xF9FFFE);
        assert_eq!(network_rgb(14), 0xB02E26);
        assert_eq!(colour_key(3), "color.minecraft.light_blue");
        for bad in [-1, 16, i32::MAX] {
            assert_eq!(network_rgb(bad), network_rgb(0));
            assert_eq!(colour_key(bad), "color.minecraft.white");
        }
    }

    #[test]
    fn the_hud_lightens_the_four_dark_dyes_only() {
        assert_eq!(legible_rgb(15), 0x808080);
        assert_eq!(legible_rgb(7), 0xA0A0A0);
        assert_eq!(legible_rgb(11), 0x6666FF);
        assert_eq!(legible_rgb(12), 0x8B6543);
        assert_eq!(legible_rgb(0), 0xFFFFFF);
        assert_eq!(legible_rgb(14), 0xFF0000);
    }

    /// The frame at which entity `id`'s own clock reads `time`.
    fn at_clock(time: i64, id: u32) -> Frame {
        frame(
            time - i64::from(java_next_int(i64::from(id), 200)),
            0.0,
            id,
            false,
        )
    }

    #[test]
    fn the_frame_runs_on_the_entity_s_own_clock() {
        assert_eq!(frame(100, 0.5, 7, false), frame(24_100, 0.5, 7, false));
        assert_ne!(java_next_int(7, 200), java_next_int(8, 200));
        assert_ne!(frame(100, 0.0, 7, false), frame(100, 0.0, 8, false));
    }

    #[test]
    fn the_star_and_rune_orbit_opposite_each_other() {
        let f = at_clock(0, 3);
        assert_eq!(f.star, [-0.02, 0.44, 0.005]);
        assert_eq!(f.rune, [-0.02, 0.04, 0.005]);
        assert_eq!(f.scale, 0.75);
    }

    #[test]
    fn the_alpha_pulse_wraps_past_255_and_is_faint_when_invisible() {
        assert_eq!(at_clock(0, 3).alpha, 229);
        // At t = 8, sin(t / 5) is near 1: the pulse is 367, whose low byte is 111.
        assert_eq!(at_clock(8, 3).alpha, 111);
        for time in 0..400 {
            let alpha = frame(time, 0.0, 3, true).alpha;
            assert!((10..=41).contains(&alpha), "{alpha}");
        }
    }

    #[test]
    fn a_flow_wisp_heads_for_its_target_in_the_network_colour() {
        let (at, motion, data) = flow_wisp([1.0, 2.0, 3.0], [5.0, 2.0, 3.0], 14, || 0.5);
        assert_eq!(at, [1.0, 2.0, 3.0]);
        assert!((motion[0] - 0.16).abs() < 1e-6);
        assert_eq!([motion[1], motion[2]], [0.0, 0.0]);
        let [r, g, b] = channels(0xB02E26);
        assert_eq!((data.r, data.g, data.b), (r, g, b));
        assert_eq!(data.size, 0.1875);
    }

    #[test]
    fn a_flow_wisp_starts_within_the_jitter_and_may_shift_colour() {
        let (at, _, data) = flow_wisp([0.0; 3], [0.0; 3], 0, || 0.0);
        assert_eq!(at, [-0.225; 3]);
        assert_eq!(data.size, 0.125);
        let (at, _, _) = flow_wisp([0.0; 3], [0.0; 3], 0, || 0.999_999);
        assert!(at.iter().all(|c| *c < 0.225 && *c > 0.224), "{at:?}");
        let mut draws = [0.5; 6]
            .into_iter()
            .chain([0.1, 0.5, 0.0, 0.5, 0.0, 0.5, 0.0, 0.0]);
        let (_, _, shifted) = flow_wisp([0.0; 3], [0.0; 3], 14, || draws.next().unwrap_or(0.0));
        assert!(shifted.r > channels(0xB02E26)[0]);
    }

    #[test]
    fn the_indicator_sparkles_every_tenth_of_a_block_through_one_hue_turn() {
        let line: Vec<_> = indicator_sparkles([0.0; 3], [0.0, 0.0, 1.25], 0.0).collect();
        assert_eq!(line.len(), 12);
        assert_eq!(line[0].0, [0.0; 3]);
        assert!((line[11].0[2] - 1.1).abs() < 1e-9);
        let first = line[0].1;
        assert_eq!((first.size, first.m), (1.0, 12));
        assert_eq!((first.r, first.g, first.b), (1.0, 0.4, 0.4));
        let half = line[6].1;
        assert_eq!((half.r, half.g, half.b), (0.4, 1.0, 1.0));
        assert_eq!(indicator_sparkles([1.0; 3], [1.0; 3], 0.5).count(), 0);
    }

    #[test]
    fn a_plain_spark_hud_has_two_rows() {
        let layout = SparkLayout::of(30, 52, None);
        assert_eq!((layout.width, layout.height), (56, 30));
        assert_eq!((layout.augment_y, layout.colour_y), (None, 28));
        assert_eq!(layout.rect([200, 100]), [172, 108, 228, 138]);
    }

    #[test]
    fn an_augment_adds_a_row_and_widens_the_box() {
        let layout = SparkLayout::of(30, 52, Some(141));
        assert_eq!((layout.width, layout.height), (145, 50));
        assert_eq!((layout.augment_y, layout.colour_y), (Some(28), 46));
        assert_eq!(layout.rect([200, 100]), [128, 108, 272, 158]);
        assert_eq!(SparkLayout::of(90, 52, None).width, 94);
    }

    #[test]
    fn a_cached_look_lasts_twenty_ticks_without_a_new_frame() {
        let mut seen = Seen::new();
        seen.insert(4, (SparkLook::default(), SEEN_TICKS));
        for _ in 1..SEEN_TICKS {
            age(&mut seen);
        }
        assert!(seen.contains_key(&4));
        age(&mut seen);
        assert!(seen.is_empty());
    }
}
