//! Botania's recipe types, their per-load cache and the thrown-item helpers the machines share (s3.md §5; lane s3-recipe-core).
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use mod_api::serde_json::{Map, Value};
use mod_api::{
    AttachmentCodec, AttachmentDescriptor, AttachmentError, AttachmentKey, BlockKey, BlockState,
    CodecContext, Compound, Holder, Host, Identifier, ItemEntityRef, ItemStack, LevelRef,
    RecipeSerializer, Registrar, RegistrationContext, ReloadContext, ServerHost, Tag, TagKey,
    TagsUpdateCause, TagsUpdatedEvent,
};

pub use super::apothecary::ApothecaryRecipe;
pub use super::daisy::DaisyRecipe;
pub use super::elven_trade::ElvenTrade;
pub use super::infusion::InfusionRecipe;
pub use super::orechid::OreRecipe;
pub use super::runic::RunicRecipe;
pub use super::terra_plate::TerraPlateRecipe;
use super::{apothecary, daisy, elven_trade, infusion, orechid, runic, terra_plate};
use crate::module::BotaniaModule;
use crate::state::{compound, read_bool};

/// A block-state ingredient (`StateIngredientHelper`): the shipped recipes use `block` and `tag`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateIngredient {
    Block(BlockKey),
    Tag(TagKey<BlockKey>),
}

impl StateIngredient {
    /// `StateIngredient.test`: the state's block is this block, or in this tag.
    #[must_use]
    pub fn test(self, host: &dyn Host, state: BlockState) -> bool {
        match self {
            Self::Block(block) => state.block() == block,
            Self::Tag(tag) => state.is_in_tag(host.tags(), tag) == Some(true),
        }
    }
}

/// A [`StateIngredient`] by name, as a recipe file spells it, before the host resolves it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RawState {
    Block(String),
    Tag(String),
}

impl RawState {
    /// `StateIngredientHelper.deserialize`; the `state`, `blocks`, `tag_excluding` and `compound` kinds no shipped recipe uses are refused.
    pub(crate) fn parse(json: &Value) -> Result<Self, String> {
        let object = json
            .as_object()
            .ok_or("state ingredient is not an object")?;
        match string(object, "type")? {
            "block" => Ok(Self::Block(string(object, "block")?.to_owned())),
            "tag" => Ok(Self::Tag(string(object, "tag")?.to_owned())),
            other => Err(format!("state ingredient type {other} is not supported")),
        }
    }

    pub(crate) fn resolve(&self, cx: &dyn ReloadContext) -> Option<StateIngredient> {
        match self {
            Self::Block(id) => cx.block_key(id).map(StateIngredient::Block),
            Self::Tag(id) => {
                let id = Identifier::parse_namespaced(id)?;
                Some(StateIngredient::Tag(cx.tags().key(&id)?.typed()))
            }
        }
    }
}

/// Which machine spawned or emptied an item (`ItemFlagsComponent`): each skips its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemFlags {
    pub apothecary_spawned: bool,
    pub infusion_spawned: bool,
    pub runic_altar_spawned: bool,
    pub elven_portal_spawned: bool,
}

/// `ItemFlagsComponent.writeToNbt` keys (`ItemFlagsComponent:55–60`).
const KEY_APOTHECARY_SPAWNED: &str = "ApothecarySpawned";
const KEY_INFUSION_SPAWNED: &str = "ManaInfusionSpawned";
const KEY_RUNIC_ALTAR_SPAWNED: &str = "runicAltarSpawned";
const KEY_ELVEN_PORTAL_SPAWNED: &str = "ElvenPortalSpawned";

impl ItemFlags {
    fn fields(self) -> Compound {
        compound(vec![
            (
                KEY_APOTHECARY_SPAWNED,
                Tag::Byte(i8::from(self.apothecary_spawned)),
            ),
            (
                KEY_INFUSION_SPAWNED,
                Tag::Byte(i8::from(self.infusion_spawned)),
            ),
            (
                KEY_RUNIC_ALTAR_SPAWNED,
                Tag::Byte(i8::from(self.runic_altar_spawned)),
            ),
            (
                KEY_ELVEN_PORTAL_SPAWNED,
                Tag::Byte(i8::from(self.elven_portal_spawned)),
            ),
        ])
    }

    fn read(nbt: &Compound) -> Self {
        Self {
            apothecary_spawned: read_bool(nbt, KEY_APOTHECARY_SPAWNED, false),
            infusion_spawned: read_bool(nbt, KEY_INFUSION_SPAWNED, false),
            runic_altar_spawned: read_bool(nbt, KEY_RUNIC_ALTAR_SPAWNED, false),
            elven_portal_spawned: read_bool(nbt, KEY_ELVEN_PORTAL_SPAWNED, false),
        }
    }
}

/// `botania:item_flags` on item entities, once registered; saved like upstream's `makeSavedProvider` (`ForgeInternalEntityCapabilities:57–58`).
pub static ITEM_FLAGS: OnceLock<AttachmentKey<ItemFlags>> = OnceLock::new();

/// The machine that sets a flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Machine {
    Apothecary,
    Infusion,
    RunicAltar,
    ElvenPortal,
}

/// `SimpleInventoryBlockEntity.writePacketNBT` (`:57–58`) saves through `ContainerHelper.saveAllItems` (`m_18973_`): an `Items` list.
pub const INVENTORY_KEY: &str = "Items";
/// Each `Items` entry's byte slot index (`ContainerHelper.saveAllItems`; read back by `loadAllItems`, `m_18980_`, `:50–53`).
pub const SLOT_KEY: &str = "Slot";

/// The recipe types Botania declares (`BotaniaRecipeTypes`), the machines' own.
pub const RECIPE_TYPES: [&str; 10] = [
    apothecary::TYPE,
    infusion::TYPE,
    daisy::TYPE,
    runic::TYPE,
    terra_plate::TYPE,
    elven_trade::TYPE,
    elven_trade::LEXICON_TYPE,
    orechid::TYPE,
    orechid::IGNEM_TYPE,
    orechid::MARIMORPHOSIS_TYPE,
];

type Check = fn(&Value) -> Result<(), String>;

/// Each machine serializer and the recipe type it loads into.
const SERIALIZERS: [(&str, &str, Check); 12] = [
    (runic::TYPE, runic::TYPE, runic::check),
    (runic::HEAD_SERIALIZER, runic::TYPE, runic::check),
    (apothecary::TYPE, apothecary::TYPE, apothecary::check),
    (infusion::TYPE, infusion::TYPE, infusion::check),
    (daisy::TYPE, daisy::TYPE, daisy::check),
    (daisy::STATE_COPYING, daisy::TYPE, daisy::check_copying),
    (terra_plate::TYPE, terra_plate::TYPE, terra_plate::check),
    (elven_trade::TYPE, elven_trade::TYPE, elven_trade::check),
    (
        elven_trade::LEXICON_TYPE,
        elven_trade::TYPE,
        elven_trade::check_lexicon,
    ),
    (orechid::TYPE, orechid::TYPE, orechid::check),
    (
        orechid::IGNEM_TYPE,
        orechid::IGNEM_TYPE,
        orechid::check_ignem,
    ),
    (
        orechid::MARIMORPHOSIS_TYPE,
        orechid::MARIMORPHOSIS_TYPE,
        orechid::check_marimorphosis,
    ),
];

static APOTHECARY: RwLock<Option<Arc<[ApothecaryRecipe]>>> = RwLock::new(None);
static INFUSION: RwLock<Option<Arc<[InfusionRecipe]>>> = RwLock::new(None);
static DAISY: RwLock<Option<Arc<[DaisyRecipe]>>> = RwLock::new(None);
static RUNIC: RwLock<Option<Arc<[RunicRecipe]>>> = RwLock::new(None);
static TERRA_PLATE: RwLock<Option<Arc<[TerraPlateRecipe]>>> = RwLock::new(None);
static ELVEN_TRADE: RwLock<Option<Arc<[ElvenTrade]>>> = RwLock::new(None);
static ORECHID: RwLock<Option<Arc<[OreRecipe]>>> = RwLock::new(None);

fn cached<T>(cache: &RwLock<Option<Arc<[T]>>>) -> Arc<[T]> {
    cache
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_else(|| Arc::from([]))
}

fn publish<T>(cache: &RwLock<Option<Arc<[T]>>>, recipes: Vec<T>) {
    *cache.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::from(recipes));
}

/// The loaded `botania:petal_apothecary` recipes, in recipe-manager order.
#[must_use]
pub fn apothecary() -> Arc<[ApothecaryRecipe]> {
    cached(&APOTHECARY)
}

/// The loaded `botania:mana_infusion` recipes, in recipe-manager order.
#[must_use]
pub fn infusion() -> Arc<[InfusionRecipe]> {
    cached(&INFUSION)
}

/// The loaded Pure Daisy recipes of both types, in recipe-manager order.
#[must_use]
pub fn daisy() -> Arc<[DaisyRecipe]> {
    cached(&DAISY)
}

/// The loaded `botania:runic_altar` recipes, in recipe-manager order.
#[must_use]
pub fn runic() -> Arc<[RunicRecipe]> {
    cached(&RUNIC)
}

/// The loaded `botania:terra_plate` recipes, in recipe-manager order.
#[must_use]
pub fn terra_plate() -> Arc<[TerraPlateRecipe]> {
    cached(&TERRA_PLATE)
}

/// The loaded `botania:elven_trade` and `botania:elven_trade_lexicon` recipes, in recipe-manager order.
#[must_use]
pub fn elven_trade() -> Arc<[ElvenTrade]> {
    cached(&ELVEN_TRADE)
}

/// The loaded `botania:orechid`, `botania:orechid_ignem` and `botania:marimorphosis` recipes.
#[must_use]
pub fn orechid() -> Arc<[OreRecipe]> {
    cached(&ORECHID)
}

/// `PetalsRecipe.matches`: each slot takes the first remaining input that `accepts` it, and none may remain.
pub fn match_greedy<I, S>(inputs: &[I], slots: &[S], accepts: impl Fn(&I, &S) -> bool) -> bool {
    let mut remaining: Vec<&I> = inputs.iter().collect();
    for slot in slots {
        let Some(found) = remaining.iter().position(|input| accepts(input, slot)) else {
            return false;
        };
        remaining.remove(found);
    }
    remaining.is_empty()
}

/// The live, non-empty item entities in the box `min..max`; callers check [`flags`] themselves.
#[must_use]
pub fn thrown_items(
    host: &dyn Host,
    level: LevelRef,
    min: [f64; 3],
    max: [f64; 3],
) -> Vec<ItemEntityRef> {
    let mut items = Vec::new();
    let _ = level.visit_entities_in(host, min, max, &mut |entity| {
        if let Some(item) = host.item_entity(entity)
            && entity.is_alive(host) == Some(true)
            && item
                .with_stack(host, |stack| stack.project())
                .flatten()
                .is_some_and(|stack| stack.count() > 0)
        {
            items.push(item);
        }
        std::ops::ControlFlow::Continue(())
    });
    items
}

/// An item entity's flags; all clear when it has none.
#[must_use]
pub fn flags(host: &mut dyn Host, item: ItemEntityRef) -> ItemFlags {
    ITEM_FLAGS
        .get()
        .and_then(|key| {
            key.get_existing(host, Holder::Entity(item.entity().id().get()), |flags| {
                flags.copied()
            })
            .ok()
            .flatten()
        })
        .unwrap_or_default()
}

/// Set `by`'s flag on an item entity (an output, or a bucket the apothecary emptied).
pub fn set_flag(host: &mut dyn ServerHost, item: ItemEntityRef, by: Machine) {
    let Some(key) = ITEM_FLAGS.get() else {
        return;
    };
    let mut flags = flags(host, item);
    match by {
        Machine::Apothecary => flags.apothecary_spawned = true,
        Machine::Infusion => flags.infusion_spawned = true,
        Machine::RunicAltar => flags.runic_altar_spawned = true,
        Machine::ElvenPortal => flags.elven_portal_spawned = true,
    }
    let _ = key.set(host, Holder::Entity(item.entity().id().get()), flags);
}

/// Spawn a craft's output at `(x + 0.5, y + 1.5, z + 0.5)` above `pos`, flagged by `by`.
pub fn spawn_output(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    stack: ItemStack,
    by: Machine,
) -> Option<ItemEntityRef> {
    let [x, y, z] = pos.map(f64::from);
    let entity = level
        .spawn_item(host, x + 0.5, y + 1.5, z + 0.5, stack, 0)
        .ok()
        .flatten()?;
    let item = host.item_entity(entity)?;
    set_flag(host, item, by);
    Some(item)
}

/// Award `recipe` to the player who threw `item`, if a player did.
pub fn award(host: &mut dyn ServerHost, item: ItemEntityRef, recipe: &str) {
    let player = item
        .owner(host)
        .and_then(|owner| host.living(owner))
        .and_then(|living| living.player(host));
    if let Some(player) = player {
        let _ = player.award_recipes(host, &[recipe]);
    }
}

/// A read-only serializer that refuses a malformed file at load, so the engine names it; the machines read the JSON.
struct Checked(Check);

impl RecipeSerializer for Checked {
    type Value = String;

    fn decode(&self, json: &str) -> Result<String, String> {
        let value: Value = mod_api::serde_json::from_str(json).map_err(|e| e.to_string())?;
        (self.0)(&value)?;
        Ok(json.to_owned())
    }

    fn write(&self, value: &String) -> Result<String, String> {
        Ok(value.clone())
    }
}

/// Decode every recipe of `kind` with `decode`, keeping the manager's order; a recipe naming an unknown item, block or tag is left out.
fn load<T>(
    cx: &dyn ReloadContext,
    kind: &str,
    decode: impl Fn(&dyn ReloadContext, &str, &Value) -> Option<T>,
) -> Vec<T> {
    cx.recipes_of_type(kind)
        .iter()
        .filter_map(|recipe| decode(cx, &recipe.id, &recipe.json))
        .collect()
}

pub(crate) fn string<'a>(object: &'a Map<String, Value>, field: &str) -> Result<&'a str, String> {
    object
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing string `{field}`"))
}

/// An item ingredient in 26.3's spelling (`"id"`, `"#tag"` or a list of ids), from upstream's `{"item"}` / `{"tag"}` objects too.
pub(crate) fn respell_ingredient(json: &Value) -> Result<Value, String> {
    match json {
        Value::String(_) => Ok(json.clone()),
        Value::Array(entries) => {
            let ids = entries
                .iter()
                .map(respell_ingredient)
                .collect::<Result<Vec<_>, _>>()?;
            if ids
                .iter()
                .any(|id| id.as_str().is_none_or(|id| id.starts_with('#')))
            {
                return Err(
                    "26.3 takes a list of item ids or one tag, not a list with a tag".into(),
                );
            }
            Ok(Value::Array(ids))
        }
        Value::Object(object) if object.len() == 1 => {
            if let Some(Value::String(item)) = object.get("item") {
                Ok(Value::String(item.clone()))
            } else if let Some(Value::String(tag)) = object.get("tag") {
                Ok(Value::String(format!("#{tag}")))
            } else {
                Err(format!("ingredient {json} has no 26.3 spelling"))
            }
        }
        _ => Err(format!("ingredient {json} has no 26.3 spelling")),
    }
}

/// A result stack in 26.3's spelling (`{"id", "count"}`), from upstream's `ShapedRecipe.itemStackFromJson` `{"item", "count"}` too.
pub(crate) fn respell_result(json: &Value) -> Result<Value, String> {
    let object = json.as_object().ok_or("result is not an object")?;
    if let Some(field) = object
        .keys()
        .find(|k| !matches!(k.as_str(), "item" | "id" | "count"))
    {
        return Err(format!("result field `{field}` is not supported"));
    }
    let id = object
        .get("id")
        .or_else(|| object.get("item"))
        .and_then(Value::as_str)
        .ok_or("result has no item")?;
    let count = match object.get("count") {
        None => 1,
        Some(count) => count
            .as_u64()
            .filter(|count| (1..=99).contains(count))
            .ok_or("result count is not 1 to 99")?,
    };
    let mut out = Map::new();
    out.insert("id".into(), Value::String(id.to_owned()));
    out.insert("count".into(), Value::from(count));
    Ok(Value::Object(out))
}

/// Load an item ingredient through the host (`Host::recipe_ingredient`).
pub(crate) fn ingredient(cx: &dyn ReloadContext, json: &Value) -> Option<mod_api::Ingredient> {
    cx.recipe_ingredient(&json.to_string()).ok().flatten()
}

/// Load a result stack through the host (`Host::recipe_result`).
pub(crate) fn result(cx: &dyn ReloadContext, json: &Value) -> Option<ItemStack> {
    cx.recipe_result(&json.to_string()).ok().flatten()
}

fn encode_flags(flags: &ItemFlags, _: &CodecContext) -> Result<Option<Compound>, AttachmentError> {
    Ok(Some(flags.fields()))
}

fn decode_flags(nbt: &Compound, _: &CodecContext) -> Result<ItemFlags, AttachmentError> {
    Ok(ItemFlags::read(nbt))
}

pub struct RecipeCoreModule;

impl BotaniaModule for RecipeCoreModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for kind in RECIPE_TYPES {
            r.register_recipe_type(kind);
        }
        for (name, kind, check) in SERIALIZERS {
            r.register_read_only_recipe_serializer(name, kind, Checked(check));
        }
        let descriptor = AttachmentDescriptor::new("botania:item_flags", ItemFlags::default)
            .serialize(AttachmentCodec::new(encode_flags, decode_flags));
        if let Ok(key) = r.register_attachment_type(descriptor) {
            let _ = ITEM_FLAGS.set(key);
        }
    }

    fn tags_updated(&self, cx: &dyn ReloadContext, event: &mut TagsUpdatedEvent) {
        if !matches!(event.cause, TagsUpdateCause::ServerDataLoad { .. }) {
            return;
        }
        publish(&APOTHECARY, load(cx, apothecary::TYPE, apothecary::decode));
        publish(&INFUSION, load(cx, infusion::TYPE, infusion::decode));
        publish(&DAISY, load(cx, daisy::TYPE, daisy::decode));
        publish(&RUNIC, load(cx, runic::TYPE, runic::decode));
        publish(
            &TERRA_PLATE,
            load(cx, terra_plate::TYPE, terra_plate::decode),
        );
        publish(
            &ELVEN_TRADE,
            load(cx, elven_trade::TYPE, elven_trade::decode),
        );
        let mut ore = load(cx, orechid::TYPE, |cx, id, json| {
            orechid::decode(cx, orechid::OreKind::Orechid, id, json)
        });
        ore.extend(load(cx, orechid::IGNEM_TYPE, |cx, id, json| {
            orechid::decode(cx, orechid::OreKind::OrechidIgnem, id, json)
        }));
        ore.extend(load(cx, orechid::MARIMORPHOSIS_TYPE, |cx, id, json| {
            orechid::decode(cx, orechid::OreKind::Marimorphosis, id, json)
        }));
        publish(&ORECHID, ore);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A file from the upstream jar (`BOTANIA_JAR`, else `~/.cache/botania-sunrise/`), as `tools/import_assets.py` finds it.
    pub(crate) fn jar_file(path: &str) -> String {
        let jar = std::env::var("BOTANIA_JAR").unwrap_or_else(|_| {
            let home = std::env::var("HOME").expect("HOME");
            format!("{home}/.cache/botania-sunrise/Botania-1.20.1-456-FORGE.jar")
        });
        let out = std::process::Command::new("unzip")
            .args(["-p", &jar, path])
            .output()
            .expect("unzip runs");
        assert!(
            out.status.success() && !out.stdout.is_empty(),
            "{path} in {jar}"
        );
        String::from_utf8(out.stdout).expect("utf-8")
    }

    pub(crate) fn jar_json(path: &str) -> Value {
        mod_api::serde_json::from_str(&jar_file(path)).expect("json")
    }

    /// The jar's recipe files under `data/botania/recipes/<dir>/`.
    pub(crate) fn jar_recipes(dir: &str) -> Vec<(String, Value)> {
        let jar = std::env::var("BOTANIA_JAR").unwrap_or_else(|_| {
            let home = std::env::var("HOME").expect("HOME");
            format!("{home}/.cache/botania-sunrise/Botania-1.20.1-456-FORGE.jar")
        });
        let out = std::process::Command::new("unzip")
            .args(["-Z1", &jar])
            .output()
            .expect("unzip runs");
        let prefix = format!("data/botania/recipes/{dir}/");
        String::from_utf8(out.stdout)
            .expect("utf-8")
            .lines()
            .filter(|name| name.starts_with(&prefix) && name.ends_with(".json"))
            .map(|name| (name.to_owned(), jar_json(name)))
            .collect()
    }

    #[test]
    fn greedy_takes_the_first_remaining_input_per_slot() {
        let white = |slot: &&str| *slot == "white";
        let any = |_: &&str| true;
        let inputs: [&dyn Fn(&&str) -> bool; 2] = [&any, &white];
        let accepts = |input: &&dyn Fn(&&str) -> bool, slot: &&str| input(slot);
        assert!(match_greedy(&inputs, &["red", "white"], accepts));
        // The wildcard is taken by the first slot, so a second non-white slot fails: upstream's greedy order.
        assert!(!match_greedy(&inputs, &["white", "red"], accepts));
        assert!(!match_greedy(&inputs, &["white"], accepts));
        assert!(!match_greedy(
            &inputs,
            &["white", "white", "white"],
            accepts
        ));
    }

    #[test]
    fn greedy_matches_scenarios_f_and_g() {
        let recipe = jar_json("data/botania/recipes/petal_apothecary/pure_daisy.json");
        let raw = apothecary::Raw::parse(&recipe).expect("parses");
        let accepts = |input: &Value, slot: &&str| input.as_str() == Some(*slot);
        let petal = "#botania:petals/white";
        assert!(match_greedy(&raw.inputs, &[petal; 4], accepts));
        assert!(!match_greedy(&raw.inputs, &[petal; 3], accepts));
        assert!(!match_greedy(&raw.inputs, &[petal; 5], accepts));
    }

    #[test]
    fn ingredients_and_results_take_26_3_spelling() {
        let json = |text: &str| -> Value { mod_api::serde_json::from_str(text).expect("json") };
        assert_eq!(
            respell_ingredient(&json(r#"{"item":"minecraft:diamond"}"#)),
            Ok(json(r#""minecraft:diamond""#))
        );
        assert_eq!(
            respell_ingredient(&json(r#"{"tag":"botania:petals"}"#)),
            Ok(json(r##""#botania:petals""##))
        );
        assert_eq!(
            respell_ingredient(&json(r#"[{"item":"a:b"},"c:d"]"#)),
            Ok(json(r#"["a:b","c:d"]"#))
        );
        assert!(respell_ingredient(&json(r#"[{"tag":"a:b"}]"#)).is_err());
        assert!(respell_ingredient(&json(r#"{"item":"a:b","nbt":"{}"}"#)).is_err());
        assert_eq!(
            respell_result(&json(r#"{"item":"botania:mana_powder"}"#)),
            Ok(json(r#"{"id":"botania:mana_powder","count":1}"#))
        );
        assert_eq!(
            respell_result(&json(r#"{"id":"a:b","count":3}"#)),
            Ok(json(r#"{"id":"a:b","count":3}"#))
        );
        assert!(respell_result(&json(r#"{"item":"a:b","nbt":{}}"#)).is_err());
        assert!(respell_result(&json(r#"{"item":"a:b","count":100}"#)).is_err());
    }

    #[test]
    fn state_ingredients_take_block_and_tag() {
        let json = |text: &str| -> Value { mod_api::serde_json::from_str(text).expect("json") };
        assert_eq!(
            RawState::parse(&json(r#"{"type":"block","block":"minecraft:stone"}"#)),
            Ok(RawState::Block("minecraft:stone".into()))
        );
        assert_eq!(
            RawState::parse(&json(r#"{"type":"tag","tag":"minecraft:logs"}"#)),
            Ok(RawState::Tag("minecraft:logs".into()))
        );
        assert!(RawState::parse(&json(r#"{"type":"blocks","blocks":[]}"#)).is_err());
    }

    #[test]
    fn item_flags_save_under_upstream_keys() {
        let flags = ItemFlags {
            apothecary_spawned: true,
            infusion_spawned: false,
            runic_altar_spawned: true,
            elven_portal_spawned: true,
        };
        let nbt = flags.fields();
        assert!(read_bool(&nbt, "ApothecarySpawned", false));
        assert!(!read_bool(&nbt, "ManaInfusionSpawned", true));
        assert!(read_bool(&nbt, "runicAltarSpawned", false));
        assert!(read_bool(&nbt, "ElvenPortalSpawned", false));
        assert_eq!(ItemFlags::read(&nbt), flags);
        assert_eq!(ItemFlags::read(&Compound::new()), ItemFlags::default());
    }

    #[test]
    fn every_machine_serializer_validates_with_its_own_check() {
        for (name, kind, _) in SERIALIZERS {
            assert!(
                name.starts_with("botania:") && RECIPE_TYPES.contains(&kind),
                "{name}"
            );
        }
        assert!(RECIPE_TYPES.contains(&terra_plate::TYPE));
        assert!(terra_plate().is_empty());
        assert!(RECIPE_TYPES.contains(&elven_trade::TYPE));
        assert!(RECIPE_TYPES.contains(&elven_trade::LEXICON_TYPE));
        assert!(elven_trade().is_empty());
        assert!(RECIPE_TYPES.contains(&orechid::TYPE));
        assert!(RECIPE_TYPES.contains(&orechid::IGNEM_TYPE));
        assert!(RECIPE_TYPES.contains(&orechid::MARIMORPHOSIS_TYPE));
        assert!(orechid().is_empty());
    }
}
