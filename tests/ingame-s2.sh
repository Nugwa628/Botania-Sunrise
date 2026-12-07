#!/bin/bash
# shellcheck source=tests/lib/ingame-common.sh
source "$(dirname "$0")/lib/ingame-common.sh"
ingame_init 2
home(){ c tp "42.5" $Y "56.5" >/dev/null; w 4; }

entity_count(){ # SELECTOR: number of entities matching `@e[SELECTOR]`
  say "execute if entity @e[$1]" | python3 -c '
import json, re, sys
d = json.load(sys.stdin)
r = d.get("result")
if isinstance(r, int):
    print(r)
else:
    chat = " ".join(str(x) for x in d.get("chat", []))
    m = re.search(r"count:\s*(\d+)", chat)
    if m:
        print(m.group(1))
    elif "Test failed" in chat or d.get("success") is False:
        print(0)
' 2>/dev/null
}
burst_count(){ # [EXTRA_SELECTOR]: number of botania:mana_burst entities
  entity_count "type=botania:mana_burst${1:+,$1}"
}
burst_at(){ # [EXTRA_SELECTOR]: "t x y z": the game time and the nearest mana burst's position, read with ticking frozen
  local t pos
  cmd "tick freeze"
  t=$(say "time query gametime" | grep -oE '[0-9]+' | tail -1)
  pos=$(entity_pos "type=botania:mana_burst,limit=1,sort=nearest${1:+,$1}")
  cmd "tick unfreeze"
  [ -n "$pos" ] && echo "$t $pos"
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
float_between(){ # LABEL VALUE LO HI
  if [ -z "$2" ]; then no "$1" "empty value"; return; fi
  if python3 -c 'import sys; v, lo, hi = map(float, sys.argv[1:4]); sys.exit(0 if lo <= v <= hi else 1)' "$2" "$3" "$4" 2>/dev/null; then
    ok "$1 (=$2, want $3..$4)"
  else
    no "$1" "got [$2], want $3..$4"
  fi
}
shot(){ # FILENAME: save a rendered frame under tests/results/FILENAME
  local rel="tests/results/$1"
  c screenshot "$PWD/$rel" >/dev/null
  if [ -s "$rel" ]; then echo "  screenshot: $rel"; else no "SETUP screenshot $rel" "missing or empty"; fi
}
face(){ # X Y Z: turn to a point; `look-at block` needs a face within reach and leaves the view as it was without one
  c look-at "$1" "$2" "$3" >/dev/null || no "SETUP look at $1 $2 $3" "refused"
  w 4
}
hud(){ # the F1 toggle, so the chat box does not cover a screenshot's subject
  c key f1 tap >/dev/null || echo "  (F1 was refused; the HUD stays in the frame)"
  w 2
}
mana_at(){ parse mana "$(bt info "$1" "$2" "$3")"; } # X Y Z
bmana_at(){ bt mana "$1" "$2" "$3" "$4" >/dev/null; w 1; } # X Y Z N

launch fresh
ingame_platform -2 -2 48 112 42 56

# Lane coordinates (x z); every block stands at Y=100 unless noted.
L1S=4; L1P=6; L1Z=8           # L1: 2 blocks (2B4, 2B10, 2S5)
L2S=4; L2P=17; L2Z=16         # L2: 13 blocks (2B1, 2B2, 2B3, 2B4, 2B8)
L3S=4; L3P20=24; L3P21=25; L3Z=24 # L3: 20 and 21 blocks (2B3, 2B4, 2B8)
L4S=4; L4P=12; L4Z=32         # L4: 8 blocks across flowing water (2B2)
L5S=4; L5P=12; L5Z=40         # L5: 8 blocks through flower, grass, leaves, player and mob (2B5)
L6S=4; L6P=16; L6Z=48         # L6: 12 blocks (2B3, 2B6, 2B7)
L7S1=4; L7S2=9; L7P=12; L7Z=56 # L7: spreader chain with pool behind (2B12, 2S3)
L8S=4; L8W=7; L8P=10; L8Z=64  # L8: wall toggle in path (2S1, 2S2)
L9S=6; L9PE=7; L9PW=5; L9Z=72 # L9: adjacent-pool pull & receiver skip (2S4)
L9OS=16                        # L9 order spreader at x=16, z=72 (2S4)
L10S=4; L10P=6; L10C=7; L10Z=80 # L10: pool comparator (2P1)
RZ=88                          # R: 6 aimed spreaders + reload aim spreaders (2R1, 2R2, 2R3)
FS=4; FP=17; FZ=96            # F: 13 blocks for trail/impact screenshots and phase-2 reload (2F1, 2F2, 2B11)
UXS=302; UXP=312; UZ=8        # U: cross-chunk lane, chunks 18 -> 19 (2B9)

echo "== building the lanes"
put botania:mana_spreader $L1S $L1Z;  put botania:mana_pool $L1P $L1Z
put botania:mana_spreader $L2S $L2Z;  put botania:mana_pool $L2P $L2Z
put botania:mana_spreader $L3S $L3Z;  put botania:mana_pool $L3P20 $L3Z
put botania:mana_spreader $L4S $L4Z;  put botania:mana_pool $L4P $L4Z
put botania:mana_spreader $L5S $L5Z;  put botania:mana_pool $L5P $L5Z
put botania:mana_spreader $L6S $L6Z;  put botania:mana_pool $L6P $L6Z
put botania:mana_spreader $L7S1 $L7Z; put botania:mana_spreader $L7S2 $L7Z; put botania:mana_pool $L7P $L7Z
put botania:mana_spreader $L8S $L8Z;  put botania:mana_pool $L8P $L8Z
put botania:mana_spreader $L9S $L9Z;  put botania:mana_pool $L9PE $L9Z
put botania:mana_spreader $L9OS $L9Z
put botania:mana_spreader $L10S $L10Z; put botania:mana_pool $L10P $L10Z
put botania:mana_spreader $FS $FZ;    put botania:mana_pool $FP $FZ
for s in "$L1S $L1Z" "$L2S $L2Z" "$L3S $L3Z" "$L4S $L4Z" "$L5S $L5Z" "$L6S $L6Z" "$L7S1 $L7Z" "$L8S $L8Z" "$L9S $L9Z" "$L10S $L10Z" "$FS $FZ"; do
  # shellcheck disable=SC2086
  baim $s east
done
baim $L7S2 $L7Z north
baim $L9OS $L9Z up
w 5

echo "== 2B4, 2B10, 2S5 lane L1: 2 blocks east on the same Y"
bmana $L1S $L1Z 160; w 20
same "2B4 pool 2 blocks east got 160" "$(mana $L1P $L1Z)" 160
same "2B10 spreader and half-height pool on the same Y: burst hits the pool" "$(mana $L1P $L1Z)" 160
same "2B4 spreader is empty after firing" "$(mana $L1S $L1Z)" 0
skip "2S5 audio: botania:spreader_fire cannot be verified offscreen (verify in game with sound on)"

echo "== 2B1, 2B2, 2B3, 2B4, 2B8 lane L2: entity spawn, straight 0.2 b/t flight, 13 -> 148, /kill watchdog"
bmana $L2S $L2Z 160; w 2
same "2B1 firing spawns exactly one botania:mana_burst entity" "$(burst_count "x=$L2S,y=$Y,z=$L2Z,distance=..20")" 1
pos1=$(burst_at "x=$L2S,y=$Y,z=$L2Z,distance=..20")
read -r t1 x1 y1 z1 <<< "$pos1"
echo "  2B1/2B2 sample 1: t=$t1 pos=($x1 $y1 $z1)"
float_between "2B1 burst spawns at spreader y + 0.499" "$y1" 100.495 100.500
float_between "2B1 burst starts on spreader z centre" "$z1" 16.45 16.55
float_between "2B1 burst starts at spreader x centre and heads east" "$x1" 4.5 6.5
w 35
pos2=$(burst_at "x=$L2S,y=$Y,z=$L2Z,distance=..20")
read -r t2 x2 y2 z2 <<< "$pos2"
echo "  2B2 sample 2: t=$t2 pos=($x2 $y2 $z2)"
float_between "2B2 burst keeps y = 100.499 (no gravity)" "$y2" 100.495 100.500
float_between "2B2 burst flies straight along aim (z constant)" "$z2" 16.45 16.55
if [ -n "$x1" ] && [ -n "$x2" ] && isnum "$t1" && isnum "$t2" && [ "$t2" -gt "$t1" ]; then
  spd=$(python3 -c 'import sys; x1,x2,t1,t2 = map(float, sys.argv[1:5]); print(f"{(x2-x1)/(t2-t1):.4f}")' "$x1" "$x2" "$t1" "$t2" 2>/dev/null)
  float_between "2B2 burst speed is ~0.2 blocks/tick with no drag" "$spd" 0.18 0.22
else
  no "2B2 burst speed is ~0.2 blocks/tick with no drag" "unreadable: pos1=[$pos1] t1=[$t1] pos2=[$pos2] t2=[$t2]"
fi
w 40
same "2B4 pool 13 blocks east got 148" "$(mana $L2P $L2Z)" 148
same "2B3 landing at tick 63 pays 3 loss ticks and no landing-tick loss (=148)" "$(mana $L2P $L2Z)" 148
same "2B8 firing lock releases on landing" "$(parse flight "$(info $L2S $L2Z)")" false
same "2B1 burst entity is discarded on landing" "$(burst_count "x=$L2S,y=$Y,z=$L2Z,distance=..20")" 0

bmana $L2S $L2Z 320; w 5
same "2B8 setup: first burst of 320 is in flight" "$(parse flight "$(info $L2S $L2Z)")" true
same "2B8 setup: spreader holds 160 remaining" "$(mana $L2S $L2Z)" 160
cmd "kill @e[type=botania:mana_burst,x=$L2S,y=$Y,z=$L2Z,distance=..20]"
w 5
same "2B8 killed burst entity is gone" "$(burst_count "x=$L2S,y=$Y,z=$L2Z,distance=..20")" 0
w 25
same "2B8 after /kill, the 20-tick watchdog frees the spreader to fire again" "$(mana $L2S $L2Z)" 0
w 75
same "2B8 only the replacement burst landed (pool = 2 x 148)" "$(mana $L2P $L2Z)" 296

echo "== 2B3, 2B4, 2B8 lane L3: 20 blocks -> 8, decay death after tick 99, 21 blocks -> no fire"
same "2B4 pool 20 blocks east is traced as receiver" "$(parse receiver "$(info $L3S $L3Z)")" "$L3P20,$Y,$L3Z"
bmana $L3S $L3Z 160; w 115
same "2B4 pool 20 blocks east got 8 mana" "$(mana $L3P20 $L3Z)" 8
same "2B3 decay from tick 60 to tick 98 leaves 8 mana" "$(mana $L3P20 $L3Z)" 8

bmana $L3S $L3Z 160; w 10
same "2B3 setup: burst in flight before removing target pool" "$(parse flight "$(info $L3S $L3Z)")" true
cmd "setblock $L3P20 $Y $L3Z minecraft:air"
w 110
same "2B3 burst with no receiver in path dies after tick 99" "$(burst_count "x=$L3S,y=$Y,z=$L3Z,distance=..32")" 0
same "2B8 decay death releases the firing lock" "$(parse flight "$(info $L3S $L3Z)")" false

put botania:mana_pool $L3P21 $L3Z; w 3
same "2B4 pool 21 blocks east is out of range (receiver none)" "$(parse receiver "$(info $L3S $L3Z)")" none
bmana $L3S $L3Z 160; w 25
same "2B4 pool 21 blocks east: spreader does not fire" "$(mana $L3S $L3Z)" 160
same "2B4 pool 21 blocks east stays 0" "$(mana $L3P21 $L3Z)" 0

echo "== 2B2 lane L4: flowing water neither slows nor pushes the burst"
# Box a water source north of (8, Y, L4Z) so it flows south across the beam and drops into a 1-block pit.
cmd "setblock 8 $((Y - 2)) $L4Z minecraft:stone"
cmd "setblock 8 $((Y - 1)) $L4Z minecraft:air"
cmd "setblock 8 $Y $((L4Z - 2)) minecraft:stone"
cmd "setblock 7 $Y $((L4Z - 1)) minecraft:stone"
cmd "setblock 9 $Y $((L4Z - 1)) minecraft:stone"
cmd "setblock 8 $Y $((L4Z - 1)) minecraft:water"
w 10
check "SETUP L4 flowing water reached the burst path" "$(c block 8 $Y $L4Z)" '"minecraft:water'
bmana $L4S $L4Z 160; w 28
posw=$(burst_at "x=$L4S,y=$Y,z=$L4Z,distance=..16")
read -r _ xw yw zw <<< "$posw"
echo "  2B2 after flowing water: t and pos=($posw)"
float_between "2B2 flowing water did not slow burst past x=8" "$xw" 8.5 11.8
float_between "2B2 flowing water did not push burst sideways (z constant)" "$zw" 32.45 32.55
float_between "2B2 flowing water did not push burst vertically (y constant)" "$yw" 100.495 100.500
w 25
same "2B2 burst through flowing water lands full 160" "$(mana $L4P $L4Z)" 160

echo "== 2B5 lane L5: passes flower, grass, leaves, own spreader, player and mob"
put botania:endoflame 6 $L5Z
cmd "setblock 7 $Y $L5Z minecraft:short_grass"
cmd "setblock 8 $Y $L5Z minecraft:oak_leaves[persistent=true]"
cmd "summon minecraft:pig 10.5 $Y $L5Z.5 {NoAI:1b,Silent:1b,Tags:[\"s2_mob\"]}"
c tp "9.5" $Y "$L5Z.5" >/dev/null; w 4
same "SETUP L5 passive mob is present in the path" "$(entity_count "tag=s2_mob")" 1
same "2B5 trace passes flower, grass and leaves to the pool" "$(parse receiver "$(info $L5S $L5Z)")" "$L5P,$Y,$L5Z"
bmana $L5S $L5Z 160; w 50
same "2B5 burst passed flower, grass, leaves, player and mob and delivered 160" "$(mana $L5P $L5Z)" 160
same "2B5 mob in the burst's path is still alive" "$(entity_count "tag=s2_mob")" 1
cmd "kill @e[tag=s2_mob]"
home

echo "== 2B3, 2B6, 2B7 lane L6: 12 blocks -> 160, single delivery, stone stops burst, full-in-flight clamps"
bmana $L6S $L6Z 160; w 70
same "2B3 pool 12 blocks east (tick 58 <= 60) gets full 160" "$(mana $L6P $L6Z)" 160
w 40
same "2B7 single delivery: pool still holds 160 40 ticks later" "$(mana $L6P $L6Z)" 160

bmana $L6P $L6Z 0
bmana $L6S $L6Z 160; w 5
cmd "setblock 10 $Y $L6Z minecraft:stone"
w 45
same "2B6 stone placed in flight stops burst: pool stays 0" "$(mana $L6P $L6Z)" 0
same "2B6 burst entity is gone after hitting stone" "$(burst_count "x=$L6S,y=$Y,z=$L6Z,distance=..16")" 0
same "2B6 spreader lock is released after hitting stone" "$(parse flight "$(info $L6S $L6Z)")" false
cmd "setblock 10 $Y $L6Z minecraft:air"; w 3
bmana $L6S $L6Z 160; w 70
same "2B6 once stone is cleared, spreader fires again and delivers 160" "$(mana $L6P $L6Z)" 160

bmana $L6P $L6Z 0
bmana $L6S $L6Z 160; w 10
bmana $L6P $L6Z 999900
w 65
same "2B7 pool filled to 999900 in flight clamps to 1000000 on impact" "$(mana $L6P $L6Z)" 1000000
same "2B7 burst is discarded after clamped impact" "$(burst_count "x=$L6S,y=$Y,z=$L6Z,distance=..16")" 0

echo "== 2B12, 2S3 lane L7: spreader accepts bursts and is a trace target"
same "2S3 trace target is the second spreader, not the pool behind it" "$(parse receiver "$(info $L7S1 $L7Z)")" "$L7S2,$Y,$L7Z"
bmana $L7S1 $L7Z 160; w 40
same "2B12 burst landing in another spreader fills it with 160" "$(mana $L7S2 $L7Z)" 160
same "2B12 pool behind the second spreader got 0" "$(mana $L7P $L7Z)" 0
same "2B12 source spreader is empty" "$(mana $L7S1 $L7Z)" 0
bmana $L7S2 $L7Z 1000
bmana $L7S1 $L7Z 160; w 20
same "2S3 full target spreader receives no fire (source keeps 160)" "$(mana $L7S1 $L7Z)" 160
bmana $L7S2 $L7Z 0
baim $L7S2 $L7Z east; w 60
same "2B12 chained spreaders deliver the burst to the pool" "$(mana $L7P $L7Z)" 160

echo "== 2S1, 2S2 lane L8: traced firing and immediate re-trace on block change"
cmd "setblock $L8W $Y $L8Z minecraft:stone"; w 3
same "2S1 wall in path clears traced receiver" "$(parse receiver "$(info $L8S $L8Z)")" none
bmana $L8S $L8Z 320; w 20
same "2S1 wall in path: spreader does not fire" "$(mana $L8S $L8Z)" 320
same "2S1 pool behind wall stays 0" "$(mana $L8P $L8Z)" 0
cmd "setblock $L8W $Y $L8Z minecraft:air"; w 2
same "2S2 removing wall re-traces at once" "$(parse receiver "$(info $L8S $L8Z)")" "$L8P,$Y,$L8Z"
same "2S2 and firing starts next tick (320 -> 160)" "$(mana $L8S $L8Z)" 160
w 75
same "2S2 both bursts delivered after clearing wall" "$(mana $L8P $L8Z)" 320
cmd "setblock $L8W $Y $L8Z minecraft:stone"; w 2
same "2S2 placing wall back re-traces to none at once" "$(parse receiver "$(info $L8S $L8Z)")" none
bmana $L8S $L8Z 160; w 20
same "2S2 and firing stops (spreader keeps 160)" "$(mana $L8S $L8Z)" 160

echo "== 2S4 lane L9: adjacent-pool pull (skips receiver, down-up-north-south-west-east order)"
bmana $L9PE $L9Z 500; w 10
same "2S4 spreader does not pull from its own receiver pool" "$(mana $L9S $L9Z)" 0
same "2S4 receiver pool keeps its 500" "$(mana $L9PE $L9Z)" 500
put botania:mana_pool $L9PW $L9Z
bmana $L9PW $L9Z 100; w 5
same "2S4 spreader pulls 100 from adjacent non-receiver pool" "$(mana $L9S $L9Z)" 100
same "2S4 adjacent pool is drained to 0" "$(mana $L9PW $L9Z)" 0
bmana $L9PW $L9Z 100; w 15
same "2S4 pull and fire in same tick leaves spreader with 40" "$(mana $L9S $L9Z)" 40
same "2S4 and delivers 160 to receiver pool (500 + 160)" "$(mana $L9PE $L9Z)" 660

# Fill order spreader to 1000 so it pulls nothing while setting up the adjacent pools.
bmana $L9OS $L9Z 1000
cmd "setblock $L9OS $((Y - 1)) $L9Z botania:mana_pool"
put botania:mana_pool $L9OS $((L9Z - 1))
put botania:mana_pool $L9OS $((L9Z + 1))
bmana_at $L9OS $((Y - 1)) $L9Z 200
bmana $L9OS $((L9Z - 1)) 300
bmana $L9OS $((L9Z + 1)) 300
bmana $L9OS $L9Z 600; w 5
same "2S4 spreader fills to 1000 from adjacent pools" "$(mana $L9OS $L9Z)" 1000
same "2S4 down pool drained first" "$(mana_at $L9OS $((Y - 1)) $L9Z)" 0
same "2S4 north pool drained second by remaining 200 (300 -> 100)" "$(mana $L9OS $((L9Z - 1)))" 100
same "2S4 south pool untouched when room ran out" "$(mana $L9OS $((L9Z + 1)))" 300
bmana $L9OS $L9Z 700; w 5
same "2S4 north pool finishes draining before south" "$(mana $L9OS $((L9Z - 1)))" 0
same "2S4 south pool gives the remaining 200 (300 -> 100)" "$(mana $L9OS $((L9Z + 1)))" 100

echo "== 2P1 lane L10: pool comparator signal and updates on burst delivery and pull"
cmd "setblock $L10C $Y $L10Z minecraft:comparator[facing=west]"; w 5
check "SETUP L10 comparator placed east of pool" "$(c block $L10C $Y $L10Z)" '"minecraft:comparator'
same "2P1 empty pool gives comparator signal 0" "$(comp_signal $L10C $L10Z)" 0
bmana $L10P $L10Z 1; w 5
same "2P1 pool with 1 mana gives comparator signal 1" "$(comp_signal $L10C $L10Z)" 1
bmana $L10P $L10Z 250000; w 5
between "2P1 quarter-full pool gives linear signal" "$(comp_signal $L10C $L10Z)" 3 4
bmana $L10P $L10Z 500000; w 5
between "2P1 half-full pool gives linear signal" "$(comp_signal $L10C $L10Z)" 7 8
bmana $L10P $L10Z 750000; w 5
between "2P1 three-quarter pool gives linear signal" "$(comp_signal $L10C $L10Z)" 11 12
bmana $L10P $L10Z 1000000; w 5
same "2P1 full pool gives comparator signal 15" "$(comp_signal $L10C $L10Z)" 15
bmana $L10P $L10Z 0; w 5
same "2P1 drained back to 0 reads 0" "$(comp_signal $L10C $L10Z)" 0
bmana $L10S $L10Z 160; w 20
same "2P1 burst delivery updates comparator from 0 to 1" "$(comp_signal $L10C $L10Z)" 1
put botania:mana_spreader $L10P $((L10Z + 1))
baim $L10P $((L10Z + 1)) south; w 6
same "2P1 adjacent-pool pull drains pool and updates comparator back to 0" "$(comp_signal $L10C $L10Z)" 0

echo "== 2B9 lane U: burst in non-ticking / unloaded chunk freezes or releases, then resumes once on reload"
cmd "forceload add 288 0 319 15"; w 10
cmd "fill 298 $((Y - 1)) 4 318 $((Y - 1)) 12 minecraft:dirt"
cmd "fill 298 $Y 4 318 $((Y + 6)) 12 minecraft:air"
put botania:mana_spreader $UXS $UZ; put botania:mana_pool $UXP $UZ
baim $UXS $UZ east; w 5
bmana $UXS $UZ 160; w 15
same "2B9 setup: burst is in flight across the chunk boundary" "$(parse flight "$(info $UXS $UZ)")" true
same "2B9 setup: destination pool is still 0" "$(mana $UXP $UZ)" 0
home
cmd "forceload remove 304 0 319 15"
w 60
IU=$(info $UXS $UZ); IP=$(info $UXP $UZ)
echo "  2B9 60 ticks after un-forceloading chunk 19, the player ~260 blocks away: spreader=$IU | pool=$IP"
if echo "$IP" | grep -q "\[$UXP, $Y, $UZ\] is not loaded"; then
  echo "  2B9 the server unloaded chunk 19 within 60 ticks; the frozen-burst half is not observable this run"
else
  same "2B9 burst in non-ticking chunk froze (pool still 0)" "$(parse mana "$IP")" 0
  same "2B9 and kept its spreader locked" "$(parse flight "$IU")" true
fi
# Unloading is the server's call: `/botania info` answers "is not loaded" only when the server has no chunk there.
unloaded=; waited=60
while [ "$waited" -lt 1200 ]; do
  if info $UXP $UZ | grep -q "\[$UXP, $Y, $UZ\] is not loaded"; then unloaded=$waited; break; fi
  [ "$waited" = 300 ] && cmd "save-all"
  w 60; waited=$((waited + 60))
done
if [ -n "$unloaded" ]; then
  echo "  2B9 the server unloaded chunk 19 by $unloaded ticks after un-forceloading it"
  w 25
  same "2B9 unloading the burst's chunk freed the spreader via the watchdog" "$(parse flight "$(info $UXS $UZ)")" false
else
  skip "2B9 unload frees the spreader: the server kept chunk 19 loaded (not ticking) for $waited ticks after forceload remove, with the player ~260 blocks away and a save-all, so single player gave no way to unload it on demand"
fi
cmd "forceload add 304 0 319 15"
w 60
same "2B9 on chunk reload, the burst resumed and delivered 160" "$(mana $UXP $UZ)" 160
w 40
same "2B9 and delivered only once" "$(mana $UXP $UZ)" 160
same "2B9 and the spreader lock is released" "$(parse flight "$(info $UXS $UZ)")" false
cmd "forceload remove 288 0 319 15"

echo "== 2R1, 2R2, 2R3 lane R: spreader BER screenshots and aim changes"
rx=4
for ax in north south east west up down; do
  put botania:mana_spreader "$rx" $RZ
  baim "$rx" $RZ "$ax"
  rx=$((rx + 2))
done
w 5
c tp "17.5" "$((Y + 2)).0" "$((RZ + 6)).5" >/dev/null; w 4
face 9.5 "$Y.5" "$RZ.5"
hud; shot s2-2r1-spreaders.png; hud
skip "2R1 visual: inspect tests/results/s2-2r1-spreaders.png (body turned to each aim, not in chunk mesh)"

# Face into the south-aimed spreader at (6, Y, RZ) and capture two frames 40 ticks apart for core rotation and bob.
c tp "6.5" "$Y.0" "$((RZ + 2)).5" >/dev/null; w 4
c look-at block 6 $Y $RZ >/dev/null; w 4
shot s2-2r2-core-a.png
w 40
shot s2-2r2-core-b.png
skip "2R2 visual: inspect tests/results/s2-2r2-core-a.png and s2-2r2-core-b.png (core rotated ~40 deg and bobbed)"

# Place two spreaders for 2R3: one changed via /botania aim, one left at its placed aim.
hand botania:mana_spreader
cmd "tp @s 20.5 $Y $((RZ + 3)).5 0 0"; w 4
c place 20 $Y $RZ >/dev/null; w 3
same "2R3 placed spreader looking south reads aim 0,0,1" "$(parse aim "$(info 20 $RZ)")" "0,0,1"
baim 20 $RZ north
same "2R3 /botania aim north updates aim to 0,0,-1" "$(parse aim "$(info 20 $RZ)")" "0,0,-1"
hand botania:mana_spreader
cmd "tp @s 22.5 $Y $((RZ + 3)).5 -90 0"; w 4
c place 22 $Y $RZ >/dev/null; w 3
same "2R3 placed spreader looking east reads aim 1,0,0" "$(parse aim "$(info 22 $RZ)")" "1,0,0"
cmd "clear @s"

echo "== 2F1, 2F2 lane F: burst trail and impact screenshots"
c tp "10.5" "$((Y + 1)).0" "$((FZ + 7)).5" >/dev/null; w 4
face 10.5 "$Y.5" "$FZ.5"
trail(){ bt trail | grep -o 'Burst trail[^"]*' | head -1; }
wisps(){ echo "$1" | grep -oE 'wisps [0-9]+' | grep -oE '[0-9]+'; }
T0=$(trail)
hud
bmana $FS $FZ 160; w 25
shot s2-2f1-trail.png
hud
T1=$(trail)
echo "  2F1 /botania trail before the flight: $T0"
echo "  2F1 and 25 ticks into it: $T1"
W0=$(wisps "$T0"); W1=$(wisps "$T1")
if isnum "$W0" && isnum "$W1" && [ "$W1" -gt "$W0" ]; then
  ok "2F1 the client emitted trail wisps during the flight (=$((W1 - W0)))"
else
  no "2F1 the client emitted trail wisps during the flight" "before [$T0] after [$T1]"
fi
skip "2F1 visual: inspect tests/results/s2-2f1-trail.png (green wisp trail behind burst)"
w 50
bmana $FP $FZ 0

# Temporary pool 4 blocks east (lands on tick 18) for a close-up impact frame.
put botania:mana_pool 8 $FZ; w 3
c tp "8.5" "$((Y + 1)).5" "$((FZ + 3)).5" >/dev/null; w 4
c look-at block 8 $Y $FZ >/dev/null; w 4
bmana $FS $FZ 160; w 17
shot s2-2f2-impact.png
skip "2F2 visual: inspect tests/results/s2-2f2-impact.png (impact wisps and sparkle)"
w 15
cmd "setblock 8 $Y $FZ minecraft:air"; w 3
bmana $FP $FZ 0
home

echo "== 2B11, 2R3 phase 2: save an in-flight burst and aimed spreaders, then reload"
bmana $FS $FZ 160; w 20
cmd "tick freeze"
sleep 1
F_S=$(info $FS $FZ); F_P=$(info $FP $FZ)
F_FL=$(parse flight "$F_S"); F_P0=$(parse mana "$F_P")
F_BC=$(burst_count "x=$FS,y=$Y,z=$FZ,distance=..20")
echo "  F at save: $F_S | $F_P | bursts=$F_BC"
if [ "$F_FL" = true ] && [ "$F_P0" = 0 ] && [ "$F_BC" = 1 ]; then
  IN_FLIGHT=1
  ok "2B11 setup: one burst entity is in flight at the save (pool still 0)"
else
  IN_FLIGHT=0
  skip "2B11 in-flight burst: none in flight at the save (flight=[$F_FL] bursts=[$F_BC] pool=[$F_P0])"
fi
save_and_relaunch
F_S2=$(info $FS $FZ); F_P2=$(info $FP $FZ)
cmd "tick unfreeze"
echo "  F right after reload: $F_S2 | $F_P2"

same "2R3 /botania aim (north) survived reload" "$(parse aim "$(info 20 $RZ)")" "0,0,-1"
same "2R3 placed aim (east) survived reload" "$(parse aim "$(info 22 $RZ)")" "1,0,0"
c tp "21.5" "$((Y + 1)).5" "$((RZ + 4)).5" >/dev/null; w 4
c look-at block 21 $Y $RZ >/dev/null; w 4
shot s2-2r3-reload.png

p=0
for _ in $(seq 1 60); do
  w 10; p=$(mana $FP $FZ); [ "$p" != 0 ] && break
done
if [ "$IN_FLIGHT" = 1 ]; then
  same "2B11 burst in flight at the save landed after reload with 148" "$p" 148
  w 40
  same "2B11 and it landed once (pool still 148)" "$(mana $FP $FZ)" 148
  same "2B11 burst entity is gone after landing" "$(burst_count "x=$FS,y=$Y,z=$FZ,distance=..20")" 0
  same "2B11 spreader lock is released" "$(parse flight "$(info $FS $FZ)")" false
else
  skip "2B11 in-flight burst after reload (none was in flight at the save)"
fi

shutdown
ingame_finish
