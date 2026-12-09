# shellcheck shell=bash
# Shared in-game harness for the Botania suites; sourced, never run. API and environment: tests/README.md.
set -u
cd "$(dirname "${BASH_SOURCE[0]}")/../.." || exit 2

SDK=$HOME/.local/share/sunrise-dev/814d486/sunrise-linux-x86_64
Y=100
GAME_PID=
pass=0; fail=0; skips=0
declare -A ROW_PASS ROW_FAIL ROW_SKIP

ingame_init(){ # SLICE: defaults, the log (tests/results/ingame[-sN]-<commit>.log), the header, a clean world
  SLICE=$1
  CTL=${CTL:-$SDK/sunrise-ctl}
  SOCK=${SOCK:-${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/botania-s$SLICE.sock}
  GAME_DIR=${GAME_DIR:-$HOME/code/botania-port/run/game-s$SLICE}
  RESOURCES=${RESOURCES:-$SDK/.local/sunrise-client/26.3}
  WINDOW_ARGS=(--offscreen)
  [ "${BOTANIA_SHOW_WINDOW:-}" = 1 ] && WINDOW_ARGS=()
  local tag=-s$SLICE world=BotaniaIngameS$SLICE
  [ "$SLICE" = 1 ] && tag= && world=BotaniaIngame
  WORLD=${WORLD:-$world}
  COMMIT=$(git rev-parse --short HEAD)
  [ -z "$(git status --porcelain -- src data assets content)" ] || COMMIT="$COMMIT-dirty"
  mkdir -p tests/results "$GAME_DIR"
  LOG=tests/results/ingame$tag-$COMMIT.log
  GAMELOG=$GAME_DIR/../$(basename "$GAME_DIR").log
  local home_re
  home_re=$(printf '%s' "$HOME" | sed 's/[]\/$*.^[|]/\\&/g')
  if [ "${#HOME}" -gt 1 ]; then exec > >(sed -u "s|$home_re|~|g" | tee "$LOG") 2>&1; else exec > >(tee "$LOG") 2>&1; fi
  trap shutdown EXIT
  echo "== Botania in game: slice $SLICE, commit $COMMIT, $(date -u +%Y-%m-%dT%H:%MZ), world $WORLD in $GAME_DIR"
  c --timeout 5 hello >/dev/null 2>&1 && { echo "FAIL SETUP something already answers on $SOCK"; exit 1; }
  rm -rf "${GAME_DIR:?}/saves/${WORLD:?}"
}

# ---- Checks. The first word of every label is its PARITY row id (`PASS E4 ...`, `PASS 2S1 ...`).
ok(){ pass=$((pass+1)); ROW_PASS[${1%% *}]=$(( ${ROW_PASS[${1%% *}]:-0} + 1 )); echo "PASS $1"; }
no(){ fail=$((fail+1)); ROW_FAIL[${1%% *}]=$(( ${ROW_FAIL[${1%% *}]:-0} + 1 )); echo "FAIL $1: $(echo "$2" | head -c 400)"; }
skip(){ skips=$((skips+1)); ROW_SKIP[${1%% *}]=$(( ${ROW_SKIP[${1%% *}]:-0} + 1 )); echo "SKIP $1"; }
check(){ if echo "$2" | grep -q -- "$3"; then ok "$1"; else no "$1" "$2"; fi; }
nocheck(){ if echo "$2" | grep -q -- "$3"; then no "$1" "$2"; else ok "$1"; fi; }
same(){ if [ "$2" = "$3" ]; then ok "$1 (=$2)"; else no "$1" "got [$2], want [$3]"; fi; }
isnum(){ case ${1:-} in ''|-|*[!0-9-]*) return 1;; *) return 0;; esac; }
between(){ # LABEL VALUE LO HI
  if ! isnum "$2"; then no "$1" "not a number: [$2]"; return; fi
  if [ "$2" -ge "$3" ] && [ "$2" -le "$4" ]; then ok "$1 (=$2, want $3..$4)"; else no "$1" "got $2, want $3..$4"; fi
}

# ---- The control socket.
c(){ "$CTL" --socket "$SOCK" --timeout 90 "$@" </dev/null; }
cmd(){ c command "$*" >/dev/null; }
say(){ c command "$*"; }
w(){ c wait "$1" >/dev/null; }
hand(){ cmd "item replace entity @s weapon.mainhand with $1 ${2:-1}"; w 3; c select 1 >/dev/null; }

# ---- The game.
launch(){ # fresh|again: fresh also sets the world's rules; again reopens the saved world and ticks as soon as it can; LAUNCH_DIR builds another checkout
  (cd "${LAUNCH_DIR:-$PWD}" && exec cargo sunrise-mod run --resources "$RESOURCES" -- --control "${WINDOW_ARGS[@]}" --control-socket "$SOCK" --game-dir "$GAME_DIR" \
    --world "$WORLD" --creative --test-terrain --render-distance 4) > "$GAMELOG" 2>&1 &
  GAME_PID=$!
  for _ in $(seq 1 150); do c hello >/dev/null 2>&1 && break; sleep 2; done
  c --timeout 180 wait-ready >/dev/null || { echo "FAIL SETUP the game did not start; see $GAMELOG"; exit 1; }
  if [ "${1:-}" = fresh ]; then
    for k in "time set day" "gamerule advance_time false" "weather clear" "difficulty peaceful" "gamerule do_tile_drops true"; do cmd "$k"; done
  fi
}
launch_overworld(){ # [WORLD_NAME] [SEED]: fresh default overworld without --test-terrain (for biome modifiers)
  local wname=${1:-${WORLD}Overworld} seed=${2:-1}
  rm -rf "${GAME_DIR:?}/saves/${wname:?}"
  cargo sunrise-mod run --resources "$RESOURCES" -- --control "${WINDOW_ARGS[@]}" --control-socket "$SOCK" --game-dir "$GAME_DIR" \
    --world "$wname" --seed "$seed" --creative --render-distance 4 > "$GAMELOG" 2>&1 &
  GAME_PID=$!
  for _ in $(seq 1 150); do c hello >/dev/null 2>&1 && break; sleep 2; done
  c --timeout 180 wait-ready >/dev/null || { echo "FAIL SETUP overworld did not start; see $GAMELOG"; exit 1; }
  for k in "time set day" "gamerule advance_time false" "weather clear" "difficulty peaceful" "gamerule do_tile_drops true"; do cmd "$k"; done
}
shutdown(){
  [ -n "$GAME_PID" ] || return 0
  c quit >/dev/null 2>&1
  for _ in $(seq 1 60); do pgrep -f -- "--control-socket $SOCK" >/dev/null || break; sleep 1; done
  pkill -f -- "--control-socket $SOCK" 2>/dev/null
  wait "$GAME_PID" 2>/dev/null; GAME_PID=
}
save_and_relaunch(){ # save the world, quit, and launch the same world again (phase 2)
  c save >/dev/null; sleep 3
  shutdown
  echo "== phase 2: the same world relaunched"
  launch again
}
ingame_platform(){ # X0 Z0 X1 Z1 PX PZ: forceload, the player at PX PZ, dirt at Y-1, air over it, no items about
  local z0
  cmd "forceload add $1 $2 $3 $4"; c tp "$5" $((Y + 1)) "$6" >/dev/null; w 40
  cmd "fill $1 $((Y - 1)) $2 $3 $((Y - 1)) $4 minecraft:dirt"
  for ((z0 = $2; z0 <= $4; z0 += 38)); do cmd "fill $1 $Y $z0 $3 $((Y + 8)) $((z0 + 37)) minecraft:air"; done
  cmd "kill @e[type=minecraft:item]"; w 10
}

# ---- Reading the Horizon command surface. `parse KEY TEXT` is the ONE place that knows the readout format.
parse(){ # KEY TEXT: mana cap burn aim flight receiver binding rotation outputting t ...; prints the value, nothing when absent
  local key=$1 text=$2 r
  case $key in
    cooldown|strength|decay|digesting|streak|foods|wind|redstone|signal|comparator|outgoing|inbound|stageTicks|ticksOpen|ticksSinceLastItem|stacks|nextColor|radius|streakLength|range|rangeY|lastFlowerCount)
              echo "$text" | grep -oE "[ ,]$key -?[0-9]+" | head -1 | grep -oE -- '-?[0-9]+$' ;;
    ate|powered|platform|activated|invis|stateSensitive)
              echo "$text" | grep -oE "[ ,]$key (true|false)" | head -1 | grep -oE '(true|false)$' ;;
    network|upgrade|augment|item|recipe|axis|mode|detectedStructure|lootTable)
              echo "$text" | grep -oiE "[ ,]$key [a-z0-9_.:/-]+" | head -1 | sed -E "s/^.$key //" | tr '[:upper:]' '[:lower:]' ;;
    stage)    r=$(echo "$text" | grep -oE '[ ,]stage [A-Za-z0-9_]+' | head -1 | sed -E 's/^.stage //' | tr -d _ | tr '[:upper:]' '[:lower:]')
              case $r in 0) r=idle ;; 1) r=gatherenchants ;; 2) r=gathermana ;; 3) r=doenchant ;; 4) r=reset ;; esac
              [ -n "$r" ] && echo "$r" ;;
    enchants) echo "$text" | sed -nE 's/.*enchants \[([^]]*)\].*/\1/p' | head -1 | sed -E 's/, */,/g' ;;
    center)   r=$(echo "$text" | grep -oE 'center (\[[^]]*\]|none)' | head -1)
              case $r in *none) echo none ;; *\[*\]) echo "$r" | tr -cd '0-9,-' ;; esac ;;
    filter)   echo "$text" | grep -oE '[ ,]filter [0-9]+' | head -1 | grep -oE '[0-9]+$' ;;
    facing)   echo "$text" | grep -oiE '[ ,]facing (north|south|east|west|up|down)' | head -1 | grep -oiE '[a-z]+$' | tr '[:upper:]' '[:lower:]' ;;
    variant)  echo "$text" | grep -oE '[ ,]variant (mana|redstone|elven|gaia)' | head -1 | grep -oE '[a-z]+$' ;;
    state)    echo "$text" | grep -oiE '[ ,]state [a-z0-9_]+' | head -1 | sed -E 's/^.state //' | tr '[:upper:]' '[:lower:]' ;;
    lastFlowers) echo "$text" | sed -nE 's/.*lastFlowers[ =:]+\[([^]]*)\].*/\1/p' | head -1 | sed -E 's/, */,/g; s/^ +| +$//g' ;;
    bind)     r=$(echo "$text" | grep -oE '[ ,]bind[ =:]*(\[[^]]*\]|none)' | head -1)
              case $r in *none) echo none ;; *\[*\]) echo "$r" | tr -cd '0-9,-' ;; esac ;;
    lens)     echo "$text" | grep -oE '[ ,]lens [a-z0-9_.:]+' | head -1 | sed -E 's/^.lens //' ;;
    mana|cap) # `N/CAP mana`, or the enchanter's `mana N/REQUIRED` (REQUIRED is -1 until it is computed)
              r=$(echo "$text" | grep -oE '[0-9]+ *\\?/ *[0-9]+ *mana|mana [0-9]+ *\\?/ *-?[0-9]+' | head -1 | sed -E 's/^mana //; s/ *mana$//')
              [ -n "$r" ] || return 0
              if [ "$key" = mana ]; then echo "$r" | sed -E 's/ *\\?\/.*//'; else echo "$r" | sed -E 's/.*\/ *//'; fi ;;
    burn)     echo "$text" | grep -oiE 'burn[ =:]+-?[0-9]+' | head -1 | grep -oE -- '-?[0-9]+' ;;
    aim)      echo "$text" | grep -oiE 'aim[ =:]*[[(][^])]*[])]' | head -1 | tr -cd '0-9,-' ;;
    flight)   echo "$text" | grep -oiE 'in flight (true|false)' | head -1 | grep -oE '(true|false)$' ;;
    receiver) r=$(echo "$text" | grep -oiE 'receiver[ =:]*(\[[^]]*\]|none)' | head -1)
              case $r in *[Nn][Oo][Nn][Ee]) echo none ;; *\[*\]) echo "$r" | tr -cd '0-9,-' ;; esac ;;
    binding)  r=$(echo "$text" | grep -oiE 'binding[ =:]*(\[[^]]*\]|none)' | head -1)
              case $r in *[Nn][Oo][Nn][Ee]) echo none ;; *\[*\]) echo "$r" | tr -cd '0-9,-' ;; esac ;;
    rotation) echo "$text" | grep -oiE 'rotation[ =:]*\[[^]]*\]' | head -1 | tr -cd '0-9.,eE-' ;;
    outputting) echo "$text" | grep -oiE 'outputting[ =:]+(true|false)' | head -1 | grep -oE '(true|false)$' ;;
    t)        echo "$text" | grep -oE '(^|[^a-z_])t=[0-9]+' | head -1 | grep -oE '[0-9]+$' ;;
    fluid)    echo "$text" | grep -oiE 'fluid[ =:]+(empty|water|lava)' | head -1 | grep -oiE '(empty|water|lava)$' | tr '[:upper:]' '[:lower:]' ;;
    items)    echo "$text" | sed -nE 's/.*items[ =:]+\[([^]]*)\].*/\1/p' | head -1 | sed -E 's/, */,/g; s/^ +| +$//g' ;;
    position) echo "$text" | grep -oiE 'position[ =:]+-?[0-9]+' | head -1 | grep -oE -- '-?[0-9]+' ;;
    timers)   echo "$text" | sed -nE 's/.*timers[ =:]+\[([^]]*)\].*/\1/p' | head -1 | tr -cd '0-9,-' ;;
  esac
}
chat_lines(){ # N: the newest N chat lines, newest first, one per line
  c messages "${1:-10}" | python3 -c '
import json, sys
d = json.load(sys.stdin)
for m in d.get("chat", []):
    print(m if isinstance(m, str) else json.dumps(m))' 2>/dev/null
}
bt(){ # SUBCOMMAND ARGS: `/botania ...` on the console path; typed as the player if the console path did not run it
  local out
  out=$(c command "botania $*" 2>&1)
  if echo "$out" | grep -qE '"success": *false|"error"'; then
    c chat "/botania $*" >/dev/null 2>&1; w 2; out=$(chat_lines 8)
  fi
  echo "$out"
}
info(){ # X Z: the raw `/botania info` answer for the block at X Y Z
  local out
  out=$(bt info "$1" $Y "$2")
  echo "$out" | grep -qE '[0-9]+ *\\?/ *[0-9]+ *mana|fluid |timers |augment |activated |stage |state (off|on_)|not' || echo "$out" | grep -qF " at [$1, $Y, $2]" || out=$(chat_lines 8 | grep -m1 -F "[$1, $Y, $2]")
  echo "$out"
}
spark_info(){ # X Z: the spark line `/botania info` adds under the attachable at X Y Z; nothing without a spark
  info "$1" "$2" | grep -oE "Spark above \[$1, $Y, $2\]: [^\"]*invis (true|false)" | head -1
}
now(){ # X Z: the level's game time: the t= of an info reading at X Z, else `time query gametime`
  local t
  t=$(parse t "$(info "$1" "$2")")
  [ -n "$t" ] || t=$(say "time query gametime" | grep -oE '[0-9]+' | tail -1)
  echo "$t"
}
entity_pos(){ # SELECTOR (with its limit=1): "x y z" of that entity, from a marker summoned where it stands
  # `data get entity` answers "No entity was found" for a general entity at this pin, while `execute as/at` sees it.
  cmd "kill @e[type=minecraft:marker,tag=bt_pos]"
  cmd "execute as @e[$1] at @s run summon minecraft:marker ~ ~ ~ {Tags:[\"bt_pos\"]}"
  say "data get entity @e[type=minecraft:marker,tag=bt_pos,limit=1] Pos" | python3 -c '
import json, re, sys
d = json.load(sys.stdin)
chat = " ".join(str(x) for x in d.get("chat", []))
m = re.search(r"\[\s*(-?[0-9.eE+-]+)[dDfF]?\s*,\s*(-?[0-9.eE+-]+)[dDfF]?\s*,\s*(-?[0-9.eE+-]+)[dDfF]?\s*\]", chat)
if m:
    print(m.group(1), m.group(2), m.group(3))
' 2>/dev/null
  cmd "kill @e[type=minecraft:marker,tag=bt_pos]"
}
bmana(){ bt mana "$1" $Y "$2" "$3" >/dev/null; w 1; } # X Z N
baim(){ bt aim "$1" $Y "$2" "$3" >/dev/null; w 1; }   # X Z AXIS
mana(){ parse mana "$(info "$@")"; }
burn(){ parse burn "$(info "$@")"; }

# ---- The world.
put(){ # BLOCK X Z: setblock, and only complain when it did not take
  local b
  c setblock "$2" $Y "$3" "$1" >/dev/null; w 2
  b=$(c block "$2" $Y "$3")
  # past the render distance `sunrise-ctl block` answers `"loaded":false`; a botania block is then read through info
  if echo "$b" | grep -q '"loaded": *false' && [ "${1%%:*}" = botania ]; then b=$(info "$2" "$3"); fi
  echo "$b" | grep -qE "\"$1|[A-Z][A-Za-z ]* at \\[$2, $Y, $3\\]" || no "SETUP $1 at $2 $Y $3" "$b"
}
dropped(){ # ITEM [RADIUS]: how many of ITEM lie on the ground within RADIUS blocks of the player
  c entities "${2:-8}" item | python3 -c '
import json, sys
d = json.load(sys.stdin)
print(sum(e["item"]["count"] for e in d.get("entities", []) if e.get("item", {}).get("item") == sys.argv[1]))' "$1" 2>/dev/null || echo NaN
}
drop_at(){ # ITEM X Z [DX] [COUNT]: an item entity, summoned over the block at X Z (DX blocks east of it)
  local r
  r=$(say "summon minecraft:item $(($2 + ${4:-0})).5 $Y.3 $3.5 {Item:{id:\"$1\",count:${5:-1}}}")
  echo "$r" | grep -q '"success": *true' || echo "  (summon $1 did not report success: $(echo "$r" | head -c 200))"
}
stand(){ c tp "$1.5" $Y "$(($2 + 4)).5" >/dev/null; w 4; } # X Z: 4 blocks south of X Z, clear of the dropped items
inv_count(){ # ITEM: total count of ITEM in the player's inventory
  c inventory | python3 -c '
import json, sys
d = json.load(sys.stdin)
print(d.get("counts", {}).get(sys.argv[1], 0))' "$1" 2>/dev/null || echo 0
}
comp_signal(){ # X Z: OutputSignal of the comparator at X Y Z
  say "data get block $1 $Y $2 OutputSignal" | python3 -c '
import json, re, sys
d = json.load(sys.stdin)
r = d.get("result")
if isinstance(r, int):
    print(r)
else:
    chat = " ".join(str(x) for x in d.get("chat", []))
    m = re.search(r"block data:\s*(-?\d+)", chat)
    if m:
        print(m.group(1))
' 2>/dev/null
}
use_on_block(){ # X Y Z [FACE]: aim at a block face and right-click with the held item
  c look-at block "$1" "$2" "$3" "${4:-up}" >/dev/null || c look-at "$1.5" "$2.5" "$3.5" >/dev/null
  w 2
  c mouse right click >/dev/null
  w 4
}
shot(){ # FILENAME: save a rendered frame under tests/results/FILENAME
  local rel="tests/results/$1"
  c screenshot "$PWD/$rel" >/dev/null
  if [ -s "$rel" ]; then echo "  screenshot: $rel"; else no "SETUP screenshot $rel" "missing or empty"; fi
}
face(){ # X Y Z: turn to a point in world space
  c look-at "$1" "$2" "$3" >/dev/null || no "SETUP look at $1 $2 $3" "refused"
  w 4
}
hud(){ # toggle F1 so the HUD does not obscure a screenshot
  c key f1 tap >/dev/null || echo "  (F1 was refused; the HUD stays in the frame)"
  w 2
}

# ---- Shared by the slice-3+ suites (proven in game by ingame-s3.sh).
# The client's tp is ignored in survival; the server's /tp moves the player in any game mode.
ptp(){ cmd "tp @s $1 $2 $3"; }
pstand(){ ptp "$1.5" $Y "$(($2 + 4)).5"; w 4; } # X Z: stand, in any game mode
long_wait(){ # TICKS: w in pieces that each stay inside the client's 90 s reply timeout
  local left=$1
  while [ "$left" -gt 1000 ]; do w 1000; left=$((left - 1000)); done
  w "$left"
}
drop_y(){ # HEIGHT ITEM X Z [COUNT]: an item entity summoned at Y+HEIGHT over the block at X Z
  local r
  r=$(say "summon minecraft:item $3.5 $1 $4.5 {Item:{id:\"$2\",count:${5:-1}}}")
  echo "$r" | grep -q '"success": *true' || echo "  (summon $2 did not report success: $(echo "$r" | head -c 200))"
}
bowl_drop(){ drop_y "$((Y + 1)).0" "$@"; } # ITEM X Z [COUNT]: into an apothecary bowl
pool_drop(){ drop_y "$Y.6" "$@"; }         # ITEM X Z [COUNT]: into a half-height mana pool
held_and_dropped(){ # ITEM [RADIUS]: the player's count of ITEM plus what lies on the ground near them
  local inv gnd
  inv=$(inv_count "$1")
  gnd=$(dropped "$1" "${2:-8}")
  if isnum "$inv" && isnum "$gnd"; then echo $((inv + gnd)); else echo "inv=$inv ground=$gnd"; fi
}
open_block(){ # X Z SCREEN ROW LABEL: right-click the block at X Y Z and fail ROW when SCREEN does not open
  c interact "$1" $Y "$2" >/dev/null
  if c wait-for screen "$3" --timeout 10 >/dev/null; then return 0; fi
  no "$4 $5" "$3 screen did not open at $1 $Y $2"
  c close >/dev/null 2>&1
  return 1
}
block_state(){ # X Y Z: the block state string at X Y Z
  c block "$1" "$2" "$3" | python3 -c '
import json, sys
d = json.load(sys.stdin)
print(d.get("state") or d.get("block") or "")' 2>/dev/null
}
heard_count(){ # SOUND: how many times the client heard SOUND
  c status | python3 -c '
import json, sys
d = json.load(sys.stdin)
h = d.get("heard")
if isinstance(h, dict):
    print(h.get(sys.argv[1], 0))
' "$1" 2>/dev/null
}
resolve_recipe(){ # RECIPE_JSON: "KIND RESULT COUNT ..." with each tag resolved to one item; exit 2 when one cannot be
  python3 - "$1" <<'PY'
import json, sys
from pathlib import Path

ROOT = Path.cwd()
TAG_FALLBACK = {
    "c:dyes": "minecraft:white_dye",
    "forge:dyes": "minecraft:white_dye",
    "c:seeds": "minecraft:wheat_seeds",
    "forge:seeds": "minecraft:wheat_seeds",
    "minecraft:logs": "minecraft:oak_log",
    "minecraft:logs_that_burn": "minecraft:oak_log",
    "minecraft:planks": "minecraft:oak_planks",
    "minecraft:coals": "minecraft:coal",
    "minecraft:wool": "minecraft:white_wool",
    "minecraft:wooden_slabs": "minecraft:oak_slab",
    "minecraft:stone_crafting_materials": "minecraft:cobblestone",
    "minecraft:stone_tool_materials": "minecraft:cobblestone",
    "minecraft:flowers": "minecraft:poppy",
    "minecraft:small_flowers": "minecraft:poppy",
    "minecraft:tall_flowers": "minecraft:peony",
    "minecraft:mushrooms": "minecraft:brown_mushroom",
    "minecraft:wool_carpets": "minecraft:white_carpet",
    "minecraft:leaves": "minecraft:oak_leaves",
    "minecraft:saplings": "minecraft:oak_sapling",
    "minecraft:sand": "minecraft:sand",
    "c:glass_blocks/colorless": "minecraft:glass",
    "c:glass_panes/colorless": "minecraft:glass_pane",
    "forge:glass/colorless": "minecraft:glass",
    "c:gems/quartz": "minecraft:quartz",
}

def resolve_tag(tag_id, seen=None):
    seen = set() if seen is None else seen
    if tag_id in seen:
        return None
    seen.add(tag_id)
    ns, _, path = tag_id.partition(":")
    p = ROOT / "data" / ns / "tags" / "item" / f"{path}.json"
    if p.is_file():
        doc = json.loads(p.read_text())
        for v in doc.get("values", []):
            rid = v["id"] if isinstance(v, dict) else v
            if isinstance(rid, str):
                if rid.startswith("#"):
                    got = resolve_tag(rid[1:], seen)
                    if got:
                        return got
                else:
                    return rid
    return TAG_FALLBACK.get(tag_id)

def resolve_ing(ing):
    if isinstance(ing, list):
        return resolve_ing(ing[0]) if ing else None
    if isinstance(ing, dict):
        if "item" in ing:
            return ing["item"]
        if "tag" in ing:
            return resolve_tag(ing["tag"])
        return None
    if isinstance(ing, str):
        return resolve_tag(ing[1:]) if ing.startswith("#") else ing
    return None

doc = json.loads(Path(sys.argv[1]).read_text())
rtype = doc.get("type", "")
res = doc.get("result") or doc.get("output") or {}
if isinstance(res, list):
    res = res[0] if res else {}
if isinstance(res, str):
    res_id, res_cnt = res, int(doc.get("count", 1))
else:
    res_id = res.get("id") or res.get("item") or res.get("block") or ""
    res_cnt = int(res.get("count", doc.get("count", 1)))

if rtype in ("minecraft:crafting_shaped", "botania:mana_upgrade", "botania:twig_wand"):
    cells = []
    key = doc.get("key", {})
    for r, row in enumerate(doc.get("pattern", [])):
        for c, ch in enumerate(row):
            if ch != " " and ch in key:
                item = resolve_ing(key[ch])
                if not item:
                    sys.exit(2)
                cells.append((100 + r * 3 + c, item))
    print("SHAPED", res_id, res_cnt, " ".join(f"{s}={i}" for s, i in cells))
elif rtype in ("minecraft:crafting_shapeless", "botania:mana_upgrade_shapeless"):
    cells = []
    for idx, ing in enumerate(doc.get("ingredients", [])):
        item = resolve_ing(ing)
        if not item:
            sys.exit(2)
        cells.append((100 + idx, item))
    print("SHAPELESS", res_id, res_cnt, " ".join(f"{s}={i}" for s, i in cells))
elif rtype == "minecraft:stonecutting":
    item = resolve_ing(doc.get("ingredient"))
    if not item:
        sys.exit(2)
    print("STONECUTTING", res_id, res_cnt, item)
elif rtype == "minecraft:smelting":
    item = resolve_ing(doc.get("ingredient"))
    if not item:
        sys.exit(2)
    print("SMELTING", res_id, res_cnt, item, int(doc.get("cookingtime", 200)))
elif rtype == "botania:petal_apothecary":
    ings = [resolve_ing(i) for i in doc.get("ingredients", [])]
    reag = resolve_ing(doc.get("reagent"))
    if not reag or any(not x for x in ings):
        sys.exit(2)
    print("APOTHECARY", res_id, res_cnt, reag, " ".join(ings))
elif rtype == "botania:mana_infusion":
    item = resolve_ing(doc.get("input"))
    if not item:
        sys.exit(2)
    cat = doc.get("catalyst")
    if cat:
        cat_name = cat.get("block") or cat.get("tag") or "catalyst" if isinstance(cat, dict) else str(cat)
        print("INFUSION_CATALYST", res_id, res_cnt, item, int(doc.get("mana", 0)), cat_name)
    else:
        print("INFUSION", res_id, res_cnt, item, int(doc.get("mana", 0)))
elif rtype == "botania:elven_trade":
    ings = [resolve_ing(i) for i in doc.get("ingredients", [])]
    if not ings or any(not x for x in ings):
        sys.exit(2)
    print("ELVEN_TRADE", res_id, res_cnt, " ".join(ings))
elif rtype == "botania:elven_trade_lexicon":
    print("ELVEN_TRADE_LEXICON botania:lexicon 1")
elif rtype in ("botania:runic_altar", "botania:runic_altar_head"):
    ings = [resolve_ing(i) for i in doc.get("ingredients", [])]
    if not ings or any(not x for x in ings):
        sys.exit(2)
    print("RUNIC", res_id, res_cnt, int(doc.get("mana", 0)), " ".join(ings))
elif rtype == "botania:terra_plate":
    ings = [resolve_ing(i) for i in doc.get("ingredients", [])]
    if not ings or any(not x for x in ings):
        sys.exit(2)
    print("TERRA_PLATE", res_id, res_cnt, int(doc.get("mana", 0)), " ".join(ings))
elif rtype in ("botania:pure_daisy", "botania:state_copying_pure_daisy"):
    print("DAISY", res_id, res_cnt)
elif rtype in ("botania:orechid", "botania:orechid_ignem", "botania:marimorphosis"):
    inp = doc.get("input") or {}
    print("ORECHID", res_id, res_cnt, rtype.split(":")[1], inp.get("type", "?"), inp.get("block") or inp.get("tag") or "?", int(doc.get("weight", 0)), int(doc.get("biome_bonus", 0)))
elif rtype in ("botania:mana_upgrade", "botania:mana_upgrade_shapeless"):
    print("MANA_UPGRADE", res_id, res_cnt)
else:
    print("OTHER", rtype)
PY
}
craft_table_cells(){ # ROW LABEL WANT_ID WANT_COUNT SLOT=ITEM...: craft at the table at CTX CTZ, in survival
  local row=$1 label=$2 want_id=$3 want_cnt=$4
  shift 4
  local pairs=("$@") k=0 spec gslot item got
  cmd "gamemode survival"
  cmd "clear @s"
  for spec in "${pairs[@]}"; do
    item=${spec#*=}
    cmd "item replace entity @s hotbar.$k with $item 1"
    k=$((k + 1))
  done
  w 2
  ptp "$CTX.5" $Y "$((CTZ + 2)).5"
  c look-at block "$CTX" $Y "$CTZ" >/dev/null
  w 2
  open_block "$CTX" "$CTZ" inventory "$row" "$label" || return
  k=0
  for spec in "${pairs[@]}"; do
    gslot=${spec%%=*}
    c click-slot "$k" >/dev/null
    c click-slot "$gslot" >/dev/null
    k=$((k + 1))
  done
  w 2
  c click-slot 200 shift >/dev/null
  w 2
  c close >/dev/null
  w 1
  got=$(inv_count "$want_id")
  same "$row $label -> $want_cnt x $want_id" "$got" "$want_cnt"
}
aim_flower(){ # X Z: turn the crosshair onto the flower at X Y Z (its thin shape misses a plain look-at block)
  local x=$1 z=$2 dx hit
  for dx in 0.0 -0.2 0.2; do
    c look-at "$(python3 -c 'import sys; print(f"{int(sys.argv[1]) + 0.5 + float(sys.argv[2]):.2f}")' "$x" "$dx")" "$Y.35" "$z.5" >/dev/null 2>&1
    hit=$(c looking-at | python3 -c '
import json, sys
d = json.load(sys.stdin)
pos = (d.get("block") or {}).get("pos")
if pos == [int(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3])]:
    print("ok")
' "$x" "$Y" "$z" 2>/dev/null)
    if [ "$hit" = ok ]; then return 0; fi
  done
  c look-at block "$x" "$Y" "$z" >/dev/null 2>&1 || c look-at "$x.5" "$Y.35" "$z.5" >/dev/null
}
float_between(){ # LABEL VALUE LO HI: a decimal in an inclusive range
  if [ -z "$2" ]; then no "$1" "empty value"; return; fi
  if python3 -c 'import sys; v, lo, hi = map(float, sys.argv[1:4]); sys.exit(0 if lo <= v <= hi else 1)' "$2" "$3" "$4" 2>/dev/null; then
    ok "$1 (=$2, want $3..$4)"
  else
    no "$1" "got [$2], want $3..$4"
  fi
}

# ---- Server tests, saved data, frozen ticks and the HUD.
test_count(){ # CONDITION...: the count `execute if CONDITION` reports, 0 when the test fails
  say "execute if $*" | python3 -c '
import json, re, sys
d = json.load(sys.stdin)
chat = " ".join(str(x) for x in d.get("chat", []))
m = re.search(r"count:\s*(\d+)", chat)
if m:
    print(m.group(1))
elif "Test failed" in chat:
    print(0)
elif isinstance(d.get("result"), int):
    print(d["result"])
elif d.get("success") is False:
    print(0)
' 2>/dev/null
}
entity_count(){ test_count "entity @e[$1]"; } # SELECTOR
data_value(){ # DATA-GET-ARGS: the value `data get ARGS` prints, its type suffix dropped; `absent` when there is none
  say "data get $*" | python3 -c '
import json, re, sys
d = json.load(sys.stdin)
chat = " ".join(str(x) for x in d.get("chat", []))
m = re.search(r"has the following (?:block|entity) data: (.*)$", chat)
if not m or not d.get("success", True):
    print("absent")
else:
    print(re.sub(r"(?<=[0-9])[bsLfd]$", "", m.group(1).strip()))
' 2>/dev/null
}
block_nbt(){ data_value "block $1 $Y $2 $3"; } # X Z KEY
step(){ cmd "tick step $1"; sleep $(($1 / 20 + 1)); } # TICKS: under `tick freeze`, where `w` does not advance
burst_at(){ # "t x y z": the game time and the nearest mana burst's position, read with ticking frozen
  local t pos
  cmd "tick freeze"
  t=$(say "time query gametime" | grep -oE '[0-9]+' | tail -1)
  pos=$(entity_pos "type=botania:mana_burst,limit=1,sort=nearest")
  cmd "tick unfreeze"
  [ -n "$pos" ] && echo "$t $pos"
}
target_is(){ # X YY Z: the crosshair is on that block
  c looking-at | python3 -c '
import json, sys
p = (json.load(sys.stdin).get("block") or {}).get("pos")
sys.exit(0 if p == [int(a) for a in sys.argv[1:4]] else 1)' "$1" "$2" "$3" 2>/dev/null
}
sneak_air(){ # sneak-use the held item looking straight up at the sky
  c look 0 -90 >/dev/null
  c key shift down >/dev/null; w 2
  c use-item >/dev/null; w 3
  c key shift up >/dev/null; w 2
}
hud_px(){ # SHOT REF HEX: pixels of the HUD box under the crosshair that differ from REF and match colour HEX
  python3 - "$1" "$2" "$3" <<'PY' 2>/dev/null || echo NaN
import sys
from PIL import Image
a = Image.open(sys.argv[1]).convert("RGB"); b = Image.open(sys.argv[2]).convert("RGB")
want = tuple(int(sys.argv[3][i:i + 2], 16) for i in (0, 2, 4))
w, h = a.size
n = 0
for y in range(h // 2 + 24, h // 2 + 140):
    for x in range(w // 2 - 240, w // 2 + 240):
        pa, pb = a.getpixel((x, y)), b.getpixel((x, y))
        if sum(abs(i - j) for i, j in zip(pa, pb)) > 48 and all(abs(i - j) <= 48 for i, j in zip(pa, want)):
            n += 1
print(n)
PY
}

# ---- Shared by the slice-7+ suites: stacks in the player's inventory, their components, small arena helpers, frames, the book.
slot_name(){ # N: the `item replace` slot of inventory slot N (0-8 hotbar, 9-35 inventory, 100-103 boots..helmet, -106 offhand)
  case $1 in
    [0-8]) echo "hotbar.$1" ;;
    9|1[0-9]|2[0-9]|3[0-5]) echo "inventory.$(($1 - 9))" ;;
    100) echo armor.feet ;; 101) echo armor.legs ;; 102) echo armor.chest ;; 103) echo armor.head ;;
    -106) echo weapon.offhand ;;
    *) echo "hotbar.0" ;;
  esac
}
slot_set(){ local slot=$1; shift; cmd "item replace entity @s $(slot_name "$slot") with $*"; } # SLOT ITEM[COMPONENTS] [COUNT]: no wait, so it also works under `tick freeze`
slot_data(){ # SLOT|ITEM-ID PATH: the value at PATH under that Inventory entry (armour and offhand fall back to `equipment`); `absent` when none
  local sel v alt
  if isnum "$1"; then sel="{Slot:${1}b}"; else sel="{id:\"$1\"}"; fi
  v=$(data_value "entity @s Inventory[$sel]$2")
  if [ "$v" = absent ] && isnum "$1"; then
    case $1 in 100) alt='feet' ;; 101) alt='legs' ;; 102) alt='chest' ;; 103) alt='head' ;; -106) alt='offhand' ;; *) alt='' ;; esac
    [ -n "$alt" ] && v=$(data_value "entity @s equipment.$alt$2")
  fi
  echo "$v"
}
slot_mana(){ local v; v=$(slot_data "$1" '.components."botania:mana_item".mana'); [ "$v" = absent ] && v=0; echo "$v"; } # SLOT|ITEM-ID: 0 when it holds none
slot_damage(){ local v; v=$(slot_data "$1" '.components."minecraft:damage"'); [ "$v" = absent ] && v=0; echo "$v"; }
slot_item(){ slot_data "$1" .id | tr -d '"'; } # `absent` for an empty slot
drop_with(){ # HEIGHT ITEM COMPONENTS X Z: an item entity at Y+HEIGHT over the block at X Z, COMPONENTS as SNBT (`"botania:mana_item":{mana:5}`)
  local r
  r=$(say "summon minecraft:item $4.5 $1 $5.5 {Item:{id:\"$2\",count:1,components:{$3}}}")
  echo "$r" | grep -q '"success": *true' || echo "  (summon $2 did not report success: $(echo "$r" | head -c 200))"
}
at_player(){ # CONDITION...: 1 when `execute at @s if CONDITION` passes for the player, else 0
  say "execute at @s if $*" | python3 -c '
import json, re, sys
d = json.load(sys.stdin)
chat = " ".join(str(x) for x in d.get("chat", []))
m = re.search(r"count:\s*(\d+)", chat)
print(m.group(1) if m else (1 if "Test passed" in chat else 0))' 2>/dev/null
}
attr_value(){ # ATTRIBUTE: the player's value of it, a whole number without its .0
  say "attribute @s $1 get" | python3 -c '
import json, re, sys
d = json.load(sys.stdin)
chat = " ".join(str(x) for x in d.get("chat", []))
m = re.search(r"value of attribute .* is (-?[0-9.]+)", chat)
if m:
    v = float(m.group(1))
    print(int(v) if v == int(v) else v)' 2>/dev/null
}
entity_id(){ # TYPE: the control id of the nearest entity of that type, from `sunrise-ctl entities`
  c entities 10 | python3 -c '
import json, sys
want = sys.argv[1]
for e in json.load(sys.stdin).get("entities", []):
    if any(isinstance(v, str) and (v == want or v.endswith(":" + want) or v.endswith("." + want)) for v in e.values()):
        for k in ("id", "entity_id", "eid"):
            if k in e:
                print(e[k])
                sys.exit(0)' "$1" 2>/dev/null
}
set_at(){ cmd "setblock $2 $Y $3 $1"; w 2; } # STATE X Z
air_at(){ cmd "setblock $1 $Y $2 minecraft:air"; w 2; } # X Z
spent(){ # LABEL BEFORE AFTER LO HI: BEFORE - AFTER in range
  if isnum "$2" && isnum "$3"; then between "$1" $(($2 - $3)) "$4" "$5"; else no "$1" "before [$2] after [$3]"; fi
}
grew(){ # LABEL BEFORE AFTER LO HI: AFTER - BEFORE in range
  if isnum "$2" && isnum "$3"; then between "$1" $(($3 - $2)) "$4" "$5"; else no "$1" "before [$2] after [$3]"; fi
}
hold(){ cmd "item replace entity @s hotbar.0 with $1 ${2:-1}"; w 2; c select 1 >/dev/null; w 2; } # ITEM[COMPONENTS] [N]: in hotbar slot 1, selected
empty_hand(){ c select 9 >/dev/null; w 2; }
clear_offhand(){ cmd "item replace entity @s weapon.offhand with minecraft:air"; w 2; }
survival(){ cmd "gamemode survival"; cmd "clear @s"; w 2; }
creative(){ cmd "gamemode creative"; cmd "clear @s"; w 2; }
click_top(){ # X Z [sneak]: right-click the top of the block at X Y Z from 2 south
  ptp "$1.5" $Y "$(($2 + 2)).5"; w 3
  [ "${3:-}" = sneak ] && { c key shift down >/dev/null; w 2; }
  c look-at block "$1" $Y "$2" up >/dev/null || c look-at "$1.5" "$Y.1" "$2.5" >/dev/null # the driver finds no face on a thin block
  w 2
  target_is "$1" "$Y" "$2" || no "SETUP crosshair on $1 $Y $2" "$(c looking-at | head -c 200)"
  c mouse right click >/dev/null; w 4
  [ "${3:-}" = sneak ] && { c key shift up >/dev/null; w 2; }
  return 0
}
gives_as(){ # ROW ID NAME: /give works and its feedback carries the jar's English name
  local r
  r=$(say "give @s $2")
  if echo "$r" | grep -q '"success": *true' && echo "$r" | grep -qF "$3"; then ok "$1 /give $2 names it $3"
  else no "$1 /give $2 names it $3" "$r"; fi
}
craft_data(){ # ROW RECIPE: craft data/botania/recipe/RECIPE.json at the crafting table at CTX CTZ
  local file=data/botania/recipe/$2.json parsed kind result count cells pairs
  if [ ! -f "$file" ] || ! parsed=$(resolve_recipe "$file"); then no "$1 recipe $2" "$file missing or unresolvable"; return; fi
  read -r kind result count cells <<< "$parsed"
  read -r -a pairs <<< "$cells"
  case $kind in
    SHAPED|SHAPELESS) craft_table_cells "$1" "craft $2" "$result" "$count" "${pairs[@]}" ;;
    *) no "$1 recipe $2" "not a crafting-table recipe: $parsed" ;;
  esac
}
recipe_known(){ # ID: yes when the server's recipe manager has it
  cmd "recipe take @s *"
  if say "recipe give @s $1" | grep -q '"success": *true'; then echo yes; else echo no; fi
}
makes(){ # ID: how many shipped recipes have ID as their result
  python3 - "$1" <<'PY'
import json, sys
from pathlib import Path
n = 0
for p in Path("data/botania/recipe").rglob("*.json"):
    d = json.loads(p.read_text())
    r = d.get("result") or d.get("output") or {}
    if isinstance(r, list):
        r = r[0] if r else {}
    n += (r if isinstance(r, str) else r.get("id") or r.get("item")) == sys.argv[1]
print(n)
PY
}
heard_once(){ # LABEL SOUND BEFORE: the client heard SOUND exactly once since BEFORE
  local after
  after=$(heard_count "$2")
  if isnum "$3" && isnum "$after"; then between "$1 (the client heard $2)" $((after - $3)) 1 1; else no "$1" "heard [$3] -> [$after]"; fi
}
pictures_differ(){ python3 -c 'import sys; from PIL import Image, ImageChops; a, b = (Image.open(p).convert("RGB") for p in sys.argv[1:3]); sys.exit(0 if ImageChops.difference(a, b).getbbox() else 1)' "$1" "$2" 2>/dev/null; }
px_near(){ # SHOT HEX TOL [FX0 FY0 FX1 FY1]: pixels within TOL per channel of colour HEX, in a box given as fractions of the frame
  python3 - "$@" <<'PY' 2>/dev/null || echo NaN
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB")
w, h = im.size
want = tuple(int(sys.argv[2][i:i + 2], 16) for i in (0, 2, 4))
tol = int(sys.argv[3])
fx0, fy0, fx1, fy1 = (float(v) for v in sys.argv[4:8]) if len(sys.argv) > 7 else (0.0, 0.0, 1.0, 1.0)
px = im.load()
print(sum(1 for y in range(int(h * fy0), int(h * fy1)) for x in range(int(w * fx0), int(w * fx1))
          if all(abs(a - b) <= tol for a, b in zip(px[x, y], want))))
PY
}
hotbar_px(){ # SHOT SLOT HEX: pixels of colour HEX (+-12) inside hotbar slot SLOT (0-8) of a frame; the GUI scale is the game's automatic one
  python3 - "$@" <<'PY' 2>/dev/null || echo NaN
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB")
w, h = im.size
scale = max(1, min(w // 320, h // 240))
slot = int(sys.argv[2])
want = tuple(int(sys.argv[3][i:i + 2], 16) for i in (0, 2, 4))
x0 = int((w / scale / 2 - 90 + 20 * slot) * scale)
px = im.load()
print(sum(1 for y in range(h - 22 * scale, h) for x in range(x0, x0 + 20 * scale)
          if all(abs(a - b) <= 12 for a, b in zip(px[x, y], want))))
PY
}
box_diff(){ # SHOT REF DX0 DY0 DX1 DY1: pixels that differ between two frames inside a box, in GUI pixels from the frame's centre
  python3 - "$@" <<'PY' 2>/dev/null || echo NaN
import sys
from PIL import Image
a = Image.open(sys.argv[1]).convert("RGB")
b = Image.open(sys.argv[2]).convert("RGB")
w, h = a.size
scale = max(1, min(w // 320, h // 240))
dx0, dy0, dx1, dy1 = (int(v) * scale for v in sys.argv[3:7])
pa, pb = a.load(), b.load()
print(sum(1 for y in range(max(0, h // 2 + dy0), min(h, h // 2 + dy1)) for x in range(max(0, w // 2 + dx0), min(w, w // 2 + dx1))
          if sum(abs(i - j) for i, j in zip(pa[x, y], pb[x, y])) > 48))
PY
}
book_point(){ # CATEGORY [ENTRY]: "x y turns": GUI pixels of its row after `turns` list pages, laid out as src/content/lexicon.rs does
  python3 - "$(c ui)" "$@" <<'PY' 2>/dev/null
import json, sys
from pathlib import Path

width, height = json.loads(sys.argv[1])["gui_size"]
root = Path("assets/botania/lexicon")
lang = json.loads(Path("assets/botania/lang/en_us.json").read_text())
load = lambda kind: {p.relative_to(root / kind).with_suffix("").as_posix(): json.loads(p.read_text()) for p in (root / kind).rglob("*.json")}
categories = load("categories")
if len(sys.argv) == 3:
    row = sorted(categories, key=lambda i: (categories[i].get("sortnum", 0), i)).index(sys.argv[2])
else:
    entries = {i: e for i, e in load("entries").items() if e["category"].split(":")[-1] == sys.argv[2]}
    key = lambda i: (not entries[i].get("priority", False), entries[i].get("sortnum", 0), lang.get(entries[i]["name"], entries[i]["name"]))
    row = sorted(entries, key=key).index(f"{sys.argv[2]}/{sys.argv[3]}")
mid, top = int(width // 2), int((height - 192) // 2)
turns, left = 0, False
if row >= 14:  # the first spread lists 14 rows on its right page, every later one 14 on each page
    turns, rest = divmod(row - 14, 28)
    turns, left, row = turns + 1, rest < 14, rest % 14
print((mid - 132 if left else mid + 16) + 20, top + 14 + row * 11 + 5, turns)
PY
}
pages_differ(){ # SHOT SHOT: the two open book pages differ; the sky around the book moves on its own
  python3 -c 'import sys; from PIL import Image, ImageChops
a, b = (Image.open(p).convert("RGB") for p in sys.argv[1:3])
w, h = a.size
boxes = [(int(w * x0), int(h * .22), int(w * x1), int(h * .73)) for x0, x1 in ((.26, .47), (.53, .74))]
sys.exit(0 if any(ImageChops.difference(a.crop(box), b.crop(box)).getbbox() for box in boxes) else 1)' "$1" "$2" 2>/dev/null
}
book_entry(){ # ROW PREFIX CATEGORY ENTRY: open the book, click through to the entry and shoot its first four spreads as tests/results/PREFIX-book-CATEGORY-ENTRY-*.png
  local pt x y turns name="$2-book-$3-$4" k
  c close >/dev/null 2>&1; w 4
  hold botania:lexicon; home; c look 0 0 >/dev/null; w 2
  c use-item >/dev/null; w 10
  pt=$(book_point "$3")
  if [ -z "$pt" ]; then no "$1 open $3/$4" "no category row for $3"; return; fi
  read -r x y _ <<< "$pt"; c click-at "$x" "$y" >/dev/null; w 6
  pt=$(book_point "$3" "$4")
  if [ -z "$pt" ]; then no "$1 open $3/$4" "no entry row"; return; fi
  read -r x y turns <<< "$pt"
  for ((k = 0; k < turns; k++)); do c key right tap >/dev/null; w 5; done
  shot "$name-list.png"
  c click-at "$x" "$y" >/dev/null; w 6
  shot "$name-0.png"
  if pages_differ "tests/results/$name-list.png" "tests/results/$name-0.png"; then ok "$1 $3/$4 opens from the book"
  else no "$1 $3/$4 opens from the book" "the click changed nothing"; fi
  for k in 1 2 3; do c key right tap >/dev/null; w 5; shot "$name-$k.png"; done
}

# ---- Shared by the slice-7+ suites (moved from ingame-s7.sh and ingame-s5.sh in slice 8).
frozen(){ cmd "tick freeze"; sleep 1; } # stops the world, never the player: a rate of a carried item is not measured under it
thaw(){ cmd "tick unfreeze"; w 3; }
with_mana(){ echo "$1[botania:mana_item={mana:$2}]"; }              # ITEM MANA
gametime(){ say "time query gametime" | grep -oE '"result": *[0-9]+' | grep -oE '[0-9]+'; }
default_is(){ # ITEM COMPONENT VALUE: 1 when VALUE is the item's own default: a patch equal to it is not saved on the stack
  cmd "clear @s"
  slot_set 0 "$1[$2=$3]"; w 2
  if [ "$(slot_item 0)" = "$1" ] && [ "$(slot_data 0 .components)" = absent ]; then echo 1; else echo 0; fi
}
wear(){ slot_set 103 "botania:$1_helmet"; slot_set 102 "botania:$1_chestplate"; slot_set 101 "botania:$1_leggings"; slot_set 100 "botania:$1_boots"; } # SET: all four pieces
bottle_seed(){ # INDEX: the first seed whose java.util.Random(seed).nextInt(15) is INDEX
  python3 - "$1" <<'PY'
import sys

mask = (1 << 48) - 1

def next_int(seed, bound):
    s = (seed ^ 0x5DEECE66D) & mask
    def nxt(bits):
        nonlocal s
        s = (s * 0x5DEECE66D + 0xB) & mask
        return s >> (48 - bits)
    r = nxt(31); m = bound - 1
    if bound & m == 0:
        return (bound * r) >> 31
    u = r
    while True:
        r = u % bound
        if u - r + m < (1 << 31):
            return r
        u = nxt(31)

want = int(sys.argv[1])
print(next(s for s in range(1, 10000) if next_int(s, 15) == want))
PY
}
drink(){ # SWIGS SEED: a survival player drinks one bottle of that state from the main hand
  cmd "effect clear @s"
  slot_set 0 "botania:mana_bottle[botania:mana_bottle={swigsLeft:$1,randomSeed:${2}L}]"; w 2
  c select 1 >/dev/null; w 2
  c use-item --hold 1.7 >/dev/null; w 6
}
count_blocks(){ # REGEX X1 Y1 Z1 X2 Y2 Z2: blocks in the box whose id matches REGEX
  c blocks "$2" "$3" "$4" "$5" "$6" "$7" | python3 -c '
import json, re, sys
d = json.load(sys.stdin)
blocks = d.get("blocks")
if isinstance(blocks, list):
    print(sum(1 for e in blocks if re.search(sys.argv[1], str(e[3]).split("[", 1)[0])))
else:
    print(sum(int(n) for b, n in d.get("counts", {}).items() if re.search(sys.argv[1], b)))
' "$1" 2>/dev/null
}
block_light(){ # X Y Z: the stored block light (0-15) of that cell; nothing when its chunk is not loaded
  c light "$1" "$2" "$3" "$1" "$2" "$3" | python3 -c '
import json, sys
v = str(json.load(sys.stdin).get("block", "")).strip()
if v and v != ".":
    print(int(v[0], 16))' 2>/dev/null
}

# ---- Shared by the slice-10+ suites: readouts of held items and mobs, boss bars, UUIDs, frames.
kv(){ # KEY TEXT: the value after `KEY ` (or `KEY=`, `KEY:`) in a readout, up to the next comma; a [bracketed] value whole; nothing when absent
  echo "$2" | grep -oE "(^|[ ,(:\"])$1[ =:]+(\[[^]]*\]|[^,;\"]+)" | head -1 | sed -E "s/^[ ,(:\"]?$1[ =:]+//; s/ +\$//"
}
self_info(){ bt info; } # `/botania info` as the player: the held relic, Terra Shatterer or helmet, else the Guardian within 32 blocks
uuid_of(){ # SELECTOR: the hyphenated UUID of the one entity it names
  say "data get entity $1 UUID" | python3 -c '
import json, re, sys
chat = " ".join(str(x) for x in json.load(sys.stdin).get("chat", []))
m = re.search(r"\[I;\s*(-?\d+),\s*(-?\d+),\s*(-?\d+),\s*(-?\d+)\s*\]", chat)
if m:
    h = "".join("%08x" % (int(g) & 0xFFFFFFFF) for g in m.groups())
    print("-".join((h[:8], h[8:12], h[12:16], h[16:20], h[20:])))' 2>/dev/null
}
bar_num(){ # ID WHAT: `bossbar get ID WHAT` (value, max, players) as a number; nothing when the bar does not exist
  say "bossbar get $1 $2" | python3 -c '
import json, re, sys
d = json.load(sys.stdin)
chat = " ".join(str(x) for x in d.get("chat", []))
if d.get("success") is False or "No bossbar" in chat or "Unknown" in chat:
    sys.exit(0)
if isinstance(d.get("result"), int):
    print(d["result"])
else:
    m = re.search(r"(\d+)", chat)
    if m:
        print(m.group(1))' 2>/dev/null
}
bar_count(){ say "bossbar list" | grep -oF "$1" | wc -l; } # NAME: how many custom boss bars carry that display name
drawn_diff(){ # LABEL SHOT REF "BOX" MIN: over MIN pixels of BOX (fractions of the frame) differ between the two shots
  local box n
  read -ra box <<< "$4"
  n=$(python3 - "tests/results/$2" "tests/results/$3" "${box[@]}" <<'PY' 2>/dev/null || echo NaN
import sys
from PIL import Image
a = Image.open(sys.argv[1]).convert("RGB"); b = Image.open(sys.argv[2]).convert("RGB")
w, h = a.size
fx0, fy0, fx1, fy1 = (float(v) for v in sys.argv[3:7])
pa, pb = a.load(), b.load()
print(sum(1 for y in range(int(h * fy0), int(h * fy1)) for x in range(int(w * fx0), int(w * fx1))
          if sum(abs(i - j) for i, j in zip(pa[x, y], pb[x, y])) > 48))
PY
)
  if isnum "$n" && [ "$n" -gt "$5" ]; then ok "$1 ($n px differ)"; else no "$1" "got $n px, want over $5"; fi
}

# ---- The report.
ingame_rows(){ # the row ids of PARITY.md's "## Slice $SLICE:" section, in order
  awk -v head="## Slice $SLICE:" '/^## /{inside = (index($0, head) == 1)} inside && /^\| [0-9]*[A-Z]+[0-9]+ \|/{print $2}' PARITY.md
}
ingame_finish(){ # one ROW line per row of this slice's section, RESULT, and exit 1 on any FAIL
  local r p f s st
  echo "== rows"
  for r in $(ingame_rows); do
    p=${ROW_PASS[$r]:-0}; f=${ROW_FAIL[$r]:-0}; s=${ROW_SKIP[$r]:-0}
    if [ "$f" -gt 0 ]; then st=FAIL; elif [ "$p" -gt 0 ]; then st=ok; elif [ "$s" -gt 0 ]; then st=skipped; else st="no check"; fi
    printf 'ROW %-4s %-8s pass=%s fail=%s skip=%s\n' "$r" "$st" "$p" "$f" "$s"
  done
  echo "RESULT pass=$pass fail=$fail skip=$skips"
  [ "$fail" -eq 0 ] && exit 0
  exit 1
}
