//! Mana Tablet, Mana Mirror, Bands of Mana and Bands of Aura (docs/slices/s7.md §1.4, §4; lane s7-mana-items).
use mod_api::text::TextStyle;
use mod_api::{
    BlockPos, ClientHost, Component, GlobalPos, Host, HostSide, HostTransaction, Identifier,
    InteractionResult, InventoryTickEvent, ItemBarEvent, ItemPart, ItemPlace, LevelRef, PlayerRef,
    Registrar, RegistrationContext, ServerHost, SoundSource, Tag, Text, TooltipComponent,
    TooltipComponentData, TooltipEvent, TooltipImageEvent, UseOnEvent,
};

use crate::content::{pool, wand};
use crate::mana::{ManaReceiver, hsv_to_rgb};
use crate::mana_item::{self, ManaData, ManaItem, ManaItemComponent, OFFHAND_SLOT, Source};
use crate::module::BotaniaModule;
use crate::state;

pub const TABLET_ID: &str = "botania:mana_tablet";
pub const MIRROR_ID: &str = "botania:mana_mirror";
pub const BAND_ID: &str = "botania:mana_ring";
pub const GREATER_BAND_ID: &str = "botania:mana_ring_greater";
pub const AURA_ID: &str = "botania:aura_ring";
pub const GREATER_AURA_ID: &str = "botania:aura_ring_greater";
pub const TERRA_PICK_ID: &str = "botania:terra_pick";

pub const TABLET_MAX_MANA: i32 = 500_000;
pub const CREATIVE_TABLET_MAX_MANA: i32 = 501_000;
/// A mirror's `maxMana` before its first tick against a pool.
pub const MIRROR_DEFAULT_MAX_MANA: i32 = 1_000_000;
pub const BAND_MAX_MANA: i32 = 500_000;
pub const GREATER_BAND_MAX_MANA: i32 = 2_000_000;

/// What a Band of Aura hands out each time it is due.
pub const AURA_MANA: i32 = 5;
pub const AURA_INTERVAL: i32 = 50;
pub const GREATER_AURA_INTERVAL: i32 = 10;

const CREATIVE_LINE: &str = "botaniamisc.creative";
const EPIC: &str = "epic";

static TABLET: Tablet = Tablet;
static MIRROR: Mirror = Mirror;
static BAND: Band = Band {
    id: BAND_ID,
    max: BAND_MAX_MANA,
};
static GREATER_BAND: Band = Band {
    id: GREATER_BAND_ID,
    max: GREATER_BAND_MAX_MANA,
};
static TERRA_PICK: TerraPickMana = TerraPickMana;

/// Every mana item; [`crate::mana_item::mana_item`] looks ids up here.
pub const ALL: &[&dyn ManaItem] = &[&TABLET, &MIRROR, &BAND, &GREATER_BAND, &TERRA_PICK];

/// The tooltip image of a mana item (upstream's `ManaBarTooltip`), drawn by the client's factory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ManaBarTooltip {
    pub fraction: f32,
}

impl TooltipComponentData for ManaBarTooltip {}

/// `getFractionForDisplay`: mana over maximum.
#[must_use]
pub fn fraction(item: &dyn ManaItem, data: &ManaData, count: i32) -> f32 {
    let max = item.max_mana(data, count);
    if max <= 0 {
        return 0.0;
    }
    item.mana(data, count) as f32 / max as f32
}

/// The item bar as `(width of 13, RGB)`, or `None` where upstream hides it.
#[must_use]
pub fn bar(item: &dyn ManaItem, data: &ManaData, count: i32) -> Option<(i32, u32)> {
    item.bar_visible(data).then(|| {
        let fraction = fraction(item, data, count);
        let width = (13.0 * fraction).round() as i32;
        (width, hsv_to_rgb(fraction / 3.0, 1.0, 1.0))
    })
}

/// The per-item `mana` after the whole stack takes `n`, clamped to `0..=max × count`.
fn stored_after(mana: i32, count: i32, n: i32, max: i32) -> i32 {
    let count = i64::from(count.max(1));
    let total = (i64::from(mana) * count + i64::from(n)).clamp(0, i64::from(max) * count);
    (total / count) as i32
}

struct Tablet;

impl ManaItem for Tablet {
    fn id(&self) -> &'static str {
        TABLET_ID
    }

    fn mana(&self, d: &ManaData, count: i32) -> i32 {
        if d.creative {
            self.max_mana(d, count)
        } else {
            d.mana.saturating_mul(count)
        }
    }

    fn max_mana(&self, d: &ManaData, count: i32) -> i32 {
        let max = if d.creative {
            CREATIVE_TABLET_MAX_MANA
        } else {
            TABLET_MAX_MANA
        };
        max.saturating_mul(count)
    }

    fn add_mana(&self, d: &mut ManaData, count: i32, n: i32) {
        if !d.creative {
            d.mana = stored_after(d.mana, count, n, TABLET_MAX_MANA);
        }
    }

    fn can_receive_from_pool(&self, d: &ManaData) -> bool {
        !d.one_use
    }

    fn can_receive_from(&self, d: &ManaData, source: Source<'_>) -> bool {
        match source {
            Source::Pool => self.can_receive_from_pool(d),
            Source::Item(_) | Source::Spark => !d.creative,
        }
    }

    fn can_export_to_pool(&self, _: &ManaData) -> bool {
        true
    }

    fn can_export_to_item(&self, _: &ManaData) -> bool {
        true
    }

    fn bar_visible(&self, d: &ManaData) -> bool {
        !d.creative
    }
}

/// A mirror holds a copy of its pool's mana, and owes the pool every change in `manaBacklog`.
struct Mirror;

impl ManaItem for Mirror {
    fn id(&self) -> &'static str {
        MIRROR_ID
    }

    fn mana(&self, d: &ManaData, _: i32) -> i32 {
        d.mana
    }

    fn max_mana(&self, d: &ManaData, _: i32) -> i32 {
        d.max_mana.unwrap_or(MIRROR_DEFAULT_MAX_MANA)
    }

    fn add_mana(&self, d: &mut ManaData, _: i32, n: i32) {
        d.mana = d.mana.saturating_add(n).max(0);
        d.backlog = d.backlog.saturating_add(n);
    }

    fn can_receive_from_pool(&self, _: &ManaData) -> bool {
        false
    }

    fn can_receive_from(&self, _: &ManaData, _: Source<'_>) -> bool {
        false
    }

    fn can_export_to_pool(&self, _: &ManaData) -> bool {
        false
    }

    fn can_export_to_item(&self, _: &ManaData) -> bool {
        true
    }

    fn bar_visible(&self, _: &ManaData) -> bool {
        true
    }
}

struct Band {
    id: &'static str,
    max: i32,
}

/// Terra Shatterer mana storage: capacity `i32::MAX`, accepts mana from pools, never exports (s10.md §7.3).
struct TerraPickMana;

impl ManaItem for TerraPickMana {
    fn id(&self) -> &'static str {
        TERRA_PICK_ID
    }

    fn mana(&self, d: &ManaData, _: i32) -> i32 {
        d.mana
    }

    fn max_mana(&self, _: &ManaData, _: i32) -> i32 {
        i32::MAX
    }

    fn add_mana(&self, d: &mut ManaData, _: i32, n: i32) {
        d.mana = d.mana.saturating_add(n).max(0);
    }

    fn can_receive_from_pool(&self, _: &ManaData) -> bool {
        true
    }

    fn can_receive_from(&self, _: &ManaData, source: Source<'_>) -> bool {
        matches!(source, Source::Pool)
    }

    fn can_export_to_pool(&self, _: &ManaData) -> bool {
        false
    }

    fn can_export_to_item(&self, _: &ManaData) -> bool {
        false
    }

    fn bar_visible(&self, _: &ManaData) -> bool {
        false
    }
}

impl ManaItem for Band {
    fn id(&self) -> &'static str {
        self.id
    }

    fn mana(&self, d: &ManaData, count: i32) -> i32 {
        d.mana.saturating_mul(count)
    }

    fn max_mana(&self, _: &ManaData, count: i32) -> i32 {
        self.max.saturating_mul(count)
    }

    fn add_mana(&self, d: &mut ManaData, count: i32, n: i32) {
        d.mana = stored_after(d.mana, count, n, self.max);
    }

    fn can_receive_from_pool(&self, _: &ManaData) -> bool {
        true
    }

    fn can_receive_from(&self, _: &ManaData, _: Source<'_>) -> bool {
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

/// The item bar and tooltip image every mana item shares.
struct DisplayPart(&'static dyn ManaItem);

#[mod_api::sunrise_part]
impl ItemPart for DisplayPart {
    fn item_bar(&self, _: &dyn ClientHost, event: &mut ItemBarEvent<'_>) {
        let data = mana_item::read(event.stack);
        *event.bar = bar(self.0, &data, event.stack.count() as i32);
    }

    fn tooltip_image(
        &self,
        _: &dyn ClientHost,
        event: &mut TooltipImageEvent<'_>,
    ) -> Option<TooltipComponent> {
        let data = mana_item::read(event.stack);
        Some(TooltipComponent::custom(ManaBarTooltip {
            fraction: fraction(self.0, &data, event.stack.count() as i32),
        }))
    }
}

/// `minecraft:rarity`, which a creative tablet carries as a stack override.
struct RarityComponent;

impl Component for RarityComponent {
    type Value = String;

    fn id(&self) -> &str {
        "minecraft:rarity"
    }

    fn decode(&self, value: &Tag) -> Option<String> {
        match value {
            Tag::String(name) => name.to_string().ok(),
            _ => None,
        }
    }

    fn encode(&self, value: String) -> Tag {
        Tag::String(value.as_str().into())
    }
}

/// The creative tablet's "Creative" line and EPIC rarity.
struct TabletPart;

#[mod_api::sunrise_part]
impl ItemPart for TabletPart {
    fn tooltip(&self, _: &dyn ClientHost, event: &mut TooltipEvent<'_, '_>) {
        if !mana_item::read(event.stack).creative {
            return;
        }
        let mut style = TextStyle::default();
        style.color = Some("gray".into());
        let text = Text::translate(CREATIVE_LINE, Vec::new()).with_style(style);
        let _ = event.lines.push((text, u32::MAX));
    }

    // Rarity is a vanilla component, so it is written onto the stack once the tablet turns up creative.
    fn inventory_tick(&self, host: &mut dyn ServerHost, event: &mut InventoryTickEvent<'_>) {
        let place = event.place;
        let missing = place.with_stack(host, |stack| {
            stack.get(&ManaItemComponent).is_some_and(|d| d.creative)
                && stack.get(&RarityComponent).as_deref() != Some(EPIC)
        });
        if missing != Some(true) {
            return;
        }
        let _ = host.transaction(|host, tx| {
            place.edit(host, tx, |editor| {
                let _ = editor.set(&RarityComponent, EPIC.to_owned());
            })
        });
    }
}

/// One mirror tick against its bound pool, if one is there; answers whether the pool changed.
fn sync_mirror(data: &mut ManaData, pool: Option<&mut pool::SavedPool>) -> bool {
    let Some(pool) = pool else {
        data.mana = 0;
        return false;
    };
    let moved = pool.receive(data.backlog);
    data.backlog = 0;
    data.mana = pool.current_mana();
    data.max_mana = Some(pool.capacity());
    moved != 0
}

/// The pool `bound` names, if its dimension and chunk are loaded and a pool still stands there.
fn bound_pool(host: &dyn Host, bound: &GlobalPos) -> Option<(LevelRef, pool::SavedPool)> {
    let level = host.level(&bound.dimension().to_string())?;
    let pos = block_coords(bound.pos());
    let variant = pool::variant_at(host, level, pos)?;
    let nbt = host.block_entity(level, pos)?.data(host)?;
    Some((level, pool::read_variant(&nbt, variant)))
}

fn block_coords(pos: BlockPos) -> [i32; 3] {
    [pos.x, pos.y, pos.z]
}

/// A sneaking player clicking a pool, the one click the mirror takes.
fn binding_click(host: &dyn Host, event: &UseOnEvent<'_>) -> Option<(PlayerRef, LevelRef)> {
    let player = host.player(event.player)?;
    if player.is_secondary_use_active(host) != Some(true) {
        return None;
    }
    let level = player.level(host)?;
    pool::is_pool_at(host, level, event.pos).then_some((player, level))
}

fn bind(host: &mut dyn ServerHost, event: &UseOnEvent<'_>) -> Option<InteractionResult> {
    let (player, level) = binding_click(&*host, event)?;
    let dimension = Identifier::parse(level.dimension().id(&*host)?).ok()?;
    let [x, y, z] = event.pos;
    let bound = GlobalPos::new(dimension, BlockPos::new(x, y, z));
    let hand = ItemPlace::PlayerHand {
        player: event.player,
        hand: event.hand,
    };
    if !mana_item::edit(&hand, host, |data| data.pos = Some(bound)) {
        return Some(InteractionResult::Fail);
    }
    let at = player.body(&*host)?.entity().position(&*host)?;
    level.play_sound(host, wand::DING, at, SoundSource::Players, 1.0, 1.0, None);
    Some(InteractionResult::Success)
}

struct MirrorPart;

#[mod_api::sunrise_part]
impl ItemPart for MirrorPart {
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Server(host) => bind(host, event),
            HostSide::Client(host) => {
                binding_click(host, event).map(|_| InteractionResult::Success)
            }
        }
    }

    fn inventory_tick(&self, host: &mut dyn ServerHost, event: &mut InventoryTickEvent<'_>) {
        let Some(before) = event
            .place
            .with_stack(host, |stack| mana_item::read_view(&stack))
        else {
            return;
        };
        let Some(bound) = &before.pos else {
            return;
        };
        let mut found = bound_pool(&*host, bound);
        let mut after = before.clone();
        if sync_mirror(&mut after, found.as_mut().map(|(_, pool)| pool))
            && let Some((level, pool)) = &found
        {
            let mana = state::mana_field(pool.pool.mana);
            // An unwritten pool keeps the backlog owed for the next tick.
            if !state::merge_data(host, *level, block_coords(bound.pos()), mana) {
                return;
            }
        }
        if after != before {
            mana_item::edit(event.place, host, |data| *data = after);
        }
    }
}

/// Whether a Band of Aura in `slot` pays out on the player's `tick`; it works from the inventory and off hand.
fn aura_due(slot: i32, tick: i32, interval: i32) -> bool {
    (slot == OFFHAND_SLOT || (0..36).contains(&slot)) && tick % interval == 0
}

struct AuraPart {
    interval: i32,
}

#[mod_api::sunrise_part]
impl ItemPart for AuraPart {
    fn inventory_tick(&self, host: &mut dyn ServerHost, event: &mut InventoryTickEvent<'_>) {
        let ItemPlace::PlayerSlot { player, .. } = event.place else {
            return;
        };
        let Some(player) = host.player(*player) else {
            return;
        };
        let Some(tick) = player
            .body(&*host)
            .and_then(|b| b.entity().tick_count(&*host))
        else {
            return;
        };
        if aura_due(event.slot, tick, self.interval) {
            mana_item::dispatch_mana_exact(host, Some(event.place), player, AURA_MANA, true);
        }
    }
}

pub struct ManaItemsModule;

impl BotaniaModule for ManaItemsModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for item in ALL {
            let key = r.item_key(item.id());
            r.item_part(key, DisplayPart(*item));
        }
        let tablet = r.item_key(TABLET_ID);
        r.item_part(tablet, TabletPart);
        let mirror = r.item_key(MIRROR_ID);
        r.item_part(mirror, MirrorPart);
        for (id, interval) in [
            (AURA_ID, AURA_INTERVAL),
            (GREATER_AURA_ID, GREATER_AURA_INTERVAL),
        ] {
            let key = r.item_key(id);
            r.item_part(key, AuraPart { interval });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::pool::{SavedPool, Variant};
    use crate::mana_item::mana_item;

    fn item(id: &str) -> &'static dyn ManaItem {
        mana_item(id).expect("registered mana item")
    }

    fn holding(mana: i32) -> ManaData {
        ManaData {
            mana,
            ..ManaData::default()
        }
    }

    fn creative() -> ManaData {
        ManaData {
            creative: true,
            ..ManaData::default()
        }
    }

    #[test]
    fn the_registry_holds_the_four_mana_items_and_no_aura_band() {
        let ids: Vec<_> = ALL.iter().map(|item| item.id()).collect();
        assert_eq!(
            ids,
            [
                TABLET_ID,
                MIRROR_ID,
                BAND_ID,
                GREATER_BAND_ID,
                TERRA_PICK_ID
            ]
        );
        assert!(mana_item(AURA_ID).is_none());
        assert!(mana_item(GREATER_AURA_ID).is_none());
    }

    #[test]
    fn tablet_and_bands_clamp_to_their_capacity() {
        for (id, max) in [
            (TABLET_ID, 500_000),
            (BAND_ID, 500_000),
            (GREATER_BAND_ID, 2_000_000),
        ] {
            let item = item(id);
            let mut data = ManaData::default();
            assert_eq!(item.max_mana(&data, 1), max);
            item.add_mana(&mut data, 1, i32::MAX);
            assert_eq!(item.mana(&data, 1), max);
            item.add_mana(&mut data, 1, -1_000);
            assert_eq!(data.mana, max - 1_000);
            item.add_mana(&mut data, 1, i32::MIN);
            assert_eq!(data.mana, 0);
            assert_eq!(data.backlog, 0);
        }
    }

    #[test]
    fn a_stack_shares_its_mana_across_its_count() {
        let tablet = item(TABLET_ID);
        let mut data = holding(100);
        assert_eq!(tablet.mana(&data, 3), 300);
        assert_eq!(tablet.max_mana(&data, 3), 1_500_000);
        tablet.add_mana(&mut data, 3, 10);
        assert_eq!(data.mana, 103);
    }

    #[test]
    fn a_creative_tablet_reports_501000_and_never_changes() {
        let tablet = item(TABLET_ID);
        let mut data = creative();
        for n in [-1_000, 1_000, i32::MIN] {
            tablet.add_mana(&mut data, 1, n);
            assert_eq!(data, creative());
        }
        assert_eq!(tablet.mana(&data, 1), 501_000);
        assert_eq!(tablet.max_mana(&data, 1), 501_000);
    }

    #[test]
    fn tablet_flags_follow_creative_and_one_use() {
        let tablet = item(TABLET_ID);
        let one_use = ManaData {
            one_use: true,
            ..ManaData::default()
        };
        for data in [ManaData::default(), creative(), one_use.clone()] {
            assert!(tablet.can_export_to_pool(&data));
            assert!(tablet.can_export_to_item(&data));
            assert_eq!(tablet.can_receive_from_pool(&data), !data.one_use);
            assert_eq!(tablet.can_receive_from(&data, Source::Pool), !data.one_use);
            for source in [Source::Spark, Source::Item(BAND_ID)] {
                assert_eq!(tablet.can_receive_from(&data, source), !data.creative);
            }
        }
    }

    #[test]
    fn bands_give_and_take_from_everything() {
        for id in [BAND_ID, GREATER_BAND_ID] {
            let band = item(id);
            let data = ManaData::default();
            assert!(band.can_receive_from_pool(&data));
            assert!(band.can_export_to_pool(&data));
            assert!(band.can_export_to_item(&data));
            for source in [Source::Pool, Source::Spark, Source::Item(TABLET_ID)] {
                assert!(band.can_receive_from(&data, source));
            }
        }
    }

    #[test]
    fn a_mirror_only_exports_to_items_and_owes_what_changes() {
        let mirror = item(MIRROR_ID);
        let mut data = holding(1_000);
        assert!(mirror.can_export_to_item(&data));
        assert!(!mirror.can_export_to_pool(&data));
        assert!(!mirror.can_receive_from_pool(&data));
        assert!(!mirror.can_receive_from(&data, Source::Spark));
        assert!(!mirror.can_receive_from(&data, Source::Item(TABLET_ID)));
        assert_eq!(mirror.max_mana(&data, 1), 1_000_000);
        mirror.add_mana(&mut data, 1, -120);
        mirror.add_mana(&mut data, 1, -60);
        assert_eq!((data.mana, data.backlog), (820, -180));
        mirror.add_mana(&mut data, 1, 5);
        assert_eq!((data.mana, data.backlog), (825, -175));
    }

    #[test]
    fn the_bar_rounds_thirteenths_and_turns_from_red_to_green() {
        let tablet = item(TABLET_ID);
        assert_eq!(bar(tablet, &holding(0), 1), Some((0, 0xFF_0000)));
        assert_eq!(bar(tablet, &holding(500_000), 1), Some((13, 0x00_FF00)));
        assert_eq!(bar(tablet, &holding(250_000), 1), Some((7, 0xFF_FF00)));
        assert_eq!(bar(tablet, &holding(19_000), 1).map(|b| b.0), Some(0));
        assert_eq!(bar(tablet, &holding(20_000), 1).map(|b| b.0), Some(1));
    }

    #[test]
    fn only_the_creative_tablet_hides_its_bar() {
        assert_eq!(bar(item(TABLET_ID), &creative(), 1), None);
        for id in [MIRROR_ID, BAND_ID, GREATER_BAND_ID] {
            assert!(bar(item(id), &creative(), 1).is_some());
        }
        assert_eq!(fraction(item(TABLET_ID), &creative(), 1), 1.0);
    }

    #[test]
    fn a_mirror_of_a_zero_capacity_reads_empty() {
        let data = ManaData {
            max_mana: Some(0),
            ..holding(5)
        };
        assert_eq!(fraction(item(MIRROR_ID), &data, 1), 0.0);
    }

    #[test]
    fn a_mirror_tick_pays_its_backlog_then_copies_the_pool() {
        let mut pool = SavedPool::new(Variant::Default, 10_000);
        let mut data = ManaData {
            backlog: -120,
            ..holding(9_880)
        };
        assert!(sync_mirror(&mut data, Some(&mut pool)));
        assert_eq!(pool.pool.mana, 9_880);
        assert_eq!((data.mana, data.backlog), (9_880, 0));
        assert_eq!(data.max_mana, Some(1_000_000));
        assert!(!sync_mirror(&mut data, Some(&mut pool)));
    }

    #[test]
    fn a_mirror_takes_the_capacity_of_its_pool() {
        let mut pool = SavedPool::new(Variant::Diluted, 4_000);
        let mut data = ManaData::default();
        assert!(!sync_mirror(&mut data, Some(&mut pool)));
        assert_eq!(data.mana, 4_000);
        assert_eq!(data.max_mana, Some(10_000));
    }

    #[test]
    fn a_creative_pool_clears_the_backlog_without_changing() {
        let mut pool = SavedPool::new(Variant::Creative, 0);
        let mut data = ManaData {
            backlog: -5_000,
            ..ManaData::default()
        };
        assert!(!sync_mirror(&mut data, Some(&mut pool)));
        assert_eq!((data.mana, data.backlog), (1_000_000, 0));
    }

    #[test]
    fn a_mirror_without_its_pool_empties_but_still_owes() {
        let mut data = ManaData {
            backlog: -120,
            max_mana: Some(10_000),
            ..holding(500)
        };
        assert!(!sync_mirror(&mut data, None));
        assert_eq!((data.mana, data.backlog), (0, -120));
        assert_eq!(data.max_mana, Some(10_000));
    }

    #[test]
    fn aura_bands_pay_on_their_interval_from_inventory_and_off_hand() {
        for slot in [0, 8, 35, OFFHAND_SLOT] {
            assert!(aura_due(slot, 100, AURA_INTERVAL));
            assert!(!aura_due(slot, 110, AURA_INTERVAL));
            assert!(aura_due(slot, 110, GREATER_AURA_INTERVAL));
        }
        for slot in [36, 100, 103] {
            assert!(!aura_due(slot, 100, AURA_INTERVAL));
        }
    }

    #[test]
    fn the_rarity_component_is_the_vanilla_string() {
        let tag = RarityComponent.encode(EPIC.to_owned());
        assert_eq!(tag, Tag::String("epic".into()));
        assert_eq!(RarityComponent.decode(&tag).as_deref(), Some(EPIC));
        assert_eq!(RarityComponent.decode(&Tag::Int(3)), None);
    }
}
