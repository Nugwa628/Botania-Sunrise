# Tests

The in-game suites drive a real Sunrise (Dev 2026-12-02 `814d486`) through `sunrise-ctl`. Each slice has one suite,
and every suite sources the shared harness `tests/lib/ingame-common.sh`:

| Suite | Slice | PARITY section | Log |
|---|---|---|---|
| `tests/ingame.sh` | 1, the mana loop | `## Slice 1:` | `tests/results/ingame-<commit>.log` |
| `tests/ingame-s2.sh` | 2, the burst and pool polish | `## Slice 2:` | `tests/results/ingame-s2-<commit>.log` |
| `tests/ingame-sN.sh` | N ≥ 3 | `## Slice N:` | `tests/results/ingame-sN-<commit>.log` |
| `tests/ingame-s5.sh` | 5, catalogues batch 1 | `## Slice 5:` | `tests/results/ingame-s5-<commit>.log` |
| `tests/ingame-s6.sh` | 6, sparks and terrasteel | `## Slice 6:` | `tests/results/ingame-s6-<commit>.log` |
| `tests/ingame-s7.sh` | 7, mana items and manasteel gear | `## Slice 7:` | `tests/results/ingame-s7-<commit>.log` |
| `tests/ingame-s8.sh` | 8, Alfheim: gateway, pylon, pixie, elementium, bifrost | `## Slice 8:` | `tests/results/ingame-s8-<commit>.log` |
| `tests/ingame-s9.sh` | 9, the remaining flowers | `## Slice 9:` | `tests/results/ingame-s9-<commit>.log` |
| `tests/ingame-s10.sh` | 10, the Gaia Guardian, relics and terrasteel gear | `## Slice 10:` | `tests/results/ingame-s10-<commit>.log` |

```
cargo sunrise-mod build            # a suite launches the game with `cargo sunrise-mod run`
tests/ingame.sh                    # exit 1 if any check FAILs
BOTANIA_SHOW_WINDOW=1 tests/ingame.sh   # show the window (default: --offscreen, no window, no focus)
```

A suite launches its own game (twice when it checks save and reload) and needs the socket and the game dir to itself;
it refuses to start if something already answers on the socket. It never touches another game, and it drives one
singleplayer game only: no dedicated server, no second client. Run one suite at a time.

| Variable | Default (N is the slice) |
|---|---|
| `SOCK` | `$XDG_RUNTIME_DIR/botania-sN.sock` |
| `GAME_DIR` | `~/code/botania-port/run/game-sN` |
| `WORLD` | `BotaniaIngame` for slice 1, `BotaniaIngameSN` after (deleted and recreated on every run) |
| `CTL` | the pinned SDK's `sunrise-ctl` |
| `RESOURCES` | the pinned SDK's prepared 26.3 resources |
| `BOTANIA_SHOW_WINDOW` | unset; `1` shows the window |

The log name gets `-dirty` when `src`, `data`, `assets` or `content` have uncommitted changes. **Everything a suite
prints passes through one filter that writes `$HOME` as `~`** (the header's game dir, `SETUP` lines, the socket, any
error text), so a committed log never holds a home path.

Each check prints `PASS`, `FAIL` or `SKIP` followed by its **PARITY row id** and what it checked, for example
`PASS E4 one coal burns 800 ticks: ...` or `PASS 2S1 ...`. Lines that start with two spaces are measurements. The run
ends with one `ROW` line per row of the suite's own PARITY section (`ok`, `FAIL`, `skipped` or `no check`) and
`RESULT pass=N fail=N skip=N`. **A row is "Same" only when its ROW line says `ok` and the log is cited in the Evidence
column**; a `SKIP` is never a pass. `SETUP` lines are not PARITY rows: they report a lane that could not be built or a
game that did not start.

## The shared harness: `tests/lib/ingame-common.sh`

A new slice suite is:

```bash
#!/bin/bash
# shellcheck source=tests/lib/ingame-common.sh
source "$(dirname "$0")/lib/ingame-common.sh"
ingame_init 2                              # slice 2: defaults, log, header, busy-socket refusal, fresh world
launch fresh
ingame_platform -2 -2 40 110 36 56         # dirt at y=99, air above, the player parked at 36 56
put botania:mana_spreader 4 16; ...        # build lanes, then checks tagged 2<letter><n>
save_and_relaunch                          # optional phase 2 on the same world
shutdown
ingame_finish                              # ROW lines for "## Slice 2:", RESULT, exit 1 on any FAIL
```

Sourcing it `cd`s to the repo root and sets `set -u`, `Y=100` (the level the blocks stand on) and the counters.

| Group | Function | What it does |
|---|---|---|
| run | `ingame_init N` | sets `SLICE`, `CTL`, `SOCK`, `GAME_DIR`, `RESOURCES`, `WORLD`, `COMMIT`, `LOG`, `GAMELOG`; opens the `~`-filtered log; prints the header; exits on a busy socket; deletes the world; traps `shutdown` on exit |
| | `launch fresh\|again` | starts the game and waits until it is ready; `fresh` also sets day, no daylight cycle, clear weather, peaceful, tile drops; `LAUNCH_DIR=DIR` builds and runs another checkout (slice 10's old-save phase) |
| | `shutdown` | quits the game this suite started (by its socket only) |
| | `save_and_relaunch` | `save`, `shutdown`, prints `== phase 2`, `launch again` |
| | `ingame_platform X0 Z0 X1 Z1 PX PZ` | forceloads the area, parks the player, lays dirt at `Y-1`, clears air to `Y+8`, kills dropped items |
| | `ingame_rows` / `ingame_finish` | the row ids of `## Slice $SLICE:` / the ROW report, `RESULT` and the exit status |
| checks | `ok L`, `no L DETAIL`, `skip L` | count a result against the row id that is `L`'s first word |
| | `check L TEXT RE`, `nocheck L TEXT RE` | TEXT matches / does not match the grep pattern |
| | `same L GOT WANT`, `between L V LO HI`, `isnum V` | exact value, inclusive range, integer test |
| control | `c ARGS` | `sunrise-ctl --socket $SOCK --timeout 90 ARGS` |
| | `cmd LINE`, `say LINE` | a console command, quiet / with its JSON answer |
| | `w TICKS` | wait that many game ticks |
| | `hand ITEM [N]` | put ITEM in the main hand and select it |
| readouts | `bt SUB ARGS` | `/botania SUB ARGS` on the console, typed as the player if the console path did not run it |
| | `info X Z` | the raw `/botania info X Y Z` answer |
| | `parse KEY TEXT` | `mana cap burn aim flight receiver t` from a readout, slice 8's `state ticksOpen ticksSinceLastItem stacks` (the Elven Gateway Core's line: `state off|on_x|on_z`; `variant` also reads `elven`), slice 5's `cooldown strength decay digesting streak foods ate filter facing wind powered redstone signal items variant lens`, and slice 6's `network upgrade outgoing inbound invis augment comparator activated center stage stageTicks item enchants axis platform recipe`; nothing when absent. `mana`/`cap` also read the enchanter's `mana N/REQUIRED`; `stage` answers `idle gatherenchants gathermana doenchant reset` for a name or an ordinal |
| | `spark_info X Z` | the `Spark above [x, y, z]: …` line under the block at X Y Z; nothing without a spark |
| | `mana X Z`, `burn X Z`, `now X Z` | one key read at X Z; `now` is the game time (`t=`, else `time query gametime`) |
| | `bmana X Z N`, `baim X Z AXIS` | `/botania mana` and `/botania aim` |
| world | `put BLOCK X Z` | `setblock`, a `FAIL SETUP` only when it did not take |
| | `drop_at ITEM X Z [DX] [COUNT]` | summon an item entity over X Z (DX blocks east) |
| | `dropped ITEM [RADIUS]` | how many of ITEM lie within RADIUS of the player |
| | `stand X Z` | tp the player 4 blocks south of X Z |
| server tests | `test_count CONDITION`, `entity_count SELECTOR` | the count `execute if` reports, 0 when it fails |
| | `data_value ARGS`, `block_nbt X Z KEY` | the value of a `data get`, without its type suffix; `absent` when there is none |
| frozen ticks | `step TICKS` | `tick step`, then a wall-clock wait (`w` does not advance under `tick freeze`) |
| | `burst_at` | `t x y z` of the nearest mana burst, read with ticking frozen |
| client | `target_is X YY Z`, `sneak_air` | the crosshair is on that block; sneak-use the held item at the sky |
| | `hud_px SHOT REF HEX` | pixels under the crosshair that differ from REF and match colour HEX |
| recipes | `resolve_recipe FILE` | one line per recipe with each tag resolved to an item; `RUNIC result count mana inputs…` for the altar (and its `runic_altar_head` variant); `botania:mana_upgrade`, `botania:mana_upgrade_shapeless` and `botania:twig_wand` read as `SHAPED` and `SHAPELESS`; `ELVEN_TRADE result count inputs…` for `botania:elven_trade` and `ELVEN_TRADE_LEXICON botania:lexicon 1` for the Lexica trade; `ORECHID output count kind inputtype input weight biome_bonus` for `botania:orechid`, `botania:orechid_ignem` and `botania:marimorphosis` (kind is the recipe type's last word) |
| stacks (slice 7+) | `slot_set SLOT ITEM[COMPONENTS] [N]` | `item replace` into inventory slot SLOT (0–8 hotbar, 9–35 inventory, 100–103 boots to helmet, −106 offhand); never waits, so it works under `tick freeze` |
| | `slot_data SLOT\|ID PATH`, `slot_mana`, `slot_damage`, `slot_item` | a value under `Inventory[…]` (armour and offhand fall back to `equipment`); `absent` when there is none; mana and damage read 0 when absent |
| | `drop_with HEIGHT ITEM COMPONENTS X Z` | an item entity with data components (`"botania:mana_item":{mana:5}`) |
| | `attr_value ATTR`, `at_player CONDITION`, `entity_id TYPE` | the player's attribute, an `execute at @s if` count, the control id of the nearest entity of a type |
| | `hold`, `survival`, `creative`, `click_top X Z [sneak]`, `empty_hand`, `clear_offhand` | the held-item and click drivers of slices 5 and 6, shared |
| | `set_at`, `air_at`, `spent`, `grew`, `gives_as`, `craft_data`, `recipe_known`, `makes`, `heard_once` | the slice-6 arena and check helpers, shared |
| | `with_mana ITEM N`, `default_is ITEM COMPONENT VALUE`, `wear SET`, `bottle_seed INDEX`, `drink SWIGS SEED`, `gametime` | slice-7 helpers, moved here in slice 8 |
| | `frozen`, `thaw`, `count_blocks REGEX X1 Y1 Z1 X2 Y2 Z2`, `block_light X Y Z` | `tick freeze` / `unfreeze`; blocks of a kind in a box; the stored block light of a cell (`sunrise-ctl light`) |
| frames | `px_near SHOT HEX TOL [box]`, `hotbar_px SHOT SLOT HEX`, `box_diff SHOT REF DX0 DY0 DX1 DY1`, `pictures_differ A B` | pixel counts and differences in a saved frame; boxes are in GUI pixels from the centre, with the game's automatic GUI scale |
| slice 10+ | `kv KEY TEXT`, `self_info` | a `KEY value` field of a readout (a `[bracketed]` value whole); `/botania info` with no position: the held relic, Terra Shatterer or helmet, else the Guardian within 32 blocks |
| | `uuid_of SELECTOR`, `bar_num ID WHAT`, `bar_count NAME` | an entity's hyphenated UUID; `bossbar get` as a number; how many custom boss bars carry a display name |
| | `drawn_diff LABEL SHOT REF "BOX" MIN` | over MIN pixels of a box (fractions of the frame) differ between two saved frames (moved here from `ingame-s9.sh`) |
| book | `book_point CATEGORY [ENTRY]`, `book_entry ROW PREFIX CATEGORY ENTRY` | open the Lexica and shoot an entry's first four spreads as `tests/results/PREFIX-book-CATEGORY-ENTRY-*.png` |

New readout keys go into `parse` (the one function that knows the format); a helper only one slice needs stays in
that slice's suite.

## `ingame.sh` — slice 1 in game

Reproduces the Horizon e2e (`docs/horizon/VALIDATION.md` §3) and adds give/place/drop, placement aim, the commands
and a save/reload phase.

### How state is read

Everything is read through the Horizon command surface, on the console path (`sunrise-ctl command`), falling back to
typing the line as the player (`sunrise-ctl chat`) and reading the chat:

- `/botania info <x> <y> <z>`: mana, capacity, burn, aim, burst in flight, traced receiver, game time
- `/botania mana <x> <y> <z> <n>` and `/botania aim <x> <y> <z> <axis>`: set state
- `/botania trail`: the server-sent burst trail's counters in this process (burst ticks a trail was sent for, wisps
  queued to nearby players and those refused); 2F1 checks that wisps rose during a flight

`/botania info` answers one line per query, for example:

```
Endoflame at [x, y, z]: 12/300 mana, burn 788 ticks, t=2203
Mana Spreader at [x, y, z]: 0/1000 mana, aim [1, 0, 0], in flight true, receiver [6, 100, 16], t=2203
Mana Pool at [x, y, z]: 160/1000000 mana, t=2203
```

A position that is no mana block answers `[x, y, z] is not a Botania mana block.`; one whose chunk the server has not
loaded answers `[x, y, z] is not loaded.` (2B9 uses it to tell a real unload from a loaded, non-ticking chunk). The reading is parsed loosely, by
key name (`N/CAP mana`, `burn N`, `aim [x, y, z]`, `in flight true|false`, `receiver [x, y, z]|none`, `t=N`), in
the one function `parse` in `tests/lib/ingame-common.sh`. If the Rust output changes shape, change only that function.

### Layout

One dirt platform at y=99, blocks at y=100, one lane per z row (8 apart) so nothing feeds or aims at the wrong block:

| Lane | z | What it holds | Rows |
|---|---|---|---|
| S | 104 | the 3 blocks given, placed, broken; a pool broken by hand in survival | C1-C3, C5, C6, C8, C9 |
| A | 8 | flower, spreader, pool, 2 blocks apart: the full loop, one coal | E4, E5, E9, P3 |
| B | 16 | spreader and pool 2 blocks apart | S2, S4, S6, P1 |
| C | 24 | spreader and pool 13 blocks apart | S3, S4, S6 |
| D | 32 | flower and pool, no spreader | E5, E6, P2, P4 |
| R6, R7 | 40, 48 | flower with a spreader 6 / 7 blocks away | E9 |
| E | 56 | six spreaders placed by the player, one facing each way | S5 |
| Q, Q2 | 64, 72 | fuel rules; a stack of 3 | E1, E2, E3, E7, E8 |
| G, H, I | 80, 88, 96 | what phase 2 reads back; H's spreader is at x=36 with no receiver within 20 blocks on any axis, its pool at (30, 96) | E10, S10, P6 |

Items are put on the ground with `summon minecraft:item` (the player stays away from them), not dropped by the player.

### Row ids

| Row | What the checks look at |
|---|---|
| C1-C3 | the endoflame, spreader and pool items can be given (`/give`, in the inventory) and the blocks placed by the player |
| C4 | the game log has no `missing texture for botania:` (the look of the blocks is not observable: log only) |
| C5 | breaking each block (`setblock ... destroy`) drops exactly one of itself |
| C6 | the flower stands on dirt (flower soil); no-collision is SKIPped (not observable) |
| C7 | SKIP: shape, hardness, sound and tool of the spreader are not observable |
| C8 | a pool broken in survival with a bare hand drops nothing; with an iron pickaxe it drops itself |
| C9 | the `give` feedback names each item (Endoflame, Mana Spreader, Mana Pool) |
| E1 | no fuel: 0 mana, not burning, also 100 ticks later |
| E2 | a dropped dirt is not consumed and burns nothing |
| E3 | coal 5 blocks away is ignored; coal 3 blocks away (the box edge) is taken |
| E4 | one coal burns about 800 ticks (the measured window is logged); burn falls one a tick |
| E5 | 3 mana every 2nd tick (rate on a flower with no spreader); about 1197 mana from one coal in total |
| E6 | with no spreader the flower fills to 300 and stops, still burning; capacity 300 |
| E7 | a lava bucket and the spreader item are refused (stay on the ground) |
| E8 | a stack of 3 shrinks by exactly one; a single coal is removed whole |
| E9 | the flower hands mana to a spreader 6 blocks away every tick, not to one 7 away |
| E10 | burn and mana survive the restart (phase 2) |
| S1 | capacity 1,000 (reported, and a larger value is clamped) |
| S2 | a pool 2 blocks away gets exactly 160 |
| S3 | a pool 13 blocks away gets 148 |
| S4 | one burst at a time; nothing fires below 160 or at a full pool; it fires once the pool has room |
| S5 | a spreader placed while looking along each of the six axes (set by `tp @s ... yaw pitch`) aims that way |
| S6 | traced receiver is reported; a stone wall clears it and blocks firing until removed |
| S7-S9 | SKIP: covered in `tests/ingame-s2.sh` |
| S10 | spreader mana, aim and the burst in flight survive the restart (phase 2, lands 148) |
| P1 | capacity 1,000,000 (reported, and a larger value is clamped) |
| P2 | a pool with no spreader stays 0 |
| P3 | the pool grows only in whole 160-mana bursts and ends on 7 of them from one coal |
| P4 | an empty-hand right click on a pool puts `Mana Pool: N/1000000` on the action bar and leaves the mana alone |
| P5 | SKIP: covered in `tests/ingame-s2.sh` (2P1) |
| P6 | the pool's mana survives the restart (phase 2) |
| H1 | `/botania info` answers on the console, typed as the player, and says so for a block that is not a mana block |
| H2 | `/botania mana` and `/botania aim` (all six axes) change state; an unknown axis and a plain block change nothing |
| H3 | SKIP: a dedicated server with a joined client needs a second game |

### Phase 2

Before the save the suite puts a flower mid-burn (G), a spreader with 700 mana aimed west and a pool with 123,456 (H),
and a spreader that has just fired a 13-block burst (I), then runs `/tick freeze` so the burst is still in flight when
the world is saved. The game is relaunched on the same world and the values are read back; the burst must still land
with exactly 148 and only once. If `/tick freeze` does not hold, the in-flight check is SKIPped rather than guessed.

### Not covered

H3 (dedicated server and joining client), and the visual rows C4 (beyond the log), C6 (collision), C7. P5 and S7–S9
are covered by `tests/ingame-s2.sh`. H2's op-level 2 refusal for a non-op is not tried (the suite's player is the
world's owner).

## `ingame-s2.sh` — slice 2 in game

Covers `PARITY.md`'s `## Slice 2:` rows (`docs/slices/s2.md` §0 and §8): the real `botania:mana_burst` entity, traced
firing, spreader-to-spreader chaining, adjacent-pool pull, pool comparator output, save/reload of an in-flight burst and
spreader aims, plus screenshots for the spreader BER and burst particles.

### Layout

One dirt platform at y=99, blocks at y=100 (except lane L9's down pool at y=99 and lane U in far chunks 18–19):

| Lane | z | What it holds | Rows |
|---|---|---|---|
| L1 | 8 | spreader and half-height pool 2 blocks east on the same Y | 2B4, 2B10, 2S5 |
| L2 | 16 | spreader and pool 13 blocks east (entity spawn, speed, decay, `/kill` watchdog) | 2B1, 2B2, 2B3, 2B4, 2B8 |
| L3 | 24 | spreader with pool 20 blocks east (removed mid-flight for tick-99 death), then 21 east | 2B3, 2B4, 2B8 |
| L4 | 32 | spreader and pool 8 blocks east across a flowing water stream | 2B2 |
| L5 | 40 | spreader and pool 8 blocks east through endoflame, `short_grass`, `oak_leaves`, player and passive mob | 2B5 |
| L6 | 48 | spreader and pool 12 blocks east (stone placed in flight; pool filled in flight) | 2B3, 2B6, 2B7 |
| L7 | 56 | spreader 1 → spreader 2 (5 east) with a pool behind spreader 2 | 2B12, 2S3 |
| L8 | 64 | spreader and pool 6 blocks east with a toggled stone wall between | 2S1, 2S2 |
| L9 | 72 | spreader beside its receiver pool and a non-receiver pool; second spreader with down/north/south pools for pull order | 2S4 |
| L10 | 80 | spreader, pool, comparator (`facing=west`), and an adjacent spreader to drain the pool | 2P1 |
| U | 8 (x=302..312) | cross-chunk spreader (chunk 18) and pool (chunk 19), un-forceloaded mid-flight then reloaded; the unload half is a SKIP unless the server really unloads chunk 19 within 1200 ticks | 2B9 |
| R | 88 | six spreaders aimed along each axis + two spreaders for aim change and phase-2 reload | 2R1, 2R2, 2R3 |
| F | 96 | spreader and pool 13 blocks east (trail and impact screenshots, phase-2 in-flight burst) | 2F1, 2F2, 2B11 |

### Screenshots and visual/audio rows

Visual and audio rows (`2S5`, `2R1`, `2R2`, `2F1`, `2F2`) are never marked `PASS` from logs alone; they record `SKIP`
after saving rendered frames to `tests/results/` for inspection (2F1 also checks the trail's wisp counter). Shots taken
from further than reach turn with `look-at X Y Z` (`face`), since `look-at block` needs a face within reach and leaves
the view unchanged without one; the 2R1 and 2F1 shots hide the HUD with F1 (`hud`):

- `tests/results/s2-2r1-spreaders.png`: six spreaders turned along all six axes
- `tests/results/s2-2r2-core-a.png` and `s2-2r2-core-b.png`: the same spreader 40 ticks apart (core rotation and bob)
- `tests/results/s2-2r3-reload.png`: spreaders after reload (paired with `/botania info` aim checks)
- `tests/results/s2-2f1-trail.png`: a burst mid-flight with its green wisp trail
- `tests/results/s2-2f2-impact.png`: a burst impacting a pool 4 blocks away (wisps and sparkle)

## `ingame-s5.sh` — slice 5 in game

Covers `PARITY.md`'s `## Slice 5:` rows (`docs/slices/s5.md` §8): six generating and six functional flowers, the Runic
Altar and its 16 recipes, the Pulse Mana Spreader, spreader lenses, padding and scaffolding, seven lenses, the diluted,
creative and fabulous pools and the new Lexica entries. It crafts from the shipped `data/botania/recipe` files and reads
`assets/botania/lexicon`, so it needs the imported assets of the build under test.

It uses one arena (x and z 0..40, blocks at y=100) that is wiped between cases, so no flower, pool, leaf or item
reaches into the next one. Between cases the player waits 12 blocks south of the centre: outside pickup and orb range,
inside the 16-block range at which sounds are sent. The crafting table stands at (38, 36).

- Functional flowers and the Hydroangeas and Thermalily are not `/botania mana` blocks: they are fed from a pool, or
  set with `data merge block`. The pulse spreader is aimed and filled with `data merge block`.
- Counters that would take too long (decay, burn) are moved with `data merge block` under `tick freeze` and `step`.
- Lens distances are chosen so that each lens delivers a different amount from the plain burst (`s5.md` §5.4).
- Agricarnation growth is `engine-blocked` (5F4): its block, binding, mana draw, HUD and readout count under 5F1, and
  5F4 only records the SKIP.
- Phase 2 relaunches the world and reads back a spreader's lens, the altar's items and mana, the Hopperhock's filter,
  the Daffomill's facing and a diluted pool.

Visual rows record `SKIP` after saving frames to `tests/results/`:

- `s5-altar-charging.png`, `s5-altar-full.png`, `s5-altar-crafted.png`: the altar's items, HUD and output (5A5)
- `s5-spreader-lens-wand.png`, `s5-spreader-padded.png`: the lens in the renderer and the HUD, padding and scaffolding (5S3)
- `s5-fabulous-a.png`, `s5-fabulous-b.png`: the fabulous pool's hue 60 ticks apart (5P3)
- `s5-hopperhock-wand.png`, `s5-agricarnation-wand.png`: HUD lines and icons (5F5, 5F1)
- `s5-book-<category>-<entry>-0.png` to `-3.png`: each new entry's first four spreads (5B1)

## `ingame-s6.sh` — slice 6 in game

Covers `PARITY.md`'s `## Slice 6:` rows (`docs/slices/s6.md` §8): the Spark and its four augments, the Spark Tinkerer,
the two catalysts and their `mana_infusion` recipes, the Mana Pylon and Mana Enchanter, the Terrestrial Agglomeration
Plate, terrasteel and the new Lexica entries. Like slice 5 it crafts from `data/botania/recipe` and reads
`assets/botania/lexicon`, so it needs the imported assets of the build under test, and it uses the same wiped arena.

- Sparks are only made and changed as a player does it: the item on the block, then an augment, dye or wand clicked on
  the spark entity. Their state is read from the spark line of `/botania info` (`data get entity` does not answer for a
  general entity at this pin).
- Transfer rates are measured under `tick freeze` and `step`, so they are exact.
- Pylon power is the third level cost the enchanting table offers (`sunrise-ctl menu`): at most 8 with no bookshelf,
  16–20 with one pylon, 30 with two.
- Phase 2 relaunches the world and reads back two sparks (and that mana still moves), a Tinkerer's augment, a charged
  plate and an enchanter waiting for mana.

Visual rows record `SKIP` after saving frames to `tests/results/`:

- `s6-spark-nowand.png`, `s6-spark-wand.png`, `s6-spark-recessive-wand.png`, `s6-spark-indicator.png`: the spark, its
  HUD and the network line (6K10, 6K7)
- `s6-enchanter-gathering.png`, `s6-enchanter-hud.png`: pylon wisps, floating item, floor overlay, HUD (6Y2, 6E3)
- `s6-plate-charging.png`: the plate's overlay and wisps (6P1, 6X4)
- `s6-book-<category>-<entry>-0.png` to `-3.png`: each new entry's first four spreads (6L1)

Not covered: invisible sparks (phantom ink is not shipped), Dispersive giving mana to items (none holds any), and who
besides the clicker sees the network line (one player).

## `ingame-s7.sh` — slice 7 in game

Covers `PARITY.md`'s `## Slice 7:` rows (`docs/slices/s7.md` §10): the mana item contract and the inventory handler, the Mana
Tablet, Mana Mirror and the Bands of Mana and Aura, the pool's `outputting` mode, the Dispersive spark, the Biscuit of
Totality and Mana in a Bottle, the Mana Quartz family, manasteel tools and armour, Manaweave, the Vitreous Pickaxe, the
new Lexica entries and a save and reload. Like slices 5 and 6 it crafts from `data/botania/recipe` and reads
`assets/botania/lexicon`, so it needs the imported assets of the build under test, and it uses the same wiped arena.

- Mana items sit in numbered inventory slots (`slot_set`) and are read back with `data get entity @s Inventory[{Slot:Nb}]`
  (`botania:mana_item` and `minecraft:damage`). Armour and offhand slots fall back to the `equipment` path when
  `Inventory` lacks them.
- `/tick freeze` stops the world but never the player, so a carried item keeps ticking under it. Pool and spark rates
  are exact under `tick freeze` and `step`; for carried items the suite puts every source in place before the damaged
  item, checks the exact price of the damaged points, and measures a rate against the game time (`tick rate 4` for the
  one-point-a-tick repair; the aura bands over 200 ticks).
- Item stats that live on the item prototype (durability, enchantability, repair) are read by setting that value as a
  component patch: a patch equal to the default is not saved on the stack. (`execute if items` matches no default
  component at this pin, vanilla tools included.)
- Pool charging and draining are measured on the pool's mana (1 000 a tick) and checked against the tablet once the player
  has stepped into the pool block to pick it up (the mana lost equals the mana gained).
- Repair costs are the deterministic way to read the tool discount: one damaged point costs twice the per-point mana
  (120 for the manasteel tools), less 10 % or 40 % with a full set and 5 % a level of Unbreaking.
- The bottle's effect is chosen by `java.util.Random(seed).nextInt(15)`; the suite finds a seed for each index it checks.
  Indices 0, 3, 5, 8 and 9 are random or have no readout and are a SKIP.
- Bars are checked by colour in the hotbar slot of a frame (`hotbar_px`); the creative tablet's name is checked for the
  EPIC colour in the held-item label.
- Freezing is read from health after 280 ticks in powder snow (easy, no natural regeneration), against iron boots.
- `7X3` asserts that Manaweave boots sink into powder snow while leather boots stand: when the engine gains the hook
  (`docs/issues/powder-snow-walking.md`) that check FAILs and the row moves to **Same**.
- Phase 2 relaunches the world and reads back a tablet's mana, a creative tablet, a bound Mana Mirror, a bottle's swigs
  and seed, and that an outputting pool still charges a tablet.

Visual rows record `SKIP` after saving frames to `tests/results/` (the pixel checks above catch only gross failures):

- `s7-mana-bars.png`, `s7-creative-tablet-name.png`, `s7-plain-tablet-name.png`: bar colours, tint and name (7M2)
- `s7-hip-none.png`, `s7-hip-tablets.png`: the hip layer, third person and without the HUD (7M6)
- `s7-pool-charging.png`: charging wisps (7P2); `s7-pool-wand.png`, `s7-pool-nowand.png`: the pool HUD with its tablet icon (7P3)
- `s7-bottle-swigs-1.png` to `-6.png`: the bottle model per swig (7B3)
- `s7-armor-stands.png`, `s7-armor-manasteel.png`, `s7-armor-manaweave.png`: both sets on armour stands (7A4)
- `s7-book-<category>-<entry>-0.png` to `-3.png`: each new entry's first four spreads and the pool entry (7L1)

Not covered: the Bands of Aura and Mana worn in an accessory slot (none exists, 7X1), the pick's 5-tick cooldown, the
tripwire cut, the Unbreaking roll (7X2), equip sounds, the armour set tooltip and the creative tablet's tooltip line
(nothing offscreen hovers an item).

## `ingame-s8.sh` — slice 8 in game

Covers `PARITY.md`'s `## Slice 8:` rows (`docs/slices/s8.md` §10): the Elven Gateway Core with its frame, pylons, mana cost and
trades, the 14 elven trades and the Lexica trade, the Natura Pylon, the Elven Mana Spreader, the Wand of the Elven Forest,
the pixie and its handler, the elementium tools and armour, the Rod of the Bifrost, the dreamwood, glimmering, elf quartz,
glass and shimmer families, the runic altar's head recipe, the new Lexica entries and a save and reload. Like slices 5 to 7 it
crafts from `data/botania/recipe` and reads `assets/botania/lexicon`, so it needs the imported assets of the build under test,
and it uses the same wiped arena.

- The gateway is read through `/botania info` (`Elven Gateway Core at [x, y, z]: state on_z, ticksOpen N, ticksSinceLastItem N,
  stacks N`; the Natura pylon prints `activated` and `center` as the Mana pylon does, one block above its pool). Everything
  timed runs under `tick freeze`: the suite wands the core with the world running, then `step_to N` freezes, reads `ticksOpen`
  and steps to tick N, so the opening cost (200 000 at tick 50), the 4-tick trade delay and the 500-mana trades are exact.
  Items are counted on the server (`execute if entity ... nbt={Item:{id:...}}`) because the client list lags under a freeze.
- A frame is built by `frame x|z` around the core at (20, 100, 20): axis x opens as `on_z`, axis z as `on_x`. Up to three Natura
  pylons each stand on a mana pool (`PYX`/`PYZ`); `pools_paid` reads what each pool paid.
- The 14 trades each toss their inputs into an open core with 1 000 000 mana in both pools and read the output; the Lexica trade
  and a Lexica that already has `botania:elven_unlock` are checked by component. The explosion (power 3, bread) is read from dirt
  blocks placed beside the core: the frame logs are too blast-resistant to show it.
- The pixie is driven through its handler: an offhand stick with a `botania:pixie_spawn_chance` modifier of 1 forces the
  chance (`/attribute` cannot parse a mod attribute at this pin, `docs/issues/mod-ids-in-commands.md`), then
  `damage @s 4 minecraft:mob_attack by <a cow with NoAI>`. Frozen, the queued spawn is there a tick later (8X1; the
  level tick that drains it fires under freeze too, and a unit test covers the queue), one tick moves it by `(target - pos) / distance^2 x 0.45` (8P1), and it hurts the cow for 4 (6 with the sword) and adds one of
  its four effects with the full set. The items' own chances are read from the shipped item JSON (a static check: the engine
  keeps an equal `attribute_modifiers` patch, so `default_is` cannot read them); in game each item alone, its chance raised
  x100 by an offhand stick, spawns on every hit (a manasteel helmet on none), and 60 hits in the full set without the stick
  sample the sum. The player gets full knockback resistance for these hits. A wall shows that it collides, and a cow 140 blocks up keeps it flying until its 200-tick
  life ends. `/summon botania:pixie` needs a `UUID` at this pin; the bottle's Pixie Friend lives one tick, so 8P5 proves the
  spawn with a summoned pixie (no target) and the drink with the swig count.
- Beheading is statistical: 100 NoAI zombies killed through `execute as ... run damage @s ... minecraft:player_attack by @p`
  (`/damage` takes one entity) with a Looting III elementium axe (about 31 heads, 12 to 52 accepted) against an iron and a
  manasteel axe (none, with all 100 dead). The skeleton, creeper and piglin pools must give at least one head each from 40
  kills, and wither skeletons at least 14 from 100 (vanilla alone gives about 5).
- The rod is used from 30 blocks up over the arena's south edge under slow falling, looking north. The bridge is counted with
  `count_blocks`; the suite checks that it is 3 wide and 1 thick (upstream's segment is flat), the 750 mana, the refusal inside
  the 600-tick cooldown, that the blocks stay for 500 ticks and are gone by 610, and that the rod works again. The exact decay
  (a block with N ticks left goes on tick N + 1) is read under `tick freeze`.
- The runic altar's head recipe is crafted twice: from a named name tag, and from a written book whose page is a texture hash.
- `8T5` asserts that holding the Elementium Shears shears nothing around the player while the engine has no entity-shear call
  (`docs/issues/shear-entity.md`); when the engine gains it that check FAILs and the row moves to **Same**. `8P4` cites
  `docs/issues/flying-mob-template.md`.
- Phase 2 relaunches the world with an open core holding one manasteel ingot and reads its state, stack and `ticksOpen`, that the
  pylons are still lit, and that a second ingot completes the trade begun before the restart.
- The earlier suites flip with this slice: `ingame-s5.sh` (5X1 crafts Kekimurus, 5X2 crafts the fabulous pool, the head recipe is
  the 17th runic altar recipe), `ingame-s6.sh` (6X1 crafts the augments, the Tinkerer and the catalyst; 106 catalyst and 12 plain
  infusions; 16 recipes stay deferred) and `ingame-s7.sh` (7X4: the Pixie Friend summons a pixie that is gone at once).
  `ingame-s3.sh`'s manifest sweep counts the 15 `ELVEN_TRADE` and `ELVEN_TRADE_LEXICON` files as covered here by 8R1.

Visual rows record `SKIP` after saving frames to `tests/results/` (the pixel checks above catch only gross failures). A check
that compares two frames counts the subject's own colour in a box (`drawn`): clouds and spinning models move between shots, so
a whole-frame difference passes whatever is drawn.

- `s8-glass.png` (Managlass, Alfglass and the permanent bifrost block, 8D3); `s8-elven-spreader.png`, `s8-elven-burst.png` (8S1)
- `s8-natura-pylon-lit.png`, `s8-natura-pylon-dark.png` (8Y1)
- `s8-portal-closed.png`, `s8-portal-early.png`, `s8-portal-open.png`, `s8-portal-open-later.png` (the swirl, 8G8)
- `s8-pixie-empty.png`, `s8-pixie.png`, `s8-pixie-model.png` (8P3); `s8-armor-elementium.png`, `s8-armor-manasteel.png` (8A1)
- `s8-bifrost-bridge.png` (8B1); `s8-lexicon-plain.png`, `s8-lexicon-elven.png` (the elven model, 8L1)
- `s8-book-<category>-<entry>-0.png` to `-3.png`: each new entry's first four spreads and the pool entry (8L1)

Not covered: the portal's swirl alpha curve and the open/close particle burst, the shape of the Natura pylon's wisp orbit, the
pixie's removal sparkles, the elementium set tooltip, the bifrost's sparkles and beacon colour, pick-block on
a temporary bifrost block, the player beheading pool, the Lexica trade page layout, and the rod's longer proficiency range
(8X5).

## `ingame-s9.sh` — slice 9 in game

Covers `PARITY.md`'s `## Slice 9:` rows (`docs/slices/s9.md` §10): the 231 new ids (names, textures, tags, loot, 160 recipes), the
four new generating flowers and the Dandelifeon, the 21 functional flowers, the ten Petites, the floating flowers, the potted
flowers, the Orechid family and the Loonium, and the Lexica entries. It reads `data/botania/recipe` and `assets/botania/lexicon`,
so it needs the imported assets of the build under test, and it uses the same wiped arena as slices 5 to 8.

- A flower is read through `/botania info` (`<Name> at [x, y, z]: M/MAX mana, binding ..., <key> <value>, t=N`); `field KEY X Z`
  parses one extra key. The key spellings are the ones the flower lane's readouts are specified to print (`nextColor`,
  `streakLength`, `range`, `radius`, `stateSensitive`, `mode`, `state`, `detectedStructure`, `lootTable`, `bind`); a key
  that does not match reads empty and its check FAILs. A flower is filled with
  `data merge block x y z {mana:N}` (`fmana`), a pool with `bt mana`.
- Everything timed runs under `tick freeze` and `step N` (which waits for the game clock), so the Entropinnyum meal (6 500), the
  Narslimmus meal (1 200 x 2^min(size, 4)), the Spectrolus colour cycle, the Dandelifeon's 10-tick generations and the Rafflowsia
  streak table (2 000, 2 100, 2 200, 2 300, each flower paid once) are exact. A slime counts only when it has the
  `botania:narslimmus_natural` tag: summoned slimes are ignored, and one case waits for a natural spawn in a slime chunk found
  from the world seed (SKIP when none appears in 2 400 ticks).
- The Orechid, Orechid Ignem and Marimorphosis are statistical. 3 000 ticks of an Orechid make about 30 ores; the suite checks the
  count, that stone and deepslate each give their own ores, and that coal is the commonest, never an exact mix. The Ignem runs in
  the Nether (and does nothing in the Overworld); the Marimorphosis runs in a filled forest and plains to see its biome bonus (11,
  so about 61 % of the stone is the biome's own).
- The Loonium spawns from `botania:default` in the flat arena, then phase 3 opens a fresh overworld (seed 1), finds a generated
  desert pyramid and runs it on the pyramid's floor: the structure and loot table are read from the readout, the spawned mob must
  carry the drop mark, the team, the config's effects (an undead mob takes no regeneration) and `multiply_base` 2.0 on max health
  (3 x the base), and one kill must drop the one loot stack. The later mobs are given `NoAI` as they appear, so the cap of 10 is
  exact. The spawn rolls the pyramid's loot, so a skeleton's bow can be the drop (about 3 %): a rerun settles a flake.
- Wand-driven cases (Pollidisiac modes, Rannuncarpus `stateSensitive`, Spectranthemum bind) use the shared helpers. The Shulk Me Not
  driver hurts a shulker `by` a levitated zombie so it takes the zombie as target; if the engine ignores `damage ... by`, 9E6
  FAILs instead of SKIPping.
- Engine gaps are asserted, not hidden: 9X2 (a piston duper's TNT pays 6 500, `docs/issues/moving-piston-data.md`), 9X6 (Tigerseye cannot reset a swell, `docs/issues/creeper-swell.md`), 9X7 (no vibration
  occlusion, `docs/issues/vibration-occlusion.md`), 9X8 (the enderman's teleport host and level,
  `docs/issues/ender-teleport-host.md`) and 9X9 (the pot's own content table, `docs/issues/potted-content.md`). When the engine
  gains one, its check FAILs and the row moves to **Same**.
- Phase 2 relaunches the world and reads the Spectrolus colour, the Rafflowsia mana and streak, a floating flower's snow island, a
  potted flower, and that a pacified creeper keeps its mark and keeps away from the player with its flower gone.
- The earlier suites flip with this slice: `ingame-s6.sh` (6C1 117 catalyst and 13 plain infusions ship, 6X2 only the 5 quartz
  deconstructs stay deferred, with the 10 Petite, motif and Pasture Seeds infusions known) and `ingame-s8.sh` (8D1's deferred loop
  lists only those 5). `ingame-s3.sh`'s manifest sweep has no case for `ORECHID` lines: it counts the 27 ore recipes as covered
  here by 9D1.

Visual rows record `SKIP` after saving frames to `tests/results/` (the pixel checks catch only gross failures; `drawn_diff` counts
the pixels that differ inside a box of the frame).

- `s9-bergamute.png` (the flower beside the sensor, 9X7; its muted volume is traced by `probe-s9-bergamute-<commit>.log`); `s9-manastar-up.png`, `s9-manastar-down.png` (9F11)
- `s9-floating-empty.png`, `s9-floating-a.png`, `s9-floating-b.png` (the island's bobbing, 9V2); `s9-floating-all-1.png`,
  `-2.png` (all 68); `s9-floating-islands.png` (the ten island types)
- `s9-potted-all-1.png`, `-2.png` (all 87 pots, 9V3); `s9-dandelifeon.png` (cells, 9E4); `s9-bubbell.png` (the dry sphere, 9F1)
- `s9-book-<category>-<entry>-0.png` to `-3.png`: each new entry's first four spreads (9L1)

Not covered: the Dandelifeon's, Orechid's and Loonium's particle effects, the Bubbell's bubble rendering, the Spectrolus's coloured sparkles, the Rafflowsia's spit particles, the Tangleberrie and Jiyuulia particle rings,
and the Lexica page layout beyond its first four spreads.

## `ingame-s10.sh` — slice 10 in game

Covers `PARITY.md`'s `## Slice 10:` rows (`docs/slices/s10.md` §10): the 32 new ids and 14 recipes, the Gaia ritual, the Guardian I
and II fights, the landmine and missile, the Gaia spreader, pylon and head, the six relics and the Dice of Fate, the terrasteel
tools, armour and Ancient Wills, and the Lexica entries. It reads `data/botania/recipe`, `data/botania/loot_table` and
`assets/botania/lexicon`, so it needs the imported assets of the build under test. Single player only (scope D2); there is no
second client.

- **Phase 0 and 1 (row 10D4, old-save continuity, §10.4).** The suite checks out the `v0.9.0-alpha.1` tag (`S10_OLD_TAG`) as a
  temporary worktree under `$S10_SCRATCH` (default `$TMPDIR/botania-s10-old`), builds it into its own `target/`
  (`LAUNCH_DIR`, `CARGO_TARGET_DIR`), places the fixtures (Mana, Redstone and Elven spreaders with mana, rotation and a lens;
  Mana and Natura pylons; manasteel and elementium gear and a tablet in a chest; a pixie) on `BotaniaIngameS10Old`, saves and
  quits. It then deletes the worktree **and its `target/`** (the log says how much was freed, and an `EXIT` trap does the same
  after a failure) and launches this build on that world. Each fixture line must read the same, spreaders must hold at most
  1 000, and no Gaia boss bar may exist. `S10_SKIP_OLD=1` skips the phase (one SKIP). Nothing but the script is committed. The old
  build needs the repo's `.sunrise` SDK link; the suite symlinks it from the working checkout when present.
- **The arena.** A beacon at 24 100 24 on 3 x 3 iron, four Gaia pylons at (±4, +1, ±4), radius 12 clear, Normal difficulty; the
  crafting and enchanting tables stand outside the wiped box (x 44 and up). The player is made tough (2 000 health) so that mines,
  pixies and teleports are read as health lost, and natural regeneration is off.
- **The Guardian is read through `/botania info`** with nothing held (`gx KEY`: `invul`, `aggro`, `tpDelay`, `mobSpawnTicks`,
  `hardMode`, `playerCount`, `source`), through `data get` (health, `IsBaby`, `Fire`) and through `attribute` (armour, maximum
  health). Its fights run under `tick freeze` and `step N`. A relic or the Shatterer is read with the item in the main hand
  (`rank`, `enabled`, `tipped`; a relic's bound UUID). A key that does not match reads empty and its check FAILs.
- **Boss bar.** `bossbar list` shows names only, so the bar is found by `Guardian of Gaia` and read by id
  `botania:gaia_<hyphenated entity uuid>` for value, maximum and players. Phase 2 adds a stray `botania:gaia_0000…` bar called
  `Orphan`, saves, reloads, and expects the Guardian and its own bar back and the orphan swept.
- **Statistics.** 10G9 summons 200 one-health Guardians in four batches for an elementium axe (and 50 for an iron axe as the
  control) and accepts 4 to 28 heads (7.69 % is 15). 10G2's 20 teleports accept a path crossing of exactly 6 damage and want at
  least one; the target is random, so a rerun settles a flake.
- **Crafted results** are taken to be in the last hotbar slot after a shift-click and moved to slot 1 by `to_slot0`.
- **Known soft spots, to settle in `s10-gamerun`:** the critical-hit case (10A3) falls onto a zombie and clicks repeatedly, up to 4
  tries; the Terra Shatterer area is read on the clicked layer only, facing up; the Eye's cost window and the Key's 3 000 mana
  rest on §5.4 and §5.5; the Loki cases drive sneaking clicks with the cursor model of §5.3; the Gaia pylon is expected to
  light beside a bare `alfheim_portal` block after 70 ticks. A wrong expectation FAILs with the value it read.
- Engine gaps and differences are SKIPped or asserted, not hidden: 10X2 (no core shader), 10X7 (the attack record), and the
  red refusal messages and the boss bar's colour, which the control surface cannot read. 10X1 asserts what the zombie template
  does give (no zombie tag, no baby, no gear, no daylight burning).
- The s9 suite flips with this slice: 9X1 now expects both apothecary recipes (and exactly one shipped recipe each), and 9L1 expects
  the two Lexica pages to carry the recipe page.

Visual rows record `SKIP` after saving frames to `tests/results/`: `s10-guardian.png` and `s10-arena-empty.png` (10G10, with a
`drawn_diff` over the centre box), `s10-gaia-pylon.png` (10B2), `s10-gaia-head.png` (10B3), and `s10-book-<category>-<entry>-0.png`
to `-3.png` (10L1).

Not covered: the Guardian's skin model and the Gaia music, the arena's wisp ring, the landmine and missile particles, the Babylon
weapon models, the Loki wireframes, Dharok's damage multiplier, the 10-blocks-per-tick pace of the Truncator, the Shatterer's
rarity and models, the 1 023-cursor limit and the relic tooltips.
