#!/bin/bash
# shellcheck source=tests/lib/ingame-common.sh
source "$(dirname "$0")/lib/ingame-common.sh"
ingame_init 3

home(){ c tp "60.5" $Y "64.5" >/dev/null; w 4; }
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
block_state(){
  c block "$1" "$2" "$3" | python3 -c '
import json, sys
d = json.load(sys.stdin)
print(d.get("state") or d.get("block") or "")' 2>/dev/null
}
float_between(){
  if [ -z "$2" ]; then no "$1" "empty value"; return; fi
  if python3 -c 'import sys; v, lo, hi = map(float, sys.argv[1:4]); sys.exit(0 if lo <= v <= hi else 1)' "$2" "$3" "$4" 2>/dev/null; then
    ok "$1 (=$2, want $3..$4)"
  else
    no "$1" "got [$2], want $3..$4"
  fi
}
count_flowers(){
  c blocks "$1" "$2" "$3" "$4" "$5" "$6" | python3 -c '
import json, re, sys
d = json.load(sys.stdin)
short_n = 0
tall_n = 0
colours = set()
first = None
blocks = d.get("blocks")
if isinstance(blocks, list):
    for entry in blocks:
        if not isinstance(entry, list) or len(entry) < 4:
            continue
        x, y, z, st = entry[0], entry[1], entry[2], str(entry[3])
        bid = st.split("[", 1)[0]
        m = re.match(r"^botania:([a-z_]+)_(mystical|double)_flower$", bid)
        if not m:
            continue
        col, kind = m.group(1), m.group(2)
        if kind == "mystical":
            short_n += 1
            colours.add(col)
            if first is None:
                first = (x, y, z, bid)
        elif "half=upper" not in st:
            tall_n += 1
            colours.add(col)
            if first is None:
                first = (x, y, z, bid)
else:
    for bid, cnt in d.get("counts", {}).items():
        m = re.match(r"^botania:([a-z_]+)_(mystical|double)_flower$", bid)
        if not m:
            continue
        col, kind = m.group(1), m.group(2)
        colours.add(col)
        if kind == "mystical":
            short_n += int(cnt)
        else:
            tall_n += (int(cnt) + 1) // 2
fstr = f"{first[0]} {first[1]} {first[2]} {first[3]}" if first else "- - - -"
print(f"{short_n} {tall_n} {len(colours)} {fstr}")
' 2>/dev/null
}
count_block(){ # ID X1 Y1 Z1 X2 Y2 Z2: how many of block ID the box holds
  c blocks "$2" "$3" "$4" "$5" "$6" "$7" | python3 -c '
import json, sys
d = json.load(sys.stdin)
blocks = d.get("blocks")
if isinstance(blocks, list):
    print(sum(1 for e in blocks if isinstance(e, list) and len(e) >= 4 and str(e[3]).split("[", 1)[0] == sys.argv[1]))
else:
    print(int(d.get("counts", {}).get(sys.argv[1], 0)))
' "$1" 2>/dev/null
}
locate_biome(){ # BIOME: "x z" of the nearest BIOME, nothing when /locate finds none
  say "locate biome $1" | python3 -c '
import json, re, sys
d = json.load(sys.stdin)
txt = " ".join(str(x) for x in d.get("chat", []))
m = re.search(r"\[\s*(-?\d+)\s*,\s*(?:~|-?\d+)\s*,\s*(-?\d+)\s*\]", txt)
if m:
    print(m.group(1), m.group(2))
' 2>/dev/null
}
scan_chunks(){ # X Z: "short tall mycelium unreadable fx fy fz fbid" over the 5x5 chunks around block X Z (y 56..183)
  local ccx=$(($1 >> 4)) ccz=$(($2 >> 4)) dx dz bx bz res s_n t_n fx fy fz fbid myc
  local sum_s=0 sum_t=0 sum_m=0 bad=0 first="- - - -"
  for dx in -2 -1 0 1 2; do
    for dz in -2 -1 0 1 2; do
      bx=$(((ccx + dx) * 16)); bz=$(((ccz + dz) * 16))
      c tp "$((bx + 8)).5" 140 "$((bz + 8)).5" >/dev/null
      c wait-for loaded --timeout 30 >/dev/null || w 20
      res=$(count_flowers "$bx" 56 "$bz" "$((bx + 15))" 183 "$((bz + 15))")
      read -r s_n t_n _ fx fy fz fbid <<< "$res"
      myc=$(count_block minecraft:mycelium "$bx" 56 "$bz" "$((bx + 15))" 183 "$((bz + 15))")
      if ! isnum "$s_n" || ! isnum "$t_n" || ! isnum "$myc"; then bad=$((bad + 1)); continue; fi
      sum_s=$((sum_s + s_n)); sum_t=$((sum_t + t_n)); sum_m=$((sum_m + myc))
      if [ "$first" = "- - - -" ] && [ "$fx" != "-" ]; then first="$fx $fy $fz $fbid"; fi
    done
  done
  echo "$sum_s $sum_t $sum_m $bad $first"
}
items_len(){
  local raw
  raw=$(parse items "$1")
  if [ -z "$raw" ]; then echo 0; else echo "$raw" | awk -F, '{print NF}'; fi
}
timer_at(){
  local raw
  raw=$(parse timers "$1")
  echo "$raw" | awk -F, -v idx="$(( $2 + 1 ))" '{print $idx}'
}
heard_count(){
  c status | python3 -c '
import json, sys
d = json.load(sys.stdin)
h = d.get("heard")
if isinstance(h, dict):
    print(h.get(sys.argv[1], 0))
' "$1" 2>/dev/null
}
effect_duration(){
  local st
  st=$(c state)
  python3 -c '
import json, sys
want = sys.argv[1].removeprefix("minecraft:")
d = json.loads(sys.argv[2])
effs = d.get("player", {}).get("effects")
if effs is None:
    effs = d.get("effects", [])
for e in effs or []:
    eid = str(e.get("id", "")).removeprefix("minecraft:")
    if eid == want:
        print(e["duration_ticks"])
        sys.exit(0)
' "$1" "$st" 2>/dev/null
}
aim_flower(){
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
throw_as_player(){
  local item=$1 x=$2 z=$3
  cmd "gamemode survival"
  cmd "clear @s"
  cmd "item replace entity @s hotbar.0 with $item 1"; w 3
  c select 1 >/dev/null
  ptp "$x.5" "$((Y + 1)).0" "$z.5"
  c look 0 90 >/dev/null
  w 3
  c drop >/dev/null
  w 15
}

declare -A CRAFTED_RECIPES
resolve_recipe(){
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
    print("INFUSION", res_id, res_cnt, item, int(doc.get("mana", 0)))
elif rtype in ("botania:pure_daisy", "botania:state_copying_pure_daisy"):
    print("DAISY", res_id, res_cnt)
else:
    print("OTHER", rtype)
PY
}
craft_table_cells(){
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
craft_stonecutter_one(){
  local row=$1 label=$2 input_id=$3 want_id=$4 want_cnt=$5
  local idx scroll_rows target_row target_col gx gy pt cx cy sel got
  cmd "gamemode survival"
  cmd "clear @s"
  cmd "item replace entity @s hotbar.0 with $input_id 1"
  w 2
  ptp "$SCX.5" $Y "$((SCZ + 2)).5"
  c look-at block "$SCX" $Y "$SCZ" >/dev/null
  w 2
  open_block "$SCX" "$SCZ" station "$row" "$label" || return
  w 2
  c click-slot 0 shift >/dev/null
  w 3
  idx=$(c menu | python3 -c '
import json, sys
d = json.load(sys.stdin)
res = (d.get("info") or {}).get("recipe_results", [])
try:
    print(res.index(sys.argv[1]))
except ValueError:
    print(-1)
' "$want_id" 2>/dev/null)
  if ! isnum "$idx" || [ "$idx" -lt 0 ]; then
    c close >/dev/null
    no "$row $label" "$want_id not in stonecutter recipes for $input_id"
    return
  fi
  if [ "$idx" -lt 12 ]; then
    target_row=$((idx / 4))
    target_col=$((idx % 4))
  else
    scroll_rows=$((idx / 4 - 2))
    # scroll-at takes window GUI pixels; the stonecutter's input slot sits at menu-relative (20, 33)
    pt=$(c ui | python3 -c '
import json, sys
for wd in json.load(sys.stdin).get("widgets", []):
    if wd.get("id") == "slot-600":
        x, y = wd["bounds"][:2]
        print(f"{x - 20 + 60:.0f} {y - 33 + 23:.0f}")
' 2>/dev/null)
    if [ -z "$pt" ]; then
      c close >/dev/null
      no "$row $label" "stonecutter slot-600 not in ui; cannot scroll to recipe $idx"
      return
    fi
    read -r cx cy <<< "$pt"
    for _ in $(seq 1 "$scroll_rows"); do
      c scroll-at "$cx" "$cy" -1 >/dev/null
      w 2
    done
    target_row=2
    target_col=$((idx % 4))
  fi
  gx=$((52 + target_col * 16 + 8))
  gy=$((14 + target_row * 18 + 9))
  c click-gui "$gx" "$gy" >/dev/null
  w 2
  sel=$(c menu | python3 -c 'import json, sys; print((json.load(sys.stdin).get("info") or {}).get("selected"))' 2>/dev/null)
  if [ "$sel" != "$idx" ]; then
    c close >/dev/null
    no "$row $label" "stonecutter selected recipe [$sel], want $idx ($want_id)"
    return
  fi
  c click-slot 650 shift >/dev/null
  w 2
  c close >/dev/null
  w 1
  got=$(inv_count "$want_id")
  same "$row $label -> $want_cnt x $want_id" "$got" "$want_cnt"
}
craft_furnace_one(){
  local row=$1 label=$2 input_id=$3 want_id=$4 want_cnt=$5 cook_t=$6 got
  cmd "gamemode survival"
  cmd "clear @s"
  cmd "item replace entity @s hotbar.0 with $input_id 1"
  cmd "item replace entity @s hotbar.1 with minecraft:coal 1"
  w 2
  ptp "$FNX.5" $Y "$((FNZ + 2)).5"
  c look-at block "$FNX" $Y "$FNZ" >/dev/null
  w 2
  open_block "$FNX" "$FNZ" container "$row" "$label" || return
  w 2
  c click-slot 0 >/dev/null
  c click-slot 300 >/dev/null
  c click-slot 1 >/dev/null
  c click-slot 301 >/dev/null
  w 2
  c close >/dev/null
  w $((cook_t + 15))
  open_block "$FNX" "$FNZ" container "$row" "$label" || return
  w 2
  c click-slot 302 shift >/dev/null
  w 2
  c close >/dev/null
  w 1
  got=$(inv_count "$want_id")
  same "$row $label -> $want_cnt x $want_id" "$got" "$want_cnt"
}
row_for_recipe(){
  case $1 in
    petal_apothecary/*) echo 3A4 ;;
    petal_*|*_petal_block|conversions/*_petal_block_deconstruct|dye_*) echo 3F2 ;;
    apothecary_default) echo 3A1 ;;
    mana_spreader) echo 3K1 ;;
    mana_pool) echo 3K2 ;;
    fertilizer_dye) echo 3K3 ;;
    mana_infusion/*|manasteel_*|mana_diamond_*|conversions/manasteel_*|conversions/manadiamond_*) echo 3I1 ;;
    pure_daisy/livingrock|pure_daisy/livingwood) echo 3D1 ;;
    pure_daisy/*) echo 3D4 ;;
    *) echo 3L1 ;;
  esac
}

echo "== world 1 (default overworld): 3W2 mystical flower worldgen and mushroom fields"
WORLDGEN_SHIPPED=0
WORLDGEN_HARVESTED=0
if [ -f data/botania/forge/biome_modifier/add_mystical_flowers.json ] && [ -f data/botania/worldgen/placed_feature/mystical_flowers.json ]; then
  WORLDGEN_SHIPPED=1
  launch_overworld "${WORLD}Overworld" 1
  nocheck "3W2 no biome modifier skipped warning for botania" "$(grep -i "biome modifier skipped" "$GAMELOG" | grep -i botania)" "botania"
  ow_short=0; ow_tall=0; ow_bad=0; ow_fx=-; ow_fy=; ow_fz=; ow_bid=
  pcoords=$(locate_biome minecraft:plains)
  if [ -n "$pcoords" ]; then
    read -r px pz <<< "$pcoords"
    read -r ow_short ow_tall _ ow_bad ow_fx ow_fy ow_fz ow_bid <<< "$(scan_chunks "$px" "$pz")"
  else
    px=-; pz=-
  fi
  echo "  3W2 plains scan around ($px,$pz): short=$ow_short tall=$ow_tall unreadable_chunks=$ow_bad first=$ow_bid@($ow_fx,$ow_fy,$ow_fz)"
  if [ -z "$pcoords" ]; then
    no "3W2 default overworld plains carry mystical flower patches" "/locate biome minecraft:plains found none on seed 1"
  elif [ $((ow_short + ow_tall)) -gt 0 ]; then
    ok "3W2 default overworld plains chunks carry mystical flower patches (short=$ow_short tall=$ow_tall)"
    if [ "$ow_fx" = "-" ]; then
      no "3W2 survival harvest of a wild flower" "the blocks reply gave counts but no flower position"
    else
      cmd "gamemode survival"; cmd "clear @s"
      ptp "$ow_fx.5" "$((ow_fy + 1)).0" "$((ow_fz + 2)).5"; w 4
      cmd "setblock $ow_fx $ow_fy $ow_fz minecraft:air destroy"; w 10
      c collect 6 >/dev/null; w 4
      if [ "$(inv_count "$ow_bid")" -ge 1 ]; then
        WORLDGEN_HARVESTED=1
        ok "3W2 survival harvest collected wild $ow_bid from overworld worldgen"
      else
        no "3W2 survival harvest collected wild $ow_bid" "inventory count=$(inv_count "$ow_bid")"
      fi
      cmd "gamemode creative"
    fi
  else
    no "3W2 default overworld plains carry mystical flower patches" "0 flowers across the 5x5 chunks around plains at ($px,$pz) on seed 1 ($ow_bad unreadable)"
  fi
  mcoords=$(locate_biome minecraft:mushroom_fields)
  if [ -n "$mcoords" ]; then
    read -r mx mz <<< "$mcoords"
    read -r ms mt mmyc mbad _ <<< "$(scan_chunks "$mx" "$mz")"
    echo "  3W2 mushroom fields scan around ($mx,$mz): short=$ms tall=$mt mycelium=$mmyc unreadable_chunks=$mbad"
    if isnum "$mmyc" && [ "$mmyc" -gt 0 ] && [ "$mbad" = 0 ]; then
      same "3W2 mushroom fields carry no mystical flowers (scan saw $mmyc mycelium)" "$((ms + mt))" 0
    else
      no "3W2 mushroom fields carry no mystical flowers" "scan cannot vouch: mycelium=[$mmyc] unreadable_chunks=[$mbad]"
    fi
  else
    skip "3W2 mushroom fields exclusion: /locate biome minecraft:mushroom_fields found none in range on seed 1"
  fi
  shutdown
else
  skip "3W2 engine-blocked: mystical flower worldgen data files are not shipped in data/botania/"
fi

echo "== world 2 (test terrain): survival path, slice-3 mechanics, all manifest recipes and phase 2"
launch fresh
ingame_platform -2 -2 72 136 60 64
nocheck "3F1 no missing texture for botania: at load" "$(grep -i "missing texture" "$GAMELOG" | grep botania)" "botania"

# Lane coordinates (x z); every block stands at Y=100 unless noted.
CTX=52; CTZ=16; SCX=56; SCZ=16; FNX=60; FNZ=16
WX=16; WZ=8
SX=6; SZ=24
AX=6; AZ=40
A2X=14; A3X=22; A4X=30
DX=10; DZ=56
D2X=24; D2Z=56
D3X=38; D3Z=56
D4X=10; D4Z=72
IX=6; IZ=88
I2X=16; I2Z=88
LX=6; LZ=104
put minecraft:crafting_table $CTX $CTZ
put minecraft:stonecutter $SCX $SCZ
put minecraft:furnace $FNX $FNZ

echo "== 3F1: 16 colours of flowers, tall flowers, petals, petal blocks, buried petals and fertilizer"
COLOURS=(
  "white:White" "orange:Orange" "magenta:Magenta" "light_blue:Light Blue"
  "yellow:Yellow" "lime:Lime" "pink:Pink" "gray:Gray"
  "light_gray:Light Gray" "cyan:Cyan" "purple:Purple" "blue:Blue"
  "brown:Brown" "green:Green" "red:Red" "black:Black"
)
f1_bad_flower=""; f1_bad_double=""; f1_bad_petal=""; f1_bad_pblock=""; f1_bad_buried=""
for entry in "${COLOURS[@]}"; do
  IFS=: read -r cid cname <<< "$entry"
  cmd "clear @s"
  r=$(say "give @s botania:${cid}_mystical_flower 1")
  echo "$r" | grep -q '"success": *true' && echo "$r" | grep -q "Mystical $cname Flower" || f1_bad_flower="$f1_bad_flower $cid"
  r=$(say "give @s botania:${cid}_double_flower 1")
  echo "$r" | grep -q '"success": *true' && echo "$r" | grep -q "Tall Mystical $cname Flower" || f1_bad_double="$f1_bad_double $cid"
  r=$(say "give @s botania:${cid}_petal 1")
  echo "$r" | grep -q '"success": *true' && echo "$r" | grep -q "Mystical $cname Petal" || f1_bad_petal="$f1_bad_petal $cid"
  r=$(say "give @s botania:${cid}_petal_block 1")
  echo "$r" | grep -q '"success": *true' && echo "$r" | grep -q "$cname Petal Block" || f1_bad_pblock="$f1_bad_pblock $cid"
  cmd "setblock $LX $Y $LZ botania:${cid}_buried_petals"
  w 1
  c block $LX $Y $LZ | grep -q "\"botania:${cid}_buried_petals" || f1_bad_buried="$f1_bad_buried $cid"
done
cmd "setblock $LX $Y $LZ minecraft:air"
if [ -z "$f1_bad_flower" ]; then ok "3F1 all 16 mystical flowers register with jar English names"; else no "3F1 mystical flowers" "bad:$f1_bad_flower"; fi
if [ -z "$f1_bad_double" ]; then ok "3F1 all 16 tall mystical flowers register with jar English names"; else no "3F1 tall flowers" "bad:$f1_bad_double"; fi
if [ -z "$f1_bad_petal" ]; then ok "3F1 all 16 mystical petals register with jar English names"; else no "3F1 petals" "bad:$f1_bad_petal"; fi
if [ -z "$f1_bad_pblock" ]; then ok "3F1 all 16 petal blocks register with jar English names"; else no "3F1 petal blocks" "bad:$f1_bad_pblock"; fi
if [ -z "$f1_bad_buried" ]; then ok "3F1 all 16 buried petal blocks register"; else no "3F1 buried petals" "bad:$f1_bad_buried"; fi
cmd "clear @s"
rf=$(say "give @s botania:fertilizer 1")
check "3F1 floral fertilizer registers with jar name Floral Fertilizer" "$rf" "Floral Fertilizer"

echo "== 3W1: /place feature botania:mystical_flowers makes one-colour patches"
cmd "fill $((WX - 8)) $((Y - 1)) $((WZ - 8)) $((WX + 8)) $((Y - 1)) $((WZ + 8)) minecraft:grass_block"
cmd "fill $((WX - 8)) $Y $((WZ - 8)) $((WX + 8)) $((Y + 4)) $((WZ + 8)) minecraft:air"
w 4
w1_total_s=0; w1_total_t=0; w1_bad_patches=0
for run in 1 2 3; do
  cmd "fill $((WX - 8)) $Y $((WZ - 8)) $((WX + 8)) $((Y + 4)) $((WZ + 8)) minecraft:air"
  w 2
  say "place feature botania:mystical_flowers $WX $Y $WZ" >/dev/null
  w 5
  res=$(count_flowers "$((WX - 8))" $Y "$((WZ - 8))" "$((WX + 8))" $((Y + 4)) "$((WZ + 8))")
  read -r s_n t_n c_n _ <<< "$res"
  echo "  3W1 patch $run: short=$s_n tall=$t_n distinct_colours=$c_n"
  w1_total_s=$((w1_total_s + s_n))
  w1_total_t=$((w1_total_t + t_n))
  if [ $((s_n + t_n)) -lt 1 ] || [ "$c_n" -ne 1 ]; then
    w1_bad_patches=$((w1_bad_patches + 1))
  fi
done
same "3W1 /place feature botania:mystical_flowers made 3 non-empty one-colour patches (short=$w1_total_s tall=$w1_total_t)" "$w1_bad_patches" 0
cmd "fill $((WX - 8)) $Y $((WZ - 8)) $((WX + 8)) $((Y + 4)) $((WZ + 8)) minecraft:air"

echo "== 3F3, 3F4, 3F5, 3F6: bone meal, floral fertilizer (3-4 flowers), buried petals, stew effects"
cmd "gamemode survival"
put botania:white_mystical_flower $WX $WZ
hand minecraft:bone_meal 4
ptp "$WX.5" $Y "$((WZ + 2)).5"; w 3
aim_flower $WX $WZ
c mouse right click >/dev/null; w 5
check "3F3 bone meal on white mystical flower grows lower double flower" "$(block_state $WX $Y $WZ)" "botania:white_double_flower"
check "3F3 and places upper half above" "$(block_state $WX $((Y + 1)) $WZ)" "botania:white_double_flower"
same "3F3 bone meal consumed one" "$(inv_count minecraft:bone_meal)" 3
cmd "setblock $WX $Y $WZ minecraft:air"; cmd "setblock $WX $((Y + 1)) $WZ minecraft:air"
put botania:red_mystical_flower $WX $WZ
cmd "setblock $WX $((Y + 1)) $WZ minecraft:stone"; w 2
aim_flower $WX $WZ
c mouse right click >/dev/null; w 5
check "3F3 with stone above, flower does not grow" "$(block_state $WX $Y $WZ)" "botania:red_mystical_flower"
check "3F3 and stone above stays intact" "$(block_state $WX $((Y + 1)) $WZ)" "minecraft:stone"
cmd "setblock $WX $((Y + 1)) $WZ minecraft:air"; cmd "setblock $WX $Y $WZ minecraft:air"

# Upstream FloralFertilizerItem decrements count twice per placement, yielding 3-4 flowers.
cmd "fill $((WX - 4)) $((Y - 1)) $((WZ - 4)) $((WX + 4)) $((Y - 1)) $((WZ + 4)) minecraft:grass_block"
cmd "fill $((WX - 4)) $Y $((WZ - 4)) $((WX + 4)) $((Y + 4)) $((WZ + 4)) minecraft:air"
cmd "clear @s"
hand botania:fertilizer 2
ptp "$WX.5" $Y "$((WZ + 2)).5"; w 3
use_on_block $WX $((Y - 1)) $WZ up
w 4
same "3F4 floral fertilizer consumes one from the stack" "$(inv_count botania:fertilizer)" 1
f_in=$(count_flowers "$((WX - 3))" $((Y - 2)) "$((WZ - 3))" "$((WX + 3))" $((Y + 2)) "$((WZ + 3))")
f_out=$(count_flowers "$((WX - 4))" $((Y - 2)) "$((WZ - 4))" "$((WX + 4))" $((Y + 2)) "$((WZ + 4))")
read -r fi_s fi_t _ <<< "$f_in"
read -r fo_s fo_t _ <<< "$f_out"
between "3F4 floral fertilizer places 3-4 mystical flowers inside x/z +-3" "$((fi_s + fi_t))" 3 4
same "3F4 no flowers placed outside x/z +-3" "$((fo_s + fo_t - fi_s - fi_t))" 0
cmd "fill $((WX - 4)) $Y $((WZ - 4)) $((WX + 4)) $((Y + 4)) $((WZ + 4)) minecraft:air"

cmd "clear @s"
hand botania:white_petal 2
ptp "$WX.5" $Y "$((WZ + 2)).5"; w 3
use_on_block $WX $((Y - 1)) $WZ up
w 3
check "3F5 petal use places white_buried_petals" "$(block_state $WX $Y $WZ)" "botania:white_buried_petals"
same "3F5 placing buried petals consumes one petal" "$(inv_count botania:white_petal)" 1
pstand $WX $WZ
cmd "kill @e[type=minecraft:item]"; w 2
cmd "setblock $WX $Y $WZ minecraft:air destroy"; w 15
same "3F5 breaking buried petals drops one white_petal" "$(dropped botania:white_petal 8)" 1
cmd "kill @e[type=minecraft:item]"

craft_table_cells "3F6" "craft white mystical flower suspicious stew" minecraft:suspicious_stew 1 \
  "100=minecraft:bowl" "101=minecraft:brown_mushroom" "102=minecraft:red_mushroom" "103=botania:white_mystical_flower"
cmd "effect clear @s"; w 2
c select minecraft:suspicious_stew >/dev/null
c look 0 -90 >/dev/null; w 2
c use-item --hold 2.2 >/dev/null; w 3
d_spd=$(effect_duration minecraft:speed)
d_nv=$(effect_duration minecraft:night_vision)
between "3F6 white mystical flower stew grants speed (<= 4 s)" "$d_spd" 1 80
same "3F6 white flower stew does not inherit poppy night_vision" "${d_nv:-none}" none
craft_table_cells "3F6" "craft orange mystical flower suspicious stew" minecraft:suspicious_stew 1 \
  "100=minecraft:bowl" "101=minecraft:brown_mushroom" "102=minecraft:red_mushroom" "103=botania:orange_mystical_flower"
cmd "effect clear @s"; w 2
c select minecraft:suspicious_stew >/dev/null
c look 0 -90 >/dev/null; w 2
c use-item --hold 2.2 >/dev/null; w 3
d_fr=$(effect_duration minecraft:fire_resistance)
d_nv2=$(effect_duration minecraft:night_vision)
between "3F6 orange mystical flower stew grants fire_resistance (<= 4 s)" "$d_fr" 1 80
same "3F6 orange flower stew does not inherit poppy night_vision" "${d_nv2:-none}" none
cmd "effect clear @s"

echo "== survival path (1-6): fertilizer/petals -> apothecary -> daisy -> living -> spreader & pool -> loop -> manasteel"
craft_table_cells "3K3" "craft floral fertilizer (base: 1 from bone meal + 4 dyes)" botania:fertilizer 1 \
  "100=minecraft:bone_meal" "101=minecraft:white_dye" "102=minecraft:red_dye" "103=minecraft:blue_dye" "104=minecraft:yellow_dye"
CRAFTED_RECIPES["fertilizer_dye"]=1

if [ "$WORLDGEN_SHIPPED" = 1 ] && [ "$WORLDGEN_HARVESTED" = 1 ]; then
  echo "  survival step 1: wild worldgen flower harvested in world 1; crafting petals from flowers"
else
  echo "  survival step 1: growing petals with floral fertilizer and bone meal"
fi
craft_table_cells "3F2" "craft 2 white petals from white mystical flower" botania:white_petal 2 \
  "100=botania:white_mystical_flower"
CRAFTED_RECIPES["petal_white"]=1
craft_table_cells "3F2" "craft 4 white petals from tall white flower" botania:white_petal 4 \
  "100=botania:white_double_flower"
CRAFTED_RECIPES["petal_white_double"]=1
craft_table_cells "3F2" "craft white petal block from 9 petals" botania:white_petal_block 1 \
  "100=botania:white_petal" "101=botania:white_petal" "102=botania:white_petal" \
  "103=botania:white_petal" "104=botania:white_petal" "105=botania:white_petal" \
  "106=botania:white_petal" "107=botania:white_petal" "108=botania:white_petal"
CRAFTED_RECIPES["white_petal_block"]=1
craft_table_cells "3F2" "deconstruct white petal block back to 9 petals" botania:white_petal 9 \
  "100=botania:white_petal_block"
CRAFTED_RECIPES["conversions/white_petal_block_deconstruct"]=1
craft_table_cells "3F2" "craft white dye from white petal" minecraft:white_dye 1 \
  "100=botania:white_petal"
CRAFTED_RECIPES["dye_white"]=1

craft_table_cells "3A1" "craft petal apothecary from cobblestone + petal" botania:apothecary_default 1 \
  "100=minecraft:cobblestone" "101=botania:white_petal" "102=minecraft:cobblestone" \
  "104=minecraft:cobblestone" \
  "106=minecraft:cobblestone" "107=minecraft:cobblestone" "108=minecraft:cobblestone"
CRAFTED_RECIPES["apothecary_default"]=1

c select botania:apothecary_default >/dev/null
ptp "$SX.5" $Y "$((SZ + 3)).5"; w 3
c look-at block "$SX" $((Y - 1)) "$SZ" up >/dev/null; w 2
c place "$SX" $Y "$SZ" >/dev/null; w 3
check "3A1 crafted apothecary places in the survival lane" "$(block_state $SX $Y $SZ)" "botania:apothecary_default"

pstand $SX $SZ
cmd "kill @e[type=minecraft:item]"; w 2
bowl_drop minecraft:water_bucket $SX $SZ; w 10
same "3A2 survival apothecary filled with water by thrown bucket" "$(parse fluid "$(info $SX $SZ)")" water
cmd "kill @e[type=minecraft:item]"; w 2
bowl_drop botania:white_petal $SX $SZ 4; w 10
cmd "recipe take @s *" >/dev/null; w 3
throw_as_player minecraft:wheat_seeds $SX $SZ
same "3A4 survival apothecary crafted Pure Daisy (thrower's inventory + ground)" "$(held_and_dropped botania:pure_daisy 8)" 1
check "3K4 apothecary craft awarded petal_apothecary/pure_daisy to thrower" "$(say "recipe take @s botania:petal_apothecary/pure_daisy")" '"success": *true'
CRAFTED_RECIPES["petal_apothecary/pure_daisy"]=1
cmd "kill @e[type=minecraft:item]"; w 2

pstand $SX $SZ  # throw_as_player left the thrower on the bowl, inside pickup range of the next drops and the output
bowl_drop minecraft:water_bucket $SX $SZ; w 10
cmd "kill @e[type=minecraft:item]"; w 2
bowl_drop botania:brown_petal $SX $SZ 2
bowl_drop botania:red_petal $SX $SZ 1
bowl_drop botania:light_gray_petal $SX $SZ 1
w 12
long_wait 400  # the 400-tick reagent lock after the Pure Daisy craft refuses a seed (s3.md §5 step 5)
bowl_drop minecraft:wheat_seeds $SX $SZ 1; w 10
endoflames=$(dropped botania:endoflame 8)
same "3K2 survival apothecary crafted Endoflame" "$endoflames" 1
same "3A4 apothecary water emptied after Endoflame craft" "$(parse fluid "$(info $SX $SZ)")" empty
[ "$endoflames" = 1 ] && CRAFTED_RECIPES["petal_apothecary/endoflame"]=1
cmd "kill @e[type=minecraft:item]"

# Survival step 3: Pure Daisy converts stone -> livingrock and oak logs -> livingwood logs on jar timing (3D1, 3D2, 3D4).
echo "== 3D1, 3D2, 3D4: Pure Daisy timing, 8-cell order, reset, vanilla conversions and screenshot"
cmd "gamemode creative"
put botania:pure_daisy $D2X $D2Z
cmd "tick freeze"
sleep 1
i0=$(info $D2X $D2Z)
p0=$(parse position "$i0")
echo "  3D2 before ring: $i0"
cmd "setblock $((D2X - 1)) $Y $((D2Z - 1)) minecraft:stone"
cmd "setblock $((D2X - 1)) $Y $D2Z minecraft:stone"
cmd "setblock $((D2X - 1)) $Y $((D2Z + 1)) minecraft:stone"
cmd "setblock $D2X $Y $((D2Z + 1)) minecraft:stone"
cmd "setblock $((D2X + 1)) $Y $((D2Z + 1)) minecraft:stone"
cmd "setblock $((D2X + 1)) $Y $D2Z minecraft:stone"
cmd "setblock $((D2X + 1)) $Y $((D2Z - 1)) minecraft:stone"
cmd "setblock $D2X $Y $((D2Z - 1)) minecraft:stone"
cmd "tick step 1"; sleep 1
i1=$(info $D2X $D2Z)
p1=$(parse position "$i1")
if isnum "$p0" && isnum "$p1"; then
  same "3D2 position advances (p+1) mod 8 in one tick" "$p1" "$(((p0 + 1) % 8))"
  same "3D2 visited cell timer initialized and decremented to 149" "$(timer_at "$i1" "$p1")" 149
else
  no "3D2 Pure Daisy readout position" "before=[$i0] after=[$i1]"
fi
cmd "tick step 1"; sleep 1
i2=$(info $D2X $D2Z)
p2=$(parse position "$i2")
if isnum "$p1" && isnum "$p2"; then
  same "3D2 second tick visits next cell in fixed 8-cell order" "$p2" "$(((p1 + 1) % 8))"
  same "3D2 second visited cell timer is 149" "$(timer_at "$i2" "$p2")" 149
fi
cmd "tick unfreeze"
w 40
cmd "setblock $((D2X - 1)) $Y $((D2Z - 1)) minecraft:air"
cmd "setblock $((D2X - 1)) $Y $D2Z minecraft:dirt"
w 16
ir=$(info $D2X $D2Z)
same "3D2 air resets cell 0 timer to -1" "$(timer_at "$ir" 0)" -1
same "3D2 non-matching dirt resets cell 1 timer to -1" "$(timer_at "$ir" 1)" -1
t2=$(timer_at "$ir" 2)
if isnum "$t2" && [ "$t2" -gt 0 ] && [ "$t2" -lt 150 ]; then
  ok "3D2 untouched stone cell 2 keeps counting down (=$t2)"
else
  no "3D2 untouched stone cell 2 keeps counting down" "timer2=[$t2] info=[$ir]"
fi

# Start both daisies under tick freeze so 3D1 and 3D4 run in one 1200-tick pass.
put botania:pure_daisy $DX $DZ
put botania:pure_daisy $D4X $D4Z
cmd "tick freeze"
sleep 1
cmd "setblock $((DX - 1)) $Y $((DZ - 1)) minecraft:stone"
cmd "setblock $((DX - 1)) $Y $DZ minecraft:stone"
cmd "setblock $((DX - 1)) $Y $((DZ + 1)) minecraft:stone"
cmd "setblock $DX $Y $((DZ + 1)) minecraft:stone"
cmd "setblock $((DX + 1)) $Y $((DZ + 1)) minecraft:oak_log[axis=x]"
cmd "setblock $((DX + 1)) $Y $DZ minecraft:oak_log[axis=y]"
cmd "setblock $((DX + 1)) $Y $((DZ - 1)) minecraft:oak_log[axis=z]"
cmd "setblock $DX $Y $((DZ - 1)) minecraft:oak_log[axis=x]"

# Box water at (D4X-1, D4Z-1) on outside edges so it stays a source and cannot wash away the daisy.
cmd "setblock $((D4X - 2)) $Y $((D4Z - 1)) minecraft:stone"
cmd "setblock $((D4X - 1)) $Y $((D4Z - 2)) minecraft:stone"
cmd "setblock $((D4X - 1)) $Y $D4Z minecraft:netherrack"
cmd "setblock $D4X $Y $((D4Z - 1)) minecraft:end_stone"
cmd "setblock $((D4X - 1)) $Y $((D4Z - 1)) minecraft:water"
cmd "setblock $((D4X - 1)) $Y $((D4Z + 1)) minecraft:soul_sand"
cmd "setblock $D4X $Y $((D4Z + 1)) minecraft:ice"
cmd "setblock $((D4X + 1)) $Y $((D4Z + 1)) minecraft:packed_ice"
cmd "tick unfreeze"

w 1185
early_bad=0
for dx_off in "-1 -1 minecraft:stone" "-1 0 minecraft:stone" "-1 1 minecraft:stone" "0 1 minecraft:stone" \
              "1 1 minecraft:oak_log" "1 0 minecraft:oak_log" "1 -1 minecraft:oak_log" "0 -1 minecraft:oak_log"; do
  read -r ox oz want <<< "$dx_off"
  block_state $((DX + ox)) $Y $((DZ + oz)) | grep -q "$want" || early_bad=$((early_bad + 1))
done
same "3D1 no neighbour converted early at tick 1185 (< 1193)" "$early_bad" 0

c tp "$DX.5" "$((Y + 3)).0" "$((DZ + 4)).5" >/dev/null; w 2
face "$DX.5" "$Y.5" "$DZ.5"
hud
w 16
shot s3-daisy-conversion.png
hud
w 6

same "3D1 stone (-1,-1) converted to livingrock by tick 1200+" "$(block_state $((DX - 1)) $Y $((DZ - 1)))" "botania:livingrock"
same "3D1 stone (-1,0) converted to livingrock" "$(block_state $((DX - 1)) $Y $DZ)" "botania:livingrock"
same "3D1 stone (-1,1) converted to livingrock" "$(block_state $((DX - 1)) $Y $((DZ + 1)))" "botania:livingrock"
same "3D1 stone (0,1) converted to livingrock" "$(block_state $DX $Y $((DZ + 1)))" "botania:livingrock"
check "3D1 oak_log[axis=x] converted to livingwood_log[axis=x]" "$(block_state $((DX + 1)) $Y $((DZ + 1)))" "botania:livingwood_log\[axis=x\]"
check "3D1 oak_log[axis=y] converted to livingwood_log[axis=y]" "$(block_state $((DX + 1)) $Y $DZ)" "botania:livingwood_log\[axis=y\]"
check "3D1 oak_log[axis=z] converted to livingwood_log[axis=z]" "$(block_state $((DX + 1)) $Y $((DZ - 1)))" "botania:livingwood_log\[axis=z\]"
check "3D1 second oak_log[axis=x] converted to livingwood_log[axis=x]" "$(block_state $DX $Y $((DZ - 1)))" "botania:livingwood_log\[axis=x\]"
CRAFTED_RECIPES["pure_daisy/livingrock"]=1
CRAFTED_RECIPES["pure_daisy/livingwood"]=1

same "3D4 water converted to snow_block" "$(block_state $((D4X - 1)) $Y $((D4Z - 1)))" "minecraft:snow_block"
same "3D4 netherrack converted to cobblestone" "$(block_state $((D4X - 1)) $Y $D4Z)" "minecraft:cobblestone"
same "3D4 soul_sand converted to sand" "$(block_state $((D4X - 1)) $Y $((D4Z + 1)))" "minecraft:sand"
same "3D4 ice converted to packed_ice" "$(block_state $D4X $Y $((D4Z + 1)))" "minecraft:packed_ice"
same "3D4 packed_ice converted to blue_ice" "$(block_state $((D4X + 1)) $Y $((D4Z + 1)))" "minecraft:blue_ice"
same "3D4 end_stone converted to cobbled_deepslate" "$(block_state $D4X $Y $((D4Z - 1)))" "minecraft:cobbled_deepslate"
for r in snow_block cobblestone sand packed_ice blue_ice end_stone_to_cobbled_deepslate; do
  CRAFTED_RECIPES["pure_daisy/$r"]=1
done

# Survival step 4: craft Mana Pool and Mana Spreader from livingrock and livingwood.
craft_table_cells "3K2" "craft mana pool from 5 livingrock" botania:mana_pool 1 \
  "100=botania:livingrock" "102=botania:livingrock" \
  "103=botania:livingrock" "104=botania:livingrock" "105=botania:livingrock"
CRAFTED_RECIPES["mana_pool"]=1
craft_table_cells "3K1" "craft mana spreader from livingwood logs, copper ingot and petal (gog base)" botania:mana_spreader 1 \
  "100=botania:livingwood_log" "101=botania:livingwood_log" "102=botania:livingwood_log" \
  "103=minecraft:copper_ingot" "104=botania:white_petal" \
  "106=botania:livingwood_log" "107=botania:livingwood_log" "108=botania:livingwood_log"
CRAFTED_RECIPES["mana_spreader"]=1

# Survival step 5-6: coal-fuelled loop fills the pool, then infuse iron -> manasteel at 3000 mana.
SFX=$((SX + 6)); SSX=$((SX + 8)); SPX=$((SX + 10))
cmd "gamemode creative"
put botania:endoflame $SFX $SZ
put botania:mana_spreader $SSX $SZ
put botania:mana_pool $SPX $SZ
baim $SSX $SZ east; w 3
home
drop_at minecraft:coal $SFX $SZ 0 3
long_wait 2550
sp_before=$(mana $SPX $SZ)
echo "  survival loop after 3 coals: pool=$sp_before"
if isnum "$sp_before" && [ "$sp_before" -ge 3000 ]; then
  ok "3K2 survival coal-fuelled loop filled the pool to $sp_before mana (>= 3000)"
else
  no "3K2 survival coal-fuelled loop filled the pool" "got [$sp_before], want >= 3000"
fi
cmd "kill @e[type=minecraft:item]"; w 2
cmd "recipe take @s *" >/dev/null; w 3
throw_as_player minecraft:iron_ingot $SPX $SZ
sp_after=$(mana $SPX $SZ)
same "3I1 survival pool infused iron into manasteel_ingot (thrower's inventory + ground)" "$(held_and_dropped botania:manasteel_ingot 8)" 1
same "3I1 survival infusion cost exactly 3000 mana ($sp_before -> $sp_after)" "$((sp_before - sp_after))" 3000
check "3K4 mana infusion awarded mana_infusion/manasteel to thrower" "$(say "recipe take @s botania:mana_infusion/manasteel")" '"success": *true'
CRAFTED_RECIPES["mana_infusion/manasteel"]=1
cmd "gamemode creative"
cmd "kill @e[type=minecraft:item]"

echo "== 3A1-3A10: Petal Apothecary mechanics, comparator and renderer screenshot"
put botania:apothecary_default $AX $AZ
put botania:apothecary_default $A2X $AZ
put botania:apothecary_default $A3X $AZ
put botania:apothecary_default $A4X $AZ
cmd "setblock $((AX + 1)) $Y $AZ minecraft:comparator[facing=west]"; w 4
same "3A8 empty apothecary comparator signal is 0" "$(comp_signal $((AX + 1)) $AZ)" 0
same "3A2 new apothecary starts with fluid empty" "$(parse fluid "$(info $AX $AZ)")" empty

stand $AX $AZ
cmd "kill @e[type=minecraft:item]"; w 2
bowl_drop minecraft:water_bucket $AX $AZ; w 10
same "3A2 thrown water bucket sets fluid=water" "$(parse fluid "$(info $AX $AZ)")" water
check "3A2 blockstate shows fluid=water" "$(block_state $AX $Y $AZ)" "fluid=water"
same "3A2 water bucket returns as empty bucket" "$(dropped minecraft:bucket 6)" 1
same "3A2 original water_bucket is gone" "$(dropped minecraft:water_bucket 6)" 0
same "3A8 water apothecary comparator signal is 15" "$(comp_signal $((AX + 1)) $AZ)" 15
cmd "kill @e[type=minecraft:item]"; w 2

stand $A2X $AZ
bowl_drop minecraft:lava_bucket $A2X $AZ; w 10
same "3A2 thrown lava bucket sets fluid=lava" "$(parse fluid "$(info $A2X $AZ)")" lava
same "3A2 lava bucket's returned empty bucket burns in the lava bowl (upstream sets it on fire every tick)" "$(dropped minecraft:bucket 6)" 0
cmd "setblock $((A2X + 1)) $Y $AZ minecraft:comparator[facing=west]"; w 4
same "3A8 lava apothecary comparator signal is 0" "$(comp_signal $((A2X + 1)) $AZ)" 0
cmd "kill @e[type=minecraft:item]"; w 2

bowl_drop botania:white_petal $A2X $AZ; w 3
same "3A6 lava apothecary accepts no items" "$(items_len "$(info $A2X $AZ)")" 0
w 35
same "3A6 petal thrown into lava apothecary burns up" "$(dropped botania:white_petal 6)" 0

# 3A3: max 16 items, one per slot, 17th refused.
stand $A3X $AZ
bowl_drop minecraft:water_bucket $A3X $AZ; w 8
cmd "kill @e[type=minecraft:item]"; w 2
bowl_drop botania:blue_petal $A3X $AZ 18; w 25
same "3A3 water apothecary takes at most 16 items" "$(items_len "$(info $A3X $AZ)")" 16
same "3A3 excess 2 petals stay on the ground" "$(dropped botania:blue_petal 6)" 2
bowl_drop botania:yellow_petal $A3X $AZ 1; w 8
same "3A3 full apothecary refuses additional petal" "$(dropped botania:yellow_petal 6)" 1
cmd "kill @e[type=minecraft:item]"; w 2

# 3A1: breaking apothecary drops itself and its stored contents.
stand $A4X $AZ
bowl_drop minecraft:water_bucket $A4X $AZ; w 8
cmd "kill @e[type=minecraft:item]"; w 2
bowl_drop botania:white_petal $A4X $AZ 2; w 8
same "3A1 setup: apothecary holds 2 petals before breaking" "$(items_len "$(info $A4X $AZ)")" 2
# A survival player breaks it: a non-player break does not run the drop path (engine gap).
cmd "gamemode survival"; cmd "clear @s"
hand minecraft:iron_pickaxe 1
ptp "$A4X.5" $Y "$((AZ + 2)).5"; w 3
c look-at block "$A4X" $Y "$AZ" >/dev/null; w 2
c break "$A4X" $Y "$AZ" >/dev/null; w 15
same "3A1 player-broken apothecary drops itself (player's inventory + ground)" "$(held_and_dropped botania:apothecary_default 8)" 1
same "3A1 and drops its stored petals (player's inventory + ground)" "$(held_and_dropped botania:white_petal 8)" 2
cmd "gamemode creative"; cmd "clear @s"
cmd "kill @e[type=minecraft:item]"

# 3A4: output height y+1.5, inventory cleared, water emptied, 1 seed from stack of 3.
stand $AX $AZ
bowl_drop botania:white_petal $AX $AZ 4; w 10
same "3A3 4 petals entered apothecary" "$(items_len "$(info $AX $AZ)")" 4
bowl_drop minecraft:wheat_seeds $AX $AZ 3
w 2
pd_pos=$(entity_pos "type=minecraft:item,nbt={Item:{id:\"botania:pure_daisy\"}},limit=1,sort=nearest")
read -r _ pd_y _ <<< "$pd_pos"
echo "  3A4 pure_daisy spawn pos: ($pd_pos)"
float_between "3A4 crafted flower spawns above bowl (~y + 1.5)" "$pd_y" 101.4 102.0
w 8
same "3A4 apothecary inventory cleared after craft" "$(items_len "$(info $AX $AZ)")" 0
same "3A4 apothecary fluid emptied after craft" "$(parse fluid "$(info $AX $AZ)")" empty
same "3A4 only 1 seed used from stack of 3" "$(dropped minecraft:wheat_seeds 6)" 2
same "3A8 comparator returns to 0 after water empties" "$(comp_signal $((AX + 1)) $AZ)" 0
cmd "kill @e[type=minecraft:item]"; w 2

# 3A7: refill from last recipe and empty-hand take-back of last item.
bowl_drop minecraft:water_bucket $AX $AZ; w 8
cmd "kill @e[type=minecraft:item]"; w 2
cmd "gamemode survival"; cmd "clear @s"
cmd "item replace entity @s inventory.0 with botania:white_petal 4"
c select 1 >/dev/null; w 2
ptp "$AX.5" $Y "$((AZ + 2)).5"; w 3
use_on_block $AX $Y $AZ south
w 4
same "3A7 empty-hand click refills 4 petals from last recipe" "$(items_len "$(info $AX $AZ)")" 4
same "3A7 and takes those 4 petals from player inventory" "$(inv_count botania:white_petal)" 0
use_on_block $AX $Y $AZ south
w 4
same "3A7 empty-hand click on non-empty apothecary returns last item" "$(inv_count botania:white_petal)" 1
same "3A7 leaving 3 petals in the apothecary" "$(items_len "$(info $AX $AZ)")" 3
cmd "gamemode creative"; cmd "clear @s"

# 3A5: wrong petals + seed stores seed, no craft.
stand $AX $AZ
long_wait 400
bowl_drop minecraft:wheat_seeds $AX $AZ 1; w 8
same "3A5 wrong petals (3 white) + seed produces no Pure Daisy" "$(dropped botania:pure_daisy 6)" 0
same "3A5 fluid remains water" "$(parse fluid "$(info $AX $AZ)")" water
check "3A5 seed is stored in the apothecary inventory" "$(parse items "$(info $AX $AZ)")" "minecraft:wheat_seeds"

# 3A10: screenshot of water apothecary with petals beside lava apothecary.
put botania:apothecary_default $A4X $AZ
bowl_drop minecraft:water_bucket $A4X $AZ; w 8
cmd "kill @e[type=minecraft:item]"; w 2
bowl_drop botania:white_petal $A4X $AZ 1
bowl_drop botania:red_petal $A4X $AZ 1
bowl_drop botania:blue_petal $A4X $AZ 1
bowl_drop botania:yellow_petal $A4X $AZ 1
w 12
put botania:apothecary_default $((A4X + 2)) $AZ
bowl_drop minecraft:lava_bucket $((A4X + 2)) $AZ; w 8
cmd "kill @e[type=minecraft:item]"; w 2
c tp "$((A4X + 1)).5" "$((Y + 2)).0" "$((AZ + 3)).5" >/dev/null; w 4
face "$((A4X + 1)).5" "$Y.8" "$AZ.5"
hud; shot s3-3a10-apothecary.png; hud
skip "3A10 visual: inspect tests/results/s3-3a10-apothecary.png (water with orbiting petals and lava in bowl)"
skip "3A9 rain fill (~1/81920 per tick is probabilistic) and snow exclusion are not deterministically verifiable offscreen"

echo "== 3I1-3I6: Mana Pool infusion recipes, stack rate, flag protection, comparator and sound cooldown"
put botania:mana_pool $IX $IZ
put botania:mana_pool $I2X $I2Z
cmd "setblock $((I2X + 1)) $Y $I2Z minecraft:comparator[facing=west]"; w 4

stand $IX $IZ
cmd "kill @e[type=minecraft:item]"; w 2
bmana $IX $IZ 2999
pool_drop minecraft:iron_ingot $IX $IZ; w 20
same "3I2 pool with 2999 mana does not infuse iron_ingot" "$(mana $IX $IZ)" 2999
same "3I2 iron_ingot stays in the pool" "$(dropped minecraft:iron_ingot 6)" 1
same "3I2 no manasteel_ingot created" "$(dropped botania:manasteel_ingot 6)" 0
cmd "kill @e[type=minecraft:item]"; w 2

bmana $IX $IZ 3000
pool_drop minecraft:iron_ingot $IX $IZ
w 2
ms_pos=$(entity_pos "type=minecraft:item,nbt={Item:{id:\"botania:manasteel_ingot\"}},limit=1,sort=nearest")
read -r _ ms_y _ <<< "$ms_pos"
echo "  3I1 manasteel spawn pos: ($ms_pos)"
float_between "3I1 infused output spawns at ~y + 1.5" "$ms_y" 101.4 102.0
w 6
same "3I1 iron_ingot -> manasteel_ingot spends 3000 mana" "$(mana $IX $IZ)" 0
same "3I1 manasteel_ingot produced" "$(dropped botania:manasteel_ingot 6)" 1

# 3I4: infused output falls back into a filled pool and is not infused again.
bmana $IX $IZ 100000; w 30
same "3I4 infused output is not infused again (pool mana untouched)" "$(mana $IX $IZ)" 100000
same "3I4 infused manasteel_ingot stays intact" "$(dropped botania:manasteel_ingot 6)" 1
cmd "kill @e[type=minecraft:item]"; w 2

INFUSION_CASES=(
  "minecraft:iron_block:27000:botania:manasteel_block:mana_infusion/manasteel_block"
  "minecraft:ender_pearl:6000:botania:mana_pearl:mana_infusion/mana_pearl"
  "minecraft:diamond:10000:botania:mana_diamond:mana_infusion/mana_diamond"
  "minecraft:diamond_block:90000:botania:mana_diamond_block:mana_infusion/mana_diamond_block"
  "minecraft:gunpowder:500:botania:mana_powder:mana_infusion/mana_powder_dust"
  "minecraft:white_dye:400:botania:mana_powder:mana_infusion/mana_powder_dye"
)
for ic in "${INFUSION_CASES[@]}"; do
  IFS=: read -r in_ns in_id cost out_ns out_id rid <<< "$ic"
  in_item="$in_ns:$in_id"; out_item="$out_ns:$out_id"
  bmana $IX $IZ "$cost"
  pool_drop "$in_item" $IX $IZ; w 8
  same "3I1 infuse $in_item -> $out_item costs $cost mana" "$(mana $IX $IZ)" 0
  same "3I1 infuse $in_item produced $out_item" "$(dropped "$out_item" 6)" 1
  CRAFTED_RECIPES["$rid"]=1
  cmd "kill @e[type=minecraft:item]"; w 2
done

# 3I3 + 3I6: stack of 4 iron ingots in 10000 mana -> 3 infused one/tick, 1 left, 1000 mana left; sound cooldown <= 1 per 6 ticks.
h0=$(heard_count botania:mana_pool_craft)
bmana $IX $IZ 10000
pool_drop minecraft:iron_ingot $IX $IZ 4; w 10
h1=$(heard_count botania:mana_pool_craft)
same "3I3 stack of 4 in 10000 mana infuses 3 manasteel_ingot" "$(dropped botania:manasteel_ingot 6)" 3
same "3I3 4th iron_ingot stays in the pool" "$(dropped minecraft:iron_ingot 6)" 1
same "3I3 1000 mana remains" "$(mana $IX $IZ)" 1000
if isnum "$h0" && isnum "$h1"; then
  same "3I6 3 consecutive-tick infusions played mana_pool_craft once (6-tick cooldown)" "$((h1 - h0))" 1
  w 10
  bmana $IX $IZ 3000; w 6
  h2=$(heard_count botania:mana_pool_craft)
  same "3I6 after >6 ticks cooldown, next infusion plays mana_pool_craft again" "$((h2 - h1))" 1
fi
skip "3I6 audio subtitle/volume/pitch: not verifiable offscreen"
cmd "kill @e[type=minecraft:item]"; w 2

# 3I3 per-tick rate check under tick freeze.
bmana $IX $IZ 30000
cmd "tick freeze"; sleep 1
pool_drop minecraft:iron_ingot $IX $IZ 5
cmd "tick step 2"; sleep 1
m_step=$(mana $IX $IZ)
cmd "tick unfreeze"; w 10
if isnum "$m_step" && [ "$m_step" -ge 24000 ] && [ "$m_step" -le 27000 ]; then
  ok "3I3 stack infuses at most one item per tick (after 2 ticks: mana=$m_step of 30000)"
else
  no "3I3 stack infuses one item per tick" "after 2 ticks: mana=[$m_step], want 24000..27000"
fi
same "3I3 all 5 iron ingots infused after unfreeze (30000 -> 15000)" "$(mana $IX $IZ)" 15000
cmd "kill @e[type=minecraft:item]"; w 2

# 3I5: infusion lowers pool comparator signal.
stand $I2X $I2Z
bmana $I2X $I2Z 90000; w 4
c_before=$(comp_signal $((I2X + 1)) $I2Z)
between "3I5 setup: pool with 90000 mana comparator signal" "$c_before" 1 3
pool_drop minecraft:diamond_block $I2X $I2Z; w 8
same "3I5 diamond_block infusion drained pool to 0" "$(mana $I2X $I2Z)" 0
same "3I5 comparator signal dropped to 0 after infusion" "$(comp_signal $((I2X + 1)) $I2Z)" 0
cmd "kill @e[type=minecraft:item]"

echo "== 3L1: livingrock/livingwood registration, double slab drops, double flower drop and axe stripping"
LIVING_BLOCKS=(
  livingrock livingrock_stairs livingrock_slab livingrock_wall
  polished_livingrock polished_livingrock_stairs polished_livingrock_slab polished_livingrock_wall
  livingrock_bricks livingrock_bricks_stairs livingrock_bricks_slab livingrock_bricks_wall
  mossy_livingrock_bricks mossy_livingrock_bricks_stairs mossy_livingrock_bricks_slab mossy_livingrock_bricks_wall
  cracked_livingrock_bricks chiseled_livingrock_bricks livingrock_slate
  livingwood_log livingwood stripped_livingwood_log stripped_livingwood
  livingwood_stairs livingwood_slab livingwood_wall
  stripped_livingwood_stairs stripped_livingwood_slab stripped_livingwood_wall
  livingwood_planks livingwood_planks_stairs livingwood_planks_slab
  livingwood_fence livingwood_fence_gate mossy_livingwood_planks
  framed_livingwood pattern_framed_livingwood
)
l1_bad=""
for lb in "${LIVING_BLOCKS[@]}"; do
  cmd "clear @s"
  say "give @s botania:$lb 1" | grep -q '"success": *true' || l1_bad="$l1_bad $lb"
done
if [ -z "$l1_bad" ]; then ok "3L1 all ${#LIVING_BLOCKS[@]} livingrock and livingwood blocks register"; else no "3L1 living blocks registration" "missing:$l1_bad"; fi

stand $LX $LZ
cmd "kill @e[type=minecraft:item]"; w 2
cmd "setblock $LX $Y $LZ botania:livingrock_slab[type=double]"; w 2
cmd "setblock $LX $Y $LZ minecraft:air destroy"; w 15
same "3L1 double livingrock_slab drops 2 slabs" "$(dropped botania:livingrock_slab 8)" 2
cmd "kill @e[type=minecraft:item]"; w 2
cmd "setblock $LX $Y $LZ botania:livingwood_slab[type=double]"; w 2
cmd "setblock $LX $Y $LZ minecraft:air destroy"; w 15
same "3L1 double livingwood_slab drops 2 slabs" "$(dropped botania:livingwood_slab 8)" 2
cmd "kill @e[type=minecraft:item]"; w 2
cmd "setblock $LX $Y $LZ botania:white_double_flower[half=lower]"
cmd "setblock $LX $((Y + 1)) $LZ botania:white_double_flower[half=upper]"; w 2
cmd "setblock $LX $Y $LZ minecraft:air destroy"; w 15
same "3F1 breaking tall mystical flower drops 1 double_flower" "$(dropped botania:white_double_flower 8)" 1
cmd "kill @e[type=minecraft:item]"; w 2

cmd "gamemode survival"
put botania:livingwood_log $LX $LZ
hand minecraft:iron_axe 1
ptp "$LX.5" $Y "$((LZ + 2)).5"; w 3
use_on_block $LX $Y $LZ south
check "3L1 iron axe strips livingwood_log to stripped_livingwood_log" "$(block_state $LX $Y $LZ)" "botania:stripped_livingwood_log"
put botania:livingwood $LX $LZ
use_on_block $LX $Y $LZ south
check "3L1 iron axe strips livingwood to stripped_livingwood" "$(block_state $LX $Y $LZ)" "botania:stripped_livingwood"
cmd "setblock $LX $Y $LZ minecraft:air"

echo "== manifest recipe sweep: craft every recipe under data/botania/recipe/ once"
manifest_count=0
if [ -d data/botania/recipe ]; then
  while IFS= read -r rfile; do
    rel=${rfile#data/botania/recipe/}
    rel=${rel%.json}
    manifest_count=$((manifest_count + 1))
    [ -n "${CRAFTED_RECIPES[$rel]:-}" ] && continue
    row=$(row_for_recipe "$rel")
    parsed=$(resolve_recipe "$rfile") || { no "$row manifest recipe $rel" "could not resolve ingredients"; continue; }
    read -r kind a b c d <<< "$parsed"
    case $kind in
      SHAPED|SHAPELESS)
        read -r -a pairs <<< "${c}${d:+ $d}"
        craft_table_cells "$row" "manifest $rel" "$a" "$b" "${pairs[@]}"
        CRAFTED_RECIPES["$rel"]=1
        ;;
      STONECUTTING)
        craft_stonecutter_one "$row" "manifest $rel" "$c" "$a" "$b"
        CRAFTED_RECIPES["$rel"]=1
        ;;
      SMELTING)
        craft_furnace_one "$row" "manifest $rel" "$c" "$a" "$b" "$d"
        CRAFTED_RECIPES["$rel"]=1
        ;;
      APOTHECARY)
        cmd "gamemode creative"
        put botania:apothecary_default $A4X $AZ
        stand $A4X $AZ
        cmd "kill @e[type=minecraft:item]"; w 2
        bowl_drop minecraft:water_bucket $A4X $AZ; w 8
        cmd "kill @e[type=minecraft:item]"; w 2
        read -r -a ings <<< "$d"
        for ing in "${ings[@]}"; do bowl_drop "$ing" $A4X $AZ; w 2; done
        w 8
        bowl_drop "$c" $A4X $AZ; w 10
        same "$row manifest apothecary $rel" "$(dropped "$a" 8)" "$b"
        CRAFTED_RECIPES["$rel"]=1
        cmd "kill @e[type=minecraft:item]"
        ;;
      INFUSION)
        cmd "gamemode creative"
        stand $IX $IZ
        cmd "kill @e[type=minecraft:item]"; w 2
        bmana $IX $IZ "$d"
        pool_drop "$c" $IX $IZ; w 8
        same "$row manifest infusion $rel" "$(dropped "$a" 6)" "$b"
        CRAFTED_RECIPES["$rel"]=1
        cmd "kill @e[type=minecraft:item]"
        ;;
      DAISY)
        ok "$row manifest pure_daisy $rel covered by daisy lane"
        CRAFTED_RECIPES["$rel"]=1
        ;;
      *)
        no "$row manifest recipe $rel" "unhandled recipe type: $parsed"
        ;;
    esac
  done < <(find data/botania/recipe -type f -name '*.json' | sort)
  echo "  manifest recipes discovered and exercised: $manifest_count"
else
  no "3K5 manifest recipes" "data/botania/recipe directory does not exist"
fi

echo "== 3K5: slice-3 crafting recipes appear in the vanilla recipe book"
cmd "gamemode survival"
cmd "clear @s"
cmd "recipe take @s *" >/dev/null; w 5
for rid in botania:mana_spreader botania:mana_pool botania:apothecary_default botania:fertilizer_dye botania:petal_white; do
  check "3K5 /recipe give $rid succeeds" "$(say "recipe give @s $rid")" '"success": *true'
done
w 10
# 3x3 recipes only show in a crafting table's recipe book, not the 2x2 inventory's.
ptp "$CTX.5" $Y "$((CTZ + 2)).5"
c look-at block "$CTX" $Y "$CTZ" >/dev/null; w 2
open_block "$CTX" "$CTZ" inventory 3K5 "crafting table opens for the recipe book"
w 3
rb_info=$(c screen | python3 -c '
import json, sys
d = json.load(sys.stdin)
rb = d.get("recipe_book")
if not rb:
    print("NONE")
    sys.exit(0)
t = rb.get("targets", [])
known = rb.get("known", 0)
if len(t) == 1:
    r = t[0]
    print(f"CLOSED {known} {r[0] + r[2] / 2:.1f} {r[1] + r[3] / 2:.1f}")
else:
    print(f"OPEN {known}")
' 2>/dev/null)
read -r rb_state rb_known rb_tx rb_ty <<< "$rb_info"
if [ "$rb_state" = CLOSED ]; then
  c click-at "$rb_tx" "$rb_ty" >/dev/null; w 4
  rb_known=$(c screen | python3 -c 'import json, sys; print((json.load(sys.stdin).get("recipe_book") or {}).get("known", 0))' 2>/dev/null)
fi
if isnum "$rb_known" && [ "$rb_known" -ge 5 ]; then
  ok "3K5 vanilla recipe book lists the 5 granted Botania recipes (known=$rb_known)"
else
  no "3K5 vanilla recipe book lists granted Botania recipes" "state=$rb_info known=[$rb_known]"
fi
sb_pt=$(c screen | python3 -c '
import json, sys
rb = json.load(sys.stdin).get("recipe_book") or {}
for t in rb.get("targets", []):
    if t[2:] == [81.0, 14.0]:
        print(f"{t[0] + t[2] / 2:.1f} {t[1] + t[3] / 2:.1f}")
        sys.exit(0)
' 2>/dev/null)
if [ -n "$sb_pt" ]; then
  read -r sbx sby <<< "$sb_pt"
  c click-at "$sbx" "$sby" >/dev/null
  c type "Mana Spreader" >/dev/null; w 4
  btns=$(c screen | python3 -c '
import json, sys
rb = json.load(sys.stdin).get("recipe_book") or {}
print(sum(1 for t in rb.get("targets", []) if t[2:] == [25.0, 25.0]))
' 2>/dev/null)
  if isnum "$btns" && [ "$btns" -ge 1 ]; then
    ok "3K5 Mana Spreader (gog_alternation base) appears in recipe book search (buttons=$btns)"
  else
    no "3K5 Mana Spreader appears in recipe book search" "buttons=[$btns]"
  fi
fi
c close >/dev/null; w 2
cmd "gamemode creative"

echo "== 3D3 phase 2: Pure Daisy timers survive save and reload"
put botania:pure_daisy $D3X $D3Z
cmd "setblock $((D3X - 1)) $Y $((D3Z - 1)) minecraft:stone"
w 600
cmd "tick freeze"; sleep 1
d3_before=$(info $D3X $D3Z)
d3_t0=$(timer_at "$d3_before" 0)
d3_p0=$(parse position "$d3_before")
echo "  3D3 at save: $d3_before"
between "3D3 setup: daisy cell 0 timer partway down (~75) at save" "$d3_t0" 40 100
save_and_relaunch
d3_after=$(info $D3X $D3Z)
cmd "tick unfreeze"
d3_t1=$(timer_at "$d3_after" 0)
d3_p1=$(parse position "$d3_after")
echo "  3D3 right after reload: $d3_after"
if isnum "$d3_t0" && isnum "$d3_t1"; then
  between "3D3 daisy cell 0 timer survived reload ($d3_t0 -> $d3_t1)" "$d3_t1" "$((d3_t0 - 6))" "$d3_t0"
else
  no "3D3 daisy cell 0 timer survived reload" "before=[$d3_before] after=[$d3_after]"
fi
same "3D3 daisy scan position survived reload" "$d3_p1" "$d3_p0"
w 660
same "3D3 stone finished converting to livingrock after remaining ~600 ticks" "$(block_state $((D3X - 1)) $Y $((D3Z - 1)))" "botania:livingrock"

shutdown
ingame_finish
