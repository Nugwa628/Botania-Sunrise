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
INGREDIENT_FIELDS = ("ingredient", "ingredients", "base", "addition", "template", "input", "material")


def qualify(rid: str) -> str:
    return rid if ":" in rid else f"{NS}:{rid}"


def registered_types(registries: dict) -> set:
    types = set(registries["minecraft:recipe_serializer"]["entries"])
    sources = [p.read_text() for p in sorted((ROOT / "src").rglob("*.rs"))]
    consts = {k: v for text in sources for k, v in CONST.findall(text)}
    for text in sources:
        for arg in REGISTER.findall(text):
            name = arg[1:-1] if arg.startswith('"') else consts.get(arg.rsplit("::", 1)[-1])
            if name is None:
                raise SystemExit(f"check_recipes: cannot resolve the serializer name {arg} in src/")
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
            yield "tag", value["tag"]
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
            known = items if ref_kind == "item" else tags
            if ref not in known:
                missing.setdefault((ref_kind, ("#" if ref_kind == "tag" else "") + ref), []).append(rid)
    for (kind, ref), by in sorted(missing.items()):
        by = sorted(set(by))
        shown = ", ".join(by[:4]) + (f" and {len(by) - 4} more" if len(by) > 4 else "")
        print(f"missing {kind:<11} {ref}  <- {len(by)} recipe(s): {shown}")
    print(f"{len(recipes)} recipe(s) checked: {len(missing)} missing id(s)")
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
