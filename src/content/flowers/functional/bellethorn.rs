//! Bellethorne (`BellethornBlockEntity`): hurts the mobs around it for mana (s5.md §3; lane s5-func-b).
use mod_api::{
    self, BlockEntityPart, BlockEntityTickEvent, BlockEntityUpdateTagEvent, BlockPart, ClientHost,
    Compound, DrawContext, EntityRef, Host, LevelRef, Registrar, RegistrationContext, ServerHost,
    Tag,
};

use super::hopperhock::shared::{self, VariantBlock};
use super::with_range;
use crate::client::hud::WandHudBlock;
use crate::content::flowers::{self, BindTarget, FunctionalFlower, flower_readout};
use crate::content::wand::BindableBlock;
use crate::module::BotaniaModule;
use crate::state::{self, compound};

/// `BotaniaFlowerBlocks.BELLETHORNE` (the block id is spelled `bellethorn`).
pub const ID: &str = "botania:bellethorn";
/// `BotaniaFlowerBlocks.BELLETHORNE_CHIBI`.
pub const CHIBI_ID: &str = "botania:bellethorn_chibi";
/// `BotaniaFlowerBlocks.DREADTHORN`.
pub const DREADTHORN_ID: &str = "botania:dreadthorn";
const FLOWER: &str = "bellethorn";
const DREADTHORN_FLOWER: &str = "dreadthorn";
const TYPE: &str = "bellethorn";
const CHIBI_TYPE: &str = "bellethorn_chibi";
const DREADTHORN_TYPE: &str = "dreadthorn";

/// `BellethornBlockEntity.getMaxMana`.
pub const MAX_MANA: i32 = 1000;
/// `BellethornBlockEntity.getColor`.
const HUD_COLOUR: u32 = 0xBA_3421;
/// `DreadthornBlockEntity.getColor`.
const DREADTHORN_COLOUR: u32 = 2_493_253;
/// `getRange`: the box is `pos ± 6`, to `+ 7` on the far side.
const RANGE: i32 = 6;
/// `Bellethorn$Mini.getRange`.
const CHIBI_RANGE: i32 = 1;
/// `getManaCost`.
pub const MANA_COST: i32 = 24;
/// `DreadthornBlockEntity.getManaCost`.
pub const DREADTHORN_MANA_COST: i32 = 30;
/// The scan runs every this many ticks; the flower syncs every [`SYNC_PERIOD`].
const SCAN_PERIOD: i32 = 5;
const SYNC_PERIOD: i32 = 200;
/// The `Animal` save key `addAdditionalSaveData` writes for every animal.
const KEY_IN_LOVE: &str = "InLove";
/// `LivingEntity.hurtTime` is 10 right after a hit; the engine reads only the damage cooldown (20 after a hit), which is at most 10 from that tick on.
const HURT_WINDOW: i32 = 10;
/// The damage dealt, and to a witch (`Belle:67–70`).
pub const DAMAGE: f32 = 4.0;
pub const WITCH_DAMAGE: f32 = 20.0;
/// `DamageSources.magic()`.
const DAMAGE_TYPE: &str = "minecraft:magic";
const WITCH: &str = "minecraft:witch";

/// Who a flower hurts: `getSelector`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// `Bellethorn`: living entities that are not players.
    Mobs,
    /// `Dreadthorn`: adult `Animal`s.
    AdultAnimals,
}

impl Target {
    /// `getSelector().test(entity)`.
    fn selects(self, host: &mut dyn ServerHost, entity: EntityRef) -> bool {
        match self {
            Self::Mobs => default_selector(host, entity),
            Self::AdultAnimals => adult_animal_selector(host, entity),
        }
    }
}

/// One member of the Bellethorn family: what its subclass overrides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kind {
    pub name: &'static str,
    pub colour: u32,
    pub range: i32,
    pub mana_cost: i32,
    pub target: Target,
}

pub const BELLETHORN: Kind = Kind {
    name: "Bellethorne",
    colour: HUD_COLOUR,
    range: RANGE,
    mana_cost: MANA_COST,
    target: Target::Mobs,
};

/// `Bellethorn$Mini`: the same flower with range 1.
pub const BELLETHORN_CHIBI: Kind = Kind {
    name: "Petite Bellethorne",
    range: CHIBI_RANGE,
    ..BELLETHORN
};

/// `DreadthornBlockEntity`: the Bellethorne with its own colour, cost 30 and adult animals as targets.
pub const DREADTHORN: Kind = Kind {
    name: "Dreadthorn",
    colour: DREADTHORN_COLOUR,
    mana_cost: DREADTHORN_MANA_COST,
    target: Target::AdultAnimals,
    ..BELLETHORN
};

static GROUND: VariantBlock = VariantBlock::new(FLOWER, false);
static CHIBI: VariantBlock = VariantBlock::new(FLOWER, true);
static DREADTHORN_BLOCK: VariantBlock = VariantBlock::new(DREADTHORN_FLOWER, false);

/// The block id at `pos` and its kind, ground or floating.
fn kind_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<(&'static str, Kind)> {
    [
        (&GROUND, BELLETHORN),
        (&CHIBI, BELLETHORN_CHIBI),
        (&DREADTHORN_BLOCK, DREADTHORN),
    ]
    .into_iter()
    .find_map(|(block, kind)| Some((block.id_at(host, level, pos)?, kind)))
}

/// A saved Bellethorne: only the functional-flower base.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SavedBellethorne {
    pub flower: FunctionalFlower,
}

#[must_use]
pub fn read(nbt: &Compound) -> SavedBellethorne {
    SavedBellethorne {
        flower: FunctionalFlower::read(nbt, MAX_MANA),
    }
}

/// The fields [`read`] reads.
#[must_use]
pub fn fields(saved: &SavedBellethorne) -> Vec<(&'static str, Tag)> {
    saved.flower.fields()
}

/// `/botania info`'s line (s5.md §9.1 item 5).
#[must_use]
pub fn readout(saved: &SavedBellethorne, kind: Kind, pos: [i32; 3], time: i64) -> String {
    let line = flower_readout(
        kind.name,
        pos,
        saved.flower.mana,
        MAX_MANA,
        saved.flower.binding,
        &format!("redstone {}", saved.flower.redstone_signal),
        time,
    );
    with_range(&line, kind.range)
}

/// The damage one hit deals (`Belle:67–70`): 20 to a witch, 4 to anything else.
#[must_use]
pub fn damage_for(entity_type: &str) -> f32 {
    if entity_type == WITCH {
        WITCH_DAMAGE
    } else {
        DAMAGE
    }
}

/// `hurtTime == 0` from the damage cooldown: 20 after a hit, so 10 or less once `hurtTime` has run out.
#[must_use]
pub const fn hurt_time_is_zero(damage_cooldown: i32) -> bool {
    damage_cooldown <= HURT_WINDOW
}

/// `getMana() >= getManaCost()`.
#[must_use]
pub const fn can_afford(mana: i32, mana_cost: i32) -> bool {
    mana >= mana_cost
}

/// The scan's turn (`Belle:48`, `:51`): every fifth tick of `ticksExisted`.
#[must_use]
pub const fn scans_on(ticks_existed: u32) -> bool {
    ticks_existed.cast_signed() % SCAN_PERIOD == 0
}

/// `Belle:44–46`: a sync every 200 ticks.
#[must_use]
pub const fn syncs_on(ticks_existed: u32) -> bool {
    ticks_existed.cast_signed() % SYNC_PERIOD == 0
}

/// What a scan did to one mob in the box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    /// The flower could not pay: the scan ends.
    Broke,
    /// The mob was still flashing from an earlier hit.
    Skipped,
    /// The mob was hurt for this much.
    Hurt(f32),
}

/// One mob of the scan (`Belle:57–70`): the cost is checked first, then the mob's hurt window.
#[must_use]
pub fn consider(mana: i32, mana_cost: i32, entity_type: &str, damage_cooldown: i32) -> Hit {
    if !can_afford(mana, mana_cost) {
        Hit::Broke
    } else if hurt_time_is_zero(damage_cooldown) {
        Hit::Hurt(damage_for(entity_type))
    } else {
        Hit::Skipped
    }
}

/// One scan over `mobs` (their type ids and damage cooldowns, in the order the level lists them): who is hurt, for how much, and the mana left.
#[must_use]
pub fn scan<'a>(
    mana: i32,
    mana_cost: i32,
    mobs: impl IntoIterator<Item = (&'a str, i32)>,
) -> (Vec<(usize, f32)>, i32) {
    let mut mana = mana;
    let mut hits = Vec::new();
    for (index, (kind, cooldown)) in mobs.into_iter().enumerate() {
        match consider(mana, mana_cost, kind, cooldown) {
            Hit::Broke => break,
            Hit::Skipped => {}
            Hit::Hurt(amount) => {
                hits.push((index, amount));
                mana = (mana - mana_cost).max(0);
            }
        }
    }
    (hits, mana)
}

impl SavedBellethorne {
    /// One server tick (`Belle:41–103`); answers whether to sync.
    fn tick(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        kind: Kind,
    ) -> bool {
        let mut sync = self.flower.tick_base(host, level, pos, true);
        if self.flower.redstone_signal > 0 {
            return sync;
        }
        sync |= syncs_on(self.flower.ticks_existed);
        if scans_on(self.flower.ticks_existed) {
            let mobs = mobs_in_range(host, level, pos, kind.range, |host, entity| {
                kind.target.selects(host, entity)
            });
            let seen: Vec<(String, i32)> = mobs
                .iter()
                .map(|mob| {
                    (
                        shared::entity_id(&*host, *mob).unwrap_or_default(),
                        mob.damage_cooldown_time(&*host).unwrap_or(0),
                    )
                })
                .collect();
            let (hits, mana) = scan(
                self.flower.mana,
                kind.mana_cost,
                seen.iter()
                    .map(|(kind, cooldown)| (kind.as_str(), *cooldown)),
            );
            for (index, amount) in hits {
                let _ = mobs[index].hurt(host, DAMAGE_TYPE, amount, None, None);
            }
            self.flower.mana = mana;
        }
        sync
    }
}

/// Default Bellethorne selector: living non-players (`Belle:54`).
pub(crate) fn default_selector(host: &dyn ServerHost, entity: EntityRef) -> bool {
    host.living(entity)
        .is_some_and(|living| living.player(host).is_none())
}

/// `DreadthornBlockEntity.getSelector`: an `Animal` that is not a baby; only `Animal` saves `InLove`.
pub(crate) fn adult_animal_selector(host: &mut dyn ServerHost, entity: EntityRef) -> bool {
    let baby = host.living(entity).and_then(|living| living.baby(&*host));
    let animal = baby == Some(false)
        && entity
            .nbt(host)
            .is_some_and(|nbt| nbt.get(&state::key(KEY_IN_LOVE)).is_some());
    is_adult_animal(baby, animal)
}

/// `entity instanceof Animal && !animal.isBaby()`, from the entity's baby flag and whether it is an `Animal`.
#[must_use]
pub const fn is_adult_animal(baby: Option<bool>, animal: bool) -> bool {
    animal && matches!(baby, Some(false))
}

/// `getEntitiesOfClass(LivingEntity, box, selector)`: the matching entities in `pos ± range`, to `+ range + 1`.
pub(crate) fn mobs_in_range(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    range: i32,
    mut select: impl FnMut(&mut dyn ServerHost, EntityRef) -> bool,
) -> Vec<EntityRef> {
    let min = pos.map(|c| f64::from(c - range));
    let max = pos.map(|c| f64::from(c + range + 1));
    let mut entities: Vec<EntityRef> = Vec::new();
    let _ = level.visit_entities_in(&*host, min, max, &mut |entity| {
        entities.push(entity);
        std::ops::ControlFlow::Continue(())
    });
    entities
        .into_iter()
        .filter(|entity| select(&mut *host, *entity))
        .collect()
}

pub struct BellethornModule;

impl BotaniaModule for BellethornModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&BellethornWand)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&BellethornWand)
    }

    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let (_, kind) = kind_at(host, level, pos)?;
        let nbt = host.block_entity(level, pos)?.data(host)?;
        Some(readout(
            &read(&nbt),
            kind,
            pos,
            level.game_time(host).unwrap_or(0),
        ))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        shared::register_shared(r);
        for (block, ty, kind) in [
            (&GROUND, TYPE, BELLETHORN),
            (&CHIBI, CHIBI_TYPE, BELLETHORN_CHIBI),
            (&DREADTHORN_BLOCK, DREADTHORN_TYPE, DREADTHORN),
        ] {
            block.register(r);
            let ty = r.block_entity_type(ty).blocks(block.ids()).build();
            let _ = r.block_entity_part(&ty, BellethornPart { kind });
        }
    }
}

/// The Bellethorne's wand side: `WandBindable` and the default `BindableFlowerWandHud`.
struct BellethornWand;

impl BindableBlock for BellethornWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        kind_at(host, level, pos).is_some()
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

impl WandHudBlock for BellethornWand {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        kind_at(host, level, pos).is_some()
    }

    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        if data.get(&state::key(state::KEY_MANA)).is_none() {
            return;
        }
        let Some((id, kind)) = kind_at(host, level, pos) else {
            return;
        };
        let saved = read(data);
        shared::draw_hud(
            host,
            draw,
            level,
            pos,
            id,
            kind.colour,
            &saved.flower,
            shared::BoxExtra::default(),
        );
    }
}

/// `SpecialFlowerBlockEntity.commonTick` for the Bellethorne: the base tick, then the scan.
struct BellethornPart {
    kind: Kind,
}

#[mod_api::sunrise_part]
impl BlockPart for BellethornPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for BellethornPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, mut saved)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), read(view.nbt())))
        else {
            return;
        };
        let sync = saved.tick(event.subject.host(), level, pos, self.kind);
        state::write_back(event, fields(&saved));
        if sync && let Some(handle) = event.subject.with_view(|view| view.handle()) {
            let _ = handle.sync(event.subject.host());
        }
    }

    /// `writeToPacketNBT`: the flower's fields, for the wand HUD.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(compound(read(event.entity.nbt()).flower.update_fields()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::flowers::{KEY_BINDING, KEY_TICKS_EXISTED};
    use crate::state::{KEY_MANA, key};

    fn saved(mana: i32) -> SavedBellethorne {
        SavedBellethorne {
            flower: FunctionalFlower {
                mana,
                max_mana: MAX_MANA,
                binding: Some([4, 64, -2]),
                ticks_existed: 9,
                redstone_signal: 0,
            },
        }
    }

    #[test]
    fn the_saved_flower_round_trips() {
        let flower = saved(640);
        let nbt = compound(fields(&flower));
        assert_eq!(read(&nbt), flower);
        assert_eq!(nbt.get(&key(KEY_MANA)), Some(&Tag::Int(640)));
        assert_eq!(nbt.get(&key(KEY_TICKS_EXISTED)), Some(&Tag::Int(9)));
        assert!(nbt.get(&key(KEY_BINDING)).is_some());
    }

    #[test]
    fn a_fresh_flower_is_empty_with_a_thousand_mana_cap() {
        let fresh = read(&Compound::new());
        assert_eq!(fresh.flower.mana, 0);
        assert_eq!(fresh.flower.max_mana, 1000);
        assert_eq!(fresh.flower.binding, None);
    }

    #[test]
    fn mana_reads_clamped_to_the_cap() {
        let nbt = compound(vec![(KEY_MANA, Tag::Int(5000))]);
        assert_eq!(read(&nbt).flower.mana, 1000);
    }

    #[test]
    fn a_witch_takes_twenty_and_anything_else_four() {
        assert_eq!(damage_for("minecraft:witch"), 20.0);
        assert_eq!(damage_for("minecraft:zombie"), 4.0);
        assert_eq!(damage_for("minecraft:armor_stand"), 4.0);
        assert_eq!(damage_for(""), 4.0);
    }

    #[test]
    fn the_hurt_window_opens_ten_ticks_after_a_hit() {
        assert!(hurt_time_is_zero(0));
        assert!(hurt_time_is_zero(10));
        assert!(!hurt_time_is_zero(11));
        assert!(!hurt_time_is_zero(20));
    }

    #[test]
    fn a_mob_is_hit_every_tenth_tick_by_a_scan_every_fifth() {
        let mut cooldown = 0;
        let mut hits = Vec::new();
        for tick in 0..30 {
            if tick % SCAN_PERIOD == 0
                && matches!(
                    consider(MAX_MANA, MANA_COST, "minecraft:zombie", cooldown),
                    Hit::Hurt(_)
                )
            {
                hits.push(tick);
                cooldown = 20;
            }
            cooldown = (cooldown - 1).max(0);
        }
        assert_eq!(hits, [0, 10, 20]);
    }

    #[test]
    fn the_cost_is_twenty_four() {
        assert!(!can_afford(23, MANA_COST));
        assert!(can_afford(24, MANA_COST));
        assert!(can_afford(1000, MANA_COST));
    }

    #[test]
    fn a_scan_stops_at_the_first_mob_it_cannot_pay_for() {
        assert_eq!(consider(23, 24, "minecraft:zombie", 0), Hit::Broke);
        assert_eq!(consider(23, 24, "minecraft:zombie", 20), Hit::Broke);
        assert_eq!(consider(24, 24, "minecraft:zombie", 0), Hit::Hurt(4.0));
        assert_eq!(consider(24, 24, "minecraft:witch", 5), Hit::Hurt(20.0));
        assert_eq!(consider(24, 24, "minecraft:zombie", 15), Hit::Skipped);
    }

    #[test]
    fn mana_for_two_hits_pays_for_exactly_two() {
        let mobs = [("minecraft:zombie", 0); 5];
        let (hits, mana) = scan(48, MANA_COST, mobs);
        assert_eq!(hits, [(0, 4.0), (1, 4.0)]);
        assert_eq!(mana, 0);
    }

    #[test]
    fn a_scan_skips_the_flashing_and_hits_the_rest() {
        let mobs = [
            ("minecraft:zombie", 20),
            ("minecraft:witch", 0),
            ("minecraft:skeleton", 11),
            ("minecraft:creeper", 10),
        ];
        let (hits, mana) = scan(100, MANA_COST, mobs);
        assert_eq!(hits, [(1, 20.0), (3, 4.0)]);
        assert_eq!(mana, 52);
    }

    #[test]
    fn a_scan_with_too_little_mana_or_nobody_does_nothing() {
        assert_eq!(
            scan(23, MANA_COST, [("minecraft:zombie", 0)]),
            (Vec::new(), 23)
        );
        assert_eq!(scan(1000, MANA_COST, []), (Vec::new(), 1000));
    }

    #[test]
    fn the_scan_breaks_at_the_first_unaffordable_mob_even_if_a_later_one_would_be_skipped() {
        let mobs = [
            ("minecraft:zombie", 0),
            ("minecraft:zombie", 20),
            ("minecraft:zombie", 0),
        ];
        let (hits, mana) = scan(24, MANA_COST, mobs);
        assert_eq!(hits, [(0, 4.0)]);
        assert_eq!(mana, 0);
    }

    #[test]
    fn the_scan_runs_every_fifth_tick_and_the_sync_every_two_hundredth() {
        assert!(scans_on(0));
        assert!(!scans_on(1));
        assert!(scans_on(5));
        assert!(scans_on(1000));
        assert!(!scans_on(1001));
        assert!(syncs_on(200));
        assert!(syncs_on(400));
        assert!(!syncs_on(201));
        assert!(!scans_on(u32::MAX));
    }

    #[test]
    fn the_readout_matches_the_slice_five_format() {
        let mut flower = saved(24);
        flower.flower.redstone_signal = 7;
        assert_eq!(
            readout(&flower, BELLETHORN, [1, 64, -3], 99),
            "Bellethorne at [1, 64, -3]: 24/1000 mana, binding [4, 64, -2], redstone 7, range 6, t=99"
        );
        flower.flower.binding = None;
        flower.flower.redstone_signal = 0;
        assert_eq!(
            readout(&flower, BELLETHORN, [0, 70, 0], 7),
            "Bellethorne at [0, 70, 0]: 24/1000 mana, binding none, redstone 0, range 6, t=7"
        );
    }

    #[test]
    fn the_update_tag_clears_a_binding_on_the_client() {
        let mut unbound = saved(1);
        unbound.flower.binding = None;
        let tag = compound(unbound.flower.update_fields());
        assert_eq!(
            tag.get(&key(KEY_BINDING)),
            Some(&Tag::Compound(Compound::new()))
        );
    }

    #[test]
    fn the_blocks_are_the_ground_petite_and_dreadthorn_pairs() {
        assert_eq!(
            GROUND.ids(),
            ["botania:bellethorn", "botania:floating_bellethorn"]
        );
        assert_eq!(
            CHIBI.ids(),
            [
                "botania:bellethorn_chibi",
                "botania:floating_bellethorn_chibi"
            ]
        );
        assert_eq!(
            DREADTHORN_BLOCK.ids(),
            ["botania:dreadthorn", "botania:floating_dreadthorn"]
        );
        assert_eq!(
            (ID, CHIBI_ID, DREADTHORN_ID),
            (GROUND.ids()[0], CHIBI.ids()[0], DREADTHORN_BLOCK.ids()[0])
        );
    }

    #[test]
    fn the_petite_reaches_one_block_and_the_rest_of_the_family_six() {
        assert_eq!(BELLETHORN.range, 6);
        assert_eq!(BELLETHORN_CHIBI.range, 1);
        assert_eq!(DREADTHORN.range, 6);
        assert_eq!(BELLETHORN_CHIBI.mana_cost, 24);
        assert_eq!(BELLETHORN_CHIBI.target, Target::Mobs);
        assert_eq!(BELLETHORN_CHIBI.colour, BELLETHORN.colour);
    }

    #[test]
    fn only_an_adult_animal_is_a_dreadthorn_target() {
        assert!(is_adult_animal(Some(false), true));
        assert!(!is_adult_animal(Some(true), true));
        assert!(!is_adult_animal(Some(false), false));
        assert!(!is_adult_animal(None, true));
        assert!(!is_adult_animal(Some(true), false));
    }

    #[test]
    fn the_dreadthorn_costs_thirty_and_has_its_own_colour_and_target() {
        assert_eq!(DREADTHORN.mana_cost, 30);
        assert_eq!(DREADTHORN.colour, 0x26_0B45);
        assert_eq!(DREADTHORN.target, Target::AdultAnimals);
        assert_eq!(DREADTHORN.name, "Dreadthorn");
    }

    #[test]
    fn the_dreadthorn_pays_thirty_a_hit_and_stops_when_it_cannot() {
        assert_eq!(
            consider(29, DREADTHORN.mana_cost, "minecraft:cow", 0),
            Hit::Broke
        );
        assert_eq!(
            consider(30, DREADTHORN.mana_cost, "minecraft:cow", 0),
            Hit::Hurt(4.0)
        );
        let cows = [("minecraft:cow", 0); 4];
        let (hits, mana) = scan(100, DREADTHORN.mana_cost, cows);
        assert_eq!(hits, [(0, 4.0), (1, 4.0), (2, 4.0)]);
        assert_eq!(mana, 10);
    }

    #[test]
    fn the_readout_names_each_member_of_the_family() {
        let flower = saved(30);
        assert_eq!(
            readout(&flower, BELLETHORN_CHIBI, [0, 64, 0], 1),
            "Petite Bellethorne at [0, 64, 0]: 30/1000 mana, binding [4, 64, -2], redstone 0, range 1, t=1"
        );
        assert_eq!(
            readout(&flower, DREADTHORN, [0, 64, 0], 1),
            "Dreadthorn at [0, 64, 0]: 30/1000 mana, binding [4, 64, -2], redstone 0, range 6, t=1"
        );
    }
}
