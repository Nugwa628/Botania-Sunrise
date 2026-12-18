//! Loonium (`LooniumBlockEntity`, `LooniumComponent`, `LooniumStructureConfiguration`; s9.md §3.9; lane s9-loonium).
use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::ops::ControlFlow;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use mod_api::serde_json::{self, Map, Value};
use mod_api::{
    self, ActiveEffect, AttachmentCodec, AttachmentDescriptor, AttachmentError, AttachmentKey,
    AttributeModifier, AttributeOperation, BlockEntityPart, BlockEntityTickEvent,
    BlockEntityUpdateTagEvent, BlockPart, ClientHost, CodecContext, Compound, Despawn, DrawContext,
    EntityRef, EquipmentSlot, Flow, GameEventContext, Holder, Host, Identifier, ItemDrop, ItemKey,
    ItemResource, ItemStack, LevelRef, LivingDropsEvent, LivingRef, MobDespawnEvent,
    ModifierLifetime, PackType, Registrar, RegistrationContext, ReloadContext, ScoreHolder,
    ServerHost, SpawnReason, Tag, TagKey, TagsUpdateCause, TagsUpdatedEvent, Text,
};

use super::hopperhock::shared::{self, BoxExtra, FlowerBlock};
use crate::client::hud::WandHudBlock;
use crate::content::flowers::variant;
use crate::content::flowers::{self, BindTarget, FunctionalFlower, flower_readout};
use crate::content::wand::BindableBlock;
use crate::mana::hud;
use crate::module::BotaniaModule;
use crate::state::{self, KEY_MANA, compound, key};

/// `BotaniaFlowerBlocks.LOONIUM`.
pub const ID: &str = "botania:loonium";
pub const FLOATING_ID: &str = "botania:floating_loonium";
const TYPE: &str = "loonium";
const NAME: &str = "Loonium";
/// `LooniumBlockEntity.getColor`.
const COLOUR: u32 = 12_754_274;
/// `LooniumBlockEntity.getMaxMana`, and the largest `manaCost` a config may ask.
const MAX_MANA: i32 = 35_000;
/// `RANGE`: the spawn square, `CHECK_RANGE`: the box the nearby mobs are counted in.
const RANGE: f64 = 5.0;
const CHECK_RANGE: f64 = 9.0;
/// Every hundred ticks the flower may spawn (`ticksExisted % 100`).
const PERIOD: u32 = 100;
/// `LooniumBlockEntity.LOONIUM_TEAM_NAME` (D5: a real scoreboard team).
const TEAM: &str = "Loonium Monsters";
const TAG_SLOW_DESPAWN: &str = "botania:loonium_slow_despawn";
const TAG_DROP: &str = "botania:loonium_drop";
const DEFAULT_CONFIG: &str = "botania:default";
const DEFAULT_LOOT: &str = "botania:loonium/default";
/// The folder `ConfigDataManagerImpl` reads, under every namespace's data.
const CONFIG_DIR: &str = "loonium_config";
/// `MobCategory.MONSTER`'s despawn distance, which `MobMixin` keeps a Loonium mob just inside.
const HARD_DESPAWN: f64 = 128.0;
/// `Mob.checkDespawn`: idle for this long, then a one in this many chance a tick.
const IDLE_TICKS: i32 = 600;
const IDLE_ODDS: u32 = 800;
/// `ItemEntity.setDefaultPickUpDelay`.
const PICKUP_DELAY: i32 = 10;

const KEY_LOOT_TABLE: &str = "lootTable";
const KEY_DETECTED: &str = "detectedStructure";
const KEY_CONFIG_OVERRIDE: &str = "configOverride";
const KEY_ATTUNE_DISPLAY: &str = "attuneDisplayOverride";
const KEY_TO_DROP: &str = "toDrop";
const KEY_OVERRIDE_DROP: &str = "overrideDrop";
const KEY_SLOW_DESPAWN: &str = "slowDespawn";

static BLOCKS: [FlowerBlock; 2] = [FlowerBlock::new(ID), FlowerBlock::new(FLOATING_ID)];
static COMPONENT: OnceLock<AttachmentKey<LooniumMob>> = OnceLock::new();
static BLACKLIST: OnceLock<TagKey> = OnceLock::new();
static OFFHAND: OnceLock<TagKey> = OnceLock::new();
static TOOLS: OnceLock<Vec<TagKey>> = OnceLock::new();
static CONFIGS: RwLock<Option<Arc<ConfigSet>>> = RwLock::new(None);

fn holds(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    BLOCKS.iter().any(|block| block.is_at(host, level, pos))
}

// ---- configs (`LooniumStructureConfiguration`, `LooniumMobSpawnData` and their codecs) ----

/// `StructureSpawnOverride.BoundingBoxType`: whether a structure counts by the piece the flower is in or by its whole box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bounds {
    Piece,
    Full,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EffectSpec {
    effect: String,
    duration: i32,
    amplifier: i32,
}

#[derive(Clone, Debug, PartialEq)]
struct AttributeSpec {
    name: String,
    attribute: String,
    amount: f64,
    operation: AttributeOperation,
}

#[derive(Clone, Debug, PartialEq)]
struct MobSpec {
    kind: String,
    weight: i32,
    nbt: Option<Compound>,
    baby: Option<bool>,
    equipment_table: Option<String>,
    effects: Option<Vec<EffectSpec>>,
    attributes: Option<Vec<AttributeSpec>>,
}

/// A config file as written: every field but `parent` may be left to the parent.
#[derive(Clone, Debug, Default, PartialEq)]
struct RawConfig {
    parent: Option<String>,
    mana_cost: Option<i32>,
    max_nearby_mobs: Option<i32>,
    bounds: Option<Bounds>,
    mobs: Option<Vec<MobSpec>>,
    attributes: Option<Vec<AttributeSpec>>,
    effects: Option<Vec<EffectSpec>>,
}

/// An effective config (`getEffectiveConfig`): the file with its parents' fields filled in.
#[derive(Clone, Debug, PartialEq)]
struct Config {
    mana_cost: i32,
    max_nearby_mobs: i32,
    bounds: Bounds,
    mobs: Vec<MobSpec>,
    attributes: Vec<AttributeSpec>,
    effects: Vec<EffectSpec>,
}

impl MobSpec {
    /// The modifiers the mob takes: its own list when it has one, else the config's (`applyAttributesAndEffects`).
    fn attributes<'a>(&'a self, config: &'a Config) -> &'a [AttributeSpec] {
        self.attributes.as_deref().unwrap_or(&config.attributes)
    }

    fn effects<'a>(&'a self, config: &'a Config) -> &'a [EffectSpec] {
        self.effects.as_deref().unwrap_or(&config.effects)
    }
}

fn object<'a>(json: &'a Value, what: &str) -> Result<&'a Map<String, Value>, String> {
    json.as_object()
        .ok_or_else(|| format!("{what} is not an object"))
}

fn known(object: &Map<String, Value>, what: &str, fields: &[&str]) -> Result<(), String> {
    match object.keys().find(|name| !fields.contains(&name.as_str())) {
        Some(name) => Err(format!("{what} has an unknown field `{name}`")),
        None => Ok(()),
    }
}

fn int(
    object: &Map<String, Value>,
    field: &str,
    min: i64,
    max: i64,
) -> Result<Option<i32>, String> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    let number = value
        .as_i64()
        .ok_or_else(|| format!("`{field}` is not a whole number"))?;
    if !(min..=max).contains(&number) {
        return Err(format!("`{field}` {number} is not in {min}..={max}"));
    }
    i32::try_from(number)
        .map(Some)
        .map_err(|_| format!("`{field}` {number} does not fit"))
}

fn text<'a>(object: &'a Map<String, Value>, field: &str) -> Result<Option<&'a str>, String> {
    match object.get(field) {
        None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value)),
        Some(_) => Err(format!("`{field}` is not a string")),
    }
}

fn identifier(value: &str, what: &str) -> Result<String, String> {
    Identifier::parse(value)
        .map(|id| id.to_string())
        .map_err(|_| format!("{what} `{value}` is not an identifier"))
}

fn list<'a>(object: &'a Map<String, Value>, field: &str) -> Result<Option<&'a [Value]>, String> {
    match object.get(field) {
        None => Ok(None),
        Some(Value::Array(values)) => Ok(Some(values)),
        Some(_) => Err(format!("`{field}` is not a list")),
    }
}

/// `LooniumMobEffectToApply.CODEC`: `duration` -1 (absent) is infinite, `amplifier` 0 to 255.
fn parse_effect(json: &Value) -> Result<EffectSpec, String> {
    let object = object(json, "an effect")?;
    known(object, "an effect", &["effect", "duration", "amplifier"])?;
    let effect = text(object, "effect")?.ok_or("an effect has no `effect`")?;
    Ok(EffectSpec {
        effect: identifier(effect, "effect")?,
        duration: int(object, "duration", 1, i64::from(i32::MAX))?.unwrap_or(-1),
        amplifier: int(object, "amplifier", 0, 255)?.unwrap_or(0),
    })
}

/// The operation by 26.3's name or by the 1.20 name the upstream data files use.
fn operation_of(name: &str) -> Option<AttributeOperation> {
    match name {
        "add_value" | "addition" => Some(AttributeOperation::AddValue),
        "add_multiplied_base" | "multiply_base" => Some(AttributeOperation::AddMultipliedBase),
        "add_multiplied_total" | "multiply_total" => Some(AttributeOperation::AddMultipliedTotal),
        _ => None,
    }
}

/// An attribute id in 26.3's spelling: 1.20's `generic.` (and `horse.`, `zombie.`) path prefixes are gone.
fn attribute_id(value: &str) -> Result<String, String> {
    let id = identifier(value, "attribute")?;
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", &id));
    let path = ["generic.", "horse.", "zombie."]
        .iter()
        .find_map(|prefix| path.strip_prefix(prefix))
        .unwrap_or(path);
    Ok(format!("{namespace}:{path}"))
}

/// `LooniumMobAttributeModifier.CODEC` in 26.3's attribute ids and operation names.
fn parse_attribute(json: &Value) -> Result<AttributeSpec, String> {
    let object = object(json, "an attribute modifier")?;
    known(
        object,
        "an attribute modifier",
        &["name", "attribute", "amount", "operation"],
    )?;
    let name = text(object, "name")?.ok_or("an attribute modifier has no `name`")?;
    let attribute = text(object, "attribute")?.ok_or("an attribute modifier has no `attribute`")?;
    let amount = object
        .get("amount")
        .and_then(Value::as_f64)
        .ok_or("an attribute modifier has no numeric `amount`")?;
    let operation = text(object, "operation")?.ok_or("an attribute modifier has no `operation`")?;
    Ok(AttributeSpec {
        name: name.to_owned(),
        attribute: attribute_id(attribute)?,
        amount,
        operation: operation_of(operation)
            .ok_or_else(|| format!("operation `{operation}` is not add_value, add_multiplied_base or add_multiplied_total"))?,
    })
}

/// A JSON value as the NBT a vanilla codec reads it as: integers are ints, other numbers doubles, booleans bytes.
fn json_tag(value: &Value) -> Result<Tag, String> {
    Ok(match value {
        Value::Bool(flag) => Tag::Byte(i8::from(*flag)),
        Value::Number(number) => match number.as_i64() {
            Some(whole) => i32::try_from(whole).map_or(Tag::Long(whole), Tag::Int),
            None => Tag::Double(number.as_f64().ok_or("a number has no value")?.to_bits()),
        },
        Value::String(text) => Tag::String(text.as_str().into()),
        Value::Array(values) => Tag::List(values.iter().map(json_tag).collect::<Result<_, _>>()?),
        Value::Object(fields) => Tag::Compound(json_compound(fields)?),
        Value::Null => return Err("`null` has no NBT form".into()),
    })
}

fn json_compound(fields: &Map<String, Value>) -> Result<Compound, String> {
    let mut nbt = Compound::new();
    for (name, value) in fields {
        nbt.insert(key(name), json_tag(value)?);
    }
    Ok(nbt)
}

/// `LooniumMobSpawnData.CODEC`.
fn parse_mob(json: &Value) -> Result<MobSpec, String> {
    let object = object(json, "a spawned mob")?;
    known(
        object,
        "a spawned mob",
        &[
            "type",
            "weight",
            "spawnAsBaby",
            "nbt",
            "equipmentTable",
            "effectsToApply",
            "attributeModifiers",
        ],
    )?;
    let kind = text(object, "type")?.ok_or("a spawned mob has no `type`")?;
    let weight =
        int(object, "weight", 0, i64::from(i32::MAX))?.ok_or("a spawned mob has no `weight`")?;
    let baby = match object.get("spawnAsBaby") {
        None => None,
        Some(Value::Bool(flag)) => Some(*flag),
        Some(_) => return Err("`spawnAsBaby` is not a boolean".into()),
    };
    let nbt = match object.get("nbt") {
        None => None,
        Some(value) => Some(json_compound(self::object(value, "`nbt`")?)?),
    };
    let equipment_table = text(object, "equipmentTable")?
        .map(|table| identifier(table, "equipment table"))
        .transpose()?;
    let effects = list(object, "effectsToApply")?
        .map(|values| {
            values
                .iter()
                .map(parse_effect)
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    let attributes = list(object, "attributeModifiers")?
        .map(|values| {
            values
                .iter()
                .map(parse_attribute)
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    Ok(MobSpec {
        kind: identifier(kind, "mob type")?,
        weight,
        nbt,
        baby,
        equipment_table,
        effects,
        attributes,
    })
}

/// `LooniumStructureConfiguration.CODEC`, with its `validate`: a config without a parent names the cost, box type and mobs.
fn parse_config(json: &Value) -> Result<RawConfig, String> {
    let object = object(json, "the config")?;
    known(
        object,
        "the config",
        &[
            "parent",
            "manaCost",
            "maxNearbyMobs",
            "boundingBoxType",
            "spawnedMobs",
            "attributeModifiers",
            "effectsToApply",
        ],
    )?;
    let bounds = match text(object, "boundingBoxType")? {
        None => None,
        Some("piece") => Some(Bounds::Piece),
        Some("full") => Some(Bounds::Full),
        Some(other) => return Err(format!("boundingBoxType `{other}` is not piece or full")),
    };
    let mobs = list(object, "spawnedMobs")?
        .map(|values| values.iter().map(parse_mob).collect::<Result<Vec<_>, _>>())
        .transpose()?;
    let raw = RawConfig {
        parent: text(object, "parent")?
            .map(|parent| identifier(parent, "parent"))
            .transpose()?,
        mana_cost: int(object, "manaCost", 0, i64::from(MAX_MANA))?,
        max_nearby_mobs: int(object, "maxNearbyMobs", 1, i64::from(i32::MAX))?,
        bounds,
        mobs,
        attributes: list(object, "attributeModifiers")?
            .map(|values| {
                values
                    .iter()
                    .map(parse_attribute)
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?,
        effects: list(object, "effectsToApply")?
            .map(|values| {
                values
                    .iter()
                    .map(parse_effect)
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?,
    };
    if raw.mobs.as_ref().is_some_and(Vec::is_empty) {
        return Err("spawnedMobs cannot be empty".into());
    }
    if raw.parent.is_none()
        && (raw.mana_cost.is_none()
            || raw.max_nearby_mobs.is_none()
            || raw.bounds.is_none()
            || raw.mobs.is_none())
    {
        return Err(
            "manaCost, maxNearbyMobs, boundingBoxType and spawnedMobs must be specified if there is no parent configuration"
                .into(),
        );
    }
    Ok(raw)
}

/// `getEffectiveConfig`: `id`'s fields, each missing one taken from its parent's effective config.
fn resolve(
    id: &str,
    raws: &BTreeMap<String, RawConfig>,
    seen: &mut Vec<String>,
) -> Result<Config, String> {
    if seen.iter().any(|earlier| earlier == id) {
        return Err(format!("`{id}` is its own ancestor"));
    }
    seen.push(id.to_owned());
    let raw = raws
        .get(id)
        .ok_or_else(|| format!("config `{id}` does not exist"))?;
    let parent = raw
        .parent
        .as_deref()
        .map(|parent| resolve(parent, raws, seen))
        .transpose()?;
    seen.pop();
    let own = raw.clone();
    let inherit = parent.as_ref();
    Ok(Config {
        mana_cost: own
            .mana_cost
            .or(inherit.map(|p| p.mana_cost))
            .ok_or("no manaCost")?,
        max_nearby_mobs: own
            .max_nearby_mobs
            .or(inherit.map(|p| p.max_nearby_mobs))
            .ok_or("no maxNearbyMobs")?,
        bounds: own
            .bounds
            .or(inherit.map(|p| p.bounds))
            .ok_or("no boundingBoxType")?,
        mobs: own
            .mobs
            .or_else(|| inherit.map(|p| p.mobs.clone()))
            .ok_or("no spawnedMobs")?,
        attributes: own
            .attributes
            .or_else(|| inherit.map(|p| p.attributes.clone()))
            .unwrap_or_default(),
        effects: own
            .effects
            .or_else(|| inherit.map(|p| p.effects.clone()))
            .unwrap_or_default(),
    })
}

/// Every effective config by id; a file that did not parse or resolve is left out and named in `errors`.
#[derive(Debug, Default)]
struct ConfigSet {
    effective: BTreeMap<String, Config>,
    errors: Vec<String>,
}

impl ConfigSet {
    fn build(files: &[(String, Result<Value, String>)]) -> Self {
        let mut raws = BTreeMap::new();
        let mut set = Self::default();
        for (id, json) in files {
            match json.as_ref().map_err(Clone::clone).and_then(parse_config) {
                Ok(raw) => {
                    raws.insert(id.clone(), raw);
                }
                Err(why) => set.errors.push(format!("{id}: {why}")),
            }
        }
        for id in raws.keys() {
            match resolve(id, &raws, &mut Vec::new()) {
                Ok(config) => {
                    set.effective.insert(id.clone(), config);
                }
                Err(why) => set.errors.push(format!("{id}: {why}")),
            }
        }
        set
    }

    fn get(&self, id: &str) -> Option<&Config> {
        self.effective.get(id)
    }

    /// The structure ids a flower can attune to: every config but `botania:default`.
    fn structure_ids(&self) -> impl Iterator<Item = &str> {
        self.effective
            .keys()
            .map(String::as_str)
            .filter(|id| *id != DEFAULT_CONFIG)
    }
}

/// `ConfigDataManagerImpl`'s id for a resource `ns:loonium_config/path.json`: `ns:path`.
/// Sunrise mods cannot ship custom folders under `data/minecraft/`, so vanilla structure configs
/// live at `botania:loonium_config/minecraft/<path>.json` and map back to `minecraft:<path>`.
fn config_id(resource: &Identifier) -> Option<String> {
    let path = resource
        .path()
        .strip_prefix(CONFIG_DIR)?
        .strip_prefix('/')?;
    let name = path.strip_suffix(".json")?;
    if name.is_empty() {
        return None;
    }
    if resource.namespace() == "botania"
        && let Some(vanilla) = name.strip_prefix("minecraft/")
    {
        return (!vanilla.is_empty()).then(|| format!("minecraft:{vanilla}"));
    }
    Some(format!("{}:{name}", resource.namespace()))
}

fn load_files(cx: &dyn ReloadContext) -> Vec<(String, Result<Value, String>)> {
    cx.list_resources(PackType::ServerData, CONFIG_DIR, ".json")
        .into_iter()
        .filter_map(|resource| {
            let id = config_id(&resource)?;
            let json = (|| {
                let mut reader = cx
                    .open_resource(PackType::ServerData, &resource)
                    .map_err(|e| format!("cannot open: {e:?}"))?
                    .ok_or("vanished while loading")?;
                let mut bytes = String::new();
                reader
                    .read_to_string(&mut bytes)
                    .map_err(|e| e.to_string())?;
                serde_json::from_str(&bytes).map_err(|e| e.to_string())
            })();
            Some((id, json))
        })
        .collect()
}

fn configs() -> Arc<ConfigSet> {
    CONFIGS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_default()
}

// ---- which structures the flower sits in, and what that makes it spawn ----

/// What `detectedStructure` holds: each structure the flower is in, `true` when inside one of its pieces.
type Detected = Vec<(String, bool)>;

/// `ResourceLocation.compareTo`: by path, then namespace (the `Object2BooleanRBTreeMap`'s order).
fn by_location(a: &str, b: &str) -> std::cmp::Ordering {
    let (an, ap) = a.split_once(':').unwrap_or(("minecraft", a));
    let (bn, bp) = b.split_once(':').unwrap_or(("minecraft", b));
    ap.cmp(bp).then_with(|| an.cmp(bn))
}

/// What the level answers about the structures at the flower.
trait Structures {
    fn piece_at(&self, structure: &str) -> bool;
    fn within(&self, structure: &str) -> bool;
}

/// `detectStructure`: each configured structure whose piece, or failing that whose box, holds the flower.
fn detect<'a>(ids: impl Iterator<Item = &'a str>, level: &dyn Structures) -> Detected {
    let mut found: Detected = ids
        .filter_map(|id| {
            if level.piece_at(id) {
                Some((id.to_owned(), true))
            } else {
                level.within(id).then(|| (id.to_owned(), false))
            }
        })
        .collect();
    found.sort_by(|a, b| by_location(&a.0, &b.0));
    found
}

fn encode_detected(detected: &Detected) -> String {
    detected
        .iter()
        .map(|(id, piece)| format!("{id}|{piece}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn decode_detected(text: &str) -> Detected {
    if text.is_empty() {
        return Vec::new();
    }
    text.split(',')
        .map(|entry| match entry.split_once('|') {
            Some((id, piece)) => (id.to_owned(), piece.eq_ignore_ascii_case("true")),
            None => (entry.to_owned(), false),
        })
        .collect()
}

/// `botania:loonium/<ns>/<path>`, the loot table of a structure.
fn structure_table(structure: &str) -> String {
    let (namespace, path) = structure
        .split_once(':')
        .unwrap_or(("minecraft", structure));
    format!("botania:loonium/{namespace}/{path}")
}

/// One thing a spawn can be attuned to: a structure (or `botania:default`), the loot table it rolls and its config.
#[derive(Clone, Debug, PartialEq)]
struct Target<'a> {
    structure: String,
    table: String,
    config: &'a Config,
}

/// `determineStructureConfigs` and `determineLootTables`: the targets one spawn picks among.
fn targets<'a>(
    set: &'a ConfigSet,
    detected: &[(String, bool)],
    config_override: Option<&str>,
    table_override: Option<&str>,
) -> Vec<Target<'a>> {
    let Some(default) = set.get(DEFAULT_CONFIG) else {
        return Vec::new();
    };
    let mut configs: BTreeMap<&str, &Config> = BTreeMap::new();
    if let Some(chosen) = config_override {
        configs.insert(DEFAULT_CONFIG, set.get(chosen).unwrap_or(default));
    } else {
        for (id, piece) in detected {
            let config = set.get(id).unwrap_or(default);
            if *piece || config.bounds == Bounds::Full {
                configs.insert(id, config);
            }
        }
        configs.insert(DEFAULT_CONFIG, default);
    }
    let mut tables: Vec<(String, String)> = match table_override {
        Some(table) => vec![(DEFAULT_CONFIG.to_owned(), table.to_owned())],
        None => configs
            .keys()
            .filter(|id| **id != DEFAULT_CONFIG)
            .map(|id| ((*id).to_owned(), structure_table(id)))
            .collect(),
    };
    if tables.is_empty() {
        tables.push((DEFAULT_CONFIG.to_owned(), DEFAULT_LOOT.to_owned()));
    }
    tables
        .into_iter()
        .map(|(structure, table)| Target {
            config: configs.get(structure.as_str()).copied().unwrap_or(default),
            structure,
            table,
        })
        .collect()
}

// ---- spawning ----

/// What one spawn does to the world; the real one is [`LevelArena`].
trait Arena {
    type Loot;

    fn roll(&mut self, bound: i32) -> i32;
    fn roll_double(&mut self) -> f64;
    fn roll_float(&mut self) -> f32;
    /// Mobs of `kinds` within [`CHECK_RANGE`] of the flower.
    fn nearby(&mut self, kinds: &HashSet<&str>) -> usize;
    /// `pickRandomLootItem`: one stack of `table`, none when it rolls nothing usable.
    fn loot(&mut self, table: &str) -> Option<Self::Loot>;
    fn has_room(&mut self, kind: &str, at: [f64; 3]) -> bool;
    /// The level's `getMaxBuildHeight`.
    fn ceiling(&mut self) -> f64;
    /// Create, set up and add the mob; false when the level refuses it.
    fn spawn(&mut self, plan: &Plan<'_>, loot: Self::Loot) -> bool;
}

/// Where and what one spawn makes.
struct Plan<'a> {
    mob: &'a MobSpec,
    config: &'a Config,
    table: &'a str,
    at: [f64; 3],
    yaw: f32,
}

/// `WeightedRandomList.getRandom`: the entry the roll below the total weight falls in.
fn pick_weighted<'a, A: Arena>(arena: &mut A, mobs: &'a [MobSpec]) -> Option<&'a MobSpec> {
    let total: i64 = mobs.iter().map(|mob| i64::from(mob.weight)).sum();
    if total <= 0 {
        return None;
    }
    let mut roll = i64::from(arena.roll(i32::try_from(total).ok()?));
    mobs.iter().find(|mob| {
        roll -= i64::from(mob.weight);
        roll < 0
    })
}

/// `tickFlower`'s spawn: answers whether a mob was added (and so the mana is spent).
fn spawn_one<A: Arena>(arena: &mut A, origin: [i32; 3], target: &Target<'_>, mana: i32) -> bool {
    let config = target.config;
    if mana < config.mana_cost {
        return false;
    }
    let kinds: HashSet<&str> = config.mobs.iter().map(|mob| mob.kind.as_str()).collect();
    let max = usize::try_from(config.max_nearby_mobs).unwrap_or(usize::MAX);
    if arena.nearby(&kinds) >= max {
        return false;
    }
    let Some(mob) = pick_weighted(arena, &config.mobs) else {
        return false;
    };
    let Some(loot) = arena.loot(&target.table) else {
        return false;
    };
    let x = f64::from(origin[0]) + 0.5 - RANGE + 2.0 * RANGE * arena.roll_double();
    let mut y = f64::from(origin[1]);
    let z = f64::from(origin[2]) + 0.5 - RANGE + 2.0 * RANGE * arena.roll_double();
    while !arena.has_room(&mob.kind, [x, y, z]) {
        y += 1.0;
        if y >= arena.ceiling() {
            return false;
        }
    }
    let yaw = arena.roll_float() * 360.0;
    arena.spawn(
        &Plan {
            mob,
            config,
            table: &target.table,
            at: [x, y, z],
            yaw,
        },
        loot,
    )
}

/// The slot a rolled equipment stack goes to, given the slots already taken (`lambda$spawnMob$1`).
fn pick_slot(taken: &HashSet<usize>, natural: EquipmentSlot, tool: bool) -> Option<EquipmentSlot> {
    let mut slot = natural;
    if taken.contains(&(natural as usize)) {
        slot = if taken.contains(&(EquipmentSlot::MainHand as usize)) && !tool {
            EquipmentSlot::OffHand
        } else {
            EquipmentSlot::MainHand
        };
    }
    (!taken.contains(&(slot as usize))).then_some(slot)
}

/// `EquipmentSlot.isArmor`.
const fn is_armor(slot: EquipmentSlot) -> bool {
    matches!(
        slot,
        EquipmentSlot::Feet
            | EquipmentSlot::Legs
            | EquipmentSlot::Chest
            | EquipmentSlot::Head
            | EquipmentSlot::Body
    )
}

// ---- the saved flower ----

/// A saved Loonium: the base plus what it was attuned to.
#[derive(Clone, Debug, Default, PartialEq)]
struct Saved {
    flower: FunctionalFlower,
    /// `None` until the first detection, as upstream's null map.
    detected: Option<Detected>,
    loot_table: Option<String>,
    config_override: Option<String>,
    attune_display: Option<String>,
}

fn read_string(nbt: &Compound, name: &str) -> Option<String> {
    match nbt.get(&key(name)) {
        Some(Tag::String(text)) => text.to_string().ok(),
        _ => None,
    }
}

impl Saved {
    fn read(nbt: &Compound) -> Self {
        Self {
            flower: FunctionalFlower::read(nbt, MAX_MANA),
            detected: read_string(nbt, KEY_DETECTED).map(|text| decode_detected(&text)),
            loot_table: read_string(nbt, KEY_LOOT_TABLE),
            config_override: read_string(nbt, KEY_CONFIG_OVERRIDE),
            attune_display: read_string(nbt, KEY_ATTUNE_DISPLAY),
        }
    }

    /// The saved keys beyond the base, each present only when set (`writeToPacketNBT`).
    fn extras(&self) -> Vec<(&'static str, Tag)> {
        let string = |text: &str| Tag::String(text.into());
        let mut fields = Vec::new();
        if let Some(table) = &self.loot_table {
            fields.push((KEY_LOOT_TABLE, string(table)));
        }
        if let Some(config) = &self.config_override {
            fields.push((KEY_CONFIG_OVERRIDE, string(config)));
        }
        if let Some(display) = &self.attune_display {
            fields.push((KEY_ATTUNE_DISPLAY, string(display)));
        }
        if let Some(detected) = &self.detected {
            fields.push((KEY_DETECTED, string(&encode_detected(detected))));
        }
        fields
    }

    fn fields(&self) -> Vec<(&'static str, Tag)> {
        let mut fields = self.flower.fields();
        fields.extend(self.extras());
        fields
    }

    fn update_fields(&self) -> Vec<(&'static str, Tag)> {
        let mut fields = self.flower.update_fields();
        fields.extend(self.extras());
        fields
    }

    fn targets<'a>(&self, set: &'a ConfigSet) -> Vec<Target<'a>> {
        targets(
            set,
            self.detected.as_deref().unwrap_or(&[]),
            self.config_override.as_deref(),
            self.loot_table.as_deref(),
        )
    }

    /// The wand HUD's line: the lang key under `botaniamisc.loonium.` and its structure argument (`WandHud.renderHUD`).
    fn attunement(&self) -> (String, Option<String>) {
        if let Some(display) = &self.attune_display {
            return (display.clone(), None);
        }
        if self.loot_table.is_some() {
            return ("attuned".into(), None);
        }
        match self.detected.as_deref() {
            None | Some([]) => ("not_attuned".into(), None),
            Some([(id, _)]) => ("attuned_one".into(), Some(structure_key(id))),
            Some(_) => ("attuned_many".into(), None),
        }
    }
}

/// `structure.<ns>.<path>` with `/` as `.`, the lang key a structure's name has.
fn structure_key(id: &str) -> String {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    format!("structure.{namespace}.{}", path.replace('/', "."))
}

// ---- a spawned mob's `LooniumComponent` ----

/// `LooniumComponent`: the item the mob drops instead of its loot, whether that replaces it, and whether it despawns slowly.
#[derive(Clone, Debug, Default, PartialEq)]
struct LooniumMob {
    to_drop: Option<Compound>,
    override_drop: bool,
    slow_despawn: bool,
}

fn encode_mob(mob: &LooniumMob, _: &CodecContext) -> Result<Option<Compound>, AttachmentError> {
    let mut nbt = Compound::new();
    if mob.override_drop {
        if let Some(stack) = &mob.to_drop {
            nbt.insert(key(KEY_TO_DROP), Tag::Compound(stack.clone()));
        }
        nbt.insert(key(KEY_OVERRIDE_DROP), Tag::Byte(1));
    }
    if mob.slow_despawn {
        nbt.insert(key(KEY_SLOW_DESPAWN), Tag::Byte(1));
    }
    Ok(Some(nbt))
}

fn decode_mob(nbt: &Compound, _: &CodecContext) -> Result<LooniumMob, AttachmentError> {
    Ok(LooniumMob {
        to_drop: match nbt.get(&key(KEY_TO_DROP)) {
            Some(Tag::Compound(stack)) => Some(stack.clone()),
            _ => None,
        },
        override_drop: state::read_bool(nbt, KEY_OVERRIDE_DROP, false),
        slow_despawn: state::read_bool(nbt, KEY_SLOW_DESPAWN, false),
    })
}

fn component(host: &mut dyn Host, entity: u32) -> LooniumMob {
    COMPONENT
        .get()
        .and_then(|attachment| {
            attachment
                .get_existing(host, Holder::Entity(entity), |found| found.cloned())
                .ok()
                .flatten()
        })
        .unwrap_or_default()
}

/// `dropLooniumItems`: an overriding mob drops its one item and nothing else.
fn override_drops(
    mob: &LooniumMob,
    at: [f64; 3],
    stack: Option<ItemStack>,
) -> Option<Vec<ItemDrop>> {
    mob.override_drop.then(|| {
        stack
            .map(|stack| ItemDrop::new(stack, at, [0.0; 3], PICKUP_DELAY))
            .into_iter()
            .collect()
    })
}

/// What a slow-despawn mob's despawn check answers (`MobMixin.reduceDistToNearestPlayer`).
///
/// Vanilla discards a mob beyond [`HARD_DESPAWN`] outright; upstream pulls the distance in below it, so only the idle roll can remove the mob.
fn slow_despawn_verdict(
    nearest_squared: Option<f64>,
    no_action_time: i32,
    persistent: bool,
    roll: u32,
) -> Despawn {
    let Some(distance) = nearest_squared else {
        return Despawn::Default;
    };
    if distance <= HARD_DESPAWN * HARD_DESPAWN {
        return Despawn::Default;
    }
    if !persistent && no_action_time > IDLE_TICKS && roll.is_multiple_of(IDLE_ODDS) {
        Despawn::Allow
    } else {
        Despawn::Deny
    }
}

/// A repeatable pseudo-random number from an entity and the tick (the despawn hook must be a pure function of its inputs).
fn despawn_roll(entity: u32, time: i64) -> u32 {
    let mut x = u64::from(entity) ^ time.cast_unsigned().rotate_left(32);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ (x >> 31)) >> 32) as u32
}

/// The modifier id a config's modifier `name` gets.
fn modifier_id(name: &str) -> String {
    let slug: String = name
        .chars()
        .map(|c| {
            let c = c.to_ascii_lowercase();
            if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("botania:{slug}")
}

// ---- the world side ----

struct LevelStructures<'a> {
    host: &'a dyn Host,
    level: LevelRef,
    pos: [i32; 3],
}

impl Structures for LevelStructures<'_> {
    fn piece_at(&self, structure: &str) -> bool {
        self.level
            .structures_with_piece_at(self.host, self.pos, structure)
            .is_some_and(|found| !found.is_empty())
    }

    fn within(&self, structure: &str) -> bool {
        self.level
            .structures_at(self.host, self.pos, structure)
            .is_some_and(|found| !found.is_empty())
    }
}

struct LevelArena<'a> {
    host: &'a mut dyn ServerHost,
    level: LevelRef,
    origin: [i32; 3],
}

impl LevelArena<'_> {
    fn random<T>(&mut self, draw: impl FnOnce(&mut dyn mod_api::RandomSource) -> T) -> Option<T> {
        self.level.with_random(self.host, |random| draw(random))
    }

    /// `ItemStack.isEmpty` or on `#botania:loonium_blacklist` (`pickRandomLootItem`'s filter).
    fn usable(&self, stack: &ItemStack) -> bool {
        !BLACKLIST.get().is_some_and(|tag| {
            stack
                .item()
                .is_in_tag(self.host.tags(), tag.typed::<ItemKey>())
                == Some(true)
        })
    }

    /// One stack of `table` (the default table when `table` is not there), the way `pickRandomLootItem` picks it.
    fn pick(&mut self, table: &str) -> Option<ItemStack> {
        let origin = self.origin.map(f64::from);
        let rolled = match self
            .level
            .roll_loot(self.host, table, origin, None, None, 0.0)
        {
            Ok(Some(stacks)) => stacks,
            Ok(None) if table != DEFAULT_LOOT => self
                .level
                .roll_loot(self.host, DEFAULT_LOOT, origin, None, None, 0.0)
                .ok()
                .flatten()?,
            Ok(None) => return None,
            Err(why) => {
                eprintln!("[botania] loonium loot table {table}: {why:?}");
                return None;
            }
        };
        let mut usable: Vec<ItemStack> = rolled
            .into_iter()
            .filter(|stack| self.usable(stack))
            .collect();
        if usable.is_empty() {
            return None;
        }
        let pick =
            self.random(|random| random.next_int_bound(i32::try_from(usable.len()).unwrap_or(1)))?;
        Some(usable.swap_remove(usize::try_from(pick).ok()?))
    }

    fn is_tool(&self, stack: &ItemStack) -> bool {
        TOOLS.get().is_some_and(|tags| {
            tags.iter().any(|tag| {
                stack
                    .item()
                    .is_in_tag(self.host.tags(), tag.typed::<ItemKey>())
                    == Some(true)
            })
        })
    }

    fn is_offhand(&self, stack: &ItemStack) -> bool {
        OFFHAND.get().is_some_and(|tag| {
            stack
                .item()
                .is_in_tag(self.host.tags(), tag.typed::<ItemKey>())
                == Some(true)
        })
    }

    /// `LivingEntity.getEquipmentSlotForItem`: the `equippable` component's slot, else the main hand.
    fn natural_slot(&self, stack: &ItemStack) -> EquipmentSlot {
        match ItemResource::of(stack)
            .equippable_slot(&*self.host)
            .as_deref()
        {
            Some("head") => EquipmentSlot::Head,
            Some("chest") => EquipmentSlot::Chest,
            Some("legs") => EquipmentSlot::Legs,
            Some("feet") => EquipmentSlot::Feet,
            Some("body") => EquipmentSlot::Body,
            Some("offhand") => EquipmentSlot::OffHand,
            _ => EquipmentSlot::MainHand,
        }
    }

    /// `lambda$spawnMob$1` over the mob's `equipmentTable` roll.
    fn equip(&mut self, mob: EntityRef, table: &str) {
        let origin = self.host_position(mob);
        let rolled = match self
            .level
            .roll_loot(self.host, table, origin, None, Some(mob), 0.0)
        {
            Ok(Some(stacks)) => stacks,
            Ok(None) => {
                eprintln!("[botania] loonium equipment table {table} does not exist");
                return;
            }
            Err(why) => {
                eprintln!("[botania] loonium equipment table {table}: {why:?}");
                return;
            }
        };
        let mut taken = HashSet::new();
        for mut stack in rolled {
            let natural = if self.is_offhand(&stack) {
                EquipmentSlot::OffHand
            } else {
                self.natural_slot(&stack)
            };
            let Some(slot) = pick_slot(&taken, natural, self.is_tool(&stack)) else {
                continue;
            };
            taken.insert(slot as usize);
            if is_armor(slot) && stack.set_count(1).is_err() {
                continue;
            }
            let _ = LivingRef::new(mob).set_equipment(self.host, slot, Some(stack));
        }
    }

    fn host_position(&self, entity: EntityRef) -> [f64; 3] {
        entity
            .position(&*self.host)
            .unwrap_or(self.origin.map(f64::from))
    }

    /// `applyAttributesAndEffects`.
    fn buff(&mut self, mob: EntityRef, spec: &MobSpec, config: &Config) {
        let living = LivingRef::new(mob);
        for modifier in spec.attributes(config) {
            let Ok(id) = Identifier::parse(&modifier_id(&modifier.name)) else {
                continue;
            };
            let applied = living.add_attribute_modifier(
                self.host,
                &modifier.attribute,
                AttributeModifier::new(id, modifier.amount, modifier.operation),
                ModifierLifetime::Permanent,
            );
            if applied
                && modifier.attribute == "minecraft:max_health"
                && let Some(max) = living.max_health(&*self.host)
            {
                let _ = living.set_health(self.host, max);
            }
        }
        for effect in spec.effects(config) {
            if let Some(effect_key) = self.host.effect_key(&effect.effect) {
                let instance = ActiveEffect::new(
                    effect_key,
                    effect.duration,
                    effect.amplifier,
                    false,
                    true,
                    true,
                );
                living.add_effect(self.host, &instance);
            }
        }
    }

    /// Marks `mob` as a Loonium mob holding `loot` (`LooniumComponent.set*`).
    fn mark(&mut self, mob: EntityRef, loot: Option<&ItemStack>) {
        let Some(attachment) = COMPONENT.get() else {
            return;
        };
        let to_drop = loot.and_then(|stack| stack.to_nbt(&*self.host));
        let data = LooniumMob {
            to_drop,
            override_drop: true,
            slow_despawn: true,
        };
        let _ = attachment.set(self.host, Holder::Entity(mob.id().get()), data);
        mob.add_tag(self.host, TAG_SLOW_DESPAWN);
        mob.add_tag(self.host, TAG_DROP);
    }

    /// `PatrollingMonster`: a raider that spawned as the banner-carrying leader is made an ordinary one.
    fn drop_patrol_leader(&mut self, mob: EntityRef) {
        let leader = mob
            .nbt(self.host)
            .is_some_and(|nbt| state::read_bool(&nbt, "PatrolLeader", false));
        if leader {
            let mut data = Compound::new();
            data.insert(key("PatrolLeader"), Tag::Byte(0));
            let _ = mob.merge_nbt(self.host, data);
            let _ = LivingRef::new(mob).set_equipment(self.host, EquipmentSlot::Head, None);
        }
    }

    /// Every rider of `mob`, and theirs in turn.
    fn passengers(&self, mob: EntityRef) -> Vec<EntityRef> {
        let mut found = Vec::new();
        let mut pending = vec![mob];
        while let Some(entity) = pending.pop() {
            let mut direct = Vec::new();
            let _ = entity.visit_passengers(&*self.host, &mut |passenger| {
                direct.push(passenger);
                ControlFlow::Continue(())
            });
            for passenger in direct {
                if !found.contains(&passenger) && passenger != mob {
                    found.push(passenger);
                    pending.push(passenger);
                }
            }
        }
        found
    }

    fn join_team(&mut self, mob: EntityRef) {
        let team = match self.host.team(TEAM) {
            Some(team) => team,
            None => match self.host.add_team(TEAM) {
                Ok(team) => team,
                Err(why) => {
                    eprintln!("[botania] loonium team: {why:?}");
                    return;
                }
            },
        };
        let _ = team.join(self.host, ScoreHolder::Entity(mob));
    }
}

impl Arena for LevelArena<'_> {
    type Loot = ItemStack;

    fn roll(&mut self, bound: i32) -> i32 {
        self.random(|random| random.next_int_bound(bound))
            .unwrap_or(0)
    }

    fn roll_double(&mut self) -> f64 {
        self.random(|random| random.next_double()).unwrap_or(0.5)
    }

    fn roll_float(&mut self) -> f32 {
        self.random(|random| random.next_float()).unwrap_or(0.0)
    }

    fn nearby(&mut self, kinds: &HashSet<&str>) -> usize {
        let [x, y, z] = self.origin.map(f64::from);
        let min = [x - CHECK_RANGE, y - CHECK_RANGE, z - CHECK_RANGE];
        let max = [
            x + 1.0 + CHECK_RANGE,
            y + 1.0 + CHECK_RANGE,
            z + 1.0 + CHECK_RANGE,
        ];
        let mut entities = Vec::new();
        let _ = self
            .level
            .visit_entities_in(&*self.host, min, max, &mut |entity| {
                entities.push(entity);
                ControlFlow::Continue(())
            });
        entities
            .into_iter()
            .filter(|entity| self.host.mob(*entity).is_some())
            .filter(|entity| {
                shared::entity_id(&*self.host, *entity)
                    .is_some_and(|id| kinds.contains(id.as_str()))
            })
            .count()
    }

    fn loot(&mut self, table: &str) -> Option<ItemStack> {
        self.pick(table)
    }

    /// `ServerLevel.noCollision(EntityType.getAABB(x, y, z))`.
    fn has_room(&mut self, kind: &str, at: [f64; 3]) -> bool {
        let Some(size) = self.host.entity_type_dimensions(kind) else {
            return false;
        };
        let half = f64::from(size.width) / 2.0;
        let height = f64::from(size.height);
        let aabb = [
            at[0] - half,
            at[1],
            at[2] - half,
            at[0] + half,
            at[1] + height,
            at[2] + half,
        ];
        self.level.has_collisions(&*self.host, aabb) == Some(false)
    }

    fn ceiling(&mut self) -> f64 {
        self.level
            .height(&*self.host)
            .map_or(f64::MIN, |(min, height)| f64::from(min) + f64::from(height))
    }

    fn spawn(&mut self, plan: &Plan<'_>, loot: ItemStack) -> bool {
        let Some(mob) =
            self.level
                .spawn_mob(self.host, &plan.mob.kind, plan.at, SpawnReason::Spawner)
        else {
            return false;
        };
        if let Some(nbt) = &plan.mob.nbt {
            let _ = mob.merge_nbt(self.host, nbt.clone());
        }
        if let (Some(baby), Some(handle)) = (plan.mob.baby, self.host.mob(mob)) {
            let _ = handle.set_baby(self.host, baby);
        }
        let _ = mob.set_rotation(self.host, plan.yaw, 0.0);
        self.buff(mob, plan.mob, plan.config);
        self.mark(mob, Some(&loot));
        if let Some(table) = &plan.mob.equipment_table {
            self.equip(mob, table);
        }
        let family = std::iter::once(mob)
            .chain(self.passengers(mob))
            .collect::<Vec<_>>();
        for member in family {
            self.drop_patrol_leader(member);
            if member == mob {
                continue;
            }
            let Some(kind) = shared::entity_id(&*self.host, member) else {
                continue;
            };
            let Some(spec) = plan.config.mobs.iter().find(|spec| spec.kind == kind) else {
                self.mark(member, None);
                continue;
            };
            self.buff(member, spec, plan.config);
            let extra = self.pick(plan.table);
            self.mark(member, extra.as_ref());
        }
        self.join_team(mob);
        let _ = self.level.level_event(self.host, 2004, self.origin, 0);
        let at = self.host_position(mob);
        let _ = self.level.game_event(
            self.host,
            "minecraft:entity_place",
            at,
            GameEventContext::default(),
        );
        true
    }
}

// ---- the block entity ----

/// `tickFlower` after the base: detect once, then try a spawn every [`PERIOD`] ticks.
fn tick_flower(
    saved: &mut Saved,
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> bool {
    let set = configs();
    let mut sync = false;
    if saved.detected.is_none() {
        let detected = detect(
            set.structure_ids(),
            &LevelStructures {
                host: &*host,
                level,
                pos,
            },
        );
        saved.detected = Some(detected);
        sync = true;
    }
    let effective = pos;
    if saved.flower.redstone_signal > 0
        || !saved.flower.ticks_existed.is_multiple_of(PERIOD)
        || level
            .difficulty(&*host)
            .is_none_or(|name| name == "peaceful")
        || level.entity_ticking(&*host, effective) != Some(true)
    {
        return sync;
    }
    let candidates = saved.targets(&set);
    if candidates.is_empty() {
        return sync;
    }
    let mut arena = LevelArena {
        host,
        level,
        origin: effective,
    };
    let pick =
        usize::try_from(arena.roll(i32::try_from(candidates.len()).unwrap_or(1))).unwrap_or(0);
    let Some(target) = candidates.get(pick) else {
        return sync;
    };
    if spawn_one(&mut arena, effective, target, saved.flower.mana) {
        saved.flower.add_mana(-target.config.mana_cost);
        sync = true;
    }
    sync
}

struct LooniumPart;

#[mod_api::sunrise_part]
impl BlockPart for LooniumPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for LooniumPart {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some((level, pos, mut saved)) = event
            .subject
            .with_view(|view| (view.level(), view.position(), Saved::read(view.nbt())))
        else {
            return;
        };
        let host = event.subject.host();
        let mut sync = saved.flower.tick_base(host, level, pos, true);
        sync |= tick_flower(&mut saved, host, level, pos);
        state::write_back(event, saved.fields());
        if sync && let Some(handle) = event.subject.with_view(|view| view.handle()) {
            let _ = handle.sync(event.subject.host());
        }
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Some(compound(Saved::read(event.entity.nbt()).update_fields()))
    }
}

struct LooniumWand;

impl BindableBlock for LooniumWand {
    fn is_at(&self, host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
        holds(host, level, pos)
    }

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

impl WandHudBlock for LooniumWand {
    fn is_at(&self, host: &dyn ClientHost, level: LevelRef, pos: [i32; 3]) -> bool {
        holds(host, level, pos)
    }

    /// `WandHud.renderHUD`: the standard bar in a 40 pixel box, then the attunement in the flower's colour.
    fn draw(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        level: LevelRef,
        pos: [i32; 3],
        data: &Compound,
    ) {
        if data.get(&key(KEY_MANA)).is_none() {
            return;
        }
        let saved = Saved::read(data);
        let (kind, structure) = saved.attunement();
        let arguments = structure
            .map(|name| vec![Text::translate(name, Vec::new())])
            .unwrap_or_default();
        let line = Text::translate(format!("botaniamisc.loonium.{kind}"), arguments);
        let width = hud::width(draw, &line);
        let half = (width + 4) / 2;
        shared::draw_hud(
            host,
            draw,
            level,
            pos,
            ID,
            COLOUR,
            &saved.flower,
            BoxExtra {
                left: half,
                right: half,
                height: 40,
            },
        );
        let [cx, cy] = hud::centre(draw);
        hud::text(draw, &line, [cx - width / 2, cy + 30], COLOUR);
    }
}

fn readout(saved: &Saved, set: &ConfigSet, pos: [i32; 3], time: i64) -> String {
    let detected = saved.detected.as_ref().map_or_else(
        || "unknown".to_owned(),
        |found| {
            if found.is_empty() {
                "none".to_owned()
            } else {
                encode_detected(found)
            }
        },
    );
    let tables = saved
        .targets(set)
        .into_iter()
        .map(|target| target.table)
        .collect::<Vec<_>>()
        .join(",");
    flower_readout(
        NAME,
        pos,
        saved.flower.mana,
        MAX_MANA,
        saved.flower.binding,
        &format!(
            "redstone {}, detectedStructure {detected}, lootTable {}",
            saved.flower.redstone_signal,
            if tables.is_empty() { "none" } else { &tables },
        ),
        time,
    )
}

pub struct LooniumModule;

impl BotaniaModule for LooniumModule {
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        Some(&LooniumWand)
    }

    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        Some(&LooniumWand)
    }

    fn readout(
        &self,
        host: &dyn mod_api::ServerHost,
        level: LevelRef,
        pos: [i32; 3],
    ) -> Option<String> {
        if !holds(host, level, pos) {
            return None;
        }
        let nbt = host.block_entity(level, pos)?.data(host)?;
        let mut saved = Saved::read(&nbt);
        saved.flower.redstone_signal = level.best_neighbor_signal(host, pos).unwrap_or(0);
        Some(readout(
            &saved,
            &configs(),
            pos,
            level.game_time(host).unwrap_or(0),
        ))
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for block in &BLOCKS {
            block.register(r);
        }
        shared::register_shared(r);
        let ty = r
            .block_entity_type(TYPE)
            .blocks(variant::ids("loonium", false))
            .build();
        let _ = r.block_entity_part(&ty, LooniumPart);
        let _ = BLACKLIST.set(r.tag_key("botania:loonium_blacklist"));
        let _ = OFFHAND.set(r.tag_key("botania:loonium_offhand_equipment"));
        let _ = TOOLS.set(
            ["swords", "axes", "pickaxes", "shovels", "hoes"]
                .map(|tool| r.tag_key(&format!("minecraft:{tool}")))
                .into(),
        );
        let descriptor = AttachmentDescriptor::new(ID, LooniumMob::default)
            .serialize(AttachmentCodec::new(encode_mob, decode_mob));
        if let Ok(attachment) = r.register_attachment_type(descriptor) {
            let _ = COMPONENT.set(attachment);
        }
    }

    fn tags_updated(&self, cx: &dyn ReloadContext, event: &mut TagsUpdatedEvent) {
        if !matches!(event.cause, TagsUpdateCause::ServerDataLoad { .. }) {
            return;
        }
        let set = ConfigSet::build(&load_files(cx));
        for why in &set.errors {
            eprintln!("[botania] loonium config skipped: {why}");
        }
        if set.get(DEFAULT_CONFIG).is_none() {
            eprintln!("[botania] loonium: {DEFAULT_CONFIG} did not load, so no Loonium spawns");
        }
        *CONFIGS.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(set));
    }

    fn living_drops(&self, host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) -> Flow {
        let mob = component(host, event.entity);
        if !mob.override_drop {
            return Flow::Continue;
        }
        let at = host
            .entity(event.entity)
            .and_then(|entity| entity.position(&*host))
            .unwrap_or_default();
        let stack = mob
            .to_drop
            .as_ref()
            .and_then(|nbt| ItemStack::from_nbt(&*host, nbt));
        if let Some(drops) = override_drops(&mob, at, stack) {
            *event.drops = drops;
        }
        Flow::Continue
    }

    fn mob_despawn(&self, host: &dyn Host, event: &mut MobDespawnEvent<'_>) {
        let slow = event
            .mob
            .entity()
            .tags(host)
            .is_some_and(|tags| tags.contains(TAG_SLOW_DESPAWN));
        if !slow {
            return;
        }
        let Some(level) = event.mob.entity().level(host) else {
            return;
        };
        let mut nearest: Option<f64> = None;
        let _ = level.visit_online_players(host, &mut |player| {
            if let Some(at) = player.body(host).and_then(|b| b.entity().position(host)) {
                let squared: f64 = (0..3)
                    .map(|axis| (at[axis] - event.pos[axis]).powi(2))
                    .sum();
                nearest = Some(nearest.map_or(squared, |best| best.min(squared)));
            }
            ControlFlow::Continue(())
        });
        let time = level.game_time(host).unwrap_or(0);
        *event.result = slow_despawn_verdict(
            nearest,
            event.mob.no_action_time(host).unwrap_or(0),
            event.mob.persistence_required(host).unwrap_or(false),
            despawn_roll(event.mob.entity().id().get(), time),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipes::core::tests::{jar_file, jar_json};
    use mod_api::serde_json::json;

    fn parse(json: &Value) -> Result<RawConfig, String> {
        parse_config(json)
    }

    fn base() -> Value {
        json!({
            "manaCost": 1000,
            "maxNearbyMobs": 4,
            "boundingBoxType": "piece",
            "spawnedMobs": [{"type": "minecraft:zombie", "weight": 10}]
        })
    }

    fn with(mut value: Value, field: &str, to: Value) -> Value {
        value[field] = to;
        value
    }

    fn without(mut value: Value, field: &str) -> Value {
        value.as_object_mut().unwrap().remove(field);
        value
    }

    fn files(entries: &[(&str, Value)]) -> Vec<(String, Result<Value, String>)> {
        entries
            .iter()
            .map(|(id, value)| ((*id).to_owned(), Ok(value.clone())))
            .collect()
    }

    fn set(entries: &[(&str, Value)]) -> ConfigSet {
        ConfigSet::build(&files(entries))
    }

    fn mob(kind: &str, weight: i32) -> MobSpec {
        MobSpec {
            kind: kind.into(),
            weight,
            nbt: None,
            baby: None,
            equipment_table: None,
            effects: None,
            attributes: None,
        }
    }

    fn config(mobs: Vec<MobSpec>) -> Config {
        Config {
            mana_cost: 100,
            max_nearby_mobs: 3,
            bounds: Bounds::Piece,
            mobs,
            attributes: Vec::new(),
            effects: Vec::new(),
        }
    }

    fn default_set() -> ConfigSet {
        set(&[
            ("botania:default", base()),
            (
                "minecraft:desert_pyramid",
                json!({"parent": "botania:default"}),
            ),
            (
                "minecraft:village",
                json!({"parent": "botania:default", "boundingBoxType": "full"}),
            ),
        ])
    }

    // ---- constants and small helpers ----

    #[test]
    fn ids_match_upstream() {
        assert_eq!(ID, "botania:loonium");
        assert_eq!(FLOATING_ID, "botania:floating_loonium");
    }

    #[test]
    fn colour_is_upstreams() {
        assert_eq!(COLOUR, 12_754_274);
    }

    #[test]
    fn max_mana_is_the_largest_cost() {
        assert_eq!(MAX_MANA, 35_000);
    }

    #[test]
    fn period_is_one_hundred_ticks() {
        assert_eq!(PERIOD, 100);
    }

    #[test]
    fn spawn_ranges_are_upstreams() {
        assert!((RANGE - 5.0).abs() < f64::EPSILON);
        assert!((CHECK_RANGE - 9.0).abs() < f64::EPSILON);
    }

    #[test]
    fn team_name_is_upstreams() {
        assert_eq!(TEAM, "Loonium Monsters");
    }

    #[test]
    fn tags_are_namespaced() {
        assert!(TAG_SLOW_DESPAWN.starts_with("botania:"));
        assert!(TAG_DROP.starts_with("botania:"));
        assert_ne!(TAG_SLOW_DESPAWN, TAG_DROP);
    }

    // ---- structure ids and tables ----

    #[test]
    fn structure_table_of_a_vanilla_structure() {
        assert_eq!(
            structure_table("minecraft:desert_pyramid"),
            "botania:loonium/minecraft/desert_pyramid"
        );
    }

    #[test]
    fn structure_table_of_a_modded_structure() {
        assert_eq!(
            structure_table("botania:village"),
            "botania:loonium/botania/village"
        );
    }

    #[test]
    fn structure_table_keeps_a_nested_path() {
        assert_eq!(
            structure_table("minecraft:a/b"),
            "botania:loonium/minecraft/a/b"
        );
    }

    #[test]
    fn structure_table_without_a_namespace_is_minecraft() {
        assert_eq!(
            structure_table("fortress"),
            "botania:loonium/minecraft/fortress"
        );
    }

    #[test]
    fn structure_key_of_a_vanilla_structure() {
        assert_eq!(
            structure_key("minecraft:desert_pyramid"),
            "structure.minecraft.desert_pyramid"
        );
    }

    #[test]
    fn structure_key_dots_a_nested_path() {
        assert_eq!(structure_key("minecraft:a/b"), "structure.minecraft.a.b");
    }

    #[test]
    fn structure_key_without_a_namespace_is_minecraft() {
        assert_eq!(structure_key("fortress"), "structure.minecraft.fortress");
    }

    #[test]
    fn config_id_of_a_vanilla_file() {
        let resource = Identifier::parse("minecraft:loonium_config/fortress.json").unwrap();
        assert_eq!(config_id(&resource).as_deref(), Some("minecraft:fortress"));
    }

    #[test]
    fn config_id_keeps_a_nested_path() {
        let resource = Identifier::parse("botania:loonium_config/a/b.json").unwrap();
        assert_eq!(config_id(&resource).as_deref(), Some("botania:a/b"));
    }

    #[test]
    fn config_id_rejects_other_folders() {
        let resource = Identifier::parse("botania:other/b.json").unwrap();
        assert_eq!(config_id(&resource), None);
    }

    #[test]
    fn config_id_rejects_other_extensions() {
        let resource = Identifier::parse("botania:loonium_config/b.txt").unwrap();
        assert_eq!(config_id(&resource), None);
    }

    #[test]
    fn config_id_rejects_a_nameless_file() {
        let resource = Identifier::parse("botania:loonium_config/.json").unwrap();
        assert_eq!(config_id(&resource), None);
    }

    #[test]
    fn config_id_rejects_a_folder_prefix_match() {
        let resource = Identifier::parse("botania:loonium_configs/b.json").unwrap();
        assert_eq!(config_id(&resource), None);
    }

    #[test]
    fn location_order_is_by_path_then_namespace() {
        use std::cmp::Ordering::{Greater, Less};
        assert_eq!(by_location("minecraft:a", "minecraft:b"), Less);
        assert_eq!(by_location("zz:a", "aa:b"), Less);
        assert_eq!(by_location("minecraft:b", "aa:a"), Greater);
        assert_eq!(by_location("aa:a", "zz:a"), Less);
    }

    #[test]
    fn location_order_reads_a_bare_name_as_minecraft() {
        assert_eq!(
            by_location("fortress", "minecraft:fortress"),
            std::cmp::Ordering::Equal
        );
    }

    #[test]
    fn modifier_ids_are_slugged() {
        assert_eq!(
            modifier_id("Loonium Modifier Health"),
            "botania:loonium_modifier_health"
        );
    }

    #[test]
    fn modifier_ids_keep_path_characters() {
        assert_eq!(modifier_id("a-b_c.d"), "botania:a-b_c.d");
    }

    #[test]
    fn modifier_ids_replace_other_characters() {
        assert_eq!(modifier_id("A/B:C!"), "botania:a_b_c_");
    }

    #[test]
    fn modifier_ids_parse_as_identifiers() {
        for name in ["Loonium Modifier Damage", "X", "a b c", "ÅÄÖ", ""] {
            assert!(Identifier::parse(&modifier_id(name)).is_ok(), "{name}");
        }
    }

    // ---- detected structure encoding ----

    #[test]
    fn detected_round_trips() {
        let detected = vec![
            ("minecraft:fortress".to_owned(), true),
            ("minecraft:village".to_owned(), false),
        ];
        assert_eq!(decode_detected(&encode_detected(&detected)), detected);
    }

    #[test]
    fn detected_empty_round_trips() {
        assert_eq!(encode_detected(&Vec::new()), "");
        assert_eq!(decode_detected(""), Vec::new());
    }

    #[test]
    fn detected_decodes_a_bare_id_as_a_box_hit() {
        assert_eq!(
            decode_detected("minecraft:fortress"),
            vec![("minecraft:fortress".to_owned(), false)]
        );
    }

    #[test]
    fn detected_encodes_in_order() {
        let detected = vec![("a:a".to_owned(), true), ("b:b".to_owned(), false)];
        assert_eq!(encode_detected(&detected), "a:a|true,b:b|false");
    }

    // ---- config parsing ----

    #[test]
    fn a_complete_config_parses() {
        let raw = parse(&base()).unwrap();
        assert_eq!(raw.mana_cost, Some(1000));
        assert_eq!(raw.max_nearby_mobs, Some(4));
        assert_eq!(raw.bounds, Some(Bounds::Piece));
        assert_eq!(raw.mobs.as_ref().map(Vec::len), Some(1));
        assert_eq!(raw.parent, None);
    }

    #[test]
    fn a_full_bounding_box_parses() {
        let raw = parse(&with(base(), "boundingBoxType", json!("full"))).unwrap();
        assert_eq!(raw.bounds, Some(Bounds::Full));
    }

    #[test]
    fn an_unknown_bounding_box_is_refused() {
        let err = parse(&with(base(), "boundingBoxType", json!("round"))).unwrap_err();
        assert!(err.contains("round"), "{err}");
    }

    #[test]
    fn a_config_that_is_not_an_object_is_refused() {
        assert!(parse(&json!([])).is_err());
        assert!(parse(&json!("x")).is_err());
        assert!(parse(&json!(3)).is_err());
    }

    #[test]
    fn an_unknown_config_field_is_refused() {
        let err = parse(&with(base(), "mana_cost", json!(3))).unwrap_err();
        assert!(err.contains("mana_cost"), "{err}");
    }

    #[test]
    fn a_parentless_config_needs_each_required_field() {
        for field in [
            "manaCost",
            "maxNearbyMobs",
            "boundingBoxType",
            "spawnedMobs",
        ] {
            let err = parse(&without(base(), field)).unwrap_err();
            assert!(err.contains("must be specified"), "{field}: {err}");
        }
    }

    #[test]
    fn a_child_config_needs_nothing() {
        let raw = parse(&json!({"parent": "botania:default"})).unwrap();
        assert_eq!(raw.parent.as_deref(), Some("botania:default"));
        assert_eq!(raw.mana_cost, None);
    }

    #[test]
    fn mana_cost_is_bounded_by_the_flowers_capacity() {
        assert!(parse(&with(base(), "manaCost", json!(35_000))).is_ok());
        assert!(parse(&with(base(), "manaCost", json!(35_001))).is_err());
        assert!(parse(&with(base(), "manaCost", json!(-1))).is_err());
        assert!(parse(&with(base(), "manaCost", json!(0))).is_ok());
    }

    #[test]
    fn max_nearby_mobs_is_at_least_one() {
        assert!(parse(&with(base(), "maxNearbyMobs", json!(1))).is_ok());
        assert!(parse(&with(base(), "maxNearbyMobs", json!(0))).is_err());
    }

    #[test]
    fn numbers_must_be_whole() {
        assert!(parse(&with(base(), "manaCost", json!(1.5))).is_err());
        assert!(parse(&with(base(), "manaCost", json!("1"))).is_err());
    }

    #[test]
    fn empty_spawned_mobs_are_refused() {
        let err = parse(&with(base(), "spawnedMobs", json!([]))).unwrap_err();
        assert!(err.contains("empty"), "{err}");
    }

    #[test]
    fn spawned_mobs_must_be_a_list() {
        assert!(parse(&with(base(), "spawnedMobs", json!({}))).is_err());
    }

    #[test]
    fn a_mob_needs_a_type_and_a_weight() {
        for bad in [
            json!({"weight": 1}),
            json!({"type": "minecraft:zombie"}),
            json!({"type": 3, "weight": 1}),
        ] {
            assert!(parse(&with(base(), "spawnedMobs", json!([bad]))).is_err());
        }
    }

    #[test]
    fn a_mob_weight_may_be_zero_but_not_negative() {
        let ok = json!([{"type": "minecraft:zombie", "weight": 0}]);
        let bad = json!([{"type": "minecraft:zombie", "weight": -1}]);
        assert!(parse(&with(base(), "spawnedMobs", ok)).is_ok());
        assert!(parse(&with(base(), "spawnedMobs", bad)).is_err());
    }

    #[test]
    fn a_mob_type_must_be_an_identifier() {
        let bad = json!([{"type": "Not An Id", "weight": 1}]);
        assert!(parse(&with(base(), "spawnedMobs", bad)).is_err());
    }

    #[test]
    fn a_mob_with_an_unknown_field_is_refused() {
        let bad = json!([{"type": "minecraft:zombie", "weight": 1, "baby": true}]);
        let err = parse(&with(base(), "spawnedMobs", bad)).unwrap_err();
        assert!(err.contains("baby"), "{err}");
    }

    #[test]
    fn a_mobs_optional_fields_parse() {
        let full = json!([{
            "type": "minecraft:piglin",
            "weight": 5,
            "spawnAsBaby": true,
            "equipmentTable": "botania:equipment/loonium/x",
            "nbt": {"IsBaby": true, "Count": 3, "Name": "x", "Pos": [1, 2.5], "Brain": {"a": {"value": 1}}},
            "effectsToApply": [{"effect": "minecraft:regeneration", "duration": 100, "amplifier": 2}],
            "attributeModifiers": [{"name": "n", "attribute": "minecraft:max_health", "amount": 1.0, "operation": "add_value"}]
        }]);
        let raw = parse(&with(base(), "spawnedMobs", full)).unwrap();
        let spec = &raw.mobs.unwrap()[0];
        assert_eq!(spec.baby, Some(true));
        assert_eq!(
            spec.equipment_table.as_deref(),
            Some("botania:equipment/loonium/x")
        );
        assert_eq!(spec.effects.as_ref().map(Vec::len), Some(1));
        assert_eq!(spec.attributes.as_ref().map(Vec::len), Some(1));
        assert!(spec.nbt.is_some());
    }

    #[test]
    fn spawn_as_baby_must_be_a_boolean() {
        let bad = json!([{"type": "minecraft:zombie", "weight": 1, "spawnAsBaby": 1}]);
        assert!(parse(&with(base(), "spawnedMobs", bad)).is_err());
    }

    #[test]
    fn nbt_must_be_an_object() {
        let bad = json!([{"type": "minecraft:zombie", "weight": 1, "nbt": 3}]);
        assert!(parse(&with(base(), "spawnedMobs", bad)).is_err());
    }

    #[test]
    fn nbt_with_null_is_refused() {
        let bad = json!([{"type": "minecraft:zombie", "weight": 1, "nbt": {"a": null}}]);
        assert!(parse(&with(base(), "spawnedMobs", bad)).is_err());
    }

    #[test]
    fn equipment_table_must_be_an_identifier() {
        let bad = json!([{"type": "minecraft:zombie", "weight": 1, "equipmentTable": "No Way"}]);
        assert!(parse(&with(base(), "spawnedMobs", bad)).is_err());
    }

    #[test]
    fn nbt_booleans_become_bytes() {
        assert_eq!(json_tag(&json!(true)).unwrap(), Tag::Byte(1));
        assert_eq!(json_tag(&json!(false)).unwrap(), Tag::Byte(0));
    }

    #[test]
    fn nbt_whole_numbers_become_ints_or_longs() {
        assert_eq!(json_tag(&json!(7)).unwrap(), Tag::Int(7));
        assert_eq!(
            json_tag(&json!(5_000_000_000_i64)).unwrap(),
            Tag::Long(5_000_000_000)
        );
    }

    #[test]
    fn nbt_fractions_become_doubles() {
        assert_eq!(
            json_tag(&json!(2.5)).unwrap(),
            Tag::Double(2.5_f64.to_bits())
        );
    }

    #[test]
    fn nbt_strings_and_lists_and_compounds_convert() {
        assert_eq!(json_tag(&json!("x")).unwrap(), Tag::String("x".into()));
        assert_eq!(
            json_tag(&json!([1, 2])).unwrap(),
            Tag::List(vec![Tag::Int(1), Tag::Int(2)])
        );
        let Tag::Compound(inner) = json_tag(&json!({"a": 1})).unwrap() else {
            panic!("not a compound");
        };
        assert_eq!(inner.get(&key("a")), Some(&Tag::Int(1)));
    }

    #[test]
    fn nbt_null_is_refused() {
        assert!(json_tag(&Value::Null).is_err());
    }

    // ---- effects and attribute modifiers ----

    #[test]
    fn effect_defaults_to_infinite_and_amplifier_zero() {
        let effect = parse_effect(&json!({"effect": "minecraft:regeneration"})).unwrap();
        assert_eq!(effect.duration, -1);
        assert_eq!(effect.amplifier, 0);
    }

    #[test]
    fn effect_takes_a_duration_and_amplifier() {
        let effect =
            parse_effect(&json!({"effect": "minecraft:speed", "duration": 100, "amplifier": 3}))
                .unwrap();
        assert_eq!(effect.duration, 100);
        assert_eq!(effect.amplifier, 3);
    }

    #[test]
    fn effect_duration_must_be_positive() {
        assert!(parse_effect(&json!({"effect": "minecraft:speed", "duration": 0})).is_err());
        assert!(parse_effect(&json!({"effect": "minecraft:speed", "duration": -1})).is_err());
    }

    #[test]
    fn effect_amplifier_is_a_byte() {
        assert!(parse_effect(&json!({"effect": "minecraft:speed", "amplifier": 255})).is_ok());
        assert!(parse_effect(&json!({"effect": "minecraft:speed", "amplifier": 256})).is_err());
        assert!(parse_effect(&json!({"effect": "minecraft:speed", "amplifier": -1})).is_err());
    }

    #[test]
    fn effect_needs_an_effect() {
        assert!(parse_effect(&json!({"duration": 3})).is_err());
        assert!(parse_effect(&json!([])).is_err());
    }

    #[test]
    fn effect_refuses_unknown_fields() {
        assert!(parse_effect(&json!({"effect": "minecraft:speed", "ambient": true})).is_err());
    }

    #[test]
    fn attribute_modifier_parses() {
        let a = parse_attribute(&json!({
            "name": "Loonium Modifier Health",
            "attribute": "minecraft:max_health",
            "amount": 2.0,
            "operation": "add_multiplied_base"
        }))
        .unwrap();
        assert_eq!(a.attribute, "minecraft:max_health");
        assert_eq!(a.operation, AttributeOperation::AddMultipliedBase);
        assert!((a.amount - 2.0).abs() < f64::EPSILON);
    }

    #[test]
    fn attribute_modifier_accepts_the_1_20_spellings() {
        let a = parse_attribute(&json!({
            "name": "n",
            "attribute": "minecraft:generic.attack_damage",
            "amount": 1.5,
            "operation": "multiply_base"
        }))
        .unwrap();
        assert_eq!(a.attribute, "minecraft:attack_damage");
        assert_eq!(a.operation, AttributeOperation::AddMultipliedBase);
    }

    #[test]
    fn every_operation_spelling_maps() {
        for (name, operation) in [
            ("add_value", AttributeOperation::AddValue),
            ("addition", AttributeOperation::AddValue),
            ("add_multiplied_base", AttributeOperation::AddMultipliedBase),
            ("multiply_base", AttributeOperation::AddMultipliedBase),
            (
                "add_multiplied_total",
                AttributeOperation::AddMultipliedTotal,
            ),
            ("multiply_total", AttributeOperation::AddMultipliedTotal),
        ] {
            assert_eq!(operation_of(name), Some(operation), "{name}");
        }
    }

    #[test]
    fn an_unknown_operation_is_refused() {
        assert_eq!(operation_of("multiply"), None);
        let err = parse_attribute(&json!({
            "name": "n", "attribute": "minecraft:max_health", "amount": 1.0, "operation": "multiply"
        }))
        .unwrap_err();
        assert!(err.contains("multiply"), "{err}");
    }

    #[test]
    fn attribute_ids_drop_the_1_20_prefixes() {
        for (from, to) in [
            ("minecraft:generic.max_health", "minecraft:max_health"),
            (
                "minecraft:generic.movement_speed",
                "minecraft:movement_speed",
            ),
            ("minecraft:horse.jump_strength", "minecraft:jump_strength"),
            (
                "minecraft:zombie.spawn_reinforcements",
                "minecraft:spawn_reinforcements",
            ),
            ("minecraft:max_health", "minecraft:max_health"),
            ("generic.armor", "minecraft:armor"),
            ("mod:generic.thing", "mod:thing"),
        ] {
            assert_eq!(attribute_id(from).unwrap(), to, "{from}");
        }
    }

    #[test]
    fn attribute_modifier_needs_every_field() {
        let full = json!({"name": "n", "attribute": "minecraft:max_health", "amount": 1.0, "operation": "add_value"});
        for field in ["name", "attribute", "amount", "operation"] {
            assert!(
                parse_attribute(&without(full.clone(), field)).is_err(),
                "{field}"
            );
        }
    }

    #[test]
    fn attribute_modifier_refuses_unknown_fields() {
        let bad = json!({"name": "n", "attribute": "minecraft:max_health", "amount": 1.0, "operation": "add_value", "id": 1});
        assert!(parse_attribute(&bad).is_err());
    }

    // ---- inheritance ----

    #[test]
    fn a_parentless_config_resolves_to_itself() {
        let set = set(&[("botania:default", base())]);
        let config = set.get("botania:default").unwrap();
        assert_eq!(config.mana_cost, 1000);
        assert_eq!(config.max_nearby_mobs, 4);
        assert_eq!(config.bounds, Bounds::Piece);
        assert_eq!(config.mobs.len(), 1);
        assert!(config.attributes.is_empty());
        assert!(config.effects.is_empty());
    }

    #[test]
    fn a_child_inherits_every_missing_field() {
        let set = default_set();
        assert_eq!(
            set.get("minecraft:desert_pyramid"),
            set.get("botania:default")
        );
    }

    #[test]
    fn a_child_overrides_only_what_it_names() {
        let set = default_set();
        let village = set.get("minecraft:village").unwrap();
        assert_eq!(village.bounds, Bounds::Full);
        assert_eq!(village.mana_cost, 1000);
        assert_eq!(village.mobs, set.get("botania:default").unwrap().mobs);
    }

    #[test]
    fn a_child_replaces_the_mobs_wholesale() {
        let set = set(&[
            ("botania:default", base()),
            (
                "minecraft:x",
                json!({"parent": "botania:default", "spawnedMobs": [{"type": "minecraft:husk", "weight": 3}]}),
            ),
        ]);
        let x = set.get("minecraft:x").unwrap();
        assert_eq!(x.mobs.len(), 1);
        assert_eq!(x.mobs[0].kind, "minecraft:husk");
    }

    #[test]
    fn inheritance_chains() {
        let set = set(&[
            ("botania:default", base()),
            ("a:b", json!({"parent": "botania:default", "manaCost": 5})),
            ("a:c", json!({"parent": "a:b", "maxNearbyMobs": 9})),
        ]);
        let c = set.get("a:c").unwrap();
        assert_eq!(c.mana_cost, 5);
        assert_eq!(c.max_nearby_mobs, 9);
        assert_eq!(c.bounds, Bounds::Piece);
    }

    #[test]
    fn inheritance_chains_in_any_file_order() {
        let set = set(&[
            ("a:c", json!({"parent": "a:b", "maxNearbyMobs": 9})),
            ("a:b", json!({"parent": "botania:default", "manaCost": 5})),
            ("botania:default", base()),
        ]);
        assert_eq!(set.get("a:c").unwrap().mana_cost, 5);
    }

    #[test]
    fn a_child_inherits_attributes_and_effects() {
        let parent = with(
            with(
                base(),
                "attributeModifiers",
                json!([{"name": "n", "attribute": "minecraft:max_health", "amount": 1.0, "operation": "add_value"}]),
            ),
            "effectsToApply",
            json!([{"effect": "minecraft:regeneration"}]),
        );
        let set = set(&[
            ("botania:default", parent),
            ("a:b", json!({"parent": "botania:default"})),
        ]);
        let b = set.get("a:b").unwrap();
        assert_eq!(b.attributes.len(), 1);
        assert_eq!(b.effects.len(), 1);
    }

    #[test]
    fn a_child_can_clear_the_parents_effects() {
        let parent = with(
            base(),
            "effectsToApply",
            json!([{"effect": "minecraft:regeneration"}]),
        );
        let set = set(&[
            ("botania:default", parent),
            (
                "a:b",
                json!({"parent": "botania:default", "effectsToApply": []}),
            ),
        ]);
        assert!(set.get("a:b").unwrap().effects.is_empty());
    }

    #[test]
    fn a_missing_parent_leaves_the_child_out() {
        let set = set(&[("a:b", json!({"parent": "a:nope"}))]);
        assert!(set.get("a:b").is_none());
        assert_eq!(set.errors.len(), 1);
        assert!(set.errors[0].contains("a:nope"), "{:?}", set.errors);
    }

    #[test]
    fn a_cycle_leaves_both_out() {
        let set = set(&[
            ("a:b", json!({"parent": "a:c"})),
            ("a:c", json!({"parent": "a:b"})),
        ]);
        assert!(set.get("a:b").is_none());
        assert!(set.get("a:c").is_none());
        assert!(
            set.errors.iter().all(|e| e.contains("ancestor")),
            "{:?}",
            set.errors
        );
    }

    #[test]
    fn a_config_that_is_its_own_parent_is_left_out() {
        let set = set(&[("a:b", json!({"parent": "a:b"}))]);
        assert!(set.get("a:b").is_none());
    }

    #[test]
    fn a_bad_file_is_logged_and_the_rest_load() {
        let set = set(&[
            ("botania:default", base()),
            ("a:bad", json!({"manaCost": 5})),
        ]);
        assert!(set.get("botania:default").is_some());
        assert!(set.get("a:bad").is_none());
        assert_eq!(set.errors.len(), 1);
        assert!(set.errors[0].starts_with("a:bad:"), "{:?}", set.errors);
    }

    #[test]
    fn a_file_that_did_not_parse_is_logged() {
        let set = ConfigSet::build(&[("a:b".to_owned(), Err("expected value".to_owned()))]);
        assert!(set.get("a:b").is_none());
        assert_eq!(set.errors, vec!["a:b: expected value".to_owned()]);
    }

    #[test]
    fn a_child_of_a_bad_file_is_left_out_too() {
        let set = set(&[
            ("a:bad", json!({"manaCost": 5})),
            ("a:child", json!({"parent": "a:bad"})),
        ]);
        assert!(set.get("a:child").is_none());
        assert_eq!(set.errors.len(), 2);
    }

    #[test]
    fn structure_ids_leave_out_the_default() {
        let set = default_set();
        let ids: Vec<&str> = set.structure_ids().collect();
        assert_eq!(ids, vec!["minecraft:desert_pyramid", "minecraft:village"]);
    }

    #[test]
    fn an_empty_set_has_no_structures_and_no_default() {
        let set = ConfigSet::default();
        assert_eq!(set.structure_ids().count(), 0);
        assert!(set.get(DEFAULT_CONFIG).is_none());
    }

    #[test]
    fn mob_modifiers_override_the_configs() {
        let config = Config {
            attributes: vec![AttributeSpec {
                name: "c".into(),
                attribute: "minecraft:max_health".into(),
                amount: 1.0,
                operation: AttributeOperation::AddValue,
            }],
            effects: vec![EffectSpec {
                effect: "minecraft:speed".into(),
                duration: -1,
                amplifier: 0,
            }],
            ..config(vec![])
        };
        let plain = mob("minecraft:zombie", 1);
        assert_eq!(plain.attributes(&config).len(), 1);
        assert_eq!(plain.effects(&config).len(), 1);
        let own = MobSpec {
            attributes: Some(vec![]),
            effects: Some(vec![]),
            ..mob("minecraft:zombie", 1)
        };
        assert!(own.attributes(&config).is_empty());
        assert!(own.effects(&config).is_empty());
    }

    // ---- the real configs ----

    fn jar_configs() -> Vec<(String, Result<Value, String>)> {
        let jar = std::env::var("BOTANIA_JAR").unwrap_or_else(|_| {
            format!(
                "{}/.cache/botania-sunrise/Botania-1.20.1-456-FORGE.jar",
                std::env::var("HOME").expect("HOME")
            )
        });
        let listing = std::process::Command::new("unzip")
            .args(["-Z1", &jar])
            .output()
            .expect("unzip runs");
        String::from_utf8(listing.stdout)
            .unwrap()
            .lines()
            .filter(|n| {
                n.starts_with("data/") && n.contains("/loonium_config/") && n.ends_with(".json")
            })
            .map(|n| {
                let parts: Vec<&str> = n.split('/').collect();
                let name = parts[3..].join("/");
                let id = format!("{}:{}", parts[1], name.trim_end_matches(".json"));
                (id, Ok(jar_json(n)))
            })
            .collect()
    }

    #[test]
    fn the_jar_has_thirty_configs() {
        assert_eq!(jar_configs().len(), 30);
    }

    #[test]
    fn every_jar_config_loads() {
        let set = ConfigSet::build(&jar_configs());
        assert!(set.errors.is_empty(), "{:?}", set.errors);
        assert_eq!(set.effective.len(), 30);
    }

    #[test]
    fn the_jar_has_a_default() {
        let set = ConfigSet::build(&jar_configs());
        let default = set.get(DEFAULT_CONFIG).unwrap();
        assert_eq!(default.mana_cost, 35_000);
        assert_eq!(default.max_nearby_mobs, 10);
        assert_eq!(default.bounds, Bounds::Piece);
        assert_eq!(default.mobs.len(), 10);
        assert_eq!(default.attributes.len(), 2);
        assert_eq!(default.effects.len(), 2);
    }

    #[test]
    fn the_jar_default_weights_total_2000() {
        let set = ConfigSet::build(&jar_configs());
        let total: i32 = set
            .get(DEFAULT_CONFIG)
            .unwrap()
            .mobs
            .iter()
            .map(|m| m.weight)
            .sum();
        assert_eq!(total, 2000);
    }

    #[test]
    fn the_jar_default_attributes_are_in_26_3_spellings() {
        let set = ConfigSet::build(&jar_configs());
        let default = set.get(DEFAULT_CONFIG).unwrap();
        assert_eq!(default.attributes[0].attribute, "minecraft:max_health");
        assert_eq!(default.attributes[1].attribute, "minecraft:attack_damage");
        assert!(
            default
                .attributes
                .iter()
                .all(|a| a.operation == AttributeOperation::AddMultipliedBase)
        );
    }

    #[test]
    fn the_jar_powered_creeper_sets_powered() {
        let set = ConfigSet::build(&jar_configs());
        let creeper = set
            .get(DEFAULT_CONFIG)
            .unwrap()
            .mobs
            .iter()
            .find(|m| m.nbt.is_some())
            .unwrap();
        assert_eq!(creeper.kind, "minecraft:creeper");
        assert_eq!(creeper.weight, 1);
        assert_eq!(
            creeper.nbt.as_ref().unwrap().get(&key("powered")),
            Some(&Tag::Int(1))
        );
    }

    #[test]
    fn the_jar_village_configs_are_full_box_children() {
        let set = ConfigSet::build(&jar_configs());
        for id in ["botania:village", "botania:ocean_ruins"] {
            assert_eq!(set.get(id).unwrap().bounds, Bounds::Full, "{id}");
        }
        for id in ["minecraft:village_plains", "minecraft:village_taiga"] {
            let village = set.get(id).unwrap();
            assert!(village.mana_cost <= 35_000, "{id}");
        }
    }

    #[test]
    fn the_jar_shipwreck_beached_inherits_the_shipwreck() {
        let set = ConfigSet::build(&jar_configs());
        assert_eq!(
            set.get("minecraft:shipwreck_beached"),
            set.get("minecraft:shipwreck")
        );
    }

    #[test]
    fn the_jar_nether_portal_replaces_the_mobs() {
        let set = ConfigSet::build(&jar_configs());
        let portal = set.get("minecraft:ruined_portal_nether").unwrap();
        assert!(portal.mobs.iter().any(|m| m.kind == "minecraft:zoglin"));
        assert!(portal.mobs.iter().any(|m| m.kind == "minecraft:piglin"));
        assert_eq!(portal.mana_cost, 35_000);
    }

    #[test]
    fn the_jar_piglins_keep_their_brain_nbt() {
        let set = ConfigSet::build(&jar_configs());
        let piglin = set
            .get("minecraft:ruined_portal_nether")
            .unwrap()
            .mobs
            .iter()
            .find(|m| m.kind == "minecraft:piglin")
            .unwrap();
        assert!(matches!(
            piglin.nbt.as_ref().unwrap().get(&key("Brain")),
            Some(Tag::Compound(_))
        ));
        assert_eq!(piglin.baby, Some(false));
    }

    #[test]
    fn every_jar_mob_has_a_positive_total_weight() {
        let set = ConfigSet::build(&jar_configs());
        for (id, config) in &set.effective {
            let total: i64 = config.mobs.iter().map(|m| i64::from(m.weight)).sum();
            assert!(total > 0, "{id}");
        }
    }

    #[test]
    fn every_jar_config_names_a_known_mob_type() {
        let set = ConfigSet::build(&jar_configs());
        for (id, config) in &set.effective {
            for mob in &config.mobs {
                assert!(mob.kind.starts_with("minecraft:"), "{id}: {}", mob.kind);
            }
        }
    }

    #[test]
    fn every_jar_equipment_table_is_botanias() {
        let set = ConfigSet::build(&jar_configs());
        for (id, config) in &set.effective {
            for mob in &config.mobs {
                if let Some(table) = &mob.equipment_table {
                    assert!(
                        table.starts_with("botania:equipment/loonium/"),
                        "{id}: {table}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_jar_effect_and_attribute_id_is_a_vanilla_id() {
        let set = ConfigSet::build(&jar_configs());
        for config in set.effective.values() {
            for effect in config
                .effects
                .iter()
                .chain(config.mobs.iter().flat_map(|m| m.effects(config)))
            {
                assert!(effect.effect.starts_with("minecraft:"));
            }
            for attribute in &config.attributes {
                assert!(!attribute.attribute.contains("generic."));
            }
        }
    }

    #[test]
    fn the_jar_blacklist_tag_lists_music_discs() {
        let tag = jar_file("data/botania/tags/items/loonium_blacklist.json");
        assert!(tag.contains("#minecraft:music_discs"));
    }

    #[test]
    fn the_jar_offhand_tag_lists_arrows() {
        let tag = jar_file("data/botania/tags/items/loonium_offhand_equipment.json");
        assert!(tag.contains("#minecraft:arrows"));
    }

    #[test]
    fn every_loaded_structure_has_a_table_name() {
        let set = ConfigSet::build(&jar_configs());
        for id in set.structure_ids() {
            let table = structure_table(id);
            assert!(Identifier::parse(&table).is_ok(), "{table}");
        }
    }

    // ---- detection ----

    struct Level {
        pieces: Vec<&'static str>,
        boxes: Vec<&'static str>,
    }

    impl Structures for Level {
        fn piece_at(&self, structure: &str) -> bool {
            self.pieces.contains(&structure)
        }

        fn within(&self, structure: &str) -> bool {
            self.boxes.contains(&structure)
        }
    }

    fn level(pieces: &[&'static str], boxes: &[&'static str]) -> Level {
        Level {
            pieces: pieces.to_vec(),
            boxes: boxes.to_vec(),
        }
    }

    #[test]
    fn nothing_detected_in_the_open() {
        let ids = ["minecraft:a", "minecraft:b"];
        assert!(detect(ids.into_iter(), &level(&[], &[])).is_empty());
    }

    #[test]
    fn a_piece_hit_is_a_piece() {
        let ids = ["minecraft:a"];
        assert_eq!(
            detect(ids.into_iter(), &level(&["minecraft:a"], &["minecraft:a"])),
            vec![("minecraft:a".to_owned(), true)]
        );
    }

    #[test]
    fn a_box_hit_is_not_a_piece() {
        let ids = ["minecraft:a"];
        assert_eq!(
            detect(ids.into_iter(), &level(&[], &["minecraft:a"])),
            vec![("minecraft:a".to_owned(), false)]
        );
    }

    #[test]
    fn only_configured_structures_are_detected() {
        let ids = ["minecraft:a"];
        assert!(detect(ids.into_iter(), &level(&["minecraft:z"], &["minecraft:z"])).is_empty());
    }

    #[test]
    fn several_structures_are_all_kept() {
        let ids = ["minecraft:b", "minecraft:a"];
        let found = detect(ids.into_iter(), &level(&["minecraft:a"], &["minecraft:b"]));
        assert_eq!(
            found,
            vec![
                ("minecraft:a".to_owned(), true),
                ("minecraft:b".to_owned(), false)
            ]
        );
    }

    #[test]
    fn detection_is_sorted_by_location() {
        let ids = ["z:a", "a:b", "m:a"];
        let found = detect(ids.into_iter(), &level(&["z:a", "a:b", "m:a"], &[]));
        let order: Vec<&str> = found.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(order, vec!["m:a", "z:a", "a:b"]);
    }

    // ---- targets: configs and tables per spawn ----

    #[test]
    fn no_default_means_no_targets() {
        let set = ConfigSet::default();
        assert!(targets(&set, &[], None, None).is_empty());
    }

    #[test]
    fn undetected_uses_the_default_and_its_table() {
        let set = default_set();
        let found = targets(&set, &[], None, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].structure, DEFAULT_CONFIG);
        assert_eq!(found[0].table, DEFAULT_LOOT);
    }

    #[test]
    fn a_piece_hit_targets_its_structure_table() {
        let set = default_set();
        let detected = vec![("minecraft:desert_pyramid".to_owned(), true)];
        let found = targets(&set, &detected, None, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].structure, "minecraft:desert_pyramid");
        assert_eq!(found[0].table, "botania:loonium/minecraft/desert_pyramid");
    }

    #[test]
    fn a_box_hit_counts_only_for_a_full_box_config() {
        let set = default_set();
        let piece_config = vec![("minecraft:desert_pyramid".to_owned(), false)];
        let full_config = vec![("minecraft:village".to_owned(), false)];
        assert_eq!(
            targets(&set, &piece_config, None, None)[0].structure,
            DEFAULT_CONFIG
        );
        assert_eq!(
            targets(&set, &full_config, None, None)[0].structure,
            "minecraft:village"
        );
    }

    #[test]
    fn several_structures_are_several_targets() {
        let set = default_set();
        let detected = vec![
            ("minecraft:desert_pyramid".to_owned(), true),
            ("minecraft:village".to_owned(), false),
        ];
        let found = targets(&set, &detected, None, None);
        assert_eq!(found.len(), 2);
        let tables: Vec<&str> = found.iter().map(|t| t.table.as_str()).collect();
        assert!(tables.contains(&"botania:loonium/minecraft/desert_pyramid"));
        assert!(tables.contains(&"botania:loonium/minecraft/village"));
    }

    #[test]
    fn a_structure_without_a_config_falls_back_to_the_default_config() {
        let set = default_set();
        let detected = vec![("minecraft:unknown".to_owned(), true)];
        let found = targets(&set, &detected, None, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].table, "botania:loonium/minecraft/unknown");
        assert_eq!(found[0].config, set.get(DEFAULT_CONFIG).unwrap());
    }

    #[test]
    fn a_table_override_replaces_the_table_and_takes_the_default_config() {
        let set = default_set();
        let detected = vec![("minecraft:village".to_owned(), false)];
        let found = targets(&set, &detected, None, Some("a:table"));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].table, "a:table");
        assert_eq!(found[0].structure, DEFAULT_CONFIG);
        assert_eq!(found[0].config, set.get(DEFAULT_CONFIG).unwrap());
    }

    #[test]
    fn a_config_override_ignores_detection() {
        let set = default_set();
        let detected = vec![("minecraft:desert_pyramid".to_owned(), true)];
        let found = targets(&set, &detected, Some("minecraft:village"), None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].config.bounds, Bounds::Full);
        assert_eq!(found[0].table, DEFAULT_LOOT);
    }

    #[test]
    fn a_config_override_that_does_not_exist_uses_the_default() {
        let set = default_set();
        let found = targets(&set, &[], Some("a:nope"), None);
        assert_eq!(found[0].config, set.get(DEFAULT_CONFIG).unwrap());
    }

    #[test]
    fn both_overrides_pick_both() {
        let set = default_set();
        let found = targets(&set, &[], Some("minecraft:village"), Some("a:table"));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].table, "a:table");
        assert_eq!(found[0].config.bounds, Bounds::Full);
    }

    // ---- weighted choice ----

    struct Mock {
        rolls: Vec<i32>,
        doubles: Vec<f64>,
        nearby: usize,
        loot: Option<&'static str>,
        loot_asked: Vec<String>,
        room: Box<dyn Fn(f64) -> bool>,
        ceiling: f64,
        accept: bool,
        spawned: Vec<([f64; 3], String, f32, String, &'static str)>,
        bounds: Vec<i32>,
        checked: Vec<[f64; 3]>,
        kinds_asked: Vec<usize>,
    }

    impl Mock {
        fn new() -> Self {
            Self {
                rolls: Vec::new(),
                doubles: Vec::new(),
                nearby: 0,
                loot: Some("loot"),
                loot_asked: Vec::new(),
                room: Box::new(|_| true),
                ceiling: 320.0,
                accept: true,
                spawned: Vec::new(),
                bounds: Vec::new(),
                checked: Vec::new(),
                kinds_asked: Vec::new(),
            }
        }
    }

    impl Arena for Mock {
        type Loot = &'static str;

        fn roll(&mut self, bound: i32) -> i32 {
            self.bounds.push(bound);
            if self.rolls.is_empty() {
                0
            } else {
                self.rolls.remove(0)
            }
        }

        fn roll_double(&mut self) -> f64 {
            if self.doubles.is_empty() {
                0.5
            } else {
                self.doubles.remove(0)
            }
        }

        fn roll_float(&mut self) -> f32 {
            0.25
        }

        fn nearby(&mut self, kinds: &HashSet<&str>) -> usize {
            self.kinds_asked.push(kinds.len());
            self.nearby
        }

        fn loot(&mut self, table: &str) -> Option<&'static str> {
            self.loot_asked.push(table.to_owned());
            self.loot
        }

        fn has_room(&mut self, _: &str, at: [f64; 3]) -> bool {
            self.checked.push(at);
            (self.room)(at[1])
        }

        fn ceiling(&mut self) -> f64 {
            self.ceiling
        }

        fn spawn(&mut self, plan: &Plan<'_>, loot: &'static str) -> bool {
            self.spawned.push((
                plan.at,
                plan.mob.kind.clone(),
                plan.yaw,
                plan.table.to_owned(),
                loot,
            ));
            self.accept
        }
    }

    #[test]
    fn weighted_pick_takes_the_first_entry_for_a_zero_roll() {
        let mobs = vec![mob("a:x", 3), mob("a:y", 7)];
        let mut arena = Mock::new();
        assert_eq!(pick_weighted(&mut arena, &mobs).unwrap().kind, "a:x");
        assert_eq!(arena.bounds, vec![10]);
    }

    #[test]
    fn weighted_pick_walks_the_weights() {
        let mobs = vec![mob("a:x", 3), mob("a:y", 7)];
        for (roll, expected) in [(0, "a:x"), (2, "a:x"), (3, "a:y"), (9, "a:y")] {
            let mut arena = Mock::new();
            arena.rolls = vec![roll];
            assert_eq!(
                pick_weighted(&mut arena, &mobs).unwrap().kind,
                expected,
                "{roll}"
            );
        }
    }

    #[test]
    fn weighted_pick_skips_zero_weights() {
        let mobs = vec![mob("a:x", 0), mob("a:y", 1)];
        let mut arena = Mock::new();
        assert_eq!(pick_weighted(&mut arena, &mobs).unwrap().kind, "a:y");
    }

    #[test]
    fn weighted_pick_of_nothing_is_nothing() {
        let mut arena = Mock::new();
        assert!(pick_weighted(&mut arena, &[]).is_none());
        assert!(pick_weighted(&mut arena, &[mob("a:x", 0)]).is_none());
        assert!(arena.bounds.is_empty());
    }

    // ---- the spawn ----

    fn target(config: &Config) -> Target<'_> {
        Target {
            structure: DEFAULT_CONFIG.to_owned(),
            table: "a:table".to_owned(),
            config,
        }
    }

    #[test]
    fn a_spawn_spends_nothing_without_enough_mana() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        assert!(!spawn_one(&mut arena, [0, 64, 0], &target(&config), 99));
        assert!(arena.spawned.is_empty());
        assert!(arena.kinds_asked.is_empty());
    }

    #[test]
    fn a_spawn_with_exactly_the_mana_goes_ahead() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        assert!(spawn_one(&mut arena, [0, 64, 0], &target(&config), 100));
        assert_eq!(arena.spawned.len(), 1);
    }

    #[test]
    fn a_spawn_stops_at_the_nearby_cap() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        arena.nearby = 3;
        assert!(!spawn_one(&mut arena, [0, 64, 0], &target(&config), 100));
        assert!(arena.spawned.is_empty());
        assert!(arena.loot_asked.is_empty());
    }

    #[test]
    fn a_spawn_goes_below_the_nearby_cap() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        arena.nearby = 2;
        assert!(spawn_one(&mut arena, [0, 64, 0], &target(&config), 100));
    }

    #[test]
    fn the_nearby_count_is_of_the_configs_distinct_kinds() {
        let config = config(vec![mob("a:x", 1), mob("a:x", 2), mob("a:y", 3)]);
        let mut arena = Mock::new();
        spawn_one(&mut arena, [0, 64, 0], &target(&config), 100);
        assert_eq!(arena.kinds_asked, vec![2]);
    }

    #[test]
    fn a_spawn_rolls_the_loot_of_the_targets_table() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        spawn_one(&mut arena, [0, 64, 0], &target(&config), 100);
        assert_eq!(arena.loot_asked, vec!["a:table".to_owned()]);
        assert_eq!(arena.spawned[0].3, "a:table");
        assert_eq!(arena.spawned[0].4, "loot");
    }

    #[test]
    fn a_spawn_with_no_loot_is_dropped() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        arena.loot = None;
        assert!(!spawn_one(&mut arena, [0, 64, 0], &target(&config), 100));
        assert!(arena.spawned.is_empty());
        assert!(arena.checked.is_empty());
    }

    #[test]
    fn loot_is_rolled_before_the_position_is_searched() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        arena.loot = None;
        arena.room = Box::new(|_| false);
        spawn_one(&mut arena, [0, 64, 0], &target(&config), 100);
        assert!(arena.checked.is_empty());
    }

    #[test]
    fn a_spawn_with_no_weight_does_nothing() {
        let config = config(vec![mob("a:x", 0)]);
        let mut arena = Mock::new();
        assert!(!spawn_one(&mut arena, [0, 64, 0], &target(&config), 100));
        assert!(arena.loot_asked.is_empty());
    }

    #[test]
    fn the_spawn_square_is_centred_on_the_flower() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        arena.doubles = vec![0.5, 0.5];
        spawn_one(&mut arena, [10, 64, -20], &target(&config), 100);
        let at = arena.spawned[0].0;
        assert!((at[0] - 10.5).abs() < 1e-9, "{at:?}");
        assert!((at[2] - -19.5).abs() < 1e-9, "{at:?}");
        assert!((at[1] - 64.0).abs() < 1e-9);
    }

    #[test]
    fn the_spawn_square_reaches_five_either_way() {
        let config = config(vec![mob("a:x", 1)]);
        let mut low = Mock::new();
        low.doubles = vec![0.0, 0.0];
        spawn_one(&mut low, [0, 64, 0], &target(&config), 100);
        assert!((low.spawned[0].0[0] - -4.5).abs() < 1e-9);
        assert!((low.spawned[0].0[2] - -4.5).abs() < 1e-9);
        let mut high = Mock::new();
        high.doubles = vec![1.0, 1.0];
        spawn_one(&mut high, [0, 64, 0], &target(&config), 100);
        assert!((high.spawned[0].0[0] - 5.5).abs() < 1e-9);
        assert!((high.spawned[0].0[2] - 5.5).abs() < 1e-9);
    }

    #[test]
    fn x_is_drawn_before_z() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        arena.doubles = vec![0.0, 1.0];
        spawn_one(&mut arena, [0, 64, 0], &target(&config), 100);
        let at = arena.spawned[0].0;
        assert!((at[0] - -4.5).abs() < 1e-9);
        assert!((at[2] - 5.5).abs() < 1e-9);
    }

    #[test]
    fn the_room_test_climbs_until_there_is_room() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        arena.room = Box::new(|y| y >= 67.0);
        assert!(spawn_one(&mut arena, [0, 64, 0], &target(&config), 100));
        assert!((arena.spawned[0].0[1] - 67.0).abs() < 1e-9);
        assert_eq!(arena.checked.len(), 4);
    }

    #[test]
    fn the_room_test_keeps_the_same_column_while_climbing() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        arena.room = Box::new(|y| y >= 66.0);
        spawn_one(&mut arena, [0, 64, 0], &target(&config), 100);
        let first = arena.checked[0];
        assert!(
            arena
                .checked
                .iter()
                .all(|c| c[0] == first[0] && c[2] == first[2])
        );
    }

    #[test]
    fn the_room_test_gives_up_at_the_ceiling() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        arena.room = Box::new(|_| false);
        arena.ceiling = 70.0;
        assert!(!spawn_one(&mut arena, [0, 64, 0], &target(&config), 100));
        assert!(arena.spawned.is_empty());
        assert_eq!(arena.checked.len(), 6);
    }

    #[test]
    fn the_room_test_may_use_the_last_block_below_the_ceiling() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        arena.room = Box::new(|y| y >= 69.0);
        arena.ceiling = 70.0;
        assert!(spawn_one(&mut arena, [0, 64, 0], &target(&config), 100));
    }

    #[test]
    fn the_room_test_does_not_use_the_ceiling_itself() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        arena.room = Box::new(|y| y >= 70.0);
        arena.ceiling = 70.0;
        assert!(!spawn_one(&mut arena, [0, 64, 0], &target(&config), 100));
    }

    #[test]
    fn the_yaw_is_a_full_turn_of_the_roll() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        spawn_one(&mut arena, [0, 64, 0], &target(&config), 100);
        assert!((arena.spawned[0].2 - 90.0).abs() < 1e-3);
    }

    #[test]
    fn a_refused_spawn_spends_nothing() {
        let config = config(vec![mob("a:x", 1)]);
        let mut arena = Mock::new();
        arena.accept = false;
        assert!(!spawn_one(&mut arena, [0, 64, 0], &target(&config), 100));
    }

    #[test]
    fn the_picked_mob_is_the_one_spawned() {
        let config = config(vec![mob("a:x", 1), mob("a:y", 1)]);
        let mut arena = Mock::new();
        arena.rolls = vec![1];
        spawn_one(&mut arena, [0, 64, 0], &target(&config), 100);
        assert_eq!(arena.spawned[0].1, "a:y");
    }

    // ---- equipment slots ----

    fn taken(slots: &[EquipmentSlot]) -> HashSet<usize> {
        slots.iter().map(|slot| *slot as usize).collect()
    }

    #[test]
    fn an_item_goes_to_its_natural_slot() {
        assert_eq!(
            pick_slot(&taken(&[]), EquipmentSlot::Head, false),
            Some(EquipmentSlot::Head)
        );
        assert_eq!(
            pick_slot(&taken(&[]), EquipmentSlot::MainHand, true),
            Some(EquipmentSlot::MainHand)
        );
    }

    #[test]
    fn a_taken_armour_slot_sends_the_item_to_the_main_hand() {
        assert_eq!(
            pick_slot(&taken(&[EquipmentSlot::Head]), EquipmentSlot::Head, false),
            Some(EquipmentSlot::MainHand)
        );
    }

    #[test]
    fn a_taken_hand_and_main_hand_sends_a_non_tool_to_the_off_hand() {
        let slots = taken(&[EquipmentSlot::MainHand]);
        assert_eq!(
            pick_slot(&slots, EquipmentSlot::MainHand, false),
            Some(EquipmentSlot::OffHand)
        );
    }

    #[test]
    fn a_tool_never_takes_a_taken_main_hand() {
        let slots = taken(&[EquipmentSlot::MainHand]);
        assert_eq!(pick_slot(&slots, EquipmentSlot::MainHand, true), None);
    }

    #[test]
    fn nothing_is_left_when_the_hands_are_full() {
        let slots = taken(&[EquipmentSlot::MainHand, EquipmentSlot::OffHand]);
        assert_eq!(pick_slot(&slots, EquipmentSlot::MainHand, false), None);
    }

    #[test]
    fn an_off_hand_item_into_a_taken_off_hand_is_dropped_or_moved() {
        let slots = taken(&[EquipmentSlot::OffHand]);
        assert_eq!(
            pick_slot(&slots, EquipmentSlot::OffHand, false),
            Some(EquipmentSlot::MainHand)
        );
        let both = taken(&[EquipmentSlot::OffHand, EquipmentSlot::MainHand]);
        assert_eq!(pick_slot(&both, EquipmentSlot::OffHand, false), None);
    }

    #[test]
    fn armour_slots_are_armour() {
        for slot in [
            EquipmentSlot::Head,
            EquipmentSlot::Chest,
            EquipmentSlot::Legs,
            EquipmentSlot::Feet,
        ] {
            assert!(is_armor(slot));
        }
        for slot in [EquipmentSlot::MainHand, EquipmentSlot::OffHand] {
            assert!(!is_armor(slot));
        }
    }

    // ---- the saved flower ----

    fn saved() -> Saved {
        Saved {
            flower: FunctionalFlower {
                mana: 1234,
                max_mana: MAX_MANA,
                binding: Some([1, 2, 3]),
                ticks_existed: 77,
                redstone_signal: 0,
            },
            detected: Some(vec![("minecraft:fortress".to_owned(), true)]),
            loot_table: None,
            config_override: None,
            attune_display: None,
        }
    }

    fn written(saved: &Saved) -> Compound {
        compound(saved.fields())
    }

    #[test]
    fn a_saved_flower_round_trips() {
        let original = saved();
        assert_eq!(Saved::read(&written(&original)), original);
    }

    #[test]
    fn a_saved_flower_with_overrides_round_trips() {
        let original = Saved {
            loot_table: Some("a:table".into()),
            config_override: Some("a:config".into()),
            attune_display: Some("attuned".into()),
            ..saved()
        };
        assert_eq!(Saved::read(&written(&original)), original);
    }

    #[test]
    fn an_unattuned_flower_has_no_detected_key() {
        let original = Saved {
            detected: None,
            ..saved()
        };
        let nbt = written(&original);
        assert!(nbt.get(&key(KEY_DETECTED)).is_none());
        assert_eq!(Saved::read(&nbt).detected, None);
    }

    #[test]
    fn an_empty_detection_is_kept_distinct_from_none() {
        let original = Saved {
            detected: Some(Vec::new()),
            ..saved()
        };
        assert_eq!(Saved::read(&written(&original)).detected, Some(Vec::new()));
    }

    #[test]
    fn the_update_tag_carries_the_attunement() {
        let original = saved();
        let nbt = compound(original.update_fields());
        assert_eq!(Saved::read(&nbt).detected, original.detected);
        assert!(nbt.get(&key(KEY_MANA)).is_some());
    }

    #[test]
    fn an_empty_nbt_reads_as_an_empty_flower() {
        let read = Saved::read(&Compound::new());
        assert_eq!(read.flower.mana, 0);
        assert_eq!(read.detected, None);
        assert_eq!(read.loot_table, None);
    }

    #[test]
    fn the_saved_mana_is_clamped() {
        let mut nbt = Compound::new();
        nbt.insert(key(KEY_MANA), Tag::Int(1_000_000));
        assert_eq!(Saved::read(&nbt).flower.mana, MAX_MANA);
    }

    #[test]
    fn a_saved_flowers_targets_follow_its_detection() {
        let set = default_set();
        let desert = Saved {
            detected: Some(vec![("minecraft:desert_pyramid".to_owned(), true)]),
            ..saved()
        };
        assert_eq!(
            desert.targets(&set)[0].table,
            "botania:loonium/minecraft/desert_pyramid"
        );
        let none = Saved {
            detected: None,
            ..saved()
        };
        assert_eq!(none.targets(&set)[0].table, DEFAULT_LOOT);
    }

    #[test]
    fn a_saved_loot_table_overrides_the_targets() {
        let set = default_set();
        let overridden = Saved {
            loot_table: Some("a:table".into()),
            ..saved()
        };
        assert_eq!(overridden.targets(&set)[0].table, "a:table");
    }

    // ---- the wand's line ----

    #[test]
    fn the_hud_says_not_attuned_before_detection() {
        let flower = Saved {
            detected: None,
            ..saved()
        };
        assert_eq!(flower.attunement(), ("not_attuned".to_owned(), None));
    }

    #[test]
    fn the_hud_says_not_attuned_with_no_structure() {
        let flower = Saved {
            detected: Some(Vec::new()),
            ..saved()
        };
        assert_eq!(flower.attunement(), ("not_attuned".to_owned(), None));
    }

    #[test]
    fn the_hud_names_one_structure() {
        assert_eq!(
            saved().attunement(),
            (
                "attuned_one".to_owned(),
                Some("structure.minecraft.fortress".to_owned())
            )
        );
    }

    #[test]
    fn the_hud_counts_many_structures() {
        let flower = Saved {
            detected: Some(vec![("a:a".into(), true), ("b:b".into(), false)]),
            ..saved()
        };
        assert_eq!(flower.attunement(), ("attuned_many".to_owned(), None));
    }

    #[test]
    fn a_loot_table_override_says_attuned() {
        let flower = Saved {
            loot_table: Some("a:t".into()),
            ..saved()
        };
        assert_eq!(flower.attunement(), ("attuned".to_owned(), None));
    }

    #[test]
    fn a_display_override_wins() {
        let flower = Saved {
            loot_table: Some("a:t".into()),
            attune_display: Some("not_attuned".into()),
            ..saved()
        };
        assert_eq!(flower.attunement(), ("not_attuned".to_owned(), None));
    }

    // ---- readout ----

    #[test]
    fn the_readout_names_the_flower_and_its_mana() {
        let text = readout(&saved(), &default_set(), [1, 2, 3], 0);
        assert!(text.contains("Loonium"), "{text}");
        assert!(text.contains("1234"), "{text}");
        assert!(text.contains(&MAX_MANA.to_string()), "{text}");
    }

    #[test]
    fn the_readout_lists_the_structure_and_table() {
        let set = default_set();
        let desert = Saved {
            detected: Some(vec![("minecraft:desert_pyramid".to_owned(), true)]),
            ..saved()
        };
        let text = readout(&desert, &set, [0, 0, 0], 0);
        assert!(text.contains("minecraft:desert_pyramid|true"), "{text}");
        assert!(
            text.contains("botania:loonium/minecraft/desert_pyramid"),
            "{text}"
        );
    }

    #[test]
    fn the_readout_says_unknown_before_detection() {
        let flower = Saved {
            detected: None,
            ..saved()
        };
        assert!(readout(&flower, &default_set(), [0; 3], 0).contains("detectedStructure unknown"));
    }

    #[test]
    fn the_readout_says_none_for_an_empty_detection() {
        let flower = Saved {
            detected: Some(Vec::new()),
            ..saved()
        };
        assert!(readout(&flower, &default_set(), [0; 3], 0).contains("detectedStructure none"));
    }

    #[test]
    fn the_readout_without_configs_has_no_table() {
        let text = readout(&saved(), &ConfigSet::default(), [0; 3], 0);
        assert!(text.contains("lootTable none"), "{text}");
    }

    #[test]
    fn the_readout_shows_redstone() {
        let mut flower = saved();
        flower.flower.redstone_signal = 7;
        assert!(readout(&flower, &default_set(), [0; 3], 0).contains("redstone 7"));
    }

    // ---- the mob component ----

    fn context() -> CodecContext {
        CodecContext::default()
    }

    fn component_of(stack: Option<Compound>, over: bool, slow: bool) -> LooniumMob {
        LooniumMob {
            to_drop: stack,
            override_drop: over,
            slow_despawn: slow,
        }
    }

    fn stack_nbt() -> Compound {
        let mut nbt = Compound::new();
        nbt.insert(key("id"), Tag::String("minecraft:diamond".into()));
        nbt.insert(key("count"), Tag::Int(2));
        nbt
    }

    #[test]
    fn a_component_round_trips() {
        let original = component_of(Some(stack_nbt()), true, true);
        let nbt = encode_mob(&original, &context()).unwrap().unwrap();
        assert_eq!(decode_mob(&nbt, &context()).unwrap(), original);
    }

    #[test]
    fn a_component_without_a_drop_round_trips() {
        let original = component_of(None, true, false);
        let nbt = encode_mob(&original, &context()).unwrap().unwrap();
        assert_eq!(decode_mob(&nbt, &context()).unwrap(), original);
    }

    #[test]
    fn a_slow_despawn_only_component_round_trips() {
        let original = component_of(None, false, true);
        let nbt = encode_mob(&original, &context()).unwrap().unwrap();
        assert_eq!(decode_mob(&nbt, &context()).unwrap(), original);
    }

    #[test]
    fn a_drop_without_the_override_is_not_saved() {
        let original = component_of(Some(stack_nbt()), false, false);
        let nbt = encode_mob(&original, &context()).unwrap().unwrap();
        assert!(nbt.get(&key(KEY_TO_DROP)).is_none());
        assert!(nbt.get(&key(KEY_OVERRIDE_DROP)).is_none());
    }

    #[test]
    fn a_default_component_is_empty_nbt() {
        let nbt = encode_mob(&LooniumMob::default(), &context())
            .unwrap()
            .unwrap();
        assert!(nbt.is_empty());
        assert_eq!(decode_mob(&nbt, &context()).unwrap(), LooniumMob::default());
    }

    #[test]
    fn a_component_saves_upstreams_keys() {
        let nbt = encode_mob(&component_of(Some(stack_nbt()), true, true), &context())
            .unwrap()
            .unwrap();
        for name in [KEY_TO_DROP, KEY_OVERRIDE_DROP, KEY_SLOW_DESPAWN] {
            assert!(nbt.get(&key(name)).is_some(), "{name}");
        }
    }

    #[test]
    fn a_component_ignores_a_drop_that_is_not_a_compound() {
        let mut nbt = Compound::new();
        nbt.insert(key(KEY_TO_DROP), Tag::Int(3));
        assert_eq!(decode_mob(&nbt, &context()).unwrap().to_drop, None);
    }

    #[test]
    fn a_non_overriding_mob_keeps_its_drops() {
        assert!(override_drops(&LooniumMob::default(), [0.0; 3], None).is_none());
        assert!(override_drops(&component_of(None, false, true), [0.0; 3], None).is_none());
    }

    #[test]
    fn an_overriding_mob_with_no_item_drops_nothing() {
        let drops = override_drops(&component_of(None, true, true), [1.0, 2.0, 3.0], None);
        assert_eq!(drops.map(|d| d.len()), Some(0));
    }

    // ---- slow despawn ----

    const FAR: f64 = 130.0 * 130.0;
    const NEAR: f64 = 100.0 * 100.0;

    #[test]
    fn with_no_player_the_vanilla_rule_stands() {
        assert_eq!(
            slow_despawn_verdict(None, 10_000, false, 0),
            Despawn::Default
        );
    }

    #[test]
    fn near_a_player_the_vanilla_rule_stands() {
        assert_eq!(
            slow_despawn_verdict(Some(NEAR), 10_000, false, 0),
            Despawn::Default
        );
    }

    #[test]
    fn exactly_at_the_hard_distance_the_vanilla_rule_stands() {
        assert_eq!(
            slow_despawn_verdict(Some(HARD_DESPAWN * HARD_DESPAWN), 10_000, false, 0),
            Despawn::Default
        );
    }

    #[test]
    fn far_away_a_mob_is_not_discarded_outright() {
        assert_eq!(slow_despawn_verdict(Some(FAR), 0, false, 0), Despawn::Deny);
    }

    #[test]
    fn far_away_an_idle_mob_can_despawn_on_the_roll() {
        assert_eq!(
            slow_despawn_verdict(Some(FAR), 601, false, 0),
            Despawn::Allow
        );
        assert_eq!(
            slow_despawn_verdict(Some(FAR), 601, false, 800),
            Despawn::Allow
        );
        assert_eq!(
            slow_despawn_verdict(Some(FAR), 601, false, 1),
            Despawn::Deny
        );
    }

    #[test]
    fn a_mob_idle_for_exactly_600_ticks_stays() {
        assert_eq!(
            slow_despawn_verdict(Some(FAR), 600, false, 0),
            Despawn::Deny
        );
    }

    #[test]
    fn a_persistent_mob_never_despawns() {
        assert_eq!(
            slow_despawn_verdict(Some(FAR), 10_000, true, 0),
            Despawn::Deny
        );
    }

    #[test]
    fn the_despawn_odds_are_one_in_eight_hundred() {
        let hits = (0..80_000_u32)
            .filter(|n| {
                slow_despawn_verdict(Some(FAR), 1000, false, despawn_roll(*n, 0)) == Despawn::Allow
            })
            .count();
        assert!((60..=150).contains(&hits), "{hits}");
    }

    #[test]
    fn the_despawn_roll_is_repeatable() {
        assert_eq!(despawn_roll(5, 1000), despawn_roll(5, 1000));
    }

    #[test]
    fn the_despawn_roll_varies_with_the_tick_and_the_entity() {
        let rolls: HashSet<u32> = (0..100).map(|t| despawn_roll(5, t)).collect();
        assert!(rolls.len() > 90);
        let rolls: HashSet<u32> = (0..100).map(|e| despawn_roll(e, 7)).collect();
        assert!(rolls.len() > 90);
    }

    #[test]
    fn the_despawn_roll_handles_negative_times() {
        assert_eq!(despawn_roll(1, -5), despawn_roll(1, -5));
        assert_ne!(despawn_roll(1, -5), despawn_roll(1, 5));
    }
}
