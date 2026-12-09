#!/usr/bin/env python3
"""Regenerate assets/ and data/ from the content manifests (content/*.toml) and the pinned Botania jar.

Every file under assets/ and data/ comes from a manifest: copied byte for byte from the jar, re-spelled from a jar
file into 26.3's format, merged from several manifests (lang, tags, sounds.json), or authored in the manifest
itself. The manifest format is in docs/assets.md. Standard library only.

  tools/import_assets.py [--jar PATH] [--out DIR] [--check] [--fetch] [--list]

The jar is Botania 1.20.1-456 (Forge), pinned by SHA-256. It is never committed: it is read from $BOTANIA_JAR, or
from ~/.cache/botania-sunrise/Botania-1.20.1-456-FORGE.jar, which --fetch downloads from Modrinth and verifies.

Default: rewrite assets/ and data/ under --out (the repo root) to exactly the generated set, deleting any other
file there. --check writes nothing and exits 1 if the tree differs. --list prints each generated path and the
manifest(s) it came from.

A manifest string containing {colour} stands for 16 copies, one per DyeColor in vanilla order, so a list entry, lang
key, [[tags]] or [[files]] table, or [authored] path and body declares all 16 colours at once."""
import argparse, hashlib, json, os, re, struct, sys, tomllib, urllib.request, zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
JAR_NAME = "Botania-1.20.1-456-FORGE.jar"
JAR_SHA256 = "3cf540357c9cb5e460266b17a02617656df6cc7090a565fca2a462b1c3aba4ae"
JAR_URL = "https://cdn.modrinth.com/data/pfjLUfGv/versions/npY4sRWF/" + JAR_NAME
NS = "botania"
LANG = f"assets/{NS}/lang/en_us.json"
SOUNDS = f"assets/{NS}/sounds.json"
TREES = ("assets", "data")
TAG_DIRS = {"block": "blocks", "item": "items", "fluid": "fluids", "entity_type": "entity_types",
            "game_event": "game_events", "worldgen/biome": "worldgen/biome"}
VANILLA_RECIPES = {"minecraft:crafting_shaped", "minecraft:crafting_shapeless", "minecraft:stonecutting",
                   "minecraft:smelting", "minecraft:blasting", "minecraft:smoking", "minecraft:campfire_cooking"}
SIMPLE_KINDS = {
    "blockstates": (f"assets/{NS}/blockstates/{{}}.json", None),
    "block_models": (f"assets/{NS}/models/block/{{}}.json", None),
    "item_models": (f"assets/{NS}/models/item/{{}}.json", None),
    "textures": (f"assets/{NS}/textures/{{}}.png", None),
    "particles": (f"assets/{NS}/particles/{{}}.json", None),
    "loot_blocks": (f"data/{NS}/loot_tables/blocks/{{}}.json", f"data/{NS}/loot_table/blocks/{{}}.json"),
    "loot_tables": (f"data/{NS}/loot_tables/{{}}.json", f"data/{NS}/loot_table/{{}}.json"),
    "recipes": (f"data/{NS}/recipes/{{}}.json", f"data/{NS}/recipe/{{}}.json"),
}
DYE_COLOURS = ("white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan",
               "purple", "blue", "brown", "green", "red", "black")
COLOUR = "{colour}"
FORGE_TAGS = {"forge:dyes": "c:dyes", "forge:seeds": "c:seeds", "forge:glass/colorless": "c:glass_blocks/colorless",
              "forge:glass_panes/colorless": "c:glass_panes/colorless", "forge:glass_panes": "c:glass_panes",
              "forge:shears": "c:tools/shear", "forge:storage_blocks/quartz": "c:storage_blocks/quartz",
              "forge:armors/helmets": "minecraft:head_armor", "forge:armors/chestplates": "minecraft:chest_armor",
              "forge:armors/leggings": "minecraft:leg_armor", "forge:armors/boots": "minecraft:foot_armor",
              "forge:ingots/elementium": "c:ingots/elementium", "forge:nuggets/elementium": "c:nuggets/elementium",
              "forge:storage_blocks/elementium": "c:storage_blocks/elementium",
              "forge:gems/dragonstone": "c:gems/dragonstone", "forge:storage_blocks/dragonstone": "c:storage_blocks/dragonstone",
              "forge:is_cold": "c:is_cold", "forge:is_coniferous": "c:is_tree/coniferous", "forge:is_desert": "c:is_desert",
              "forge:is_mushroom": "c:is_mushroom", "forge:is_plains": "c:is_plains", "forge:is_snowy": "c:is_snowy",
              "forge:is_swamp": "c:is_swamp", "forge:is_underground": "c:is_underground"}
ITEM_RENAMES = {"minecraft:grass": "minecraft:short_grass"}
CUT_RECIPE_TYPES = set()
GOG = "botania:gog_alternation"
LOOT_FUNCTIONS = {"minecraft:set_count": {"count", "add"}, "minecraft:explosion_decay": set(),
                  "minecraft:enchant_randomly": set(), "minecraft:set_nbt": {"tag"}}
LOOT_CONDITIONS = {"minecraft:random_chance": {"chance"}, "minecraft:entity_properties": {"entity", "predicate"}}
LOOT_TABLE_TYPES = {"minecraft:selector": "minecraft:equipment"}
ENTITY_PREDICATES = {"type": "minecraft:entity_type", "flags": "minecraft:flags", "equipment": "minecraft:equipment",
                     "nbt": "minecraft:nbt"}
MOB_EFFECTS = {15: "minecraft:blindness", 25: "minecraft:levitation", 33: "minecraft:darkness"}
POTION_EFFECT_FLAGS = {"Ambient": "ambient", "ShowParticles": "show_particles", "ShowIcon": "show_icon"}
SNBT_TOKEN = re.compile(r'\s*([{}\[\]:,]|"(?:[^"\\]|\\.)*"|[A-Za-z0-9_.+-]+)')
FLOATING_LOADER = f"{NS}:floating_flower"
FLOATING_ISLAND = f"{NS}:block/islands/island_grass"
FLOATING_SCALE, FLOATING_LIFT = 0.5, (0.0, 0.2, 0.0)
GUARDIAN_LEFT_OUT_POOLS = {"black_lotuses", "overgrowth_seeds", "pinkinator"}
JUKEBOX_FIELDS = {"name", "sound_event", "description", "comparator_output"}
TOP_KEYS = set(SIMPLE_KINDS) | {"description", "items", "floating_item_models", "lang", "lang_authored", "tags",
                                "sounds", "files", "authored", "jukebox_songs"}


class ManifestError(Exception):
    pass


def default_jar() -> Path:
    env = os.environ.get("BOTANIA_JAR")
    return Path(env).expanduser() if env else Path.home() / ".cache/botania-sunrise" / JAR_NAME


def dumps(obj, sort=False) -> bytes:
    return (json.dumps(obj, indent=2, ensure_ascii=False, sort_keys=sort) + "\n").encode()


class Jar:
    def __init__(self, path: Path):
        if not path.is_file():
            raise ManifestError(f"no jar at {path}: set BOTANIA_JAR or run tools/import_assets.py --fetch")
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        if digest != JAR_SHA256:
            raise ManifestError(f"{path} has SHA-256 {digest}, not the pinned {JAR_SHA256}")
        self.zip = zipfile.ZipFile(path)
        self.names = set(self.zip.namelist())

    def read(self, name: str) -> bytes:
        if name not in self.names:
            raise ManifestError(f"{name} is not in the jar")
        return self.zip.read(name)

    def json(self, name: str):
        return json.loads(self.read(name))


def per_colour(value) -> list:
    """value once per DyeColor with {colour} substituted in every string, or [value] when it names no colour."""
    def sub(v, colour):
        if isinstance(v, str):
            return v.replace(COLOUR, colour)
        if isinstance(v, list):
            return [sub(x, colour) for x in v]
        if isinstance(v, dict):
            return {sub(k, colour): sub(x, colour) for k, x in v.items()}
        return v
    return [sub(value, c) for c in DYE_COLOURS] if COLOUR in json.dumps(value) else [value]


def respell_tag_id(tag: str, where: str) -> str:
    """A jar tag id in 26.3's spelling: the Forge convention tags it uses become Sunrise's built-in `c:` ones."""
    if tag.startswith("forge:"):
        if tag not in FORGE_TAGS:
            raise ManifestError(f"{where}: tag {tag} has no `c:` re-spelling; add it to FORGE_TAGS or author it")
        return FORGE_TAGS[tag]
    return tag


def respell_tag_value(value, where: str):
    """A tag file entry ("#t", "id" or {"id", "required"}) with its tag reference re-spelled."""
    rid = value["id"] if isinstance(value, dict) else value
    if rid.startswith("#"):
        rid = "#" + respell_tag_id(rid[1:], where)
    return {**value, "id": rid} if isinstance(value, dict) else rid


def namespaced(rid: str) -> str:
    """A registry id with the implicit `minecraft:` the 1.20 loot JSON may omit."""
    return rid if ":" in rid else f"minecraft:{rid}"


def is_custom(rid: str) -> bool:
    return namespaced(rid).startswith(f"{NS}:")


def strip_custom_loot(table: dict) -> dict:
    """A 1.20 loot table without `botania:` conditions and functions (code does their work, D3) and without the
    pools of unported items; a function guarded by a custom condition goes with it."""
    def clean(obj: dict) -> dict:
        out = dict(obj)
        if "conditions" in out:
            out["conditions"] = [c for c in out["conditions"] if not is_custom(c["condition"])]
        if "functions" in out:
            out["functions"] = [clean(f) for f in out["functions"]
                                if not is_custom(f["function"])
                                and not any(is_custom(c["condition"]) for c in f.get("conditions", []))]
        for key in ("conditions", "functions"):
            if key in out and not out[key]:
                del out[key]
        if "children" in out:
            out["children"] = [clean(c) for c in out["children"]]
        if "entries" in out:
            out["entries"] = [clean(e) for e in out["entries"]]
        return out

    pools = [clean(p) for p in table.get("pools", []) if p.get("name") not in GUARDIAN_LEFT_OUT_POOLS]
    return {**clean({k: v for k, v in table.items() if k != "pools"}), "pools": pools}


def respell_condition(cond: dict, where: str) -> dict:
    """A 1.20 loot condition ({"condition": id, ...}) as 26.3's {"type": id, ...}; composites recurse."""
    rest = dict(cond)
    kind = namespaced(rest.pop("condition"))
    if kind == "minecraft:alternative":
        kind = "minecraft:any_of"
    if kind in ("minecraft:any_of", "minecraft:all_of"):
        rest["terms"] = [respell_condition(t, where) for t in rest.pop("terms")]
    elif kind == "minecraft:inverted":
        rest["term"] = respell_condition(rest.pop("term"), where)
    elif kind == "minecraft:block_state_property" and rest.keys() <= {"block", "properties"}:
        kind = "minecraft:match_block"
        rest = {"blocks": rest["block"], **({"state": rest["properties"]} if "properties" in rest else {})}
    elif rest.keys() != LOOT_CONDITIONS.get(kind, set()):
        raise ManifestError(f"{where}: loot condition {kind} has fields {sorted(rest)} the re-spelling does not know")
    elif kind == "minecraft:entity_properties":
        rest["predicate"] = respell_entity_predicate(rest["predicate"], where)
    return {"type": kind, **rest}


def respell_entity_predicate(predicate: dict, where: str) -> dict:
    """1.20's fixed EntityPredicate fields as 26.3's map of sub-predicate ids."""
    if unknown := predicate.keys() - ENTITY_PREDICATES.keys():
        raise ManifestError(f"{where}: entity predicate fields {sorted(unknown)} are not re-spelled yet")
    if flags := predicate.get("flags", {}).keys() - {"is_baby"}:
        raise ManifestError(f"{where}: entity flags {sorted(flags)} are not re-spelled yet")
    for slot, item in predicate.get("equipment", {}).items():
        if item.keys() - {"items"}:
            raise ManifestError(f"{where}: entity equipment {slot} fields {sorted(item)} are not re-spelled yet")
    return {ENTITY_PREDICATES[k]: v for k, v in predicate.items()}


def parse_snbt(text: str, where: str):
    """The SNBT subset `set_nbt` uses: compounds, lists, quoted strings and suffixed numbers."""
    tokens, end = [], 0
    for m in SNBT_TOKEN.finditer(text):
        if m.start() != end:
            break
        tokens.append(m[1])
        end = m.end()
    if text[end:].strip():
        raise ManifestError(f"{where}: SNBT {text!r} does not tokenise at offset {end}")
    tokens.reverse()

    def take(expected=None):
        if not tokens or (expected is not None and tokens[-1] != expected):
            raise ManifestError(f"{where}: SNBT {text!r} is malformed")
        return tokens.pop()

    def value():
        token = take()
        if token in ("{", "["):
            close, out = ("}", {}) if token == "{" else ("]", [])
            while not tokens or tokens[-1] != close:
                if token == "{":
                    key = take()
                    take(":")
                    out[json.loads(key) if key.startswith('"') else key] = value()
                else:
                    out.append(value())
                if tokens and tokens[-1] != close:
                    take(",")
            take(close)
            return out
        if token.startswith('"'):
            return json.loads(token)
        if number := re.fullmatch(r"(-?\d+)[bBsSlL]?", token):
            return int(number[1])
        if number := re.fullmatch(r"(-?\d+(?:\.\d+)?)[fFdD]", token):
            return float(number[1])
        raise ManifestError(f"{where}: SNBT value {token!r} is not understood")

    result = value()
    if tokens:
        raise ManifestError(f"{where}: SNBT {text!r} has trailing data")
    return result


def potion_effect(effect: dict, where: str) -> dict:
    """A 1.20 `CustomPotionEffects` element (numeric id) as a 26.3 mob effect instance."""
    rest = dict(effect)
    number = rest.pop("Id", None)
    if number not in MOB_EFFECTS:
        raise ManifestError(f"{where}: potion effect id {number} is not in MOB_EFFECTS")
    if MOB_EFFECTS[number] == "minecraft:darkness":
        rest.pop("FactorCalculationData", None)
    if rest.keys() != {"Amplifier", "Duration", *POTION_EFFECT_FLAGS}:
        raise ManifestError(f"{where}: potion effect fields {sorted(rest)} are not re-spelled yet")
    return {"id": MOB_EFFECTS[number], "amplifier": rest["Amplifier"], "duration": rest["Duration"],
            **{new: bool(rest[old]) for old, new in POTION_EFFECT_FLAGS.items()}}


def components_from_nbt(snbt: str, where: str) -> dict:
    """The item components a 1.20 `set_nbt` tag stands for: armour trim, dye colour and custom potion effects."""
    tag = parse_snbt(snbt, where)
    out = {}
    if "Trim" in tag:
        trim = tag.pop("Trim")
        if trim.keys() != {"material", "pattern"}:
            raise ManifestError(f"{where}: Trim fields {sorted(trim)} are not re-spelled yet")
        out["minecraft:trim"] = trim
    if "display" in tag:
        display = tag.pop("display")
        if display.keys() != {"color"}:
            raise ManifestError(f"{where}: display fields {sorted(display)} are not re-spelled yet")
        out["minecraft:dyed_color"] = display["color"]
    if "CustomPotionEffects" in tag:
        potion = {"custom_color": tag.pop("CustomPotionColor")} if "CustomPotionColor" in tag else {}
        potion["custom_effects"] = [potion_effect(e, where) for e in tag.pop("CustomPotionEffects")]
        out["minecraft:potion_contents"] = potion
    if tag:
        raise ManifestError(f"{where}: set_nbt keys {sorted(tag)} have no component re-spelling")
    return out


def respell_number(value):
    """A 1.20 number provider: an untyped {min, max} is a uniform one in 26.3."""
    if isinstance(value, dict) and "type" not in value and value.keys() == {"min", "max"}:
        return {"type": "minecraft:uniform", **value}
    return value


def respell_function(fn: dict, where: str) -> dict:
    """A 1.20 loot function ({"function": id, ...}) as a 26.3 modifier ({"type": id, ...})."""
    rest = dict(fn)
    kind = namespaced(rest.pop("function"))
    if kind not in LOOT_FUNCTIONS or rest.keys() - LOOT_FUNCTIONS[kind] - {"conditions"}:
        raise ManifestError(f"{where}: loot function {kind} with {sorted(rest)} is not re-spelled yet")
    if kind == "minecraft:set_nbt":
        kind = "minecraft:set_components"
        rest["components"] = components_from_nbt(rest.pop("tag"), where)
    elif kind == "minecraft:enchant_randomly":
        rest["options"] = "#minecraft:on_random_loot"
    elif kind == "minecraft:set_count":
        rest["count"] = respell_number(rest["count"])
    return {"type": kind, **respell_conditions(rest, where)}


def respell_conditions(obj: dict, where: str) -> dict:
    """1.20 `functions` become one `modifier` (a list for several), `conditions` one `condition` (all_of), last."""
    out = {k: v for k, v in obj.items() if k not in ("conditions", "functions")}
    if "functions" in obj:
        mods = [respell_function(f, where) for f in obj["functions"]]
        out["modifier"] = mods[0] if len(mods) == 1 else mods
    if "conditions" in obj:
        terms = [respell_condition(c, where) for c in obj["conditions"]]
        out["condition"] = terms[0] if len(terms) == 1 else {"type": "minecraft:all_of", "terms": terms}
    return out


def respell_entry(entry: dict, where: str) -> dict:
    known = {"type", "name", "conditions", "children", "weight", "quality"}
    if entry.keys() - known - {"functions"}:
        raise ManifestError(f"{where}: loot entry fields {sorted(entry.keys() - known)} are not re-spelled yet")
    out = respell_conditions(entry, where)
    out["type"] = namespaced(out["type"])
    if out["type"] == "minecraft:loot_table":
        out["value"] = out.pop("name")
    if "children" in out:
        out["children"] = [respell_entry(c, where) for c in out["children"]]
    return out


def respell_loot(table: dict, name: str, sequence: str | None) -> dict:
    """A 1.20 loot table as 26.3 spells it; `sequence` is its `random_sequence` when the jar names none."""
    where = f"loot table {name}"
    if table.keys() - {"type", "pools", "random_sequence", "functions"}:
        raise ManifestError(f"{where}: top-level fields {sorted(table)} are not re-spelled yet")
    out = respell_conditions(table, where)
    pools = []
    for pool in table.get("pools", []):
        if pool.keys() - {"bonus_rolls", "rolls", "entries", "conditions", "functions", "name"}:
            raise ManifestError(f"{where}: pool fields {sorted(pool)} are not re-spelled yet")
        pool = respell_conditions({k: v for k, v in pool.items() if k != "name"}, where)
        for key in ("rolls", "bonus_rolls"):
            if key in pool:
                pool[key] = respell_number(pool[key])
        pool["entries"] = [respell_entry(e, where) for e in pool["entries"]]
        pools.append(pool)
    out["pools"] = pools
    if "type" in out:
        out["type"] = LOOT_TABLE_TYPES.get(out["type"], out["type"])
    if sequence is not None:
        out.setdefault("random_sequence", sequence)
    return out


def ogg_seconds(data: bytes, where: str) -> int:
    """An Ogg Vorbis stream's length in whole seconds, rounded up: the last page's granule over the sample rate."""
    header, last = data.find(b"\x01vorbis"), data.rfind(b"OggS")
    if header < 0 or last < 0:
        raise ManifestError(f"{where}: not an Ogg Vorbis file")
    rate = struct.unpack("<I", data[header + 12:header + 16])[0]
    return -(-struct.unpack("<q", data[last + 6:last + 14])[0] // rate)


def respell_item_id(item: str) -> str:
    """An item id as 26.3 spells it: ids Minecraft renamed after 1.20.1 take their new name."""
    return ITEM_RENAMES.get(item, item)


def respell_copied_ids(value):
    """A copied machine recipe with every `item`, `block` and `id` string re-spelled, otherwise in the jar's shape."""
    if isinstance(value, dict):
        return {k: respell_item_id(v) if k in ("item", "block", "id") and isinstance(v, str) else respell_copied_ids(v)
                for k, v in value.items()}
    if isinstance(value, list):
        return [respell_copied_ids(v) for v in value]
    return value


def respell_ingredient(ing, where: str):
    if isinstance(ing, list):
        ids = [respell_ingredient(i, where) for i in ing]
        if any(i.startswith("#") for i in ids):
            raise ManifestError(f"{where}: 26.3 takes a list of item ids or one tag, not a list with a tag")
        return ids
    if isinstance(ing, dict) and ing.keys() == {"item"}:
        return respell_item_id(ing["item"])
    if isinstance(ing, dict) and ing.keys() == {"tag"}:
        return "#" + respell_tag_id(ing["tag"], where)
    raise ManifestError(f"{where}: ingredient {ing} has no 26.3 spelling here")


def respell_recipe(recipe: dict, name: str) -> dict:
    where = f"recipe {name}"
    kind = recipe.get("type")
    if kind == GOG:
        raise ManifestError(f"{where}: {GOG} needs transform = \"gog_base\" (Garden of Glass is never loaded)")
    if kind not in VANILLA_RECIPES:
        raise ManifestError(f"{where}: type {kind} is not re-spelled; give transform = \"copy\" or author it")
    known = {"type", "category", "group", "key", "pattern", "result", "show_notification", "ingredients",
             "ingredient", "cookingtime", "experience", "count"}
    if recipe.keys() - known:
        raise ManifestError(f"{where}: fields {sorted(recipe.keys() - known)} are not re-spelled yet")
    out = {k: v for k, v in recipe.items() if k not in ("count", "result")}
    if "key" in out:
        out["key"] = {k: respell_ingredient(v, where) for k, v in out["key"].items()}
    if "ingredients" in out:
        out["ingredients"] = [respell_ingredient(i, where) for i in out["ingredients"]]
    if "ingredient" in out:
        out["ingredient"] = respell_ingredient(out["ingredient"], where)
    result = recipe["result"]
    if isinstance(result, str):
        result = {"item": result, **({"count": recipe["count"]} if "count" in recipe else {})}
    if result.keys() - {"item", "count"}:
        raise ManifestError(f"{where}: result fields {sorted(result)} are not re-spelled yet")
    out["result"] = dict(sorted(("id" if k == "item" else k, respell_item_id(v) if k == "item" else v)
                                for k, v in result.items()))
    return {"type": kind, **dict(sorted((k, v) for k, v in out.items() if k != "type"))}


def item_models(node: dict) -> list:
    """Every model a 26.3 item model node names, through condition, select and composite nodes."""
    found = [node["model"]] if isinstance(node.get("model"), str) else []
    children = [node.get("on_true"), node.get("on_false"), node.get("fallback")]
    children += [case.get("model") for case in node.get("cases", [])] + node.get("models", [])
    for child in children:
        if isinstance(child, dict):
            found += item_models(child)
    return found


def entries(manifest: str, kind: str, value) -> list:
    """A kind's list: each item a name, or a table {name, transform}."""
    if not isinstance(value, list):
        raise ManifestError(f"{manifest}: `{kind}` must be a list")
    out = []
    for item in (x for v in value for x in per_colour(v)):
        if isinstance(item, str):
            out.append((item, None))
        elif isinstance(item, dict) and item.keys() <= {"name", "transform"} and "name" in item:
            out.append((item["name"], item.get("transform")))
        else:
            raise ManifestError(f"{manifest}: `{kind}` entry {item!r} is not a name or {{name, transform}}")
    return out


class Build:
    def __init__(self, jar: Jar):
        self.jar = jar
        self.files = {}
        self.sources = {}
        self.lang = {}
        self.tags = {}
        self.sounds = {}
        self.songs = {}

    def put(self, path: str, data: bytes, manifest: str):
        if path in (LANG, SOUNDS):
            raise ManifestError(f"{manifest}: {path} is merged from `lang`/`sounds`; do not write it directly")
        if path in self.files and self.files[path] != data:
            raise ManifestError(f"{path}: {manifest} and {', '.join(self.sources[path])} generate different bytes")
        self.files[path] = data
        self.sources.setdefault(path, []).append(manifest)

    def resolved_model(self, rid: str, where: str) -> dict:
        """A jar block model flattened through its botania: parents, which must end at minecraft:block/block."""
        out, textures = {}, {}
        while rid.startswith(f"{NS}:"):
            model = self.jar.json(f"assets/{NS}/models/{rid.partition(':')[2]}.json")
            if unknown := model.keys() - {"parent", "textures", "elements", "ambientocclusion", "display",
                                          "gui_light", "__comment"}:
                raise ManifestError(f"{where}: model {rid} fields {sorted(unknown)} are not composed yet")
            textures = {**model.get("textures", {}), **textures}
            for key in ("elements", "ambientocclusion", "display", "gui_light"):
                if key in model:
                    out.setdefault(key, model[key])
            rid = model.get("parent", "")
        if rid != "minecraft:block/block" or "elements" not in out:
            raise ManifestError(f"{where}: model chain ends at {rid!r}, not elements under minecraft:block/block")
        return {**out, "textures": textures}

    def floating_item_model(self, manifest: str, name: str):
        """The loader's item form of block/`name`, baked: grass island plus half-size flower, flower's transforms."""
        colour = name.removesuffix("_mystical_flower")
        item = f"floating_{name}" if colour == name else f"{colour}_floating_flower"
        where = f"{manifest}: floating item model {name}"
        path = f"assets/{NS}/models/item/{item}.json"
        model = self.jar.json(path)
        if model.get("loader") != FLOATING_LOADER or model.keys() != {"parent", "loader", "flower"} \
                or model["flower"] != {"parent": f"{NS}:block/{name}"}:
            raise ManifestError(f"{where}: jar {path} is not the {FLOATING_LOADER} model of block/{name}")
        flower, island = (self.resolved_model(m, where) for m in (model["flower"]["parent"], FLOATING_ISLAND))
        if shared := flower["textures"].keys() & island["textures"].keys():
            raise ManifestError(f"{where}: flower and island both name textures {sorted(shared)}")

        def shrink(point):
            return [round(8 + (v - 8) * FLOATING_SCALE + 16 * lift, 4) for v, lift in zip(point, FLOATING_LIFT)]

        def scaled(element):
            if element.keys() - {"from", "to", "rotation", "shade", "faces"} \
                    or any("uv" not in face for face in element["faces"].values()):
                raise ManifestError(f"{where}: flower element needs explicit uv and no unknown fields to be scaled")
            out = {**element, "from": shrink(element["from"]), "to": shrink(element["to"])}
            if "rotation" in out:
                out["rotation"] = {**out["rotation"], "origin": shrink(out["rotation"]["origin"])}
            return out

        composed = {"parent": "minecraft:block/block", **flower, "textures": {**island["textures"], **flower["textures"]},
                    "elements": island["elements"] + [scaled(e) for e in flower["elements"]]}
        self.put(path, dumps(composed), manifest)

    def add_lang(self, key: str, value: str, manifest: str):
        if self.lang.get(key, (value,))[0] != value:
            raise ManifestError(f"{manifest}: lang key {key} conflicts with {self.lang[key][1]}")
        self.lang.setdefault(key, (value, manifest))

    def simple(self, manifest: str, kind: str, value):
        jar_pattern, out_pattern = SIMPLE_KINDS[kind]
        for name, transform in entries(manifest, kind, value):
            src = jar_pattern.format(name)
            dst = (out_pattern or jar_pattern).format(name)
            if kind == "loot_blocks" and transform is None:
                data = dumps(respell_loot(self.jar.json(src), name, f"{NS}:blocks/{name}"))
            elif kind == "loot_tables" and transform is None:
                data = dumps(respell_loot(self.jar.json(src), name, None))
            elif kind == "loot_tables" and transform == "strip_custom":
                data = dumps(respell_loot(strip_custom_loot(self.jar.json(src)), name, None))
            elif kind == "recipes" and transform is None:
                data = dumps(respell_recipe(self.jar.json(src), name))
            elif kind == "recipes" and transform == "gog_base":
                recipe = self.jar.json(src)
                if recipe.get("type") != GOG:
                    raise ManifestError(f"{manifest}: recipe {name} is {recipe.get('type')}, not {GOG}")
                base = recipe["base"]
                data = dumps(respell_copied_ids(base) if base.get("type", "").startswith(f"{NS}:")
                             else respell_recipe(base, name))
            elif kind == "item_models" and transform == "drop_overrides":
                model = self.jar.json(src)
                model.pop("overrides", None)
                data = dumps(model)
            elif transform in (None, "copy") or (kind == "recipes" and transform == "copy_respell"):
                data = self.jar.read(src)
                if kind == "recipes" and (cut := json.loads(data).get("type")) in CUT_RECIPE_TYPES:
                    raise ManifestError(f"{manifest}: recipe {name} is {cut}, which is not ported")
                if transform == "copy_respell":
                    data = dumps(respell_copied_ids(json.loads(data)))
            else:
                raise ManifestError(f"{manifest}: `{kind}` has no transform {transform!r}")
            self.put(dst, data, manifest)
            if kind == "textures" and src + ".mcmeta" in self.jar.names:
                self.put(dst + ".mcmeta", self.jar.read(src + ".mcmeta"), manifest)

    def jukebox_song(self, manifest: str, spec: dict):
        if not isinstance(spec, dict) or spec.keys() != JUKEBOX_FIELDS:
            raise ManifestError(f"{manifest}: a [[jukebox_songs]] entry is exactly {sorted(JUKEBOX_FIELDS)}")
        where = f"{manifest}: jukebox song {spec['name']}"
        jar_sounds = self.jar.json(SOUNDS)
        files = [s["name"] if isinstance(s, dict) else s for s in jar_sounds.get(spec["sound_event"], {}).get("sounds", [])]
        if len(files) != 1 or not files[0].startswith(f"{NS}:"):
            raise ManifestError(f"{where}: {spec['sound_event']} must be a jar sound event playing one botania: file")
        self.sound(manifest, spec["sound_event"])
        seconds = ogg_seconds(self.jar.read(f"assets/{NS}/sounds/{files[0].partition(':')[2]}.ogg"), where)
        self.songs[f"data/{NS}/jukebox_song/{spec['name']}.json"] = spec["description"]
        self.put(f"data/{NS}/jukebox_song/{spec['name']}.json", dumps({
            "comparator_output": spec["comparator_output"], "description": {"translate": spec["description"]},
            "length_in_seconds": float(seconds), "sound_event": f"{NS}:{spec['sound_event']}"}, sort=True), manifest)

    def tag(self, manifest: str, spec: dict):
        if not isinstance(spec, dict) or spec.keys() - {"registry", "tag", "values", "authored_values"} \
                or not {"registry", "tag"} <= spec.keys():
            raise ManifestError(f"{manifest}: a [[tags]] entry needs registry and tag, then values/authored_values")
        registry, tag = spec["registry"], spec["tag"]
        if registry not in TAG_DIRS:
            raise ManifestError(f"{manifest}: tag registry {registry} is not one of {sorted(TAG_DIRS)}")
        ns, _, path = tag.partition(":")
        key = (f"data/{ns}/tags/{registry}/{path}.json", f"data/{ns}/tags/{TAG_DIRS[registry]}/{path}.json")
        jar_values, picked = None, set()
        if "values" in spec:
            jar_tag = self.jar.json(key[1])
            if jar_tag.get("replace"):
                raise ManifestError(f"{manifest}: jar tag {tag} replaces; author it instead")
            jar_values = [respell_tag_value(v, f"{manifest}: jar tag {tag}") for v in jar_tag["values"]]
            wanted = spec["values"]
            if wanted == "*":
                picked = {json.dumps(v, sort_keys=True) for v in jar_values}
            else:
                picked = {json.dumps(v, sort_keys=True) for v in wanted}
                missing = picked - {json.dumps(v, sort_keys=True) for v in jar_values}
                if missing:
                    raise ManifestError(f"{manifest}: {sorted(missing)} not in the jar's {tag}; use authored_values (jar `#forge:` entries read as their `#c:` re-spelling)")
        entry = self.tags.setdefault(key[0], {"registry": registry, "jar": None, "picked": set(), "authored": set(),
                                              "by": set()})
        if jar_values is not None:
            entry["jar"] = jar_values
        entry["picked"] |= picked
        entry["authored"] |= set(spec.get("authored_values", []))
        entry["by"].add(manifest)

    def sound(self, manifest: str, event: str):
        jar_sounds = self.jar.json(SOUNDS)
        if event not in jar_sounds:
            raise ManifestError(f"{manifest}: sound event {event} is not in the jar's sounds.json")
        self.sounds[event] = (jar_sounds[event], manifest)
        for s in self.sounds[event][0]["sounds"]:
            s = {"name": s} if isinstance(s, str) else s
            ns, _, path = s["name"].partition(":")
            if s.get("type", "file") == "file" and ns == NS:
                ogg = f"assets/{NS}/sounds/{path}.ogg"
                self.put(ogg, self.jar.read(ogg), manifest)

    def manifest(self, path: Path):
        name = path.relative_to(ROOT).as_posix() if path.is_relative_to(ROOT) else path.name
        with path.open("rb") as f:
            m = tomllib.load(f)
        unknown = m.keys() - TOP_KEYS
        if unknown:
            raise ManifestError(f"{name}: unknown keys {sorted(unknown)}")
        for kind in SIMPLE_KINDS:
            if kind in m:
                self.simple(name, kind, m[kind])
        for item, transform in entries(name, "items", m.get("items", [])):
            if transform is not None:
                raise ManifestError(f"{name}: `items` takes no transform")
            self.put(f"assets/{NS}/items/{item}.json",
                     dumps({"model": {"type": "minecraft:model", "model": f"{NS}:item/{item}"}}), name)
        for flower, transform in entries(name, "floating_item_models", m.get("floating_item_models", [])):
            if transform is not None:
                raise ManifestError(f"{name}: `floating_item_models` takes no transform")
            self.floating_item_model(name, flower)
        if m.get("lang"):
            jar_lang = self.jar.json(LANG)
            for key in (k for spec in m["lang"] for k in per_colour(spec)):
                if key not in jar_lang:
                    raise ManifestError(f"{name}: lang key {key} is not in the jar; put it in lang_authored")
                self.add_lang(key, jar_lang[key], name)
        for key, value in (kv for pair in m.get("lang_authored", {}).items() for kv in per_colour(list(pair))):
            self.add_lang(key, value, name)
        for spec in (s for spec in m.get("tags", []) for s in per_colour(spec)):
            self.tag(name, spec)
        for event in m.get("sounds", []):
            self.sound(name, event)
        for spec in m.get("jukebox_songs", []):
            self.jukebox_song(name, spec)
        for spec in (s for spec in m.get("files", []) for s in per_colour(spec)):
            if not isinstance(spec, dict) or spec.keys() != {"from", "to"}:
                raise ManifestError(f"{name}: a [[files]] entry is exactly {{from, to}}")
            self.put(spec["to"], self.jar.read(spec["from"]), name)
        for out, body in (ob for pair in m.get("authored", {}).items() for ob in per_colour(list(pair))):
            if not out.endswith(".json") or not isinstance(body, dict):
                raise ManifestError(f"{name}: authored {out} must be a .json path with a table body")
            self.put(out, dumps(body, sort=True), name)

    def finish(self) -> dict:
        if self.lang:
            self.files[LANG] = dumps({k: v for k, (v, _) in sorted(self.lang.items())})
            self.sources[LANG] = sorted({m for _, m in self.lang.values()})
        if self.sounds:
            self.files[SOUNDS] = dumps({k: v for k, (v, _) in sorted(self.sounds.items())})
            self.sources[SOUNDS] = sorted({m for _, m in self.sounds.values()})
        for path, t in self.tags.items():
            ordered = [v for v in (t["jar"] or []) if json.dumps(v, sort_keys=True) in t["picked"]]
            ordered += sorted(t["authored"] - {v for v in ordered if isinstance(v, str)})
            self.files[path] = dumps({"values": ordered})
            self.sources[path] = sorted(t["by"])
        for path in self.files:
            if not path.startswith(tuple(t + "/" for t in TREES)):
                raise ManifestError(f"{path}: generated files must be under assets/ or data/")
        self.check_references()
        return self.files

    def check_references(self):
        """Every botania: model, parent, texture and subtitle a generated file names is generated too."""
        def need(path, by):
            if path not in self.files:
                raise ManifestError(f"{by} names {path}, which no manifest generates")

        def ref(rid, folder, ext, by):
            ns, _, p = rid.partition(":")
            if p and ns == NS:
                need(f"assets/{NS}/{folder}/{p}{ext}", by)

        for path, data in list(self.files.items()):
            if not path.endswith(".json") or not path.startswith(f"assets/{NS}/"):
                continue
            doc = json.loads(data)
            if "/blockstates/" in path:
                variants = list(doc.get("variants", {}).values()) + [m.get("apply") for m in doc.get("multipart", [])]
                for v in variants:
                    for model in v if isinstance(v, list) else [v]:
                        ref(model["model"], "models", ".json", path)
            elif "/models/" in path:
                if "parent" in doc:
                    ref(doc["parent"], "models", ".json", path)
                for tex in doc.get("textures", {}).values():
                    if not tex.startswith("#"):
                        ref(tex, "textures", ".png", path)
            elif "/items/" in path:
                for model in item_models(doc["model"]):
                    ref(model, "models", ".json", path)
            elif "/particles/" in path:
                for tex in doc.get("textures", []):
                    ref(tex, "textures/particle", ".png", path)
        for path, t in self.tags.items():
            registry = t["registry"]
            for v in t["jar"] or []:
                rid = v["id"] if isinstance(v, dict) else v
                if json.dumps(v, sort_keys=True) in t["picked"] and rid.startswith(f"#{NS}:"):
                    need(f"data/{NS}/tags/{registry}/{rid[len(NS) + 2:]}.json", path)
            for rid in t["authored"]:
                if rid.startswith(f"#{NS}:"):
                    need(f"data/{NS}/tags/{registry}/{rid[len(NS) + 2:]}.json", path)
        for path, key in self.songs.items():
            if key not in self.lang:
                raise ManifestError(f"{path}: description {key} is in no manifest's lang")
        for event, (spec, _) in self.sounds.items():
            if "subtitle" in spec and spec["subtitle"] not in self.lang:
                raise ManifestError(f"sound {event}: subtitle {spec['subtitle']} is in no manifest's lang")


def manifests() -> list:
    return sorted((ROOT / "content").glob("*.toml"))


def build(jar_path: Path) -> tuple:
    """(path -> bytes, path -> manifests) for every generated file."""
    b = Build(Jar(jar_path))
    for m in manifests():
        b.manifest(m)
    return b.finish(), b.sources


def tree(root: Path) -> dict:
    out = {}
    for t in TREES:
        for dirpath, _, names in os.walk(root / t):
            for n in names:
                f = Path(dirpath) / n
                out[f.relative_to(root).as_posix()] = f
    return out


def fetch(dest: Path):
    dest.parent.mkdir(parents=True, exist_ok=True)
    req = urllib.request.Request(JAR_URL, headers={"User-Agent": "botania-sunrise-import-assets"})
    data = urllib.request.urlopen(req).read()
    digest = hashlib.sha256(data).hexdigest()
    if digest != JAR_SHA256:
        raise ManifestError(f"downloaded {JAR_URL} has SHA-256 {digest}, not the pinned {JAR_SHA256}")
    dest.write_bytes(data)
    print(f"fetched {JAR_NAME} ({len(data)} bytes, SHA-256 verified) to {dest}")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--jar", type=Path, default=default_jar(), help="the pinned Botania jar")
    ap.add_argument("--out", type=Path, default=ROOT, help="directory whose assets/ and data/ are regenerated")
    ap.add_argument("--check", action="store_true", help="write nothing; exit 1 if the tree differs")
    ap.add_argument("--fetch", action="store_true", help="download and verify the jar first")
    ap.add_argument("--list", action="store_true", help="print each generated path and its manifests")
    args = ap.parse_args()
    try:
        if args.fetch:
            fetch(args.jar)
        files, sources = build(args.jar)
    except ManifestError as e:
        print(f"import_assets: {e}", file=sys.stderr)
        return 2
    if args.list:
        for path in sorted(files):
            print(f"{path}  <- {', '.join(sources[path])}")
    have = tree(args.out)
    extra = sorted(set(have) - set(files))
    changed = sorted(p for p in files if p not in have or have[p].read_bytes() != files[p])
    if args.check:
        for p in extra:
            print(f"extra    {p}")
        for p in changed:
            print(f"{'differs' if p in have else 'missing'}  {p}")
        print(f"{len(files)} generated from {len(manifests())} manifest(s); {len(changed)} differ or missing, "
              f"{len(extra)} extra")
        return 1 if (extra or changed) else 0
    for p in extra:
        have[p].unlink()
    for p in changed:
        dst = args.out / p
        dst.parent.mkdir(parents=True, exist_ok=True)
        dst.write_bytes(files[p])
    for t in TREES:
        for dirpath, _, _ in sorted(os.walk(args.out / t), reverse=True):
            if not os.listdir(dirpath):
                os.rmdir(dirpath)
    print(f"{len(files)} files from {len(manifests())} manifest(s): {len(changed)} written, {len(extra)} removed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
