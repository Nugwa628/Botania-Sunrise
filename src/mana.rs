//! The mana traits every mana block implements, and the block-id lookup bursts and commands use.
use std::sync::OnceLock;

use mod_api::{BlockKey, Compound, Host, LevelRef, Registrar};

/// A block's mana as its saved compound holds it (upstream's `ManaReceiver`).
pub trait ManaReceiver {
    fn current_mana(&self) -> i32;

    fn capacity(&self) -> i32;

    /// Add `mana` (a negative amount drains), clamped to `0..=capacity`; answers the change.
    fn receive(&mut self, mana: i32) -> i32;

    fn is_full(&self) -> bool {
        self.current_mana() >= self.capacity()
    }

    /// `canReceiveManaFromBursts`: whether a spreader's burst may land here.
    fn can_receive_from_bursts(&self) -> bool {
        false
    }

    /// `/botania info`'s line, at `pos` and game time `time`.
    fn readout(&self, pos: [i32; 3], time: i64) -> String;
}

/// A receiver mana may also be drawn from (upstream's `ManaPool`).
pub trait ManaProvider: ManaReceiver {
    /// Take up to `max` mana out; answers what was taken.
    fn extract(&mut self, max: i32) -> i32;
}

/// A mana block type: its block id, its English name and how its saved compound reads.
pub struct ManaBlock {
    pub id: &'static str,
    pub name: &'static str,
    load: fn(&Compound) -> Box<dyn ManaReceiver>,
    key: OnceLock<BlockKey>,
    sibling: Option<&'static ManaBlock>,
}

impl ManaBlock {
    #[must_use]
    pub const fn new(
        id: &'static str,
        name: &'static str,
        load: fn(&Compound) -> Box<dyn ManaReceiver>,
    ) -> Self {
        Self {
            id,
            name,
            load,
            key: OnceLock::new(),
            sibling: None,
        }
    }

    /// Chain a variant block (a pulse spreader beside a mana spreader) that [`block_at`] and [`Self::is_at`] also answer for.
    #[must_use]
    pub const fn with_sibling(mut self, sibling: &'static ManaBlock) -> Self {
        self.sibling = Some(sibling);
        self
    }

    /// Resolve the block's key, and its siblings'; registration runs before any lookup.
    pub fn register(&self, r: &mut dyn Registrar) {
        let _ = self.key.set(r.block_key(self.id));
        if let Some(sibling) = self.sibling {
            sibling.register(r);
        }
    }

    /// Whether `pos` holds this block or one of its siblings, by key so a hot tick allocates nothing.
    #[must_use]
    pub fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        level
            .block(host, pos)
            .is_some_and(|found| self.owner_of(&found).is_some())
    }

    /// This block or the sibling whose key is `found`.
    fn owner_of<'a>(&'a self, found: &BlockKey) -> Option<&'a ManaBlock> {
        if self.key.get() == Some(found) {
            Some(self)
        } else {
            self.sibling?.owner_of(found)
        }
    }

    #[must_use]
    pub fn load(&self, nbt: &Compound) -> Box<dyn ManaReceiver> {
        (self.load)(nbt)
    }
}

/// The mana block at `pos`, among the content modules' [`ManaBlock`]s, with its saved mana.
#[must_use]
pub fn block_at(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
) -> Option<(&'static ManaBlock, Box<dyn ManaReceiver>)> {
    let found = level.block(host, pos)?;
    let block = crate::content::MODULES
        .iter()
        .filter_map(|module| module.mana_block())
        .find_map(|block| block.owner_of(&found))?;
    let nbt = host.block_entity(level, pos)?.data(host)?;
    Some((block, block.load(&nbt)))
}

/// The burst receiver at `pos`: a mana block that takes mana from bursts.
#[must_use]
pub fn receiver_at(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
) -> Option<Box<dyn ManaReceiver>> {
    block_at(host, level, pos)
        .map(|(_, receiver)| receiver)
        .filter(|receiver| receiver.can_receive_from_bursts())
}

/// What a burst finds at `pos` (`findManaReceiver`): `None` for no mana block, else whether it takes bursts right now ([`takes_burst`]).
#[must_use]
pub fn burst_target_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<bool> {
    block_at(host, level, pos).map(|(_, receiver)| takes_burst(&*receiver))
}

/// `tryShootBurst`'s receiver gate: it takes bursts now (an idle altar does not) and has room.
#[must_use]
pub fn takes_burst(receiver: &dyn ManaReceiver) -> bool {
    receiver.can_receive_from_bursts() && !receiver.is_full()
}

/// `Mth.hsvToRgb`.
#[must_use]
pub fn hsv_to_rgb(hue: f32, saturation: f32, value: f32) -> u32 {
    let sector = (hue * 6.0) as i32 % 6;
    let f = hue * 6.0 - sector as f32;
    let p = value * (1.0 - saturation);
    let q = value * (1.0 - f * saturation);
    let t = value * (1.0 - (1.0 - f) * saturation);
    let (r, g, b) = match sector {
        0 => (value, t, p),
        1 => (q, value, p),
        2 => (p, value, t),
        3 => (p, q, value),
        4 => (t, p, value),
        _ => (value, p, q),
    };
    let channel = |c: f32| ((c * 255.0) as i32).clamp(0, 255) as u32;
    channel(r) << 16 | channel(g) << 8 | channel(b)
}

/// Upstream's wand HUD primitives (`HUDHandler`, `RenderHelper`), shared by every mana block's `WandHudBlock::draw`.
pub mod hud {
    use mod_api::{DrawContext, GuiBlitRegion, Identifier, ItemKey, Text};

    /// `HUDHandler.manaBar`, a 256×256 sheet.
    pub const MANA_HUD: &str = "botania:textures/gui/mana_hud.png";
    const SHEET: [i32; 2] = [256, 256];
    const FONT: &str = "minecraft:default";
    const BOX: u32 = 0x4000_0000;

    /// `Font.drawString` makes a colour with no alpha bits opaque.
    #[must_use]
    pub const fn opaque(rgb: u32) -> u32 {
        if rgb & 0xFC00_0000 == 0 {
            rgb | 0xFF00_0000
        } else {
            rgb
        }
    }

    /// The GUI's integer centre, `getGuiScaledWidth() / 2` and `getGuiScaledHeight() / 2`.
    #[must_use]
    pub fn centre(draw: &dyn DrawContext) -> [i32; 2] {
        draw.size().map(|side| side as i32 / 2)
    }

    /// `Font.width` of `text`, whole pixels as Java's `int`.
    #[must_use]
    pub fn width(draw: &dyn DrawContext, text: &Text) -> i32 {
        draw.text_width_styled(text) as i32
    }

    /// `GuiGraphics.drawString(font, text, x, y, colour)`: with a shadow.
    pub fn text(draw: &mut dyn DrawContext, text: &Text, at: [i32; 2], rgb: u32) {
        let Ok(font) = Identifier::parse(FONT) else {
            return;
        };
        let _ = draw.text_with_font(&font, text, at.map(|c| c as f32), opaque(rgb), true);
    }

    /// `RenderHelper.renderHUDBox`: two fills of `0x40000000`, the second 2 pixels wider all round.
    pub fn hud_box(draw: &mut dyn DrawContext, [x0, y0, x1, y1]: [i32; 4]) {
        for grow in [0, 2] {
            let (x, y) = (x0 - grow, y0 - grow);
            let (w, h) = (x1 + grow - x, y1 + grow - y);
            draw.fill([x, y, w, h].map(|c| c as f32), BOX);
        }
    }

    /// `drawTexturedModalRect` from [`MANA_HUD`]: `src` at `uv`, drawn the same size at `at`, tinted `argb`.
    pub fn blit(draw: &mut dyn DrawContext, at: [i32; 2], uv: [i32; 2], src: [i32; 2], argb: u32) {
        let Ok(texture) = Identifier::parse(MANA_HUD) else {
            return;
        };
        let dst = [at[0], at[1], src[0], src[1]].map(|c| c as f32);
        let region = GuiBlitRegion::new(uv.map(|c| c as f32), src, SHEET);
        let _ = draw.draw_gui(&mut |canvas| canvas.texture(&texture, dst, region, argb));
    }

    /// `renderManaBar`'s filled width: `max(0, (int) (mana / max × 100))`, at least 1 while any mana is held.
    #[must_use]
    pub fn bar_fill(mana: i32, max: i32) -> i32 {
        let pct = ((f64::from(mana) / f64::from(max) * 100.0) as i32).max(0);
        if pct == 0 && mana > 0 { 1 } else { pct }
    }

    /// `renderManaBar` (`HUD:363–375`): the 102×5 frame, the 100×3 strip, then the strip tinted `rgb` to [`bar_fill`].
    pub fn mana_bar(draw: &mut dyn DrawContext, [x, y]: [i32; 2], rgb: u32, mana: i32, max: i32) {
        blit(draw, [x, y], [0, 0], [102, 5], 0xFFFF_FFFF);
        blit(draw, [x + 1, y + 1], [0, 5], [100, 3], 0xFFFF_FFFF);
        let fill = bar_fill(mana, max).min(100);
        if fill > 0 {
            blit(draw, [x + 1, y + 1], [0, 5], [fill, 3], 0xFF00_0000 | rgb);
        }
    }

    /// `drawSimpleManaHUD` (`HUD:317–331`): the name centred at `h/2 + 10`, the bar at `(w/2 − 51, h/2 + 20)`.
    pub fn simple_mana_hud(draw: &mut dyn DrawContext, rgb: u32, mana: i32, max: i32, name: &Text) {
        let [cx, cy] = centre(draw);
        let half = width(draw, name) / 2;
        text(draw, name, [cx - half, cy + 10], rgb);
        mana_bar(draw, [cx - 51, cy + 20], rgb, mana, max);
    }

    /// `drawComplexManaHUD` (`HUD:337–360`): the simple HUD, then `icon` and a ✔ or ✘ beside the bar.
    pub fn complex_mana_hud(
        draw: &mut dyn DrawContext,
        rgb: u32,
        mana: i32,
        max: i32,
        name: &Text,
        icon: Option<ItemKey>,
        valid: bool,
    ) {
        simple_mana_hud(draw, rgb, mana, max, name);
        let [cx, cy] = centre(draw);
        let x = cx + 51.max(width(draw, name) / 2) + 4;
        let y = cy + 12;
        if let Some(icon) = icon {
            draw.item(icon, [x as f32, y as f32], 16.0);
        }
        let (mark, shadow, colour) = if valid {
            ("✔", 0x004C00, 0x0BD20D)
        } else {
            ("✘", 0x4C0000, 0xD2080D)
        };
        let mark = Text::literal(mark);
        text(draw, &mark, [x + 10, y + 9], shadow);
        text(draw, &mark, [x + 10, y + 8], colour);
    }

    /// `RenderHelper.itemWithNameWidth`: the 16-pixel icon, a gap, then the name.
    #[must_use]
    pub fn item_with_name_width(draw: &dyn DrawContext, name: &Text) -> i32 {
        20 + width(draw, name)
    }

    /// `renderItemWithNameCentered`: `item` and its name, centred on the GUI, at `y`, the name in `rgb`.
    pub fn item_with_name_centered(
        draw: &mut dyn DrawContext,
        item: ItemKey,
        name: &Text,
        y: i32,
        rgb: u32,
    ) {
        let [cx, _] = centre(draw);
        let x = cx - item_with_name_width(draw, name) / 2;
        text(draw, name, [x + 20, y + 4], rgb);
        draw.item(item, [x as f32, y as f32], 16.0);
    }

    /// An item's name as it shows it (`ItemStack.getHoverName` of an unnamed stack), from its id.
    #[must_use]
    pub fn item_name(id: &str) -> Text {
        let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
        Text::translate(format!("item.{namespace}.{path}"), Vec::new())
    }

    /// A block's name as its item shows it (`new ItemStack(block).getHoverName()`), from its id.
    #[must_use]
    pub fn block_name(id: &str) -> Text {
        let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
        Text::translate(format!("block.{namespace}.{path}"), Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use mod_api::Tag;

    use super::{ManaReceiver, hud, takes_burst};
    use crate::content::flowers::GeneratingFlower;
    use crate::content::{endoflame, pool, spreader};
    use crate::runtime::{ENDOFLAME_MAX_MANA, Pool, Spreader};
    use crate::state::{KEY_MANA, compound, mana_field};

    /// A receiver that takes no bursts while idle, then does once it has mana (a Runic Altar).
    struct Altar(i32);

    impl ManaReceiver for Altar {
        fn current_mana(&self) -> i32 {
            self.0
        }

        fn capacity(&self) -> i32 {
            100
        }

        fn receive(&mut self, mana: i32) -> i32 {
            let before = self.0;
            self.0 = (self.0 + mana).clamp(0, 100);
            self.0 - before
        }

        fn can_receive_from_bursts(&self) -> bool {
            self.0 > 0
        }

        fn readout(&self, _: [i32; 3], _: i64) -> String {
            String::new()
        }
    }

    #[test]
    fn an_idle_receiver_takes_bursts_once_it_charges_and_never_when_full() {
        let mut altar = Altar(0);
        assert!(!takes_burst(&altar));
        altar.receive(40);
        assert!(takes_burst(&altar));
        altar.receive(60);
        assert!(!takes_burst(&altar));
    }

    #[test]
    fn an_empty_compound_is_a_fresh_block() {
        let empty = compound(Vec::new());
        let flower = endoflame::read(&empty);
        assert_eq!(
            flower.flower,
            GeneratingFlower {
                max_mana: ENDOFLAME_MAX_MANA,
                ..GeneratingFlower::default()
            }
        );
        assert_eq!(flower.burn_time, 0);
        assert_eq!(spreader::read(&empty).spreader, Spreader::new());
        assert_eq!(pool::read(&empty).pool, Pool::new());
        assert!(!pool::read(&empty).outputting);
        // A spreader nobody aimed fires west, upstream's (0, 0) rotation.
        assert_eq!(spreader::read(&empty).aim(), [-1, 0, 0]);
    }

    #[test]
    fn reads_clamp_to_capacity_and_refuse_negatives() {
        let nbt = compound(vec![
            (KEY_MANA, Tag::Int(5_000_000)),
            (endoflame::KEY_BURN_TIME, Tag::Int(-4)),
        ]);
        assert_eq!(endoflame::read(&nbt).flower.mana, 300);
        assert_eq!(endoflame::read(&nbt).burn_time, 0);
        assert_eq!(spreader::read(&nbt).spreader.mana, 1000);
        assert_eq!(pool::read(&nbt).pool.mana, 1_000_000);
        assert_eq!(pool::read(&mana_field(-1)).pool.mana, 0);
    }

    #[test]
    fn readouts_have_the_harness_format() {
        let pos = [1, 64, -3];
        let mut flower = endoflame::SavedEndoflame {
            flower: GeneratingFlower {
                mana: 12,
                max_mana: ENDOFLAME_MAX_MANA,
                binding: None,
                ticks_existed: 3,
            },
            burn_time: 800,
        };
        assert_eq!(
            endoflame::BLOCK
                .load(&compound(endoflame::fields(&flower)))
                .readout(pos, 7),
            "Endoflame at [1, 64, -3]: 12/300 mana, burn 800 ticks, binding none, t=7"
        );
        flower.flower.binding = Some([4, 64, -3]);
        assert_eq!(
            endoflame::BLOCK
                .load(&compound(endoflame::fields(&flower)))
                .readout(pos, 7),
            "Endoflame at [1, 64, -3]: 12/300 mana, burn 800 ticks, binding [4, 64, -3], t=7"
        );
        let mut aimed = compound(spreader::fields(&Spreader {
            mana: 40,
            can_shoot: false,
            ticks_left: 9,
            payload: 160,
            arrival: 160,
            ..Spreader::default()
        }));
        for (name, tag) in spreader::aim_fields([0, 0, 1]).iter() {
            aimed.insert(name.clone(), tag.clone());
        }
        assert_eq!(
            spreader::BLOCK.load(&aimed).readout(pos, 7),
            "Mana Spreader at [1, 64, -3]: 40/1000 mana, aim [0, 0, 1], in flight true, receiver none, rotation [90.0, 0.0], variant mana, lens none, t=7"
        );
        assert_eq!(
            pool::BLOCK.load(&mana_field(320)).readout(pos, 7),
            "Mana Pool at [1, 64, -3]: 320/1000000 mana, outputting false, t=7"
        );
    }

    #[test]
    fn the_hud_bar_fills_as_upstream_rounds() {
        assert_eq!(hud::bar_fill(0, 1_000_000), 0);
        assert_eq!(hud::bar_fill(1, 1_000_000), 1);
        assert_eq!(hud::bar_fill(42_420, 1_000_000), 4);
        assert_eq!(hud::bar_fill(300, 300), 100);
        assert_eq!(hud::opaque(0x0095FF), 0xFF00_95FF);
        assert_eq!(hud::opaque(0x4000_0000), 0x4000_0000);
    }
}
