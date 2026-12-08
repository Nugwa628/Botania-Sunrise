//! `botania:runic_altar` (`RunicAltarRecipe`, s5.md §4.7) and its `botania:runic_altar_head` serializer (`HeadRecipe`, s8.md §9.2).
use mod_api::serde_json::{self, Value};
use mod_api::{Compound, Host, Ingredient, ItemStack, ReloadContext, Tag};

use super::core::{self, match_greedy};
use crate::content::spreader::uuid_ints;
use crate::state::{compound, key};

pub const TYPE: &str = "botania:runic_altar";
pub const HEAD_SERIALIZER: &str = "botania:runic_altar_head";

const NAME_TAG: &str = "minecraft:name_tag";
const WRITTEN_BOOK: &str = "minecraft:written_book";
const BOOK_CONTENT: &str = "minecraft:written_book_content";
const PROFILE: &str = "minecraft:profile";
const TEXTURE_URL_BASE: &str = "https://textures.minecraft.net/texture/";
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `botania:runic_altar` (`RunicAltarRecipe`).
pub struct RunicRecipe {
    pub id: String,
    pub inputs: Vec<Ingredient>,
    pub mana: i32,
    pub output: ItemStack,
    head: bool,
}

impl RunicRecipe {
    /// `RunicAltarRecipe.matches` (`AltarRecipe:52`): the filled slots, in order, against [`match_greedy`]; `HeadRecipe:87–113`.
    #[must_use]
    pub fn matches(&self, host: &dyn Host, slots: &[ItemStack]) -> bool {
        match_greedy(&self.inputs, slots, |input, slot| input.test(host, slot))
            && (!self.head || head_accepts(head_sources(host, slots)))
    }

    /// `assemble` (`HeadRecipe:119–132`): the output, a head wearing the profile its name tag or book gives.
    #[must_use]
    pub fn assemble(&self, host: &dyn Host, slots: &[ItemStack]) -> ItemStack {
        let mut output = self.output.clone();
        if self.head
            && let Some(profile) = head_sources(host, slots).next().flatten()
        {
            // Only a `minecraft:damage` entry can be refused.
            let _ = output.apply_components(&compound(vec![(PROFILE, Tag::Compound(profile))]));
        }
        output
    }
}

/// The profile each name tag or written book among the slots gives; `None` for one that gives none.
fn head_sources<'a>(
    host: &'a dyn Host,
    slots: &'a [ItemStack],
) -> impl Iterator<Item = Option<Compound>> + 'a {
    slots
        .iter()
        .filter_map(|stack| match stack.item().id(host)? {
            NAME_TAG => Some(
                stack
                    .custom_name(host)
                    .ok()
                    .flatten()
                    .and_then(|name| name_profile(&host.text_string(&name))),
            ),
            WRITTEN_BOOK => Some(written_profile(host, stack)),
            _ => None,
        })
}

/// `HeadRecipe:98–108`: a second name source, or one that gives no profile, refuses the craft.
fn head_accepts(mut sources: impl Iterator<Item = Option<Compound>>) -> bool {
    match (sources.next(), sources.next()) {
        (None, _) => true,
        (Some(source), None) => source.is_some(),
        _ => false,
    }
}

fn written_profile(host: &dyn Host, stack: &ItemStack) -> Option<Compound> {
    let content = stack.components()?.as_nbt().get(&key(BOOK_CONTENT))?;
    let (title, pages) = book_text(content)?;
    let pages = pages.iter().map(|page| {
        let text = host.text_from_nbt(page).ok().flatten();
        text.map_or_else(String::new, |text| host.text_string(&text))
    });
    book_profile(&title, pages)
}

/// The unfiltered title and page components of a `written_book_content` (26.3's `Filterable`s).
fn book_text(content: &Tag) -> Option<(String, Vec<&Tag>)> {
    fn raw(tag: &Tag) -> &Tag {
        tag.get("raw").unwrap_or(tag)
    }
    let Tag::String(title) = raw(content.get("title")?) else {
        return None;
    };
    let pages = match content.get("pages") {
        Some(Tag::List(pages)) => pages.iter().map(raw).collect(),
        _ => Vec::new(),
    };
    Some((title.to_string_lossy(), pages))
}

/// `String.isBlank`.
fn is_blank(text: &str) -> bool {
    text.chars().all(|c| match c {
        '\u{1c}'..='\u{1f}' => true,
        '\u{85}' | '\u{a0}' | '\u{2007}' | '\u{202f}' => false,
        c => c.is_whitespace(),
    })
}

/// `SkullOwner` as vanilla upgrades it to `minecraft:profile`: a name 26.3 cannot hold is left out.
fn owner(name: &str) -> Compound {
    let valid = name.len() <= 16 && name.bytes().all(|b| b.is_ascii_graphic());
    if valid {
        compound(vec![("name", Tag::String(name.into()))])
    } else {
        Compound::new()
    }
}

fn name_profile(name: &str) -> Option<Compound> {
    (!is_blank(name)).then(|| owner(name))
}

/// The alternatives of `HeadRecipe.PROFILE_PATTERN`, each matching a whole string.
#[derive(Debug, PartialEq, Eq)]
enum Texture<'a> {
    Base64(&'a str),
    Url(&'a str),
    Hash(&'a str),
}

fn profile_pattern(text: &str) -> Option<Texture<'_>> {
    let body = text.trim_end_matches('=');
    let alphabet = body.bytes().all(|b| BASE64.contains(&b));
    if body.len() >= 100 && text.len() - body.len() <= 2 && alphabet {
        Some(Texture::Base64(text))
    } else if is_mojang_url(text) {
        Some(Texture::Url(text))
    } else {
        let hex = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
        (text.len() == 64 && text.bytes().all(hex)).then_some(Texture::Hash(text))
    }
}

/// At least 50 characters, no whitespace, one `minecraft.net` or `mojang.com` subdomain and a path.
fn is_mojang_url(text: &str) -> bool {
    let Some(rest) = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
    else {
        return false;
    };
    let Some((domain, path)) = rest.split_once('/') else {
        return false;
    };
    let label = domain
        .strip_suffix(".minecraft.net")
        .or_else(|| domain.strip_suffix(".mojang.com"));
    text.chars().count() >= 50
        && !text.contains([' ', '\t', '\n', '\u{b}', '\u{c}', '\r'])
        && !["bugs", "education", "feedback"]
            .iter()
            .any(|banned| rest.starts_with(banned))
        && label.is_some_and(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        && !path.is_empty()
}

/// `parseProfileFromBook` (`HeadRecipe:137–197`): the first of two pages that matches decides, even when its payload is bad.
fn book_profile(title: &str, pages: impl IntoIterator<Item = String>) -> Option<Compound> {
    if is_blank(title) {
        return None;
    }
    let page = pages
        .into_iter()
        .take(2)
        .find(|page| profile_pattern(page).is_some())?;
    let url = match profile_pattern(&page)? {
        Texture::Hash(hash) => format!("{TEXTURE_URL_BASE}{hash}"),
        Texture::Url(url) => url.to_owned(),
        Texture::Base64(payload) => payload_skin_url(payload)?,
    };
    Some(skin_profile(title, &url))
}

/// The skin URL of a base64 textures payload; it must itself be a Mojang URL.
fn payload_skin_url(payload: &str) -> Option<String> {
    let json = String::from_utf8_lossy(&base64_decode(payload)?).into_owned();
    let json: Value = serde_json::from_str(&strict_json(&json)).ok()?;
    let url = json.pointer("/textures/SKIN/url")?.as_str()?;
    matches!(profile_pattern(url), Some(Texture::Url(_))).then(|| url.to_owned())
}

/// Gson's lenient bare keys and single quotes, which upstream's own heads use, as strict JSON.
fn strict_json(lenient: &str) -> String {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut out = String::with_capacity(lenient.len());
    let mut rest = lenient;
    while let Some(first) = rest.chars().next() {
        if first == '"' || first == '\'' {
            out.push('"');
            let mut chars = rest[1..].chars();
            while let Some(c) = chars.next() {
                match c {
                    c if c == first => {
                        out.push('"');
                        break;
                    }
                    '\\' => match chars.next() {
                        Some('\'') => out.push('\''),
                        escaped => {
                            out.push('\\');
                            out.extend(escaped);
                        }
                    },
                    '"' => out.push_str("\\\""),
                    c => out.push(c),
                }
            }
            rest = chars.as_str();
        } else if word(first) {
            let end = rest.find(|c| !word(c)).unwrap_or(rest.len());
            let (token, tail) = rest.split_at(end);
            if tail.trim_start().starts_with(':') {
                out.extend(["\"", token, "\""]);
            } else {
                out.push_str(token);
            }
            rest = tail;
        } else {
            out.push(first);
            rest = &rest[first.len_utf8()..];
        }
    }
    out
}

/// A head's profile for a skin URL; the payload is strict JSON, the only form the engine's skin reader takes.
fn skin_profile(title: &str, url: &str) -> Compound {
    let json = format!(
        r#"{{"textures":{{"SKIN":{{"url":{}}}}}}}"#,
        Value::from(url)
    );
    let value = base64_encode(json.as_bytes());
    let id = uuid_ints(name_uuid(value.as_bytes())).to_vec();
    let property = compound(vec![
        ("name", Tag::String("textures".into())),
        ("value", Tag::String(value.as_str().into())),
    ]);
    let mut profile = owner(title);
    profile.insert(key("id"), Tag::IntArray(id));
    profile.insert(key("properties"), Tag::List(vec![Tag::Compound(property)]));
    profile
}

fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let mut word = [0; 4];
        word[1..=chunk.len()].copy_from_slice(chunk);
        let word = u32::from_be_bytes(word);
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                char::from(BASE64[(word >> (18 - 6 * i) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

/// `Base64.getDecoder`: padding may be left off, but any `=` must complete its group.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let body = text.trim_end_matches('=');
    if body.len() % 4 == 1 || (body.len() < text.len() && !text.len().is_multiple_of(4)) {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    let (mut bits, mut held) = (0_u32, 0);
    for byte in body.bytes() {
        let digit = BASE64.iter().position(|&b| b == byte)?;
        bits = bits << 6 | u32::try_from(digit).ok()?;
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
        }
    }
    Some(out)
}

/// `UUID.nameUUIDFromBytes`; `mod_api` exports no MD5.
fn name_uuid(bytes: &[u8]) -> u128 {
    let mut digest = md5(bytes);
    digest[6] = digest[6] & 0x0f | 0x30;
    digest[8] = digest[8] & 0x3f | 0x80;
    u128::from_be_bytes(digest)
}

/// RFC 1321.
fn md5(input: &[u8]) -> [u8; 16] {
    const SHIFTS: [[u32; 4]; 4] = [
        [7, 12, 17, 22],
        [5, 9, 14, 20],
        [4, 11, 16, 23],
        [6, 10, 15, 21],
    ];
    let mut data = input.to_vec();
    data.push(0x80);
    data.resize((data.len() + 8).next_multiple_of(64) - 8, 0);
    data.extend((input.len() as u64).wrapping_mul(8).to_le_bytes());
    let mut state: [u32; 4] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    for block in data.as_chunks::<64>().0 {
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..64 {
            let (mix, word) = match i / 16 {
                0 => (b & c | !b & d, i),
                1 => (d & b | !d & c, (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), 7 * i % 16),
            };
            let sine = (((i + 1) as f64).sin().abs() * 4_294_967_296.0) as u32;
            let word = std::array::from_fn(|byte| block[4 * word + byte]);
            let sum = a
                .wrapping_add(mix)
                .wrapping_add(sine)
                .wrapping_add(u32::from_le_bytes(word));
            let next = b.wrapping_add(sum.rotate_left(SHIFTS[i / 16][i % 4]));
            (a, b, c, d) = (d, next, b, c);
        }
        for (total, part) in state.iter_mut().zip([a, b, c, d]) {
            *total = total.wrapping_add(part);
        }
    }
    std::array::from_fn(|i| state[i / 4].to_le_bytes()[i % 4])
}

/// The file's fields in 26.3 spelling, before the host resolves them.
pub(crate) struct Raw {
    pub inputs: Vec<Value>,
    pub mana: i32,
    pub output: Value,
    pub head: bool,
}

impl Raw {
    /// `RunicAltarRecipe.Serializer.fromJson` (and `HeadRecipe`'s): `output`, `ingredients`, `mana`.
    pub(crate) fn parse(json: &Value) -> Result<Self, String> {
        let object = json.as_object().ok_or("recipe is not an object")?;
        let inputs = object
            .get("ingredients")
            .and_then(Value::as_array)
            .ok_or("missing array `ingredients`")?
            .iter()
            .map(core::respell_ingredient)
            .collect::<Result<Vec<_>, _>>()?;
        let slots = super::apothecary::MAX_INPUTS;
        if inputs.is_empty() || inputs.len() > slots {
            return Err(format!("{} ingredients, 1 to {slots}", inputs.len()));
        }
        // A zero cost would read as the idle altar's `manaToGet`.
        let mana = object
            .get("mana")
            .and_then(Value::as_i64)
            .and_then(|mana| i32::try_from(mana).ok())
            .filter(|mana| *mana > 0)
            .ok_or("`mana` is not a positive int")?;
        let output = core::respell_result(object.get("output").ok_or("missing `output`")?)?;
        Ok(Self {
            inputs,
            mana,
            output,
            head: object.get("type").and_then(Value::as_str) == Some(HEAD_SERIALIZER),
        })
    }
}

pub(crate) fn check(json: &Value) -> Result<(), String> {
    Raw::parse(json).map(|_| ())
}

pub(crate) fn decode(cx: &dyn ReloadContext, id: &str, json: &Value) -> Option<RunicRecipe> {
    let raw = Raw::parse(json).ok()?;
    Some(RunicRecipe {
        id: id.to_owned(),
        inputs: raw
            .inputs
            .iter()
            .map(|input| core::ingredient(cx, input))
            .collect::<Option<_>>()?,
        mana: raw.mana,
        output: core::result(cx, &raw.output)?,
        head: raw.head,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipes::core::tests::{jar_json, jar_recipes};

    const RUNES: [(&str, i32, u64); 16] = [
        ("water", 5200, 2),
        ("fire", 5200, 2),
        ("earth", 5200, 2),
        ("air", 5200, 2),
        ("spring", 8000, 1),
        ("summer", 8000, 1),
        ("autumn", 8000, 1),
        ("winter", 8000, 1),
        ("mana", 8000, 1),
        ("lust", 12000, 1),
        ("gluttony", 12000, 1),
        ("greed", 12000, 1),
        ("sloth", 12000, 1),
        ("wrath", 12000, 1),
        ("envy", 12000, 1),
        ("pride", 12000, 1),
    ];

    fn jar(name: &str) -> Raw {
        let json = jar_json(&format!("data/botania/recipes/runic_altar/{name}.json"));
        assert_eq!(json["type"], TYPE, "{name}");
        Raw::parse(&json).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// An ingredient accepts a slot named by one of its spellings.
    fn accepts(input: &Value, slot: &&str) -> bool {
        match input {
            Value::Array(ids) => ids.iter().any(|id| id.as_str() == Some(*slot)),
            _ => input.as_str() == Some(*slot),
        }
    }

    #[test]
    fn the_jar_has_the_sixteen_rune_recipes_and_the_head() {
        let all = jar_recipes("runic_altar");
        assert_eq!(all.iter().filter(|(_, j)| j["type"] == TYPE).count(), 16);
        assert_eq!(all.len(), 17);
        for (rune, mana, count) in RUNES {
            let raw = jar(rune);
            assert_eq!(raw.mana, mana, "{rune}");
            assert_eq!(raw.output["id"], format!("botania:rune_{rune}"));
            assert_eq!(raw.output["count"], count, "{rune}");
            assert!(!raw.head, "{rune}");
        }
        let json = jar_json("data/botania/recipes/runic_altar/head.json");
        assert_eq!(json["type"], HEAD_SERIALIZER);
        let head = Raw::parse(&json).expect("head parses");
        assert!(head.head);
        assert_eq!((head.mana, head.inputs.len()), (22500, 5));
        assert_eq!(head.output["id"], "minecraft:player_head");
        assert_eq!(head.output["count"], 1);
    }

    #[test]
    fn the_head_takes_a_name_tag_or_a_written_book() {
        let json = jar_json("data/botania/recipes/runic_altar/head.json");
        let head = Raw::parse(&json).expect("head parses");
        let rest = [
            "minecraft:skeleton_skull",
            "botania:pixie_dust",
            "minecraft:prismarine_crystals",
            "minecraft:golden_apple",
        ];
        for source in [NAME_TAG, WRITTEN_BOOK] {
            let mut slots = rest.to_vec();
            slots.push(source);
            assert!(match_greedy(&head.inputs, &slots, accepts), "{source}");
        }
        assert!(!match_greedy(&head.inputs, &rest, accepts));
        let both = [&rest[..], &[NAME_TAG, WRITTEN_BOOK]].concat();
        assert!(!match_greedy(&head.inputs, &both, accepts));
    }

    #[test]
    fn exactly_one_name_source_must_give_a_profile() {
        let good = || Some(owner("Vazkii"));
        assert!(head_accepts(std::iter::empty()));
        assert!(head_accepts([good()].into_iter()));
        assert!(!head_accepts([None].into_iter()));
        assert!(!head_accepts([good(), good()].into_iter()));
    }

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const SKIN: &str = "http://textures.minecraft.net/texture/0123456789abcdef0123456789abcdef";
    const VALUE: &str = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHBzOi8vdGV4dHVyZXMubWluZWNyYWZ0Lm5ldC90ZXh0dXJlLzAxMjM0NTY3ODlhYmNkZWYwMTIzNDU2Nzg5YWJjZGVmMDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWYifX19";

    fn pages(pages: &[&str]) -> Vec<String> {
        pages.iter().map(|&page| page.to_owned()).collect()
    }

    fn property(profile: &Compound) -> String {
        let Some(Tag::List(properties)) = profile.get(&key("properties")) else {
            panic!("no properties");
        };
        assert_eq!(properties.len(), 1);
        assert_eq!(
            properties[0].get("name"),
            Some(&Tag::String("textures".into()))
        );
        let Some(Tag::String(value)) = properties[0].get("value") else {
            panic!("no value");
        };
        value.to_string_lossy()
    }

    fn skin_of(profile: &Compound) -> String {
        payload_skin_url(&property(profile)).expect("a payload this recipe reads back")
    }

    #[test]
    fn a_name_tag_names_the_head() {
        assert_eq!(
            name_profile("Vazkii"),
            Some(compound(vec![("name", Tag::String("Vazkii".into()))]))
        );
        for blank in ["", "   ", "\t\n", "\u{1c}", "\u{3000}"] {
            assert_eq!(name_profile(blank), None, "{blank:?}");
        }
        for unholdable in ["Bob the Builder", "seventeen_letters", "Æsir", "\u{a0}"] {
            assert_eq!(
                name_profile(unholdable),
                Some(Compound::new()),
                "{unholdable:?}"
            );
        }
    }

    #[test]
    fn a_hash_page_gives_the_upstream_texture_url() {
        let profile = book_profile("Head", pages(&[HASH])).expect("profile");
        assert_eq!(profile.get(&key("name")), Some(&Tag::String("Head".into())));
        assert_eq!(property(&profile), VALUE);
        // `UUID.nameUUIDFromBytes(VALUE)`: a9de9893-15fd-3780-8e78-3c19f81affb3.
        let id = uuid_ints(0xa9de_9893_15fd_3780_8e78_3c19_f81a_ffb3);
        assert_eq!(profile.get(&key("id")), Some(&Tag::IntArray(id.to_vec())));
        assert_eq!(profile.len(), 3);
        assert_eq!(skin_of(&profile), format!("{TEXTURE_URL_BASE}{HASH}"));
    }

    #[test]
    fn a_url_page_is_kept_as_written() {
        let profile = book_profile("Head", pages(&[SKIN])).expect("profile");
        assert_eq!(skin_of(&profile), SKIN);
    }

    #[test]
    fn base64_pages_take_strict_and_lenient_payloads() {
        for json in [
            format!(
                r#"{{"timestamp":1700000000000,"profileName":"x","textures":{{"SKIN":{{"url":"{SKIN}","metadata":{{"model":"slim"}}}}}}}}"#
            ),
            format!(r#"{{textures:{{SKIN:{{url:"{SKIN}"}}}}}}"#),
            format!("{{'textures': {{'SKIN': {{'url': '{SKIN}'}}}}}}"),
        ] {
            let padded = base64_encode(json.as_bytes());
            for page in [padded.as_str(), padded.trim_end_matches('=')] {
                let profile = book_profile("Head", pages(&[page])).expect(&json);
                assert_eq!(skin_of(&profile), SKIN, "{json}");
            }
        }
        assert_eq!(
            skin_of(&book_profile("Head", pages(&[VALUE])).expect("a head's own value")),
            format!("{TEXTURE_URL_BASE}{HASH}")
        );
    }

    #[test]
    fn bad_payloads_give_no_profile_and_stop_the_search() {
        let off_site =
            format!(r#"{{"textures":{{"SKIN":{{"url":"https://example.com/{HASH}"}}}}}}"#);
        let hash_url = format!(r#"{{"textures":{{"SKIN":{{"url":"{HASH}"}}}}}}"#);
        let cape = format!(r#"{{"textures":{{"CAPE":{{"url":"{SKIN}"}}}}}}"#);
        let trailing = format!(r#"{{"textures":{{"SKIN":{{"url":"{SKIN}"}}}}}} x"#);
        for json in [off_site, hash_url, cape, trailing, "x".repeat(90)] {
            let page = base64_encode(json.as_bytes());
            assert!(page.len() >= 100, "{json}");
            assert_eq!(book_profile("Head", pages(&[&page, HASH])), None, "{json}");
        }
    }

    #[test]
    fn only_the_first_two_pages_of_a_titled_book_are_read() {
        assert!(book_profile("Head", pages(&["notes", HASH])).is_some());
        assert_eq!(book_profile("Head", pages(&["a", "b", HASH])), None);
        assert_eq!(book_profile("Head", pages(&[])), None);
        assert_eq!(book_profile("  ", pages(&[HASH])), None);
        let spaced = book_profile("A Fine Head", pages(&[HASH])).expect("profile");
        assert_eq!(spaced.get(&key("name")), None);
        assert_eq!(property(&spaced), VALUE);
    }

    #[test]
    fn the_profile_pattern_matches_whole_pages_only() {
        let b64 = "a".repeat(100);
        for page in [b64.clone(), format!("{b64}+/=="), format!("{b64}=")] {
            assert_eq!(profile_pattern(&page), Some(Texture::Base64(&page)));
        }
        for page in [
            SKIN,
            "https://account.mojang.com/a/path/long/enough/to/count",
        ] {
            assert_eq!(profile_pattern(page), Some(Texture::Url(page)));
        }
        assert_eq!(profile_pattern(HASH), Some(Texture::Hash(HASH)));
        let tail = "/a/path/long/enough/to/pass/the/length/rule";
        for page in [
            "a".repeat(99),
            format!("{b64}==="),
            format!("{b64} "),
            format!("{b64}-"),
            HASH.to_uppercase(),
            HASH[1..].to_owned(),
            format!("{HASH}0"),
            format!(" {HASH}"),
            format!("{SKIN} "),
            format!("{SKIN}\nmore"),
            "http://textures.minecraft.net/texture/ab".to_owned(),
            format!("ftp://textures.minecraft.net{tail}"),
            format!("https://bugs.mojang.com{tail}"),
            format!("https://education.minecraft.net{tail}"),
            format!("https://feedbacks.minecraft.net{tail}"),
            format!("https://minecraft.net{tail}"),
            format!("https://a.b.minecraft.net{tail}"),
            format!("https://textures.minecraft.net.example.com{tail}"),
            format!("https://textures.example.com{tail}"),
            "https://textures-long-enough-to-count.minecraft.net/".to_owned(),
        ] {
            assert_eq!(profile_pattern(&page), None, "{page:?}");
        }
    }

    #[test]
    fn book_content_is_read_unfiltered() {
        let text = |value: &str| Tag::String(value.into());
        let filtered = |value: &str| {
            Tag::Compound(compound(vec![
                ("raw", text(value)),
                ("filtered", text("***")),
            ]))
        };
        let content = Tag::Compound(compound(vec![
            ("title", filtered("Head")),
            ("author", text("a")),
            ("pages", Tag::List(vec![filtered("one"), text("two")])),
        ]));
        assert_eq!(
            book_text(&content),
            Some(("Head".to_owned(), vec![&text("one"), &text("two")]))
        );
        let bare = Tag::Compound(compound(vec![("title", text("Head"))]));
        assert_eq!(book_text(&bare), Some(("Head".to_owned(), Vec::new())));
        assert_eq!(book_text(&Tag::Compound(Compound::new())), None);
    }

    #[test]
    fn base64_and_name_uuids_match_java() {
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64_encode(plain.as_bytes()), encoded);
            assert_eq!(base64_decode(encoded), Some(plain.as_bytes().to_vec()));
        }
        assert_eq!(base64_decode("Zg"), Some(b"f".to_vec()));
        for bad in ["Z", "Zg=", "Zm9v=", "Zm9vY", "Z g="] {
            assert_eq!(base64_decode(bad), None, "{bad}");
        }
        assert_eq!(
            u128::from_be_bytes(md5(&b"1234567890".repeat(8))),
            0x57ed_f4a2_2be3_c955_ac49_da2e_2107_b67a
        );
        assert_eq!(name_uuid(b""), 0xd41d_8cd9_8f00_3204_a980_0998_ecf8_427e);
        assert_eq!(
            name_uuid("A😺漢字".as_bytes()),
            0x09bc_612d_a823_3e73_b85e_63ff_abe1_b5b4
        );
    }

    #[test]
    fn scenario_r_the_rune_of_air_matches_in_any_order_and_exactly() {
        let air = jar("air");
        let dust = "#botania:mana_dusts";
        let steel = "#botania:manasteel_ingots";
        let carpet = "#minecraft:wool_carpets";
        let all = ["minecraft:string", carpet, dust, "minecraft:feather", steel];
        assert!(match_greedy(&air.inputs, &all, accepts));
        assert!(!match_greedy(&air.inputs, &all[..4], accepts));
        let mut extra = all.to_vec();
        extra.push("minecraft:feather");
        assert!(!match_greedy(&air.inputs, &extra, accepts));
    }

    #[test]
    fn scenario_s_the_rune_of_autumn_takes_runes_and_three_leaves() {
        let autumn = jar("autumn");
        let leaves = "#minecraft:leaves";
        let slots = [
            "botania:rune_fire",
            "botania:rune_air",
            leaves,
            leaves,
            leaves,
            "minecraft:spider_eye",
        ];
        assert_eq!(autumn.mana, 8000);
        assert!(match_greedy(&autumn.inputs, &slots, accepts));
        let mut short = slots.to_vec();
        short.remove(2);
        assert!(!match_greedy(&autumn.inputs, &short, accepts));
    }

    #[test]
    fn the_rune_of_earth_takes_either_mushroom() {
        let earth = jar("earth");
        for mushroom in ["minecraft:brown_mushroom", "minecraft:red_mushroom"] {
            let slots = [
                "#botania:mana_dusts",
                "#botania:manasteel_ingots",
                "minecraft:stone",
                "minecraft:coal_block",
                mushroom,
            ];
            assert!(match_greedy(&earth.inputs, &slots, accepts), "{mushroom}");
        }
    }

    #[test]
    fn malformed_recipes_are_refused() {
        let good = jar_json("data/botania/recipes/runic_altar/air.json");
        assert!(check(&good).is_ok());
        for (field, value) in [
            ("ingredients", Value::Array(Vec::new())),
            ("ingredients", Value::Array(vec![Value::from("a:b"); 17])),
            ("mana", Value::from(0)),
            ("mana", Value::from(-5)),
            ("mana", Value::from("5200")),
            ("output", Value::from("botania:rune_air")),
        ] {
            let mut bad = good.clone();
            bad[field] = value.clone();
            assert!(check(&bad).is_err(), "{field} = {value}");
        }
    }
}
