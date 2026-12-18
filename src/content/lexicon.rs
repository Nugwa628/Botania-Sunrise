//! The Lexica Botania (`LexicaBotaniaItem`) and its built-in book screen (s4.md §4, D1 simple; lane s4-lexicon).
//!
//! The book's categories, entries and recipe copies are assets under `assets/<ns>/lexicon/` (content/*-lexicon.toml),
//! read by a client reload listener into [`Book`]. The screen is a mod screen drawn on `textures/gui/lexicon.png` as a
//! two-page spread: [`frame`] lays the current [`View`] out into draw commands and click targets, and [`Nav`] moves
//! between views.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, RwLock};
use std::time::Instant;

use mod_api::serde_json::{self, Map, Value};
use mod_api::{
    AddClientReloadListenersEvent, ClientHost, ClientReloadContext, ClientReloadListener,
    ClientReloadListenerContext, Component, ComponentType, ComponentTypesEvent, FileToIdConverter,
    Flow, GuiBlitRegion, GuiCanvas, GuiDrawError, HostSide, Identifier, InteractionResult, ItemKey,
    ItemModelPropertyEvent, ItemPart, ItemStack, Registrar, RegistrationContext,
    ReloadResourceError, ScreenClosingEvent, ScreenInitPostEvent, ScreenKeyPressedPreEvent,
    ScreenMouseButtonPressedPreEvent, ScreenMouseScrolledPreEvent, ScreenRenderPostEvent,
    SoundPlay, SoundSource, Tag, TagMembers, Text, UseItemEvent,
};

use mod_api::client::hud_layout::PoseOp;

use crate::mana::hud::{MANA_HUD, bar_fill};
use crate::module::BotaniaModule;
use crate::recipes::core::{RawState, respell_ingredient, respell_result};

/// `botania:lexicon`.
pub const ID: &str = "botania:lexicon";
/// `botania:elven_unlock` boolean component marking an elven Lexica Botania (s8.md §8).
pub const ELVEN_UNLOCK: &str = "botania:elven_unlock";
/// The `lexicon` item model's `botania:elven` predicate, true on an elven Lexica Botania.
pub const ELVEN_PROPERTY: &str = "botania:elven";

/// Codec for `botania:elven_unlock` on `botania:lexicon` stacks.
pub struct ElvenUnlockComponent;

impl Component for ElvenUnlockComponent {
    type Value = bool;

    fn id(&self) -> &str {
        ELVEN_UNLOCK
    }

    fn decode(&self, value: &Tag) -> Option<bool> {
        crate::state::whole_number(value).map(|v| v != 0)
    }

    fn encode(&self, value: bool) -> Tag {
        Tag::Byte(i8::from(value))
    }
}
const MOD_ID: &str = "botania";
const OPEN_SOUND: &str = "botania:lexicon_open";
const PAGE_SOUND: &str = "botania:lexicon_page";
const TEXTURE: &str = "botania:textures/gui/lexicon.png";
const TITLE: &str = "item.botania.lexicon";
const LANDING: &str = "botania.landing";
const INDEX: &str = "botania.lexicon.index";
const INDEX_DESCRIPTION: &str = "botania.lexicon.index.description";
const MANA_USAGE: &str = "botaniamisc.manaUsage";
const MANA_RATIO: &str = "botaniamisc.ratio";
const DROP: &str = "botaniamisc.drop";

/// One page of `lexicon.png` (`[0, 0, 146, 180]`); the spread is a mirrored copy and the page side by side.
const PAGE_W: f32 = 146.0;
const PAGE_H: f32 = 180.0;
/// Patchouli's page box (`GuiBook.PAGE_WIDTH`/`PAGE_HEIGHT`), inset from the page's outer edge and top.
const INSET_X: f32 = 14.0;
const INSET_Y: f32 = 14.0;
const TEXT_W: f32 = 116.0;
const TEXT_BOTTOM: f32 = 156.0;
/// `GuiBook.TEXT_LINE_HEIGHT`: the font's 9-px line.
const LINE_H: f32 = 9.0;
/// Where `PageText` starts its text: under the entry title and separator, under a page title, else 4 px up.
const TEXT_TOP_ENTRY: f32 = 22.0;
const TEXT_TOP_TITLED: f32 = 12.0;
const TEXT_TOP_PLAIN: f32 = -4.0;
const ROW_H: f32 = 11.0;
/// Category and index rows that fit one page.
const ROWS: usize = (TEXT_BOTTOM / ROW_H) as usize;
const WHITE: u32 = 0xFFFF_FFFF;
const TEXT_ARGB: u32 = 0xFF00_0000;
/// The arrows on `lexicon.png` (old `GuiButtonPage`/`GuiButtonBack`): `[u, v]` normal and hovered, and size.
const NEXT_UV: [[f32; 2]; 2] = [[0.0, 180.0], [18.0, 180.0]];
const PREV_UV: [[f32; 2]; 2] = [[0.0, 190.0], [18.0, 190.0]];
const BACK_UV: [[f32; 2]; 2] = [[36.0, 189.0], [36.0, 180.0]];
const ARROW_SIZE: [f32; 2] = [18.0, 10.0];
const BACK_SIZE: [f32; 2] = [18.0, 9.0];
/// `PageDoubleRecipe`: recipe offset (`getY`), height (`getRecipeHeight`), title height, and text gap above its end.
const GRID_TOP: f32 = 4.0;
const GRID_H: f32 = 78.0;
const GRID_TITLE_H: f32 = 10.0;
const GRID_TEXT_GAP: f32 = 9.0;
/// The petal ring: the reagent's offset below the block top, and the petals' radius.
const RING_CENTRE_Y: f32 = 52.0;
const RING_R: f32 = 30.0;
/// Botania's `runic_altar` template: its height down to the text, ring overlay, and ring origin and radius.
const ALTAR_H: f32 = 134.0;
const ALTAR_OVERLAY: &str = "botania:textures/gui/petal_overlay.png";
const ALTAR_RING: [f32; 2] = [49.0, 53.0];
const ALTAR_RING_R: f32 = 32.0;
/// Botania's `mana_infusion` template: its height down to the text, and its drop-in and take-out arrows.
const INFUSION_H: f32 = 130.0;
const INFUSION_OVERLAY: &str = "botania:textures/gui/mana_infusion_overlay.png";
/// Botania's `terrasteel` template: the arrow, the input slots, and `TerraPlateComponent`'s blocks back to front.
const TERRA_OVERLAY: &str = "botania:textures/gui/terrasteel_overlay.png";
const TERRA_SLOTS: [[f32; 2]; 10] = [
    [50.0, 54.0],
    [31.0, 60.0],
    [69.0, 60.0],
    [12.0, 70.0],
    [88.0, 70.0],
    [12.0, 88.0],
    [88.0, 88.0],
    [30.0, 98.0],
    [70.0, 98.0],
    [50.0, 105.0],
];
const TERRA_PLATFORM_AT: [f32; 2] = [36.0, 72.0];
const TERRA_PLATFORM: [(&str, [f32; 2]); 10] = [
    ("botania:livingrock", [13.0, 1.0]),
    ("minecraft:lapis_block", [20.0, 4.0]),
    ("minecraft:lapis_block", [7.0, 4.0]),
    ("botania:livingrock", [13.0, 8.0]),
    ("botania:livingrock", [27.0, 8.0]),
    ("botania:livingrock", [0.0, 8.0]),
    ("minecraft:lapis_block", [7.0, 12.0]),
    ("minecraft:lapis_block", [20.0, 12.0]),
    ("botania:livingrock", [14.0, 15.0]),
    ("botania:terra_plate", [13.0, 0.0]),
];
/// Botania's `elven_trade` template: its height down to the text, overlay, swirl, input slots and output slots.
const ELVEN_H: f32 = 110.0;
const ELVEN_OVERLAY: &str = "botania:textures/gui/elven_trade_overlay.png";
const ELVEN_SWIRL: &str = "botania:textures/block/alfheim_portal_swirl.png";
const ELVEN_INPUTS: [[f32; 2]; 4] = [[30.0, 14.0], [50.0, 14.0], [70.0, 14.0], [90.0, 14.0]];
const ELVEN_OUTPUTS: [[f32; 2]; 4] = [[78.0, 54.0], [98.0, 54.0], [78.0, 74.0], [98.0, 74.0]];
/// Botania's `lore_page` template: the paper's offset from the page origin, its size and its region of the 256-px texture.
const LORE_AT: [f32; 2] = [-5.0, -10.0];
const LORE_SIZE: [f32; 2] = [123.0, 163.0];
const LORE_UV: [f32; 2] = [13.0, 9.0];
/// `ManaComponent`'s height: the label, the bar and the zoom ratio.
const MANA_USAGE_H: f32 = 24.0;
/// `ManaComponent`: the bar holds a full pool, a tenth of one until hovered, drawn blue at 3/4 alpha.
const MANA_BAR_FULL: i32 = 1_000_000;
const MANA_BAR_ZOOM: i32 = 10;
const MANA_BAR_ARGB: u32 = 0xBF00_00FF;
const MANA_FRAME_ARGB: u32 = 0xBFFF_FFFF;
/// Patchouli's `crafting.png` lines: a 1-px core over a 3-px halo, and the arrow.
const GRID_CORE_ARGB: u32 = 0x6033_3330;
const GRID_HALO_ARGB: u32 = 0x1030_3030;
const GRID_ARROW_ARGB: u32 = 0xFF33_3230;

// --- Book data -------------------------------------------------------------------------------------------------

/// One choice of an ingredient: an item id or an item tag id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Item(String),
    Tag(String),
}

/// A recipe as the book draws it, from the jar's recipe JSON.
#[derive(Clone, Debug, PartialEq)]
pub enum Recipe {
    /// Crafting: a 3-wide grid read row by row (shapeless fills it in order).
    Grid {
        cells: Vec<Option<Vec<Choice>>>,
        output: (String, u32),
    },
    Apothecary {
        inputs: Vec<Vec<Choice>>,
        reagent: Vec<Choice>,
        output: (String, u32),
    },
    Infusion {
        input: Vec<Choice>,
        /// The block that must sit under the pool.
        catalyst: Option<String>,
        mana: u32,
        output: (String, u32),
    },
    RunicAltar {
        inputs: Vec<Vec<Choice>>,
        mana: u32,
        output: (String, u32),
    },
    TerraPlate {
        inputs: Vec<Vec<Choice>>,
        mana: u32,
        output: (String, u32),
    },
    ElvenTrade {
        inputs: Vec<Vec<Choice>>,
        outputs: Vec<(String, u32)>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageKind {
    Text,
    Image(Vec<String>),
    /// Every recipe stacked (`crafting`, its `recipe` and `recipe2`).
    Crafting(Vec<String>),
    /// One recipe at a time, cycling each second (`botania:crafting_multi`).
    CraftingMulti(Vec<String>),
    Apothecary(Vec<String>),
    /// One recipe at a time, cycling each second, as are `TerraPlate`'s.
    Infusion(Vec<String>),
    RunicAltar(Vec<String>),
    TerraPlate(Vec<String>),
    ElvenTrade(Vec<String>),
    /// `botania:lore_page`: a sheet of paper under the page's text.
    Lore(Paper),
}

/// Which backdrop a lore page draws, from the template's `left_side`, `right_side` and `elven_garde` guards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paper {
    Left,
    Right,
    ElvenGarde,
}

impl Paper {
    fn texture(self) -> &'static str {
        match self {
            Self::Left => "botania:textures/gui/paper_left.png",
            Self::Right => "botania:textures/gui/paper.png",
            Self::ElvenGarde => "botania:textures/gui/entries/elven_garde_left.png",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub kind: PageKind,
    pub title: Option<String>,
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// `basics/welcome`: the path under `lexicon/entries/`, which `$(l:…)` links name.
    pub id: String,
    pub category: String,
    pub name: String,
    pub icon: Option<String>,
    pub priority: bool,
    pub sortnum: i32,
    pub pages: Vec<Page>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Category {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
    pub sortnum: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    /// Sorted by `sortnum`, then id.
    pub categories: Vec<Category>,
    pub entries: Vec<Entry>,
    /// By recipe id (`botania:mana_pool`).
    pub recipes: HashMap<String, Recipe>,
}

fn str_field(object: &Map<String, Value>, field: &str) -> Result<String, String> {
    object
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("missing string `{field}`"))
}

fn opt_str(object: &Map<String, Value>, field: &str) -> Option<String> {
    object.get(field).and_then(Value::as_str).map(str::to_owned)
}

fn sortnum(object: &Map<String, Value>) -> i32 {
    object
        .get("sortnum")
        .and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok())
        .unwrap_or(0)
}

fn strings(object: &Map<String, Value>, field: &str) -> Result<Vec<String>, String> {
    object
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("missing array `{field}`"))?
        .iter()
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .ok_or(format!("`{field}` holds a non-string"))
        })
        .collect()
}

fn ingredient(json: &Value) -> Result<Vec<Choice>, String> {
    match respell_ingredient(json)? {
        Value::String(s) => Ok(vec![match s.strip_prefix('#') {
            Some(tag) => Choice::Tag(tag.to_owned()),
            None => Choice::Item(s),
        }]),
        Value::Array(ids) => Ok(ids
            .iter()
            .filter_map(Value::as_str)
            .map(|id| Choice::Item(id.to_owned()))
            .collect()),
        other => Err(format!("ingredient {other}")),
    }
}

fn output(json: &Value) -> Result<(String, u32), String> {
    let out = respell_result(json)?;
    let id = out["id"].as_str().ok_or("result has no id")?.to_owned();
    let count = out["count"]
        .as_u64()
        .and_then(|c| u32::try_from(c).ok())
        .unwrap_or(1);
    Ok((id, count))
}

fn ingredient_list(object: &Map<String, Value>) -> Result<Vec<Vec<Choice>>, String> {
    object
        .get("ingredients")
        .and_then(Value::as_array)
        .ok_or("missing array `ingredients`")?
        .iter()
        .map(ingredient)
        .collect()
}

fn catalyst(object: &Map<String, Value>) -> Result<Option<String>, String> {
    match object.get("catalyst").map(RawState::parse).transpose()? {
        None => Ok(None),
        Some(RawState::Block(id)) => Ok(Some(id)),
        Some(RawState::Tag(tag)) => Err(format!("the book cannot draw the catalyst tag {tag}")),
    }
}

fn mana_cost(object: &Map<String, Value>) -> Result<u32, String> {
    let mana = object
        .get("mana")
        .and_then(Value::as_u64)
        .ok_or("missing `mana`")?;
    u32::try_from(mana).map_err(|_| "`mana` too large".into())
}

/// A 3 × 3 grid read row by row; `None` is an empty slot.
type Cells = Vec<Option<Vec<Choice>>>;

fn shaped_cells(object: &Map<String, Value>) -> Result<Cells, String> {
    let rows = object
        .get("pattern")
        .and_then(Value::as_array)
        .ok_or("missing array `pattern`")?;
    let key = object
        .get("key")
        .and_then(Value::as_object)
        .ok_or("missing `key`")?;
    if rows.len() > 3 {
        return Err("pattern taller than 3".into());
    }
    let mut cells = vec![None; 9];
    for (y, row) in rows.iter().enumerate() {
        let row = row.as_str().ok_or("pattern row is not a string")?;
        if row.chars().count() > 3 {
            return Err("pattern wider than 3".into());
        }
        for (x, symbol) in row.chars().enumerate() {
            if symbol != ' ' {
                let json = key
                    .get(&symbol.to_string())
                    .ok_or(format!("no key `{symbol}`"))?;
                cells[y * 3 + x] = Some(ingredient(json)?);
            }
        }
    }
    Ok(cells)
}

fn shapeless_cells(object: &Map<String, Value>) -> Result<Cells, String> {
    let mut cells: Cells = ingredient_list(object)?.into_iter().map(Some).collect();
    if cells.len() > 9 {
        return Err("more than 9 ingredients".into());
    }
    cells.resize(9, None);
    Ok(cells)
}

impl Recipe {
    /// A jar recipe; a Garden of Glass alternation reads its `base`, as the port loads it.
    pub fn parse(json: &Value) -> Result<Self, String> {
        let mut object = json.as_object().ok_or("recipe is not an object")?;
        if let Some(base) = object.get("base").and_then(Value::as_object) {
            object = base;
        }
        let out = |field: &str| {
            output(
                object
                    .get(field)
                    .ok_or_else(|| format!("missing `{field}`"))?,
            )
        };
        let grid = |cells| {
            Ok(Self::Grid {
                cells,
                output: out("result")?,
            })
        };
        match str_field(object, "type")?.as_str() {
            "minecraft:crafting_shaped"
            | "botania:mana_upgrade"
            | "botania:armor_upgrade"
            | "botania:twig_wand" => grid(shaped_cells(object)?),
            "minecraft:crafting_shapeless" | "botania:mana_upgrade_shapeless" => {
                grid(shapeless_cells(object)?)
            }
            "botania:petal_apothecary" => Ok(Self::Apothecary {
                inputs: ingredient_list(object)?,
                reagent: ingredient(object.get("reagent").ok_or("missing `reagent`")?)?,
                output: out("output")?,
            }),
            "botania:mana_infusion" => Ok(Self::Infusion {
                input: ingredient(object.get("input").ok_or("missing `input`")?)?,
                catalyst: catalyst(object)?,
                mana: mana_cost(object)?,
                output: out("output")?,
            }),
            "botania:runic_altar" | "botania:runic_altar_head" => Ok(Self::RunicAltar {
                inputs: ingredient_list(object)?,
                mana: mana_cost(object)?,
                output: out("output")?,
            }),
            "botania:terra_plate" => {
                let inputs = ingredient_list(object)?;
                if inputs.len() > TERRA_SLOTS.len() {
                    return Err(format!("more than {} ingredients", TERRA_SLOTS.len()));
                }
                Ok(Self::TerraPlate {
                    inputs,
                    mana: mana_cost(object)?,
                    output: out("result")?,
                })
            }
            "botania:elven_trade" => {
                let inputs = ingredient_list(object)?;
                let outputs = object
                    .get("output")
                    .and_then(Value::as_array)
                    .ok_or("missing array `output`")?
                    .iter()
                    .map(output)
                    .collect::<Result<Vec<_>, _>>()?;
                for (what, len, slots) in [
                    ("ingredients", inputs.len(), ELVEN_INPUTS.len()),
                    ("outputs", outputs.len(), ELVEN_OUTPUTS.len()),
                ] {
                    if len > slots {
                        return Err(format!("more than {slots} {what}"));
                    }
                }
                Ok(Self::ElvenTrade { inputs, outputs })
            }
            other => Err(format!("the book cannot draw recipe type `{other}`")),
        }
    }
}

/// The lore page's backdrop: the one guard (`left_side`, `right_side`, `elven_garde`) the page defines.
fn paper(object: &Map<String, Value>) -> Result<Paper, String> {
    let mut found = [
        ("left_side", Paper::Left),
        ("right_side", Paper::Right),
        ("elven_garde", Paper::ElvenGarde),
    ]
    .into_iter()
    .filter(|(key, _)| object.contains_key(*key))
    .map(|(_, paper)| paper);
    match (found.next(), found.next()) {
        (Some(paper), None) => Ok(paper),
        (None, _) => Err("a lore page needs `left_side`, `right_side` or `elven_garde`".into()),
        _ => Err("a lore page takes one of `left_side`, `right_side` and `elven_garde`".into()),
    }
}

impl Page {
    fn parse(json: &Value) -> Result<Self, String> {
        let object = json.as_object().ok_or("page is not an object")?;
        let recipes = || strings(object, "recipes");
        let kind = match str_field(object, "type")?.as_str() {
            "text" => PageKind::Text,
            "image" => PageKind::Image(strings(object, "images")?),
            "crafting" => PageKind::Crafting(recipes()?),
            "crafting_multi" => PageKind::CraftingMulti(recipes()?),
            "petal_apothecary" => PageKind::Apothecary(recipes()?),
            "mana_infusion" => PageKind::Infusion(recipes()?),
            "runic_altar" => PageKind::RunicAltar(recipes()?),
            "terra_plate" => PageKind::TerraPlate(recipes()?),
            "elven_trade" => PageKind::ElvenTrade(recipes()?),
            "lore_page" => PageKind::Lore(paper(object)?),
            other => return Err(format!("unknown page type `{other}`")),
        };
        Ok(Self {
            kind,
            title: opt_str(object, "title"),
            text: opt_str(object, "text"),
        })
    }
}

impl Book {
    /// Build the book from `lexicon/` files: `(namespace, path without .json, bytes)`. Paths are
    /// `categories/<id>`, `entries/<category>/<name>` and `recipes/<recipe path>`. A file that does not parse is
    /// skipped and reported, as vanilla's JSON listeners skip one; so is an entry of an unknown category.
    pub fn load<'a>(
        files: impl IntoIterator<Item = (&'a str, &'a str, &'a [u8])>,
    ) -> (Self, Vec<String>) {
        let mut book = Self::default();
        let mut errors = Vec::new();
        for (namespace, path, bytes) in files {
            let result = serde_json::from_slice::<Value>(bytes)
                .map_err(|e| e.to_string())
                .and_then(|json| book.add(namespace, path, &json));
            if let Err(e) = result {
                errors.push(format!("{namespace}:lexicon/{path}.json: {e}"));
            }
        }
        book.categories
            .sort_by(|a, b| (a.sortnum, &a.id).cmp(&(b.sortnum, &b.id)));
        let known = |id: &str| book.categories.iter().any(|c| c.id == id);
        let (kept, orphans): (Vec<_>, Vec<_>) = std::mem::take(&mut book.entries)
            .into_iter()
            .partition(|e| known(&e.category));
        errors.extend(
            orphans
                .iter()
                .map(|e| format!("entry {} names no category {}", e.id, e.category)),
        );
        book.entries = kept;
        book.entries.sort_by(|a, b| a.id.cmp(&b.id));
        (book, errors)
    }

    fn add(&mut self, namespace: &str, path: &str, json: &Value) -> Result<(), String> {
        if let Some(id) = path.strip_prefix("recipes/") {
            self.recipes
                .insert(format!("{namespace}:{id}"), Recipe::parse(json)?);
        } else if let Some(id) = path.strip_prefix("categories/") {
            let object = json.as_object().ok_or("category is not an object")?;
            self.categories.push(Category {
                id: id.to_owned(),
                name: str_field(object, "name")?,
                description: str_field(object, "description")?,
                icon: opt_str(object, "icon"),
                sortnum: sortnum(object),
            });
        } else if let Some(id) = path.strip_prefix("entries/") {
            let object = json.as_object().ok_or("entry is not an object")?;
            let pages = object
                .get("pages")
                .and_then(Value::as_array)
                .ok_or("missing array `pages`")?;
            self.entries.push(Entry {
                id: id.to_owned(),
                category: str_field(object, "category")?,
                name: str_field(object, "name")?,
                icon: opt_str(object, "icon"),
                priority: object
                    .get("priority")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                sortnum: sortnum(object),
                pages: pages.iter().map(Page::parse).collect::<Result<_, _>>()?,
            });
        } else {
            return Err("not under categories/, entries/ or recipes/".into());
        }
        Ok(())
    }

    fn entry_index(&self, id: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.id == id)
    }

    /// A category's entries as Patchouli lists them: priority first, then `sortnum`, then the translated name.
    /// `None` is the Entry Index: every entry, by translated name.
    pub fn listed(&self, category: Option<usize>, name: &dyn Fn(&str) -> String) -> Vec<usize> {
        let mut list: Vec<usize> = (0..self.entries.len())
            .filter(|&i| category.is_none_or(|c| self.categories[c].id == self.entries[i].category))
            .collect();
        let key = |i: &usize| {
            let e = &self.entries[*i];
            let order = if category.is_some() {
                (!e.priority, e.sortnum)
            } else {
                (false, 0)
            };
            (order, name(&e.name))
        };
        list.sort_by_cached_key(key);
        list
    }
}

// --- Patchouli text markup -------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// A legacy colour code `0`–`f`; `None` is the book's black.
    pub color: Option<char>,
    pub italic: bool,
}

/// One run of text in one style; `link` is the entry a `$(l:…)` names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub style: Style,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Word(Run),
    Space,
    Break,
}

/// Patchouli markup (s4.md §4.3): `$(p)`/`$(br2)` blank line, `$(br)` newline, `$(0)`–`$(f)` colour, `$(item)`
/// and `$(thing)` the book's macros (`$(1)`, `$(4)`), `$()` reset, `$(o)` italic, `$(l:…)`…`$(/l)` link; any
/// other `$(…)` is dropped.
fn tokenize(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut style = Style::default();
    let mut link: Option<String> = None;
    let mut word = String::new();
    let flush =
        |word: &mut String, tokens: &mut Vec<Token>, style: Style, link: &Option<String>| {
            if !word.is_empty() {
                tokens.push(Token::Word(Run {
                    text: std::mem::take(word),
                    style,
                    link: link.clone(),
                }));
            }
        };
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some(tag) = rest.strip_prefix("$(").and_then(|r| r.split_once(')')) {
            flush(&mut word, &mut tokens, style, &link);
            rest = tag.1;
            match tag.0 {
                "p" | "br2" => tokens.extend([Token::Break, Token::Break]),
                "br" => tokens.push(Token::Break),
                "" => style = Style::default(),
                "o" => style.italic = true,
                "item" => style.color = Some('1'),
                "thing" => style.color = Some('4'),
                "/l" => link = None,
                code if code.len() == 1 && code.chars().all(|c| c.is_ascii_hexdigit()) => {
                    style.color = code.chars().next().map(|c| c.to_ascii_lowercase());
                }
                code => {
                    if let Some(target) = code.strip_prefix("l:") {
                        link = Some(target.to_owned());
                    }
                }
            }
            continue;
        }
        rest = &rest[c.len_utf8()..];
        if c == ' ' {
            flush(&mut word, &mut tokens, style, &link);
            tokens.push(Token::Space);
        } else if c == '\n' {
            flush(&mut word, &mut tokens, style, &link);
            tokens.push(Token::Break);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut tokens, style, &link);
    tokens
}

/// Word-wrap marked-up `text` into lines of runs no wider than `width`, measuring plain text with `measure`.
/// Runs with no space between them stay together; a word wider than a line gets a line of its own.
pub fn wrap(text: &str, width: f32, measure: &dyn Fn(&str) -> f32) -> Vec<Vec<Run>> {
    layout(text, width, measure).0
}

/// [`wrap`], and the narrowest line width that pushed a word onto the next line (`TextLayouter.smallestOverstep`).
fn layout(text: &str, width: f32, measure: &dyn Fn(&str) -> f32) -> (Vec<Vec<Run>>, Option<f32>) {
    let tokens = tokenize(text);
    let mut overstep: Option<f32> = None;
    let mut lines: Vec<Vec<Run>> = Vec::new();
    let mut line: Vec<Run> = Vec::new();
    let mut used = 0.0;
    let mut space = false;
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            Token::Break => {
                lines.push(std::mem::take(&mut line));
                used = 0.0;
                space = false;
                i += 1;
            }
            Token::Space => {
                space = !line.is_empty();
                i += 1;
            }
            Token::Word(_) => {
                let mut group = Vec::new();
                while let Some(Token::Word(run)) = tokens.get(i) {
                    group.push(run.clone());
                    i += 1;
                }
                let group_w: f32 = group.iter().map(|r| measure(&r.text)).sum();
                let gap = if space { measure(" ") } else { 0.0 };
                if !line.is_empty() && used + gap + group_w > width {
                    let wide = used + gap + group_w;
                    overstep = Some(overstep.map_or(wide, |o| o.min(wide)));
                    lines.push(std::mem::take(&mut line));
                    used = 0.0;
                } else if space {
                    let style = line.last().map(|r: &Run| r.style).unwrap_or_default();
                    line.push(Run {
                        text: " ".into(),
                        style,
                        link: None,
                    });
                    used += gap;
                }
                used += group_w;
                line.extend(group);
                space = false;
            }
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    (lines, overstep)
}

/// Patchouli's default `TextOverflowMode.RESIZE`: re-wrap wider until, drawn at the returned scale, it fits `room`.
fn fit(text: &str, room: f32, measure: &dyn Fn(&str) -> f32) -> (Vec<Vec<Run>>, f32) {
    let mut width = TEXT_W;
    loop {
        let (lines, overstep) = layout(text, width, measure);
        let height = lines.len() as f32 * LINE_H;
        let scale = TEXT_W / width;
        match overstep {
            Some(overstep) if room > 0.0 && height * scale > room => {
                width = 1.0 + overstep.min((TEXT_W * height / room).floor());
            }
            _ => return (lines, scale),
        }
    }
}

/// The legacy codes that start a run: reset, colour, then italic and an underline for a live link.
fn codes(style: Style, live_link: bool) -> String {
    let color = if live_link {
        '9'
    } else {
        style.color.unwrap_or('0')
    };
    let mut s = format!("§r§{color}");
    if style.italic {
        s.push_str("§o");
    }
    if live_link {
        s.push_str("§n");
    }
    s
}

// --- Navigation ------------------------------------------------------------------------------------------------

/// What the book shows; [`Nav::spread`] counts its two-page spreads from 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Landing,
    Index,
    Category(usize),
    Entry(usize),
}

/// The current view and spread, and the way back, as Patchouli's back button walks it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Nav {
    pub view: View,
    pub spread: usize,
    history: Vec<(View, usize)>,
}

impl Nav {
    /// Go to the first spread of `view`, remembering where from.
    pub fn open(&mut self, view: View) -> bool {
        if (view, 0) == (self.view, self.spread) {
            return false;
        }
        self.history.push((self.view, self.spread));
        (self.view, self.spread) = (view, 0);
        true
    }

    /// Back to the previous view, else up to the landing page. False on the landing page with no history.
    pub fn back(&mut self) -> bool {
        match self.history.pop() {
            Some(from) => (self.view, self.spread) = from,
            None if self.view != View::Landing => (self.view, self.spread) = (View::Landing, 0),
            None => return false,
        }
        true
    }

    /// Turn `delta` spreads within a view of `spreads` spreads; false at either end.
    pub fn turn(&mut self, delta: isize, spreads: usize) -> bool {
        match self
            .spread
            .checked_add_signed(delta)
            .filter(|&s| s < spreads)
        {
            Some(s) if s != self.spread => {
                self.spread = s;
                true
            }
            _ => false,
        }
    }
}

// --- Layout ----------------------------------------------------------------------------------------------------

/// An item to draw: named in the book's data, or a tag member the host resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    Id(String),
    Key(ItemKey),
}

/// A draw command, laid out before the canvas is lent (measuring needs the context, drawing borrows it).
#[derive(Clone, Debug, PartialEq)]
enum Cmd {
    Texture {
        id: String,
        dst: [f32; 4],
        region: ([f32; 2], [i32; 2], [i32; 2]),
        argb: u32,
    },
    Text {
        text: String,
        at: [f32; 2],
        scale: f32,
    },
    Item {
        item: Shown,
        at: [f32; 2],
        scale: f32,
        count: u32,
    },
    Fill {
        rect: [f32; 4],
        argb: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Open(View),
    Turn(isize),
    Back,
}

/// One page as laid out: its text lines, drawn at `scale` when Patchouli's resize shrank them to fit.
struct Sheet<'a> {
    page: &'a Page,
    first: bool,
    lines: Vec<Vec<Run>>,
    scale: f32,
}

/// An entry's pages, one sheet each: a page's text is fitted to the room under its header.
fn sheets<'a>(book: &Book, entry: &'a Entry, look: &dyn Look) -> Vec<Sheet<'a>> {
    let measure = |s: &str| look.width(s);
    entry
        .pages
        .iter()
        .enumerate()
        .map(|(n, page)| {
            let room = TEXT_BOTTOM - text_top(book, look, page, n == 0);
            let (lines, scale) = page
                .text
                .as_deref()
                .map(|key| fit(&look.tr(key), room, &measure))
                .unwrap_or((Vec::new(), 1.0));
            Sheet {
                page,
                first: n == 0,
                lines,
                scale,
            }
        })
        .collect()
}

/// Where a page's text starts, as Patchouli's pages place it.
fn text_top(book: &Book, look: &dyn Look, page: &Page, first: bool) -> f32 {
    let entry_title = if first { TEXT_TOP_ENTRY } else { 0.0 };
    match &page.kind {
        PageKind::Text if first => TEXT_TOP_ENTRY,
        PageKind::Text if page.title.is_some() => TEXT_TOP_TITLED,
        PageKind::Text | PageKind::Lore(_) => entry_title + TEXT_TOP_PLAIN,
        PageKind::Crafting(_) | PageKind::CraftingMulti(_) => {
            entry_title + header_height(book, look, page) - GRID_TEXT_GAP
        }
        _ => entry_title + header_height(book, look, page),
    }
}

fn recipe_height(recipe: &Recipe) -> f32 {
    match recipe {
        Recipe::Grid { .. } => GRID_H,
        Recipe::Apothecary { .. } => RING_CENTRE_Y + RING_R + 16.0 + 4.0,
        Recipe::Infusion { .. } => INFUSION_H,
        Recipe::RunicAltar { .. } => ALTAR_H,
        Recipe::TerraPlate { inputs, .. } => terra_mana_y(inputs.len()) + MANA_USAGE_H + 2.0,
        Recipe::ElvenTrade { .. } => ELVEN_H,
    }
}

/// The jar's page has no mana bar: it goes under the platform and the lowest input slot in use.
fn terra_mana_y(inputs: usize) -> f32 {
    let platform = TERRA_PLATFORM
        .iter()
        .map(|(_, at)| TERRA_PLATFORM_AT[1] + at[1]);
    let slots = TERRA_SLOTS.iter().take(inputs).map(|at| at[1]);
    platform.chain(slots).fold(0.0, f32::max) + 17.0
}

/// The recipes a page shows now (one at a time for the cycling kinds), each with the title it draws itself.
fn shown_recipes<'b>(book: &'b Book, look: &dyn Look, page: &Page) -> Vec<(&'b Recipe, String)> {
    let ids: &[String] = match &page.kind {
        PageKind::Text | PageKind::Image(_) | PageKind::Lore(_) => &[],
        PageKind::CraftingMulti(ids)
        | PageKind::Infusion(ids)
        | PageKind::TerraPlate(ids)
        | PageKind::ElvenTrade(ids) => {
            let at = look.tick() % ids.len().max(1);
            ids.get(at..=at).unwrap_or_default()
        }
        PageKind::Crafting(ids) | PageKind::Apothecary(ids) | PageKind::RunicAltar(ids) => ids,
    };
    let recipes: Vec<&Recipe> = ids.iter().filter_map(|id| book.recipes.get(id)).collect();
    let mut out: Vec<(&Recipe, String)> = Vec::new();
    for (i, recipe) in recipes.into_iter().enumerate() {
        let title = match (recipe, &page.title) {
            (Recipe::Grid { .. } | Recipe::RunicAltar { .. }, Some(title)) if i == 0 => {
                look.tr(title)
            }
            (Recipe::Grid { output, .. } | Recipe::RunicAltar { output, .. }, None) => {
                look.item_name(&output.0)
            }
            (Recipe::Infusion { .. }, Some(title)) => look.tr(title),
            // The processors head the page with its first recipe's (first) output, whichever recipe is showing.
            (Recipe::Infusion { .. }, None) | (Recipe::ElvenTrade { .. }, _) => {
                first_output_name(book, look, page)
            }
            _ => String::new(),
        };
        let repeated = out.first().is_some_and(|(_, first)| *first == title);
        out.push((recipe, if repeated { String::new() } else { title }));
    }
    out
}

fn first_output_name(book: &Book, look: &dyn Look, page: &Page) -> String {
    let (PageKind::Infusion(ids) | PageKind::ElvenTrade(ids)) = &page.kind else {
        return String::new();
    };
    match ids.first().and_then(|id| book.recipes.get(id)) {
        Some(Recipe::Infusion { output, .. }) => look.item_name(&output.0),
        Some(Recipe::ElvenTrade { outputs, .. }) => outputs
            .first()
            .map(|output| look.item_name(&output.0))
            .unwrap_or_default(),
        _ => String::new(),
    }
}

/// A recipe block's height: an untitled crafting grid gives its title's room back, as `PageDoubleRecipe` does.
fn block_height(recipe: &Recipe, title: &str) -> f32 {
    match recipe {
        Recipe::Grid { .. } if title.is_empty() => GRID_H - GRID_TITLE_H,
        _ => recipe_height(recipe),
    }
}

/// Whether the page draws its own title above its body; crafting, infusion and runic altar recipes title themselves.
fn page_titled(page: &Page) -> bool {
    page.title.is_some()
        && !matches!(
            page.kind,
            PageKind::Crafting(_)
                | PageKind::CraftingMulti(_)
                | PageKind::Infusion(_)
                | PageKind::RunicAltar(_)
                | PageKind::ElvenTrade(_)
        )
}

fn header_height(book: &Book, look: &dyn Look, page: &Page) -> f32 {
    let title = if page_titled(page) { 12.0 } else { 0.0 };
    let body: f32 = match &page.kind {
        PageKind::Text => 0.0,
        PageKind::Image(_) => 104.0,
        _ => shown_recipes(book, look, page)
            .iter()
            .map(|(recipe, title)| block_height(recipe, title))
            .sum(),
    };
    title + body
}

/// The host side of a frame: translation, text width, the clock, and the current choice of a tag.
pub trait Look {
    fn tr(&self, key: &str) -> String;
    fn width(&self, text: &str) -> f32;
    /// An item's name as its stack shows it (`ItemStack.getHoverName`).
    fn item_name(&self, id: &str) -> String;
    /// Whole seconds since the book opened, for cycling recipes and tag members.
    fn tick(&self) -> usize;
    /// The item to show for `choices` this second.
    fn pick(&self, choices: &[Choice]) -> Option<Shown>;
}

struct Frame {
    cmds: Vec<Cmd>,
    hits: Vec<([f32; 4], Action)>,
    spreads: usize,
    mouse: [f32; 2],
}

impl Frame {
    fn text(&mut self, text: String, at: [f32; 2]) {
        self.cmds.push(Cmd::Text {
            text,
            at,
            scale: 1.0,
        });
    }

    fn fill(&mut self, rect: [f32; 4], argb: u32) {
        self.cmds.push(Cmd::Fill { rect, argb });
    }

    fn item(&mut self, item: Option<Shown>, at: [f32; 2], count: u32) {
        if let Some(item) = item {
            self.cmds.push(Cmd::Item {
                item,
                at,
                scale: 1.0,
                count,
            });
        }
    }

    /// A header as `drawCenteredStringNoShadow` draws it, in the plain font, shrunk when wider than the page.
    fn centered(&mut self, look: &dyn Look, text: &str, x: f32, y: f32) {
        self.centered_in('0', look, text, x, y);
    }

    fn centered_in(&mut self, color: char, look: &dyn Look, text: &str, x: f32, y: f32) {
        let w = look.width(text);
        let scale = if w > TEXT_W { TEXT_W / w } else { 1.0 };
        self.cmds.push(Cmd::Text {
            text: format!("§r§{color}{text}"),
            at: [
                x + (TEXT_W - w * scale) / 2.0,
                y + (LINE_H - 1.0) * (1.0 - scale) / 2.0,
            ],
            scale,
        });
    }

    /// Lines of text from `at`, drawn and spaced at `scale`.
    fn lines(
        &mut self,
        book: &Book,
        lines: &[Vec<Run>],
        at: [f32; 2],
        scale: f32,
        look: &dyn Look,
    ) {
        let mut y = at[1];
        for line in lines {
            let mut cx = at[0];
            for run in line {
                let target = run.link.as_deref().and_then(|l| book.entry_index(l));
                let w = look.width(&run.text) * scale;
                if let Some(entry) = target {
                    self.hits
                        .push(([cx, y, w, LINE_H * scale], Action::Open(View::Entry(entry))));
                }
                self.cmds.push(Cmd::Text {
                    text: format!("{}{}", codes(run.style, target.is_some()), run.text),
                    at: [cx, y],
                    scale,
                });
                cx += w;
            }
            y += LINE_H * scale;
        }
    }

    fn row(
        &mut self,
        look: &dyn Look,
        icon: Option<&str>,
        name: &str,
        italic: bool,
        at: [f32; 2],
        action: Action,
    ) {
        if let Some(icon) = icon {
            self.cmds.push(Cmd::Item {
                item: Shown::Id(icon.to_owned()),
                at: [at[0], at[1] + 1.0],
                scale: 0.5,
                count: 1,
            });
        }
        let style = if italic { "§r§0§o" } else { "§r§0" };
        self.text(format!("{style}{name}"), [at[0] + 11.0, at[1] + 1.0]);
        let _ = look;
        self.hits.push(([at[0], at[1], TEXT_W, ROW_H], action));
    }

    /// A grid line of `crafting.png`: the 1-px core with a 1-px halo either side.
    fn grid_line(&mut self, at: [f32; 2], len: f32, vertical: bool) {
        let (halo, core) = if vertical {
            ([at[0] - 1.0, at[1], 3.0, len], [at[0], at[1], 1.0, len])
        } else {
            ([at[0], at[1] - 1.0, len, 3.0], [at[0], at[1], len, 1.0])
        };
        self.fill(halo, GRID_HALO_ARGB);
        self.fill(core, GRID_CORE_ARGB);
    }

    /// `PageCrafting.drawRecipe`: title, the 3 × 3 slot frame of `crafting.png`, its arrow and the result slot.
    fn grid(
        &mut self,
        look: &dyn Look,
        cells: &[Option<Vec<Choice>>],
        output: &(String, u32),
        title: &str,
        x: f32,
        y: f32,
    ) {
        let mut ry = y + GRID_TOP;
        if title.is_empty() {
            ry -= GRID_TITLE_H;
        } else {
            self.centered(look, title, x, ry - GRID_TITLE_H);
        }
        let rx = x + 9.0;
        for k in 0..4 {
            let step = k as f32 * 19.0;
            self.grid_line([rx + 1.0 + step, ry], 60.0, true);
            self.grid_line([rx, ry + 1.0 + step], 60.0, false);
        }
        for k in 0..2 {
            let step = k as f32 * 19.0;
            self.grid_line([rx + 77.0 + step, ry + 19.0], 22.0, true);
            self.grid_line([rx + 76.0, ry + 20.0 + step], 22.0, false);
        }
        for (row, width) in [1.0, 2.0, 3.0, 8.0, 9.0, 8.0, 3.0, 2.0, 1.0]
            .into_iter()
            .enumerate()
        {
            let left = if width > 3.0 { rx + 63.0 } else { rx + 67.0 };
            self.fill([left, ry + 25.0 + row as f32, width, 1.0], GRID_ARROW_ARGB);
        }
        for (i, cell) in cells.iter().enumerate() {
            let at = [
                rx + 3.0 + (i % 3) as f32 * 19.0,
                ry + 3.0 + (i / 3) as f32 * 19.0,
            ];
            self.item(cell.as_deref().and_then(|c| look.pick(c)), at, 1);
        }
        self.item(
            Some(Shown::Id(output.0.clone())),
            [rx + 79.0, ry + 22.0],
            output.1,
        );
    }

    /// `step` picks among an infusion input's alternatives.
    fn recipe(
        &mut self,
        look: &dyn Look,
        recipe: &Recipe,
        title: &str,
        step: usize,
        [x, y]: [f32; 2],
    ) {
        let cx = x + TEXT_W / 2.0;
        match recipe {
            Recipe::Grid { cells, output } => self.grid(look, cells, output, title, x, y),
            Recipe::Apothecary {
                inputs,
                reagent,
                output,
            } => {
                self.item(
                    Some(Shown::Id(output.0.clone())),
                    [cx - 8.0, y + 2.0],
                    output.1,
                );
                let centre = [cx - 8.0, y + RING_CENTRE_Y];
                self.item(look.pick(reagent), centre, 1);
                self.ring(look, inputs, centre, RING_R);
            }
            Recipe::Infusion {
                input,
                catalyst,
                mana,
                output,
            } => {
                self.cmds.push(Cmd::Texture {
                    id: INFUSION_OVERLAY.into(),
                    dst: [x + 1.0, y + 16.0, 116.0, 106.0],
                    region: ([17.0, 28.0], [116, 106], [256, 256]),
                    argb: WHITE,
                });
                self.centered(look, title, x, y - 1.0);
                self.text(format!("§r§8{}", look.tr(DROP)), [x + 27.0, y + 17.0]);
                // One alternative a turn, as `interweaveIngredients` shows every one across the page's cycle.
                let input = input.get(step % input.len().max(1));
                let input = input.and_then(|c| look.pick(std::slice::from_ref(c)));
                self.item(input, [x + 20.0, y + 41.0], 1);
                let catalyst = catalyst.clone().map(Shown::Id);
                self.item(catalyst, [x + 20.0, y + 65.0], 1);
                let pool = Shown::Id("botania:mana_pool".into());
                self.item(Some(pool), [x + 49.0, y + 41.0], 1);
                self.item(
                    Some(Shown::Id(output.0.clone())),
                    [x + 78.0, y + 41.0],
                    output.1,
                );
                self.mana_usage(look, *mana, x, y + 90.0);
            }
            Recipe::RunicAltar {
                inputs,
                mana,
                output,
            } => {
                self.cmds.push(Cmd::Texture {
                    id: ALTAR_OVERLAY.into(),
                    dst: [x, y + 8.0, 116.0, 106.0],
                    region: ([17.0, 8.0], [116, 106], [256, 256]),
                    argb: WHITE,
                });
                self.centered(look, title, x, y - 1.0);
                self.item(
                    Some(Shown::Id(output.0.clone())),
                    [x + 87.0, y + 18.0],
                    output.1,
                );
                let reagent = Shown::Id("botania:livingrock".into());
                self.item(Some(reagent), [x + 49.0, y + 43.0], 1);
                let altar = Shown::Id("botania:runic_altar".into());
                self.item(Some(altar), [x + 49.0, y + 63.0], 1);
                let ring = [x + ALTAR_RING[0], y + ALTAR_RING[1]];
                self.ring(look, inputs, ring, ALTAR_RING_R);
                self.mana_usage(look, *mana, x, y + 100.0);
            }
            Recipe::TerraPlate {
                inputs,
                mana,
                output,
            } => {
                self.cmds.push(Cmd::Texture {
                    id: TERRA_OVERLAY.into(),
                    dst: [x + 50.0, y + 22.0, 15.0, 29.0],
                    region: ([65.0, 48.0], [15, 29], [256, 256]),
                    argb: WHITE,
                });
                for (input, at) in inputs.iter().zip(TERRA_SLOTS) {
                    self.item(look.pick(input), [x + at[0], y + at[1]], 1);
                }
                self.item(
                    Some(Shown::Id(output.0.clone())),
                    [x + 50.0, y + 4.0],
                    output.1,
                );
                for (block, at) in TERRA_PLATFORM {
                    let at = [
                        x + TERRA_PLATFORM_AT[0] + at[0],
                        y + TERRA_PLATFORM_AT[1] + at[1],
                    ];
                    self.item(Some(Shown::Id(block.into())), at, 1);
                }
                self.mana_usage(look, *mana, x, y + terra_mana_y(inputs.len()));
            }
            Recipe::ElvenTrade { inputs, outputs } => {
                self.centered(look, title, x, y - 1.0);
                self.cmds.push(Cmd::Texture {
                    id: ELVEN_OVERLAY.into(),
                    dst: [x + 4.0, y + 18.0, 73.0, 77.0],
                    region: ([19.0, 18.0], [73, 77], [256, 256]),
                    argb: WHITE,
                });
                self.cmds.push(Cmd::Texture {
                    id: ELVEN_SWIRL.into(),
                    dst: [x + 7.0, y + 36.0, 48.0, 48.0],
                    region: ([0.0, 0.0], [48, 48], [48, 768]),
                    argb: WHITE,
                });
                for (input, at) in inputs.iter().zip(ELVEN_INPUTS) {
                    self.item(look.pick(input), [x + at[0], y + at[1]], 1);
                }
                for (output, at) in outputs.iter().zip(ELVEN_OUTPUTS) {
                    let item = Some(Shown::Id(output.0.clone()));
                    self.item(item, [x + at[0], y + at[1]], output.1);
                }
            }
        }
    }

    /// The inputs evenly round `centre`, the first straight above it.
    fn ring(&mut self, look: &dyn Look, inputs: &[Vec<Choice>], centre: [f32; 2], radius: f32) {
        let n = inputs.len().max(1) as f32;
        for (i, input) in inputs.iter().enumerate() {
            let angle = std::f32::consts::TAU * i as f32 / n - std::f32::consts::FRAC_PI_2;
            let at = [
                centre[0] + radius * angle.cos(),
                centre[1] + radius * angle.sin(),
            ];
            self.item(look.pick(input), at, 1);
        }
    }

    /// `ManaComponent`: "Mana Usage", `HUDHandler.renderManaBar`'s bar, and its zoom, which hovering takes off.
    fn mana_usage(&mut self, look: &dyn Look, mana: u32, x: f32, y: f32) {
        let bar = x + 7.0;
        let zoom = if contains([bar, y - 2.0, 102.0, 25.0], self.mouse) {
            1
        } else {
            MANA_BAR_ZOOM
        };
        self.centered_in('8', look, &look.tr(MANA_USAGE), x, y);
        let mana = i32::try_from(mana).unwrap_or(i32::MAX);
        let fill = bar_fill(mana, MANA_BAR_FULL / zoom).min(100);
        for (at, v, size, argb) in [
            ([bar, y + 10.0], 0.0, [102, 5], MANA_FRAME_ARGB),
            ([bar + 1.0, y + 11.0], 5.0, [100, 3], MANA_FRAME_ARGB),
            ([bar + 1.0, y + 11.0], 5.0, [fill, 3], MANA_BAR_ARGB),
        ] {
            self.cmds.push(Cmd::Texture {
                id: MANA_HUD.into(),
                dst: [at[0], at[1], size[0] as f32, size[1] as f32],
                region: ([0.0, v], size, [256, 256]),
                argb,
            });
        }
        let ratio = look.tr(MANA_RATIO).replace("%s", &zoom.to_string());
        self.centered_in('8', look, &ratio, x, y + 15.0);
    }

    /// A page's title, picture or recipes from `y`; page 0 of an entry drops a text page's title, as `PageText` does.
    fn header(
        &mut self,
        book: &Book,
        look: &dyn Look,
        page: &Page,
        first: bool,
        x: f32,
        mut y: f32,
    ) {
        let text_page = matches!(page.kind, PageKind::Text);
        if let Some(title) = page
            .title
            .as_ref()
            .filter(|_| page_titled(page) && !(first && text_page))
        {
            self.centered(look, &look.tr(title), x, y);
            y += 12.0;
        }
        if let PageKind::Lore(paper) = page.kind {
            self.cmds.push(Cmd::Texture {
                id: paper.texture().into(),
                dst: [x + LORE_AT[0], y + LORE_AT[1], LORE_SIZE[0], LORE_SIZE[1]],
                region: (LORE_UV, [123, 163], [256, 256]),
                argb: WHITE,
            });
        }
        if let PageKind::Image(images) = &page.kind
            && let Some(image) = images.get(look.tick() % images.len().max(1))
        {
            let dst = [x + (TEXT_W - 100.0) / 2.0, y, 100.0, 100.0];
            self.cmds.push(Cmd::Texture {
                id: image.clone(),
                dst,
                region: ([0.0, 0.0], [200, 200], [256, 256]),
                argb: WHITE,
            });
        }
        let step = match &page.kind {
            PageKind::Infusion(ids) => look.tick() / ids.len().max(1),
            _ => look.tick(),
        };
        for (recipe, title) in shown_recipes(book, look, page) {
            self.recipe(look, recipe, &title, step, [x, y]);
            y += block_height(recipe, &title);
        }
    }
}

/// Lay out `nav`'s view on a window `size` GUI pixels wide and high, with the pointer at `mouse`.
fn frame(book: &Book, nav: &Nav, look: &dyn Look, size: [f32; 2], mouse: [f32; 2]) -> Frame {
    let mut f = Frame {
        cmds: Vec::new(),
        hits: Vec::new(),
        spreads: 1,
        mouse,
    };
    let mid = (size[0] / 2.0).floor();
    let top = ((size[1] - PAGE_H - 12.0) / 2.0).floor();
    let page_region = ([0.0, 0.0], [146, 180], [256, 256]);
    let mirrored = ([146.0, 0.0], [-146, 180], [256, 256]);
    f.cmds.push(Cmd::Texture {
        id: TEXTURE.into(),
        dst: [mid - PAGE_W, top, PAGE_W, PAGE_H],
        region: mirrored,
        argb: WHITE,
    });
    f.cmds.push(Cmd::Texture {
        id: TEXTURE.into(),
        dst: [mid, top, PAGE_W, PAGE_H],
        region: page_region,
        argb: WHITE,
    });
    let left = [mid - PAGE_W + INSET_X, top + INSET_Y];
    let right = [mid + INSET_X + 2.0, top + INSET_Y];
    let measure = |s: &str| look.width(s);
    let tr = |k: &str| look.tr(k);
    match nav.view {
        View::Landing => {
            f.centered(look, &look.tr(TITLE), left[0], left[1]);
            let lines = wrap(&look.tr(LANDING), TEXT_W, &measure);
            f.lines(book, &lines, [left[0], left[1] + 14.0], 1.0, look);
            let mut y = right[1];
            for (i, c) in book.categories.iter().enumerate() {
                f.row(
                    look,
                    c.icon.as_deref(),
                    &look.tr(&c.name),
                    false,
                    [right[0], y],
                    Action::Open(View::Category(i)),
                );
                y += ROW_H;
            }
            f.row(
                look,
                Some(ID),
                &look.tr(INDEX),
                false,
                [right[0], y + 4.0],
                Action::Open(View::Index),
            );
        }
        View::Index | View::Category(_) => {
            let index = match nav.view {
                View::Category(c) => Some(c),
                _ => None,
            };
            let list = book.listed(index, &tr);
            // The first spread's left page is the description; every later page is rows.
            f.spreads = 1 + list.len().saturating_sub(ROWS).div_ceil(ROWS * 2);
            let (skip, columns) = if nav.spread == 0 {
                let (name, description) = match index.and_then(|c| book.categories.get(c)) {
                    Some(c) => (look.tr(&c.name), look.tr(&c.description)),
                    None => (look.tr(INDEX), look.tr(INDEX_DESCRIPTION)),
                };
                f.centered(look, &name, left[0], left[1]);
                f.lines(
                    book,
                    &wrap(&description, TEXT_W, &measure),
                    [left[0], left[1] + 14.0],
                    1.0,
                    look,
                );
                (0, vec![right])
            } else {
                (ROWS + (nav.spread - 1) * ROWS * 2, vec![left, right])
            };
            let shown = list.into_iter().skip(skip).take(columns.len() * ROWS);
            for (n, i) in shown.enumerate() {
                let e = &book.entries[i];
                let origin = columns[n / ROWS];
                f.row(
                    look,
                    e.icon.as_deref(),
                    &look.tr(&e.name),
                    e.priority,
                    [origin[0], origin[1] + (n % ROWS) as f32 * ROW_H],
                    Action::Open(View::Entry(i)),
                );
            }
        }
        View::Entry(entry) => {
            if let Some(e) = book.entries.get(entry) {
                let all = sheets(book, e, look);
                f.spreads = all.len().div_ceil(2).max(1);
                for (sheet, origin) in all.iter().skip(nav.spread * 2).take(2).zip([left, right]) {
                    let mut y = origin[1];
                    if sheet.first {
                        f.centered(look, &look.tr(&e.name), origin[0], y);
                        if !matches!(sheet.page.kind, PageKind::Text) {
                            y += TEXT_TOP_ENTRY;
                        }
                    }
                    f.header(book, look, sheet.page, sheet.first, origin[0], y);
                    let top = origin[1] + text_top(book, look, sheet.page, sheet.first);
                    f.lines(book, &sheet.lines, [origin[0], top], sheet.scale, look);
                }
            }
        }
    }
    // On the frame's bottom border, in the pages' outer corners, as `GuiBook` places its arrows.
    let arrow_y = top + PAGE_H - ARROW_SIZE[1];
    if nav.spread > 0 {
        f.button(
            PREV_UV,
            ARROW_SIZE,
            [mid - PAGE_W + 4.0, arrow_y],
            Action::Turn(-1),
        );
    }
    if nav.spread + 1 < f.spreads {
        f.button(
            NEXT_UV,
            ARROW_SIZE,
            [mid + PAGE_W - 4.0 - ARROW_SIZE[0], arrow_y],
            Action::Turn(1),
        );
    }
    if nav.view != View::Landing {
        f.button(
            BACK_UV,
            BACK_SIZE,
            [mid - BACK_SIZE[0] / 2.0, top + PAGE_H - BACK_SIZE[1] - 1.0],
            Action::Back,
        );
    }
    f
}

impl Frame {
    fn button(&mut self, uv: [[f32; 2]; 2], size: [f32; 2], at: [f32; 2], action: Action) {
        let rect = [at[0], at[1], size[0], size[1]];
        let hovered = contains(rect, self.mouse);
        let region = (
            uv[usize::from(hovered)],
            [size[0] as i32, size[1] as i32],
            [256, 256],
        );
        self.cmds.push(Cmd::Texture {
            id: TEXTURE.into(),
            dst: rect,
            region,
            argb: WHITE,
        });
        self.hits.push((rect, action));
    }
}

fn contains(rect: [f32; 4], at: [f32; 2]) -> bool {
    at[0] >= rect[0] && at[0] < rect[0] + rect[2] && at[1] >= rect[1] && at[1] < rect[1] + rect[3]
}

// --- The live book and screen --------------------------------------------------------------------------------

static BOOK: LazyLock<RwLock<Arc<Book>>> = LazyLock::new(RwLock::default);

/// The open screen: where it is, what the last frame drew as clickable, and when it opened.
struct Ui {
    nav: Nav,
    hits: Vec<([f32; 4], Action)>,
    spreads: usize,
    opened: Instant,
}

static UI: LazyLock<Mutex<Ui>> = LazyLock::new(|| {
    Mutex::new(Ui {
        nav: Nav::default(),
        hits: Vec::new(),
        spreads: 1,
        opened: Instant::now(),
    })
});

fn book() -> Arc<Book> {
    BOOK.read().unwrap_or_else(PoisonError::into_inner).clone()
}

fn with_ui<T>(f: impl FnOnce(&mut Ui) -> T) -> T {
    f(&mut UI.lock().unwrap_or_else(PoisonError::into_inner))
}

fn ours(mod_screen: Option<&str>) -> bool {
    mod_screen == Some(MOD_ID)
}

struct HostLook<'a> {
    host: &'a dyn ClientHost,
    width: &'a dyn Fn(&str) -> f32,
    tick: usize,
}

impl Look for HostLook<'_> {
    fn tr(&self, key: &str) -> String {
        self.host.translate(key).unwrap_or_else(|| key.to_owned())
    }

    fn width(&self, text: &str) -> f32 {
        (self.width)(text)
    }

    fn item_name(&self, id: &str) -> String {
        stack(self.host, &Shown::Id(id.to_owned()))
            .and_then(|stack| self.host.hover_name(&stack).ok())
            .map(|name| self.host.text_string(&name))
            .unwrap_or_else(|| id.to_owned())
    }

    fn tick(&self) -> usize {
        self.tick
    }

    fn pick(&self, choices: &[Choice]) -> Option<Shown> {
        let items: Vec<Shown> = choices
            .iter()
            .flat_map(|choice| match choice {
                Choice::Item(id) => vec![Shown::Id(id.clone())],
                Choice::Tag(tag) => tag_items(self.host, tag),
            })
            .collect();
        items.get(self.tick % items.len().max(1)).cloned()
    }
}

fn tag_items(host: &dyn ClientHost, tag: &str) -> Vec<Shown> {
    let Some(key) = Identifier::parse(tag)
        .ok()
        .and_then(|id| host.tags().key(&id))
    else {
        return Vec::new();
    };
    match host.tags().items(key.typed()) {
        TagMembers::Members(items) => items.into_iter().map(Shown::Key).collect(),
        _ => Vec::new(),
    }
}

fn stack(host: &dyn ClientHost, item: &Shown) -> Option<ItemStack> {
    let key = match item {
        Shown::Id(id) => host.item_key(&Identifier::parse(id).ok()?)?,
        Shown::Key(key) => *key,
    };
    Some(ItemStack::of(key))
}

fn draw(
    host: &dyn ClientHost,
    canvas: &mut dyn GuiCanvas,
    cmds: &[Cmd],
) -> Result<(), GuiDrawError> {
    for cmd in cmds {
        let drawn = match cmd {
            Cmd::Texture {
                id,
                dst,
                region,
                argb,
            } => match Identifier::parse(id) {
                Ok(id) => canvas.texture(
                    &id,
                    *dst,
                    GuiBlitRegion::new(region.0, region.1, region.2),
                    *argb,
                ),
                Err(_) => Ok(()),
            },
            Cmd::Text { text, at, scale } => {
                let ops = [
                    PoseOp::Translate(at[0], at[1]),
                    PoseOp::Scale(*scale, *scale),
                ];
                let text = Text::literal(text.clone());
                canvas.scope(&ops, None, &mut |c| {
                    c.text(&text, [0.0, 0.0], TEXT_ARGB, false)
                })
            }
            Cmd::Fill { rect, argb } => canvas.fill(*rect, *argb),
            Cmd::Item {
                item,
                at,
                scale,
                count,
            } => match stack(host, item) {
                Some(stack) => {
                    let ops = [
                        PoseOp::Translate(at[0], at[1]),
                        PoseOp::Scale(*scale, *scale),
                    ];
                    let drawn = canvas.scope(&ops, None, &mut |c| c.item(&stack, [0.0, 0.0], 0));
                    if *count > 1 {
                        let n = count.to_string();
                        let at = [at[0] + 17.0 - 6.0 * n.len() as f32, at[1] + 9.0];
                        drawn.and_then(|()| canvas.text(&Text::literal(n), at, 0xFFFF_FFFF, true))
                    } else {
                        drawn
                    }
                }
                None => Ok(()),
            },
        };
        // A refused primitive (a texture a resource pack removed) leaves the rest of the page drawn.
        drop(drawn);
    }
    Ok(())
}

fn turn_page(host: &mut dyn ClientHost) {
    let _ = host.play_local_sound(&SoundPlay::ui(PAGE_SOUND), 0);
}

/// Act on a click target or key: returns whether the view changed.
fn act(action: Action) -> bool {
    with_ui(|ui| match action {
        Action::Open(view) => ui.nav.open(view),
        Action::Turn(delta) => {
            let spreads = ui.spreads;
            ui.nav.turn(delta, spreads)
        }
        Action::Back => ui.nav.back(),
    })
}

fn act_with_sound(host: &mut dyn ClientHost, action: Action) -> Flow {
    if act(action) {
        turn_page(host);
    }
    Flow::Cancel
}

/// The key a press means to the book; Escape and the rest go on to the screen.
fn key_action(key: &str) -> Option<Action> {
    match key {
        "key.keyboard.right" | "key.keyboard.page.down" => Some(Action::Turn(1)),
        "key.keyboard.left" | "key.keyboard.page.up" => Some(Action::Turn(-1)),
        "key.keyboard.backspace" => Some(Action::Back),
        "key.keyboard.home" => Some(Action::Open(View::Landing)),
        _ => None,
    }
}

/// `LexicaBotaniaItem.use` (`Lex:66–74`): the client opens the book on its landing page, the server plays the
/// open sound for everyone near the player (volume 1, pitch 0.7–1.1). Either hand.
struct LexiconPart;

#[mod_api::sunrise_part]
impl ItemPart for LexiconPart {
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(host) => {
                with_ui(|ui| {
                    ui.nav = Nav::default();
                    ui.opened = Instant::now();
                });
                host.mod_screen_open(MOD_ID);
                Some(InteractionResult::Success)
            }
            HostSide::Server(host) => {
                let player = host.player(event.player)?;
                let level = player.level(&*host)?;
                let at = player.body(&*host)?.entity().position(&*host)?;
                let pitch = 0.7
                    + 0.4
                        * level
                            .with_random(host, |random| random.next_float())
                            .unwrap_or(0.5);
                level.play_sound(host, OPEN_SOUND, at, SoundSource::Players, 1.0, pitch, None);
                Some(InteractionResult::Success)
            }
        }
    }
}

/// Reads every `lexicon/` asset into [`BOOK`] on each client resource reload.
struct BookListener;

impl ClientReloadListener for BookListener {
    fn prepare(
        &self,
        context: &ClientReloadContext,
    ) -> Result<Box<dyn FnOnce() + Send + 'static>, ReloadResourceError> {
        let files: Vec<(&str, &str, &[u8])> = context
            .list()
            .filter_map(|id| Some((id.namespace(), id.path(), context.read(id)?)))
            .collect();
        let (book, errors) = Book::load(files);
        for error in errors {
            eprintln!("[botania] lexicon: skipped {error}");
        }
        Ok(Box::new(move || {
            *BOOK.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(book);
        }))
    }
}

/// The item, its use, the entry reload listener and the mod screen.
pub struct LexiconModule;

impl BotaniaModule for LexiconModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let key = r.item_key(ID);
        r.item_part(key, LexiconPart);
    }

    fn component_types(&self, _: &RegistrationContext, event: &mut ComponentTypesEvent<'_>) {
        event.register(ComponentType::new(ELVEN_UNLOCK));
    }

    fn item_model_property(&self, _: &dyn ClientHost, event: &mut ItemModelPropertyEvent<'_>) {
        if event.property == ELVEN_PROPERTY {
            event.value = event.stack.get(&ElvenUnlockComponent).unwrap_or(false);
        }
    }

    fn add_client_reload_listeners(
        &self,
        _: &dyn ClientReloadListenerContext,
        event: &mut AddClientReloadListenersEvent<'_>,
    ) {
        let (Ok(id), Ok(converter)) = (Identifier::parse(ID), FileToIdConverter::json("lexicon"))
        else {
            return;
        };
        if let Err(e) = event
            .listeners
            .add_listener(id, converter, Arc::new(BookListener))
        {
            eprintln!("[botania] lexicon: reload listener refused: {e}");
        }
    }

    fn screen_init_post(&self, _: &dyn ClientHost, event: &mut ScreenInitPostEvent<'_>) {
        if ours(event.screen.mod_screen) {
            with_ui(|ui| ui.hits.clear());
        }
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if !ours(event.screen.mod_screen) {
            return;
        }
        let book = book();
        let (nav, opened) = with_ui(|ui| (ui.nav.clone(), ui.opened));
        let size = event.draw.size();
        let frame = {
            let draw = &*event.draw;
            let width = |s: &str| draw.text_width(s);
            let look = HostLook {
                host,
                width: &width,
                tick: opened.elapsed().as_secs() as usize,
            };
            frame(&book, &nav, &look, size, event.screen.mouse)
        };
        let _ = event
            .draw
            .draw_gui(&mut |canvas| draw(host, canvas, &frame.cmds));
        with_ui(|ui| {
            ui.hits = frame.hits;
            ui.spreads = frame.spreads;
        });
    }

    fn screen_closing(&self, _: &dyn ClientHost, event: &mut ScreenClosingEvent<'_>) {
        if ours(event.screen.mod_screen) {
            with_ui(|ui| {
                ui.nav = Nav::default();
                ui.hits.clear();
            });
        }
    }

    fn screen_key_pressed_pre(
        &self,
        host: &mut dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        if !ours(event.screen.mod_screen) {
            return Flow::Continue;
        }
        match key_action(event.key) {
            Some(action) => act_with_sound(host, action),
            None => Flow::Continue,
        }
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &mut dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        if !ours(event.screen.mod_screen) {
            return Flow::Continue;
        }
        let action = match event.button {
            0 => with_ui(|ui| {
                ui.hits
                    .iter()
                    .rev()
                    .find(|(rect, _)| contains(*rect, event.screen.mouse))
                    .map(|h| h.1)
            }),
            1 | 3 => Some(Action::Back),
            _ => None,
        };
        match action {
            Some(action) => act_with_sound(host, action),
            None => Flow::Continue,
        }
    }

    fn screen_mouse_scrolled_pre(
        &self,
        host: &mut dyn ClientHost,
        event: &mut ScreenMouseScrolledPreEvent<'_>,
    ) -> Flow {
        if !ours(event.screen.mod_screen) || event.scroll[1] == 0.0 {
            return Flow::Continue;
        }
        let delta = if event.scroll[1] > 0.0 { -1 } else { 1 };
        act_with_sound(host, Action::Turn(delta))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipes::core::tests::{jar_json, jar_recipes};

    fn mono(s: &str) -> f32 {
        6.0 * s.chars().count() as f32
    }

    fn plain(line: &[Run]) -> String {
        line.iter().map(|r| r.text.as_str()).collect()
    }

    struct FakeLook;

    impl Look for FakeLook {
        fn tr(&self, key: &str) -> String {
            key.to_owned()
        }
        fn width(&self, text: &str) -> f32 {
            mono(text)
        }
        fn item_name(&self, id: &str) -> String {
            id.to_owned()
        }
        fn tick(&self) -> usize {
            0
        }
        fn pick(&self, choices: &[Choice]) -> Option<Shown> {
            choices.first().map(|c| match c {
                Choice::Item(id) | Choice::Tag(id) => Shown::Id(id.clone()),
            })
        }
    }

    fn entry_json(category: &str, pages: usize, priority: bool) -> Value {
        let pages: Vec<Value> = (0..pages)
            .map(|n| serde_json::json!({"type": "text", "text": format!("p{n}")}))
            .collect();
        serde_json::json!({"name": "e", "category": category, "priority": priority, "pages": pages})
    }

    fn book_of(files: &[(&str, Value)]) -> (Book, Vec<String>) {
        let bytes: Vec<(String, Vec<u8>)> = files
            .iter()
            .map(|(p, v)| (p.to_string(), v.to_string().into_bytes()))
            .collect();
        Book::load(
            bytes
                .iter()
                .map(|(p, b)| ("botania", p.as_str(), b.as_slice())),
        )
    }

    #[test]
    fn markup_maps_patchouli_codes_to_styled_runs() {
        let lines = wrap(
            "The $(item)Lexica$(0)'s $(o)tome$() ends.$(p)Next $(l:basics/wand)wand$(/l) $(k)x",
            1000.0,
            &mono,
        );
        assert_eq!(lines.len(), 3);
        assert_eq!(plain(&lines[0]), "The Lexica's tome ends.");
        assert_eq!(lines[1], Vec::<Run>::new());
        assert_eq!(plain(&lines[2]), "Next wand x");
        let lexica = &lines[0][2];
        assert_eq!(
            (lexica.text.as_str(), lexica.style.color),
            ("Lexica", Some('1'))
        );
        assert_eq!(lines[0][3].style.color, Some('0'));
        assert!(lines[0][5].style.italic);
        assert_eq!(lines[0][7].style, Style::default());
        assert_eq!(lines[2][2].link.as_deref(), Some("basics/wand"));
        assert_eq!(lines[2][4].link, None);
        assert_eq!(
            codes(
                Style {
                    color: Some('4'),
                    italic: true
                },
                false
            ),
            "§r§4§o"
        );
        assert_eq!(codes(Style::default(), true), "§r§9§n");
    }

    #[test]
    fn wrap_breaks_at_spaces_and_keeps_glued_runs_together() {
        let lines = wrap("aaaa bbbb $(1)cc$(0)dd ee", 60.0, &mono);
        assert_eq!(
            lines.iter().map(|l| plain(l)).collect::<Vec<_>>(),
            ["aaaa bbbb", "ccdd ee"]
        );
        assert!(
            lines
                .iter()
                .all(|l| l.iter().map(|r| mono(&r.text)).sum::<f32>() <= 60.0)
        );
        let long = wrap("x abcdefghijklmnop y", 30.0, &mono);
        assert_eq!(
            long.iter().map(|l| plain(l)).collect::<Vec<_>>(),
            ["x", "abcdefghijklmnop", "y"]
        );
        let breaks = wrap("a$(br)b$(br2)c", 100.0, &mono);
        assert_eq!(
            breaks.iter().map(|l| plain(l)).collect::<Vec<_>>(),
            ["a", "b", "", "c"]
        );
    }

    #[test]
    fn jar_recipes_parse_into_grids_rings_and_infusions() {
        let pool = Recipe::parse(&jar_json("data/botania/recipes/mana_pool.json")).unwrap();
        let rock = Some(vec![Choice::Item("botania:livingrock".into())]);
        let Recipe::Grid { cells, output } = pool else {
            panic!("{pool:?}")
        };
        assert_eq!(
            cells,
            [
                rock.clone(),
                None,
                rock.clone(),
                rock.clone(),
                rock.clone(),
                rock,
                None,
                None,
                None
            ]
        );
        assert_eq!(output, ("botania:mana_pool".into(), 1));

        let Recipe::Grid { cells, .. } =
            Recipe::parse(&jar_json("data/botania/recipes/mana_spreader.json")).unwrap()
        else {
            panic!()
        };
        assert_eq!(
            cells[3],
            Some(vec![Choice::Item("minecraft:copper_ingot".into())]),
            "the gog base"
        );

        let lexicon = Recipe::parse(&jar_json("data/botania/recipes/lexicon.json")).unwrap();
        let Recipe::Grid { cells, .. } = lexicon else {
            panic!()
        };
        assert_eq!(
            cells[0],
            Some(vec![Choice::Tag("minecraft:saplings".into())])
        );
        assert_eq!(cells[1], Some(vec![Choice::Item("minecraft:book".into())]));

        let daisy = Recipe::parse(&jar_json(
            "data/botania/recipes/petal_apothecary/pure_daisy.json",
        ))
        .unwrap();
        let Recipe::Apothecary {
            inputs,
            reagent,
            output,
        } = daisy
        else {
            panic!()
        };
        assert_eq!(inputs.len(), 4);
        assert_eq!(
            reagent,
            [Choice::Tag("botania:seed_apothecary_reagent".into())]
        );
        assert_eq!(output.0, "botania:pure_daisy");

        let dust = Recipe::parse(&jar_json(
            "data/botania/recipes/mana_infusion/mana_powder_dust.json",
        ))
        .unwrap();
        let Recipe::Infusion { input, mana, .. } = dust else {
            panic!()
        };
        assert_eq!((input.len(), mana), (4, 500));

        let wand = Recipe::parse(&jar_json("data/botania/recipes/twig_wand.json")).unwrap();
        assert!(
            matches!(wand, Recipe::Grid { ref cells, .. } if cells.iter().flatten().count() == 5)
        );
    }

    #[test]
    fn book_loads_files_sorts_categories_and_reports_bad_ones() {
        let (book, errors) = book_of(&[
            (
                "categories/mana",
                serde_json::json!({"name": "m", "description": "d", "sortnum": 1}),
            ),
            (
                "categories/basics",
                serde_json::json!({"name": "b", "description": "d"}),
            ),
            ("entries/basics/welcome", entry_json("basics", 2, true)),
            ("entries/stray/x", entry_json("stray", 1, false)),
            (
                "entries/basics/bad",
                serde_json::json!({"name": "e", "category": "basics", "pages": [{"type": "spotlight"}]}),
            ),
            (
                "recipes/mana_pool",
                jar_json("data/botania/recipes/mana_pool.json"),
            ),
        ]);
        assert_eq!(
            book.categories
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            ["basics", "mana"]
        );
        assert_eq!(
            book.entries
                .iter()
                .map(|e| e.id.as_str())
                .collect::<Vec<_>>(),
            ["basics/welcome"]
        );
        assert!(book.recipes.contains_key("botania:mana_pool"));
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert_eq!(book.entry_index("basics/welcome"), Some(0));
    }

    #[test]
    fn entries_list_priority_first_then_by_name() {
        let (book, _) = book_of(&[
            (
                "categories/basics",
                serde_json::json!({"name": "b", "description": "d"}),
            ),
            (
                "entries/basics/zeta",
                serde_json::json!({"name": "Zeta", "category": "basics", "priority": true, "pages": []}),
            ),
            (
                "entries/basics/alpha",
                serde_json::json!({"name": "Alpha", "category": "basics", "pages": []}),
            ),
            (
                "entries/basics/beta",
                serde_json::json!({"name": "Beta", "category": "basics", "priority": true, "sortnum": -1, "pages": []}),
            ),
        ]);
        let name = |i: &usize| book.entries[*i].name.clone();
        let tr = |k: &str| k.to_owned();
        assert_eq!(
            book.listed(Some(0), &tr)
                .iter()
                .map(name)
                .collect::<Vec<_>>(),
            ["Beta", "Zeta", "Alpha"]
        );
        assert_eq!(
            book.listed(None, &tr).iter().map(name).collect::<Vec<_>>(),
            ["Alpha", "Beta", "Zeta"]
        );
    }

    #[test]
    fn nav_opens_turns_and_walks_back() {
        let mut nav = Nav::default();
        assert!(!nav.back(), "nothing behind the landing page");
        assert!(!nav.turn(1, 1), "one spread does not turn");
        assert!(nav.open(View::Category(1)));
        assert!(nav.open(View::Entry(4)));
        assert!(!nav.turn(-1, 3));
        assert!(nav.turn(1, 3) && nav.turn(1, 3));
        assert!(!nav.turn(1, 3), "the last spread");
        assert_eq!((nav.view, nav.spread), (View::Entry(4), 2));
        assert!(nav.open(View::Entry(7)), "a link");
        assert_eq!(nav.spread, 0);
        assert!(nav.back());
        assert_eq!(
            (nav.view, nav.spread),
            (View::Entry(4), 2),
            "back to the page the link was on"
        );
        assert!(nav.open(View::Entry(4)), "a link to the entry's start");
        assert!(!nav.open(View::Entry(4)), "already there");
        assert!(nav.back() && nav.back());
        assert_eq!((nav.view, nav.spread), (View::Category(1), 0));
        assert!(nav.back() && nav.view == View::Landing);
        nav.view = View::Index;
        assert!(
            nav.back() && nav.view == View::Landing,
            "up to the landing page with no history"
        );
    }

    #[test]
    fn keys_map_to_book_actions_and_escape_passes() {
        assert_eq!(key_action("key.keyboard.right"), Some(Action::Turn(1)));
        assert_eq!(key_action("key.keyboard.page.up"), Some(Action::Turn(-1)));
        assert_eq!(key_action("key.keyboard.backspace"), Some(Action::Back));
        assert_eq!(key_action("key.keyboard.escape"), None);
    }

    #[test]
    fn overflowing_text_resizes_to_fit_like_patchouli() {
        let short = "aaaa bbbb cccc";
        assert_eq!(fit(short, 160.0, &mono), (wrap(short, TEXT_W, &mono), 1.0));
        let long = "word ".repeat(200);
        let (lines, scale) = fit(&long, 160.0, &mono);
        assert!(scale < 1.0, "{scale}");
        assert!(lines.len() as f32 * LINE_H * scale <= 160.0);
        let widest = lines
            .iter()
            .map(|l| l.iter().map(|r| mono(&r.text)).sum::<f32>())
            .fold(0.0, f32::max);
        assert!(widest * scale <= TEXT_W, "{widest} at {scale}");
        let (_, looser) = fit(&long, 400.0, &mono);
        assert!(looser > scale, "more room, less shrinking");
    }

    fn entry_with(page: Value) -> Book {
        let (book, errors) = book_of(&[
            (
                "categories/basics",
                serde_json::json!({"name": "b", "description": "d"}),
            ),
            (
                "entries/basics/a",
                serde_json::json!({"name": "e", "category": "basics",
                    "pages": [{"type": "text", "text": "t"}, page]}),
            ),
            (
                "recipes/mana_pool",
                jar_json("data/botania/recipes/mana_pool.json"),
            ),
            (
                "recipes/petal_apothecary/pure_daisy",
                jar_json("data/botania/recipes/petal_apothecary/pure_daisy.json"),
            ),
        ]);
        assert!(errors.is_empty(), "{errors:?}");
        book
    }

    fn entry_frame(book: &Book) -> Frame {
        let mut nav = Nav::default();
        nav.open(View::Entry(0));
        frame(book, &nav, &FakeLook, [480.0, 270.0], [0.0, 0.0])
    }

    fn texts(f: &Frame) -> Vec<(&str, [f32; 2], f32)> {
        f.cmds
            .iter()
            .filter_map(|c| match c {
                Cmd::Text { text, at, scale } => Some((text.as_str(), *at, *scale)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn apothecary_caption_starts_below_the_ring() {
        let book = entry_with(serde_json::json!({"type": "petal_apothecary",
            "recipes": ["botania:petal_apothecary/pure_daisy"], "text": "caption"}));
        let f = entry_frame(&book);
        let ring_bottom = f
            .cmds
            .iter()
            .filter_map(|c| match c {
                Cmd::Item { at, .. } => Some(at[1] + 16.0),
                _ => None,
            })
            .fold(0.0, f32::max);
        let caption = texts(&f)
            .into_iter()
            .find(|t| t.0.ends_with("caption"))
            .unwrap();
        assert!(caption.1[1] >= ring_bottom, "{caption:?} vs {ring_bottom}");
    }

    #[test]
    fn crafting_page_draws_title_slot_frames_and_result() {
        let book = entry_with(
            serde_json::json!({"type": "crafting", "recipes": ["botania:mana_pool"], "text": "x"}),
        );
        let f = entry_frame(&book);
        assert!(
            texts(&f).iter().any(|t| t.0 == "§r§0botania:mana_pool"),
            "the output's name titles the grid"
        );
        let cores = f
            .cmds
            .iter()
            .filter(|c| matches!(c, Cmd::Fill { argb, .. } if *argb == GRID_CORE_ARGB))
            .count();
        assert_eq!(cores, 8 + 4, "3 × 3 grid lines and the result box");
        assert!(
            f.cmds
                .iter()
                .any(|c| matches!(c, Cmd::Fill { argb, .. } if *argb == GRID_ARROW_ARGB))
        );
    }

    #[test]
    fn titles_fit_the_page_and_buttons_sit_inside_the_frame() {
        let mut book = entry_with(serde_json::json!({"type": "text", "text": "x"}));
        book.entries[0].name = "A very long entry title that is wider than a page".into();
        book.entries[0].pages[0].text = Some("word ".repeat(400));
        let third = book.entries[0].pages[1].clone();
        book.entries[0].pages.push(third);
        let f = entry_frame(&book);
        let (_, at, scale) = texts(&f)[0];
        let w = mono("A very long entry title that is wider than a page") * scale;
        let left = 240.0 - PAGE_W + INSET_X;
        assert!(scale < 1.0 && at[0] >= left && at[0] + w <= left + TEXT_W + 0.01);
        let top = ((270.0 - PAGE_H - 12.0) / 2.0_f32).floor();
        assert_eq!(f.hits.len(), 2, "next and back");
        for (rect, _) in &f.hits {
            assert!(rect[0] >= 240.0 - PAGE_W && rect[0] + rect[2] <= 240.0 + PAGE_W);
            assert!(
                rect[1] >= top && rect[1] + rect[3] <= top + PAGE_H,
                "{rect:?}"
            );
        }
        let lowest = texts(&f)
            .iter()
            .map(|t| t.1[1] + LINE_H * t.2)
            .fold(0.0, f32::max);
        assert!(lowest <= top + INSET_Y + TEXT_BOTTOM + 0.01, "{lowest}");
    }

    #[test]
    fn frames_lay_out_rows_links_and_page_buttons() {
        let long = "word ".repeat(400);
        let (mut book, _) = book_of(&[
            (
                "categories/basics",
                serde_json::json!({"name": "b", "description": "d"}),
            ),
            ("entries/basics/a", entry_json("basics", 3, false)),
            (
                "recipes/mana_pool",
                jar_json("data/botania/recipes/mana_pool.json"),
            ),
        ]);
        book.entries[0].pages[1].text = Some(long);
        book.entries[0].pages[2] = Page {
            kind: PageKind::Crafting(vec!["botania:mana_pool".into()]),
            title: None,
            text: Some("$(l:basics/a)self$(/l)".into()),
        };
        let size = [480.0, 270.0];
        let landing = frame(&book, &Nav::default(), &FakeLook, size, [0.0, 0.0]);
        let targets: Vec<Action> = landing.hits.iter().map(|h| h.1).collect();
        assert_eq!(
            targets,
            [Action::Open(View::Category(0)), Action::Open(View::Index)]
        );

        let mut nav = Nav::default();
        nav.open(View::Entry(0));
        let first = frame(&book, &nav, &FakeLook, size, [0.0, 0.0]);
        assert_eq!(
            first.spreads, 2,
            "one sheet per page: the long page shrinks to fit its own"
        );
        let targets: Vec<Action> = first.hits.iter().map(|h| h.1).collect();
        assert_eq!(targets, [Action::Turn(1), Action::Back]);

        nav.turn(first.spreads as isize - 1, first.spreads);
        let last = frame(&book, &nav, &FakeLook, size, [0.0, 0.0]);
        let targets: Vec<Action> = last.hits.iter().map(|h| h.1).collect();
        assert_eq!(
            targets,
            [Action::Open(View::Entry(0)), Action::Turn(-1), Action::Back]
        );
        assert_eq!(
            last.cmds
                .iter()
                .filter(|c| matches!(c, Cmd::Item { .. }))
                .count(),
            6,
            "5 livingrock and the pool"
        );
    }

    #[test]
    fn jar_runic_altar_recipes_parse_with_their_mana_and_count() {
        let water = Recipe::parse(&jar_json("data/botania/recipes/runic_altar/water.json"));
        let Ok(Recipe::RunicAltar {
            inputs,
            mana,
            output,
        }) = water
        else {
            panic!("{water:?}")
        };
        assert_eq!((inputs.len(), mana), (5, 5200));
        assert_eq!(output, ("botania:rune_water".into(), 2));
        assert_eq!(inputs[0], [Choice::Tag("botania:mana_dusts".into())]);

        let earth = Recipe::parse(&jar_json("data/botania/recipes/runic_altar/earth.json"));
        let Ok(Recipe::RunicAltar { inputs, .. }) = earth else {
            panic!("{earth:?}")
        };
        assert_eq!(
            inputs[4],
            [
                Choice::Item("minecraft:brown_mushroom".into()),
                Choice::Item("minecraft:red_mushroom".into())
            ]
        );
    }

    fn rune_book(recipe: Value) -> Book {
        let (book, errors) = book_of(&[
            (
                "categories/basics",
                serde_json::json!({"name": "b", "description": "d"}),
            ),
            (
                "entries/basics/a",
                serde_json::json!({"name": "e", "category": "basics", "pages": [
                    {"type": "text", "text": "t"},
                    {"type": "runic_altar", "recipes": ["botania:rune"], "text": "caption"}]}),
            ),
            ("recipes/rune", recipe),
        ]);
        assert!(errors.is_empty(), "{errors:?}");
        book
    }

    /// The right page's origin and the book's top, on the 480 × 270 window of [`entry_frame`].
    const RIGHT: [f32; 2] = [240.0 + INSET_X + 2.0, 39.0 + INSET_Y];

    #[test]
    fn runic_altar_pages_keep_every_rune_ring_on_the_page_above_the_caption() {
        let recipes: Vec<(String, Value)> = jar_recipes("runic_altar")
            .into_iter()
            .filter(|(_, json)| json["type"] == "botania:runic_altar")
            .collect();
        assert_eq!(recipes.len(), 16);
        for (name, json) in recipes {
            let inputs = json["ingredients"].as_array().unwrap().len();
            let f = entry_frame(&rune_book(json));
            let items: Vec<[f32; 2]> = f
                .cmds
                .iter()
                .filter_map(|c| match c {
                    Cmd::Item { at, .. } => Some(*at),
                    _ => None,
                })
                .collect();
            assert_eq!(items.len(), inputs + 3, "{name}: ring, output, rock, altar");
            for (i, a) in items.iter().enumerate() {
                assert!(
                    a[0] >= RIGHT[0] && a[0] + 16.0 <= RIGHT[0] + TEXT_W,
                    "{name}: {a:?}"
                );
                for b in &items[i + 1..] {
                    assert!(
                        (a[0] - b[0]).abs() >= 16.0 || (a[1] - b[1]).abs() >= 16.0,
                        "{name}: {a:?} overlaps {b:?}"
                    );
                }
            }
            let texts = texts(&f);
            let caption = texts.iter().find(|t| t.0.ends_with("caption")).unwrap();
            assert_eq!(caption.1[1], RIGHT[1] + ALTAR_H, "{name}");
            assert!(caption.1[1] + LINE_H * caption.2 <= RIGHT[1] + TEXT_BOTTOM);
            let zoom = texts.iter().find(|t| t.0.ends_with(MANA_RATIO)).unwrap();
            assert!(zoom.1[1] + LINE_H * zoom.2 <= caption.1[1], "{name}");
            assert!(
                texts.iter().any(|t| t.0.starts_with("§r§0botania:rune_")),
                "{name}: the output's name heads the page"
            );
        }
    }

    #[test]
    fn runic_altar_mana_bar_zooms_out_while_hovered() {
        let book = rune_book(jar_json("data/botania/recipes/runic_altar/pride.json"));
        let mut nav = Nav::default();
        nav.open(View::Entry(0));
        let fill = |mouse: [f32; 2]| {
            let f = frame(&book, &nav, &FakeLook, [480.0, 270.0], mouse);
            f.cmds
                .iter()
                .find_map(|c| match c {
                    Cmd::Texture {
                        id,
                        dst,
                        region,
                        argb,
                    } if id == MANA_HUD && *argb == MANA_BAR_ARGB => Some((dst[2], region.1[0])),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(fill([0.0, 0.0]), (12.0, 12), "12 000 of 100 000");
        let hovered = [RIGHT[0] + 58.0, RIGHT[1] + 111.0];
        assert_eq!(fill(hovered), (1.0, 1), "12 000 of 1 000 000");
    }

    struct Later(usize);

    impl Look for Later {
        fn tr(&self, key: &str) -> String {
            key.to_owned()
        }
        fn width(&self, text: &str) -> f32 {
            mono(text)
        }
        fn item_name(&self, id: &str) -> String {
            id.to_owned()
        }
        fn tick(&self) -> usize {
            self.0
        }
        fn pick(&self, choices: &[Choice]) -> Option<Shown> {
            FakeLook.pick(choices)
        }
    }

    /// An entry whose second page, on the right, shows `recipes`.
    fn recipe_page_book(kind: &str, title: Option<&str>, recipes: &[(&str, Value)]) -> Book {
        let ids: Vec<String> = recipes
            .iter()
            .map(|(n, _)| format!("botania:{n}"))
            .collect();
        let mut page = serde_json::json!({"type": kind, "recipes": ids, "text": "caption"});
        if let Some(title) = title {
            page["title"] = title.into();
        }
        let mut files = vec![
            (
                "categories/basics".to_owned(),
                serde_json::json!({"name": "b", "description": "d"}),
            ),
            (
                "entries/basics/a".to_owned(),
                serde_json::json!({"name": "e", "category": "basics",
                    "pages": [{"type": "text", "text": "t"}, page]}),
            ),
        ];
        files.extend(
            recipes
                .iter()
                .map(|(n, json)| (format!("recipes/{n}"), json.clone())),
        );
        let files: Vec<(&str, Value)> =
            files.iter().map(|(p, v)| (p.as_str(), v.clone())).collect();
        let (book, errors) = book_of(&files);
        assert!(errors.is_empty(), "{errors:?}");
        book
    }

    /// The right page's items, relative to its origin, `tick` seconds after the book opened.
    fn page_items(book: &Book, tick: usize) -> Vec<(String, [f32; 2], u32)> {
        let mut nav = Nav::default();
        nav.open(View::Entry(0));
        frame(book, &nav, &Later(tick), [480.0, 270.0], [0.0, 0.0])
            .cmds
            .into_iter()
            .filter_map(|c| match c {
                Cmd::Item {
                    item: Shown::Id(id),
                    at,
                    count,
                    ..
                } => Some((id, [at[0] - RIGHT[0], at[1] - RIGHT[1]], count)),
                _ => None,
            })
            .collect()
    }

    fn shown(id: &str, x: f32, y: f32, count: u32) -> (String, [f32; 2], u32) {
        (id.to_owned(), [x, y], count)
    }

    fn infusion(name: &str) -> Value {
        jar_json(&format!("data/botania/recipes/mana_infusion/{name}.json"))
    }

    #[test]
    fn jar_infusion_recipes_parse_their_catalyst() {
        let catalyst = |name: &str| match Recipe::parse(&infusion(name)) {
            Ok(Recipe::Infusion { catalyst, .. }) => catalyst,
            other => panic!("{name}: {other:?}"),
        };
        assert_eq!(
            catalyst("oak_log_to_spruce_log").as_deref(),
            Some("botania:alchemy_catalyst")
        );
        assert_eq!(
            catalyst("redstone_dupe").as_deref(),
            Some("botania:conjuration_catalyst")
        );
        assert_eq!(catalyst("manasteel"), None);
        for (name, json) in jar_recipes("mana_infusion") {
            let parsed = Recipe::parse(&json);
            assert!(
                matches!(&parsed, Ok(Recipe::Infusion { catalyst, .. })
                    if catalyst.is_some() == json.get("catalyst").is_some()),
                "{name}: {parsed:?}"
            );
        }
        let mut tagged = infusion("redstone_dupe");
        tagged["catalyst"] = serde_json::json!({"type": "tag", "tag": "minecraft:logs"});
        assert!(Recipe::parse(&tagged).is_err());
    }

    #[test]
    fn infusion_page_draws_the_catalyst_under_the_input_as_the_jar_template_does() {
        let book = recipe_page_book(
            "mana_infusion",
            None,
            &[("dupe", infusion("redstone_dupe"))],
        );
        assert_eq!(
            page_items(&book, 0),
            [
                shown("minecraft:redstone", 20.0, 41.0, 1),
                shown("botania:conjuration_catalyst", 20.0, 65.0, 1),
                shown("botania:mana_pool", 49.0, 41.0, 1),
                shown("minecraft:redstone", 78.0, 41.0, 2),
            ]
        );
        let f = entry_frame(&book);
        let texts = texts(&f);
        assert!(texts.iter().any(|t| t.0 == "§r§0minecraft:redstone"));
        let caption = texts.iter().find(|t| t.0.ends_with("caption")).unwrap();
        assert_eq!(caption.1[1], RIGHT[1] + INFUSION_H);
        assert!(caption.1[1] + LINE_H * caption.2 <= RIGHT[1] + TEXT_BOTTOM);
        let zoom = texts.iter().find(|t| t.0.ends_with(MANA_RATIO)).unwrap();
        assert!(zoom.1[1] + LINE_H * zoom.2 <= caption.1[1]);

        let plain = recipe_page_book("mana_infusion", None, &[("steel", infusion("manasteel"))]);
        assert_eq!(page_items(&plain, 0).len(), 3, "no catalyst slot");
    }

    #[test]
    fn infusion_page_cycles_its_recipes_under_one_heading() {
        let logs = [
            ("oak", infusion("oak_log_to_spruce_log")),
            ("spruce", infusion("spruce_log_to_birch_log")),
        ];
        let book = recipe_page_book("mana_infusion", None, &logs);
        for (tick, log) in [(0, "oak"), (1, "spruce"), (2, "oak")] {
            let items = page_items(&book, tick);
            assert_eq!(items.len(), 4, "one recipe at a time");
            assert_eq!(items[0].0, format!("minecraft:{log}_log"));
        }
        let mut nav = Nav::default();
        nav.open(View::Entry(0));
        let later = frame(&book, &nav, &Later(1), [480.0, 270.0], [0.0, 0.0]);
        assert!(
            texts(&later)
                .iter()
                .any(|t| t.0 == "§r§0minecraft:spruce_log")
        );
        let titled = recipe_page_book("mana_infusion", Some("Wood"), &logs);
        let f = entry_frame(&titled);
        let headings: Vec<_> = texts(&f)
            .into_iter()
            .filter(|t| t.0 == "§r§0Wood")
            .collect();
        assert_eq!(headings.len(), 1);
        assert_eq!(headings[0].1[1], RIGHT[1] - 1.0);
    }

    #[test]
    fn infusion_page_shows_every_alternative_input_across_its_cycle() {
        let book = recipe_page_book(
            "mana_infusion",
            None,
            &[
                ("dust", infusion("mana_powder_dust")),
                ("dye", infusion("mana_powder_dye")),
            ],
        );
        let mut inputs: Vec<String> = (0..8)
            .step_by(2)
            .map(|tick| page_items(&book, tick)[0].0.clone())
            .collect();
        inputs.sort();
        inputs.dedup();
        assert_eq!(inputs.len(), 4, "{inputs:?}");
    }

    fn terrasteel() -> Value {
        jar_json("data/botania/recipes/terra_plate/terrasteel_ingot.json")
    }

    #[test]
    fn jar_terrasteel_recipe_parses() {
        let parsed = Recipe::parse(&terrasteel());
        let Ok(Recipe::TerraPlate {
            inputs,
            mana,
            output,
        }) = parsed
        else {
            panic!("{parsed:?}")
        };
        let item = |id: &str| vec![Choice::Item(id.into())];
        assert_eq!(
            inputs,
            [
                item("botania:manasteel_ingot"),
                item("botania:mana_pearl"),
                item("botania:mana_diamond")
            ]
        );
        assert_eq!(
            (mana, output),
            (500_000, ("botania:terrasteel_ingot".into(), 1))
        );
        let mut crowded = terrasteel();
        crowded["ingredients"] = vec![serde_json::json!({"item": "minecraft:stone"}); 11].into();
        assert!(Recipe::parse(&crowded).is_err());
    }

    #[test]
    fn terra_plate_page_follows_the_jar_template_with_a_mana_bar_below_it() {
        let book = recipe_page_book("terra_plate", None, &[("steel", terrasteel())]);
        let items = page_items(&book, 0);
        assert_eq!(
            items[..4],
            [
                shown("botania:manasteel_ingot", 50.0, 54.0, 1),
                shown("botania:mana_pearl", 31.0, 60.0, 1),
                shown("botania:mana_diamond", 69.0, 60.0, 1),
                shown("botania:terrasteel_ingot", 50.0, 4.0, 1),
            ]
        );
        assert_eq!(items.len(), 4 + TERRA_PLATFORM.len());
        assert_eq!(
            items.last(),
            Some(&shown("botania:terra_plate", 49.0, 72.0, 1)),
            "the plate is drawn over its platform"
        );
        let f = entry_frame(&book);
        let texts = texts(&f);
        let usage = texts.iter().find(|t| t.0.ends_with(MANA_USAGE)).unwrap();
        let lowest = items.iter().map(|i| i.1[1] + 16.0).fold(0.0, f32::max);
        assert!(usage.1[1] >= RIGHT[1] + lowest);
        let zoom = texts.iter().find(|t| t.0.ends_with(MANA_RATIO)).unwrap();
        let caption = texts.iter().find(|t| t.0.ends_with("caption")).unwrap();
        assert!(zoom.1[1] + LINE_H * zoom.2 <= caption.1[1]);
        assert_eq!(caption.1[1], RIGHT[1] + 130.0);
        assert!(caption.1[1] + LINE_H * caption.2 <= RIGHT[1] + TEXT_BOTTOM);
    }

    #[test]
    fn terra_plate_mana_bar_clears_every_input_slot_in_use() {
        for n in 1..=TERRA_SLOTS.len() {
            let mut json = terrasteel();
            json["ingredients"] = vec![serde_json::json!({"item": "minecraft:stone"}); n].into();
            let book = recipe_page_book("terra_plate", None, &[("steel", json)]);
            let lowest = page_items(&book, 0)
                .iter()
                .map(|i| i.1[1] + 16.0)
                .fold(0.0, f32::max);
            assert!(terra_mana_y(n) >= lowest, "{n} inputs");
            assert!(terra_mana_y(n) + MANA_USAGE_H <= TEXT_BOTTOM, "{n} inputs");
        }
    }

    #[test]
    fn jar_mana_upgrade_recipes_draw_as_grids() {
        let recipe = |name: &str| match Recipe::parse(&jar_json(&format!(
            "data/botania/recipes/{name}.json"
        ))) {
            Ok(Recipe::Grid { cells, output }) => (cells, output.0),
            other => panic!("{name}: {other:?}"),
        };
        let item = |id: &str| Some(vec![Choice::Item(id.into())]);
        let (t, i) = (item("botania:mana_tablet"), item("botania:manasteel_ingot"));
        let (cells, output) = recipe("mana_ring");
        assert_eq!(
            cells,
            [
                t,
                i.clone(),
                None,
                i.clone(),
                None,
                i.clone(),
                None,
                i,
                None
            ]
        );
        assert_eq!(output, "botania:mana_ring");
        let (cells, output) = recipe("mana_ring_greater");
        assert_eq!(
            cells[..2],
            [
                Some(vec![Choice::Tag("botania:terrasteel_ingots".into())]),
                item("botania:mana_ring")
            ]
        );
        assert!(cells[2..].iter().all(Option::is_none));
        assert_eq!(output, "botania:mana_ring_greater");
    }

    #[test]
    fn unknown_recipe_types_are_refused() {
        let mut recipe = jar_json("data/botania/recipes/mana_ring.json");
        recipe["type"] = "botania:unheard_of".into();
        assert!(Recipe::parse(&recipe).is_err());
    }

    fn trade(name: &str) -> Value {
        jar_json(&format!("data/botania/recipes/elven_trade/{name}.json"))
    }

    #[test]
    fn jar_elven_trade_recipes_parse_into_inputs_and_outputs() {
        let item = |id: &str| vec![Choice::Item(id.into())];
        assert_eq!(
            Recipe::parse(&trade("dreamwood")),
            Ok(Recipe::ElvenTrade {
                inputs: vec![item("botania:livingwood")],
                outputs: vec![("botania:dreamwood".into(), 1)],
            })
        );
        let Ok(Recipe::ElvenTrade { inputs, outputs }) = Recipe::parse(&trade("elementium")) else {
            panic!("elementium")
        };
        let ingots = vec![Choice::Tag("botania:manasteel_ingots".into())];
        assert_eq!(inputs, [ingots.clone(), ingots]);
        assert_eq!(outputs, [("botania:elementium_ingot".into(), 1)]);
        let trades: Vec<_> = jar_recipes("elven_trade")
            .into_iter()
            .filter(|(_, json)| json["type"] == "botania:elven_trade")
            .collect();
        assert_eq!(trades.len(), 14);
        for (name, json) in trades {
            let parsed = Recipe::parse(&json);
            assert!(
                matches!(&parsed, Ok(Recipe::ElvenTrade { inputs, outputs })
                    if !inputs.is_empty() && !outputs.is_empty()),
                "{name}: {parsed:?}"
            );
        }
        let lexicon = trade("lexicon_elven");
        assert_eq!(lexicon["type"], "botania:elven_trade_lexicon");
        assert!(Recipe::parse(&lexicon).is_err(), "the book never draws it");
    }

    #[test]
    fn elven_trade_recipes_with_more_slots_than_the_template_are_refused() {
        for (field, extra) in [
            (
                "ingredients",
                serde_json::json!({"item": "minecraft:stone"}),
            ),
            ("output", serde_json::json!({"item": "minecraft:stone"})),
        ] {
            let mut json = trade("dreamwood");
            let list = json[field].as_array_mut().unwrap();
            while list.len() < 4 {
                list.push(extra.clone());
            }
            assert!(Recipe::parse(&json).is_ok(), "{field}: four fit");
            json[field].as_array_mut().unwrap().push(extra);
            assert!(Recipe::parse(&json).is_err(), "{field}: five do not");
        }
        let mut bare = trade("dreamwood");
        bare.as_object_mut().unwrap().remove("output");
        assert!(Recipe::parse(&bare).is_err());
    }

    #[test]
    fn elven_trade_page_follows_the_jar_template() {
        let book = recipe_page_book("elven_trade", None, &[("dreamwood", trade("dreamwood"))]);
        assert_eq!(
            page_items(&book, 0),
            [
                shown("botania:livingwood", 30.0, 14.0, 1),
                shown("botania:dreamwood", 78.0, 54.0, 1),
            ]
        );
        let f = entry_frame(&book);
        let textures: Vec<_> = f
            .cmds
            .iter()
            .filter_map(|c| match c {
                Cmd::Texture {
                    id, dst, region, ..
                } => Some((id.as_str(), [dst[0] - RIGHT[0], dst[1] - RIGHT[1]], *region)),
                _ => None,
            })
            .filter(|t| t.0.contains("elven_trade") || t.0.contains("swirl"))
            .collect();
        assert_eq!(
            textures,
            [
                (
                    ELVEN_OVERLAY,
                    [4.0, 18.0],
                    ([19.0, 18.0], [73, 77], [256, 256])
                ),
                (ELVEN_SWIRL, [7.0, 36.0], ([0.0, 0.0], [48, 48], [48, 768])),
            ]
        );
        let texts = texts(&f);
        let heading = texts
            .iter()
            .find(|t| t.0 == "§r§0botania:dreamwood")
            .unwrap();
        assert_eq!(heading.1[1], RIGHT[1] - 1.0);
        let caption = texts.iter().find(|t| t.0.ends_with("caption")).unwrap();
        assert_eq!(caption.1[1], RIGHT[1] + ELVEN_H);
        assert!(caption.1[1] + LINE_H * caption.2 <= RIGHT[1] + TEXT_BOTTOM);
    }

    #[test]
    fn elven_trade_page_lays_inputs_in_a_row_and_outputs_in_two_columns() {
        let mut json = trade("elementium");
        json["ingredients"] = vec![serde_json::json!({"item": "minecraft:stone"}); 4].into();
        json["output"] = ["a", "b", "c", "d"]
            .map(|n| serde_json::json!({"item": format!("minecraft:{n}")}))
            .to_vec()
            .into();
        let book = recipe_page_book("elven_trade", None, &[("many", json)]);
        let at: Vec<[f32; 2]> = page_items(&book, 0).iter().map(|i| i.1).collect();
        assert_eq!(
            at,
            [
                [30.0, 14.0],
                [50.0, 14.0],
                [70.0, 14.0],
                [90.0, 14.0],
                [78.0, 54.0],
                [98.0, 54.0],
                [78.0, 74.0],
                [98.0, 74.0],
            ]
        );
    }

    #[test]
    fn elven_trade_page_cycles_its_recipes_under_the_first_one_s_heading() {
        let book = recipe_page_book(
            "elven_trade",
            None,
            &[
                ("ingot", trade("elementium")),
                ("block", trade("elementium_block")),
            ],
        );
        for (tick, output) in [
            (0, "botania:elementium_ingot"),
            (1, "botania:elementium_block"),
            (2, "botania:elementium_ingot"),
        ] {
            let items = page_items(&book, tick);
            assert_eq!(items.len(), 3, "two inputs and one output at a time");
            assert_eq!(items[2].0, output);
        }
        let mut nav = Nav::default();
        nav.open(View::Entry(0));
        let later = frame(&book, &nav, &Later(1), [480.0, 270.0], [0.0, 0.0]);
        assert!(
            texts(&later)
                .iter()
                .any(|t| t.0 == "§r§0botania:elementium_ingot"),
            "the heading names the first recipe's output while the second shows"
        );
    }

    #[test]
    fn lore_pages_name_one_paper_and_draw_it_under_the_text() {
        let page = |json: Value| Page::parse(&json);
        for (flag, paper) in [
            ("left_side", Paper::Left),
            ("right_side", Paper::Right),
            ("elven_garde", Paper::ElvenGarde),
        ] {
            let parsed = page(serde_json::json!({"type": "lore_page", flag: true, "text": "t"}));
            assert_eq!(parsed.map(|p| p.kind), Ok(PageKind::Lore(paper)), "{flag}");
        }
        let jar = page(serde_json::json!({"type": "botania:lore_page", "left_side": "true"}));
        assert!(jar.is_err(), "the book's page types are unprefixed");
        assert!(page(serde_json::json!({"type": "lore_page"})).is_err());
        let both = serde_json::json!({"type": "lore_page", "left_side": true, "right_side": true});
        assert!(page(both).is_err());

        let book = entry_with(
            serde_json::json!({"type": "lore_page", "right_side": true, "text": "story"}),
        );
        let f = entry_frame(&book);
        let paper: Vec<_> = f
            .cmds
            .iter()
            .filter_map(|c| match c {
                Cmd::Texture {
                    id, dst, region, ..
                } if id.contains("paper") => Some((id.as_str(), *dst, *region)),
                _ => None,
            })
            .collect();
        assert_eq!(
            paper,
            [(
                "botania:textures/gui/paper.png",
                [RIGHT[0] - 5.0, RIGHT[1] - 10.0, 123.0, 163.0],
                ([13.0, 9.0], [123, 163], [256, 256])
            )]
        );
        let story = texts(&f)
            .into_iter()
            .find(|t| t.0.ends_with("story"))
            .unwrap();
        assert_eq!(story.1, [RIGHT[0], RIGHT[1] - 4.0]);
    }

    #[test]
    fn elven_garde_lore_page_starting_an_entry_sits_under_the_entry_title() {
        let (book, errors) = book_of(&[
            (
                "categories/basics",
                serde_json::json!({"name": "b", "description": "d"}),
            ),
            (
                "entries/basics/a",
                serde_json::json!({"name": "e", "category": "basics",
                    "pages": [{"type": "lore_page", "elven_garde": true}]}),
            ),
        ]);
        assert!(errors.is_empty(), "{errors:?}");
        let f = entry_frame(&book);
        let garde = f
            .cmds
            .iter()
            .find_map(|c| match c {
                Cmd::Texture {
                    id, dst, region, ..
                } if id.contains("elven_garde") => Some((id.as_str(), *dst, *region)),
                _ => None,
            })
            .unwrap();
        let left = 240.0 - PAGE_W + INSET_X;
        let top = 39.0 + INSET_Y + TEXT_TOP_ENTRY;
        assert_eq!(garde.0, "botania:textures/gui/entries/elven_garde_left.png");
        assert_eq!(garde.1, [left - 5.0, top - 10.0, 123.0, 163.0]);
        assert_eq!(garde.2, ([13.0, 9.0], [123, 163], [256, 256]));
    }

    #[test]
    fn the_head_recipe_draws_as_a_runic_altar_with_its_alternative_inputs() {
        let head = jar_json("data/botania/recipes/runic_altar/head.json");
        assert_eq!(head["type"], "botania:runic_altar_head");
        let Ok(Recipe::RunicAltar {
            inputs,
            mana,
            output,
        }) = Recipe::parse(&head)
        else {
            panic!("head")
        };
        assert_eq!(inputs.len(), 5);
        assert_eq!(
            inputs[3],
            [
                Choice::Item("minecraft:name_tag".into()),
                Choice::Item("minecraft:written_book".into())
            ]
        );
        assert_eq!(
            (mana, output),
            (22_500, ("minecraft:player_head".into(), 1))
        );
    }

    #[test]
    fn the_elven_unlock_component_is_a_byte_flag_read_from_any_whole_number() {
        let codec = ElvenUnlockComponent;
        assert_eq!(codec.id(), ELVEN_UNLOCK);
        assert_eq!(codec.encode(true), Tag::Byte(1));
        assert_eq!(codec.encode(false), Tag::Byte(0));
        for (tag, flag) in [
            (Tag::Byte(1), true),
            (Tag::Byte(0), false),
            (Tag::Int(1), true),
            (Tag::Long(0), false),
        ] {
            assert_eq!(codec.decode(&tag), Some(flag), "{tag:?}");
        }
        assert_eq!(codec.decode(&Tag::String("true".into())), None);
        assert_eq!(ELVEN_PROPERTY, "botania:elven");
    }

    /// The book and lang file `tools/import_assets.py` generates from the manifests, in a scratch directory.
    fn generated_book() -> (Book, Value) {
        static RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let run = RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let out =
            std::env::temp_dir().join(format!("botania-lexicon-{}-{run}", std::process::id()));
        let run = std::process::Command::new("python3")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tools/import_assets.py"
            ))
            .arg("--out")
            .arg(&out)
            .output()
            .expect("python3 runs");
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        let root = out.join("assets/botania/lexicon");
        let mut files = Vec::new();
        let mut dirs = vec![root.clone()];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).expect("lexicon dir") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    dirs.push(path);
                } else {
                    let id = path.strip_prefix(&root).expect("under root");
                    let id = id.with_extension("").to_string_lossy().into_owned();
                    files.push((id, std::fs::read(path).expect("read")));
                }
            }
        }
        let lang = std::fs::read(out.join("assets/botania/lang/en_us.json")).expect("lang");
        let lang = serde_json::from_slice(&lang).expect("lang json");
        std::fs::remove_dir_all(&out).expect("remove scratch tree");
        let (book, errors) = Book::load(
            files
                .iter()
                .map(|(p, b)| ("botania", p.as_str(), b.as_slice())),
        );
        assert!(errors.is_empty(), "{errors:?}");
        (book, lang)
    }

    #[test]
    fn the_generated_book_is_whole_and_holds_the_slice_7_pages() {
        let (book, lang) = generated_book();
        let text = |key: &str| {
            lang[key]
                .as_str()
                .unwrap_or_else(|| panic!("no lang {key}"))
        };
        for category in &book.categories {
            text(&category.name);
            text(&category.description);
        }
        for entry in &book.entries {
            text(&entry.name);
            for page in &entry.pages {
                page.title.iter().for_each(|key| {
                    text(key);
                });
                let body = page.text.as_deref().map(text).unwrap_or_default();
                for token in tokenize(body) {
                    if let Token::Word(Run {
                        link: Some(link), ..
                    }) = token
                    {
                        assert!(book.entry_index(&link).is_some(), "{}: {link}", entry.id);
                    }
                }
                use PageKind::*;
                if let Crafting(ids) | CraftingMulti(ids) | Apothecary(ids) | Infusion(ids)
                | RunicAltar(ids) | TerraPlate(ids) | ElvenTrade(ids) = &page.kind
                {
                    for id in ids {
                        assert!(book.recipes.contains_key(id), "{}: {id}", entry.id);
                    }
                }
            }
        }
        for (id, recipe) in &book.recipes {
            let choices: Vec<&Choice> = match recipe {
                Recipe::Grid { cells, .. } => cells.iter().flatten().flatten().collect(),
                Recipe::Apothecary {
                    inputs, reagent, ..
                } => inputs.iter().flatten().chain(reagent).collect(),
                Recipe::Infusion { input, .. } => input.iter().collect(),
                Recipe::RunicAltar { inputs, .. }
                | Recipe::TerraPlate { inputs, .. }
                | Recipe::ElvenTrade { inputs, .. } => inputs.iter().flatten().collect(),
            };
            assert!(
                !choices
                    .iter()
                    .any(|c| matches!(c, Choice::Tag(t) if t.starts_with("forge:"))),
                "{id} names a Forge tag"
            );
        }

        let order: Vec<&str> = book.categories.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            order[order.len() - 4..],
            ["tools", "baubles", "alfhomancy", "misc"]
        );
        let entry = |id: &str| {
            &book.entries[book
                .entry_index(id)
                .unwrap_or_else(|| panic!("no entry {id}"))]
        };
        for id in [
            "mana/mana_tablet",
            "mana/mana_mirror",
            "baubles/mana_ring",
            "baubles/aura_ring",
            "tools/mana_gear",
            "tools/manaweave",
            "tools/glass_pick",
        ] {
            assert_eq!(entry(id).category, id.split('/').next().unwrap());
        }
        for id in ["baubles/mana_ring", "baubles/aura_ring"] {
            let first = text(entry(id).pages[0].text.as_deref().unwrap());
            assert!(first.contains("inventory or off hand"), "{id}: {first}");
        }
        let pool = &entry("mana/pool").pages;
        assert!(
            pool.iter()
                .any(|p| p.text.as_deref() == Some("botania.page.poolCharging.port"))
        );
        let mut later: std::slice::Iter<'_, Page> = pool.iter();
        for kind in [
            PageKind::Infusion(vec!["botania:mana_infusion/mana_string".into()]),
            PageKind::Crafting(vec!["botania:cobweb".into()]),
            PageKind::Infusion(vec!["botania:mana_infusion/mana_cookie".into()]),
        ] {
            assert!(
                later.any(|page| page.kind == kind),
                "{kind:?} in order, later pages may follow"
            );
        }
    }

    #[test]
    fn the_generated_book_holds_the_slice_8_alfheim_pages() {
        let (book, lang) = generated_book();
        let entry = |id: &str| {
            &book.entries[book
                .entry_index(id)
                .unwrap_or_else(|| panic!("no entry {id}"))]
        };
        for id in [
            "alfhomancy/intro",
            "alfhomancy/elf_resources",
            "alfhomancy/elven_lore",
            "alfhomancy/elf_message",
            "mana/dreamwood_spreader",
            "tools/elf_gear",
            "tools/rainbow_rod",
            "misc/head_creating",
            "misc/decorative_blocks",
        ] {
            assert_eq!(entry(id).category, id.split('/').next().unwrap(), "{id}");
        }
        let intro = entry("alfhomancy/intro");
        let layout = &intro.pages[4];
        assert_eq!(layout.kind, PageKind::Text);
        assert_eq!(layout.title.as_deref(), Some("botania.page.aIntro4"));
        assert_eq!(layout.text.as_deref(), Some("botania.page.aIntro4.port"));
        let layout = lang["botania.page.aIntro4.port"].as_str().unwrap();
        assert!(layout.contains("five blocks wide and five tall") && layout.contains("3x3"));
        let trades: Vec<&Page> = entry("alfhomancy/elf_resources")
            .pages
            .iter()
            .filter(|p| matches!(p.kind, PageKind::ElvenTrade(_)))
            .collect();
        assert_eq!(trades.len(), 6);
        let lore: Vec<&PageKind> = entry("alfhomancy/elf_message")
            .pages
            .iter()
            .map(|p| &p.kind)
            .collect();
        assert_eq!(lore[0], &PageKind::Lore(Paper::ElvenGarde));
        assert!(
            lore[1..]
                .iter()
                .zip([Paper::Right, Paper::Left].into_iter().cycle())
                .all(|(kind, paper)| **kind == PageKind::Lore(paper))
        );
        assert_eq!(
            entry("misc/head_creating").pages[3].kind,
            PageKind::RunicAltar(vec!["botania:runic_altar/head".into()])
        );
        assert!(matches!(
            book.recipes["botania:runic_altar/head"],
            Recipe::RunicAltar { mana: 22_500, .. }
        ));
    }

    #[test]
    fn long_entry_lists_spill_onto_further_spreads() {
        let count = ROWS * 3 + 1;
        let mut files = vec![(
            "categories/basics".to_owned(),
            serde_json::json!({"name": "b", "description": "d"}),
        )];
        files.extend((0..count).map(|n| {
            (
                format!("entries/basics/e{n:02}"),
                serde_json::json!({"name": format!("n{n:02}"), "category": "basics", "pages": []}),
            )
        }));
        let files: Vec<(&str, Value)> =
            files.iter().map(|(p, v)| (p.as_str(), v.clone())).collect();
        let (book, _) = book_of(&files);
        let size = [480.0, 270.0];
        for view in [View::Index, View::Category(0)] {
            let mut nav = Nav::default();
            nav.open(view);
            let mut opened = Vec::new();
            loop {
                let f = frame(&book, &nav, &FakeLook, size, [0.0, 0.0]);
                assert_eq!(f.spreads, 3, "one page of rows, two, then the rest");
                for (rect, action) in &f.hits {
                    assert!(rect[1] + rect[3] <= 39.0 + PAGE_H, "{rect:?}");
                    if let Action::Open(View::Entry(i)) = action {
                        opened.push(*i);
                    }
                }
                let turns = |t| f.hits.iter().any(|h| h.1 == Action::Turn(t));
                assert_eq!(turns(-1), nav.spread > 0);
                assert_eq!(turns(1), nav.spread < 2);
                if !nav.turn(1, f.spreads) {
                    break;
                }
            }
            assert_eq!(opened, (0..count).collect::<Vec<_>>(), "{view:?}");
        }
    }
}
