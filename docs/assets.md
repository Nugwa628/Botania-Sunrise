# Assets and data: content manifests

`assets/` and `data/` are generated. Each lane lists what it needs in its own manifest, `content/<lane>.toml`, and
`tools/import_assets.py` rebuilds both trees from every manifest and the pinned Botania jar. No one edits a file under
`assets/` or `data/` by hand: change a manifest and regenerate.

- **Lanes** own `content/<lane>.toml` and commit only that file. They do not commit the generated tree.
- **Integrate nodes** run `tools/import_assets.py` after merging and commit the regenerated `assets/` and `data/`.
- **The gate:** `tools/import_assets.py --check` exits 0 (the committed tree is exactly what the manifests generate),
  `tools/check_recipes.py` exits 0 (every generated recipe's type, items and tags resolve), and
  `tools/policy_audit.py --strict` covers every manifest.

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
| `floating_item_models` | `assets/botania/models/block/N.json` + `mini_island.json` | `assets/botania/models/item/floating_N.json` | composed static item model combining the jar's flower + mini-island geometry |
| `loot_blocks` | `data/botania/loot_tables/blocks/N.json` | `data/botania/loot_table/blocks/N.json` | re-spelled (below); `copy` keeps the jar's JSON |
| `loot_tables` | `data/botania/loot_tables/N.json` | `data/botania/loot_table/N.json` | re-spelled (below); `copy` keeps the jar's JSON; `strip_custom` removes custom `botania:` conditions/functions and deferred Slice 13 Guardian II pools |
| `[[jukebox_songs]]` | jar `sounds.json` event + `.ogg` | `data/botania/jukebox_song/N.json`, merged `sounds.json` + `.ogg` | computes duration from `.ogg` and writes 26.3 `jukebox_song` JSON |
| `recipes` | `data/botania/recipes/N.json` | `data/botania/recipe/N.json` | re-spelled (below); `gog_base` unwraps `botania:gog_alternation`'s `base` and re-spells it; `copy` keeps the jar's JSON; `copy_respell` keeps custom recipe JSON while re-spelling renamed 1.20 item ids (`minecraft:grass` → `minecraft:short_grass`) |
| `lang` | keys of `assets/botania/lang/en_us.json` | merged into `assets/botania/lang/en_us.json` | the jar's value |
| `[lang_authored]` | none | merged into the same file | `"key" = "value"` written here |
| `[[tags]]` | `data/NS/tags/<plural>/PATH.json` | `data/NS/tags/<registry>/PATH.json`, merged | below |
| `sounds` | events of `assets/botania/sounds.json` | merged `assets/botania/sounds.json`, plus each `botania:` OGG the event plays | the jar's event, OGGs copied |
| `[[files]]` | `from = "<any jar path>"` | `to = "<assets/ or data/ path>"` | copied verbatim (worldgen, anything with no shorthand) |
| `[authored."<path>.json"]` | none | that path | the TOML table as JSON, keys sorted, 2-space indent |
| `description` | | | free text, ignored |

`[[tags]]` takes `registry` (`block`, `item`, `fluid`, `entity_type`, `game_event`), `tag` (`"minecraft:mineable/axe"`,
`"botania:petals"`), then `values` (a list taken from the jar's tag, each checked to be in it — jar `#forge:` entries
match under their `#c:` re-spelling — or `"*"` for all of them) and/or `authored_values` (entries not in the jar, or
for tags absent from the jar when `values` is omitted). The output is `{"values": [...]}`: the jar's entries in the
jar's order, then authored ones sorted and deduplicated against picked string entries. Several manifests may name the
same tag; their values are merged.

`[authored."<path>.json"]` writes a TOML table directly as JSON (sorted keys, 2-space indent) to any `.json` path under
`assets/` or `data/` other than `en_us.json` and `sounds.json` (used for `data/botania/sunrise/{block,item}/`, authored
worldgen, tinted item definitions and authored recipes).

**`{colour}` 16-way expansion.** Any string containing `{colour}` expands its enclosing entry into 16 copies in vanilla
`DyeColor` order (`white`, `orange`, `magenta`, `light_blue`, `yellow`, `lime`, `pink`, `gray`, `light_gray`, `cyan`,
`purple`, `blue`, `brown`, `green`, `red`, `black`), substituting `{colour}` in every string inside lists, tables, keys
and values. It works in shorthand lists (including `{ name, transform }` tables and `items`), `lang`, `[lang_authored]`,
`[[tags]]`, `[[files]]`, and `[authored]` paths and bodies (not `sounds`).

Merged files (`en_us.json`, `sounds.json`, tags) are written in a fixed order (lang and sound events sorted by key),
so the result does not depend on which lane's manifest is read first. Two manifests may generate the same file if their
bytes are identical; different bytes, or a lang key with two values, is an error naming both manifests. `en_us.json`
and `sounds.json` can only come from `lang`/`sounds`, never from `[[files]]` or `authored`.

### 26.3 re-spellings

- **Loot tables.** The `loot_tables/` folder becomes `loot_table/`. A table's, pool's or entry's `functions` list
  becomes `modifier` (a single object for one function, a list for several), with `"function": id` renamed to
  `"type": id`; supported modifiers are `minecraft:set_count` (`count`, `add`) and `minecraft:explosion_decay` (each
  with optional `conditions`). A `conditions` list becomes one `condition` (an `all_of` with `terms` when there are
  several), placed last; `"condition": id` becomes `"type": id`, `alternative` becomes `any_of` (`any_of`/`all_of`
  recurse on `terms`, `inverted` on `term`), and `minecraft:block_state_property` (`block`, optional `properties`)
  becomes `minecraft:match_block` (`blocks`, optional `state`). A missing `random_sequence` is set to
  `botania:blocks/N`. Other functions, other conditions with parameters (`match_tool`, `table_bonus`...) and unknown
  fields are refused with an error, not passed through: extend the re-spelling in `tools/import_assets.py`, or author
  the file.
- **Recipes.** `recipes/` becomes `recipe/`. For the vanilla types (`crafting_shaped`, `crafting_shapeless`,
  `stonecutting`, `smelting`, `blasting`, `smoking`, `campfire_cooking`) an ingredient `{"item": x}` becomes `"x"`,
  `{"tag": t}` becomes `"#t"` (with `forge:` convention tags re-spelled, below), a list becomes a list of item ids, and
  the result becomes `{"count": n, "id": x}` (stonecutting's top-level `count` moves into it); keys are written `type`
  first, then sorted, as 26.3's own recipes are. `botania:gog_alternation` recipes require `transform = "gog_base"`,
  which unwraps `base` (Garden of Glass is never loaded) and runs the vanilla re-spelling on it under the same id.
  Other Botania types (`botania:mana_infusion`, `botania:petal_apothecary`, `botania:pure_daisy`, `botania:terra_plate`...) are refused unless
  the entry says `transform = "copy"` (or `transform = "copy_respell"` when a 1.20 item id such as `minecraft:grass` must be renamed to `minecraft:short_grass`); their 26.3 form belongs to the recipe module, so author them if it differs.
- **`forge:` → `c:` / `minecraft:` tags.** Both recipe tag ingredients and jar `[[tags]]` entries re-spell Forge convention tags to
  Sunrise's built-in 26.3 tags (`FORGE_TAGS`: `forge:dyes` → `c:dyes`, `forge:seeds` → `c:seeds`, `forge:shears` → `c:tools/shear`, `forge:glass_panes` → `c:glass_panes`, `forge:storage_blocks/quartz` → `c:storage_blocks/quartz`, `forge:armors/{helmets,chestplates,leggings,boots}` → `minecraft:{head,chest,leg,foot}_armor`, `forge:ingots/elementium` → `c:ingots/elementium`, `forge:nuggets/elementium` → `c:nuggets/elementium`, `forge:storage_blocks/elementium` → `c:storage_blocks/elementium`, `forge:gems/dragonstone` → `c:gems/dragonstone`, `forge:storage_blocks/dragonstone` → `c:storage_blocks/dragonstone`). Any other `forge:`
  tag is rejected until added to `FORGE_TAGS` or authored.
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

## Recipe check

`tools/check_recipes.py` (`python3 tools/check_recipes.py [--jar PATH] [--resources DIR]`) validates every recipe that
`tools/import_assets.py` generates from `content/*.toml` and the pinned jar, without writing to disk:

- each recipe's `type` must be a 26.3 recipe serializer (from the prepared client resources' `registries.json`) or one
  registered in `src/` via `register_{raw,read_only,crafting}_recipe_serializer`;
- each item id must be a 26.3 item or declared under `data/botania/sunrise/{block,item}/` (blocks with `"item": false`
  excluded);
- each `#tag` must be a generated item or block tag (for block-state ingredients), a 26.3 tag, or a built-in Sunrise `c:` convention tag.

Exit codes: `0` when every recipe resolves, `1` when any recipe type, item or tag is missing (printing each missing id
once with the recipes that name it), and `2` when a manifest, the jar or the 26.3 resources cannot be read.

## Policy audit

`tools/policy_audit.py` hashes every file the manifests generate (with its manifests named) as well as the tracked
tree and history, against the 26.3 client resources, so it needs the jar too. It then scans tracked files, manifests
and generated text with the public rules (no Botania API paths under `assets/`, `data/`, `content/`, `src/`; no
absolute home paths; no GitHub tokens) and with private patterns read from `$BOTANIA_POLICY_PATTERNS` or
`~/.config/botania-sunrise/policy-patterns.txt` (one case-insensitive regex per line, `#` comments). Private
patterns never live in the repo, and their matches are printed as `private#<line>` with the location only.
`--strict` fails on any match, and also when there is no private pattern file.
