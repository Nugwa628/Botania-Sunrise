//! Hopperhock (`HopperhockBlockEntity`): moves dropped items into the inventories beside it, by frame filter (s5.md §3; lane s5-func-b).
use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockHit, BlockPart,
    ClientHost, Compound, Direction, DrawContext, EntityRef, Host, HostBlockStates,
    HostTransaction, ItemEntityRef, ItemResource, ItemStack, ItemStorage, LevelRef, Registrar,
    RegistrationContext, STORAGE, ServerHost, Tag, Text, TransactionError,
};

use super::with_range;
use crate::client::hud::WandHudBlock;
use crate::content::flowers::{self, BindTarget, FunctionalFlower, flower_readout};
use crate::content::wand::{BindableBlock, WandableBlock};
use crate::module::BotaniaModule;
use crate::state::{self, compound, key, read_int};

use shared::VariantBlock;

/// `BotaniaFlowerBlocks.HOPPERHOCK`.
pub const ID: &str = "botania:hopperhock";
/// `BotaniaFlowerBlocks.HOPPERHOCK_CHIBI`.
pub const CHIBI_ID: &str = "botania:hopperhock_chibi";
const FLOWER: &str = "hopperhock";
const TYPE: &str = "hopperhock";
const CHIBI_TYPE: &str = "hopperhock_chibi";
const NAME: &str = "Hopperhock";
const CHIBI_NAME: &str = "Petite Hopperhock";

/// `HopperhockBlockEntity.getMaxMana`.
pub const MAX_MANA: i32 = 20;
/// `HopperhockBlockEntity.getColor`.
const HUD_COLOUR: u32 = 0x7F_7F7F;
/// `RANGE` and `RANGE_MANA`: a cube of this radius, wider while the flower holds mana.
const RANGE: i32 = 6;
const RANGE_MANA: i32 = 10;
/// `Hopperhock$Mini.getRange`: 2 with mana, else 1.
const CHIBI_RANGE: i32 = 1;
const CHIBI_RANGE_MANA: i32 = 2;
/// `DelayHelper.FUNCTIONAL_INHERENT_DELAY`.
const INHERENT_DELAY: i32 = 60;
/// A recipe machine's output is taken after this many ticks, plus the modulated delay (`Hopper:79–85`).
const IN_WORLD_DELAY: i32 = 5;

/// Upstream's saved key.
pub const KEY_FILTER_TYPE: &str = "filterType";

/// `botaniamisc.filter0..2`: only items in frames, only items not in frames, any item.
const FILTER_COUNT: i32 = 3;

static GROUND: VariantBlock = VariantBlock::new(FLOWER, false);
static CHIBI: VariantBlock = VariantBlock::new(FLOWER, true);

/// The block id at `pos` and whether it is a Petite Hopperhock, ground or floating.
fn form_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<(&'static str, bool)> {
    GROUND
        .id_at(host, level, pos)
        .map(|id| (id, false))
        .or_else(|| CHIBI.id_at(host, level, pos).map(|id| (id, true)))
}

/// The flower's display name in `/botania info`.
#[must_use]
pub const fn name(petite: bool) -> &'static str {
    if petite { CHIBI_NAME } else { NAME }
}

/// A saved Hopperhock: the functional-flower base and its filter mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SavedHopperhock {
    pub flower: FunctionalFlower,
    pub filter_type: i32,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedHopperhock {
    SavedHopperhock {
        flower: FunctionalFlower::read(nbt, MAX_MANA),
        filter_type: read_int(nbt, KEY_FILTER_TYPE),
    }
}

/// The fields [`read`] reads, in key order.
#[must_use]
pub fn fields(saved: &SavedHopperhock) -> Vec<(&'static str, Tag)> {
    let mut fields = saved.flower.fields();
    fields.push((KEY_FILTER_TYPE, Tag::Int(saved.filter_type)));
    fields
}

/// `/botania info`'s line (s5.md §9.1 item 5).
#[must_use]
pub fn readout(saved: &SavedHopperhock, petite: bool, pos: [i32; 3], time: i64) -> String {
    let line = flower_readout(
        name(petite),
        pos,
        saved.flower.mana,
        MAX_MANA,
        saved.flower.binding,
        &format!("filter {}", saved.filter_type),
        time,
    );
    with_range(&line, saved.range(petite))
}

/// `canAcceptItem` (`Hopper:230–290`): `same` is `ItemNBTHelper.matchTagAndManaFullness`.
#[must_use]
pub fn can_accept_item<S>(
    stack: &S,
    filter: &[S],
    filter_type: i32,
    same: impl Fn(&S, &S) -> bool,
) -> bool {
    if filter.is_empty() {
        return true;
    }
    match filter_type {
        0 => filter.iter().any(|item| same(stack, item)),
        1 => !filter.iter().any(|item| same(stack, item)),
        _ => true,
    }
}

/// `onUsedByWand`'s filter cycle (`Hopper:206–207`): 0 → 1 → 2 → 0.
#[must_use]
pub const fn next_filter(filter_type: i32) -> i32 {
    if filter_type == FILTER_COUNT - 1 {
        0
    } else {
        filter_type + 1
    }
}

/// `botaniamisc.filterN`, the lang key `$WandHud` looks the mode up under.
#[must_use]
pub fn filter_key(filter_type: i32) -> String {
    format!("botaniamisc.filter{filter_type}")
}

/// One inventory a dropped item may go into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub direction: usize,
    pub has_filter: bool,
    pub moved: u32,
}

/// The inventory the item goes to (`Hopper:96–126`): later directions win, but an inventory with a frame filter is never displaced by one without.
#[must_use]
pub fn pick_inventory(candidates: impl IntoIterator<Item = Candidate>) -> Option<Candidate> {
    let mut best: Option<Candidate> = None;
    for candidate in candidates {
        if best.is_some_and(|best| best.has_filter) && !candidate.has_filter {
            continue;
        }
        best = Some(candidate);
    }
    best
}

impl SavedHopperhock {
    /// `getRange` (`Hopper:427`, `Hopper$Mini`).
    #[must_use]
    pub const fn range(&self, petite: bool) -> i32 {
        match (petite, self.flower.mana > 0) {
            (false, true) => RANGE_MANA,
            (false, false) => RANGE,
            (true, true) => CHIBI_RANGE_MANA,
            (true, false) => CHIBI_RANGE,
        }
    }

    /// One server tick (`Hopper:62–133`); answers whether to sync.
    fn tick(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        petite: bool,
    ) -> bool {
        let sync = self.flower.tick_base(host, level, pos, true);
        if self.flower.redstone_signal > 0 {
            return sync;
        }
        let range = self.range(petite);
        let min = pos.map(|c| f64::from(c - range));
        let max = pos.map(|c| f64::from(c + range + 1));
        let mut moved_any = false;
        for item in shared::item_entities_in(host, level, min, max) {
            if !may_pick_up(host, level, pos, item) {
                continue;
            }
            moved_any |= self.offer(host, level, pos, item);
        }
        if moved_any && self.flower.mana > 0 {
            self.flower.add_mana(-1);
        }
        sync
    }

    /// The per-item body of the tick loop; answers whether the item went into an inventory.
    fn offer(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        item: ItemEntityRef,
    ) -> bool {
        let Some(stack) = shared::item_stack(&*host, item) else {
            return false;
        };
        let mut candidates = Vec::new();
        for (index, direction) in Direction::ALL.into_iter().enumerate() {
            let at = state::add(pos, direction.normal());
            let side = direction.opposite();
            if level.capability(host, &STORAGE, at, Some(side)).is_none() {
                continue;
            }
            let filter = filter_for(host, level, at);
            if !can_accept_item(
                &stack,
                &filter,
                self.filter_type,
                ItemStack::is_stackable_with,
            ) {
                continue;
            }
            let moved = insert(host, level, at, side, &stack, stack.count(), false);
            if moved > 0 {
                candidates.push(Candidate {
                    direction: index,
                    has_filter: !filter.is_empty(),
                    moved,
                });
            }
        }
        let Some(best) = pick_inventory(candidates) else {
            return false;
        };
        if item.entity().is_alive(&*host) != Some(true) {
            return false;
        }
        let direction = Direction::ALL[best.direction];
        let at = state::add(pos, direction.normal());
        let moved = insert(
            host,
            level,
            at,
            direction.opposite(),
            &stack,
            best.moved,
            true,
        );
        shared::take_from_item(host, item, moved);
        moved > 0
    }
}

/// `XplatAbstractions.insertToInventory` into the inventory at `at`, through its face `side`: how many of `stack`'s items went in. Without `commit` it only asks.
fn insert(
    host: &mut dyn ServerHost,
    level: LevelRef,
    at: [i32; 3],
    side: Direction,
    stack: &ItemStack,
    amount: u32,
    commit: bool,
) -> u32 {
    let Some(storage) = level.capability(host, &STORAGE, at, Some(side)) else {
        return 0;
    };
    let resource = ItemResource::of(stack);
    let outcome = host.transaction(|host, tx| {
        let moved = storage
            .insert(host, tx, &resource, u64::from(amount))
            .map_err(|_| Moved::Refused)?;
        if commit {
            Ok(moved)
        } else {
            Err(Moved::Asked(moved))
        }
    });
    let moved = match outcome {
        Ok(moved) | Err(TransactionError::Aborted(Moved::Asked(moved))) => moved,
        Err(_) => 0,
    };
    u32::try_from(moved).unwrap_or(u32::MAX).min(amount)
}

/// Why an insertion transaction ended without a commit.
enum Moved {
    Asked(u64),
    Refused,
}

/// The `lambda$tickFlower$0` predicate (`Hopper:471`): an item a recipe machine made waits 5 ticks, any other 60, each plus the modulated delay.
fn may_pick_up(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    item: ItemEntityRef,
) -> bool {
    let delay = shared::modulated_delay(&*host, level, pos);
    let Some(age) = item.age(&*host) else {
        return false;
    };
    let alive = item.entity().is_alive(&*host) == Some(true);
    let recipe = shared::spawned_by_recipe(host, item);
    pickup_ready(
        recipe,
        alive && shared::item_stack(&*host, item).is_some(),
        age,
        delay,
    )
}

/// Whether an item of `age` ticks may be picked up: a recipe machine's after `5 + delay`, any other after more than `60 + delay` and only while it lives with a stack.
#[must_use]
pub const fn pickup_ready(from_recipe: bool, usable: bool, age: i32, delay: i32) -> bool {
    if from_recipe {
        age >= IN_WORLD_DELAY + delay
    } else {
        usable && age > INHERENT_DELAY + delay
    }
}

/// `getFilterForInventory(level, pos, true)`: the items framed on the block's faces and any connected chest half.
pub(crate) fn filter_for(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> Vec<ItemStack> {
    filter_for_inventory(host, level, pos, true)
}

/// `getFilterForInventory` (`Hopper:293–386`): the items framed on the inventory's faces, and on the other half of a double chest.
fn filter_for_inventory(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    recursive: bool,
) -> Vec<ItemStack> {
    let mut filter = Vec::new();
    if recursive && let Some(other) = other_chest_half(&*host, level, pos) {
        filter.extend(filter_for_inventory(host, level, other, false));
    }
    for direction in Direction::ALL {
        let at = state::add(pos, direction.normal());
        let min = at.map(f64::from);
        let max = at.map(|c| f64::from(c + 1));
        let mut frames = Vec::new();
        let _ = level.visit_entities_in(&*host, min, max, &mut |entity| {
            frames.push(entity);
            std::ops::ControlFlow::Continue(())
        });
        for frame in frames {
            if let Some(items) = frame_filter(host, frame, at, direction) {
                filter.extend(items);
            }
        }
    }
    filter
}

/// The block entity's `ChestBlock.getConnectedDirection` neighbour when it is the other half of the same chest.
fn other_chest_half(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<[i32; 3]> {
    let state = level.block_state(host, pos)?;
    let states = host.block_states();
    let kind = state.property(&states, "type").ok().flatten()?;
    let facing = shared::horizontal(state.property(&states, "facing").ok().flatten()?)?;
    let connected = match kind {
        "left" => shared::clockwise(facing),
        "right" => shared::counter_clockwise(facing),
        _ => return None,
    };
    let other = state::add(pos, connected.normal());
    (level.block(host, other)? == level.block(host, pos)?).then_some(other)
}

/// `FilterHelper.getFilterItems` (`FilterHelper:23–45`) for `frame`, when it is an item frame at `at` facing `facing`.
fn frame_filter(
    host: &mut dyn ServerHost,
    frame: EntityRef,
    at: [i32; 3],
    facing: Direction,
) -> Option<Vec<ItemStack>> {
    let glow = match shared::entity_id(&*host, frame)?.as_str() {
        "minecraft:item_frame" => false,
        "minecraft:glow_item_frame" => true,
        _ => return None,
    };
    if frame.block_position(&*host)? != at || frame_facing(&*host, frame)? != facing {
        return None;
    }
    let nbt = frame.nbt(host)?;
    let Some(Tag::Compound(item)) = nbt.get(&key("Item")) else {
        return Some(Vec::new());
    };
    let stack = ItemStack::from_nbt(&*host, item)?;
    Some(if glow {
        filter_stacks(&*host, &stack, item)
    } else {
        vec![stack]
    })
}

/// `HangingEntity.getDirection` from the yaw and pitch `ItemFrame.setDirection` leaves.
fn frame_facing(host: &dyn Host, frame: EntityRef) -> Option<Direction> {
    let [yaw, pitch] = frame.rotation(host)?;
    Some(frame_direction(yaw, pitch))
}

/// A frame facing up has pitch −90, down +90; the others turn `get2DDataValue × 90` degrees (south 0, west 90, north 180, east 270).
#[must_use]
pub fn frame_direction(yaw: f32, pitch: f32) -> Direction {
    if pitch <= -45.0 {
        return Direction::Up;
    }
    if pitch >= 45.0 {
        return Direction::Down;
    }
    match (yaw / 90.0).round().rem_euclid(4.0) as i32 {
        0 => Direction::South,
        1 => Direction::West,
        2 => Direction::North,
        _ => Direction::East,
    }
}

/// `FilterHelper.getFilterStacks` (`FilterHelper:47–82`): the contents of a bundle or a container item, else the item itself.
fn filter_stacks(host: &dyn Host, stack: &ItemStack, nbt: &Compound) -> Vec<ItemStack> {
    let contained = contents(host, nbt).filter(|items| !items.is_empty());
    contained.unwrap_or_else(|| vec![stack.clone()])
}

/// The items a stack's `minecraft:bundle_contents` or `minecraft:container` component holds, read from the framed item's saved compound.
fn contents(host: &dyn Host, item: &Compound) -> Option<Vec<ItemStack>> {
    let Some(Tag::Compound(components)) = item.get(&key("components")) else {
        return None;
    };
    let decode = |entry: &Tag| match entry {
        Tag::Compound(item) => ItemStack::from_nbt(host, item),
        _ => None,
    };
    if let Some(Tag::List(bundle)) = components.get(&key("minecraft:bundle_contents")) {
        return Some(bundle.iter().filter_map(decode).collect());
    }
    let Some(Tag::List(slots)) = components.get(&key("minecraft:container")) else {
        return None;
    };
    Some(
        slots
            .iter()
            .filter_map(|slot| match slot {
                Tag::Compound(slot) => slot.get(&key("item")).and_then(decode),
                _ => None,
            })
            .collect(),
    )
}

pub struct HopperhockModule;

impl BotaniaModule for HopperhockModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&HopperhockWand)
    }

    fn wandable(&self) -> Option<&'static dyn WandableBlock> {
        Some(&HopperhockWand)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&HopperhockWand)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let (_, petite) = form_at(host, level, pos)?;
        let nbt = host.block_entity(level, pos)?.data(host)?;
        Some(readout(
            &read(&nbt),
            petite,
            pos,
            level.game_time(host).unwrap_or(0),
        ))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        shared::register_shared(r);
        for (block, ty, petite) in [(&GROUND, TYPE, false), (&CHIBI, CHIBI_TYPE, true)] {
            block.register(r);
            let ty = r.block_entity_type(ty).blocks(block.ids()).build();
            let _ = r.block_entity_part(&ty, HopperhockPart { petite });
        }
    }
}

/// The Hopperhock's wand side: `WandBindable`, `Wandable` and `HopperhockBlockEntity$WandHud`.
struct HopperhockWand;

impl BindableBlock for HopperhockWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        form_at(host, level, pos).is_some()
    }

    /// `Bindable:140`: always.
    fn can_select(&self, _: &dyn Host, _: LevelRef, _: [i32; 3], _: u128) -> bool {
        true
    }

    fn bind_to(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        target: [i32; 3],
    ) -> bool {
        flowers::bind_to(host, level, pos, BindTarget::Pool, target)
    }
}

impl WandableBlock for HopperhockWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        form_at(host, level, pos).is_some()
    }

    /// `onUsedByWand` (`Hopper:392–406`): no player, or a sneaking one, cycles the filter and syncs; any other click fails.
    fn on_used_by_wand(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        player: Option<u128>,
        sneaking: bool,
        _: BlockHit,
    ) -> bool {
        if player.is_some() && !sneaking {
            return false;
        }
        let Some(entity) = host.block_entity(level, pos) else {
            return false;
        };
        let Some(nbt) = entity.data(&*host) else {
            return false;
        };
        let next = next_filter(read(&nbt).filter_type);
        let cycled = compound(vec![(KEY_FILTER_TYPE, Tag::Int(next))]);
        if state::merge_data(host, level, pos, cycled) {
            let _ = entity.sync(host);
        }
        true
    }
}

impl WandHudBlock for HopperhockWand {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        form_at(host, level, pos).is_some()
    }

    /// `HopperhockBlockEntity$WandHud.renderHUD` (`Hopper:238–255`): the flower's HUD in a taller box, the filter's name under the bar in the flower's colour.
    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        if data.get(&key(state::KEY_MANA)).is_none() {
            return;
        }
        let saved = read(data);
        let label = Text::translate(filter_key(saved.filter_type), Vec::new());
        let width = shared::hud::width(draw, &label);
        let pad = (width + 4) / 2;
        let extra = shared::BoxExtra {
            left: pad,
            right: pad,
            height: 40,
        };
        let Some((id, _)) = form_at(host, level, pos) else {
            return;
        };
        shared::draw_hud(host, draw, level, pos, id, HUD_COLOUR, &saved.flower, extra);
        let [_, cy] = shared::hud::centre(draw);
        let x = (draw.size()[0] as i32 - width) / 2;
        shared::hud::text(draw, &label, [x, cy + 30], HUD_COLOUR);
    }
}

/// `SpecialFlowerBlockEntity.commonTick` for the Hopperhock: the base tick, then the pickup.
struct HopperhockPart {
    petite: bool,
}

#[mod_api::sunrise_part]
impl BlockPart for HopperhockPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for HopperhockPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, mut saved)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), read(view.nbt())))
        else {
            return;
        };
        let sync = saved.tick(event.subject.host(), level, pos, self.petite);
        state::write_back(event, fields(&saved));
        if sync && let Some(handle) = event.subject.with_view(|view| view.handle()) {
            let _ = handle.sync(event.subject.host());
        }
    }

    /// `writeToPacketNBT`: the flower's fields and `filterType`, for the wand HUD.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        let saved = read(event.entity.nbt());
        let mut out = saved.flower.update_fields();
        out.push((KEY_FILTER_TYPE, Tag::Int(saved.filter_type)));
        Some(compound(out))
    }
}

/// What the three s5-func-b flowers share: the block key, the HUD, the item checks and the pool icon.
pub(super) mod shared {
    use crate::content::flowers::functional::with_range;
    use std::ops::ControlFlow;
    use std::sync::OnceLock;

    use mod_api::{
        BlockKey, ClientHost, Compound, DrawContext, EntityRef, Host, ItemEntityRef, ItemKey,
        ItemStack, LevelRef, Registrar, RemovalReason, ServerHost,
    };

    use super::super::FunctionalBlock;
    use crate::client::hud::WandHudBlock;
    use crate::content::flowers::{self, BindTarget, FunctionalFlower, variant};
    use crate::content::pool;
    use crate::content::wand::BindableBlock;
    pub(super) use crate::mana::hud;
    use crate::recipes::core;
    use crate::state;

    /// A flower block's key, resolved at registration; lookups compare keys so a hot tick allocates nothing.
    pub struct FlowerBlock {
        id: &'static str,
        key: OnceLock<BlockKey>,
    }

    impl FlowerBlock {
        #[must_use]
        pub const fn new(id: &'static str) -> Self {
            Self {
                id,
                key: OnceLock::new(),
            }
        }

        pub fn register(&self, r: &mut dyn Registrar) {
            let _ = self.key.set(r.block_key(self.id));
        }

        #[must_use]
        pub fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
            level
                .block(host, pos)
                .is_some_and(|found| self.key.get() == Some(&found))
        }
    }

    /// One form of a flower (ground and floating, or Petite and floating Petite): its block ids from `variant::ids`, resolved at registration.
    pub struct VariantBlock {
        flower: &'static str,
        petite: bool,
        keys: OnceLock<Vec<BlockKey>>,
    }

    impl VariantBlock {
        #[must_use]
        pub const fn new(flower: &'static str, petite: bool) -> Self {
            Self {
                flower,
                petite,
                keys: OnceLock::new(),
            }
        }

        /// `[id, floating_id]` of this form.
        #[must_use]
        pub fn ids(&self) -> &'static [&'static str] {
            let all = variant::ids(self.flower, self.petite);
            let (ground, petite) = all.split_at(all.len().min(2));
            if self.petite { petite } else { ground }
        }

        pub fn register(&self, r: &mut dyn Registrar) {
            let _ = self
                .keys
                .set(self.ids().iter().map(|id| r.block_key(id)).collect());
        }

        /// The id of the block at `pos` when it is one of this form's.
        #[must_use]
        pub fn id_at(
            &self,
            host: &dyn Host,
            level: LevelRef,
            pos: [i32; 3],
        ) -> Option<&'static str> {
            let found = level.block(host, pos)?;
            let index = self.keys.get()?.iter().position(|key| *key == found)?;
            self.ids().get(index).copied()
        }
    }

    /// The four blocks of a flower on the `FunctionalBlock` base (ground, floating, Petite, floating Petite), answering to the wand as one.
    pub struct FunctionalSet {
        blocks: [FunctionalBlock; 4],
    }

    impl FunctionalSet {
        pub const fn new(blocks: [FunctionalBlock; 4]) -> Self {
            Self { blocks }
        }

        /// The block of form `index`: ground, floating, Petite, floating Petite.
        #[cfg(test)]
        #[must_use]
        pub const fn form(&self, index: usize) -> &FunctionalBlock {
            &self.blocks[index]
        }

        pub fn register(&'static self, r: &mut dyn Registrar) {
            for block in &self.blocks {
                block.register(r);
            }
        }

        /// `ranges` is the normal and the Petite range.
        pub fn readout(
            &self,
            host: &dyn ServerHost,
            level: LevelRef,
            pos: [i32; 3],
            ranges: [i32; 2],
        ) -> Option<String> {
            self.blocks.iter().enumerate().find_map(|(form, block)| {
                let line = block.readout(host, level, pos)?;
                Some(with_range(&line, ranges[form / 2]))
            })
        }

        fn holder(
            &self,
            host: &dyn Host,
            level: LevelRef,
            pos: [i32; 3],
        ) -> Option<&FunctionalBlock> {
            self.blocks
                .iter()
                .find(|block| BindableBlock::is_at(*block, host, level, pos))
        }
    }

    impl BindableBlock for FunctionalSet {
        fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
            self.holder(host, level, pos).is_some()
        }

        /// `Bindable:140`: always.
        fn can_select(&self, _: &dyn Host, _: LevelRef, _: [i32; 3], _: u128) -> bool {
            true
        }

        fn bind_to(
            &self,
            host: &mut dyn ServerHost,
            level: LevelRef,
            pos: [i32; 3],
            target: [i32; 3],
        ) -> bool {
            flowers::bind_to(host, level, pos, BindTarget::Pool, target)
        }
    }

    impl WandHudBlock for FunctionalSet {
        fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
            self.holder(host, level, pos).is_some()
        }

        fn draw(
            &self,
            host: &dyn ClientHost,
            draw: &mut dyn DrawContext,
            level: LevelRef,
            pos: [i32; 3],
            data: &Compound,
        ) {
            if let Some(block) = self.holder(host, level, pos) {
                block.draw(host, draw, level, pos, data);
            }
        }
    }

    static POOL_ITEM: OnceLock<ItemKey> = OnceLock::new();
    static MYCELIUM: OnceLock<BlockKey> = OnceLock::new();
    static PODZOL: OnceLock<BlockKey> = OnceLock::new();

    /// `getHudIcon` (the mana pool) and the blocks `getModulatedDelay` looks under the flower for.
    pub fn register_shared(r: &mut dyn Registrar) {
        let _ = POOL_ITEM.set(r.item_key(pool::ID));
        let _ = MYCELIUM.set(r.block_key("minecraft:mycelium"));
        let _ = PODZOL.set(r.block_key("minecraft:podzol"));
    }

    /// `SpecialFlowerBlockEntity.getModulatedDelay` for a flower on the ground: mycelium 10, podzol 5, else 0.
    #[must_use]
    pub fn modulated_delay(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> i32 {
        let Some(below) = level.block(host, state::add(pos, [0, -1, 0])) else {
            return 0;
        };
        delay_for(Some(&below) == MYCELIUM.get(), Some(&below) == PODZOL.get())
    }

    #[must_use]
    pub const fn delay_for(mycelium: bool, podzol: bool) -> i32 {
        if mycelium {
            10
        } else if podzol {
            5
        } else {
            0
        }
    }

    /// The item entities with a stack in the box `min..max`, in the order the level lists them.
    pub fn item_entities_in(
        host: &mut dyn ServerHost,
        level: LevelRef,
        min: [f64; 3],
        max: [f64; 3],
    ) -> Vec<ItemEntityRef> {
        let mut entities: Vec<EntityRef> = Vec::new();
        let _ = level.visit_entities_in(&*host, min, max, &mut |entity| {
            entities.push(entity);
            ControlFlow::Continue(())
        });
        entities
            .into_iter()
            .filter_map(|entity| host.item_entity(entity))
            .collect()
    }

    #[must_use]
    pub fn item_stack(host: &dyn Host, item: ItemEntityRef) -> Option<ItemStack> {
        item.with_stack(host, |stack| stack.project()).flatten()
    }

    /// `ItemFlagsComponent.spawnedByInWorldRecipe`: the apothecary, the infusion or the runic altar made it.
    #[must_use]
    pub fn spawned_by_recipe(host: &mut dyn ServerHost, item: ItemEntityRef) -> bool {
        let flags = core::flags(host, item);
        flags.apothecary_spawned || flags.infusion_spawned || flags.runic_altar_spawned
    }

    /// `DelayHelper.canInteractWith*`: alive, not empty, and older than `threshold` ticks (the item's age stands in for `timeCounter`).
    #[must_use]
    pub fn can_interact(host: &dyn Host, item: ItemEntityRef, threshold: i32) -> bool {
        item.entity().is_alive(host) == Some(true)
            && item_stack(host, item).is_some()
            && item.age(host).is_some_and(|age| age > threshold)
    }

    /// `ItemStack.split(n)` on the entity's stack, then `InventoryHelper.checkEmpty`: the entity goes when nothing is left.
    pub fn take_from_item(host: &mut dyn ServerHost, item: ItemEntityRef, amount: u32) {
        if amount == 0 {
            return;
        }
        let Some(mut stack) = item_stack(&*host, item) else {
            return;
        };
        let left = stack.count().saturating_sub(amount);
        if left == 0 {
            let _ = item.entity().remove(host, RemovalReason::Discarded);
        } else if stack.set_count(left).is_ok() {
            let _ = item.set_stack(host, Some(stack));
        }
    }

    /// The type id of `entity`.
    #[must_use]
    pub fn entity_id(host: &dyn Host, entity: EntityRef) -> Option<String> {
        entity.kind(host)?.id(host).map(|id| id.to_string())
    }

    /// `Direction.getClockWise()` for a horizontal direction.
    #[must_use]
    pub const fn clockwise(direction: mod_api::Direction) -> mod_api::Direction {
        use mod_api::Direction::{East, North, South, West};
        match direction {
            North => East,
            East => South,
            South => West,
            West => North,
            other => other,
        }
    }

    /// `Direction.getCounterClockWise()` for a horizontal direction.
    #[must_use]
    pub const fn counter_clockwise(direction: mod_api::Direction) -> mod_api::Direction {
        clockwise(clockwise(clockwise(direction)))
    }

    /// A horizontal direction by its serialised name.
    #[must_use]
    pub fn horizontal(name: &str) -> Option<mod_api::Direction> {
        use mod_api::Direction::{East, North, South, West};
        match name {
            "north" => Some(North),
            "south" => Some(South),
            "west" => Some(West),
            "east" => Some(East),
            _ => None,
        }
    }

    /// `renderHUD(gui, mc, left, right, height)`: how far the box grows past the default.
    #[derive(Clone, Copy, Debug, Default)]
    pub struct BoxExtra {
        pub left: i32,
        pub right: i32,
        pub height: i32,
    }

    /// The box `BindableFlowerWandHud.renderHUD` draws (`Bindable:210–220`) around the name and bar: `[x0, y0, x1, y1]` from the centre.
    #[must_use]
    pub fn hud_bounds(name_width: i32, extra: BoxExtra) -> [i32; 4] {
        let left = (102.max(name_width) + 4) / 2;
        let right = left + 20;
        [
            -left.max(extra.left),
            8,
            right.max(extra.right),
            30.max(extra.height),
        ]
    }

    /// `BindableFlowerWandHud.renderHUD`: the box, then the complex mana HUD with the mana pool as the icon.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_hud(
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        id: &str,
        rgb: u32,
        flower: &FunctionalFlower,
        extra: BoxExtra,
    ) {
        let name = hud::block_name(id);
        let [cx, cy] = hud::centre(draw);
        let [x0, y0, x1, y1] = hud_bounds(hud::width(draw, &name), extra);
        hud::hud_box(draw, [cx + x0, cy + y0, cx + x1, cy + y1]);
        let valid = flower
            .binding
            .is_some_and(|at| flowers::would_be_valid(host, level, pos, BindTarget::Pool, at));
        hud::complex_mana_hud(
            draw,
            rgb,
            flower.mana,
            flower.max_mana,
            &name,
            POOL_ITEM.get().copied(),
            valid,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::flowers::{KEY_BINDING, KEY_TICKS_EXISTED};
    use crate::state::KEY_MANA;

    fn saved(mana: i32, filter_type: i32) -> SavedHopperhock {
        SavedHopperhock {
            flower: FunctionalFlower {
                mana,
                max_mana: MAX_MANA,
                binding: Some([4, 64, -2]),
                ticks_existed: 9,
                redstone_signal: 0,
            },
            filter_type,
        }
    }

    fn same(a: &&str, b: &&str) -> bool {
        a == b
    }

    #[test]
    fn the_saved_flower_round_trips_with_its_filter() {
        for filter in 0..=2 {
            let flower = saved(7, filter);
            assert_eq!(read(&compound(fields(&flower))), flower);
        }
        let nbt = compound(fields(&saved(7, 2)));
        assert_eq!(nbt.get(&key(KEY_FILTER_TYPE)), Some(&Tag::Int(2)));
        assert_eq!(nbt.get(&key(KEY_MANA)), Some(&Tag::Int(7)));
        assert_eq!(nbt.get(&key(KEY_TICKS_EXISTED)), Some(&Tag::Int(9)));
        assert!(nbt.get(&key(KEY_BINDING)).is_some());
    }

    #[test]
    fn a_fresh_flower_has_filter_zero_and_the_flower_cap() {
        let fresh = read(&Compound::new());
        assert_eq!(fresh.filter_type, 0);
        assert_eq!(fresh.flower.max_mana, 20);
        assert_eq!(fresh.flower.mana, 0);
        assert_eq!(fresh.flower.binding, None);
    }

    #[test]
    fn mana_above_the_cap_reads_clamped() {
        let nbt = compound(vec![(KEY_MANA, Tag::Int(999))]);
        assert_eq!(read(&nbt).flower.mana, 20);
    }

    #[test]
    fn the_range_is_six_and_ten_with_mana() {
        assert_eq!(saved(0, 0).range(false), 6);
        assert_eq!(saved(1, 0).range(false), 10);
        assert_eq!(saved(20, 0).range(false), 10);
    }

    #[test]
    fn the_petite_range_is_one_and_two_with_mana() {
        assert_eq!(saved(0, 0).range(true), 1);
        assert_eq!(saved(1, 0).range(true), 2);
        assert_eq!(saved(20, 2).range(true), 2);
    }

    #[test]
    fn the_blocks_are_the_ground_and_petite_pairs() {
        assert_eq!(
            GROUND.ids(),
            ["botania:hopperhock", "botania:floating_hopperhock"]
        );
        assert_eq!(
            CHIBI.ids(),
            [
                "botania:hopperhock_chibi",
                "botania:floating_hopperhock_chibi"
            ]
        );
        assert_eq!((ID, CHIBI_ID), (GROUND.ids()[0], CHIBI.ids()[0]));
        assert_eq!(crate::content::flowers::variant::ids(FLOWER, true).len(), 4);
    }

    #[test]
    fn the_petite_has_its_own_name_in_the_readout() {
        let flower = saved(3, 1);
        assert_eq!(
            readout(&flower, false, [0, 64, 0], 5),
            "Hopperhock at [0, 64, 0]: 3/20 mana, binding [4, 64, -2], filter 1, range 10, t=5"
        );
        assert_eq!(
            readout(&flower, true, [0, 64, 0], 5),
            "Petite Hopperhock at [0, 64, 0]: 3/20 mana, binding [4, 64, -2], filter 1, range 2, t=5"
        );
    }

    #[test]
    fn an_empty_filter_accepts_everything_in_every_mode() {
        for mode in 0..=2 {
            assert!(can_accept_item(&"stone", &[], mode, same));
        }
    }

    #[test]
    fn mode_zero_takes_only_framed_items() {
        let filter = ["stone", "dirt"];
        assert!(can_accept_item(&"stone", &filter, 0, same));
        assert!(can_accept_item(&"dirt", &filter, 0, same));
        assert!(!can_accept_item(&"sand", &filter, 0, same));
    }

    #[test]
    fn mode_one_takes_only_unframed_items() {
        let filter = ["stone", "dirt"];
        assert!(!can_accept_item(&"stone", &filter, 1, same));
        assert!(can_accept_item(&"sand", &filter, 1, same));
    }

    #[test]
    fn mode_two_ignores_the_frames() {
        let filter = ["stone"];
        assert!(can_accept_item(&"stone", &filter, 2, same));
        assert!(can_accept_item(&"sand", &filter, 2, same));
    }

    #[test]
    fn an_unknown_mode_behaves_as_any_item() {
        assert!(can_accept_item(&"sand", &["stone"], 7, same));
        assert!(can_accept_item(&"sand", &["stone"], -1, same));
    }

    #[test]
    fn the_wand_cycles_zero_one_two_zero() {
        assert_eq!(next_filter(0), 1);
        assert_eq!(next_filter(1), 2);
        assert_eq!(next_filter(2), 0);
        assert_eq!(next_filter(next_filter(next_filter(0))), 0);
    }

    fn candidate(direction: usize, has_filter: bool, moved: u32) -> Candidate {
        Candidate {
            direction,
            has_filter,
            moved,
        }
    }

    #[test]
    fn no_candidate_means_no_move() {
        assert_eq!(pick_inventory([]), None);
    }

    #[test]
    fn the_last_unfiltered_inventory_wins() {
        let picked = pick_inventory([candidate(0, false, 3), candidate(4, false, 5)]);
        assert_eq!(picked, Some(candidate(4, false, 5)));
    }

    #[test]
    fn a_framed_inventory_is_not_displaced_by_an_unframed_one() {
        let picked = pick_inventory([
            candidate(1, true, 2),
            candidate(2, false, 64),
            candidate(5, false, 64),
        ]);
        assert_eq!(picked, Some(candidate(1, true, 2)));
    }

    #[test]
    fn a_framed_inventory_displaces_an_unframed_one_and_a_framed_one() {
        let picked = pick_inventory([candidate(0, false, 9), candidate(3, true, 1)]);
        assert_eq!(picked, Some(candidate(3, true, 1)));
        let picked = pick_inventory([candidate(0, true, 9), candidate(3, true, 1)]);
        assert_eq!(picked, Some(candidate(3, true, 1)));
    }

    #[test]
    fn frames_face_as_set_direction_turns_them() {
        assert_eq!(frame_direction(0.0, 0.0), Direction::South);
        assert_eq!(frame_direction(90.0, 0.0), Direction::West);
        assert_eq!(frame_direction(180.0, 0.0), Direction::North);
        assert_eq!(frame_direction(270.0, 0.0), Direction::East);
        assert_eq!(frame_direction(-90.0, 0.0), Direction::East);
        assert_eq!(frame_direction(360.0, 0.0), Direction::South);
        assert_eq!(frame_direction(0.0, -90.0), Direction::Up);
        assert_eq!(frame_direction(0.0, 90.0), Direction::Down);
    }

    #[test]
    fn the_readout_matches_the_slice_five_format() {
        assert_eq!(
            readout(&saved(12, 1), false, [1, 64, -3], 99),
            "Hopperhock at [1, 64, -3]: 12/20 mana, binding [4, 64, -2], filter 1, range 10, t=99"
        );
        let mut unbound = saved(0, 2);
        unbound.flower.binding = None;
        assert_eq!(
            readout(&unbound, false, [0, 70, 0], 7),
            "Hopperhock at [0, 70, 0]: 0/20 mana, binding none, filter 2, range 6, t=7"
        );
    }

    #[test]
    fn a_dropped_item_waits_more_than_sixty_ticks() {
        assert!(!pickup_ready(false, true, 60, 0));
        assert!(pickup_ready(false, true, 61, 0));
        assert!(!pickup_ready(false, false, 500, 0));
    }

    #[test]
    fn a_recipe_item_waits_five_ticks_and_ignores_the_stack_check() {
        assert!(!pickup_ready(true, true, 4, 0));
        assert!(pickup_ready(true, true, 5, 0));
        assert!(pickup_ready(true, false, 5, 0));
    }

    #[test]
    fn mycelium_and_podzol_lengthen_both_waits() {
        assert!(!pickup_ready(false, true, 70, 10));
        assert!(pickup_ready(false, true, 71, 10));
        assert!(!pickup_ready(true, true, 14, 10));
        assert!(pickup_ready(true, true, 15, 10));
        assert!(pickup_ready(true, true, 10, 5));
        assert!(!pickup_ready(true, true, 9, 5));
    }

    #[test]
    fn the_delay_modulation_is_ten_over_mycelium_and_five_over_podzol() {
        assert_eq!(shared::delay_for(true, false), 10);
        assert_eq!(shared::delay_for(false, true), 5);
        assert_eq!(shared::delay_for(false, false), 0);
    }

    #[test]
    fn horizontal_turns_follow_the_compass() {
        use Direction::{East, North, South, West};
        assert_eq!(shared::clockwise(North), East);
        assert_eq!(shared::clockwise(East), South);
        assert_eq!(shared::clockwise(South), West);
        assert_eq!(shared::clockwise(West), North);
        assert_eq!(shared::counter_clockwise(North), West);
        assert_eq!(shared::counter_clockwise(West), South);
        assert_eq!(shared::clockwise(Direction::Up), Direction::Up);
        assert_eq!(shared::horizontal("south"), Some(South));
        assert_eq!(shared::horizontal("up"), None);
    }

    #[test]
    fn the_hud_box_grows_to_the_filter_label() {
        let default = shared::hud_bounds(60, shared::BoxExtra::default());
        assert_eq!(default, [-53, 8, 73, 30]);
        let wide = shared::hud_bounds(
            60,
            shared::BoxExtra {
                left: 80,
                right: 80,
                height: 40,
            },
        );
        assert_eq!(wide, [-80, 8, 80, 40]);
        let long_name = shared::hud_bounds(150, shared::BoxExtra::default());
        assert_eq!(long_name, [-77, 8, 97, 30]);
    }

    #[test]
    fn the_filter_labels_are_the_jar_s_keys() {
        assert_eq!(filter_key(0), "botaniamisc.filter0");
        assert_eq!(filter_key(2), "botaniamisc.filter2");
    }
}
