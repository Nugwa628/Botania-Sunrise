#!/bin/bash
# Botania slice 4 in game: the Wand of the Forest, binding, rotation, the wand HUD and the Lexica (docs/slices/s4.md §8).
# shellcheck source=tests/lib/ingame-common.sh
source "$(dirname "$0")/lib/ingame-common.sh"
ingame_init 4
S3_WORLD=${S3_WORLD:-$HOME/code/botania-port/run/game-s3/saves/BotaniaIngameS3}

home(){ ptp 60.5 $Y 100.5; w 4; }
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
block_nbt(){ data_value "block $1 $Y $2 $3"; }                                    # X Z KEY
wand_field(){ data_value "entity @s SelectedItem.components.\"botania:wand\".$1"; } # KEY of the held wand
wand_colour(){ data_value "entity @s Inventory[{id:\"botania:twig_wand\"}].components.\"botania:wand\".$1" | sed 's/^absent$/0/'; } # KEY of the one wand carried
rot_x(){ parse rotation "$1" | cut -d, -f1; }
rot_y(){ parse rotation "$1" | cut -d, -f2; }
angle_near(){ # LABEL GOT WANT TOL: GOT within TOL degrees of WANT, modulo 360
  if [ -z "$2" ]; then no "$1" "no angle read"; return; fi
  if python3 -c 'import sys; g, w, t = map(float, sys.argv[1:4]); d = (g - w + 180) % 360 - 180; sys.exit(0 if abs(d) <= t else 1)' "$2" "$3" "$4" 2>/dev/null; then
    ok "$1 (=$2, want $3 +-$4)"
  else
    no "$1" "got [$2], want $3 +-$4 (mod 360)"
  fi
}
aim_at(){ # SX SZ TX TY TZ: "rx ry" pointing from the spreader centre to the block centre, rotationX 180 = east, rotationY 90 = up
  python3 -c 'import math, sys
sx, sz, tx, ty, tz, y = map(float, sys.argv[1:7]); dx, dy, dz = tx - sx, ty - y, tz - sz
print(f"{(180 - math.degrees(math.atan2(dz, dx))) % 360:.2f} {math.degrees(math.atan2(dy, math.hypot(dx, dz))):.2f}")' "$1" "$2" "$3" "$4" "$5" $Y
}
face_stand(){ # X YY Z FACE: stand 2 blocks out from that face of the block (south of it for up), facing it
  case $4 in
    east)  ptp "$(($1 + 2)).5" $Y "$3.5" ;;
    west)  ptp "$(($1 - 2)).5" $Y "$3.5" ;;
    north) ptp "$1.5" $Y "$(($3 - 2)).5" ;;
    down)  ptp "$1.5" $Y "$(($3 + 1)).5" ;;
    *)     ptp "$1.5" $Y "$(($3 + 2)).5" ;;
  esac
  w 3
}
sneak_use(){ # X YY Z FACE: sneak-right-click that face of the block with the held item
  face_stand "$@"
  c interact "$1" "$2" "$3" "$4" --sneak >/dev/null || no "SETUP sneak-click $1 $2 $3 $4" "sunrise-ctl interact refused"
  w 4
}
sneak_at(){ # X YY Z PX PY PZ: sneak-right-click the block at X YY Z with the crosshair on the point P of its shape
  c key shift down >/dev/null; w 2  # crouching lowers the eye, so aim only once crouched
  c look-at "$4" "$5" "$6" >/dev/null; w 2
  target_is "$1" "$2" "$3" || no "SETUP crosshair on $1 $2 $3 at $4 $5 $6" "$(c looking-at | head -c 200)"
  c mouse right click >/dev/null; w 3
  c key shift up >/dev/null; w 3
}
# sunrise-ctl interact FACE needs the full cube's face centre on the shape; a half-height pool is clicked by a point instead.
sneak_pool(){ face_stand "$1" "$2" "$3" south; sneak_at "$1" "$2" "$3" "$1.5" "$2.15" "$(($3 + 1)).0"; } # X YY Z
sneak_flower(){ # X Z: sneak-right-click the flower at X Y Z with the held item
  ptp "$1.5" $Y "$(($2 + 2)).5"; w 3
  c key shift down >/dev/null; w 2
  aim_flower "$1" "$2"
  c mouse right click >/dev/null; w 3
  c key shift up >/dev/null; w 2
}
sneak_air(){ # sneak-use the held item looking straight up at the sky
  c look 0 -90 >/dev/null
  c key shift down >/dev/null; w 2
  c use-item >/dev/null; w 3
  c key shift up >/dev/null; w 2
}
bound_tile(){ # the held wand's binding attempt: "x,y,z", or none (boundTileY absent or Integer.MIN_VALUE)
  local y
  y=$(wand_field boundTileY)
  case $y in absent|-2147483648|'') echo none ;; *) echo "$(wand_field boundTileX),$y,$(wand_field boundTileZ)" ;; esac
}
target_is(){ # X YY Z: the crosshair is on that block
  c looking-at | python3 -c '
import json, sys
p = (json.load(sys.stdin).get("block") or {}).get("pos")
sys.exit(0 if p == [int(a) for a in sys.argv[1:4]] else 1)' "$1" "$2" "$3" 2>/dev/null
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
# HUD shots: hotbar slot 2 holds a wand, slot 9 is empty. A wand frame is compared with the same view and an empty hand
# (the block outline would match a brown HUD colour against an F1 frame); F1 and empty-hand frames against the F1 base.
hud_shots(){ # NAME X YY Z [flower]: s4-NAME-{base,f1wand,wand,nowand,offhand}.png looking at that block
  if [ "${5:-}" = flower ]; then ptp "$2.5" $Y "$(($4 + 3)).5"; w 3; aim_flower "$2" "$4"; else ptp "$2.5" $Y "$(($4 + 3)).5"; w 3; c look-at block "$2" "$3" "$4" >/dev/null; fi
  w 4
  target_is "$2" "$3" "$4" || no "SETUP HUD $1: the crosshair is on $2 $3 $4" "$(c looking-at | head -c 200)"
  c select 9 >/dev/null; w 3; hud; w 4; shot "s4-$1-base.png"
  c select 2 >/dev/null; w 6; shot "s4-$1-f1wand.png"; hud; w 4
  shot "s4-$1-wand.png"
  c select 9 >/dev/null; w 6; shot "s4-$1-nowand.png"
  cmd "item replace entity @s weapon.offhand with botania:twig_wand"; w 6; shot "s4-$1-offhand.png"
  cmd "item replace entity @s weapon.offhand with minecraft:air"; w 2
}
px(){ hud_px "tests/results/s4-$1-$2.png" "tests/results/s4-$1-${4:-nowand}.png" "$3"; } # NAME SHOT HEX [REF]

launch fresh
ingame_platform -2 -2 72 120 60 100
c options-set chatVisibility 2 >/dev/null  # chat would cover the HUD box; restored before the shutdown

# Lane coordinates (x z); every block stands at Y=100 unless noted.
CTX=52; CTZ=104
B1Z=8;  B1F=4; B1S2=2; B1S1=8; B1S3=5            # 4B1, 4B2, 4B5: flower, spreaders 2 and 4 away, one 1 away placed later
B3Z=16; B3F=4                                    # 4B3, 4B4: flower placed alone, spreaders at 7, 6, (5,4) and (4,3) away
B5Z=24; B5F=4; B5S=12; B5U=20; B5US=23           # 4B5: flower bound to a spreader 8 away by data; unbound flower
B7Z=32; B7S=4; B7P2=14; B7P1X=24; B7P1Z=35; B7P3X=44; B7P3Z=30; B7UY=$((Y + 5))  # 4B7
R1Z=48; R1S=10                                   # 4R1: spreader with pools west, south and below
R2Z=56                                           # 4R2: log, stairs, slab, redstone wire
R3Z=64; R3P=4                                    # 4R3: pool
HZ=72; HP=4; HS=12; HSP=16; HF=26; HFS=28; HU=36 # 4H*: pool, spreader -> pool, bound flower, unbound flower
GZ=88; GF=4; GS=8                                # 4B6: a flower saved the slice-3 way (age, no ticksExisted)

echo "== 4W1: items with jar names, no missing textures"
nocheck "4W1 no missing texture for the wand, twig or lexicon at load" "$(grep -i "missing texture" "$GAMELOG" | grep -iE 'twig|lexicon')" "botania"
for e in "twig_wand:Wand of the Forest" "livingwood_twig:Livingwood Twig"; do
  IFS=: read -r id name <<< "$e"
  cmd "clear @s"
  check "4W1 give botania:$id names it $name" "$(say "give @s botania:$id")" "$name"
done
LEXICON=0
cmd "clear @s"
r=$(say "give @s botania:lexicon")
if echo "$r" | grep -q '"success": *true'; then LEXICON=1; check "4L1 give botania:lexicon names it Lexica Botania" "$r" "Lexica Botania"
else skip "4L1 botania:lexicon is not in this build ($(echo "$r" | head -c 120))"; fi
cmd "clear @s"

echo "== 4W2, 4L1: crafting (crafting table at $CTX $CTZ, survival)"
put minecraft:crafting_table $CTX $CTZ
if [ -f data/botania/recipe/livingwood_twig.json ] && parsed=$(resolve_recipe data/botania/recipe/livingwood_twig.json); then
  read -r kind a b cells <<< "$parsed"
  read -r -a pairs <<< "$cells"
  if [ "$kind" = SHAPED ] || [ "$kind" = SHAPELESS ]; then craft_table_cells 4W2 "craft livingwood twigs from livingwood logs" "$a" "$b" "${pairs[@]}"
  else no "4W2 livingwood_twig recipe" "unexpected kind: $parsed"; fi
else no "4W2 livingwood_twig recipe" "data/botania/recipe/livingwood_twig.json missing or unresolvable"; fi
# " PS" / " SP" / "S  ": the first petal in slot order (101) is color1, the second (105) color2.
craft_table_cells 4W2 "craft a wand from a white and a red petal + 3 twigs" botania:twig_wand 1 \
  "101=botania:white_petal" "102=botania:livingwood_twig" "104=botania:livingwood_twig" "105=botania:red_petal" "106=botania:livingwood_twig"
same "4W2 the crafted wand's color1 is the first petal's (white = 0)" "$(wand_colour color1)" 0
same "4W2 the crafted wand's color2 is the second petal's (red = 14)" "$(wand_colour color2)" 14
craft_table_cells 4W2 "craft the mirrored shape (red first, then white)" botania:twig_wand 1 \
  "100=botania:livingwood_twig" "101=botania:red_petal" "103=botania:white_petal" "104=botania:livingwood_twig" "108=botania:livingwood_twig"
same "4W2 the mirrored wand's color1 is red (14)" "$(wand_colour color1)" 14
same "4W2 the mirrored wand's color2 is white (0)" "$(wand_colour color2)" 0
if [ "$LEXICON" = 1 ]; then
  craft_table_cells 4L1 "craft the Lexica from a sapling and a book" botania:lexicon 1 "100=minecraft:oak_sapling" "101=minecraft:book"
fi
cmd "gamemode creative"; cmd "clear @s"; w 2
skip "4X1 engine-blocked: a mod crafting kind has no recipe-book display at the pin (docs/issues/custom-crafting-recipe-book.md)"

# The wand every case below uses stays in hotbar slot 1; slot 2 holds the HUD wand, slot 9 stays empty.
cmd "item replace entity @s hotbar.0 with botania:twig_wand"
cmd "item replace entity @s hotbar.1 with botania:twig_wand"
c select 1 >/dev/null; w 3
same "4W3 a new wand is in bind mode (bindMode absent or true)" "$(wand_field bindMode | sed 's/^absent$/1/')" 1

echo "== building the lanes (spreaders aimed down or up, away from any receiver)"
put botania:mana_spreader $B1S1 $B1Z; put botania:mana_spreader $B1S2 $B1Z
put botania:endoflame $B1F $B1Z
put botania:endoflame $B3F $B3Z
baim $B1S1 $B1Z up; baim $B1S2 $B1Z up
for p in "11 $B3Z" "10 $B3Z" "9 20" "8 19"; do
  # shellcheck disable=SC2086
  { put botania:mana_spreader $p; baim $p up; }
done
put botania:endoflame $B5F $B5Z; put botania:mana_spreader $B5S $B5Z; baim $B5S $B5Z up
put botania:endoflame $B5U $B5Z; put botania:mana_spreader $B5US $B5Z; baim $B5US $B5Z up
put botania:mana_spreader $B7S $B7Z; baim $B7S $B7Z down
put botania:mana_pool $B7P2 $B7Z; put botania:mana_pool $B7P1X $B7P1Z; put botania:mana_pool $B7P3X $B7P3Z
cmd "setblock $B7S $B7UY $B7Z botania:mana_pool"
put botania:mana_spreader $R1S $R1Z; baim $R1S $R1Z down
put botania:mana_pool $((R1S - 3)) $R1Z; put botania:mana_pool $R1S $((R1Z + 3))
cmd "setblock $R1S $((Y - 1)) $R1Z botania:mana_pool"
put botania:mana_pool $R3P $R3Z
put botania:mana_pool $HP $HZ; put botania:mana_spreader $HS $HZ; put botania:mana_pool $HSP $HZ; baim $HS $HZ east
put botania:mana_spreader $HFS $HZ; baim $HFS $HZ up; put botania:endoflame $HF $HZ
put botania:endoflame $HU $HZ
w 5

echo "== 4B1, 4B2: a new flower binds once, on its first tick, to the nearest spreader within 6"
same "4B1 the flower bound to the nearer spreader (2 away, not 4)" "$(parse binding "$(info $B1F $B1Z)")" "$B1S2,$Y,$B1Z"
check "4B1 ticksExisted is saved under upstream's key" "$(block_nbt $B1F $B1Z ticksExisted)" '^[0-9]'
same "4B1 the slice-1 key age is no longer written" "$(block_nbt $B1F $B1Z age)" absent
same "4B1 a flower placed with no spreader within 6 is unbound" "$(parse binding "$(info $B3F $B3Z)")" none
put botania:mana_spreader $B1S3 $B1Z; baim $B1S3 $B1Z up; w 10
same "4B2 a spreader placed later, 1 block away, does not take the bound flower" "$(parse binding "$(info $B1F $B1Z)")" "$B1S2,$Y,$B1Z"
same "4B2 a spreader placed later does not bind the unbound flower either" "$(parse binding "$(info $B3F $B3Z)")" none

echo "== 4B5: a bound flower feeds only its binding; no range check on transfer; an unbound flower keeps its mana"
cmd "data merge block $B5F $Y $B5Z {binding:{X:$B5S,Y:$Y,Z:$B5Z}}"; w 2
same "4B5 setup: a binding written as data, 8 blocks away, reads back" "$(parse binding "$(info $B5F $B5Z)")" "$B5S,$Y,$B5Z"
same "4B5 setup: the unbound flower (its spreader came later) is unbound" "$(parse binding "$(info $B5U $B5Z)")" none
home
drop_at minecraft:coal $B1F $B1Z; drop_at minecraft:coal $B5F $B5Z; drop_at minecraft:coal $B5U $B5Z
w 120
IB=$(info $B1S2 $B1Z)
if isnum "$(parse mana "$IB")" && [ "$(parse mana "$IB")" -gt 100 ]; then ok "4B5 the bound spreader (2 away) collected the flower's mana ($(parse mana "$IB"))"
else no "4B5 the bound spreader collected the flower's mana" "$IB"; fi
same "4B5 the spreader 4 away got nothing" "$(mana $B1S1 $B1Z)" 0
same "4B5 the spreader 1 away (placed later) got nothing" "$(mana $B1S3 $B1Z)" 0
between "4B5 the bound flower holds at most 3 (it hands on every tick)" "$(mana $B1F $B1Z)" 0 3
m=$(mana $B5S $B5Z)
if isnum "$m" && [ "$m" -gt 100 ]; then ok "4B5 a binding 8 blocks away (beyond 6) still receives: no range check on transfer ($m)"
else no "4B5 a binding beyond 6 still receives" "spreader mana [$m]"; fi
m=$(mana $B5U $B5Z)
if isnum "$m" && [ "$m" -gt 100 ]; then ok "4B5 the unbound flower keeps its mana ($m)"; else no "4B5 the unbound flower keeps its mana" "flower mana [$m]"; fi
same "4B5 and the spreader 3 blocks from it got nothing" "$(mana $B5US $B5Z)" 0

echo "== 4B3, 4B4: bind mode, sneak-click the flower and then a spreader"
c select 1 >/dev/null; w 2
d0=$(heard_count botania:ding)
sneak_flower $B3F $B3Z
same "4B3 sneak-clicking the flower selects it (the wand's boundTile)" "$(bound_tile)" "$B3F,$Y,$B3Z"
d1=$(heard_count botania:ding)
if isnum "$d0" && isnum "$d1"; then between "4B3 selecting plays botania:ding" "$((d1 - d0))" 1 1; else no "4B3 selecting plays botania:ding" "heard [$d0] -> [$d1]"; fi
sneak_use 11 $Y $B3Z south
same "4B3 a spreader 7 blocks away is refused: the flower stays unbound" "$(parse binding "$(info $B3F $B3Z)")" none
same "4B3 and the selection is cleared" "$(bound_tile)" none
sneak_flower $B3F $B3Z; sneak_use 10 $Y $B3Z south
same "4B3 a spreader exactly 6 blocks away binds" "$(parse binding "$(info $B3F $B3Z)")" "10,$Y,$B3Z"
same "4B3 and the selection is cleared after the bind" "$(bound_tile)" none
sneak_flower $B3F $B3Z; sneak_use 9 $Y 20 south
same "4B3 a spreader at (5, 4) (distance squared 41 > 36) is refused: the binding stays" "$(parse binding "$(info $B3F $B3Z)")" "10,$Y,$B3Z"
same "4B3 and the selection is cleared" "$(bound_tile)" none
sneak_flower $B3F $B3Z; sneak_use 8 $Y 19 south
same "4B3 a spreader at (4, 3) (distance squared 25) binds" "$(parse binding "$(info $B3F $B3Z)")" "8,$Y,19"
sneak_flower $B3F $B3Z
same "4B4 setup: the flower is selected again" "$(bound_tile)" "$B3F,$Y,$B3Z"
sneak_flower $B3F $B3Z
same "4B4 sneak-clicking the selected flower again deselects it" "$(bound_tile)" none
same "4B4 and its binding is unchanged" "$(parse binding "$(info $B3F $B3Z)")" "8,$Y,19"

echo "== 4B7, 4X4: bind mode, sneak-click a spreader and then any block; the burst flies along the snapped axis"
bind_spreader(){ # pool|use TX TY TZ [FACE]: select the lane's spreader, then sneak-click the target
  local how=$1; shift
  sneak_use $B7S $Y $B7Z south
  same "4B7 setup: the spreader is selected" "$(bound_tile)" "$B7S,$Y,$B7Z"
  "sneak_$how" "$@"
}
rotation_saved(){ # LABEL READOUT: the readout's rotation is the saved rotationX/Y
  local bx by
  bx=$(block_nbt $B7S $B7Z rotationX); by=$(block_nbt $B7S $B7Z rotationY)
  if python3 -c 'import sys; a = [float(v) for v in sys.argv[1:5]]; sys.exit(0 if abs(a[0] - a[2]) < 0.01 and abs(a[1] - a[3]) < 0.01 else 1)' "$(rot_x "$2")" "$(rot_y "$2")" "$bx" "$by" 2>/dev/null; then
    ok "$1: the readout's rotation is the saved rotationX/Y ($bx, $by)"
  else no "$1: the readout's rotation is the saved rotationX/Y" "readout [$(parse rotation "$2")], saved [$bx, $by]"; fi
}
bind_spreader pool $B7P2 $Y $B7Z
I=$(info $B7S $B7Z); read -r ex ey <<< "$(aim_at $B7S $B7Z $B7P2 $Y $B7Z)"
angle_near "4B7 bound to a pool 10 blocks east: rotationX points at it" "$(rot_x "$I")" "$ex" 3
angle_near "4B7 and rotationY" "$(rot_y "$I")" "$ey" 3
same "4B7 its aim is east" "$(parse aim "$I")" "1,0,0"
same "4B7 its receiver is that pool" "$(parse receiver "$I")" "$B7P2,$Y,$B7Z"
rotation_saved "4B7 east" "$I"
bind_spreader pool $B7P1X $Y $B7P1Z
I=$(info $B7S $B7Z); read -r ex ey <<< "$(aim_at $B7S $B7Z $B7P1X $Y $B7P1Z)"
angle_near "4B7 bound to a pool 20 east and 3 south (no range limit): rotationX points at it" "$(rot_x "$I")" "$ex" 3
angle_near "4B7 and rotationY" "$(rot_y "$I")" "$ey" 3
rotation_saved "4B7 off-axis" "$I"
same "4X4 the off-axis aim snaps to east" "$(parse aim "$I")" "1,0,0"
same "4X4 so the traced receiver is the pool on the east axis, not the off-axis target" "$(parse receiver "$I")" "$B7P2,$Y,$B7Z"
home; bmana $B7S $B7Z 160; w 80
same "4X4 the burst flew along the east axis into the on-axis pool" "$(mana $B7P2 $B7Z)" 160
same "4B7 the off-axis target got nothing (the burst does not fly at a free angle)" "$(mana $B7P1X $B7P1Z)" 0
bind_spreader pool $B7P3X $Y $B7P3Z
I=$(info $B7S $B7Z); read -r ex ey <<< "$(aim_at $B7S $B7Z $B7P3X $Y $B7P3Z)"
angle_near "4B7 bound to a pool 40 blocks away: rotationX points at it" "$(rot_x "$I")" "$ex" 3
same "4B7 and the aim snaps east" "$(parse aim "$I")" "1,0,0"
bind_spreader use $B7S $B7UY $B7Z down
I=$(info $B7S $B7Z)
angle_near "4B7 bound to a pool 5 blocks straight above: rotationY is up (90)" "$(rot_y "$I")" 90 3
same "4B7 its aim is up" "$(parse aim "$I")" "0,1,0"
same "4B7 its receiver is the pool above" "$(parse receiver "$I")" "$B7S,$B7UY,$B7Z"
rotation_saved "4B7 up" "$I"
home; bmana $B7S $B7Z 160; w 40
same "4B7 the burst flew up into the pool above" "$(say "botania info $B7S $B7UY $B7Z" | grep -oE '[0-9]+/1000000' | cut -d/ -f1)" 160

echo "== 4W3: sneak-use in the air flips bind <-> function mode, with a ding"
c select 1 >/dev/null; w 2
ptp 60.5 $Y 100.5; w 3
c look 0 30 >/dev/null; w 6; shot s4-4w1-wand-bind.png
d0=$(heard_count botania:ding)
sneak_air
same "4W3 sneak-use in the air: function mode (bindMode false)" "$(wand_field bindMode)" 0
d1=$(heard_count botania:ding)
if isnum "$d0" && isnum "$d1"; then between "4W3 the flip plays botania:ding" "$((d1 - d0))" 1 1; else no "4W3 the flip plays botania:ding" "heard [$d0] -> [$d1]"; fi
c look 0 30 >/dev/null; c select 9 >/dev/null; w 4; c select 1 >/dev/null; w 6; shot s4-4w3-name-function.png
w 40; shot s4-4w1-wand-function.png
sneak_air
same "4W3 a second flip: bind mode again" "$(wand_field bindMode | sed 's/^absent$/1/')" 1
c look 0 30 >/dev/null; c select 9 >/dev/null; w 4; c select 1 >/dev/null; w 6; shot s4-4w3-name-bind.png
skip "4W1 visual: the bind layer shows in bind mode (tests/results/s4-4w1-wand-bind.png vs s4-4w1-wand-function.png)"
skip "4W3 visual: the name shows the mode (tests/results/s4-4w3-name-bind.png, s4-4w3-name-function.png)"
sneak_air
same "4W3 setup: function mode for 4R1" "$(wand_field bindMode)" 0

echo "== 4R1, 4X4: function mode, sneak-click a point on a spreader face; it then fires into the block, away from that face"
# rotationY is -(hit y - 0.5) * 180 and the shape is inset 2 px, so the sides are clicked at y .5 and the top at .875.
for fc in "east -1,0,0 360 0 $((R1S - 3)) $Y $R1Z $R1S.875 $Y.5 $R1Z.5" "north 0,0,1 90 0 $R1S $Y $((R1Z + 3)) $R1S.5 $Y.5 $R1Z.125" \
          "up 0,-1,0 - -67.5 $R1S $((Y - 1)) $R1Z $R1S.5 $Y.875 $R1Z.5"; do
  read -r face vec wx wy px py pz hx hy hz <<< "$fc"
  face_stand $R1S $Y $R1Z "$face"; sneak_at $R1S $Y $R1Z "$hx" "$hy" "$hz"
  I=$(info $R1S $R1Z)
  same "4R1 the $face face: aim $vec" "$(parse aim "$I")" "$vec"
  [ "$wx" = - ] || angle_near "4R1 the $face face: rotationX" "$(rot_x "$I")" "$wx" 1
  angle_near "4R1 the $face face: rotationY" "$(rot_y "$I")" "$wy" 1
  same "4R1 the $face face: its receiver is the pool opposite" "$(parse receiver "$I")" "$px,$py,$pz"
  sx=$(block_nbt $R1S $R1Z rotationX)
  same "4R1 the $face face: rotationX is saved as the readout shows" "$(python3 -c 'import sys; print(round(float(sys.argv[1]), 2))' "$sx" 2>/dev/null)" "$(python3 -c 'import sys; print(round(float(sys.argv[1]), 2))' "$(rot_x "$I")" 2>/dev/null)"
  home; bmana $R1S $R1Z 160; w 30
  same "4X4 the burst flew away from the $face face into the pool opposite" "$(say "botania info $px $py $pz" | grep -oE '[0-9]+/1000000' | cut -d/ -f1)" 160
done

echo "== 4R2: sneak-click rotates other blocks, not #botania:unwandable ones"
cmd "setblock 4 $Y $R2Z minecraft:oak_log[axis=y]"
cmd "setblock 8 $Y $R2Z minecraft:oak_stairs[facing=north]"
cmd "setblock 12 $Y $R2Z minecraft:oak_slab[type=bottom]"
cmd "setblock 16 $Y $R2Z minecraft:redstone_wire"; w 3
wire0=$(block_state 16 $Y $R2Z)
sneak_use 4 $Y $R2Z up
check "4R2 an oak log's axis cycles y -> z" "$(block_state 4 $Y $R2Z)" "axis=z"
face_stand 8 $Y $R2Z south; sneak_at 8 $Y $R2Z 8.5 $((Y + 1)).0 $R2Z.25
check "4R2 stairs turn north -> south (upstream rotateFacingDirection)" "$(block_state 8 $Y $R2Z)" "facing=south"
face_stand 12 $Y $R2Z south; sneak_at 12 $Y $R2Z 12.5 $Y.25 $((R2Z + 1)).0
check "4R2 a bottom slab flips to top on a side-face click" "$(block_state 12 $Y $R2Z)" "type=top"
face_stand 16 $Y $R2Z south; sneak_at 16 $Y $R2Z 16.5 $Y.05 $R2Z.5
same "4R2 redstone wire (#botania:unwandable) is not turned" "$(block_state 16 $Y $R2Z)" "$wire0"

echo "== 4R3: sneak-click a pool toggles outputting"
same "4R3 a new pool is not outputting" "$(parse outputting "$(info $R3P $R3Z)")" false
sneak_pool $R3P $Y $R3Z
same "4R3 sneak-click: outputting true" "$(parse outputting "$(info $R3P $R3Z)")" true
check "4R3 outputting is saved under upstream's key" "$(block_nbt $R3P $R3Z outputting)" '^\(1\|true\)'
sneak_pool $R3P $Y $R3Z
same "4R3 sneak-click again: outputting false" "$(parse outputting "$(info $R3P $R3Z)")" false
face_stand $R3P $Y $R3Z south; c look-at $R3P.5 $Y.15 $((R3Z + 1)).0 >/dev/null; w 2; c mouse right click >/dev/null; w 4
same "4R3 a plain (not sneaking) wand click does not toggle it" "$(parse outputting "$(info $R3P $R3Z)")" false
sneak_pool $R3P $Y $R3Z
same "4R3 setup for phase 2: outputting true" "$(parse outputting "$(info $R3P $R3Z)")" true

echo "== 4H1-4H4: the wand HUD (HUD-coloured pixels in the box under the crosshair, against the same view without a wand)"
bmana $HP $HZ 500000; bmana $HS $HZ 500; w 10
same "4H3 setup: the HUD lane's bound flower is bound to its spreader" "$(parse binding "$(info $HF $HZ)")" "$HFS,$Y,$HZ"
hud_shots pool $HP $Y $HZ
for s in wand offhand; do
  n=$(px pool $s 0095FF); if isnum "$n" && [ "$n" -gt 60 ]; then ok "4H1 wand ($s): the pool HUD draws in 0x0095FF ($n px)"; else no "4H1 wand ($s): the pool HUD draws in 0x0095FF" "$n px"; fi
done
POOL_HALF=$(px pool wand 0095FF)
n=$(px pool nowand 0095FF base); between "4H4 no wand: no pool HUD" "$n" 0 10
n=$(px pool f1wand 0095FF base); between "4H4 F1 hides the HUD even with a wand" "$n" 0 10
hud_shots spreader $HS $Y $HZ
n=$(px spreader wand 00FF00); if isnum "$n" && [ "$n" -gt 30 ]; then ok "4H2 the spreader HUD draws in 0x00FF00 ($n px)"; else no "4H2 the spreader HUD draws in 0x00FF00" "$n px"; fi
n=$(px spreader nowand 00FF00 base); between "4H2 and not without a wand" "$n" 0 10
skip "4H2 visual: the receiver's icon and name (tests/results/s4-spreader-wand.png)"
hud_shots flower-bound $HF $Y $HZ flower
n=$(px flower-bound wand 785000); if isnum "$n" && [ "$n" -gt 30 ]; then ok "4H3 the endoflame HUD draws in 0x785000 ($n px)"; else no "4H3 the endoflame HUD draws in 0x785000" "$n px"; fi
n=$(px flower-bound wand 0BD20D); if isnum "$n" && [ "$n" -gt 4 ]; then ok "4H3 a bound flower shows the green check ($n px)"; else no "4H3 a bound flower shows the green check" "$n px"; fi
hud_shots flower-unbound $HU $Y $HZ flower
n=$(px flower-unbound wand D2080D); if isnum "$n" && [ "$n" -gt 4 ]; then ok "4H3 an unbound flower shows the red cross ($n px)"; else no "4H3 an unbound flower shows the red cross" "$n px"; fi
n=$(px flower-unbound wand 0BD20D); between "4H3 and no green check" "$n" 0 3
skip "4H3 visual: the bar of 300 and the spreader icon (tests/results/s4-flower-bound-wand.png)"
bmana $HP $HZ 1000000; w 20
ptp "$HP.5" $Y "$((HZ + 3)).5"; w 3; c look-at block $HP $Y $HZ >/dev/null; c select 2 >/dev/null; w 6; shot s4-pool-full.png
n=$(hud_px tests/results/s4-pool-full.png tests/results/s4-pool-nowand.png 0095FF)
if isnum "$n" && isnum "$POOL_HALF" && [ "$n" -gt "$POOL_HALF" ]; then ok "4H4 the bar grows with the mana (50%: $POOL_HALF px, 100%: $n px)"
else no "4H4 the bar grows with the mana" "50%: [$POOL_HALF] px, 100%: [$n] px"; fi
bmana $HP $HZ 500000; c select 1 >/dev/null

echo "== 4L1, 4L2, 4X2, 4X3: the Lexica"
if [ "$LEXICON" = 1 ]; then
  nocheck "4X2 no GuideME or Patchouli in the game log" "$(grep -iE 'guideme|patchouli' "$GAMELOG")" "."
  cmd "item replace entity @s hotbar.2 with botania:lexicon"; c select 3 >/dev/null; w 3
  home; c look 0 0 >/dev/null; w 2
  h0=$(heard_count botania:lexicon_open)
  c use-item >/dev/null; w 10
  scr=$(c screen | python3 -c 'import json, sys; print(json.load(sys.stdin).get("screen"))' 2>/dev/null)
  if [ -n "$scr" ] && [ "$scr" != playing ] && [ "$scr" != None ]; then ok "4L1 using the Lexica opens a screen ($scr)"; else no "4L1 using the Lexica opens a screen" "screen [$scr]"; fi
  h1=$(heard_count botania:lexicon_open)
  if isnum "$h0" && isnum "$h1"; then between "4L1 opening plays botania:lexicon_open" "$((h1 - h0))" 1 1; else no "4L1 opening plays botania:lexicon_open" "heard [$h0] -> [$h1]"; fi
  ok "4X2 the book opened with no GuideME installed (a built-in screen)"
  shot s4-4l1-landing.png
  echo "  4L2 ui: $(c ui | head -c 600)"
  skip "4L2 visual: the landing page and the shipped entries' jar text (tests/results/s4-4l1-landing.png)"
  skip "4X3 visual: entries open in a world with no Botania advancements (tests/results/s4-4l1-landing.png)"
  c key esc tap >/dev/null; w 6
  same "4L1 Escape closes the book" "$(c screen | python3 -c 'import json, sys; print(json.load(sys.stdin).get("screen"))' 2>/dev/null)" playing
  cmd "item replace entity @s hotbar.2 with minecraft:air"
else
  skip "4L2 the Lexica is not in this build"
  skip "4X2 the Lexica is not in this build"
  skip "4X3 the Lexica is not in this build"
fi
c select 1 >/dev/null

echo "== left for phase 2"
put botania:mana_spreader $GS $GZ; baim $GS $GZ up
cmd "tick freeze"; sleep 1
# A slice-1/2/3 endoflame: `age` saved, no `ticksExisted`, no `binding` (s4.md §3, scenario N).
cmd "setblock $GF $Y $GZ botania:endoflame{mana:0,burnTime:0,age:7}"; sleep 1
cmd "data remove block $GF $Y $GZ ticksExisted"; cmd "data remove block $GF $Y $GZ binding"; sleep 1
same "4B6 setup: the old-format flower has no ticksExisted" "$(block_nbt $GF $GZ ticksExisted)" absent
same "4B6 setup: and no binding before its first tick" "$(parse binding "$(info $GF $GZ)")" none
B3_TICKS=$(block_nbt $B3F $B3Z ticksExisted)
R1_ROT=$(parse rotation "$(info $R1S $R1Z)")
echo "  B3 flower ticksExisted $B3_TICKS; R1 spreader rotation $R1_ROT"
save_and_relaunch
cmd "tick unfreeze"; w 5
c options-set chatVisibility 2 >/dev/null
same "4B6 the wand binding survived the restart" "$(parse binding "$(info $B3F $B3Z)")" "8,$Y,19"
same "4B6 the first-tick binding survived the restart" "$(parse binding "$(info $B1F $B1Z)")" "$B1S2,$Y,$B1Z"
t2=$(block_nbt $B3F $B3Z ticksExisted)
if isnum "$B3_TICKS" && isnum "$t2"; then between "4B6 ticksExisted survived the restart ($B3_TICKS -> $t2)" "$t2" "$B3_TICKS" "$((B3_TICKS + 40))"
else no "4B6 ticksExisted survived the restart" "before [$B3_TICKS] after [$t2]"; fi
same "4B6 an old-format flower binds on its first tick after the upgrade to the spreader 4 away" "$(parse binding "$(info $GF $GZ)")" "$GS,$Y,$GZ"
same "4R3 outputting survived the restart" "$(parse outputting "$(info $R3P $R3Z)")" true
if [ -n "$R1_ROT" ]; then same "4R1 the face-click rotation survived the restart" "$(parse rotation "$(info $R1S $R1Z)")" "$R1_ROT"
else no "4R1 the face-click rotation survived the restart" "no rotation read before the save"; fi
ptp "$HP.5" $Y "$((HZ + 3)).5"; w 3; c look-at block $HP $Y $HZ >/dev/null; c select 2 >/dev/null; w 10; shot s4-pool-reload.png
n=$(hud_px tests/results/s4-pool-reload.png tests/results/s4-pool-nowand.png 0095FF)
if isnum "$n" && [ "$n" -gt 60 ]; then ok "4H4 the pool HUD draws again after the restart ($n px)"; else no "4H4 the pool HUD draws again after the restart" "$n px"; fi
c select 1 >/dev/null
c options-set chatVisibility 0 >/dev/null
shutdown

echo "== 4B6: a world saved by slice 3 still runs its loop (copy of $S3_WORLD)"
if [ -f "$S3_WORLD/level.dat" ]; then
  WORLD=BotaniaIngameS4From3
  rm -rf "${GAME_DIR:?}/saves/${WORLD:?}"; mkdir -p "$GAME_DIR/saves"
  cp -r "$S3_WORLD" "$GAME_DIR/saves/$WORLD"; rm -f "$GAME_DIR/saves/$WORLD/session.lock"
  launch again
  cmd "gamemode creative"; cmd "tick unfreeze"
  # tests/ingame-s3.sh's survival loop: endoflame (12, 24), spreader (14, 24) aimed east, pool (16, 24).
  ptp 14.5 $Y 30.5; w 20
  I3=$(info 12 24); echo "  slice-3 flower after the load: $I3"
  if echo "$I3" | grep -q Endoflame && echo "$(info 14 24)$(info 16 24)" | grep -q "Mana Pool"; then
    same "4B6 the slice-3 flower bound itself to its spreader on its first tick" "$(parse binding "$I3")" "14,$Y,24"
    same "4B6 its saved form now has ticksExisted" "$(block_nbt 12 24 ticksExisted | grep -cE '^[0-9]+$')" 1
    p0=$(mana 16 24)
    drop_at minecraft:coal 12 24; long_wait 900
    p1=$(mana 16 24)
    if isnum "$p0" && isnum "$p1" && [ $((p1 - p0)) -ge 960 ]; then ok "4B6 one coal in the slice-3 world's loop reaches its pool ($p0 -> $p1)"
    else no "4B6 one coal in the slice-3 world's loop reaches its pool" "pool [$p0] -> [$p1]"; fi
  else no "4B6 the slice-3 world's survival loop is where tests/ingame-s3.sh built it" "$I3"; fi
  shutdown
else
  skip "4B6 slice-3 world: none at $S3_WORLD (run tests/ingame-s3.sh on a slice-3 build, or set S3_WORLD)"
fi

ingame_finish
