//! The Lexica Botania (`LexicaBotaniaItem`) and its built-in book screen (s4.md §4, D1 simple; lane s4-lexicon).
//!
//! The book's categories, entries and recipe copies are assets under `assets/<ns>/lexicon/` (content/s4-lexicon.toml),
//! read by a client reload listener into [`Book`]. The screen is a mod screen drawn on `textures/gui/lexicon.png` as a
//! two-page spread: [`frame`] lays the current [`View`] out into draw commands and click targets, and [`Nav`] moves
//! between views.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, RwLock};
use std::time::Instant;

use mod_api::serde_json::{self, Map, Value};
use mod_api::{
    AddClientReloadListenersEvent, ClientHost, ClientReloadContext, ClientReloadListener,
    ClientReloadListenerContext, FileToIdConverter, Flow, GuiBlitRegion, GuiCanvas, GuiDrawError,
    HostSide, Identifier, InteractionResult, ItemKey, ItemPart, ItemStack, Registrar,
    RegistrationContext, ReloadResourceError, ScreenClosingEvent, ScreenInitPostEvent,
    ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent, ScreenMouseScrolledPreEvent,
    ScreenRenderPostEvent, SoundPlay, SoundSource, TagMembers, Text, UseItemEvent,
};

use mod_api::client::hud_layout::PoseOp;

use crate::module::BotaniaModule;
use crate::recipes::core::{respell_ingredient, respell_result};

/// `botania:lexicon`.
pub const ID: &str = "botania:lexicon";
const MOD_ID: &str = "botania";
const OPEN_SOUND: &str = "botania:lexicon_open";
const PAGE_SOUND: &str = "botania:lexicon_page";
const TEXTURE: &str = "botania:textures/gui/lexicon.png";
const TITLE: &str = "item.botania.lexicon";
const LANDING: &str = "botania.landing";
const INDEX: &str = "botania.lexicon.index";
const INDEX_DESCRIPTION: &str = "botania.lexicon.index.description";

/// One page of `lexicon.png` (`[0, 0, 146, 180]`); the spread is a mirrored copy and the page side by side.
const PAGE_W: f32 = 146.0;
const PAGE_H: f32 = 180.0;
/// The text column inside a page, from the page's outer edge and top.
const INSET_X: f32 = 14.0;
const INSET_Y: f32 = 12.0;
const TEXT_W: f32 = 116.0;
const TEXT_H: f32 = 152.0;
const LINE_H: f32 = 10.0;
const ROW_H: f32 = 11.0;
const TEXT_ARGB: u32 = 0xFF00_0000;
/// The arrows on `lexicon.png` (old `GuiButtonPage`/`GuiButtonBack`): `[u, v]` normal and hovered, 18 × 10.
const NEXT_UV: [[f32; 2]; 2] = [[0.0, 180.0], [18.0, 180.0]];
const PREV_UV: [[f32; 2]; 2] = [[0.0, 190.0], [18.0, 190.0]];
const BACK_UV: [[f32; 2]; 2] = [[36.0, 189.0], [36.0, 180.0]];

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
        mana: u32,
        output: (String, u32),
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
    Infusion(Vec<String>),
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

impl Recipe {
    /// A jar recipe: vanilla shaped/shapeless (Garden of Glass alternations read their `base`, as the port loads
    /// them), `botania:twig_wand` (shaped), `botania:petal_apothecary` and `botania:mana_infusion`.
    pub fn parse(json: &Value) -> Result<Self, String> {
        let mut object = json.as_object().ok_or("recipe is not an object")?;
        if let Some(base) = object.get("base").and_then(Value::as_object) {
            object = base;
        }
        let kind = str_field(object, "type")?;
        if kind == "botania:petal_apothecary" {
            let inputs = object
                .get("ingredients")
                .and_then(Value::as_array)
                .ok_or("missing array `ingredients`")?;
            return Ok(Self::Apothecary {
                inputs: inputs.iter().map(ingredient).collect::<Result<_, _>>()?,
                reagent: ingredient(object.get("reagent").ok_or("missing `reagent`")?)?,
                output: output(object.get("output").ok_or("missing `output`")?)?,
            });
        }
        if kind == "botania:mana_infusion" {
            let mana = object
                .get("mana")
                .and_then(Value::as_u64)
                .ok_or("missing `mana`")?;
            return Ok(Self::Infusion {
                input: ingredient(object.get("input").ok_or("missing `input`")?)?,
                mana: u32::try_from(mana).map_err(|_| "`mana` too large")?,
                output: output(object.get("output").ok_or("missing `output`")?)?,
            });
        }
        let result = output(object.get("result").ok_or("missing `result`")?)?;
        let mut cells = vec![None; 9];
        if let Some(pattern) = object.get("pattern") {
            let rows = pattern.as_array().ok_or("`pattern` is not an array")?;
            let key = object
                .get("key")
                .and_then(Value::as_object)
                .ok_or("missing `key`")?;
            if rows.len() > 3 {
                return Err("pattern taller than 3".into());
            }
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
        } else {
            let inputs = object
                .get("ingredients")
                .and_then(Value::as_array)
                .ok_or("missing `pattern` or `ingredients`")?;
            if inputs.len() > 9 {
                return Err("more than 9 ingredients".into());
            }
            for (cell, json) in cells.iter_mut().zip(inputs) {
                *cell = Some(ingredient(json)?);
            }
        }
        Ok(Self::Grid {
            cells,
            output: result,
        })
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
    let tokens = tokenize(text);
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
    lines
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

/// What the book shows. `Entry::spread` counts two-page spreads from 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Landing,
    Index,
    Category(usize),
    Entry {
        entry: usize,
        spread: usize,
    },
}

/// The current view and the way back, as Patchouli's back button walks it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Nav {
    pub view: View,
    history: Vec<View>,
}

impl Nav {
    /// Go to `view`, remembering where from.
    pub fn open(&mut self, view: View) -> bool {
        if view == self.view {
            return false;
        }
        self.history.push(self.view);
        self.view = view;
        true
    }

    /// Back to the previous view, else up to the landing page. False on the landing page with no history.
    pub fn back(&mut self) -> bool {
        match self.history.pop() {
            Some(view) => self.view = view,
            None if self.view != View::Landing => self.view = View::Landing,
            None => return false,
        }
        true
    }

    /// Turn `delta` spreads within an entry of `spreads` spreads; false at either end or outside an entry.
    pub fn turn(&mut self, delta: isize, spreads: usize) -> bool {
        let View::Entry { entry, spread } = self.view else {
            return false;
        };
        match spread.checked_add_signed(delta).filter(|&s| s < spreads) {
            Some(s) if s != spread => {
                self.view = View::Entry { entry, spread: s };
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
    },
    Text {
        text: String,
        at: [f32; 2],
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

/// One page's worth of laid-out content: a header (title and picture) of `header` pixels, then lines of text.
struct Sheet<'a> {
    page: Option<&'a Page>,
    first: bool,
    lines: Vec<Vec<Run>>,
}

/// Split an entry's pages into page-sized sheets: a page's text continues on further sheets when it overflows.
fn sheets<'a>(
    book: &Book,
    entry: &'a Entry,
    measure: &dyn Fn(&str) -> f32,
    tr: &dyn Fn(&str) -> String,
) -> Vec<Sheet<'a>> {
    let mut out = Vec::new();
    for (n, page) in entry.pages.iter().enumerate() {
        let header = header_height(book, page) + if n == 0 { 14.0 } else { 0.0 };
        let mut lines = page
            .text
            .as_deref()
            .map(|key| wrap(&tr(key), TEXT_W, measure))
            .unwrap_or_default();
        let mut room = ((TEXT_H - header) / LINE_H).max(0.0) as usize;
        let mut first = true;
        loop {
            let rest = lines.split_off(room.min(lines.len()));
            out.push(Sheet {
                page: first.then_some(page),
                first: first && n == 0,
                lines,
            });
            if rest.is_empty() {
                break;
            }
            lines = rest;
            room = (TEXT_H / LINE_H) as usize;
            first = false;
        }
    }
    out
}

fn recipe_height(recipe: Option<&Recipe>) -> f32 {
    match recipe {
        Some(Recipe::Grid { .. }) => 60.0,
        Some(Recipe::Apothecary { .. }) => 92.0,
        Some(Recipe::Infusion { .. }) => 30.0,
        None => 0.0,
    }
}

fn header_height(book: &Book, page: &Page) -> f32 {
    let title = if page.title.is_some() { 12.0 } else { 0.0 };
    let body: f32 = match &page.kind {
        PageKind::Text => 0.0,
        PageKind::Image(_) => 104.0,
        PageKind::Crafting(ids) | PageKind::Apothecary(ids) | PageKind::Infusion(ids) => ids
            .iter()
            .map(|id| recipe_height(book.recipes.get(id)))
            .sum(),
        PageKind::CraftingMulti(ids) => {
            recipe_height(ids.first().and_then(|id| book.recipes.get(id)))
        }
    };
    title + body
}

/// The host side of a frame: translation, text width, the clock, and the current choice of a tag.
pub trait Look {
    fn tr(&self, key: &str) -> String;
    fn width(&self, text: &str) -> f32;
    /// Whole seconds since the book opened, for cycling recipes and tag members.
    fn tick(&self) -> usize;
    /// The item to show for `choices` this second.
    fn pick(&self, choices: &[Choice]) -> Option<Shown>;
}

struct Frame {
    cmds: Vec<Cmd>,
    hits: Vec<([f32; 4], Action)>,
    spreads: usize,
}

impl Frame {
    fn text(&mut self, text: String, at: [f32; 2]) {
        self.cmds.push(Cmd::Text { text, at });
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

    fn centered(&mut self, look: &dyn Look, text: &str, x: f32, y: f32) {
        let w = look.width(text);
        self.text(format!("§r§0§l{text}"), [x + (TEXT_W - w) / 2.0, y]);
    }

    fn lines(&mut self, book: &Book, lines: &[Vec<Run>], x: f32, mut y: f32, look: &dyn Look) {
        for line in lines {
            let mut cx = x;
            for run in line {
                let target = run.link.as_deref().and_then(|l| book.entry_index(l));
                let w = look.width(&run.text);
                if let Some(entry) = target {
                    self.hits.push((
                        [cx, y, w, LINE_H],
                        Action::Open(View::Entry { entry, spread: 0 }),
                    ));
                }
                self.text(
                    format!("{}{}", codes(run.style, target.is_some()), run.text),
                    [cx, y],
                );
                cx += w;
            }
            y += LINE_H;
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

    fn recipe(&mut self, look: &dyn Look, recipe: &Recipe, x: f32, y: f32) {
        let cx = x + TEXT_W / 2.0;
        match recipe {
            Recipe::Grid { cells, output } => {
                let gx = cx - 46.0;
                for (i, cell) in cells.iter().enumerate() {
                    let at = [gx + (i % 3) as f32 * 18.0, y + 2.0 + (i / 3) as f32 * 18.0];
                    self.cmds.push(Cmd::Fill {
                        rect: [at[0] - 1.0, at[1] - 1.0, 18.0, 18.0],
                        argb: 0x30_00_00_00,
                    });
                    self.item(cell.as_deref().and_then(|c| look.pick(c)), at, 1);
                }
                self.text("§r§8→".into(), [gx + 60.0, y + 22.0]);
                let at = [gx + 76.0, y + 20.0];
                self.cmds.push(Cmd::Fill {
                    rect: [at[0] - 1.0, at[1] - 1.0, 18.0, 18.0],
                    argb: 0x30_00_00_00,
                });
                self.item(Some(Shown::Id(output.0.clone())), at, output.1);
            }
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
                let centre = [cx - 8.0, y + 52.0];
                self.item(look.pick(reagent), centre, 1);
                let n = inputs.len().max(1) as f32;
                for (i, input) in inputs.iter().enumerate() {
                    let angle = std::f32::consts::TAU * i as f32 / n - std::f32::consts::FRAC_PI_2;
                    let at = [
                        centre[0] + 30.0 * angle.cos(),
                        centre[1] + 30.0 * angle.sin(),
                    ];
                    self.item(look.pick(input), at, 1);
                }
            }
            Recipe::Infusion {
                input,
                mana,
                output,
            } => {
                self.item(look.pick(input), [cx - 42.0, y + 2.0], 1);
                self.item(
                    Some(Shown::Id("botania:mana_pool".into())),
                    [cx - 8.0, y + 2.0],
                    1,
                );
                self.item(
                    Some(Shown::Id(output.0.clone())),
                    [cx + 26.0, y + 2.0],
                    output.1,
                );
                let mana = format!("{mana} Mana");
                self.text(
                    format!("§r§3{mana}"),
                    [cx - look.width(&mana) / 2.0, y + 19.0],
                );
            }
        }
    }

    fn header(&mut self, book: &Book, look: &dyn Look, page: &Page, x: f32, mut y: f32) -> f32 {
        if let Some(title) = &page.title {
            self.centered(look, &look.tr(title), x, y);
            y += 12.0;
        }
        let ids = match &page.kind {
            PageKind::Text => return y,
            PageKind::Image(images) => {
                if let Some(image) = images.get(look.tick() % images.len().max(1)) {
                    let dst = [x + (TEXT_W - 100.0) / 2.0, y, 100.0, 100.0];
                    self.cmds.push(Cmd::Texture {
                        id: image.clone(),
                        dst,
                        region: ([0.0, 0.0], [200, 200], [256, 256]),
                    });
                }
                return y + 104.0;
            }
            PageKind::CraftingMulti(ids) => ids
                .get(look.tick() % ids.len().max(1))
                .into_iter()
                .cloned()
                .collect(),
            PageKind::Crafting(ids) | PageKind::Apothecary(ids) | PageKind::Infusion(ids) => {
                ids.clone()
            }
        };
        for recipe in ids.iter().filter_map(|id| book.recipes.get(id)) {
            self.recipe(look, recipe, x, y);
            y += recipe_height(Some(recipe));
        }
        y
    }
}

/// Lay out `nav`'s view on a window `size` GUI pixels wide and high, with the pointer at `mouse`.
fn frame(book: &Book, nav: &Nav, look: &dyn Look, size: [f32; 2], mouse: [f32; 2]) -> Frame {
    let mut f = Frame {
        cmds: Vec::new(),
        hits: Vec::new(),
        spreads: 1,
    };
    let mid = (size[0] / 2.0).floor();
    let top = ((size[1] - PAGE_H - 12.0) / 2.0).floor();
    let page_region = ([0.0, 0.0], [146, 180], [256, 256]);
    let mirrored = ([146.0, 0.0], [-146, 180], [256, 256]);
    f.cmds.push(Cmd::Texture {
        id: TEXTURE.into(),
        dst: [mid - PAGE_W, top, PAGE_W, PAGE_H],
        region: mirrored,
    });
    f.cmds.push(Cmd::Texture {
        id: TEXTURE.into(),
        dst: [mid, top, PAGE_W, PAGE_H],
        region: page_region,
    });
    let left = [mid - PAGE_W + INSET_X, top + INSET_Y];
    let right = [mid + INSET_X + 2.0, top + INSET_Y];
    let measure = |s: &str| look.width(s);
    let tr = |k: &str| look.tr(k);
    match nav.view {
        View::Landing => {
            f.centered(look, &look.tr(TITLE), left[0], left[1]);
            let lines = wrap(&look.tr(LANDING), TEXT_W, &measure);
            f.lines(book, &lines, left[0], left[1] + 14.0, look);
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
            let category = match nav.view {
                View::Category(c) => book.categories.get(c),
                _ => None,
            };
            let (name, description) = match category {
                Some(c) => (look.tr(&c.name), look.tr(&c.description)),
                None => (look.tr(INDEX), look.tr(INDEX_DESCRIPTION)),
            };
            f.centered(look, &name, left[0], left[1]);
            f.lines(
                book,
                &wrap(&description, TEXT_W, &measure),
                left[0],
                left[1] + 14.0,
                look,
            );
            let index = match nav.view {
                View::Category(c) => Some(c),
                _ => None,
            };
            for (n, i) in book.listed(index, &tr).into_iter().enumerate() {
                let e = &book.entries[i];
                let at = [right[0], right[1] + n as f32 * ROW_H];
                f.row(
                    look,
                    e.icon.as_deref(),
                    &look.tr(&e.name),
                    e.priority,
                    at,
                    Action::Open(View::Entry {
                        entry: i,
                        spread: 0,
                    }),
                );
            }
        }
        View::Entry { entry, spread } => {
            if let Some(e) = book.entries.get(entry) {
                let all = sheets(book, e, &measure, &tr);
                f.spreads = all.len().div_ceil(2).max(1);
                for (sheet, origin) in all.iter().skip(spread * 2).take(2).zip([left, right]) {
                    let mut y = origin[1];
                    if sheet.first {
                        f.centered(look, &look.tr(&e.name), origin[0], y);
                        y += 14.0;
                    }
                    if let Some(page) = sheet.page {
                        y = f.header(book, look, page, origin[0], y);
                    }
                    f.lines(book, &sheet.lines, origin[0], y, look);
                }
                if spread > 0 {
                    f.button(
                        PREV_UV,
                        [mid - PAGE_W + 10.0, top + PAGE_H + 2.0],
                        mouse,
                        Action::Turn(-1),
                    );
                }
                if spread + 1 < f.spreads {
                    f.button(
                        NEXT_UV,
                        [mid + PAGE_W - 28.0, top + PAGE_H + 2.0],
                        mouse,
                        Action::Turn(1),
                    );
                }
            }
        }
    }
    if nav.view != View::Landing {
        f.button(
            BACK_UV,
            [mid - 9.0, top + PAGE_H + 2.0],
            mouse,
            Action::Back,
        );
    }
    f
}

impl Frame {
    fn button(&mut self, uv: [[f32; 2]; 2], at: [f32; 2], mouse: [f32; 2], action: Action) {
        let rect = [at[0], at[1], 18.0, 10.0];
        let hovered = contains(rect, mouse);
        let region = (uv[usize::from(hovered)], [18, 10], [256, 256]);
        self.cmds.push(Cmd::Texture {
            id: TEXTURE.into(),
            dst: rect,
            region,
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
            Cmd::Texture { id, dst, region } => match Identifier::parse(id) {
                Ok(id) => canvas.texture(
                    &id,
                    *dst,
                    GuiBlitRegion::new(region.0, region.1, region.2),
                    0xFFFF_FFFF,
                ),
                Err(_) => Ok(()),
            },
            Cmd::Text { text, at } => {
                canvas.text(&Text::literal(text.clone()), *at, TEXT_ARGB, false)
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
                let at = player.entity().position(&*host)?;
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
    use crate::recipes::core::tests::jar_json;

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
        assert!(!nav.turn(1, 3), "no pages to turn outside an entry");
        assert!(nav.open(View::Category(1)));
        assert!(nav.open(View::Entry {
            entry: 4,
            spread: 0
        }));
        assert!(!nav.turn(-1, 3));
        assert!(nav.turn(1, 3) && nav.turn(1, 3));
        assert!(!nav.turn(1, 3), "the last spread");
        assert_eq!(
            nav.view,
            View::Entry {
                entry: 4,
                spread: 2
            }
        );
        assert!(
            nav.open(View::Entry {
                entry: 7,
                spread: 0
            }),
            "a link"
        );
        assert!(nav.back());
        assert_eq!(
            nav.view,
            View::Entry {
                entry: 4,
                spread: 2
            },
            "back to the page the link was on"
        );
        assert!(nav.back());
        assert_eq!(nav.view, View::Category(1));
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
        nav.open(View::Entry {
            entry: 0,
            spread: 0,
        });
        let first = frame(&book, &nav, &FakeLook, size, [0.0, 0.0]);
        assert!(
            first.spreads >= 3,
            "the long page continues over several sheets: {}",
            first.spreads
        );
        let targets: Vec<Action> = first.hits.iter().map(|h| h.1).collect();
        assert_eq!(targets, [Action::Turn(1), Action::Back]);

        nav.turn(first.spreads as isize - 1, first.spreads);
        let last = frame(&book, &nav, &FakeLook, size, [0.0, 0.0]);
        let targets: Vec<Action> = last.hits.iter().map(|h| h.1).collect();
        assert_eq!(
            targets,
            [
                Action::Open(View::Entry {
                    entry: 0,
                    spread: 0
                }),
                Action::Turn(-1),
                Action::Back
            ]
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
}
