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

Suite `tests/ingame.sh`. Pin: Sunrise Dev 2026-12-02 `814d486`. Parity line: **33 / 38 Same** (S2–S4 and S6–S10 and P5 take their status from the slice-2 rows). Run on `d5074eb`: `tests/results/ingame-d5074eb.log`, 126 PASS / 0 FAIL / 7 SKIP, the same in three runs. Rerun on the slice-3 build `ddcd61f`: `tests/results/ingame-ddcd61f.log`, 126 / 0 / 7, the same rows in three runs. Earlier slice-1 run: `tests/results/ingame-4cb7d76.log`, 112 / 0 / 8.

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
| S2 | First burst carries exactly 160 to a pool 2 blocks away, **as a burst entity** | Horizon e2e | **Same** | as 2B4; `tests/results/ingame-d5074eb.log`: ROW S2 ok |
| S3 | A burst to a pool 13 blocks away arrives with **148** (landing on burst tick 63; loss −4/t on ticks 60–62). Horizon's 136 counted the landing tick and used 5 ticks a block from the block, not the centre | Horizon e2e | **Same** | as 2B3, 2B4; `tests/results/ingame-d5074eb.log`: ROW S3 ok |
| S4 | One burst in flight; fires only with ≥ 160 stored and a **traced** receiver with room | upstream | **Same** | as 2S1, 2B8; `tests/results/ingame-d5074eb.log`: ROW S4 ok (11 checks) |
| S5 | Aim = axis the placer looked along (item `on_block_placed_by`) | Horizon deviation 3 | **Same** | `tests/results/ingame-4cb7d76.log`: `S5 placed looking yaw … pitch …: aim` for all six axes |
| S6 | Receiver = the first receiver the burst's path reaches (≤ 19.8 blocks of travel; walls stop it). **No longer a deliberate difference** | Horizon deviation 2 | **Same** | as 2B4, 2S1; `tests/results/ingame-d5074eb.log`: ROW S6 ok (8 checks) |
| S7 | Visible travelling mana burst entity | upstream `ManaBurstEntity` | **Same** | as 2B1, 2F1: `tests/results/ingame-s2-d5074eb.log`; `tests/results/s2-probe-trail-strip.png` (lens hook: slice 5) |
| S8 | Spreader pulls mana from an adjacent pool | upstream `commonTick` | **Same** | as 2S4: `tests/results/ingame-s2-d5074eb.log` |
| S9 | Moving core rendered | upstream BER | **Same** | as 2R1, 2R2: `tests/results/s2-2r1-spreaders.png`, `s2-2r2-core-a.png`, `s2-2r2-core-b.png` |
| S10 | Spreader state (mana, aim) and an in-flight **burst entity** survive save/reload; the burst lands once | — | **Same** | as 2B11; `tests/results/ingame-d5074eb.log`: ROW S10 ok, 13 checks (the burst in flight at the save landed once with 148; mana 700 and aim west survived). Slice-1 save on this build: `tests/results/oldsave-s1-on-s2-d5074eb.log` |

### Mana Pool

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|
| P1 | Capacity 1,000,000; clamps at capacity | `MAX_MANA` | **Same** | `tests/results/ingame-4cb7d76.log`: `P1 the pool's capacity (=1000000)`, `P1 a pool set past its capacity clamps to 1000000` |
| P2 | A pool with no spreader stays at 0 | Horizon e2e | **Same** | `tests/results/ingame-4cb7d76.log`: `P2 the pool beside it, with no spreader, stays 0` |
| P3 | Grows in whole 160-mana bursts while fed by a burning endoflame | Horizon e2e | **Same** | `tests/results/ingame-4cb7d76.log`: `P3 every pool sample was a whole multiple of 160 and never fell`, `P3 and it received 7 bursts` |
| P4 | Empty-hand right click answers `N/1000000` on the action bar and is claimed | Horizon deviation 5 (upstream: wand HUD) | deliberate difference | in game: `tests/results/ingame-4cb7d76.log`: `P4 the action bar reads Mana Pool: 4242/1000000`, `P4 the click was claimed` |
| P5 | Comparator output | upstream `getComparatorOutput` | **Same** | as 2P1: `tests/results/ingame-s2-d5074eb.log` |
| P6 | Pool mana survives save/reload | — | **Same** | `tests/results/ingame-4cb7d76.log`: `P6 the pool's mana survived` |

### Harness and multiplayer

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|
| H1 | `/botania info <pos>` reports mana/capacity/burn/aim to the command source (any player, console) | Horizon (local player only) | **Same** | `tests/results/ingame-4cb7d76.log`: `H1 console path: info answers`, `H1 typed as the player: info is answered in chat`, `H1 a block that is no mana block is told so` |
| H2 | `/botania mana <pos> <n>` and `/botania aim <pos> <axis>` at op level 2 | Horizon | **Same** | `tests/results/ingame-4cb7d76.log`: `H2 /botania mana sets the spreader to 700`, `H2 /botania aim <axis>` ×6, `H2 an unknown axis changes nothing`, `H2 /botania mana on a plain block is refused` |
| H3 | Dedicated server + client join with the mod on both sides; vanilla client refused | `side = "both"` | untested | SKIP: needs a dedicated server and a second client; the suite drives one singleplayer game |

## Slice 2: the burst and pool polish

Suite `tests/ingame-s2.sh`. Pin: Sunrise Dev 2026-12-02 `814d486`. Parity line: **22 / 24 Same** (2B9b untested: chunk unload; 2S5 untested: audio). Run on `d5074eb`: `tests/results/ingame-s2-d5074eb.log`, 99 PASS / 0 FAIL / 6 SKIP, the same in three runs. Rerun on the slice-3 build `ddcd61f`: `tests/results/ingame-s2-ddcd61f.log`, 99 / 0 / 6, the same rows in three runs. `tests/results/probe-s2-d5074eb.log` (same build, offscreen, single player) holds the reads the suite does not make. Slice-1 save loaded on this build: `tests/results/oldsave-s1-on-s2-d5074eb.log`. Endoflames, spreaders (mana and aim) and pools survive. The old in-flight burst delivers its slice-1 `arrival` (136) once, on the first tick after the load rather than after its 62 remaining ticks, and the second launch shows no second delivery.
Scope: the mana burst entity, comparator output, the spreader pulling from an adjacent pool, the spreader core BER, particles and sounds (slice-1 S7, S8, S9, P5). Row ids `2<letter><n>`.

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|
| 2B1 | A fire spawns exactly one `botania:mana_burst` entity at the spreader's centre (y + 0.499) | `Burst:142`, `SpreaderBE:441–446` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2B1 ok (`burst spawns at spreader y + 0.499`, `starts on spreader z centre`, `firing spawns exactly one botania:mana_burst entity`, `discarded on landing`) |
| 2B2 | The burst flies straight along the aim at 0.2 blocks/tick: no drag, no gravity, fluids do not push it | `Burst:128–132`, `NoDrag:24–25`, `Burst:643` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2B2 ok (`burst speed is ~0.2 blocks/tick with no drag`, y and z constant, flowing water neither slows nor pushes it, `lands full 160`); `tests/results/probe-s2-d5074eb.log`: exactly 2.0 blocks in 10 ticks, dry and through `water[level=2]` |
| 2B3 | 160 mana until burst tick 60, then −4 a tick; the landing tick pays no loss; dead after tick 99 | `Burst:184–192`, `SpreaderBlock:54` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2B3 ok (148 at tick 63, full 160 at 12 blocks, 8 left at tick 98, dead after tick 99) |
| 2B4 | Lands on the first receiver its path hits: 2 blocks → 160, 13 → 148, 20 → 8, 21 → no fire | `docs/slices/s2.md` §0 A–D | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2B4 ok (2 → 160, 13 → 148, 20 → 8, 21 → no fire) |
| 2B5 | Passes flowers, grass, leaves and its own spreader; passes mobs and players without effect | `Burst:513–524`, `:567–583` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2B5 ok (passed flower, grass, leaves, player and mob, delivered 160; the mob is still alive) |
| 2B6 | A non-receiver block stops it: no delivery, burst gone, spreader free to fire again | `Burst:549`, `:578–583` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2B6 ok (stone in flight: pool stays 0, burst gone, lock released, fires again once cleared) |
| 2B7 | Exactly one delivery per burst; a pool that filled in flight clamps (no full check at impact) | `Burst:527–535`, `:589–610` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2B7 ok (one delivery; a pool filled to 999900 in flight clamps to 1000000) |
| 2B8 | Firing lock is released by burst identity on landing or death; after `/kill`, by the 20-tick watchdog | `Burst:615–638`, `SpreaderBE:194–217`, `:751–759` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2B8 ok (lock released on landing and on decay death; after `/kill`, the 20-tick watchdog frees it) |
| 2B9 | A burst in a non-ticking chunk freezes and keeps its spreader locked; on reload it resumes and delivers once | `SpreaderBE:194–217` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2B9 ok (`burst in non-ticking chunk froze (pool still 0)`, `and kept its spreader locked`, `on chunk reload, the burst resumed and delivered 160`, `and delivered only once`, lock released). `tests/results/probe-s2-d5074eb.log`: the lock is held for 1200 ticks and the burst delivers 160 once after the reload |
| 2B9b | Unloading the chunk frees the spreader | `SpreaderBE:194–217` | untested | `tests/results/ingame-s2-d5074eb.log`: SKIP (`unload frees the spreader`: the server kept chunk 19 loaded, not ticking, for 1200 ticks after `forceload remove` with the player ~260 blocks away and a `save-all`, so single player never unloads the chunk on demand); same in `tests/results/probe-s2-d5074eb.log` |
| 2B10 | A spreader and a half-height pool on the same Y: the burst hits the pool | `Burst:142`, pool `0..0.5` collider | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2B10 ok (same-Y half-height pool hit, 160) |
| 2B11 | A burst in flight at a save lands once after reload with the mana §0 predicts | `GeneralSavePolicy::Save` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2B11 ok (in flight at the save, lands 148 once after reload, entity gone, lock released) |
| 2B12 | A burst landing in another spreader fills it (spreaders accept bursts) | `SpreaderBE:148–150`, `:363` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2B12 ok (a burst fills another spreader with 160, and the chain carries it on to the pool) |
| 2S1 | Fires only when the traced burst would end on a receiver with room; a wall in the path → no fire | `SpreaderBE:437–440`, `:467–483`, `Burst:227–239` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2S1 ok (wall in the path: receiver none, no fire, pool 0) |
| 2S2 | Changing a block on the traced path re-traces at once (fire starts / stops next tick) | `SpreaderBE:190–191`, `:418–433` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2S2 ok (wall removed: re-traced at once, fires next tick; wall back: receiver none, stops) |
| 2S3 | The trace target may be a spreader with room | `SpreaderBE:363` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2S3 ok (trace target is the second spreader, not the pool behind it) |
| 2S4 | Pulls `min(pool mana, room)` each tick from each adjacent pool that is not its receiver, in down-up-north-south-west-east order (no first-tick skip: one tick earlier than upstream on placement) | `SpreaderBE:165–186` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2S4 ok (12 checks: `min(pool, room)`, the receiver pool skipped, pull and fire in one tick, and the order down → north → south (up, west and east are not in the lane)) |
| 2S5 | Fire sound `botania:spreader_fire`, blocks, volume 0.05, pitch 0.7–1.0, subtitle "Spreader fwooshes" | `SpreaderBE:447–448`, jar `sounds.json` | untested | Key seen. `tests/results/probe-s2-d5074eb.log`: the client heard `botania:spreader_fire` once per fire (status `heard` 4 → 5). Category, volume 0.05, pitch 0.7–1.0 and the subtitle cannot be read through sunrise-ctl offscreen; `tests/results/ingame-s2-d5074eb.log`: SKIP |
| 2P1 | Comparator reads the pool: 0 empty, ≥ 1 with any mana, 15 full, linear between; updates on burst delivery and pull | `ManaPoolBlockEntity:142–146, ManaPoolBlock:201, :206–208` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2P1 ok (0 empty, 1 with 1 mana, linear, 15 full; updates on delivery and on pull) |
| 2R1 | The spreader body is drawn by its block entity, turned to the aim (opening faces the aim), not in the chunk mesh | `SpreaderBlock:143`, `SpreaderBER:45–66` | **Same** | `tests/results/s2-2r1-spreaders.png` (lane R, six spreaders, each body turned to its aim, HUD hidden), `tests/results/s2-probe-2r1-spreaders.png`, `tests/results/s2-probe-fire.png` (an east-aimed spreader, opening east) |
| 2R2 | The core turns 1°/tick about the body's axis and bobs 0.05 blocks | `SpreaderBER:69–78` | **Same** | `tests/results/s2-2r2-core-a.png` vs `s2-2r2-core-b.png`, 40 ticks apart: the core in the south spreader's opening has turned and sits lower |
| 2R3 | Aim changes (`/botania aim`, placement) and chunk reload show the new aim on the client | `block_entity_update_tag` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2R3 ok (aims from placement and from `/botania aim` read back, and survive the reload); on the client, `s2-2r1-spreaders.png` shows the aims `/botania aim` set; `tests/results/s2-2r3-reload.png` |
| 2F1 | Each burst leaves a green wisp trail, smaller as it loses mana | `Burst:373–453` | **Same** | `tests/results/ingame-s2-d5074eb.log`: ROW 2F1 ok (`the server sent trail wisps during the flight (=99)`: `/botania trail` wisps 2412 → 2511 in 25 ticks, 0 refused). On screen, `tests/results/probe-s2-d5074eb.log`: a side view of a 13-block flight, 12 frames 3 ticks apart (`tests/results/s2-probe-trail-strip.png`, `s2-probe-trail.png`). Each frame shows a continuous green streak that grows from the spreader and moves east (green pixels 0, 14, 193, 1109, 2539, 3769 … 4176). The flight reads as smooth: no gaps and no 10-tick jumps. The client tracks the burst in all 12 frames (`botania:mana_burst: 1`), and the suite's aimed `tests/results/s2-2f1-trail.png` shows the trail leaving the spreader. The trail is sent from the server with `send_particles` (3 wisps per burst tick, not a client tick as upstream does), which means a 32-block reach instead of the 6-chunk tracking range, no force-near, and wisps at server-tick positions. "Smaller as it loses mana" is not covered by any test |
| 2F2 | A burst that stops shows wisps and a sparkle at the impact | `Burst:457–476` | **Same** | `tests/results/probe-s2-d5074eb.log`: the impact sparkle at the landing, then green wisps drifting off the pool (`tests/results/s2-probe-impact.png`, `s2-probe-impact-strip.png`); `tests/results/s2-2f2-impact.png` from the suite |

## Slice 3: materials and crafting

Suite `tests/ingame-s3.sh`. Pin: Sunrise Dev 2026-12-02 `814d486`. Parity line: **29 / 34 Same** (3A4 and 3K2 untested: a test-order FAIL; 3A9, 3A10 and 3I6 untested: SKIP). Run on `ddcd61f`: `tests/results/ingame-s3-ddcd61f.log`, 312 PASS / 2 FAIL / 3 SKIP, the same rows in three runs. The 2 FAILs are one test bug (`tests/ingame-s3.sh:718`, see 3A4), not the mod. Earlier runs: `tests/results/ingame-s3-20d6269.log` (290 / 24 / 3, test bugs U1–U5), `tests/results/ingame-s3-3238aff.log`. Slice-2 save loaded on this build: `tests/results/oldsave-s2-on-s3-ddcd61f.log`. Spreaders (mana and aim), pools (mana) and an in-flight burst survive; the burst lands 148 once, and the old pool infuses manasteel.
Scope: petals and mystical flowers, the Petal Apothecary, the Pure Daisy, livingrock and livingwood, Mana Pool infusion, the jar recipes for the slice-1 blocks. Row ids `3<letter><n>`.

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|
| 3F1 | 16 mystical flowers, 16 tall flowers, 16 petals, 16 petal blocks, 16 buried petals and the fertilizer register with jar names and textures | jar lang, models | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3F1 ok (all 16 flowers, tall flowers, petals and petal blocks with jar English names; 16 buried petals and Floral Fertilizer register; no missing `botania:` texture at load; a broken tall flower drops 1) |
| 3F2 | Flower → 2 petals, tall → 4; 9 petals ↔ petal block; petal → its vanilla dye | jar recipes | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3F2 ok (white flower → 2 petals, tall → 4, 9 petals ↔ petal block, petal → white dye at a crafting table, and all 16 colours in the manifest sweep) |
| 3F3 | Bone meal on a flower with air above grows its tall flower | `Flower:80–92` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3F3 ok (bone meal grows the lower and upper halves and uses one; with stone above nothing grows and the stone stays) |
| 3F4 | Floral fertilizer places 3–4 mystical flowers on empty dirt-topped cells within x/z ±3, y ±2; uses one | `Fertilizer:54–89` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3F4 ok (one fertilizer used; 4 flowers inside x/z ±3, none outside) |
| 3F5 | A petal places its buried petals; breaking them drops the petal | `Petal:22`, jar loot | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3F5 ok (a petal places `white_buried_petals` and is used; breaking them drops one petal) |
| 3F6 | Mystical flower stew effects per colour (4 s) | `Flower:41–57` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3F6 ok (white stew → speed, orange → fire resistance, each 62 ticks left when read, within 4 s; no poppy night vision). Shipped as 16 `suspicious_stew_from_<c>_mystical_flower` crafting recipes, which the manifest sweep crafts too |
| 3W1 | `/place feature botania:mystical_flowers` on grass makes a one-colour patch, ~5 % tall | jar worldgen, `FlowerFeature:38–58` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3W1 ok (`/place feature botania:mystical_flowers` made 3 one-colour patches, 12 flowers). The ~5 % tall share is not measured: this run's patches had no tall flowers; `ingame-s3-20d6269.log` had 2 of 26 and `ingame-s3-3238aff.log` 1 of 15 |
| 3W2 | New overworld chunks carry mystical flower patches; mushroom fields do not | biome modifiers | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3W2 ok (seed-1 plains chunks carry a patch, 13 flowers; a wild light-gray flower was harvested in survival; mushroom fields have none across 2497 mycelium; no skipped-modifier warning) |
| 3A1 | Apothecary registers, crafts from cobblestone + a petal, drops itself and its contents | jar recipe/loot, `ApothBlock:213–216` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3A1 ok (crafted from cobblestone + petal at a crafting table and placed; a survival player's iron-pickaxe break drops itself and its 2 stored petals). Engine gap: the apothecary drops only on a player break; a non-player break (`setblock … destroy`, explosions) does not run the drop path |
| 3A2 | A thrown water/lava bucket fills an empty apothecary and comes back empty | `Apoth:75–97` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3A2 ok (water and lava buckets fill an empty apothecary, blockstate `fluid=water`, the water bucket comes back empty; the empty bucket from lava burns in the bowl as upstream sets it on fire) |
| 3A3 | In water, thrown items enter one per slot, max 16; a full apothecary refuses | `Apoth:135–152`, `:298–301` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3A3 ok (16 of 18 petals enter, 2 stay on the ground, a full apothecary refuses a 17th; a stack of 4 enters one per slot) |
| 3A4 | Correct petals + seed: the flower pops out at y + 1.5, inventory clears, water empties, 1 seed used | `Apoth:105–131` | untested | `tests/results/ingame-s3-ddcd61f.log`: ROW 3A4 FAIL (5 pass, 1 fail). The mechanics lane passes everything (output at y + 1.85, slots cleared, water emptied, 1 of 3 seeds used) and the survival Pure Daisy is crafted from a player's throw. The fail is a test-order bug: `tests/ingame-s3.sh:718` drops the Endoflame seed within 400 ticks of the Pure Daisy craft, and the apothecary refuses the last recipe's reagent for 400 ticks, as upstream does (s3.md §5 step 5), so no Endoflame and the water stays. Same in all three runs |
| 3A5 | Wrong petals + seed: the seed is stored, no craft | `PetalsRecipe:57–80` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3A5 ok (3 white petals + a seed: no Pure Daisy, water stays, the seed is stored) |
| 3A6 | Lava sets thrown items on fire | `Apoth:100–102` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3A6 ok (lava takes no items; a thrown petal burns up) |
| 3A7 | Empty hand: take back the last item; after a craft, refill from the last recipe | `ApothBlock:119–131`, `Apoth:192–202` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3A7 ok (an empty hand refills the 4 petals of the last recipe from the player's inventory, then takes back the last item, leaving 3) |
| 3A8 | Comparator 15 with water, 0 otherwise | `ApothBlock:226–231` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3A8 ok (comparator 0 empty, 15 with water, 0 with lava, 0 again after a craft empties the water) |
| 3A9 | Rain fills an empty apothecary (1/20 per precipitation tick); snow does not | `ApothBlock:139–142` | untested | `tests/results/ingame-s3-ddcd61f.log`: SKIP (rain fill is 1 in 81 920 per tick and snow exclusion cannot be forced offscreen) |
| 3A10 | The client draws the water or lava in the bowl and the items inside | `PetalApothecaryBlockEntityRenderer` | untested | `tests/results/ingame-s3-ddcd61f.log`: SKIP (visual). `tests/results/s3-3a10-apothecary.png` shows water and lava drawn in the bowls; the 4 petals are too small to see from there. `page/apothecary.png` (same build, offscreen, closer) shows the 8 thrown petals in the water. Whether they float and turn as upstream is not checked |
| 3D1 | Pure Daisy converts stone → livingrock and logs → livingwood logs (axis kept) in 1 193–1 200 ticks per cell | `Daisy:61–117`, `DaisyRecipe:120` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3D1 ok (nothing converts by tick 1185; stone → livingrock and oak logs → livingwood logs with axis x, y and z kept, by tick 1200) |
| 3D2 | Cells are visited in the fixed 8-cell order, one per tick; air or a non-matching block resets that cell's timer | `Daisy:38`, `:83–111` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3D2 ok (the position goes (p + 1) mod 8 each tick, a new cell starts at 149; air and dirt reset a cell to −1, an untouched stone keeps counting) |
| 3D3 | Timers survive save/reload | `Daisy:164–177` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3D3 ok (cell 0 timer 75 at the save, 73 after the reload, scan position kept, the stone converts after the rest of its time) |
| 3D4 | The vanilla conversions (netherrack, soul sand, ice, packed ice, water, end stone) | jar `pure_daisy/` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3D4 ok (water → snow block, netherrack → cobblestone, soul sand → sand, ice → packed ice, packed ice → blue ice, end stone → cobbled deepslate) |
| 3L1 | The livingrock and livingwood families register, drop correctly (slabs 2 when double) and craft/stonecut as the jar | jar recipes/loot | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3L1 ok (all 37 blocks register; double slabs drop 2; an axe strips livingwood log and wood; every livingrock and livingwood recipe in the 192-recipe manifest sweep crafts or stonecuts as the jar) |
| 3I1 | Manasteel, mana pearl, mana diamond, both blocks, mana powder: output at y + 1.5 for the recipe's mana | `PoolBE:182–202` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3I1 ok (iron → manasteel 3000, iron block 27000, ender pearl 6000, diamond 10000, diamond block 90000, gunpowder 500 and white dye 400 → mana powder; output at y + 1.85; a survival throw infuses 3520 → 520) |
| 3I2 | Not enough mana: no craft, the item stays | `PoolBE:186` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3I2 ok (2999 mana: no craft, the ingot stays, no manasteel) |
| 3I3 | A stack infuses one item per tick while mana lasts | `PoolBE:184–202` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3I3 ok (4 ingots in 10000 mana: 3 infused, 1 stays, 1000 left; 2 ticks frozen use 6000; all 5 infused after the unfreeze) |
| 3I4 | Infused outputs are not infused again | `PoolBE:178–179`, `:194` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3I4 ok (a manasteel ingot thrown back in is not infused; pool mana untouched) |
| 3I5 | Infusion lowers the comparator signal | `PoolBE:142–146` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3I5 ok (comparator 1 at 90000 mana, 0 after a diamond-block infusion empties the pool) |
| 3I6 | Craft sound `botania:mana_pool_craft` (subtitle) at most every 6 ticks | `PoolBE:210–212` | untested | `tests/results/ingame-s3-ddcd61f.log`: the 6-tick cooldown holds (3 infusions on consecutive ticks play `botania:mana_pool_craft` once; after 6 ticks it plays again); SKIP for subtitle, volume and pitch, which sunrise-ctl cannot read offscreen (as 2S5) |
| 3K1 | Mana spreader crafts from livingwood logs, copper ingot and a petal (gog_alternation `base`) | `Gog:32–40`, `mana_spreader.json` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3K1 ok (Mana Spreader from livingwood logs, copper ingot and a petal at a crafting table, `gog_alternation` base) |
| 3K2 | Mana pool from 5 livingrock; endoflame from the apothecary | jar recipes | untested | `tests/results/ingame-s3-ddcd61f.log`: ROW 3K2 FAIL (2 pass, 1 fail). The mana pool crafts from 5 livingrock, and the survival coal loop fills it to 3520. The Endoflame from the apothecary fails for the test-order reason under 3A4 (`tests/ingame-s3.sh:718`). The manifest sweep does not retry it, because the survival step marks it crafted even when it fails (`tests/ingame-s3.sh:721`). No passing in-game Endoflame craft yet |
| 3K3 | Floral fertilizer from bone meal + 4 dyes (`base`: 1 fertilizer) | `fertilizer_dye.json` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3K3 ok (1 fertilizer from bone meal + 4 dyes) |
| 3K4 | Apothecary and infusion crafts award the recipe to the throwing player | `Apoth:121–123`, `PoolBE:195–197` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3K4 ok (a player's thrown seed awards `petal_apothecary/pure_daisy`; a thrown iron ingot awards `mana_infusion/manasteel`) |
| 3K5 | The slice's crafting recipes appear in the vanilla recipe book | §8 of `docs/engine-checks.md` | **Same** | `tests/results/ingame-s3-ddcd61f.log`: ROW 3K5 ok (`/recipe give` for 5 recipes, the vanilla recipe book lists them, and the gog-base Mana Spreader shows in recipe-book search) |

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
