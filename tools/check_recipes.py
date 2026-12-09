#!/usr/bin/env python3
"""Recipe gate: every recipe the content manifests generate has a registered type and names only shipped items and
existing item tags.

  python3 tools/check_recipes.py [--jar PATH] [--resources DIR]

The recipes are the set tools/import_assets.py generates from content/*.toml and the pinned jar, which is what the
.smod ships under data/ once `tools/import_assets.py --check` passes. A recipe's `type` must be a 26.3 recipe
serializer (the prepared client resources' registries.json) or one src/ registers with
`register_{raw,read_only,crafting}_recipe_serializer` (a bare name is in the `botania` namespace). Each item must be a
26.3 item or one a generated `data/botania/sunrise/{block,item}/` file declares (a block without `"item": false`).
Each `#tag` must be generated, a 26.3 item tag, or a built-in Sunrise `c:` item convention tag. Vanilla types are read
in their 26.3 form; Botania's own types (copied in 1.20 form) are read through their `item` and `tag` fields.

Integrate nodes run it next to `tools/import_assets.py --check` and `tools/policy_audit.py --strict`. Exit 0: every
recipe resolves. Exit 1: something is missing; each missing id is printed once with the recipes that name it. Exit 2:
a manifest, the jar or the 26.3 resources could not be read. Standard library only; reads, never writes."""
import argparse, json, re, sys
from pathlib import Path

sys.dont_write_bytecode = True
import import_assets
from policy_audit import DEFAULT_RES

ROOT = import_assets.ROOT
NS = import_assets.NS
CONVENTION_TAGS = ROOT / ".sunrise/sdk/api/crates/sunrise-mod-vocab/src/world/convention_tags.rs"
REGISTER = re.compile(r"register_(?:raw|read_only|crafting)_recipe_serializer\s*\(\s*(\"[^\"]*\"|[A-Za-z_][\w:]*)")
CONST = re.compile(r"const\s+([A-Z_][A-Z0-9_]*)\s*:\s*&(?:'static\s+)?str\s*=\s*\"([^\"]*)\"")
TABLE = r"(?:const|static)\s+{}\s*:[^=]*=\s*\[(.*?)\];"
INGREDIENT_FIELDS = ("ingredient", "ingredients", "base", "addition", "template", "input", "material")


def qualify(rid: str) -> str:
    return rid if ":" in rid else f"{NS}:{rid}"


def module_of(path: Path) -> tuple:
    parts = path.relative_to(ROOT / "src").with_suffix("").parts
    return parts[:-1] if parts[-1] in ("mod", "lib") else parts


def registered_types(registries: dict) -> set:
    types = set(registries["minecraft:recipe_serializer"]["entries"])
    sources = {module_of(p): p.read_text() for p in sorted((ROOT / "src").rglob("*.rs"))}
    consts = {(m, k): v for m, text in sources.items() for k, v in CONST.findall(text)}

    def resolve(expr: str, module: tuple):
        expr = expr.strip()
        if expr.startswith('"'):
            return expr[1:-1]
        *path, name = expr.split("::")
        if path and path[0] == "crate":
            return consts.get((tuple(path[1:]), name))
        if path and path[0] in ("self", "super"):
            path = list(module[:-1] if path[0] == "super" else module) + path[1:]
            return consts.get((tuple(path), name))
        if not path:
            return consts.get((module, name))
        found = consts.get((module[:-1] + tuple(path), name))
        if found is None:
            hits = {v for (m, k), v in consts.items() if k == name and m[-len(path):] == tuple(path)}
            found = hits.pop() if len(hits) == 1 else None
        return found

    def names(arg: str, module: tuple, text: str) -> list:
        loop = re.search(rf"for\s+\(?\s*{re.escape(arg)}\b[^)]*\)?\s+in\s+&?([A-Z_][A-Z0-9_]*)", text)
        if loop is None:
            return [resolve(arg, module)]
        table = re.search(TABLE.format(loop[1]), text, re.S)
        if table is None:
            return [None]
        rows = re.findall(r"\(\s*([^,()]+)\s*,", table[1]) or [e for e in table[1].split(",") if e.strip()]
        return [resolve(e, module) for e in rows]

    for module, text in sources.items():
        for arg in REGISTER.findall(text):
            for name in names(arg, module, text):
                if name is None:
                    raise SystemExit(f"check_recipes: cannot resolve the serializer name {arg} in src/{'/'.join(module)}")
                types.add(qualify(name))
    return types


def shipped_items(files: dict, registries: dict) -> set:
    items = set(registries["minecraft:item"]["entries"])
    for path, data in files.items():
        m = re.fullmatch(rf"data/{NS}/sunrise/(block|item)/(.+)\.json", path)
        if m and (m[1] == "item" or json.loads(data).get("item", True) is not False):
            items.add(f"{NS}:{m[2]}")
    return items


def item_tags(files: dict, resources: Path) -> set:
    tags = set()
    for path in files:
        m = re.fullmatch(r"data/([^/]+)/tags/item/(.+)\.json", path)
        if m:
            tags.add(f"{m[1]}:{m[2]}")
    vanilla = resources / "data/minecraft/tags/item"
    tags |= {f"minecraft:{p.relative_to(vanilla).with_suffix('').as_posix()}" for p in vanilla.rglob("*.json")}
    text = CONVENTION_TAGS.read_text()
    items = text[text.index("pub mod items {"):text.index("pub mod fluids {")]
    return tags | set(re.findall(r'from_static\("([^"]+)"\)', items))


def block_tags(files: dict, resources: Path) -> set:
    tags = set()
    for path in files:
        m = re.fullmatch(r"data/([^/]+)/tags/block/(.+)\.json", path)
        if m:
            tags.add(f"{m[1]}:{m[2]}")
    vanilla = resources / "data/minecraft/tags/block"
    tags |= {f"minecraft:{p.relative_to(vanilla).with_suffix('').as_posix()}" for p in vanilla.rglob("*.json")}
    text = CONVENTION_TAGS.read_text()
    blocks = text[text.index("pub mod blocks {"):text.index("pub mod items {")]
    return tags | set(re.findall(r'from_static\("([^"]+)"\)', blocks))


def vanilla_refs(recipe: dict):
    """(kind, id) for each item and tag a 26.3 vanilla recipe names."""
    def ingredient(ing):
        for rid in ing if isinstance(ing, list) else [ing]:
            yield ("tag", rid[1:]) if rid.startswith("#") else ("item", rid)
    for value in recipe.get("key", {}).values():
        yield from ingredient(value)
    for field in INGREDIENT_FIELDS:
        if field in recipe:
            for ing in recipe[field] if field == "ingredients" else [recipe[field]]:
                yield from ingredient(ing)
    if isinstance(recipe.get("result"), dict) and "id" in recipe["result"]:
        yield "item", recipe["result"]["id"]


def mod_refs(value):
    """(kind, id) for each 1.20-style {"item": ...} and {"tag": ...} anywhere in a Botania recipe."""
    if isinstance(value, dict):
        if isinstance(value.get("item"), str):
            yield "item", value["item"]
        if isinstance(value.get("tag"), str):
            yield ("block_tag" if value.get("type") == "tag" else "tag"), value["tag"]
        for v in value.values():
            yield from mod_refs(v)
    elif isinstance(value, list):
        for v in value:
            yield from mod_refs(v)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--jar", type=Path, default=import_assets.default_jar(), help="the pinned Botania jar")
    ap.add_argument("--resources", type=Path, default=DEFAULT_RES, help="the prepared Sunrise 26.3 client resources")
    args = ap.parse_args()
    try:
        files, _ = import_assets.build(args.jar)
        registries = json.loads((args.resources / "registries.json").read_text())
        types = registered_types(registries)
        items = shipped_items(files, registries)
        tags = item_tags(files, args.resources)
        btags = block_tags(files, args.resources)
    except (import_assets.ManifestError, OSError, KeyError, ValueError) as e:
        print(f"check_recipes: {e}", file=sys.stderr)
        return 2
    recipes = sorted(p for p in files if re.fullmatch(r"data/[^/]+/recipe/.+\.json", p))
    missing = {}
    for path in recipes:
        ns, rest = path[len("data/"):].split("/recipe/", 1)
        rid = f"{ns}:{rest[:-len('.json')]}"
        recipe = json.loads(files[path])
        kind = recipe.get("type")
        if kind not in types:
            missing.setdefault(("recipe type", kind), []).append(rid)
            continue
        refs = vanilla_refs(recipe) if kind.startswith("minecraft:") else mod_refs(recipe)
        for ref_kind, ref in refs:
            known = items if ref_kind == "item" else (btags if ref_kind == "block_tag" else tags)
            if ref not in known:
                prefix = "#" if ref_kind in ("tag", "block_tag") else ""
                missing.setdefault((ref_kind, prefix + ref), []).append(rid)
    for (kind, ref), by in sorted(missing.items()):
        by = sorted(set(by))
        shown = ", ".join(by[:4]) + (f" and {len(by) - 4} more" if len(by) > 4 else "")
        print(f"missing {kind:<11} {ref}  <- {len(by)} recipe(s): {shown}")
    print(f"{len(recipes)} recipe(s) checked: {len(missing)} missing id(s)")
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
