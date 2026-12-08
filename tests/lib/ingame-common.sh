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
launch(){ # fresh|again: fresh also sets the world's rules; again reopens the saved world and ticks as soon as it can
  cargo sunrise-mod run --resources "$RESOURCES" -- --control "${WINDOW_ARGS[@]}" --control-socket "$SOCK" --game-dir "$GAME_DIR" \
    --world "$WORLD" --creative --test-terrain --render-distance 4 > "$GAMELOG" 2>&1 &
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
    cooldown|strength|decay|digesting|streak|foods|wind|redstone|signal|comparator|outgoing|inbound|stageTicks)
              echo "$text" | grep -oE "[ ,]$key -?[0-9]+" | head -1 | grep -oE -- '-?[0-9]+$' ;;
    ate|powered|platform|activated|invis)
              echo "$text" | grep -oE "[ ,]$key (true|false)" | head -1 | grep -oE '(true|false)$' ;;
    network|upgrade|augment|item|recipe|axis)
              echo "$text" | grep -oE "[ ,]$key [a-z0-9_.:/-]+" | head -1 | sed -E "s/^.$key //" ;;
    stage)    r=$(echo "$text" | grep -oE '[ ,]stage [A-Za-z0-9_]+' | head -1 | sed -E 's/^.stage //' | tr -d _ | tr '[:upper:]' '[:lower:]')
              case $r in 0) r=idle ;; 1) r=gatherenchants ;; 2) r=gathermana ;; 3) r=doenchant ;; 4) r=reset ;; esac
              [ -n "$r" ] && echo "$r" ;;
    enchants) echo "$text" | sed -nE 's/.*enchants \[([^]]*)\].*/\1/p' | head -1 | sed -E 's/, */,/g' ;;
    center)   r=$(echo "$text" | grep -oE 'center (\[[^]]*\]|none)' | head -1)
              case $r in *none) echo none ;; *\[*\]) echo "$r" | tr -cd '0-9,-' ;; esac ;;
    filter)   echo "$text" | grep -oE '[ ,]filter [0-9]+' | head -1 | grep -oE '[0-9]+$' ;;
    facing)   echo "$text" | grep -oiE '[ ,]facing (north|south|east|west|up|down)' | head -1 | grep -oiE '[a-z]+$' | tr '[:upper:]' '[:lower:]' ;;
    variant)  echo "$text" | grep -oE '[ ,]variant (mana|redstone)' | head -1 | grep -oE '[a-z]+$' ;;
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
  echo "$out" | grep -qE '[0-9]+ *\\?/ *[0-9]+ *mana|fluid |timers |augment |activated |stage |not' || out=$(chat_lines 8 | grep -m1 -F "[$1, $Y, $2]")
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
if isinstance(res, str):
    res_id, res_cnt = res, int(doc.get("count", 1))
else:
    res_id = res.get("id") or res.get("item") or ""
    res_cnt = int(res.get("count", doc.get("count", 1)))

if rtype == "minecraft:crafting_shaped":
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
elif rtype == "minecraft:crafting_shapeless":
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
elif rtype == "botania:runic_altar":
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
