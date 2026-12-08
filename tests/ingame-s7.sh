#!/bin/bash
# Botania slice 7 in game: mana items, the pool's outputting mode, the Dispersive spark, manasteel gear, Manaweave, the bottle and cookie, Lexica (docs/slices/s7.md §10).
# shellcheck source=tests/lib/ingame-common.sh
source "$(dirname "$0")/lib/ingame-common.sh"
ingame_init 7

# One arena (x, z 0..40, blocks at Y), wiped between cases so no item, pool or spark reaches into the next one.
AX=20; AZ=20; CTX=38; CTZ=36
TAB=botania:mana_tablet; ALC=botania:alchemy_catalyst; BARE=minecraft:dirt

home(){ ptp $AX.5 $Y $((AZ + 12)).5; w 4; } # 12 south: out of pickup range, inside the 16-block sound range
wipe(){
  cmd "tick unfreeze"
  cmd "fill 0 $Y 0 40 $((Y + 6)) 40 minecraft:air"
  cmd "fill 0 $((Y - 3)) 0 40 $((Y - 1)) 40 minecraft:dirt"
  w 5
  cmd "kill @e[type=!minecraft:player]"; w 2
  cmd "kill @e[type=minecraft:item]"; cmd "kill @e[type=minecraft:experience_orb]"
  home
}
pool_at(){ put botania:mana_pool "$1" "$2"; bmana "$1" "$2" "$3"; } # X Z MANA
with_mana(){ echo "$1[botania:mana_item={mana:$2}]"; }              # ITEM MANA
frozen(){ cmd "tick freeze"; sleep 1; } # stops the world, never the player: a rate of a carried item is not measured under it
thaw(){ cmd "tick unfreeze"; w 3; }
out_pool(){ # X Z on|off: the wand's sneak-click until the pool's outputting flag is as wanted
  local want=true
  [ "$3" = off ] && want=false
  if [ "$(parse outputting "$(info "$1" "$2")")" != "$want" ]; then hold botania:twig_wand; click_top "$1" "$2" sneak; home; fi
  same "SETUP the pool at $1 $2 is outputting $want" "$(parse outputting "$(info "$1" "$2")")" "$want"
}
grab(){ cmd "tp @s $AX.5 $Y.6 $AZ.5"; w 6; home; } # walk into the pool block and take what lies there
mine(){ ptp "$1.5" $Y "$(($2 + 2)).5"; w 3; c break "$1" $Y "$2" >/dev/null; w 2; } # X Z: break the block at X Y Z with the held item
sfield(){ parse "$1" "$(spark_info "$2" "$3")"; } # KEY X Z: of the spark above the block at X Y Z
click_spark(){ # X Z: right-click the spark above the block at X Y Z with the held item
  ptp "$1.5" $Y "$(($2 + 2)).5"; w 3
  c look-at "$1.5" "$((Y + 1)).5" "$2.5" >/dev/null; w 2
  c mouse right click >/dev/null; w 4
}
spark_on(){ # X Z [UPGRADE]: a spark placed by hand on the block at X Z, then augmented by hand
  clear_offhand
  hold botania:spark
  click_top "$1" "$2"
  if [ "${3:-none}" != none ]; then hold "botania:spark_upgrade_$3"; click_spark "$1" "$2"; fi
  home
  same "SETUP the spark on $1 $Y $2" "$(sfield upgrade "$1" "$2")" "${3:-none}"
}
infuse(){ # ROW UNDER INPUT OUTPUT COUNT MANA: INPUT thrown into a pool of 100000 over UNDER becomes COUNT x OUTPUT for MANA
  local under=${2#*:}
  air_at $AX $AZ; cmd "setblock $AX $((Y - 1)) $AZ $2"
  cmd "kill @e[type=minecraft:item]"; pool_at $AX $AZ 100000; w 8
  pool_drop "$3" $AX $AZ; w 12
  same "$1 ${3#*:} over $under becomes $5 x ${4#*:}" "$(dropped "$4" 30)" "$5"
  spent "$1 ${3#*:} over $under costs $6" 100000 "$(mana $AX $AZ)" "$6" "$6"
}
gametime(){ say "time query gametime" | grep -oE '"result": *[0-9]+' | grep -oE '[0-9]+'; }
per_tick(){ # LABEL SLOT: the damaged item in SLOT repairs one point a game tick (+-1 for the two reads)
  local t0 t1 d0 d1
  cmd "tick rate 4"
  t0=$(gametime); d0=$(slot_damage "$2"); w 12; t1=$(gametime); d1=$(slot_damage "$2")
  cmd "tick rate 20"
  if isnum "$t0" && isnum "$t1" && [ $((t1 - t0)) -ge 8 ]; then between "$1 repairs one point a tick ($((d0 - d1)) in $((t1 - t0)))" $((d0 - d1 - (t1 - t0))) -1 1
  else no "$1 repairs one point a tick" "game time [$t0] -> [$t1]"; fi
}
aura_gain(){ # LABEL SLOT INTERVAL: over 200 ticks the item in SLOT gains 5 mana every INTERVAL ticks
  local t0 t1 m0 m1 dt
  t0=$(gametime); m0=$(slot_mana "$2"); w 200; t1=$(gametime); m1=$(slot_mana "$2")
  if ! isnum "$t0" || ! isnum "$t1"; then no "$1" "game time [$t0] -> [$t1]"; return; fi
  dt=$((t1 - t0))
  between "$1 (in $dt ticks)" $((m1 - m0)) $((5 * ((dt - 3) / $3))) $((5 * ((dt + 3) / $3 + 1)))
}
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

launch fresh
ingame_platform -2 -2 44 44 $AX $((AZ + 12))
c options-set chatVisibility 2 >/dev/null  # chat would cover the HUD box; restored before the shutdown
cmd "gamerule spawn_mobs false"
wipe

echo "== 7M1: the slice-7 content registers with jar names, textures and recipes"
nocheck "7M1 no missing botania texture at load" "$(grep -i "missing texture" "$GAMELOG" | grep -i botania)" "botania"
NAMES=("mana_tablet:Mana Tablet" "mana_mirror:Mana Mirror" "mana_ring:Band of Mana" "mana_ring_greater:Greater Band of Mana"
       "aura_ring:Band of Aura" "aura_ring_greater:Greater Band of Aura" "mana_cookie:Biscuit of Totality" "mana_bottle:Mana in a Bottle"
       "mana_string:Mana Infused String" "quartz_mana:Mana Quartz" "manaweave_cloth:Manaweave Cloth"
       "manasteel_pick:Manasteel Pickaxe" "manasteel_shovel:Manasteel Shovel" "manasteel_axe:Manasteel Axe" "manasteel_hoe:Manasteel Hoe"
       "manasteel_sword:Manasteel Sword" "manasteel_shears:Manasteel Shears" "glass_pickaxe:Vitreous Pickaxe"
       "manasteel_helmet:Manasteel Helmet" "manasteel_chestplate:Manasteel Chestplate" "manasteel_leggings:Manasteel Leggings"
       "manasteel_boots:Manasteel Boots" "manaweave_helmet:Manaweave Cowl" "manaweave_chestplate:Manaweave Robe Top"
       "manaweave_leggings:Manaweave Robe Bottom" "manaweave_boots:Manaweave Boots" "mana_quartz:Block of Mana Quartz"
       "chiseled_mana_quartz:Chiseled Mana Quartz Block" "mana_quartz_pillar:Pillar Mana Quartz Block" "mana_quartz_slab:Mana Quartz Slab"
       "mana_quartz_stairs:Mana Quartz Stairs")
for e in "${NAMES[@]}"; do cmd "clear @s"; gives_as 7M1 "botania:${e%%:*}" "${e#*:}"; done
cmd "clear @s"
RECIPES=(mana_tablet mana_tablet_alt mana_mirror mana_ring mana_ring_greater aura_ring aura_ring_greater cobweb manaweave_cloth
         manasteel_pick manasteel_shovel manasteel_axe manasteel_hoe manasteel_sword manasteel_shears glass_pickaxe
         manasteel_helmet manasteel_chestplate manasteel_leggings manasteel_boots manaweave_helmet manaweave_chestplate manaweave_leggings manaweave_boots
         mana_quartz chiseled_mana_quartz mana_quartz_pillar mana_quartz_slab mana_quartz_stairs slab_recombine/mana_quartz
         stonecutting/mana_quartz_to_chiseled_mana_quartz stonecutting/mana_quartz_to_mana_quartz_pillar
         stonecutting/mana_quartz_to_mana_quartz_slab stonecutting/mana_quartz_to_mana_quartz_stairs
         mana_infusion/mana_string mana_infusion/mana_quartz mana_infusion/mana_quartz_deconstruct mana_infusion/mana_cookie mana_infusion/mana_bottle)
for r in "${RECIPES[@]}"; do same "7M1 the recipe manager has botania:$r" "$(recipe_known "botania:$r")" yes; done

echo "== 7M5, 7M4, 7T1, 7A1, 7Q1: the crafting recipes craft; a Band of Mana carries its tablet's mana"
put minecraft:crafting_table $CTX $CTZ
for r in mana_tablet mana_tablet_alt mana_mirror mana_ring mana_ring_greater aura_ring aura_ring_greater; do craft_data 7M5 "$r"; done
craft_table_cells 7M4 "a ring crafted from a tablet of 250000 keeps the mana" botania:mana_ring 1 \
  "100=$(with_mana $TAB 250000)" 101=botania:manasteel_ingot 103=botania:manasteel_ingot 105=botania:manasteel_ingot 107=botania:manasteel_ingot
same "7M4 the new band holds the tablet's 250000" "$(slot_mana botania:mana_ring)" 250000
craft_table_cells 7M4 "a greater band keeps the band's mana" botania:mana_ring_greater 1 \
  100=botania:terrasteel_ingot "101=$(with_mana botania:mana_ring 100000)"
same "7M4 the greater band holds the band's 100000" "$(slot_mana botania:mana_ring_greater)" 100000
for r in manasteel_pick manasteel_shovel manasteel_axe manasteel_hoe manasteel_sword manasteel_shears glass_pickaxe; do craft_data 7T1 "$r"; done
for r in manasteel_helmet manasteel_chestplate manasteel_leggings manasteel_boots manaweave_helmet manaweave_chestplate manaweave_leggings manaweave_boots; do craft_data 7A1 "$r"; done
for r in cobweb manaweave_cloth mana_quartz chiseled_mana_quartz mana_quartz_pillar mana_quartz_slab mana_quartz_stairs slab_recombine/mana_quartz; do craft_data 7Q1 "$r"; done
creative

echo "== 7M2: the item bar and the creative tablet"
wipe; creative
slot_set 0 "$(with_mana $TAB 250000)"; slot_set 1 "$(with_mana $TAB 500000)"; slot_set 2 "$(with_mana $TAB 125000)"
slot_set 3 "${TAB}[botania:mana_item={creative:1b}]"; slot_set 4 botania:mana_mirror
c look 0 -90 >/dev/null; c select 9 >/dev/null; w 8
shot s7-mana-bars.png
H=tests/results/s7-mana-bars.png
n=$(hotbar_px "$H" 0 FFFF00); if isnum "$n" && [ "$n" -gt 10 ]; then ok "7M2 a half-full tablet's bar is yellow (hsv 1/6, $n px)"; else no "7M2 a half-full tablet's bar is yellow" "$n px"; fi
n=$(hotbar_px "$H" 1 00FF00); if isnum "$n" && [ "$n" -gt 10 ]; then ok "7M2 a full tablet's bar is green (hsv 1/3, $n px)"; else no "7M2 a full tablet's bar is green" "$n px"; fi
n=$(hotbar_px "$H" 2 FF8000); if isnum "$n" && [ "$n" -gt 10 ]; then ok "7M2 a quarter-full tablet's bar is orange (hsv 1/12, $n px)"; else no "7M2 a quarter-full tablet's bar is orange" "$n px"; fi
n1=$(hotbar_px "$H" 3 FFFF00); n2=$(hotbar_px "$H" 3 00FF00); n3=$(hotbar_px "$H" 3 FF8000)
if isnum "$n1" && isnum "$n2" && isnum "$n3"; then between "7M2 the creative tablet draws no bar" $((n1 + n2 + n3)) 0 3; else no "7M2 the creative tablet draws no bar" "unreadable frame [$n1] [$n2] [$n3]"; fi
c select 4 >/dev/null; w 4; shot s7-creative-tablet-name.png
n=$(px_near tests/results/s7-creative-tablet-name.png FF55FF 24 0.25 0.65 0.75 0.9)
if isnum "$n" && [ "$n" -gt 10 ]; then ok "7M2 the creative tablet's held name draws in EPIC light purple ($n px)"; else no "7M2 the creative tablet's held name draws in EPIC light purple" "$n px"; fi
c select 1 >/dev/null; w 4; shot s7-plain-tablet-name.png
n=$(px_near tests/results/s7-plain-tablet-name.png FF55FF 24 0.25 0.65 0.75 0.9)
between "7M2 a plain tablet's held name is not EPIC" "$n" 0 5
skip "7M2 visual: the overlay tint hsv(0.528, f, 1), the creative tooltip line and the bar under the tooltip (tests/results/s7-mana-bars.png)"
c look 0 0 >/dev/null; w 2

echo "== 7M3: the Mana Mirror binds a pool, mirrors it and spends through it"
wipe; creative
pool_at $AX $AZ 123000
h0=$(heard_count botania:ding)
hold botania:mana_mirror; click_top $AX $AZ sneak; home
check "7M3 sneak-use on a pool binds it (pos)" "$(slot_data 0 '.components."botania:mana_item".pos')" "20, *100, *20"
heard_once "7M3 binding plays ding" botania:ding "$h0"
w 10
same "7M3 the mirror shows the pool's 123000" "$(slot_mana 0)" 123000
bmana $AX $AZ 50000; w 6
same "7M3 and follows the pool to 50000" "$(slot_mana 0)" 50000
bmana $AX $AZ 123000; w 6
slot_set 1 "botania:manasteel_pick[minecraft:damage=10]"; w 20
same "7M3 the pick repairs while the mirror pays" "$(slot_damage 1)" 0
same "7M3 the pool pays 120 per point through the backlog" "$(mana $AX $AZ)" $((123000 - 1200))
air_at $AX $AZ; w 8
same "7M3 with no pool at its binding the mirror holds 0" "$(slot_mana 0)" 0

echo "== 7H1: the handler's order, its flags and exact requests"
wipe; creative
slot_set 1 "$(with_mana $TAB 60)"; slot_set 9 "$(with_mana $TAB 100000)"; slot_set 0 "botania:manasteel_pick[minecraft:damage=1]"; w 6
same "7H1 two tablets together reach 120: the point is repaired" "$(slot_damage 0)" 0
same "7H1 the first tablet in slot order is emptied first" "$(slot_mana 1)" 0
same "7H1 and the second pays the rest" "$(slot_mana 9)" 99940
wipe; creative
slot_set 1 "$(with_mana $TAB 60)"; slot_set 0 "botania:manasteel_pick[minecraft:damage=10]"; w 10
same "7H1 an exact request the tablets cannot meet takes nothing (damage)" "$(slot_damage 0)" 10
same "7H1 and leaves the 60 where it was" "$(slot_mana 1)" 60
wipe; creative
slot_set 1 "$(with_mana $TAB 100000)"; slot_set -106 "$(with_mana $TAB 100000)"; slot_set 0 "botania:manasteel_pick[minecraft:damage=1]"; w 6
same "7H1 the main inventory pays before the offhand" "$(slot_mana 1)/$(slot_mana -106)" 99880/100000
wipe; creative
slot_set -106 "$(with_mana $TAB 100000)"; slot_set 0 "botania:manasteel_pick[minecraft:damage=1]"; w 6
same "7H1 the offhand is scanned too" "$(slot_mana -106)" 99880
wipe; creative
slot_set 1 "${TAB}[botania:mana_item={creative:1b}]"; slot_set 0 "botania:manasteel_pick[minecraft:damage=5]"; w 12
same "7H1 a creative tablet repairs without ever running dry (damage)" "$(slot_damage 0)" 0
same "7H1 and keeps its flag" "$(slot_data 1 '.components."botania:mana_item".creative')" 1

echo "== 7H2, 7T2, 7A3: repair costs, the set discount and Unbreaking"
cost_row(){ # LABEL LO HI: the one damaged point of the pick in slot 0 costs LO..HI of the tablet in slot 1 (armour is already worn)
  slot_set 1 minecraft:air; slot_set 0 "botania:manasteel_pick[minecraft:damage=1]"; slot_set 1 "$(with_mana $TAB 100000)"; w 6
  same "$1 repairs the point" "$(slot_damage 0)" 0
  spent "$1 costs $2..$3" 100000 "$(slot_mana 1)" "$2" "$3"
}
wipe; creative; cost_row "7H2 a pick with no armour" 120 120
slot_set 103 botania:manasteel_helmet; w 2; cost_row "7H2 a lone Manasteel Helmet gives no discount" 120 120
slot_set 102 botania:manasteel_chestplate; slot_set 101 botania:manasteel_leggings; slot_set 100 botania:manasteel_boots; w 2
cost_row "7A3 the full Manasteel set pays 10% less" 107 108
cmd "clear @s"; wear manaweave; w 2
cost_row "7A3 the full Manaweave set pays 40% less" 71 72
wipe; creative
hold "botania:manasteel_pick[minecraft:damage=1]"; cmd "enchant @s minecraft:unbreaking 3"; w 2
slot_set 1 "$(with_mana $TAB 100000)"; w 6
same "7H2 Unbreaking III repairs the point" "$(slot_damage 0)" 0
spent "7H2 Unbreaking III takes 15% off (120 -> 101..102)" 100000 "$(slot_mana 1)" 101 102
wear manasteel; slot_set 1 minecraft:air; slot_set 0 "botania:manasteel_pick[minecraft:damage=1]"; w 2
cmd "enchant @s minecraft:unbreaking 3"
slot_set 1 "$(with_mana $TAB 100000)"; w 6
spent "7H2 the set and Unbreaking III add up (120 -> 89..90)" 100000 "$(slot_mana 1)" 89 90
for e in manasteel_pick:120 manasteel_shovel:120 manasteel_axe:120 manasteel_hoe:120 manasteel_sword:120 manasteel_shears:60 glass_pickaxe:320; do
  wipe; creative
  slot_set 1 "$(with_mana $TAB 100000)"; slot_set 0 "botania:${e%%:*}[minecraft:damage=1]"; w 6
  same "7T2 ${e%%:*} repairs its damaged point" "$(slot_damage 0)" 0
  spent "7T2 ${e%%:*} repairs a point for ${e#*:}" 100000 "$(slot_mana 1)" "${e#*:}" "${e#*:}"
  slot_set 0 "botania:${e%%:*}[minecraft:damage=100]"
  per_tick "7T2 ${e%%:*}" 0
done

echo "== 7T2, 7A3, 7T6: a tool pays its durability with inventory mana"
tool_pays(){ # ROW TOOL BLOCK COST: with a tablet of 100000 the break costs COST and the tool takes no damage; with none the tool takes 1
  local row=$1 tool=$2 block=$3 cost=$4
  wipe; survival
  set_at "$block" $AX $AZ
  slot_set 1 "$(with_mana $TAB 100000)"
  hold "$tool"
  mine $AX $AZ
  same "$row ${tool#*:} breaking ${block#*:} takes no damage with mana" "$(slot_damage 0)" 0
  spent "$row ${tool#*:} breaking ${block#*:} costs $cost" 100000 "$(slot_mana 1)" "$cost" "$cost"
  wipe; survival
  set_at "$block" $AX $AZ
  hold "$tool"
  mine $AX $AZ
  same "$row ${tool#*:} breaking ${block#*:} with no mana takes 1 damage" "$(slot_damage 0)" 1
}
tool_pays 7T2 botania:manasteel_pick minecraft:stone 60
tool_pays 7T2 botania:manasteel_shovel minecraft:dirt 60
tool_pays 7T2 botania:manasteel_axe minecraft:oak_log 60
tool_pays 7T2 botania:manasteel_shears "minecraft:oak_leaves[persistent=true]" 30
tool_pays 7T2 botania:glass_pickaxe minecraft:glass 160
echo "== 7A3: a full set discounts a break"
wipe; survival
wear manasteel
set_at minecraft:stone $AX $AZ; slot_set 1 "$(with_mana $TAB 100000)"; hold botania:manasteel_pick
mine $AX $AZ
spent "7A3 the Manasteel set cuts a 60 break to 53..54" 100000 "$(slot_mana 1)" 53 54
wipe; survival
wear manaweave
set_at minecraft:stone $AX $AZ; slot_set 1 "$(with_mana $TAB 100000)"; hold botania:manasteel_pick
mine $AX $AZ
spent "7A3 the Manaweave set cuts a 60 break to 35..36" 100000 "$(slot_mana 1)" 35 36

echo "== 7T1: tier stats"
wipe; creative
TOOLS=(manasteel_pick:300:20 manasteel_shovel:300:20 manasteel_axe:300:20 manasteel_hoe:300:20 manasteel_sword:300:20 manasteel_shears:238: glass_pickaxe:125:10)
same "7T1 control: a use count that is not the default is told apart" "$(default_is botania:manasteel_pick minecraft:max_damage 301)" 0
for e in "${TOOLS[@]}"; do
  IFS=: read -r id dur ench <<< "$e"
  same "7T1 $id has $dur uses" "$(default_is "botania:$id" minecraft:max_damage "$dur")" 1
  [ -n "$ench" ] && same "7T1 $id has enchantability $ench" "$(default_is "botania:$id" minecraft:enchantable "{value:$ench}")" 1
done
same "7T1 the pick repairs with manasteel ingots (repairable)" "$(default_is botania:manasteel_pick minecraft:repairable '{items:"#botania:manasteel_ingots"}')" 1
same "7T1 the Vitreous Pickaxe repairs with glass" "$(default_is botania:glass_pickaxe minecraft:repairable '{items:"minecraft:glass"}')" 1
# mining speed 6.2 against 4.8: the same stone takes the manasteel pick fewer ticks
ticks_of(){ # TOOL: the ticks `sunrise-ctl break` reports for a stone block mined with TOOL
  wipe; survival
  set_at minecraft:stone $AX $AZ
  hold "$1"
  ptp "$AX.5" $Y "$((AZ + 2)).5"; w 3
  c break $AX $Y $AZ | python3 -c 'import json, sys; print(json.load(sys.stdin).get("ticks", ""))' 2>/dev/null
}
tm=$(ticks_of botania:manasteel_pick); tg=$(ticks_of botania:glass_pickaxe)
if isnum "$tm" && isnum "$tg" && [ "$tm" -lt "$tg" ]; then ok "7T1 stone falls faster to the manasteel pick ($tm ticks, speed 6.2) than to the Vitreous Pickaxe ($tg, 4.8)"
else no "7T1 mining speeds 6.2 and 4.8" "manasteel [$tm] glass [$tg]"; fi
# attack: a held sword or pick against a cow that cannot move
hit_cow(){ # TOOL HEALTH: after one full-strength swing the cow has HEALTH left (10 - damage)
  wipe; creative
  cmd "summon minecraft:cow $AX.5 $Y $((AZ + 3)).5 {NoAI:1b,Tags:[\"bt_cow\"]}"; w 4
  hold "$1"
  ptp "$AX.5" $Y "$((AZ + 5)).5"; w 25
  c look-at "$AX.5" "$Y.9" "$((AZ + 3)).5" >/dev/null; w 2
  c attack >/dev/null; w 4
  same "7T1 ${1#*:} hits a cow for $3 damage" "$(entity_count "type=minecraft:cow,tag=bt_cow,nbt={Health:$2f}")" 1
}
hit_cow botania:manasteel_sword 4.0 6
hit_cow botania:manasteel_pick 6.0 4
hit_cow botania:glass_pickaxe 8.0 2

echo "== 7T3: the pick places a torch from the inventory, the axe a sapling"
wipe; survival
set_at minecraft:stone $AX $AZ
slot_set 4 minecraft:soul_torch 4; slot_set 5 minecraft:torch 16
hold botania:manasteel_pick
click_top $AX $AZ; home
check "7T3 the pick places a torch on the clicked face" "$(block_state $AX $((Y + 1)) $AZ)" "soul_torch"
check "7X5 the found item's block is placed directly" "$(block_state $AX $((Y + 1)) $AZ)" "soul_torch"
same "7T3 the soul torch (first torch in the inventory) loses one" "$(inv_count minecraft:soul_torch)" 3
same "7T3 and the plain torches are untouched" "$(inv_count minecraft:torch)" 16
cmd "setblock $AX $((Y + 2)) $AZ minecraft:stone"; w 2
ptp "$AX.5" $Y "$((AZ + 3)).5"; w 3
use_on_block $AX $((Y + 2)) $AZ south; home
check "7T3 clicking the side of a floating block places a wall torch facing south" "$(block_state $AX $((Y + 2)) $((AZ + 1)))" "soul_wall_torch\[facing=south\]"
same "7T3 wall torch placement uses one soul torch" "$(inv_count minecraft:soul_torch)" 2
skip "7T3 the 5-tick cooldown is not observable through sunrise-ctl"
wipe; survival
set_at minecraft:dirt $AX $AZ
slot_set 5 minecraft:oak_sapling 4
hold botania:manasteel_axe
click_top $AX $AZ; home
check "7T3 the axe places a sapling on dirt" "$(block_state $AX $((Y + 1)) $AZ)" "oak_sapling"
same "7T3 and uses one" "$(inv_count minecraft:oak_sapling)" 3

echo "== 7T5: the axe strips, the shovel paths, the hoe tills, each for its mana"
use_tool(){ # TOOL BLOCK FACE WANT: the held TOOL right-clicked on BLOCK turns it into WANT for 60 mana
  wipe; survival
  set_at "$2" $AX $AZ
  slot_set 1 "$(with_mana $TAB 100000)"
  hold "$1"
  ptp "$AX.5" $Y "$((AZ + 2)).5"; w 3
  use_on_block $AX $Y $AZ "$3"
  check "7T5 ${1#*:} turns ${2#*:} into ${4#*:}" "$(block_state $AX $Y $AZ)" "$4"
  spent "7T5 ${1#*:} pays 60 for it" 100000 "$(slot_mana 1)" 60 60
}
use_tool botania:manasteel_axe minecraft:oak_log up minecraft:stripped_oak_log
use_tool botania:manasteel_shovel minecraft:grass_block up minecraft:dirt_path
use_tool botania:manasteel_hoe minecraft:dirt up minecraft:farmland

echo "== 7T4: Manasteel Shears shear, cut leaves and carve"
wipe; survival
cmd "summon minecraft:sheep $AX.5 $Y $((AZ + 3)).5 {NoAI:1b,Color:0}"; w 6
slot_set 1 "$(with_mana $TAB 100000)"
hold botania:manasteel_shears
ptp "$AX.5" $Y "$((AZ + 5)).5"; w 4
sid=$(entity_id sheep)
if [ -n "$sid" ]; then
  c interact-entity "$sid" >/dev/null; w 6
  same "7T4 the sheep is sheared" "$(entity_count "type=minecraft:sheep,nbt={Sheared:1b}")" 1
  between "7T4 and drops 1 to 3 wool" "$(held_and_dropped minecraft:white_wool 12)" 1 3
  spent "7T4 shearing costs 30" 100000 "$(slot_mana 1)" 30 30
else
  no "7T4 the sheep is sheared" "no sheep id from sunrise-ctl entities"
fi
wipe; survival
set_at "minecraft:oak_leaves[persistent=true]" $AX $AZ
hold botania:manasteel_shears
mine $AX $AZ
same "7T4 shears take the leaves block itself" "$(held_and_dropped minecraft:oak_leaves 12)" 1
wipe; survival
cmd "setblock $AX $((Y - 1)) $AZ minecraft:grass_block"; set_at minecraft:short_grass $AX $AZ
hold botania:manasteel_shears
mine $AX $AZ
same "7T4 and short grass" "$(held_and_dropped minecraft:short_grass 12)" 1
wipe; survival
set_at minecraft:pumpkin $AX $AZ
slot_set 1 "$(with_mana $TAB 100000)"
hold botania:manasteel_shears
ptp "$AX.5" $Y "$((AZ + 2)).5"; w 3
use_on_block $AX $Y $AZ south
check "7T4 shears carve a pumpkin" "$(block_state $AX $Y $AZ)" "carved_pumpkin"
spent "7T4 carving costs 30" 100000 "$(slot_mana 1)" 30 30
skip "7T4 the tripwire cut is not observable through sunrise-ctl"

echo "== 7T6: the Vitreous Pickaxe drops glass as itself"
for b in minecraft:glass minecraft:glass_pane; do
  wipe; survival
  set_at "$b" $AX $AZ
  hold botania:glass_pickaxe
  mine $AX $AZ
  same "7T6 the Vitreous Pickaxe takes ${b#*:} whole" "$(held_and_dropped "$b" 12)" 1
  wipe; survival
  set_at "$b" $AX $AZ
  hold minecraft:iron_pickaxe
  mine $AX $AZ
  same "7T6 an iron pickaxe leaves nothing of ${b#*:}" "$(held_and_dropped "$b" 12)" 0
done

echo "== 7P1: an outputting pool charges a thrown tablet, a pool that is not drains it"
wipe; creative
pool_at $AX $AZ 1000000
out_pool $AX $AZ on
frozen
pool_drop $TAB $AX $AZ
step 2
m0=$(mana $AX $AZ); step 3; m1=$(mana $AX $AZ)
spent "7P1 an outputting pool loses 1000 a tick to the tablet" "$m0" "$m1" 3000 3000
thaw
ptp "$AX.5" $Y "$((AZ + 3)).5"; w 3; c look-at $AX.5 $Y.4 $AZ.5 >/dev/null; w 10
shot s7-pool-charging.png
skip "7P2 visual: charging wisps between the pool and the tablet (tests/results/s7-pool-charging.png)"
home
long_wait 520
grab
same "7P1 after 500 ticks the tablet is full" "$(slot_mana $TAB)" 500000
same "7P1 and the pool paid exactly that" "$(mana $AX $AZ)" 500000
wipe; creative
pool_at $AX $AZ 0
same "7P1 a new pool does not output" "$(parse outputting "$(info $AX $AZ)")" false
frozen
drop_with "$Y.6" $TAB "\"botania:mana_item\":{mana:100000}" $AX $AZ
step 2
m0=$(mana $AX $AZ); step 3; m1=$(mana $AX $AZ)
grew "7P1 a pool that does not output gains 1000 a tick from the tablet" "$m0" "$m1" 3000 3000
thaw
w 120
grab
same "7P1 the tablet comes back" "$(inv_count $TAB)" 1
same "7P1 drained empty" "$(slot_mana $TAB)" 0
same "7P1 into the pool" "$(mana $AX $AZ)" 100000
wipe; creative
pool_at $AX $AZ 0
frozen
drop_with "$Y.6" $TAB "\"botania:mana_item\":{creative:1b}" $AX $AZ
step 2
m0=$(mana $AX $AZ); step 5; m1=$(mana $AX $AZ)
grew "7P1 a creative tablet fills a pool 1000 a tick" "$m0" "$m1" 5000 5000
thaw
w 100
between "7P1 and keeps filling it" "$(mana $AX $AZ)" 90000 400000
grab
same "7P1 the creative tablet comes back" "$(inv_count $TAB)" 1
same "7P1 and is still creative" "$(slot_data $TAB '.components."botania:mana_item".creative')" 1
same "7P1 and never lost mana" "$(slot_mana $TAB)" 0

echo "== 7P1, 7M4: pools cap a band at 500000 and a greater band at 2000000"
wipe; creative
pool_at $AX $AZ 1000000
out_pool $AX $AZ on
drop_with "$Y.6" botania:mana_ring "\"botania:mana_item\":{mana:100000}" $AX $AZ
drop_with "$Y.6" botania:mana_ring_greater "\"botania:mana_item\":{mana:1500000}" $AX $AZ
long_wait 520
grab
same "7M4 a Band of Mana stops at 500000" "$(slot_mana botania:mana_ring)" 500000
same "7M4 a Greater Band of Mana stops at 2000000" "$(slot_mana botania:mana_ring_greater)" 2000000
same "7P1 the pool paid 400000 and 500000" "$(mana $AX $AZ)" 100000

echo "== 7P3: the wand HUD shows the tablet icon beside the arrow"
wipe; creative
pool_at $AX $AZ 500000
hold botania:twig_wand
ptp "$AX.5" $Y "$((AZ + 4)).5"; w 4
c look-at block $AX $Y $AZ up >/dev/null; w 6
shot s7-pool-wand.png
empty_hand; w 6
shot s7-pool-nowand.png
n=$(box_diff tests/results/s7-pool-wand.png tests/results/s7-pool-nowand.png 15 29 33 48)
if isnum "$n" && [ "$n" -gt 30 ]; then ok "7P3 the pool's own icon still draws at cx + 15 ($n px)"; else no "7P3 the pool's own icon still draws at cx + 15" "$n px"; fi
n=$(box_diff tests/results/s7-pool-wand.png tests/results/s7-pool-nowand.png -33 29 -15 48)
if isnum "$n" && [ "$n" -gt 30 ]; then ok "7P3 something draws at the tablet icon's place, cx - 31 ($n px)"; else no "7P3 something draws at the tablet icon's place, cx - 31" "$n px"; fi
skip "7P3 visual: the icon is the tablet (tests/results/s7-pool-wand.png)"
home

echo "== 7K1: a Dispersive spark charges a nearby player's mana items"
wipe; creative
put botania:mana_pool $AX $AZ; spark_on $AX $AZ dispersive; bmana $AX $AZ 1000000
ptp "$AX.5" $Y "$((AZ + 6)).5"; w 4
cmd "clear @s"
frozen
slot_set 0 botania:mana_ring; slot_set 9 $TAB
m0=$(mana $AX $AZ); step 1; m1=$(mana $AX $AZ)
same "7K1 one tick gives the first chargeable item (slot 0) 1000" "$(slot_mana 0)" 1000
same "7K1 and the tablet behind it nothing" "$(slot_mana 9)" 0
spent "7K1 the pool pays the 1000" "$m0" "$m1" 1000 1000
thaw
cmd "clear @s"; frozen
slot_set 0 botania:mana_mirror; slot_set 9 $TAB
step 1
same "7K1 a mirror takes nothing from a spark" "$(slot_mana 0)" 0
same "7K1 so the tablet behind it gets 1000" "$(slot_mana 9)" 1000
thaw
cmd "clear @s"; frozen
slot_set 103 $TAB
step 1
same "7K1 an item in an armour slot is charged too" "$(slot_mana 103)" 1000
thaw
cmd "clear @s"; frozen
slot_set 0 "${TAB}[botania:mana_item={creative:1b}]"; slot_set 1 $TAB
step 1
same "7K1 a creative tablet takes nothing, the plain one behind it does" "$(slot_mana 0)/$(slot_mana 1)" 0/1000
thaw
ptp "$AX.5" $Y "$((AZ + 14)).5"; w 4
cmd "clear @s"; frozen
slot_set 0 botania:mana_ring
step 3
same "7K1 a player 13 or more blocks away gets nothing" "$(slot_mana 0)" 0
thaw
cmd "clear @s"; home

echo "== 7R1, 7X1: Bands of Aura feed the first chargeable item from the inventory and the offhand"
wipe; creative
for e in aura_ring:50 aura_ring_greater:10; do
  cmd "clear @s"
  slot_set 0 "botania:${e%%:*}"; slot_set 1 $TAB
  aura_gain "7R1 ${e%%:*} gives a tablet 5 mana every ${e#*:} ticks" 1 "${e#*:}"
done
cmd "clear @s"
slot_set 20 botania:aura_ring; slot_set 1 $TAB
aura_gain "7X1 a Band of Aura anywhere in the main inventory works" 1 50
cmd "clear @s"
slot_set -106 botania:aura_ring; slot_set 1 $TAB
aura_gain "7X1 and one in the offhand" 1 50
cmd "clear @s"
slot_set 0 botania:mana_mirror; slot_set 1 botania:aura_ring
w 100
same "7R1 a band feeds nothing that cannot receive from an item" "$(slot_mana 0)" 0
check "7X1 the engine gap is written up" "$(cat docs/issues/accessory-slot.md 2>/dev/null)" "accessory"

skip "7X2 the port pays for every point that reaches damage_item; the Unbreaking roll is random and not observable"

echo "== 7B1: the Biscuit of Totality infuses and feeds"
wipe; creative
infuse 7B1 $BARE minecraft:cookie botania:mana_cookie 1 20000
wipe; survival
cmd "difficulty easy"
cmd "effect give @s minecraft:hunger 60 255 true"; w 100
cmd "effect clear @s"
slot_set 0 botania:mana_cookie
f0=$(data_value "entity @s foodLevel")
if isnum "$f0" && [ "$f0" -lt 20 ]; then ok "7B1 the player is hungry before eating (food $f0)"; else no "7B1 the player is hungry before eating" "food [$f0]"; fi
c select 1 >/dev/null; w 2
c use-item --hold 1.7 >/dev/null; w 40
same "7B1 the cookie is eaten" "$(inv_count botania:mana_cookie)" 0
same "7B1 its Saturation refills the food bar (20)" "$(data_value "entity @s foodLevel")" 20
cmd "difficulty peaceful"

echo "== 7B2, 7X4: Mana in a Bottle: seeds, effects and swigs"
wipe; survival
S11=$(bottle_seed 11); S4=$(bottle_seed 4); S6=$(bottle_seed 6); S10=$(bottle_seed 10); S13=$(bottle_seed 13); S2=$(bottle_seed 2)
S1=$(bottle_seed 1); S7=$(bottle_seed 7); S14=$(bottle_seed 14); S12=$(bottle_seed 12)
effect_on(){ test_count "entity @s[nbt={active_effects:[{id:\"minecraft:$1\"}]}]"; } # EFFECT
drink 6 "$S11"
same "7B2 seed $S11 is index 11: Night Vision" "$(effect_on night_vision)" 1
same "7B2 a swig leaves 5" "$(slot_data 0 '.components."botania:mana_bottle".swigsLeft')" 5
nseed=$(slot_data 0 '.components."botania:mana_bottle".randomSeed')
if [ "$nseed" != absent ] && [ "$nseed" != "$S11" ]; then ok "7B2 and draws a new seed ($nseed)"; else no "7B2 and draws a new seed" "seed [$nseed] was $S11"; fi
drink 6 "$S4"; same "7B2 index 4: Resistance (mega jump)" "$(effect_on resistance)" 1
w 160 # about 110 ticks in the air; `drink` clears effects, and without its Resistance the fall kills
float_between "7B2 and the drinker lands unhurt" "$(data_value "entity @s Health")" 20 20
drink 6 "$S6"; same "7B2 index 6: Absorption" "$(effect_on absorption)" 1
drink 6 "$S10"; same "7B2 index 10: Speed" "$(effect_on speed)" 1
drink 6 "$S13"; same "7B2 index 13: Nausea" "$(effect_on nausea)/$(effect_on blindness)" 1/1
drink 6 "$S2"
f=$(data_value "entity @s Fire"); if isnum "$f" && [ "$f" -gt 0 ]; then ok "7B2 index 2: set on fire (Fire $f)"; else no "7B2 index 2: set on fire" "Fire [$f]"; fi
w 100
cmd "setblock $AX $Y $((AZ + 6)) minecraft:air"; ptp "$AX.5" $Y "$((AZ + 6)).5"; w 4
drink 6 "$S1"; w 4
same "7B2 index 1: a water source at the player" "$(at_player "block ~ ~ ~ minecraft:water")" 1
cmd "setblock $AX $Y $((AZ + 6)) minecraft:air"; w 2
cmd "kill @e[type=minecraft:item]"
slot_set 5 minecraft:apple 3
drink 6 "$S7"; w 4
same "7B2 index 7: the inventory is dropped (apples)" "$(inv_count minecraft:apple)" 0
cmd "kill @e[type=minecraft:item]"
drink 6 "$S14"; w 4
same "7B2 index 14: the drinker's head drops (they may pick it up again)" "$(held_and_dropped minecraft:player_head 12)" 1
cmd "kill @e[type=minecraft:item]"
drink 1 "$S11"
same "7B2 the last swig leaves a glass bottle" "$(inv_count minecraft:glass_bottle)/$(inv_count botania:mana_bottle)" 1/0
drink 6 "$S12"
same "7X4 index 12 (Pixie Friend) still uses the swig" "$(slot_data 0 '.components."botania:mana_bottle".swigsLeft')" 5
same "7X4 and summons nothing yet" "$(entity_count "type=botania:pixie")" 0
skip "7B2 indices 0, 3, 5, 8 and 9 (random motion, mini explosion, random health, neck, highest block) are random or not observable"
nocheck "7B2 no panic while drinking" "$(grep -i 'panicked' "$GAMELOG")" "panicked"
wipe; creative
infuse 7B2 $BARE minecraft:glass_bottle botania:mana_bottle 1 5000

echo "== 7B3: the bottle's model follows the swigs taken"
wipe; creative
c look 0 -90 >/dev/null; c select 9 >/dev/null
for n in 6 5 4 3 2 1; do
  slot_set 0 "botania:mana_bottle[botania:mana_bottle={swigsLeft:$n,randomSeed:1L}]"; w 6
  shot "s7-bottle-swigs-$n.png"
done
for n in 5 3 1; do
  if pictures_differ tests/results/s7-bottle-swigs-6.png "tests/results/s7-bottle-swigs-$n.png"; then ok "7B3 the icon with $n swigs left differs from the full bottle"; else no "7B3 the icon with $n swigs left differs from the full bottle" "identical frames"; fi
done
skip "7B3 visual: mana_bottle_1 to _5 in order (tests/results/s7-bottle-swigs-*.png)"
c look 0 0 >/dev/null

echo "== 7Q1: string, quartz, cobweb and the deconstruct recipe"
wipe; creative
infuse 7Q1 $BARE minecraft:string botania:mana_string 1 1250
infuse 7Q1 $BARE minecraft:quartz botania:quartz_mana 1 250
infuse 7Q1 $ALC botania:mana_quartz botania:quartz_mana 4 25
for r in chiseled_mana_quartz mana_quartz_pillar mana_quartz_slab mana_quartz_stairs; do
  same "7Q1 stonecutting turns mana quartz into $r (recipe)" "$(recipe_known "botania:stonecutting/mana_quartz_to_$r")" yes
done
for b in mana_quartz chiseled_mana_quartz mana_quartz_pillar mana_quartz_slab mana_quartz_stairs; do
  wipe; survival
  set_at "botania:$b" $AX $AZ
  hold minecraft:iron_pickaxe
  mine $AX $AZ
  same "7Q1 $b is mined with a pickaxe and drops itself" "$(held_and_dropped "botania:$b" 12)" 1
done

echo "== 7A1: armour stats"
wipe; creative
ARMOUR=(manasteel:helmet:103:176:2 manasteel:chestplate:102:256:6 manasteel:leggings:101:240:5 manasteel:boots:100:208:2
        manaweave:helmet:103:55:1 manaweave:chestplate:102:80:3 manaweave:leggings:101:75:2 manaweave:boots:100:65:1)
for e in "${ARMOUR[@]}"; do
  IFS=: read -r mat piece slot dur pts <<< "$e"
  same "7A1 ${mat}_$piece has $dur uses" "$(default_is "botania:${mat}_$piece" minecraft:max_damage "$dur")" 1
  cmd "clear @s"
  slot_set "$slot" "botania:${mat}_$piece"; w 3
  same "7A1 ${mat}_$piece gives $pts armour points" "$(attr_value minecraft:armor)" "$pts"
  same "7A1 and no toughness" "$(attr_value minecraft:armor_toughness)" 0
done
cmd "clear @s"; wear manasteel; w 3
same "7A1 the full Manasteel set gives 15" "$(attr_value minecraft:armor)" 15
cmd "clear @s"; wear manaweave; w 3
same "7A1 the full Manaweave set gives 7" "$(attr_value minecraft:armor)" 7
skip "7A1 the equip sounds botania:equip_manasteel and equip_manaweave are not observable through sunrise-ctl"

echo "== 7A2: armour repairs and pays with mana"
for e in manasteel:140:70 manaweave:60:30; do
  IFS=: read -r mat rep pay <<< "$e"
  wipe; creative
  slot_set 1 "$(with_mana $TAB 100000)"; slot_set 102 "botania:${mat}_chestplate[minecraft:damage=5]"; w 12
  same "7A2 the worn ${mat}_chestplate repairs its 5 damaged points" "$(slot_damage 102)" 0
  spent "7A2 and pays $rep a point" 100000 "$(slot_mana 1)" $((rep * 5)) $((rep * 5))
  slot_set 102 "botania:${mat}_chestplate[minecraft:damage=50]"
  per_tick "7A2 the worn ${mat}_chestplate" 102
  wipe; survival
  slot_set 102 "botania:${mat}_chestplate"; slot_set 1 "$(with_mana $TAB 100000)"; w 3
  cmd "damage @s 4 minecraft:mob_attack"; w 6
  same "7A2 a hit costs the ${mat}_chestplate no durability with mana" "$(slot_damage 102)" 0
  spent "7A2 and $pay mana a point" 100000 "$(slot_mana 1)" "$pay" "$pay"
  wipe; survival
  slot_set 102 "botania:${mat}_chestplate"; w 3
  cmd "damage @s 4 minecraft:mob_attack"; w 6
  same "7A2 with no mana the ${mat}_chestplate takes 1 damage" "$(slot_damage 102)" 1
done

echo "== 7A5: Manaweave is freeze immune"
check "7A5 the tag lists the Manaweave pieces" "$(cat data/minecraft/tags/item/freeze_immune_wearables.json 2>/dev/null)" "manaweave_boots"
wipe; survival
slot_set 100 botania:manaweave_boots; w 3
same "7A5 the boots are in #minecraft:freeze_immune_wearables" "$(test_count "items entity @s armor.feet #minecraft:freeze_immune_wearables")" 1
freeze_health(){ # BOOTS: health of a survival player after 280 ticks in powder snow (`TicksFrozen` is not readable at this pin)
  wipe; survival
  cmd "effect give @s minecraft:instant_health 1 10"; w 5
  slot_set 100 "$1"
  cmd "setblock $AX $Y $((AZ + 6)) minecraft:powder_snow"; ptp "$AX.5" $Y "$((AZ + 6)).5"; w 280
  data_value "entity @s Health"
}
cmd "difficulty easy"; cmd "gamerule natural_health_regeneration false" # peaceful and regeneration would heal the freeze damage
f=$(freeze_health minecraft:iron_boots)
float_between "7A5 control: in iron boots the player freezes and is hurt" "$f" 1 19
f=$(freeze_health botania:manaweave_boots)
float_between "7A5 Manaweave boots keep the player from freezing" "$f" 20 20
cmd "gamerule natural_health_regeneration true"; cmd "difficulty peaceful"

echo "== 7X3: Manaweave boots do not walk on powder snow (engine gap G2)"
sink_y(){ # BOOTS: the y a survival player settles at over a two-block column of powder snow
  wipe; survival
  slot_set 100 "$1"
  cmd "setblock $AX $((Y - 1)) $AZ minecraft:powder_snow"; cmd "setblock $AX $Y $AZ minecraft:powder_snow"; w 3
  ptp "$AX.5" "$((Y + 1)).2" "$AZ.5"; w 40
  read -r _ py _ <<< "$(entity_pos "type=minecraft:player,limit=1")"
  echo "$py"
}
py=$(sink_y minecraft:leather_boots)
float_between "7X3 control: leather boots stand on powder snow" "$py" $((Y + 1)).0 $((Y + 2)).0
py=$(sink_y botania:manaweave_boots)
float_between "7X3 Manaweave boots sink into powder snow (no hook, G2)" "$py" $((Y - 2)).0 $Y.9
check "7X3 the engine gap is written up" "$(cat docs/issues/powder-snow-walking.md 2>/dev/null)" "powder"

echo "== 7A4: the armour renders with the jar models"
wipe; creative
cmd "summon minecraft:armor_stand $((AX - 2)).5 $Y $AZ.5 {Tags:[\"bt_ms\"]}"
cmd "summon minecraft:armor_stand $((AX + 2)).5 $Y $AZ.5 {Tags:[\"bt_mw\"]}"; w 4
for e in head:helmet chestplate:chestplate legs:leggings feet:boots; do
  s=${e%%:*}; p=${e#*:}; [ "$s" = chestplate ] && s=chest
  cmd "item replace entity @e[type=minecraft:armor_stand,tag=bt_ms,limit=1] armor.$s with botania:manasteel_$p"
  cmd "item replace entity @e[type=minecraft:armor_stand,tag=bt_mw,limit=1] armor.$s with botania:manaweave_$p"
done
w 6
ptp "$AX.5" $Y "$((AZ + 5)).5"; w 4; c look-at $AX.5 $((Y + 1)).0 $AZ.5 >/dev/null; w 6
shot s7-armor-stands.png
ptp "$((AX - 2)).5" $Y "$((AZ + 3)).5"; w 4; c look-at "$((AX - 2)).5" "$Y.9" $AZ.5 >/dev/null; w 6
shot s7-armor-manasteel.png
ptp "$((AX + 2)).5" $Y "$((AZ + 3)).5"; w 4; c look-at "$((AX + 2)).5" "$Y.9" $AZ.5 >/dev/null; w 6
shot s7-armor-manaweave.png
if pictures_differ tests/results/s7-armor-manasteel.png tests/results/s7-armor-manaweave.png; then ok "7A4 the two sets draw differently"; else no "7A4 the two sets draw differently" "identical frames"; fi
nocheck "7A4 no missing texture for the armour at load" "$(grep -i "missing texture" "$GAMELOG" | grep -iE 'armor|manaweave|manasteel')" "botania"
skip "7A4 visual: the 64x128 Manasteel and Manaweave models and textures (tests/results/s7-armor-*.png)"
home

echo "== 7M6: tablets draw on the player's hips"
wipe; creative
hud
c select 9 >/dev/null; w 4
c key f5 tap >/dev/null; w 2; c key f5 tap >/dev/null; w 6
shot s7-hip-none.png
slot_set 0 $TAB; slot_set 1 $TAB; w 6
shot s7-hip-tablets.png
n=$(box_diff tests/results/s7-hip-tablets.png tests/results/s7-hip-none.png -160 -120 160 120)
if isnum "$n" && [ "$n" -gt 150 ]; then ok "7M6 two tablets in the inventory change the player's model ($n px)"; else no "7M6 two tablets in the inventory change the player's model" "$n px"; fi
c key f5 tap >/dev/null; w 4; hud
skip "7M6 visual: the tablets sit on the right and left hip (tests/results/s7-hip-tablets.png)"

echo "== 7L1: the Lexica has the slice-7 entries and pool pages"
wipe
ENTRIES=assets/botania/lexicon/entries
BOOK_ENTRIES=(mana/mana_tablet mana/mana_mirror baubles/mana_ring baubles/aura_ring tools/mana_gear tools/manaweave tools/glass_pick)
for e in tools baubles; do
  if [ -f "assets/botania/lexicon/categories/$e.json" ]; then ok "7L1 the book ships the $e category"; else no "7L1 the book ships the $e category" "missing"; fi
done
for e in "${BOOK_ENTRIES[@]}"; do
  if [ -f "$ENTRIES/$e.json" ]; then ok "7L1 the book ships $e"; else no "7L1 the book ships $e" "$ENTRIES/$e.json is missing"; fi
done
for k in pool7 pool12 pool13; do check "7L1 the pool entry has the $k page" "$(grep -s "botania.page.$k" $ENTRIES/mana/pool.json)" "$k"; done
check "7L1 the ring entry says it works from the inventory" "$(grep -s 'manaRing0' $ENTRIES/baubles/mana_ring.json)" "manaRing0"
nocheck "7L1 no book file was skipped at load" "$(grep -F '[botania] lexicon:' "$GAMELOG")" "skipped"
for e in "${BOOK_ENTRIES[@]}"; do
  [ -f "$ENTRIES/$e.json" ] && book_entry 7L1 s7 "${e%/*}" "${e#*/}"
done
book_entry 7L1 s7 mana pool
c close >/dev/null 2>&1; w 6
skip "7L1 visual: jar text and recipe pages (tests/results/s7-book-*.png)"

echo "== left for phase 2"
wipe; creative
RX=6; BZ=6
pool_at $RX $BZ 250000
out_pool $RX $BZ on
hold botania:mana_mirror; click_top $RX $BZ sneak; home
slot_set 1 "$(with_mana $TAB 123456)"; slot_set 2 "${TAB}[botania:mana_item={creative:1b}]"
slot_set 3 "botania:mana_bottle[botania:mana_bottle={swigsLeft:3,randomSeed:99L}]"
w 10
save_and_relaunch
w 40
c options-set chatVisibility 2 >/dev/null
same "7M2 a tablet's mana survives the restart" "$(slot_mana 1)" 123456
same "7M2 and the creative flag" "$(slot_data 2 '.components."botania:mana_item".creative')" 1
same "7B2 a bottle's swigs survive" "$(slot_data 3 '.components."botania:mana_bottle".swigsLeft')" 3
same "7B2 and its seed" "$(slot_data 3 '.components."botania:mana_bottle".randomSeed')" 99
check "7M3 the mirror is still bound" "$(slot_data 0 '.components."botania:mana_item".pos')" "6, *100, *6"
w 10
same "7M3 and mirrors the pool again" "$(slot_mana 0)" "$(mana $RX $BZ)"
same "7P1 the pool is still outputting" "$(parse outputting "$(info $RX $BZ)")" true
frozen
pool_drop $TAB $RX $BZ
step 2
m0=$(mana $RX $BZ); step 3; m1=$(mana $RX $BZ)
spent "7P1 and charges a tablet after the restart" "$m0" "$m1" 3000 3000
thaw
nocheck "7M1 no missing botania texture over the whole run" "$(grep -i "missing texture" "$GAMELOG" | grep -i botania)" "botania"

c options-set chatVisibility 0 >/dev/null
shutdown
ingame_finish
