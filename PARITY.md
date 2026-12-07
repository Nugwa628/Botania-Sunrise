# PARITY — Botania for Sunrise

Baseline: AdLf0208's Horizon port 0.2.0 (`0e2c4b6`), and behind it Botania 1.20.1-456. One section per slice
(`docs/plan.md` §3), one row per behaviour. Status is exactly one of **Same** / **deliberate difference** /
**engine-blocked** / **missing** / **untested**. **Same** needs an in-game run on this port, cited in the Evidence
column. A unit test alone leaves a row **untested**. Untested rows count against parity.

Each section carries its own pin, suite, log and parity line (Same / rows in that section). Slice 1 row ids are bare
(`E4`); slice N≥2 ids start with the slice number (`2S1`, `3A2`), so every id is unique in this file. A suite's `ROW`
report reads only its own section (the rows between `## Slice N:` and the next `## `). A later slice that delivers a
row left missing in an earlier section adds its own row; the earlier row then cites that row and its log, and takes
the same status.

## Slice 1: the mana loop (Horizon parity)

Suite `tests/ingame.sh`. Pin: Sunrise Dev 2026-12-02 `814d486`. Parity line: **24 / 38 Same** (slice-2 rows S2–S4, S6–S10, P5 untested until the slice-2 in-game run; previous slice-1 run `tests/results/ingame-4cb7d76.log`, 112 PASS / 0 FAIL / 8 SKIP, stable over three runs).

### Content and registration

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|
| C1 | `botania:endoflame` block + item register, `/give` works | Horizon e2e | **Same** | `tests/results/ingame-4cb7d76.log`: `C1 give botania:endoflame`, `C1 place botania:endoflame` |
| C2 | `botania:mana_spreader` block + item register, `/give` works | Horizon e2e | **Same** | `tests/results/ingame-4cb7d76.log`: `C2 give botania:mana_spreader`, `C2 place botania:mana_spreader` |
| C3 | `botania:mana_pool` block + item register, `/give` works | Horizon e2e | **Same** | `tests/results/ingame-4cb7d76.log`: `C3 give botania:mana_pool`, `C3 place botania:mana_pool` |
| C4 | Each block places and shows its Botania model and texture (no missing-texture cube) | jar models | **Same** | `tests/results/ingame-4cb7d76.log`: `C4 no missing texture for botania: at load`; `tests/results/loop-lane-a.png` shows all three models textured |
| C5 | Each block drops itself (loot tables, 26.3 `condition` form) | Horizon CONTENT.md | **Same** | `tests/results/ingame-4cb7d76.log`: `C5 breaking botania:<id> drops one botania:<id>` (×3) |
| C6 | Endoflame: poppy template, no collision, flower soil | `copy(POPPY)` | untested | flower soil passes in game (`tests/results/ingame-4cb7d76.log`: `C6 the endoflame is still standing on dirt 20 ticks on`); no-collision is not observable through sunrise-ctl (SKIP) |
| C7 | Spreader: 2..14 box shape, hardness 2, wood sound, axe | `copy(livingwood)` | untested | SKIP: shape, hardness, sound and tool are not observable through sunrise-ctl |
| C8 | Pool: 0..8 half-height collision, strength (2, 10), stone sound, pickaxe, needs tool | `copy(livingrock)` | untested | needs-tool passes in game (`tests/results/ingame-4cb7d76.log`: `C8 bare hand: the pool drops nothing`, `C8 iron pickaxe: the pool drops itself`); collision shape, strength and sound are not observable |
| C9 | English names from the jar's lang | jar lang | **Same** | `tests/results/ingame-4cb7d76.log`: `C9 the give feedback names it Endoflame` / `Mana Spreader` / `Mana Pool` |

### Endoflame

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|
| E1 | No fuel → 0 mana | Horizon e2e | **Same** | `tests/results/ingame-4cb7d76.log`: `E1 an unfuelled flower still holds 0 mana`, `E1 an unfuelled flower is not burning`, `E1 a pool beside an unfuelled lane still holds 0` |
| E2 | Dropped dirt is not consumed (not fuel) | Horizon e2e | **Same** | `tests/results/ingame-4cb7d76.log`: `E2 the dirt is not consumed` |
| E3 | Picks fuel from a 7×7×7 box (range 3); fuel outside is ignored | upstream `RANGE` 3 | **Same** | `tests/results/ingame-4cb7d76.log`: `E3 coal 5 blocks away ... is ignored`, `E3 coal on the box's edge (3 blocks away) is taken` |
| E4 | One coal → 800 burn ticks (`min(32000, burn)/2`; Horizon measured 771-778 in game) | upstream / Horizon e2e | **Same** | `tests/results/ingame-4cb7d76.log`: `E4 one coal burns 800 ticks: 798 left, 3 ticks after the drop` (799 in a second run), `E4 burn falls one a tick`, `E4 the coal is spent`. Measured 800, upstream's value; Horizon's 771-778 was its own measurement lag |
| E5 | 3 mana every 2nd tick while burning (1197 from one coal from empty) | upstream | **Same** | `tests/results/ingame-4cb7d76.log`: `E5 3 mana every 2nd tick while burning`, `E5 one coal from empty makes about 1197 mana (=1200)` (1197 in a second run: the drop's phase against the every-2nd-tick add) |
| E6 | Buffer caps at 300; with no spreader in 6 blocks it fills to 300 and stops | Horizon e2e | **Same** | `tests/results/ingame-4cb7d76.log`: `E6 with no spreader the flower fills to 300 and stops`, `E6 and it is still burning`, capacity 300 |
| E7 | Refuses items with a crafting remainder (lava bucket) and the spreader item | upstream | **Same** | `tests/results/ingame-4cb7d76.log`: `E7 the lava bucket ... is refused`, `E7 the spreader item is refused`, `E7 ... nothing burns` |
| E8 | Takes one item from a stack (stack shrinks by one; last item removed) | Horizon deviation 12 | **Same** | `tests/results/ingame-4cb7d76.log`: `E8 the stack shrank by exactly one`, `E4 / E8 the only coal is taken whole` |
| E9 | Hands its mana to the nearest spreader within 6 blocks every tick | `LINK_RANGE` 6 | **Same** | `tests/results/ingame-4cb7d76.log`: `E9 the flower hands its mana to a spreader exactly 6 blocks away`, `E9 a spreader 7 blocks away is out of range`, `E9 the flower held at most 3 mana` |
| E10 | Burn state survives save/reload | — | **Same** | `tests/results/ingame-4cb7d76.log`: `E10 burn survived the restart`, `E10 and it is still burning`, `E10 the flower's mana survived` |

### Mana Spreader

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|
| S1 | Capacity 1,000 | `Variant.MANA` | **Same** | `tests/results/ingame-4cb7d76.log`: `S1 the spreader's capacity (=1000)`, `S1 a spreader set past its capacity clamps to 1000` |
| S2 | First burst carries exactly 160 to a pool 2 blocks away, **as a burst entity** | Horizon e2e | untested | slice 2: see 2B4 |
| S3 | A burst to a pool 13 blocks away arrives with **148** (landing on burst tick 63; loss −4/t on ticks 60–62). Horizon's 136 counted the landing tick and used 5 ticks a block from the block, not the centre | Horizon e2e | untested | slice 2: see 2B3, 2B4 |
| S4 | One burst in flight; fires only with ≥ 160 stored and a **traced** receiver with room | upstream | untested | slice 2: see 2S1, 2B8 |
| S5 | Aim = axis the placer looked along (item `on_block_placed_by`) | Horizon deviation 3 | **Same** | `tests/results/ingame-4cb7d76.log`: `S5 placed looking yaw … pitch …: aim` for all six axes |
| S6 | Receiver = the first receiver the burst's path reaches (≤ 19.8 blocks of travel; walls stop it). **No longer a deliberate difference** | Horizon deviation 2 | untested | slice 2: see 2B4, 2S1 |
| S7 | Visible travelling mana burst entity | upstream `ManaBurstEntity` | untested | slice 2: see 2B1, 2F1 (lens hook: slice 5) |
| S8 | Spreader pulls mana from an adjacent pool | upstream `commonTick` | untested | slice 2: see 2S4 |
| S9 | Moving core rendered | upstream BER | untested | slice 2: see 2R1, 2R2 |
| S10 | Spreader state (mana, aim) and an in-flight **burst entity** survive save/reload; the burst lands once | — | untested | slice 2: see 2B11 |

### Mana Pool

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|
| P1 | Capacity 1,000,000; clamps at capacity | `MAX_MANA` | **Same** | `tests/results/ingame-4cb7d76.log`: `P1 the pool's capacity (=1000000)`, `P1 a pool set past its capacity clamps to 1000000` |
| P2 | A pool with no spreader stays at 0 | Horizon e2e | **Same** | `tests/results/ingame-4cb7d76.log`: `P2 the pool beside it, with no spreader, stays 0` |
| P3 | Grows in whole 160-mana bursts while fed by a burning endoflame | Horizon e2e | **Same** | `tests/results/ingame-4cb7d76.log`: `P3 every pool sample was a whole multiple of 160 and never fell`, `P3 and it received 7 bursts` |
| P4 | Empty-hand right click answers `N/1000000` on the action bar and is claimed | Horizon deviation 5 (upstream: wand HUD) | deliberate difference | in game: `tests/results/ingame-4cb7d76.log`: `P4 the action bar reads Mana Pool: 4242/1000000`, `P4 the click was claimed` |
| P5 | Comparator output | upstream `getComparatorOutput` | untested | slice 2: see 2P1 |
| P6 | Pool mana survives save/reload | — | **Same** | `tests/results/ingame-4cb7d76.log`: `P6 the pool's mana survived` |

### Harness and multiplayer

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|
| H1 | `/botania info <pos>` reports mana/capacity/burn/aim to the command source (any player, console) | Horizon (local player only) | **Same** | `tests/results/ingame-4cb7d76.log`: `H1 console path: info answers`, `H1 typed as the player: info is answered in chat`, `H1 a block that is no mana block is told so` |
| H2 | `/botania mana <pos> <n>` and `/botania aim <pos> <axis>` at op level 2 | Horizon | **Same** | `tests/results/ingame-4cb7d76.log`: `H2 /botania mana sets the spreader to 700`, `H2 /botania aim <axis>` ×6, `H2 an unknown axis changes nothing`, `H2 /botania mana on a plain block is refused` |
| H3 | Dedicated server + client join with the mod on both sides; vanilla client refused | `side = "both"` | untested | SKIP: needs a dedicated server and a second client; the suite drives one singleplayer game |

## Slice 2: the burst and pool polish

Suite `tests/ingame-s2.sh`. Pin: Sunrise Dev 2026-12-02 `814d486`. Parity line: **0 / 23 Same** (no in-game run yet).
Scope: the mana burst entity, comparator output, the spreader pulling from an adjacent pool, the spreader core BER, particles and sounds (slice-1 S7, S8, S9, P5). Row ids `2<letter><n>`.

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|
| 2B1 | A fire spawns exactly one `botania:mana_burst` entity at the spreader's centre (y + 0.499) | `Burst:142`, `SpreaderBE:441–446` | untested | |
| 2B2 | The burst flies straight along the aim at 0.2 blocks/tick: no drag, no gravity, fluids do not push it | `Burst:128–132`, `NoDrag:24–25`, `Burst:643` | untested | |
| 2B3 | 160 mana until burst tick 60, then −4 a tick; the landing tick pays no loss; dead after tick 99 | `Burst:184–192`, `SpreaderBlock:54` | untested | |
| 2B4 | Lands on the first receiver its path hits: 2 blocks → 160, 13 → 148, 20 → 8, 21 → no fire | `docs/slices/s2.md` §0 A–D | untested | |
| 2B5 | Passes flowers, grass, leaves and its own spreader; passes mobs and players without effect | `Burst:513–524`, `:567–583` | untested | |
| 2B6 | A non-receiver block stops it: no delivery, burst gone, spreader free to fire again | `Burst:549`, `:578–583` | untested | |
| 2B7 | Exactly one delivery per burst; a pool that filled in flight clamps (no full check at impact) | `Burst:527–535`, `:589–610` | untested | |
| 2B8 | Firing lock is released by burst identity on landing or death; after `/kill`, by the 20-tick watchdog | `Burst:615–638`, `SpreaderBE:194–217`, `:751–759` | untested | |
| 2B9 | A burst in a non-ticking chunk freezes and keeps its spreader locked; unloading it frees the spreader; on reload it resumes and delivers once | `SpreaderBE:194–217` | untested | |
| 2B10 | A spreader and a half-height pool on the same Y: the burst hits the pool | `Burst:142`, pool `0..0.5` collider | untested | |
| 2B11 | A burst in flight at a save lands once after reload with the mana §0 predicts | `GeneralSavePolicy::Save` | untested | |
| 2B12 | A burst landing in another spreader fills it (spreaders accept bursts) | `SpreaderBE:148–150`, `:363` | untested | |
| 2S1 | Fires only when the traced burst would end on a receiver with room; a wall in the path → no fire | `SpreaderBE:437–440`, `:467–483`, `Burst:227–239` | untested | |
| 2S2 | Changing a block on the traced path re-traces at once (fire starts / stops next tick) | `SpreaderBE:190–191`, `:418–433` | untested | |
| 2S3 | The trace target may be a spreader with room | `SpreaderBE:363` | untested | |
| 2S4 | Pulls `min(pool mana, room)` each tick from each adjacent pool that is not its receiver, in down-up-north-south-west-east order (no first-tick skip: one tick earlier than upstream on placement) | `SpreaderBE:165–186` | untested | |
| 2S5 | Fire sound `botania:spreader_fire`, blocks, volume 0.05, pitch 0.7–1.0, subtitle "Spreader fwooshes" | `SpreaderBE:447–448`, jar `sounds.json` | untested | |
| 2P1 | Comparator reads the pool: 0 empty, ≥ 1 with any mana, 15 full, linear between; updates on burst delivery and pull | TODO verify `ManaPoolBlock` | untested | |
| 2R1 | The spreader body is drawn by its block entity, turned to the aim (opening faces the aim), not in the chunk mesh | `SpreaderBlock:143`, `SpreaderBER:45–66` | untested | |
| 2R2 | The core turns 1°/tick about the body's axis and bobs 0.05 blocks | `SpreaderBER:69–78` | untested | |
| 2R3 | Aim changes (`/botania aim`, placement) and chunk reload show the new aim on the client | `block_entity_update_tag` | untested | |
| 2F1 | Each burst leaves a green wisp trail, smaller as it loses mana | `Burst:373–453` | untested | |
| 2F2 | A burst that stops shows wisps and a sparkle at the impact | `Burst:457–476` | untested | |

## Slice 3: materials and crafting

Suite `tests/ingame-s3.sh`. Pin: Sunrise Dev 2026-12-02 `814d486`. Parity line: **0 / 0 Same** (no in-game run yet).
Scope: petals and mystical flowers, the Petal Apothecary, the Pure Daisy, livingrock and livingwood, Mana Pool infusion, the jar recipes for the slice-1 blocks. Row ids `3<letter><n>`.

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|

## Slice 4: wand and lexicon

Suite `tests/ingame-s4.sh`. Pin: Sunrise Dev 2026-12-02 `814d486`. Parity line: **0 / 0 Same** (no in-game run yet).
Scope: Wand of the Forest binding and HUD, the Lexica Botania. Row ids `4<letter><n>`.

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|

## Slice 5: catalogues

Suite `tests/ingame-s5.sh`. Pin: Sunrise Dev 2026-12-02 `814d486`. Parity line: **0 / 0 Same** (no in-game run yet).
Scope: the remaining generating and functional flowers, Runic Altar and runes, spreader and pool variants, lenses, sparks, mana items, Terrestrial Agglomeration Plate, Alfheim and Gaia. Row ids `5<letter><n>`.

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|

## Not in a slice yet (counted separately, not in any parity line)

Anything from the jar that no slice above has taken. See `docs/plan.md` §2 and §3.
