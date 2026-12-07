# Assets and data: content manifests

`assets/` and `data/` are generated. Each lane lists what it needs in its own manifest, `content/<lane>.toml`, and
`tools/import_assets.py` rebuilds both trees from every manifest and the pinned Botania jar. No one edits a file under
`assets/` or `data/` by hand: change a manifest and regenerate.

- **Lanes** own `content/<lane>.toml` and commit only that file. They do not commit the generated tree.
- **Integrate nodes** run `tools/import_assets.py` after merging and commit the regenerated `assets/` and `data/`.
- **The gate:** `tools/import_assets.py --check` exits 0 (the committed tree is exactly what the manifests generate),
  and `tools/policy_audit.py --strict` covers every manifest.

## The jar

Botania 1.20.1-456 (Forge), `Botania-1.20.1-456-FORGE.jar`, SHA-256
`3cf540357c9cb5e460266b17a02617656df6cc7090a565fca2a462b1c3aba4ae` (the jar `NOTICE` names). It is never committed.
The tool reads it from `$BOTANIA_JAR`, or else `~/.cache/botania-sunrise/Botania-1.20.1-456-FORGE.jar`.
`tools/import_assets.py --fetch` downloads it from Modrinth to that path (or to `--jar`) and refuses a file whose
hash differs. Every run checks the hash again.

## Running it

```sh
tools/import_assets.py --fetch --check    # first time: get the jar, then compare
tools/import_assets.py --check            # compare only; exit 1 and list extra, missing and differing files
tools/import_assets.py                    # rewrite assets/ and data/ to exactly the generated set
tools/import_assets.py --out DIR          # write DIR/assets and DIR/data instead (for a diff)
tools/import_assets.py --list --out DIR   # also print each path and the manifests it came from
```

Writing deletes any file under `assets/` or `data/` that no manifest generates. Exit 2 means a manifest or the jar is
wrong; the message names the manifest and the entry.

## Manifest format

TOML, every key optional, unknown keys rejected. Shorthand kinds work in the `botania` namespace and take a list of
names; a name may be a table `{ name = "...", transform = "..." }` instead.

| Key | Jar file | Generated file | Transform |
|---|---|---|---|
| `blockstates` | `assets/botania/blockstates/N.json` | same | copied |
| `block_models` | `assets/botania/models/block/N.json` (N may be `shapes/cross`) | same | copied |
| `item_models` | `assets/botania/models/item/N.json` | same | copied; `drop_overrides` removes the 1.20 `overrides` list |
| `textures` | `assets/botania/textures/N.png` (N is `block/x`, `item/x`, `particle/x`...) | same, plus `N.png.mcmeta` when the jar has one | copied |
| `particles` | `assets/botania/particles/N.json` | same | copied |
| `items` | none | `assets/botania/items/N.json` | 26.3 item definition: `{"model": {"type": "minecraft:model", "model": "botania:item/N"}}` |
| `loot_blocks` | `data/botania/loot_tables/blocks/N.json` | `data/botania/loot_table/blocks/N.json` | re-spelled (below); `copy` keeps the jar's JSON |
| `recipes` | `data/botania/recipes/N.json` | `data/botania/recipe/N.json` | re-spelled (below); `copy` keeps the jar's JSON |
| `lang` | keys of `assets/botania/lang/en_us.json` | merged into `assets/botania/lang/en_us.json` | the jar's value |
| `[lang_authored]` | none | merged into the same file | `"key" = "value"` written here |
| `[[tags]]` | `data/NS/tags/<plural>/PATH.json` | `data/NS/tags/<registry>/PATH.json`, merged | below |
| `sounds` | events of `assets/botania/sounds.json` | merged `assets/botania/sounds.json`, plus each `botania:` OGG the event plays | the jar's event, OGGs copied |
| `[[files]]` | `from = "<any jar path>"` | `to = "<assets/ or data/ path>"` | copied verbatim (worldgen, anything with no shorthand) |
| `[authored."<path>.json"]` | none | that path | the TOML table as JSON, keys sorted, 2-space indent |
| `description` | | | free text, ignored |

`[[tags]]` takes `registry` (`block`, `item`, `fluid`, `entity_type`, `game_event`), `tag` (`"minecraft:mineable/axe"`,
`"botania:petals"`), then `values` (a list taken from the jar's tag, each checked to be in it, or `"*"` for all of
them) and/or `authored_values` (entries not in the jar). The output is `{"values": [...]}`: the jar's entries in the
jar's order, then authored ones sorted. Several manifests may name the same tag; their values are merged.

Merged files (`en_us.json`, `sounds.json`, tags) are written in a fixed order (lang and sound events sorted by key),
so the result does not depend on which lane's manifest is read first. A file two manifests generate with different
bytes, or a lang key with two values, is an error naming both manifests. `en_us.json` and `sounds.json` can only come
from `lang`/`sounds`, never from `[[files]]` or `authored`.

### 26.3 re-spellings

- **Loot tables.** The `loot_tables/` folder becomes `loot_table/`. A pool's or entry's `conditions` list becomes one
  `condition` (an `all_of` with `terms` when there are several), placed last; each condition's `"condition": id` key
  becomes `"type": id`, and `alternative` becomes `any_of`. A missing `random_sequence` is set to
  `botania:blocks/N`. Functions, conditions with parameters (`match_tool`, `table_bonus`...) and unknown fields are
  refused with an error, not passed through: extend the re-spelling in `tools/import_assets.py`, or author the file.
- **Recipes.** `recipes/` becomes `recipe/`. For the vanilla types (`crafting_shaped`, `crafting_shapeless`,
  `stonecutting`, `smelting`, `blasting`, `smoking`, `campfire_cooking`) an ingredient `{"item": x}` becomes `"x"`,
  `{"tag": t}` becomes `"#t"`, a list becomes a list of ids, and the result becomes `{"count": n, "id": x}`
  (stonecutting's top-level `count` moves into it); keys are written `type` first, then sorted, as 26.3's own
  recipes are. Botania's own types (`botania:mana_infusion`, `botania:gog_alternation`...) are refused unless the
  entry says `transform = "copy"`; their 26.3 form belongs to the recipe module, so author them if it differs.
- **Item models.** `drop_overrides` removes the `overrides` list (1.20 item properties have no 26.3 meaning, and a
  missing override model fails the load).

### Checks

After building, every `botania:` reference a generated file makes must be generated too: blockstate models, model
parents and textures, item definition models, particle textures, `#botania:` tags inside tags, and the lang key of
each sound subtitle. A dangling one is an error naming both files.

### Example (from `content/slice1.toml`)

```toml
blockstates = ["endoflame", "mana_spreader", "mana_pool"]
item_models = ["endoflame", "mana_spreader", { name = "mana_pool", transform = "drop_overrides" }]
items = ["endoflame", "mana_spreader", "mana_pool"]
loot_blocks = ["endoflame", "mana_spreader", "mana_pool"]
lang = ["block.botania.endoflame", "block.botania.mana_pool", "block.botania.mana_spreader"]

[lang_authored]
"botania.mana_pool.readout" = "Mana Pool: %s/%s mana"

[[tags]]
registry = "block"
tag = "minecraft:mineable/axe"
values = ["botania:mana_spreader"]

[authored."data/botania/sunrise/block/endoflame.json"]
template = "minecraft:poppy"
properties = {}
```

## Policy audit

`tools/policy_audit.py` hashes every file the manifests generate (with its manifests named) as well as the tracked
tree and history, against the 26.3 client resources, so it needs the jar too. It then scans tracked files, manifests
and generated text with the public rules (no Botania API paths under `assets/`, `data/`, `content/`, `src/`; no
absolute home paths; no GitHub tokens) and with private patterns read from `$BOTANIA_POLICY_PATTERNS` or
`~/.config/botania-sunrise/policy-patterns.txt` (one case-insensitive regex per line, `#` comments). Private
patterns never live in the repo, and their matches are printed as `private#<line>` with the location only.
`--strict` fails on any match, and also when there is no private pattern file.
