#!/bin/bash
# Botania slice 1 in game (the Horizon e2e plus give/place/reload); lanes, row ids and environment: tests/README.md.
# shellcheck source=tests/lib/ingame-common.sh
source "$(dirname "$0")/lib/ingame-common.sh"
ingame_init 1
home(){ c tp "36.5" $Y "56.5" >/dev/null; w 4; }

launch fresh
ingame_platform -2 -2 40 110 36 56
nocheck "C4 no missing texture for botania: at load (log only; the look of the blocks is not observable here)" "$(grep -i "missing texture" "$GAMELOG" | grep botania)" "botania"

# Lane coordinates (x z); every block stands at Y=100.
AFX=4; AZ=8; ASX=6; APX=8            # A: flower, spreader, pool 2 blocks apart, spreader aims east
BSX=4; BPX=6; BZ=16                  # B: spreader, pool 2 blocks east
CSX=4; CPX=17; CZ=24                 # C: spreader, pool 13 blocks east
DFX=4; DPX=6; DZ=32                  # D: flower and pool, no spreader within 6
R6F=4; R6S=10; R6Z=40                # R6: flower with a spreader exactly 6 blocks east
R7F=4; R7S=11; R7Z=48                # R7: flower with a spreader 7 blocks east
EZ=56                                # E: placed spreaders at x 4 8 12 16 20 24
QX=24; QZ=64; Q2Z=72                 # Q, Q2: flowers for the fuel rules
GX=4; GZ=80                          # G: flower for phase 2
HX=36; HZ=88; HPX=30; HPZ=96         # H: spreader with no receiver within 20 blocks on any axis, a lone pool off its axes
IX=4; IPX=17; IZ=96                  # I: spreader and a pool 13 blocks east
SZ=104                               # S: the three blocks placed by the player, then broken

echo "== C1-C3, C9: the 3 items given (names from the lang)"
ITEMS=("endoflame:Endoflame:C1" "mana_spreader:Mana Spreader:C2" "mana_pool:Mana Pool:C3")
for e in "${ITEMS[@]}"; do
  IFS=: read -r id name row <<< "$e"
  cmd "clear @s"; r=$(say "give @s botania:$id"); w 2
  if echo "$r" | grep -q '"success": *true' && c inventory | grep -q "\"botania:$id\""; then ok "$row give botania:$id"; else no "$row give botania:$id" "$r"; fi
  check "C9 the give feedback names it $name" "$r" "$name"
done
cmd "clear @s"

echo "== C1-C3, C6: the 3 blocks placed by the player (standing south of each), the flower survives on dirt"
x=4
for e in "${ITEMS[@]}"; do
  IFS=: read -r id _ row <<< "$e"
  hand "botania:$id"; c tp "$x.5" $Y "$((SZ + 3)).5" >/dev/null; w 3; c look-at block "$x" 99 "$SZ" >/dev/null; w 3
  r=$(c place "$x" $Y "$SZ"); w 2
  check "$row place botania:$id" "$(c block "$x" $Y "$SZ")" "\"botania:$id"
  if [ "$id" = endoflame ]; then w 20; check "C6 the endoflame is still standing on dirt 20 ticks on (flower soil)" "$(c block "$x" $Y "$SZ")" '"botania:endoflame'; fi
  x=$((x + 4))
done
cmd "clear @s"

echo "== C5: each block drops itself (setblock ... destroy, the player 14 blocks away)"
c tp 24.5 $Y "$((SZ + 4)).5" >/dev/null; w 6
x=4
for e in "${ITEMS[@]}"; do
  IFS=: read -r id _ _ <<< "$e"
  cmd "kill @e[type=minecraft:item]"; w 2
  cmd "setblock $x $Y $SZ minecraft:air destroy"; w 15
  same "C5 breaking botania:$id drops one botania:$id" "$(dropped "botania:$id" 32)" 1
  x=$((x + 4))
done
cmd "kill @e[type=minecraft:item]"
skip "C6 no collision (sunrise-ctl cannot read a block's collision shape)"
skip "C7 spreader box shape, hardness 2, wood sound, axe (shapes, sounds and mining speed are not observable through sunrise-ctl)"

echo "== C8: the pool needs a tool to drop (survival: bare hand, then an iron pickaxe)"
tool_break(){ # prints the drops list of `break` at the pool, `missing` if the reply has none
  c tp 12.5 $Y "$((SZ + 3)).5" >/dev/null; w 4
  c break 12 $Y "$SZ" --timeout 40 | python3 -c '
import json, sys
d = json.load(sys.stdin)
print(json.dumps(d.get("drops", "missing")))' 2>/dev/null || echo missing
}
cmd "gamemode survival"; cmd "clear @s"; w 3
put botania:mana_pool 12 "$SZ"
bare=$(tool_break)
if [ "$bare" = missing ]; then skip "C8 pool needs a tool: sunrise-ctl break gave no drops list ($bare)"; else nocheck "C8 bare hand: the pool drops nothing" "$bare" "mana_pool"; fi
c give minecraft:iron_pickaxe 1 >/dev/null; w 2; c select minecraft:iron_pickaxe >/dev/null
put botania:mana_pool 12 "$SZ"
tooled=$(tool_break)
if [ "$tooled" = missing ]; then skip "C8 pool with a pickaxe: sunrise-ctl break gave no drops list"; else check "C8 iron pickaxe: the pool drops itself" "$tooled" "mana_pool"; fi
cmd "gamemode creative"; cmd "clear @s"; cmd "kill @e[type=minecraft:item]"; w 3

echo "== building the lanes"
# Spreaders before flowers: a flower binds once, on its first tick, to the nearest spreader within 6 (s4.md §1.4).
put botania:mana_spreader $ASX $AZ; put botania:mana_pool $APX $AZ; put botania:endoflame $AFX $AZ
put botania:mana_spreader $BSX $BZ; put botania:mana_pool $BPX $BZ
put botania:mana_spreader $CSX $CZ; put botania:mana_pool $CPX $CZ
put botania:endoflame $DFX $DZ;   put botania:mana_pool $DPX $DZ
put botania:mana_spreader $R6S $R6Z; put botania:endoflame $R6F $R6Z
put botania:mana_spreader $R7S $R7Z; put botania:endoflame $R7F $R7Z
put botania:endoflame $QX $QZ;    put botania:endoflame $QX $Q2Z
put botania:endoflame $GX $GZ
put botania:mana_spreader $HX $HZ; put botania:mana_pool $HPX $HPZ
put botania:mana_spreader $IX $IZ; put botania:mana_pool $IPX $IZ
for s in "$ASX $AZ" "$BSX $BZ" "$CSX $CZ" "$R6S $R6Z" "$R7S $R7Z" "$IX $IZ"; do
  # shellcheck disable=SC2086
  baim $s east
done
w 5

echo "== capacities as the blocks report them (E6, S1, P1), nothing in them yet (E1)"
I=$(info $AFX $AZ);  same "E6 the endoflame's capacity" "$(parse cap "$I")" 300
I=$(info $ASX $AZ);  same "S1 the spreader's capacity" "$(parse cap "$I")" 1000
same "H2 /botania aim east reads back as aim 1,0,0 (lane A's spreader)" "$(parse aim "$I")" "1,0,0"
I=$(info $APX $AZ);  same "P1 the pool's capacity" "$(parse cap "$I")" 1000000
same "E1 a new flower holds no mana" "$(mana $QX $QZ)" 0
same "E9 lane A's flower bound itself to its spreader 2 blocks away on its first tick" "$(parse binding "$(info $AFX $AZ)")" "$ASX,$Y,$AZ"
same "E9 lane R6's flower bound itself to the spreader exactly 6 blocks away" "$(parse binding "$(info $R6F $R6Z)")" "$R6S,$Y,$R6Z"
same "E9 lane R7's flower, with its only spreader 7 blocks away, is unbound" "$(parse binding "$(info $R7F $R7Z)")" none
same "E9 lane D's flower, with no spreader, is unbound" "$(parse binding "$(info $DFX $DZ)")" none
same "E1 a new flower is not burning" "$(burn $QX $QZ)" 0

echo "== E1: 100 ticks with no fuel, nothing anywhere"
w 100
same "E1 an unfuelled flower still holds 0 mana" "$(mana $QX $QZ)" 0
same "E1 an unfuelled flower is not burning" "$(burn $QX $QZ)" 0
same "E1 a pool beside an unfuelled lane still holds 0" "$(mana $APX $AZ)" 0

A_SAMPLES=""
sample_a(){ A_SAMPLES="$A_SAMPLES $(mana $APX $AZ)"; }

echo "== the burn: one coal into each of the lanes A, D, R6, R7 together"
home
tA0=$(now $AFX $AZ)
drop_at minecraft:coal $AFX $AZ; drop_at minecraft:coal $DFX $DZ; drop_at minecraft:coal $R6F $R6Z; drop_at minecraft:coal $R7F $R7Z
w 2
IA=$(info $AFX $AZ); b1=$(parse burn "$IA"); t1=$(parse t "$IA"); [ -n "$t1" ] || t1=$(now $AFX $AZ)
ID=$(info $DFX $DZ); dm1=$(parse mana "$ID"); dt1=$(parse t "$ID")
if isnum "$b1" && isnum "$t1" && isnum "$tA0"; then
  span=$((t1 - tA0))
  echo "  E4 measured: $b1 burn ticks left $span ticks after the drop (so 800 expected in $b1..$((b1 + span)))"
  if [ "$b1" -le 802 ] && [ $((b1 + span)) -ge 798 ]; then ok "E4 one coal burns 800 ticks: $b1 left, $span ticks after the drop, window $b1..$((b1 + span))"
  else no "E4 one coal burns 800 ticks" "$b1 left, $span ticks after the drop: $IA"; fi
else no "E4 one coal burns 800 ticks" "unreadable: burn=[$b1] t=[$t1] t0=[$tA0] from: $IA"; fi
w 20
IA2=$(info $AFX $AZ); b2=$(parse burn "$IA2"); t2=$(parse t "$IA2")
if isnum "$b1" && isnum "$b2" && isnum "$t1" && isnum "$t2"; then
  between "E4 burn falls one a tick (burn $b1 -> $b2 over $((t2 - t1)) ticks)" "$((b1 - b2))" "$((t2 - t1 - 2))" "$((t2 - t1 + 2))"
else no "E4 burn falls one a tick" "unreadable: $IA / $IA2"; fi
ID2=$(info $DFX $DZ); dm2=$(parse mana "$ID2"); dt2=$(parse t "$ID2")
if isnum "$dm1" && isnum "$dm2" && isnum "$dt1" && isnum "$dt2"; then
  # 3 mana every 2nd tick: 2*dm == 3*dt up to one add either side
  between "E5 3 mana every 2nd tick while burning (lane D, no spreader: $dm1 -> $dm2 over $((dt2 - dt1)) ticks, so 2*gain)" "$((2 * (dm2 - dm1)))" "$((3 * (dt2 - dt1) - 6))" "$((3 * (dt2 - dt1) + 6))"
else no "E5 3 mana every 2nd tick while burning" "unreadable: $ID / $ID2"; fi
stand $AFX $AZ
same "E4 / E8 the only coal is taken whole: the last item of a stack is removed from the ground" "$(dropped minecraft:coal 6)" 0

echo "== S2 lane B: a burst 2 blocks away hands the pool exactly 160"
bmana $BSX $BZ 160; w 30
same "S2 the pool 2 blocks away got exactly 160" "$(mana $BPX $BZ)" 160
same "S2 the spreader gave 160 and kept nothing" "$(mana $BSX $BZ)" 0
sample_a
echo "== S4 lane B: below 160 nothing fires; a full pool takes nothing; the burst goes once the pool has room"
bmana $BSX $BZ 159; w 30
same "S4 159 stored: no burst (spreader keeps 159)" "$(mana $BSX $BZ)" 159
same "S4 159 stored: the pool is unchanged" "$(mana $BPX $BZ)" 160
bmana $BPX $BZ 2000000
same "P1 a pool set past its capacity clamps to 1000000" "$(mana $BPX $BZ)" 1000000
bmana $BSX $BZ 160; w 30
same "S4 a full pool is no receiver: the spreader keeps its 160" "$(mana $BSX $BZ)" 160
same "S4 a full pool stays at 1000000" "$(mana $BPX $BZ)" 1000000
bmana $BPX $BZ 0; w 30
same "S4 once the pool has room the burst goes (spreader empty)" "$(mana $BSX $BZ)" 0
same "S4 and the pool got it" "$(mana $BPX $BZ)" 160
sample_a

echo "== S6 lane B: receiver is the first receiver the traced burst reaches; walls stop it"
same "S6 lane B's traced receiver is the pool 2 blocks east" "$(parse receiver "$(info $BSX $BZ)")" "$BPX,$Y,$BZ"
cmd "setblock $((BSX + 1)) $Y $BZ minecraft:stone"; w 3
same "S6 a stone wall in the path clears the traced receiver" "$(parse receiver "$(info $BSX $BZ)")" none
bmana $BSX $BZ 160; w 20
same "S6 with a wall in the way, the spreader does not fire" "$(mana $BSX $BZ)" 160
same "S6 and the pool behind the wall is unchanged" "$(mana $BPX $BZ)" 160
cmd "setblock $((BSX + 1)) $Y $BZ minecraft:air"; w 30
same "S6 removing the wall restores the traced receiver" "$(parse receiver "$(info $BSX $BZ)")" "$BPX,$Y,$BZ"
same "S6 and the burst fires and lands" "$(mana $BPX $BZ)" 320
same "S6 leaving the spreader empty" "$(mana $BSX $BZ)" 0
sample_a

echo "== S3 lane C: a burst 13 blocks away arrives with 148 (burst tick 63, -4/t on ticks 60-62)"
same "S6 lane C's traced receiver is the pool 13 blocks east" "$(parse receiver "$(info $CSX $CZ)")" "$CPX,$Y,$CZ"
bmana $CSX $CZ 160; w 90
same "S3 the pool 13 blocks away got 148" "$(mana $CPX $CZ)" 148
same "S3 the spreader is empty" "$(mana $CSX $CZ)" 0
sample_a
echo "== S4 lane C: one burst in flight at a time"
bmana $CSX $CZ 1000; w 3
IC=$(info $CSX $CZ)
same "S4 a full spreader fired one burst (1000 - 160)" "$(parse mana "$IC")" 840
same "S4 and that burst is in flight" "$(parse flight "$IC")" true
w 30
same "S4 30 ticks on, still one burst out: no second one fired" "$(mana $CSX $CZ)" 840
w 50
same "S4 after the first lands the pool holds 2 x 148" "$(mana $CPX $CZ)" 296
same "S4 and the second burst has gone out (680 left)" "$(mana $CSX $CZ)" 680
bmana $CSX $CZ 0
sample_a

echo "== E6 / P2 / E9: lanes D, R6, R7 while the coal burns"
ID=$(info $DFX $DZ)
same "E6 with no spreader the flower fills to 300 and stops" "$(parse mana "$ID")" 300
if isnum "$(parse burn "$ID")" && [ "$(parse burn "$ID")" -gt 0 ]; then ok "E6 and it is still burning (burn $(parse burn "$ID"))"; else no "E6 and it is still burning" "$ID"; fi
same "P2 the pool beside it, with no spreader, stays 0" "$(mana $DPX $DZ)" 0
IR6=$(info $R6F $R6Z); IS6=$(info $R6S $R6Z)
between "E9 the flower hands its mana to a spreader exactly 6 blocks away (flower holds)" "$(parse mana "$IR6")" 0 3
if isnum "$(parse mana "$IS6")" && [ "$(parse mana "$IS6")" -gt 100 ]; then ok "E9 the spreader 6 blocks away collected mana ($(parse mana "$IS6"))"; else no "E9 the spreader 6 blocks away collected mana" "$IS6"; fi
IR7=$(info $R7F $R7Z); IS7=$(info $R7S $R7Z)
same "E9 a spreader 7 blocks away is out of range: the flower fills to 300" "$(parse mana "$IR7")" 300
same "E9 and the spreader 7 blocks away got nothing" "$(parse mana "$IS7")" 0
sample_a

echo "== E7, E2, E3 lane Q: what the flower will not take"
stand $QX $QZ
drop_at minecraft:lava_bucket $QX $QZ; drop_at botania:mana_spreader $QX $QZ; drop_at minecraft:dirt $QX $QZ
w 40
IQ=$(info $QX $QZ)
same "E7 lava bucket, spreader item and dirt: nothing burns" "$(parse burn "$IQ")" 0
same "E7 and no mana" "$(parse mana "$IQ")" 0
same "E7 the lava bucket (a crafting remainder) is refused: it stays on the ground" "$(dropped minecraft:lava_bucket 8)" 1
same "E7 the spreader item is refused: it stays on the ground" "$(dropped botania:mana_spreader 8)" 1
same "E2 the dirt is not consumed" "$(dropped minecraft:dirt 8)" 1
drop_at minecraft:coal $QX $QZ 5; w 40
same "E3 coal 5 blocks away, outside the 7x7x7 box, is ignored: nothing burns" "$(burn $QX $QZ)" 0
same "E3 and it is still on the ground" "$(dropped minecraft:coal 9)" 1
drop_at minecraft:coal $QX $QZ 3; w 6
b=$(burn $QX $QZ); if isnum "$b" && [ "$b" -gt 0 ]; then ok "E3 coal on the box's edge (3 blocks away) is taken: burning ($b)"; else no "E3 coal on the box's edge (3 blocks away) is taken" "burn=[$b]"; fi
same "E3/E8 the coal that was taken is gone, only the far one is left" "$(dropped minecraft:coal 9)" 1
sample_a

echo "== E8 lane Q2: a stack of 3 shrinks by one"
stand $QX $Q2Z
drop_at minecraft:coal $QX $Q2Z 0 3; w 6
b=$(burn $QX $Q2Z); if isnum "$b" && [ "$b" -gt 0 ]; then ok "E8 the flower took coal from a stack of 3 (burn $b)"; else no "E8 the flower took coal from a stack of 3" "burn=[$b]"; fi
same "E8 the stack shrank by exactly one" "$(dropped minecraft:coal 6)" 2

echo "== H1: /botania info on the console, as the player, and on a block that is no mana block"
home
I=$(say "botania info $ASX $Y $AZ")
check "H1 console path: info answers mana/capacity" "$I" "1000"
c chat "/botania info $APX $Y $AZ" >/dev/null; w 3
check "H1 typed as the player: info is answered in chat" "$(chat_lines 8)" "$APX, $Y, $AZ"
check "H1 a block that is no mana block is told so" "$(say "botania info 0 99 0")" "not"
IF=$(info $AFX $AZ); IP=$(info $APX $AZ)
check "H1 the flower reports mana, capacity and burn" "$IF" "burn"
check "H1 the spreader reports aim" "$(info $ASX $AZ)" "aim"
check "H1 the pool reports mana and capacity" "$IP" "/1000000"

echo "== H2 and S1/P1: /botania mana and aim on lane H"
bmana $HX $HZ 5000
IH=$(info $HX $HZ)
same "S1 a spreader set past its capacity clamps to 1000" "$(parse mana "$IH")" 1000
bmana $HX $HZ 700
same "H2 /botania mana sets the spreader to 700" "$(mana $HX $HZ)" 700
bmana $HPX $HPZ 4242
same "H2 /botania mana sets the pool to 4242" "$(mana $HPX $HPZ)" 4242
for ax in "north 0,0,-1" "south 0,0,1" "east 1,0,0" "west -1,0,0" "up 0,1,0" "down 0,-1,0"; do
  read -r name vec <<< "$ax"
  baim $HX $HZ "$name"
  IH=$(info $HX $HZ)
  same "H2 /botania aim $name" "$(parse aim "$IH")" "$vec"
  same "S10 setup: lane H's spreader aimed $name has no receiver (it must not fire during the cycle)" "$(parse receiver "$IH")" none
done
baim $HX $HZ west
baim $HX $HZ sideways
same "H2 an unknown axis changes nothing (aim stays west)" "$(parse aim "$(info $HX $HZ)")" "-1,0,0"
check "H2 /botania mana on a plain block is refused" "$(bt mana 0 99 0 5)" "not\|usage\|error"

echo "== P4: since slice 4 an empty-hand right click on a pool answers nothing (the wand HUD replaces it: 4H1)"
bmana $DPX $DZ 4242
cmd "clear @s"; c tp "$DPX.5" $Y "$((DZ + 3)).5" >/dev/null; w 4
c look-at block "$DPX" $Y "$DZ" >/dev/null; w 3
c interact "$DPX" $Y "$DZ" >/dev/null; w 4
nocheck "P4 no Mana Pool readout on the action bar or in chat" "$(c messages 6)" "Mana Pool: *4242"
same "P4 the click leaves the pool's mana untouched" "$(mana $DPX $DZ)" 4242
bmana $DPX $DZ 0
skip "P5 comparator output is checked in tests/ingame-s2.sh (2P1)"
skip "S7 burst entity is checked in tests/ingame-s2.sh (2B1, 2F1)"
skip "S8 adjacent-pool pull is checked in tests/ingame-s2.sh (2S4)"
skip "S9 spreader core renderer is checked in tests/ingame-s2.sh (2R1, 2R2)"
skip "H3 dedicated server + client join needs a second game; this suite drives one singleplayer game"

echo "== S5: a spreader placed with the item aims the way the placer looked (facing set by tp rotation)"
i=0
for cs in "0 0 0,0,1" "90 0 -1,0,0" "180 0 0,0,-1" "-90 0 1,0,0" "0 -90 0,1,0" "0 90 0,-1,0"; do
  read -r yaw pitch want <<< "$cs"
  x=$((4 + 4 * i)); i=$((i + 1))
  hand botania:mana_spreader
  cmd "tp @s $x.5 $Y $((EZ + 3)).5 $yaw $pitch"; w 4
  c place "$x" $Y "$EZ" >/dev/null; w 3
  if c block "$x" $Y "$EZ" | grep -q '"botania:mana_spreader'; then
    same "S5 placed looking yaw $yaw pitch $pitch: aim" "$(parse aim "$(info "$x" $EZ)")" "$want"
  else no "S5 placed looking yaw $yaw pitch $pitch: the spreader is there" "$(c block "$x" $Y "$EZ")"; fi
done
cmd "clear @s"
home

echo "== P3, E5, E9 lane A: the pool grows in whole 160s until the coal is spent"
sample_a
last=0; poll_bad=""; flower_bad=""; end_b=
for _ in $(seq 1 60); do
  w 20
  p=$(mana $APX $AZ); A_SAMPLES="$A_SAMPLES $p"
  IFA=$(info $AFX $AZ); fm=$(parse mana "$IFA"); end_b=$(parse burn "$IFA")
  if isnum "$p"; then
    if [ $((p % 160)) -ne 0 ] || [ "$p" -lt "$last" ]; then poll_bad="$poll_bad $p(after $last)"; fi
    last=$p
  else poll_bad="$poll_bad ?"; fi
  if isnum "$fm" && [ "$fm" -gt 3 ]; then flower_bad="$flower_bad $fm"; fi
  [ "$end_b" = 0 ] && break
done
echo "  pool samples:$A_SAMPLES"
if [ -z "$poll_bad" ]; then ok "P3 every pool sample was a whole multiple of 160 and never fell:$A_SAMPLES"; else no "P3 pool grows in whole 160s" "bad samples:$poll_bad in$A_SAMPLES"; fi
if [ -z "$flower_bad" ]; then ok "E9 the flower held at most 3 mana (handed on every tick) at every sample"; else no "E9 the flower hands its mana on every tick" "flower held:$flower_bad"; fi
w 40
fin_p=$(mana $APX $AZ); fin_s=$(mana $ASX $AZ); fin_f=$(mana $AFX $AZ); fin_b=$(burn $AFX $AZ)
same "E4 the coal is spent: burn 0" "$fin_b" 0
if isnum "$fin_p" && isnum "$fin_s" && isnum "$fin_f"; then
  total=$((fin_p + fin_s + fin_f))
  echo "  E5 measured: pool $fin_p + spreader $fin_s + flower $fin_f = $total mana from one coal (Horizon/upstream 1197)"
  between "E5 one coal from empty makes about 1197 mana (1200 = 800 ticks x 1.5)" "$total" 1194 1200
  if [ $((fin_p % 160)) -eq 0 ]; then ok "P3 the pool ends on a whole number of bursts ($fin_p = $((fin_p / 160)) x 160)"; else no "P3 the pool ends on a whole number of bursts" "$fin_p"; fi
  between "P3 and it received 7 bursts" "$fin_p" 1120 1120
  between "E9 the rest (under 160) sits in the spreader, none left in the flower" "$((fin_s + fin_f))" 0 159
else no "E5 one coal from empty makes about 1197 mana" "unreadable: pool=[$fin_p] spreader=[$fin_s] flower=[$fin_f]"; fi

echo "== left for phase 2"
# G: a burning flower (burn and mana part-way); H: spreader aim west + 700 mana, pool 4242 (set above) -> 123456;
# I: a spreader that fires a 13-block burst now, frozen while it is in flight.
bmana $HPX $HPZ 123456
drop_at minecraft:coal $GX $GZ
w 20
bmana $IX $IZ 160
w 20
cmd "tick freeze"
sleep 1
G0=$(info $GX $GZ); gt_a=$(parse t "$G0"); sleep 2; gt_b=$(parse t "$(info $GX $GZ)")
if isnum "$gt_a" && [ "$gt_a" = "$gt_b" ]; then echo "  (ticking is frozen at game time $gt_a while the state is read and saved)"; else echo "  (tick freeze did not hold: game time $gt_a -> $gt_b; the burst may land before the save)"; fi
G_MANA=$(parse mana "$G0"); G_BURN=$(parse burn "$G0"); G_T=$(parse t "$G0")
H_S=$(info $HX $HZ); H_P=$(info $HPX $HPZ); I_S=$(info $IX $IZ); I_P=$(info $IPX $IZ)
echo "  G: $G0"; echo "  H: $H_S | $H_P"; echo "  I: $I_S | $I_P"
check "E10 setup: the flower is burning with mana at the save" "burn=$G_BURN mana=$G_MANA" "burn=[1-9]"
same "S10 setup: the spreader is set to 700 mana, aim west" "$(parse mana "$H_S") $(parse aim "$H_S")" "700 -1,0,0"
same "P6 setup: the pool holds 123456" "$(parse mana "$H_P")" 123456
I_FL=$(parse flight "$I_S"); I_P0=$(parse mana "$I_P")
if [ "$I_FL" = true ] && [ "$I_P0" = 0 ]; then IN_FLIGHT=1; ok "S10 setup: a burst is in flight at the save (pool still 0)"
else IN_FLIGHT=0; skip "S10 in-flight burst: none in flight at the save (flight=[$I_FL] pool=[$I_P0]; the in-flight check needs a frozen game)"; fi
save_and_relaunch
I_S2=$(info $IX $IZ); I_P2=$(info $IPX $IZ)
G2=$(info $GX $GZ); H_S2=$(info $HX $HZ); H_P2=$(info $HPX $HPZ)
cmd "tick unfreeze"
echo "  I right after the load: $I_S2 | $I_P2"
check "SETUP the spreader block entity of lane I loaded again" "$I_S2" "/1000"
same "S1 the spreader's capacity after the restart" "$(parse cap "$H_S2")" 1000
same "P1 the pool's capacity after the restart" "$(parse cap "$H_P2")" 1000000
same "E6 the flower's capacity after the restart" "$(parse cap "$G2")" 300
G_B2=$(parse burn "$G2"); G_M2=$(parse mana "$G2"); G_T2=$(parse t "$G2")
echo "  E10 before the save: burn $G_BURN mana $G_MANA at t=$G_T; after the load: burn $G_B2 mana $G_M2 at t=$G_T2"
if isnum "$G_B2" && isnum "$G_BURN" && isnum "$G_T" && isnum "$G_T2"; then
  between "E10 burn survived the restart (it only fell by the ticks that passed)" "$G_B2" "$((G_BURN - (G_T2 - G_T) - 3))" "$G_BURN"
  if [ "$G_B2" -gt 0 ]; then ok "E10 and it is still burning"; else no "E10 and it is still burning" "$G2"; fi
else no "E10 burn survived the restart" "unreadable: $G2"; fi
if isnum "$G_M2" && isnum "$G_MANA"; then between "E10 the flower's mana survived (never less than at the save)" "$G_M2" "$G_MANA" 300
else no "E10 the flower's mana survived" "unreadable: $G2"; fi
same "S10 spreader mana survived" "$(parse mana "$H_S2")" 700
same "S10 spreader aim survived (west)" "$(parse aim "$H_S2")" "-1,0,0"
same "P6 the pool's mana survived" "$(parse mana "$H_P2")" 123456
echo "  I: waiting for the burst that was in flight at the save"
p=0
for _ in $(seq 1 60); do
  w 10; p=$(mana $IPX $IZ); [ "$p" != 0 ] && break
done
if [ "$IN_FLIGHT" = 1 ]; then
  same "S10 the burst in flight at the save landed after the restart with 148" "$p" 148
  w 40
  same "S10 and it landed once (the pool is still 148)" "$(mana $IPX $IZ)" 148
  same "S10 the spreader is still empty" "$(mana $IX $IZ)" 0
else skip "S10 in-flight burst after the restart (it was not in flight at the save)"; fi
shutdown
ingame_finish
