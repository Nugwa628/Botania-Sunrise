# Tests

## `ingame.sh` — slice 1 in game

Drives a real Sunrise (Dev 2026-12-02 `814d486`) through `sunrise-ctl`, reproduces the Horizon e2e
(`docs/horizon/VALIDATION.md` §3), and adds give/place/drop, placement aim, the commands and a save/reload phase.

```
cargo sunrise-mod build            # the suite launches the game with `cargo sunrise-mod run`
tests/ingame.sh                    # exit 1 if any check FAILs
BOTANIA_SHOW_WINDOW=1 tests/ingame.sh   # show the window (default: --offscreen, no window, no focus)
```

It launches its own game twice (phase 1, then the same world again for phase 2) and needs the socket and the game dir
to itself; it refuses to start if something already answers on the socket. It never touches another game.

| Variable | Default |
|---|---|
| `SOCK` | `$XDG_RUNTIME_DIR/botania-s1.sock` |
| `GAME_DIR` | `~/code/botania-port/run/game-s1` |
| `WORLD` | `BotaniaIngame` (deleted and recreated on every run) |
| `CTL` | the pinned SDK's `sunrise-ctl` |
| `RESOURCES` | the pinned SDK's prepared 26.3 resources |
| `BOTANIA_SHOW_WINDOW` | unset; `1` shows the window |

The log goes to `tests/results/ingame-<short commit>.log` (`-dirty` when `src`, `data` or `assets` have uncommitted
changes). Each check prints `PASS`, `FAIL` or `SKIP` followed by its **PARITY row id** and what it checked, for example
`PASS E4 one coal burns 800 ticks: ...`. Lines that start with two spaces are measurements (the value Horizon recorded
as 771-778, the 1197 total mana from one coal, and so on). The run ends with one `ROW` line per `PARITY.md` row
(`ok`, `FAIL`, `skipped` or `no check`) and `RESULT pass=N fail=N skip=N`. **A row is "Same" only when its ROW line says
`ok` and the log is cited in the Evidence column**; a `SKIP` is never a pass.

### How state is read

Everything is read through the Horizon command surface, on the console path (`sunrise-ctl command`), falling back to
typing the line as the player (`sunrise-ctl chat`) and reading the chat:

- `/botania info <x> <y> <z>`: mana, capacity, burn, aim, burst in flight, game time
- `/botania mana <x> <y> <z> <n>` and `/botania aim <x> <y> <z> <axis>`: set state

The reading is parsed loosely, by key name (`N/CAP mana`, `burn N`, `aim [x, y, z]`, `in flight true|false`, `ticks left N`, `arrival N`, `t=N`), in the one
function `parse` in `ingame.sh`. If the Rust lane's output changes shape, change only that function.

### Layout

One dirt platform at y=99, blocks at y=100, one lane per z row (8 apart) so nothing feeds or aims at the wrong block:

| Lane | z | What it holds | Rows |
|---|---|---|---|
| S | 104 | the 3 blocks given, placed, broken; a pool broken by hand in survival | C1-C3, C5, C6, C8, C9 |
| A | 8 | flower, spreader, pool, 2 blocks apart: the full loop, one coal | E4, E5, E9, P3 |
| B | 16 | spreader and pool 2 blocks apart | S2, S4, P1 |
| C | 24 | spreader and pool 13 blocks apart | S3, S4 |
| D | 32 | flower and pool, no spreader | E5, E6, P2, P4 |
| R6, R7 | 40, 48 | flower with a spreader 6 / 7 blocks away | E9 |
| E | 56 | six spreaders placed by the player, one facing each way | S5 |
| Q, Q2 | 64, 72 | fuel rules; a stack of 3 | E1, E2, E3, E7, E8 |
| G, H, I | 80, 88, 96 | what phase 2 reads back | E10, S10, P6 |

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
| S3 | a pool 13 blocks away gets 136 |
| S4 | one burst at a time; nothing fires below 160 or at a full pool; it fires once the pool has room |
| S5 | a spreader placed while looking along each of the six axes (set by `tp @s ... yaw pitch`) aims that way |
| S6-S9 | SKIP: deliberate difference or missing, nothing to observe |
| S10 | spreader mana, aim and the burst in flight survive the restart (phase 2) |
| P1 | capacity 1,000,000 (reported, and a larger value is clamped) |
| P2 | a pool with no spreader stays 0 |
| P3 | the pool grows only in whole 160-mana bursts and ends on 7 of them from one coal |
| P4 | an empty-hand right click on a pool puts `Mana Pool: N/1000000` on the action bar and leaves the mana alone |
| P5 | SKIP: comparator output is missing |
| P6 | the pool's mana survives the restart (phase 2) |
| H1 | `/botania info` answers on the console, typed as the player, and says so for a block that is not a mana block |
| H2 | `/botania mana` and `/botania aim` (all six axes) change state; an unknown axis and a plain block change nothing |
| H3 | SKIP: a dedicated server with a joined client needs a second game |

`SETUP` lines are not PARITY rows: they report a lane that could not be built or a game that did not start.

### Phase 2

Before the save the suite puts a flower mid-burn (G), a spreader with 700 mana aimed west and a pool with 123,456 (H),
and a spreader that has just fired a 13-block burst (I), then runs `/tick freeze` so the burst is still in flight when
the world is saved. The game is relaunched on the same world and the values are read back; the burst must still land
with exactly 136 and only once. If `/tick freeze` does not hold, the in-flight check is SKIPped rather than guessed.

### Not covered

H3 (dedicated server and joining client), P5, S6-S9, and the visual rows C4 (beyond the log), C6 (collision), C7.
H2's op-level 2 refusal for a non-op is not tried (the suite's player is the world's owner).
