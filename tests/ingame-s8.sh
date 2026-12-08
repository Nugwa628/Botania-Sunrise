#!/bin/bash
# Botania slice 8 in game: Elven Gateway Core and trades, Natura Pylon, Elven spreader, Wand of the Elven Forest, Pixie, elementium gear, Rod of the Bifrost, dreamwood and decor, Lexica (docs/slices/s8.md §10).
# shellcheck source=tests/lib/ingame-common.sh
source "$(dirname "$0")/lib/ingame-common.sh"
ingame_init 8

# One arena (x, z 0..40, blocks at Y), wiped between cases so no item, pool or pixie reaches into the next one.
AX=20; AZ=20; CTX=38; CTZ=36
PX=$AX; PZ=$AZ                                  # the gateway core
PYX=("$((PX - 4))" "$((PX + 4))" "$PX")               # up to three Natura pylons, each on a pool, all inside the core's 5-block cube
PYZ=("$((PZ + 3))" "$((PZ + 3))" "$((PZ + 5))")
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
drawn(){ # LABEL HEX TOL "BOX" MIN WITH WITHOUT: the colour fills over MIN pixels of BOX in one shot and under a tenth of that in the other
  local a b box
  read -ra box <<< "$4"
  a=$(px_near "tests/results/$6" "$2" "$3" "${box[@]}"); b=$(px_near "tests/results/$7" "$2" "$3" "${box[@]}")
  if isnum "$a" && isnum "$b" && [ "$a" -gt "$5" ] && [ "$b" -lt $(($5 / 10)) ]; then ok "$1 ($a px against $b)"; else no "$1" "got $a px against $b, want over $5 against under $(($5 / 10))"; fi
}
field(){ parse "$1" "$(info "$2" "$3")"; }                          # KEY X Z
table(){ put minecraft:crafting_table $CTX $CTZ; }
infuse(){ # ROW UNDER INPUT OUTPUT COUNT MANA: INPUT thrown into a pool of 100000 over UNDER becomes COUNT x OUTPUT for MANA
  local under=${2#*:}
  air_at $AX $AZ; cmd "setblock $AX $((Y - 1)) $AZ $2"
  cmd "kill @e[type=minecraft:item]"; pool_at $AX $AZ 100000; w 8
  pool_drop "$3" $AX $AZ; w 12
  same "$1 ${3#*:} over $under becomes $5 x ${4#*:}" "$(dropped "$4" 30)" "$5"
  spent "$1 ${3#*:} over $under costs $6" 100000 "$(mana $AX $AZ)" "$6" "$6"
}
items_of(){ entity_count "type=minecraft:item,nbt={Item:{id:\"$1\"}}"; } # ITEM: item entities of ITEM, read on the server so it also works under `tick freeze`
mine(){ ptp "$1.5" $Y "$(($2 + 2)).5"; w 3; c break "$1" $Y "$2" >/dev/null; w 2; } # X Z: break the block at X Y Z with the held item
use_at(){ set_at "$1" $AX $AZ; ptp "$AX.5" $Y "$((AZ + 2)).5"; w 3; use_on_block $AX $Y $AZ "${2:-up}"; } # BLOCK [FACE]: put BLOCK at AX AZ and right-click it with the held item
click_point(){ # X Z PY PZ: right-click the block at X Y Z with the crosshair on (X+.5, PY, PZ), from 2.5 south
  ptp "$1.5" $Y "$(($2 + 2)).5"; w 3
  c look-at "$1.5" "$3" "$4" >/dev/null; w 2
  target_is "$1" "$Y" "$2" || no "SETUP crosshair on $1 $Y $2" "$(c looking-at | head -c 200)"
  c mouse right click >/dev/null; w 4
}
cell_is(){ test_count "block $1 $2 $3 $4"; } # X Y Z BLOCK-OR-TAG: 1 when the block at X Y Z is that

# ---- The gateway: a frame along AXIS (x opens as on_z, z as on_x) around the core at PX Y PZ, pools and Natura pylons beside it.
fb(){ if [ "$FAX" = x ]; then cmd "setblock $((PX + $1)) $((Y + $2)) $PZ $3"; else cmd "setblock $PX $((Y + $2)) $((PZ + $1)) $3"; fi; } # OFFSET DY BLOCK
frame(){ # AXIS: the s8.md §1.2 frame, 8 livingwood logs and 3 glimmering ones, the 3 x 3 inside left empty
  local dh dy log=botania:livingwood_log glow=botania:glimmering_livingwood_log
  FAX=$1
  for dh in -1 1; do fb $dh 0 $log; fb $dh 4 $log; done
  fb 0 4 $glow
  for dy in 1 3; do fb -2 $dy $log; fb 2 $dy $log; done
  fb -2 2 $glow; fb 2 2 $glow
  fb 0 0 botania:alfheim_portal
  w 2
}
pylon_on(){ pool_at "$1" "$2" "$3"; cmd "setblock $1 $((Y + 1)) $2 botania:natura_pylon"; w 2; } # X Z MANA: a Natura pylon on a pool
pyl_info(){ bt info "$1" $((Y + 1)) "$2"; }                                                   # X Z: the pylon standing on the pool at X Y Z
pyl_field(){ parse "$1" "$(pyl_info "$2" "$3")"; }                                           # KEY X Z
pyl_lit(){ echo "$(pyl_field activated "${PYX[0]}" "${PYZ[0]}")/$(pyl_field activated "${PYX[1]}" "${PYZ[1]}")"; } # the first two pylons
pfield(){ parse "$1" "$(info $PX $PZ)"; }                                                     # KEY: of the core
wand_core(){ # AXIS: right-click the core with the wand in the hand, from its open side
  if [ "$1" = x ]; then click_top $PX $PZ
  else
    ptp "$((PX + 2)).5" $Y "$PZ.5"; w 3
    c look-at block $PX $Y $PZ up >/dev/null; w 2
    target_is $PX $Y $PZ || no "SETUP crosshair on the core" "$(c looking-at | head -c 200)"
    c mouse right click >/dev/null; w 4
  fi
  home
}
gate(){ # AXIS MANA...: wipe, build the frame, one Natura pylon over a pool of MANA for each MANA, the wand in hand (not yet used)
  local ax=$1 i=0 m
  shift
  wipe; creative
  frame "$ax"
  for m in "$@"; do pylon_on "${PYX[$i]}" "${PYZ[$i]}" "$m"; i=$((i + 1)); done
  hold "${WAND:-botania:twig_wand}"
}
open_gate(){ gate "$@"; wand_core "$1"; } # AXIS MANA...: gate, then wand the core
step_to(){ # TICKS: freeze, then step until the core's ticksOpen is TICKS
  local t
  frozen
  t=$(pfield ticksOpen)
  if isnum "$t" && [ "$t" -le "$1" ]; then [ "$t" -lt "$1" ] && step $(($1 - t))
  else no "SETUP the core's ticksOpen is already past $1" "ticksOpen [$t]"; fi
}
toss(){ drop_y "$((Y + 1)).5" "$1" $PX $PZ "${2:-1}"; } # ITEM [COUNT]: an item entity inside the core's 3 x 3
pools_paid(){ # LABEL PAID MANA...: the pools under PYX/PYZ, in order, each paid PAID out of its starting MANA
  local label=$1 want=$2 i=0 m
  shift 2
  for m in "$@"; do spent "$label (pool $((i + 1)))" "$m" "$(mana "${PYX[$i]}" "${PYZ[$i]}")" "$want" "$want"; i=$((i + 1)); done
}

launch fresh
ingame_platform -2 -2 44 44 $AX $((AZ + 12))
c options-set chatVisibility 2 >/dev/null  # chat would cover the HUD box; restored before the shutdown
cmd "gamerule spawn_mobs false"
wipe

echo "== 8D1: the slice-8 content registers with jar names, textures and recipes"
nocheck "8D1 no missing botania texture at load" "$(grep -i "missing texture" "$GAMELOG" | grep -i botania)" "botania"
NAMES=("alfheim_portal:Elven Gateway Core" "natura_pylon:Natura Pylon" "elven_spreader:Elven Mana Spreader"
       "glimmering_livingwood_log:Glimmering Livingwood Log" "glimmering_livingwood:Glimmering Livingwood"
       "glimmering_stripped_livingwood_log:Glimmering Stripped Livingwood Log" "glimmering_stripped_livingwood:Glimmering Stripped Livingwood"
       "dreamwood_log:Dreamwood Log" "dreamwood:Dreamwood" "stripped_dreamwood_log:Stripped Dreamwood Log" "stripped_dreamwood:Stripped Dreamwood"
       "glimmering_dreamwood_log:Glimmering Dreamwood Log" "glimmering_dreamwood:Glimmering Dreamwood"
       "glimmering_stripped_dreamwood_log:Glimmering Stripped Dreamwood Log" "glimmering_stripped_dreamwood:Glimmering Stripped Dreamwood"
       "dreamwood_planks:Dreamwood Planks" "dreamwood_planks_stairs:Dreamwood Plank Stairs" "dreamwood_planks_slab:Dreamwood Plank Slab"
       "mossy_dreamwood_planks:Mossy Dreamwood Planks" "framed_dreamwood:Framed Dreamwood Planks" "pattern_framed_dreamwood:Pattern Framed Dreamwood Planks"
       "dreamwood_stairs:Dreamwood Stairs" "dreamwood_slab:Dreamwood Slab" "dreamwood_wall:Dreamwood Wall"
       "stripped_dreamwood_stairs:Stripped Dreamwood Stairs" "stripped_dreamwood_slab:Stripped Dreamwood Slab" "stripped_dreamwood_wall:Stripped Dreamwood Wall"
       "dreamwood_fence:Dreamwood Fence" "dreamwood_fence_gate:Dreamwood Fence Gate" "dreamwood_twig:Dreamwood Twig" "dreamwood_wand:Wand of the Elven Forest"
       "elementium_ingot:Elementium Ingot" "elementium_nugget:Elementium Nugget" "elementium_block:Block of Elementium"
       "elementium_pickaxe:Elementium Pickaxe" "elementium_shovel:Elementium Shovel" "elementium_axe:Elementium Axe" "elementium_hoe:Elementium Hoe"
       "elementium_sword:Elementium Sword" "elementium_shears:Elementium Shears" "elementium_helmet:Elementium Helmet"
       "elementium_chestplate:Elementium Chestplate" "elementium_leggings:Elementium Leggings" "elementium_boots:Elementium Boots"
       "pixie_dust:Pixie Dust" "dragonstone:Dragonstone" "dragonstone_block:Block of Dragonstone" "quartz_elven:Elven Quartz"
       "elf_quartz:Block of Elven Quartz" "chiseled_elf_quartz:Chiseled Elven Quartz Block" "elf_quartz_pillar:Pillar Elven Quartz Block"
       "elf_quartz_slab:Elven Quartz Slab" "elf_quartz_stairs:Elven Quartz Stairs" "mana_glass:Managlass" "mana_glass_pane:Managlass Pane"
       "elf_glass:Alfglass" "elf_glass_pane:Alfglass Pane" "bifrost_perm:Bifrost Block" "bifrost_pane:Bifrost Pane" "rainbow_rod:Rod of the Bifrost"
       "shimmerrock:Shimmerrock" "shimmerrock_slab:Shimmerrock Slab" "shimmerrock_stairs:Shimmerrock Stairs" "shimmerwood_planks:Shimmerwood Planks"
       "shimmerwood_planks_slab:Shimmerwood Plank Slab" "shimmerwood_planks_stairs:Shimmerwood Plank Stairs")
same "8D1 66 slice-8 items are named (the temporary bifrost block has no item)" "${#NAMES[@]}" 66
for e in "${NAMES[@]}"; do cmd "clear @s"; gives_as 8D1 "botania:${e%%:*}" "${e#*:}"; done
cmd "clear @s"
frozen
cmd "setblock $AX $Y $AZ botania:bifrost"
same "8D1 the temporary bifrost block places" "$(cell_is $AX $Y $AZ botania:bifrost)" 1
thaw
same "8D1 and with no time left it goes on its first tick" "$(cell_is $AX $Y $AZ minecraft:air)" 1
r=$(say "summon botania:pixie $AX.5 $((Y + 2)) $AZ.5 {UUID:[I;8,0,0,1]}")
if echo "$r" | grep -q '"success": *true'; then ok "8D1 botania:pixie summons"; else no "8D1 botania:pixie summons" "$r"; fi
cmd "kill @e[type=botania:pixie]"
RECIPES=(alfheim_portal natura_pylon elven_spreader dreamwood_twig dreamwood_wand rainbow_rod bifrost_perm bifrost_pane fabulous_pool fabulous_pool_upgrade
         elementium_pickaxe elementium_shovel elementium_axe elementium_hoe elementium_sword elementium_shears
         elementium_helmet elementium_chestplate elementium_leggings elementium_boots elementium_block dragonstone_block
         conversions/elementium_from_nuggets conversions/elementium_to_nuggets conversions/elementium_block_deconstruct conversions/dragonstone_block_deconstruct
         elf_quartz chiseled_elf_quartz elf_quartz_pillar elf_quartz_slab elf_quartz_stairs slab_recombine/elf_quartz
         stonecutting/elf_quartz_to_chiseled_elf_quartz stonecutting/elf_quartz_to_elf_quartz_pillar
         stonecutting/elf_quartz_to_elf_quartz_slab stonecutting/elf_quartz_to_elf_quartz_stairs
         stonecutting/shimmerrock_to_shimmerrock_slab stonecutting/shimmerrock_to_shimmerrock_stairs
         mana_glass_pane elf_glass_pane shimmerrock shimmerrock_slab shimmerrock_stairs shimmerwood_planks shimmerwood_planks_slab shimmerwood_planks_stairs
         mana_infusion/mana_glass mana_infusion/elf_quartz_deconstruct petal_apothecary/kekimurus runic_altar/head
         spark_upgrade_dispersive spark_upgrade_dominant spark_upgrade_recessive spark_upgrade_isolated spark_changer conjuration_catalyst
         elven_trade/dreamwood elven_trade/dreamwood_log elven_trade/elementium elven_trade/elementium_block elven_trade/pixie_dust elven_trade/dragonstone
         elven_trade/dragonstone_block elven_trade/elf_quartz elven_trade/elf_glass elven_trade/diamond_return elven_trade/diamond_block_return
         elven_trade/iron_return elven_trade/iron_block_return elven_trade/ender_pearl_return elven_trade/lexicon_elven)
for r in "${RECIPES[@]}"; do same "8D1 the recipe manager has botania:$r" "$(recipe_known "botania:$r")" yes; done
same "8D1 the 14 elven trades and the Lexica trade ship" "$(find data/botania/recipe/elven_trade -name '*.json' 2>/dev/null | wc -l)" 15
for r in kekimurus fabulous_pool spark_upgrade_dispersive spark_upgrade_dominant spark_upgrade_recessive spark_upgrade_isolated spark_changer conjuration_catalyst; do
  same "8D1 (5X1, 5X2, 6X1) a shipped recipe makes botania:$r" "$([ "$(makes "botania:$r")" -ge 1 ] && echo yes || echo no)" yes
done
for r in agricarnation_chibi bellethorn_chibi bubbell_chibi clayconia_chibi hopperhock_chibi jiyuulia_chibi marimorphosis_chibi rannuncarpus_chibi \
         solegnolia_chibi tangleberrie_chibi hydroangeas_motif blaze_quartz_deconstruct dark_quartz_deconstruct lavender_quartz_deconstruct \
         red_quartz_deconstruct sunny_quartz_deconstruct; do
  same "8D1 (6X2) the 16 recipes still deferred stay out: botania:mana_infusion/$r" "$(recipe_known "botania:mana_infusion/$r")" no
done
same "8D1 the 17 runic altar recipes include the head recipe" "$(find data/botania/recipe/runic_altar -name '*.json' | wc -l)/$(find data/botania/recipe/runic_altar -name head.json | wc -l)" 17/1

echo "== 8D2: dreamwood and glimmering families craft, strip, glow and carry their tags"
wipe; table
WOOD=(glimmering_livingwood_log glimmering_livingwood glimmering_livingwood_from_log glimmering_stripped_livingwood_log glimmering_stripped_livingwood
      glimmering_stripped_livingwood_from_log dreamwood dreamwood_planks dreamwood_planks_stairs dreamwood_planks_slab mossy_dreamwood_planks
      mossy_dreamwood_planks_vine framed_dreamwood pattern_framed_dreamwood dreamwood_stairs dreamwood_slab dreamwood_wall stripped_dreamwood
      stripped_dreamwood_stairs stripped_dreamwood_slab stripped_dreamwood_wall dreamwood_fence dreamwood_fence_gate glimmering_dreamwood
      glimmering_dreamwood_log glimmering_dreamwood_from_log glimmering_stripped_dreamwood glimmering_stripped_dreamwood_log
      glimmering_stripped_dreamwood_from_log dreamwood_twig slab_recombine/dreamwood slab_recombine/dreamwood_planks)
for r in "${WOOD[@]}"; do craft_data 8D2 "$r"; done
creative
for g in glimmering_livingwood_log glimmering_livingwood \
         glimmering_dreamwood_log glimmering_dreamwood; do
  set_at "botania:$g" $AX $AZ; w 4
  same "8D2 $g gives off light 12" "$(block_light $AX $Y $AZ)" 12
done
for g in glimmering_stripped_livingwood_log glimmering_stripped_livingwood \
         glimmering_stripped_dreamwood_log glimmering_stripped_dreamwood; do
  set_at "botania:$g" $AX $AZ; w 4
  same "8D2 $g gives off light 8" "$(block_light $AX $Y $AZ)" 8
done
for g in livingwood_log dreamwood_log dreamwood_planks; do
  set_at "botania:$g" $AX $AZ; w 4
  same "8D2 $g gives off no light" "$(block_light $AX $Y $AZ)" 0
done
air_at $AX $AZ
tagged(){ set_at "$1" $AX $AZ; same "8D2 ${1#*:} is in #$2" "$(cell_is $AX $Y $AZ "#$2")" 1; } # BLOCK TAG
tagged botania:glimmering_livingwood_log botania:glimmering_livingwood_logs
tagged botania:glimmering_livingwood_log botania:livingwood_logs
tagged botania:glimmering_stripped_livingwood botania:livingwood_logs
tagged botania:dreamwood_log botania:dreamwood_logs
tagged botania:glimmering_dreamwood_log botania:glimmering_dreamwood_logs
tagged botania:glimmering_dreamwood_log botania:dreamwood_logs
tagged botania:stripped_dreamwood botania:dreamwood_logs
tagged botania:dreamwood_log minecraft:logs
tagged botania:dreamwood_planks minecraft:planks
tagged botania:dreamwood_stairs minecraft:wooden_stairs
tagged botania:dreamwood_fence minecraft:wooden_fences
air_at $AX $AZ
strip(){ # BLOCK WANT: an iron axe turns BLOCK into WANT (Blocks.addAxeStripping)
  survival; hold minecraft:iron_axe
  use_at "$1" up
  check "8D2 an iron axe strips ${1#*:} to ${2#*:}" "$(block_state $AX $Y $AZ)" "$2"
}
strip botania:glimmering_livingwood_log botania:glimmering_stripped_livingwood_log
strip botania:glimmering_livingwood botania:glimmering_stripped_livingwood
strip botania:dreamwood_log botania:stripped_dreamwood_log
strip botania:dreamwood botania:stripped_dreamwood
strip botania:glimmering_dreamwood_log botania:glimmering_stripped_dreamwood_log
strip botania:glimmering_dreamwood botania:glimmering_stripped_dreamwood
strip botania:dreamwood_stairs botania:stripped_dreamwood_stairs
strip botania:dreamwood_slab botania:stripped_dreamwood_slab
strip botania:dreamwood_wall botania:stripped_dreamwood_wall
strip botania:livingwood_log botania:stripped_livingwood_log
for b in dreamwood_log dreamwood_planks dreamwood_slab dreamwood_fence_gate glimmering_dreamwood stripped_dreamwood_wall; do
  wipe; survival
  set_at "botania:$b" $AX $AZ
  hold minecraft:iron_axe
  mine $AX $AZ
  same "8D2 $b is mined with an axe and drops itself" "$(held_and_dropped "botania:$b" 12)" 1
done

echo "== 8D3: elf quartz, glass, shimmer families, materials; the Managlass infusion and the quartz deconstruction"
wipe; creative; table
DECOR=(dragonstone_block conversions/dragonstone_block_deconstruct elementium_block conversions/elementium_from_nuggets conversions/elementium_to_nuggets
       conversions/elementium_block_deconstruct elf_quartz chiseled_elf_quartz elf_quartz_pillar elf_quartz_slab elf_quartz_stairs slab_recombine/elf_quartz
       mana_glass_pane elf_glass_pane bifrost_pane shimmerrock shimmerrock_slab shimmerrock_stairs shimmerwood_planks shimmerwood_planks_slab
       shimmerwood_planks_stairs slab_recombine/shimmerrock slab_recombine/shimmerwood_planks)
for r in "${DECOR[@]}"; do craft_data 8D3 "$r"; done
creative
for r in elf_quartz_to_chiseled_elf_quartz elf_quartz_to_elf_quartz_pillar elf_quartz_to_elf_quartz_slab elf_quartz_to_elf_quartz_stairs; do
  same "8D3 stonecutting $r is known" "$(recipe_known "botania:stonecutting/$r")" yes
done
infuse 8D3 $BARE minecraft:glass botania:mana_glass 1 150
infuse 8D3 $ALC botania:elf_quartz botania:quartz_elven 4 25
for b in elf_quartz chiseled_elf_quartz elf_quartz_pillar elf_quartz_slab elf_quartz_stairs shimmerrock shimmerrock_slab shimmerrock_stairs dragonstone_block elementium_block; do
  wipe; survival
  set_at "botania:$b" $AX $AZ
  hold minecraft:iron_pickaxe
  mine $AX $AZ
  same "8D3 $b is mined with a pickaxe and drops itself" "$(held_and_dropped "botania:$b" 12)" 1
done
wipe; creative
set_at botania:mana_glass $AX $AZ; set_at botania:elf_glass $((AX + 2)) $AZ; set_at botania:bifrost_perm $((AX + 4)) $AZ
ptp "$AX.5" $Y "$((AZ + 6)).5"; w 4; c look-at "$((AX + 2)).5" "$Y.5" "$AZ.5" >/dev/null; w 6
shot s8-glass.png
skip "8D3 visual: Managlass, Alfglass and the permanent bifrost block render translucent, with no suffocation and no mob spawns (tests/results/s8-glass.png)"
home

echo "== 8W1: the Wand of the Elven Forest crafts from dreamwood twigs and works as the wand"
wipe; creative; table
wand_field(){ data_value "entity @s Inventory[{id:\"botania:dreamwood_wand\"}].components.\"botania:wand\".$1" | sed 's/^absent$/0/'; } # KEY
craft_table_cells 8W1 "craft a wand from a white and a red petal + 3 dreamwood twigs" botania:dreamwood_wand 1 \
  "101=botania:white_petal" "102=botania:dreamwood_twig" "104=botania:dreamwood_twig" "105=botania:red_petal" "106=botania:dreamwood_twig"
same "8W1 the crafted wand's color1 is the first petal's (white = 0)" "$(wand_field color1)" 0
same "8W1 the crafted wand's color2 is the second petal's (red = 14)" "$(wand_field color2)" 14
same "8W1 the Wand of the Forest recipe still makes the plain wand, one recipe each" "$(makes botania:twig_wand)/$(makes botania:dreamwood_wand)" 1/1
same "8W1 the wand is RARE (its default rarity), as the Wand of the Forest is" "$(default_is botania:dreamwood_wand minecraft:rarity rare)/$(default_is botania:twig_wand minecraft:rarity rare)" 1/1
same "8W1 control: a dreamwood twig is not" "$(default_is botania:dreamwood_twig minecraft:rarity rare)" 0
wipe; creative
pool_at $AX $AZ 123000
hold botania:dreamwood_wand
click_top $AX $AZ sneak; home
same "8W1 a sneak-click with the elven wand makes the pool output, as the plain wand does" "$(parse outputting "$(info $AX $AZ)")" true

echo "== 8S1: the Elven Mana Spreader fires 240 and holds 1000"
wipe; creative
SX=$((AX - 6))
elven_aim(){ cmd "data merge block $1 $Y $2 {rotationX:180.0f,rotationY:0.0f}"; w 2; } # X Z: east; `/botania aim` knows only the mana spreader
put botania:elven_spreader $SX $AZ; elven_aim $SX $AZ
put botania:mana_pool $((SX + 4)) $AZ
same "8S1 the readout shows the elven variant" "$(field variant $SX $AZ)" elven
same "8S1 and a capacity of 1000" "$(field cap $SX $AZ)" 1000
bmana $SX $AZ 240; w 40
same "8S1 240 mana fire as one burst of 240 (the spreader is empty)" "$(mana $SX $AZ)" 0
same "8S1 which lands in the pool" "$(mana $((SX + 4)) $AZ)" 240
wipe; creative
put botania:mana_spreader $SX $AZ; baim $SX $AZ east
put botania:mana_pool $((SX + 4)) $AZ
bmana $SX $AZ 240; w 40
same "8S1 control: the plain spreader's burst is 160, so 80 stay behind" "$(mana $SX $AZ)/$(mana $((SX + 4)) $AZ)" 80/160
wipe; creative
put botania:elven_spreader $SX $AZ; elven_aim $SX $AZ
put botania:mana_pool $((SX + 23)) $AZ
bmana $SX $AZ 240; w 2
read -r t1 x1 _ <<< "$(burst_at)"
w 25
read -r t2 x2 _ <<< "$(burst_at)"
spd=$(python3 -c 'import sys; x1, x2, t1, t2 = map(float, sys.argv[1:5]); print(f"{(x2 - x1) / (t2 - t1):.4f}")' "$x1" "$x2" "$t1" "$t2" 2>/dev/null)
float_between "8S1 the burst flies at 0.25 blocks a tick: motion 1.25 times the plain 0.2" "$spd" 0.24 0.26
ptp "$((SX + 12)).5" $Y "$((AZ + 5)).5"; w 2; c look-at "$((SX + 12)).5" "$Y.5" "$AZ.5" >/dev/null; w 2
frozen; shot s8-elven-burst.png; thaw
w 80
between "8S1 landing near tick 90 it has paid 4 a tick after tick 80" "$(mana $((SX + 23)) $AZ)" 196 204
wipe; creative
put botania:elven_spreader $SX $AZ; elven_aim $SX $AZ
ptp "$SX.5" $Y "$((AZ + 4)).5"; w 4; c look-at block $SX $Y $AZ >/dev/null; w 4
shot s8-elven-spreader.png
skip "8S1 visual: the elven core model and the burst colour 0xFF45C4 (tests/results/s8-elven-spreader.png, s8-elven-burst.png)"
cmd "clear @s"; gives_as 8S1 botania:elven_spreader "Elven Mana Spreader"
wipe; table; craft_data 8S1 elven_spreader

echo "== 8Y1: the Natura Pylon: 15 enchanting power, lit only by an open gateway"
wipe
set_at minecraft:enchanting_table $AX $AZ
offer(){ # sets OFFER to the third level cost the table at AX AZ offers a diamond sword
  OFFER=
  survival
  cmd "item replace entity @s hotbar.0 with minecraft:diamond_sword"; w 2
  ptp "$AX.5" $Y "$((AZ + 1)).5"; w 3
  open_block $AX $AZ station 8Y1 "the enchanting table" || return
  c click-slot 0 shift >/dev/null; w 10
  OFFER=$(c menu | python3 -c 'import json, sys; print(json.load(sys.stdin)["info"]["costs"][2])' 2>/dev/null)
  c close >/dev/null; w 3
}
put botania:mana_pylon $((AX + 2)) $AZ
offer; between "8Y1 control: one Mana Pylon (8 power) offers level 16..20" "$OFFER" 16 20
air_at $((AX + 2)) $AZ
put botania:natura_pylon $((AX + 2)) $AZ
offer; same "8Y1 one Natura Pylon (15 power) already reaches level 30" "$OFFER" 30
same "8Y1 a lone Natura Pylon is not activated and has no centre" "$(field activated $((AX + 2)) $AZ)/$(field center $((AX + 2)) $AZ)" false/none
creative
open_gate x 150000 150000
step_to 30
same "8Y1 below tick 50 the pylons are dark" "$(pyl_lit)" false/false
step 24
same "8Y1 past tick 50 both pylons are lit" "$(pyl_lit)" true/true
same "8Y1 and point at the core" "$(pyl_field center "${PYX[0]}" "${PYZ[0]}")" "$PX,$Y,$PZ"
thaw
ptp "${PYX[0]}.5" $Y "$((PYZ[0] + 4)).5"; w 4; c look-at "${PYX[0]}.5" "$((Y + 1)).8" "${PYZ[0]}.5" >/dev/null; w 4
shot s8-natura-pylon-lit.png
cmd "setblock $PX $((Y + 4)) $PZ minecraft:air"; w 6
same "8Y1 a broken frame darkens the pylons again" "$(pyl_lit)" false/false
w 60 # the wisps already thrown die out
shot s8-natura-pylon-dark.png
drawn "8Y1 a lit pylon throws cyan wisps, a dark one none" A0FAF0 25 "0.35 0.30 0.65 0.75" 300 s8-natura-pylon-lit.png s8-natura-pylon-dark.png
skip "8Y1 visual: orbiting wisps, the Natura colour and pylon_natura.png (tests/results/s8-natura-pylon-lit.png, s8-natura-pylon-dark.png)"
wipe; table; craft_data 8Y1 natura_pylon

echo "== 8G1: the core opens on a valid frame, along either axis and with mixed logs; not on an invalid one"
wipe; table; craft_data 8G1 alfheim_portal
gate x 150000 150000
same "8G1 a frame along x: the core starts off" "$(pfield state)" off
wand_core x
same "8G1 wanded, the frame along x opens as on_z" "$(pfield state)" on_z
gate z 150000 150000
wand_core z
same "8G1 wanded, the frame along z opens as on_x" "$(pfield state)" on_x
gate x 150000 150000
fb -1 0 "botania:livingwood_log[axis=z]"; fb 2 1 "botania:stripped_livingwood_log[axis=x]"; fb 1 4 "botania:glimmering_livingwood[axis=y]"
fb -2 3 "botania:livingwood[axis=y]"; fb 2 2 "botania:glimmering_stripped_livingwood_log[axis=z]"; w 2
wand_core x
same "8G1 mixed log axes and stripped and glimmering woods open it too" "$(pfield state)" on_z
WAND=botania:dreamwood_wand gate x 150000 150000
wand_core x
same "8G1 the Wand of the Elven Forest opens it as well" "$(pfield state)" on_z
gate x 150000 150000
fb 0 4 botania:livingwood_log; w 2
wand_core x
same "8G1 a plain log where a glimmering one belongs: stays off" "$(pfield state)" off
gate x 150000 150000
fb 2 1 minecraft:air; w 2
wand_core x
same "8G1 a missing frame log: stays off" "$(pfield state)" off
gate x 150000 150000
cmd "setblock $PX $((Y + 2)) $PZ minecraft:stone"; w 2
wand_core x
same "8G1 a block inside the 3 x 3: stays off" "$(pfield state)" off
gate x 150000 150000
hold minecraft:stick
click_top $PX $PZ; home
same "8G1 only the wand opens it: a stick does nothing" "$(pfield state)" off

echo "== 8G2: opening costs 200 000 split over the pools of at least two Natura pylons, at tick 50"
open_gate x 150000 150000
step_to 40
pools_paid "8G2 before tick 50 nothing is paid" 0 150000 150000
step 14
same "8G2 after tick 50 the core is still open" "$(pfield state)" on_z
pools_paid "8G2 two pylons pay 100000 each" 100000 150000 150000
step 30
pools_paid "8G2 and only once" 100000 150000 150000
same "8G2 the core is lit while open (light 15)" "$(block_light $PX $Y $PZ)" 15
open_gate x 150000 150000 150000
step_to 40; step 14
pools_paid "8G2 three pylons pay 66666 each" 66666 150000 150000 150000
open_gate z 150000 150000
step_to 40; step 14
same "8G2 along z: the core is open" "$(pfield state)" on_x
pools_paid "8G2 along z: 100000 each too" 100000 150000 150000
open_gate x 150000 50000
step_to 40; step 14
same "8G2 a short pool: the core closes" "$(pfield state)" off
pools_paid "8G2 and nobody pays" 0 150000 50000
open_gate x 150000
step_to 40; step 14
same "8G2 one pylon: the core closes" "$(pfield state)" off
pools_paid "8G2 and it pays nothing" 0 150000
open_gate x 150000 150000
cmd "setblock ${PYX[1]} $Y ${PYZ[1]} minecraft:air"; w 2
step_to 40; step 14
same "8G2 a pylon with no pool below does not count: the core closes and the other pool is untouched" "$(pfield state)/$(mana "${PYX[0]}" "${PYZ[0]}")" off/150000
thaw

echo "== 8G3, 8G4, 8R1: an open core takes every unflagged item, trades after 4 quiet ticks for 500 mana, and never retakes its output"
open_gate x 1000000 1000000
step_to 62
toss minecraft:stick
step 2
same "8G3 a stick is destroyed" "$(items_of minecraft:stick)/$(pfield stacks)" 0/0
toss botania:manasteel_ingot; toss botania:manasteel_ingot
step 1
same "8G3 both manasteel ingots are taken" "$(items_of botania:manasteel_ingot)/$(pfield stacks)" 0/2
same "8G3 and ticksSinceLastItem restarts" "$(pfield ticksSinceLastItem)" 0
step 3
same "8G3 3 quiet ticks later the trade has not run" "$(pfield stacks)/$(items_of botania:elementium_ingot)" 2/0
step 1
same "8G3 on the 4th the trade resolves: one elementium ingot" "$(pfield stacks)/$(items_of botania:elementium_ingot)" 0/1
pools_paid "8G3 a trade costs 500, 250 from each pool (after the 100000 opening share)" 100250 1000000 1000000
read -r ix iy iz <<< "$(entity_pos "type=minecraft:item,nbt={Item:{id:\"botania:elementium_ingot\"}},limit=1")"
float_between "8G4 the output appears over the core (x)" "$ix" "$PX.4" "$PX.6"
float_between "8G4 and (z)" "$iz" "$PZ.4" "$PZ.6"
float_between "8G4 at the core + 1.0 .. 1.5 (y)" "$iy" "$((Y + 1)).0" "$((Y + 1)).5"
step 40
same "8G4 40 ticks later the output is still there and was never taken back" "$(items_of botania:elementium_ingot)/$(pfield stacks)" 1/0
pools_paid "8G4 and nothing more was paid" 100250 1000000 1000000
cmd "kill @e[type=minecraft:item]"
trade(){ # NAME OUTPUT COUNT INPUT...: the inputs tossed into the open core come back as COUNT x OUTPUT, one trade
  local name=$1 out=$2 want=$3 i
  shift 3
  cmd "kill @e[type=minecraft:item]"
  for i in "$@"; do toss "$i"; done
  step 7
  same "8R1 $name: $* becomes $want x ${out#*:}" "$(items_of "$out")/$(pfield stacks)" "$want/0"
}
trade dreamwood botania:dreamwood 1 botania:livingwood
trade dreamwood_log botania:dreamwood_log 1 botania:livingwood_log
trade elementium botania:elementium_ingot 1 botania:manasteel_ingot botania:manasteel_ingot
trade elementium_block botania:elementium_block 1 botania:manasteel_block botania:manasteel_block
trade pixie_dust botania:pixie_dust 1 botania:mana_pearl
trade dragonstone botania:dragonstone 1 botania:mana_diamond
trade dragonstone_block botania:dragonstone_block 1 botania:mana_diamond_block
trade elf_quartz botania:quartz_elven 1 minecraft:quartz
trade elf_glass botania:elf_glass 1 botania:mana_glass
trade diamond_return minecraft:diamond 1 minecraft:diamond
trade diamond_block_return minecraft:diamond_block 1 minecraft:diamond_block
trade iron_return minecraft:iron_ingot 1 minecraft:iron_ingot
trade iron_block_return minecraft:iron_block 1 minecraft:iron_block
trade ender_pearl_return minecraft:ender_pearl 1 minecraft:ender_pearl
cmd "kill @e[type=minecraft:item]"
toss botania:manasteel_ingot
step 10
same "8R1 one manasteel ingot alone is held, not traded" "$(pfield stacks)/$(items_of botania:elementium_ingot)" 1/0
toss botania:manasteel_ingot
step 7
same "8R1 the second completes the match" "$(pfield stacks)/$(items_of botania:elementium_ingot)" 0/1
cmd "kill @e[type=minecraft:item]"
toss botania:manasteel_ingot; toss minecraft:quartz
step 7
same "8R1 an ingot and a quartz: one trade per call (the quartz), the lone ingot is held" "$(items_of botania:quartz_elven)/$(pfield stacks)" 1/1
cmd "kill @e[type=minecraft:item]"
toss botania:manasteel_ingot
step 7
same "8R1 and the held ingot trades with the next one" "$(items_of botania:elementium_ingot)/$(pfield stacks)" 1/0
cmd "kill @e[type=minecraft:item]"
toss botania:lexicon
step 7
same "8R1 a Lexica comes back with the elven unlock" "$(entity_count 'type=minecraft:item,nbt={Item:{id:"botania:lexicon",components:{"botania:elven_unlock":1b}}}')" 1
cmd "kill @e[type=minecraft:item]"
drop_with "$((Y + 1)).5" botania:lexicon '"botania:elven_unlock":true' $PX $PZ
step 7
same "8R1 a Lexica that already has it is destroyed, not traded" "$(items_of botania:lexicon)/$(pfield stacks)" 0/0
pools_paid "8R1 the 19 trades cost 500 each: 4750 from each pool after the opening share" 104750 1000000 1000000
thaw

echo "== 8G5: bread makes the core explode"
open_gate x 150000 150000
cmd "setblock $PX $((Y + 2)) $((PZ + 1)) minecraft:dirt"; cmd "setblock $((PX + 1)) $((Y + 3)) $((PZ + 1)) minecraft:dirt"; w 2
step_to 62
toss minecraft:stick
step 6
same "8G5 control: a stick leaves the dirt beside the core standing" "$(cell_is $PX $((Y + 2)) $((PZ + 1)) minecraft:dirt)/$(cell_is $((PX + 1)) $((Y + 3)) $((PZ + 1)) minecraft:dirt)" 1/1
toss minecraft:bread
step 3
same "8G5 bread is destroyed" "$(items_of minecraft:bread)" 0
same "8G5 and the explosion (power 3) takes the dirt beside the core" "$(cell_is $PX $((Y + 2)) $((PZ + 1)) minecraft:dirt)/$(cell_is $((PX + 1)) $((Y + 3)) $((PZ + 1)) minecraft:dirt)" 0/0
thaw

echo "== 8G6: breaking a frame log closes the core"
open_gate x 150000 150000
step_to 55
same "8G6 open and lit: light 15" "$(pfield state)/$(block_light $PX $Y $PZ)" on_z/15
cmd "setblock $((PX + 2)) $((Y + 2)) $PZ minecraft:air"
step 3
same "8G6 the next ticks return the core to off" "$(pfield state)" off
same "8G6 with light 0" "$(block_light $PX $Y $PZ)" 0
same "8G6 and the pylons go dark" "$(pyl_lit)" false/false
same "8G6 ticksOpen is back to 0" "$(pfield ticksOpen)" 0
thaw

echo "== 8G8: the swirl renders, fading in over 60 ticks"
gate x 1000000 1000000
swirl_view(){ ptp "$PX.5" $Y "$((PZ + 7)).5"; w 3; c look-at "$PX.5" "$((Y + 2)).5" "$PZ.5" >/dev/null; w 3; }
swirl_view
shot s8-portal-closed.png
wand_core x
swirl_view
shot s8-portal-early.png
w 80
shot s8-portal-open.png
drawn "8G8 the open core draws a swirl where the closed one shows sky" 70BB9A 30 "0.45 0.40 0.55 0.60" 5000 s8-portal-open.png s8-portal-closed.png
drawn "8G8 the swirl is not there yet in the first ticks: it fades in" 70BB9A 30 "0.45 0.40 0.55 0.60" 5000 s8-portal-open.png s8-portal-early.png
# a swirl frame moves each pixel by too little for box_diff, so count small changes: the opening against still ground
changed(){ # A B X0 Y0 X1 Y1: pixels of that rectangle that differ at all visibly
  python3 -c 'import sys; from PIL import Image
a, b = (Image.open(p).convert("RGB").crop(tuple(map(int, sys.argv[3:7]))) for p in sys.argv[1:3])
print(sum(sum(abs(i - j) for i, j in zip(p, q)) > 10 for p, q in zip(a.getdata(), b.getdata())))' "$@" 2>/dev/null || echo NaN
}
moved=0; ground=NaN
for wait in 3 5; do # two tries: a shot can land on the same one of the swirl's 16 frames
  w "$wait"; shot s8-portal-open-later.png
  n=$(changed tests/results/s8-portal-open.png tests/results/s8-portal-open-later.png 695 345 905 555)
  if isnum "$n" && [ "$n" -gt "$moved" ]; then
    moved=$n; ground=$(changed tests/results/s8-portal-open.png tests/results/s8-portal-open-later.png 350 690 530 780)
  fi
done
if isnum "$ground" && [ "$moved" -gt 20000 ] && [ "$ground" -lt 4000 ]; then ok "8G8 the swirl is animated ($moved px of the opening change, $ground px of the ground)"; else no "8G8 the swirl is animated" "$moved px of the opening and $ground px of the ground change, want over 20000 and under 4000"; fi
skip "8G8 visual: translucent animated swirl, pulse and alpha (tests/results/s8-portal-closed.png, s8-portal-early.png, s8-portal-open.png, s8-portal-open-later.png)"
home

echo "== 8P1, 8P2, 8P4, 8X1, 8X2: the pixie handler and the pixie"
wipe; survival
cmd "difficulty easy"
# `/attribute` cannot parse a mod attribute at this pin (docs/issues/mod-ids-in-commands.md), so an offhand stick forces the chance
PSTICK='minecraft:stick[minecraft:attribute_modifiers=[{type:"botania:pixie_spawn_chance",amount:1.0,operation:"add_value",id:"botania_test:pixie",slot:"offhand"}]]'
sure(){ slot_set -106 "$PSTICK"; w 3; } # a chance of 1 whatever is worn
cow(){ cmd "summon minecraft:cow $1 $2 $3 {NoAI:1b,NoGravity:1b,Silent:1b,Tags:[\"bt_att\"]}"; sleep 1; } # X Y Z
hurt_by_cow(){ cmd "damage @s ${1:-4} minecraft:mob_attack by @e[type=minecraft:cow,tag=bt_att,limit=1]"; }
pixies(){ entity_count "type=botania:pixie"; }
pixie_at(){ entity_pos "type=botania:pixie,limit=1"; }
cow_hp(){ entity_count "type=minecraft:cow,tag=bt_att,nbt={Health:$1f}"; } # HEALTH, as 6.0
bad_effects(){ # how many of the four effects the full set can add the cow carries
  local e n=0 k
  for e in blindness wither slowness weakness; do
    k=$(entity_count "type=minecraft:cow,tag=bt_att,nbt={active_effects:[{id:\"minecraft:$e\"}]}"); isnum "$k" && n=$((n + k))
  done
  echo "$n"
}
declared(){ # ITEM: the pixie chance and slot its shipped item data declares
  python3 -c 'import json, sys
m = json.load(open(sys.argv[1]))["components"]["minecraft:attribute_modifiers"]
print(" ".join("%s@%s" % (x["amount"], x["slot"]) for x in m if x["type"] == "botania:pixie_spawn_chance"))' "data/botania/sunrise/item/$1.json"
}
for e in helmet:head:0.11 chestplate:chest:0.17 leggings:legs:0.15 boots:feet:0.09 sword:mainhand:0.05; do
  IFS=: read -r piece slot chance <<< "$e"
  same "8P2 the shipped elementium_$piece data declares $chance in $slot" "$(declared "elementium_$piece")" "$chance@$slot"
done
same "8X2 the pixie modifiers carry no 1.20.1 UUID" "$(cat src/content/*.rs content/s8-*.toml 2>/dev/null | grep -cE '3c1f559c|9631121c|a87117a1|ff67d38a|995829fa')" 0
check "8X2 the modifier ids are botania:pixie_spawn_chance/<slot>" "$(cat src/content/*.rs content/s8-*.toml 2>/dev/null | grep -oE 'botania:pixie_spawn_chance/[a-z]+' | sort -u | tr '\n' ' ')" "botania:pixie_spawn_chance/head"
cmd "clear @s"; w 3
cmd "effect give @s minecraft:regeneration infinite 20 true"
cmd "attribute @s minecraft:knockback_resistance base set 1" # a hundred hits would otherwise walk the player off the arena
cow "$AX.5" "$((Y + 2)).0" "$((AZ + 4)).5"
hits(){ # N: of N hits on the player, how many spawned a pixie
  local i n=0 k
  for ((i = 0; i < $1; i++)); do
    hurt_by_cow 1; w 3
    k=$(pixies); isnum "$k" && n=$((n + k))
    cmd "kill @e[type=botania:pixie]"; w 10
  done
  echo "$n"
}
same "8P2 with nothing worn 10 hits spawn no pixie" "$(hits 10)" 0
# a x100 multiplier turns any chance an item adds into a certainty, and leaves none at none
BOOST='minecraft:stick[minecraft:attribute_modifiers=[{type:"botania:pixie_spawn_chance",amount:99.0,operation:"add_multiplied_total",id:"botania_test:boost",slot:"offhand"}]]'
for e in 103:elementium_helmet:4 102:elementium_chestplate:4 101:elementium_leggings:4 100:elementium_boots:4 0:elementium_sword:4 103:manasteel_helmet:0; do
  IFS=: read -r slot item want <<< "$e"
  cmd "clear @s"; slot_set "$slot" "botania:$item"; slot_set -106 "$BOOST"; c select 1 >/dev/null; w 5
  same "8P2 $item alone, its chance x100: of 4 hits, $want spawn a pixie" "$(hits 4)" "$want"
done
cmd "clear @s"; w 3
wear elementium; w 3
between "8P2 the full set (0.52) spawns a pixie on about half of 60 hits" "$(hits 60)" 17 45
sure
cmd "kill @e[tag=bt_att]"; w 2
cow "$AX.5" "$((Y + 2)).0" "$((AZ + 4)).5"
frozen
hurt_by_cow
step 1 # the level tick that drains the queue fires under freeze too, so "still queued" cannot be read from outside
same "8X1 the queued hit has spawned its pixie a tick later" "$(pixies)" 1
same "8P2 a chance of 1 spawns one pixie" "$(pixies)" 1
step 1
read -r ax ay az <<< "$(pixie_at)"
step 1
read -r bx by bz <<< "$(pixie_at)"
off=$(python3 -c 'import math, sys
v = list(map(float, sys.argv[1:10])); p, q, aim = v[0:3], v[3:6], v[6:9]
n = math.dist(aim, p)
print(f"{math.dist([q[i] - p[i] for i in range(3)], [(aim[i] - p[i]) / n / n * 0.45 for i in range(3)]):.4f}")' \
  "$ax" "$ay" "$az" "$bx" "$by" "$bz" "$AX.95" "$((Y + 2)).7" "$((AZ + 4)).95")
float_between "8P1 one tick moves it by (target - pos) / distance^2 x 0.45, as upstream does (error in blocks)" "$off" 0 0.002
for ((i = 0; i < 24; i++)); do [ "$(pixies)" = 0 ] && break; step 5; done # read at contact: a wither roll bites 10 ticks later
same "8P1 on contact the pixie is gone" "$(pixies)" 0
same "8P1 it dealt its 4 damage (cow health 10 -> 6)" "$(cow_hp 6.0)" 1
same "8P2 the full set added one of its four effects" "$(bad_effects)" 1
thaw
cmd "kill @e[tag=bt_att]"; cmd "clear @s"; slot_set 103 botania:elementium_helmet; hold botania:elementium_sword; sure
cow "$AX.5" "$((Y + 2)).0" "$((AZ + 9)).5"
hurt_by_cow; w 60
same "8P2 with the sword the pixie deals 4 + 2 (cow health 10 -> 4)" "$(cow_hp 4.0)" 1
same "8P2 and a partial set adds no effect" "$(bad_effects)" 0
cmd "kill @e[tag=bt_att]"; cmd "clear @s"; wear elementium; sure
cow "$AX.5" "$((Y + 2)).0" "$((AZ + 4)).5"
frozen
hurt_by_cow; step 2
same "8P1 a pixie is on its way" "$(pixies)" 1
cmd "kill @e[tag=bt_att]"
step 2
same "8P1 a pixie whose target is gone vanishes" "$(pixies)" 0
thaw
cmd "fill $((AX - 4)) $Y $((AZ + 8)) $((AX + 4)) $((Y + 6)) $((AZ + 8)) minecraft:stone"
cow "$AX.5" "$((Y + 2)).0" "$((AZ + 4)).5"
hurt_by_cow; w 120
read -r ax ay az <<< "$(pixie_at)"
float_between "8P1 a wall stops the pixie: it collides, it does not pass through (z)" "${az:-}" "$((AZ + 9)).4" "$((AZ + 10)).0"
same "8P1 and the target behind it is unhurt" "$(cow_hp 10.0)" 1
cmd "fill $((AX - 4)) $Y $((AZ + 8)) $((AX + 4)) $((Y + 6)) $((AZ + 8)) minecraft:air"
cmd "kill @e[type=botania:pixie]"; cmd "kill @e[tag=bt_att]"; w 2
cow "$AX.5" "$((Y + 140)).0" "$((AZ + 4)).5"
hurt_by_cow; w 5
same "8P1 a pixie sent after a far target is alive at first" "$(pixies)" 1
w 150
same "8P1 and still alive at about tick 160" "$(pixies)" 1
w 60
same "8P1 gone after 200 ticks" "$(pixies)" 0
same "8P1 without ever reaching the target (cow health 10)" "$(cow_hp 10.0)" 1
cmd "kill @e[tag=bt_att]"; w 2
cow "$AX.5" "$((Y + 2)).0" "$((AZ + 4)).5"
frozen
hurt_by_cow; step 2
cmd "damage @e[type=botania:pixie,limit=1] 3 minecraft:player_attack by @s"; step 1
same "8P4 a hit from its summoner does nothing" "$(pixies)" 1
cmd "damage @e[type=botania:pixie,limit=1] 1 minecraft:generic"; step 1
same "8P4 2 health: one point of damage leaves it alive" "$(pixies)" 1
cmd "damage @e[type=botania:pixie,limit=1] 1 minecraft:generic"; step 1
same "8P4 the second point kills it and it just vanishes" "$(pixies)" 0
thaw
cmd "kill @e[tag=bt_att]"; w 2
cow "$AX.5" "$((Y + 2)).0" "$((AZ + 2)).5"
pview(){ ptp "$AX.5" $Y "$((AZ + 15)).5"; w 4; c look-at "$AX.5" "$((Y + 2)).4" "$((AZ + 12)).5" >/dev/null; w 4; }
hud
pview
frozen
shot s8-pixie-empty.png
ptp "$AX.5" $Y "$((AZ + 12)).5"; w 4
hurt_by_cow; step 1
pview
shot s8-pixie.png
drawn "8P3 a pixie in flight is drawn in its pink" BA96A8 18 "0.40 0.30 0.60 0.55" 1000 s8-pixie.png s8-pixie-empty.png
step 3
cmd "kill @e[type=botania:pixie]"; step 20
cmd "summon botania:pixie $AX.5 $((Y + 1)).2 $((AZ + 13)).9 {UUID:[I;8,0,0,2],Rotation:[0.0f,0.0f]}"
ptp "$AX.5" $Y "$((AZ + 15)).5"; w 4; c look-at "$AX.5" "$((Y + 1)).6" "$((AZ + 13)).9" >/dev/null; w 6
shot s8-pixie-model.png
skip "8P3 visual: the PixieModel with its wings and the sparkles in flight (tests/results/s8-pixie.png, s8-pixie-model.png)"
hud
thaw
cmd "kill @e[tag=bt_att]"; cmd "clear @s"; cmd "effect clear @s"; cmd "attribute @s minecraft:knockback_resistance base set 0"
cmd "difficulty peaceful"

echo "== 8P5: the bottle's Pixie Friend"
wipe; survival
S12=$(bottle_seed 12)
frozen
cmd "summon botania:pixie $AX.5 $((Y + 2)) $AZ.5 {UUID:[I;8,0,0,3]}"
same "8P5 a pixie with no target exists right after it is summoned" "$(pixies)" 1
step 1
same "8P5 and vanishes on its first tick, as the bottle's does" "$(pixies)" 0
thaw
drink 6 "$S12"
same "8P5 index 12 (Pixie Friend) uses the swig" "$(slot_data 0 '.components."botania:mana_bottle".swigsLeft')" 5
w 6
same "8P5 and leaves no pixie behind (it lives one tick)" "$(pixies)" 0
nocheck "8P5 no panic while drinking" "$(grep -i 'panicked' "$GAMELOG")" "panicked"
check "8P4 the engine gap behind the mod-owned pixie health is written up" "$(cat docs/issues/flying-mob-template.md 2>/dev/null)" "flying"

echo "== 8T1: elementium tool stats and mana"
wipe; creative; table
TOOLS=(elementium_pickaxe:720:20 elementium_shovel:720:20 elementium_axe:720:20 elementium_hoe:720:20 elementium_sword:720:20 elementium_shears:238:)
for e in "${TOOLS[@]}"; do
  IFS=: read -r id dur ench <<< "$e"
  same "8T1 $id has $dur uses" "$(default_is "botania:$id" minecraft:max_damage "$dur")" 1
  [ -n "$ench" ] && same "8T1 $id has enchantability $ench" "$(default_is "botania:$id" minecraft:enchantable "{value:$ench}")" 1
done
same "8T1 the pick repairs with elementium ingots (repairable)" "$(default_is botania:elementium_pickaxe minecraft:repairable '{items:"#botania:elementium_ingots"}')" 1
for r in elementium_pickaxe elementium_shovel elementium_axe elementium_hoe elementium_sword elementium_shears; do craft_data 8T1 "$r"; done
for e in elementium_pickaxe:120 elementium_shovel:120 elementium_axe:120 elementium_hoe:120 elementium_sword:120 elementium_shears:60; do
  wipe; creative
  slot_set 1 "$(with_mana $TAB 100000)"; slot_set 0 "botania:${e%%:*}[minecraft:damage=1]"; w 6
  same "8T1 ${e%%:*} repairs its damaged point" "$(slot_damage 0)" 0
  spent "8T1 ${e%%:*} repairs a point for ${e#*:}" 100000 "$(slot_mana 1)" "${e#*:}" "${e#*:}"
done
tool_pays(){ # TOOL BLOCK COST: with a tablet of 100000 the break costs COST and the tool takes no damage; with none the tool takes 1
  local tool=$1 block=$2 cost=$3
  wipe; survival
  set_at "$block" $AX $AZ
  slot_set 1 "$(with_mana $TAB 100000)"
  hold "$tool"
  mine $AX $AZ
  same "8T1 ${tool#*:} breaking ${block#*:} takes no damage with mana" "$(slot_damage 0)" 0
  spent "8T1 ${tool#*:} breaking ${block#*:} costs $cost" 100000 "$(slot_mana 1)" "$cost" "$cost"
  wipe; survival
  set_at "$block" $AX $AZ
  hold "$tool"
  mine $AX $AZ
  same "8T1 ${tool#*:} breaking ${block#*:} with no mana takes 1 damage" "$(slot_damage 0)" 1
}
tool_pays botania:elementium_pickaxe minecraft:stone 60
tool_pays botania:elementium_shovel minecraft:dirt 60
tool_pays botania:elementium_axe minecraft:oak_log 60
tool_pays botania:elementium_shears "minecraft:oak_leaves[persistent=true]" 30
wipe; survival
set_at minecraft:obsidian $AX $AZ
hold botania:elementium_pickaxe
mine $AX $AZ
same "8T1 the elementium pickaxe is diamond level: it takes obsidian" "$(held_and_dropped minecraft:obsidian 12)" 1
wipe; survival
set_at minecraft:obsidian $AX $AZ
hold minecraft:iron_pickaxe
mine $AX $AZ
same "8T1 control: an iron pickaxe does not" "$(held_and_dropped minecraft:obsidian 12)" 0
ticks_of(){ # TOOL: the ticks `sunrise-ctl break` reports for a stone block mined with TOOL
  wipe; survival
  set_at minecraft:stone $AX $AZ
  hold "$1"
  ptp "$AX.5" $Y "$((AZ + 2)).5"; w 3
  c break $AX $Y $AZ | python3 -c 'import json, sys; print(json.load(sys.stdin).get("ticks", ""))' 2>/dev/null
}
te=$(ticks_of botania:elementium_pickaxe); tg=$(ticks_of botania:glass_pickaxe)
if isnum "$te" && isnum "$tg" && [ "$te" -lt "$tg" ]; then ok "8T1 stone falls faster to the elementium pick ($te ticks, speed 6.2) than to the Vitreous Pickaxe ($tg, 4.8)"
else no "8T1 mining speed 6.2 against 4.8" "elementium [$te] glass [$tg]"; fi
hit_cow(){ # TOOL HEALTH DAMAGE: after one full-strength swing the cow has HEALTH left (10 - damage)
  wipe; creative
  cmd "summon minecraft:cow $AX.5 $Y $((AZ + 3)).5 {NoAI:1b,Tags:[\"bt_cow\"]}"; w 4
  hold "$1"
  ptp "$AX.5" $Y "$((AZ + 5)).5"; w 25
  c look-at "$AX.5" "$Y.9" "$((AZ + 3)).5" >/dev/null; w 2
  c attack >/dev/null; w 4
  same "8T1 ${1#*:} hits a cow for $3 damage" "$(entity_count "type=minecraft:cow,tag=bt_cow,nbt={Health:$2f}")" 1
}
hit_cow botania:elementium_sword 4.0 6
hit_cow botania:elementium_pickaxe 6.0 4
hit_cow botania:elementium_axe 1.0 9
wipe; survival
set_at minecraft:stone $AX $AZ; slot_set 4 minecraft:soul_torch 4
hold botania:elementium_pickaxe
click_top $AX $AZ; home
check "8T1 the pick keeps the manasteel torch placement" "$(block_state $AX $((Y + 1)) $AZ)" "soul_torch"
wipe; survival
set_at minecraft:dirt $AX $AZ; slot_set 5 minecraft:oak_sapling 4
hold botania:elementium_axe
click_top $AX $AZ; home
check "8T1 the axe keeps the manasteel sapling placement" "$(block_state $AX $((Y + 1)) $AZ)" "oak_sapling"

echo "== 8T2: the pick deletes disposable drops, semi-disposable ones unless sneaking"
sneak_mine(){ # X Z: break with shift held
  ptp "$1.5" $Y "$(($2 + 2)).5"; w 3
  c key shift down >/dev/null; w 2
  c break "$1" $Y "$2" >/dev/null; w 2
  c key shift up >/dev/null; w 2
}
for b in dirt gravel cobblestone sand netherrack end_stone; do
  wipe; survival; set_at "minecraft:$b" $AX $AZ
  hold botania:elementium_pickaxe; mine $AX $AZ
  same "8T2 mining $b leaves no drop" "$(held_and_dropped "minecraft:$b" 12)" 0
done
wipe; survival; set_at minecraft:dirt $AX $AZ
hold botania:elementium_pickaxe; sneak_mine $AX $AZ
same "8T2 sneaking does not keep a disposable drop" "$(held_and_dropped minecraft:dirt 12)" 0
wipe; survival; set_at minecraft:dirt $AX $AZ
hold botania:manasteel_pick; mine $AX $AZ
same "8T2 control: the manasteel pickaxe drops the dirt" "$(held_and_dropped minecraft:dirt 12)" 1
for b in andesite diorite granite tuff basalt deepslate; do
  wipe; survival; set_at "minecraft:$b" $AX $AZ
  hold botania:elementium_pickaxe; mine $AX $AZ
  same "8T2 mining $b (semi-disposable) leaves nothing" "$(held_and_dropped "minecraft:$b" 12)" 0
done
wipe; survival; set_at minecraft:andesite $AX $AZ
hold botania:elementium_pickaxe; sneak_mine $AX $AZ
same "8T2 sneaking keeps a semi-disposable drop" "$(held_and_dropped minecraft:andesite 12)" 1
wipe; survival; set_at minecraft:coal_ore $AX $AZ
hold botania:elementium_pickaxe; mine $AX $AZ
same "8T2 an ore's drop is not touched" "$(held_and_dropped minecraft:coal 12)" 1

echo "== 8T3: the shovel breaks the falling-block column, the hoe leaves moist farmland"
column(){ local k; for k in $(seq 0 9); do cmd "setblock $AX $((Y + k)) $AZ minecraft:gravel"; done; w 4; } # ten gravel at AX AZ, resting on the dirt
gravel_left(){ count_blocks '^minecraft:gravel$' $AX $Y $AZ $AX $((Y + 12)) $AZ; }
wipe; survival; column
same "8T3 control: ten gravel stand" "$(gravel_left)" 10
hold minecraft:iron_shovel
mine $AX $AZ
w 20
same "8T3 an iron shovel takes one block of the column and the rest settles (9 left)" "$(gravel_left)" 9
wipe; survival; column
hold botania:elementium_shovel
mine $AX $AZ
w 20
same "8T3 the elementium shovel takes the whole column in one break" "$(gravel_left)" 0
wipe; survival
set_at minecraft:dirt $AX $AZ
hold botania:elementium_hoe
ptp "$AX.5" $Y "$((AZ + 2)).5"; w 3
use_on_block $AX $Y $AZ up
check "8T3 the elementium hoe tills dirt to farmland" "$(block_state $AX $Y $AZ)" "farmland"
check "8T3 and the farmland is fully moist" "$(block_state $AX $Y $AZ)" "moisture=7"
wipe; survival
set_at minecraft:dirt $AX $AZ
hold botania:manasteel_hoe
ptp "$AX.5" $Y "$((AZ + 2)).5"; w 3
use_on_block $AX $Y $AZ up
nocheck "8T3 control: the manasteel hoe leaves it dry" "$(block_state $AX $Y $AZ)" "moisture=7"

echo "== 8T4: the elementium axe beheads, with looting"
beheadings(){ # TOOL N [MOB HEAD]: N mobs killed by the player with TOOL; prints "heads left-alive"
  local i mob=${3:-zombie} head=${4:-zombie_head}
  wipe; survival
  cmd "difficulty easy"; cmd "time set midnight"
  hold "$1"
  for i in $(seq 1 "$2"); do cmd "summon minecraft:$mob $((AX - 3 + i % 7)).5 $Y $((AZ - 10 + i / 7)).5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,IsImmuneToZombification:1b,Tags:[\"bt_hd\"]}"; done
  w 4
  cmd "execute as @e[type=minecraft:$mob,tag=bt_hd] run damage @s 1000 minecraft:player_attack by @p"; w 30
  echo "$(dropped "minecraft:$head" 30) $(entity_count "type=minecraft:$mob,tag=bt_hd")"
  cmd "time set day"; cmd "difficulty peaceful"
}
read -r n left <<< "$(beheadings "botania:elementium_axe[minecraft:enchantments={\"minecraft:looting\":3}]" 100)"
between "8T4 100 zombies killed with a Looting III elementium axe drop about 31 heads (0.0769 + 3 x 0.0769)" "$n" 12 52
same "8T4 and all 100 died" "$left" 0
read -r n left <<< "$(beheadings minecraft:iron_axe 100)"
same "8T4 control: an iron axe takes no heads from 100 dead zombies" "$n/$left" 0/0
read -r n left <<< "$(beheadings botania:manasteel_axe 100)"
same "8T4 control: neither does the manasteel axe" "$n/$left" 0/0
LOOT_AXE="botania:elementium_axe[minecraft:enchantments={\"minecraft:looting\":3}]"
for e in skeleton:skeleton_skull:40:1 creeper:creeper_head:40:1 piglin:piglin_head:40:1 wither_skeleton:wither_skeleton_skull:100:14; do
  IFS=: read -r mob head count least <<< "$e"
  read -r n left <<< "$(beheadings "$LOOT_AXE" "$count" "$mob" "$head")"
  between "8T4 $count $mob kills with Looting III drop at least $least $head" "$n" "$least" "$count"
  same "8T4 and every $mob died" "$left" 0
done
skip "8T4 the player pool is not sampled: it needs a second player to kill"

echo "== 8T5: the shears shear on click like manasteel shears; the held-use area shearing is engine-blocked"
wipe; survival
cmd "summon minecraft:sheep $AX.5 $Y $((AZ + 3)).5 {NoAI:1b,Color:0}"; w 6
slot_set 1 "$(with_mana $TAB 100000)"
hold botania:elementium_shears
ptp "$AX.5" $Y "$((AZ + 5)).5"; w 4
sid=$(entity_id sheep)
if [ -n "$sid" ]; then
  c interact-entity "$sid" >/dev/null; w 6
  same "8T5 the sheep is sheared on click" "$(entity_count "type=minecraft:sheep,nbt={Sheared:1b}")" 1
  between "8T5 and drops 1 to 3 wool" "$(held_and_dropped minecraft:white_wool 12)" 1 3
  spent "8T5 shearing costs 30" 100000 "$(slot_mana 1)" 30 30
else
  no "8T5 the sheep is sheared on click" "no sheep id from sunrise-ctl entities"
fi
wipe; survival
cmd "summon minecraft:sheep $((AX + 4)).5 $Y $((AZ + 4)).5 {NoAI:1b,Color:0}"; w 6
hold botania:elementium_shears
ptp "$AX.5" $Y "$((AZ + 5)).5"; w 4; c look 0 0 >/dev/null; w 2
c use-item --hold 1.7 >/dev/null; w 10
same "8T5 holding the shears does not area-shear the sheep nearby (no entity-shear call, G2)" "$(entity_count "type=minecraft:sheep,nbt={Sheared:1b}")" 0
check "8T5 the engine gap is written up" "$(cat docs/issues/shear-entity.md 2>/dev/null)" "shear"
wipe; survival
set_at "minecraft:oak_leaves[persistent=true]" $AX $AZ
hold botania:elementium_shears; mine $AX $AZ
same "8T5 the shears take the leaves block itself" "$(held_and_dropped minecraft:oak_leaves 12)" 1

echo "== 8A1: elementium armour stats, mana, set and render"
wipe; creative; table
ARMOUR=(helmet:103:198:2 chestplate:102:288:6 leggings:101:270:5 boots:100:234:2)
for e in "${ARMOUR[@]}"; do
  IFS=: read -r piece slot dur pts <<< "$e"
  same "8A1 elementium_$piece has $dur uses" "$(default_is "botania:elementium_$piece" minecraft:max_damage "$dur")" 1
  same "8A1 elementium_$piece has enchantability 18" "$(default_is "botania:elementium_$piece" minecraft:enchantable '{value:18}')" 1
  cmd "clear @s"
  slot_set "$slot" "botania:elementium_$piece"; w 3
  same "8A1 elementium_$piece gives $pts armour points" "$(attr_value minecraft:armor)" "$pts"
  same "8A1 and no toughness" "$(attr_value minecraft:armor_toughness)" 0
done
cmd "clear @s"; wear elementium; w 3
same "8A1 the full set gives 15" "$(attr_value minecraft:armor)" 15
same "8A1 elementium armour repairs with elementium ingots" "$(default_is botania:elementium_helmet minecraft:repairable '{items:"#botania:elementium_ingots"}')" 1
for r in elementium_helmet elementium_chestplate elementium_leggings elementium_boots; do craft_data 8A1 "$r"; done
wipe; creative
slot_set 1 "$(with_mana $TAB 100000)"; slot_set 102 "botania:elementium_chestplate[minecraft:damage=5]"; w 12
same "8A1 the worn elementium_chestplate repairs its 5 damaged points" "$(slot_damage 102)" 0
spent "8A1 and pays 140 a point" 100000 "$(slot_mana 1)" 700 700
wipe; survival
slot_set 102 botania:elementium_chestplate; slot_set 1 "$(with_mana $TAB 100000)"; w 3
cmd "damage @s 4 minecraft:mob_attack"; w 6
same "8A1 a hit costs the elementium_chestplate no durability with mana" "$(slot_damage 102)" 0
spent "8A1 and 70 mana a point" 100000 "$(slot_mana 1)" 70 70
wipe; survival
slot_set 102 botania:elementium_chestplate; w 3
cmd "damage @s 4 minecraft:mob_attack"; w 6
same "8A1 with no mana the elementium_chestplate takes 1 damage" "$(slot_damage 102)" 1
survival; hold botania:elementium_helmet; before=$(heard_count botania:equip_elementium)
c mouse right click >/dev/null; w 8
heard_once "8A1 right-clicking the helmet on plays botania:equip_elementium" botania:equip_elementium "$before"
wipe; creative
cmd "clear @s"; wear elementium; w 2
slot_set 0 "botania:manasteel_pick[minecraft:damage=1]"; slot_set 1 "$(with_mana $TAB 100000)"; w 6
spent "8A1 the full elementium set pays 10% less for a tool repair (120 -> 107..108)" 100000 "$(slot_mana 1)" 107 108
cmd "summon minecraft:armor_stand $((AX - 2)).5 $Y $AZ.5 {Tags:[\"bt_el\"]}"
cmd "summon minecraft:armor_stand $((AX + 2)).5 $Y $AZ.5 {Tags:[\"bt_ms\"]}"; w 4
for e in head:helmet chestplate:chestplate legs:leggings feet:boots; do
  s=${e%%:*}; p=${e#*:}; [ "$s" = chestplate ] && s=chest
  cmd "item replace entity @e[type=minecraft:armor_stand,tag=bt_el,limit=1] armor.$s with botania:elementium_$p"
  cmd "item replace entity @e[type=minecraft:armor_stand,tag=bt_ms,limit=1] armor.$s with botania:manasteel_$p"
done
w 6
ptp "$((AX - 2)).5" $Y "$((AZ + 3)).5"; w 4; c look-at "$((AX - 2)).5" "$Y.9" $AZ.5 >/dev/null; w 6
shot s8-armor-elementium.png
ptp "$((AX + 2)).5" $Y "$((AZ + 3)).5"; w 4; c look-at "$((AX + 2)).5" "$Y.9" $AZ.5 >/dev/null; w 6
shot s8-armor-manasteel.png
drawn "8A1 the elementium set draws in its magenta, the manasteel set does not" AA015F 40 "0.40 0.20 0.60 0.70" 5000 s8-armor-elementium.png s8-armor-manasteel.png
nocheck "8A1 no missing texture for the armour at load" "$(grep -i "missing texture" "$GAMELOG" | grep -iE 'armor|elementium')" "botania"
skip "8A1 visual: the ElementiumArmorModel and armor_elementium.png (tests/results/s8-armor-elementium.png); the set tooltip needs a hovered slot, which sunrise-ctl cannot do directly"
home

echo "== 8B1, 8X5: the rod builds a temporary 3 x 3 bridge for 750 mana, and each block vanishes after 600 ticks"
wipe; survival
slot_set 1 "$(with_mana $TAB 100000)"
hold botania:rainbow_rod
rod_stand(){ cmd "effect give @s minecraft:slow_falling 120 0 true"; ptp "$AX.5" "$((Y + 30)).0" "$((AZ + 32)).5"; w 3; c look 180 0 >/dev/null; w 2; } # high over the arena's south edge, looking north
bridge(){ count_blocks '^botania:bifrost$' $((AX - 3)) $((Y + 20)) 0 $((AX + 3)) $((Y + 40)) 40; }
slice(){ count_blocks '^botania:bifrost$' $((AX - 3)) $((Y + 20)) "$AZ" $((AX + 3)) $((Y + 40)) "$AZ"; }
same "8B1 before use there is no bifrost" "$(bridge)" 0
rod_stand
c use-item >/dev/null; w 6
n=$(bridge)
if isnum "$n" && [ "$n" -ge 9 ]; then ok "8B1 the rod builds a bridge ($n bifrost blocks in the arena)"; else no "8B1 the rod builds a bridge" "$n blocks"; fi
same "8B1 the bridge is 3 wide and 1 thick (3 blocks in one cross-section)" "$(slice)" 3
spent "8B1 the rod costs 750 mana" 100000 "$(slot_mana 1)" 750 750
m1=$(slot_mana 1)
rod_stand
c use-item >/dev/null; w 6
same "8B1 the cooldown (600 ticks) refuses a second use at once" "$(slot_mana 1)" "$m1"
long_wait 500
n=$(bridge)
if isnum "$n" && [ "$n" -ge 9 ]; then ok "8X5 the blocks are still there after 500 ticks ($n)"; else no "8X5 the blocks are still there after 500 ticks" "$n blocks"; fi
long_wait 110
same "8X5 after 600 ticks every bifrost block has vanished" "$(bridge)" 0
rod_stand
c use-item >/dev/null; w 6
n=$(bridge)
if isnum "$n" && [ "$n" -ge 9 ]; then ok "8B1 the cooldown is over: the rod builds again ($n)"; else no "8B1 the cooldown is over: the rod builds again" "$n blocks"; fi
spent "8B1 for another 750" 100000 "$(slot_mana 1)" 1500 1500
shot s8-bifrost-bridge.png
skip "8B1 visual: the rainbow bridge and its sparkles (tests/results/s8-bifrost-bridge.png)"
cmd "effect clear @s"
wipe
frozen
cmd "setblock $AX $Y $AZ botania:bifrost"; cmd "data merge block $AX $Y $AZ {ticks:3}"
step 3
same "8B1 a block with 3 ticks left stands through 3 ticks" "$(cell_is $AX $Y $AZ botania:bifrost)" 1
step 1
same "8B1 and goes on the 4th, as upstream's serverTick does" "$(cell_is $AX $Y $AZ minecraft:air)" 1
thaw
wipe; table; craft_data 8B1 rainbow_rod

echo "== 8B2: permanent bifrost is glass, and crafting it returns the rod"
wipe; creative; table
craft_table_cells 8B2 "craft bifrost_perm from the rod and alfglass" botania:bifrost_perm 1 "100=botania:rainbow_rod" "101=botania:elf_glass"
same "8B2 the rod comes back from the recipe" "$(inv_count botania:rainbow_rod)" 1
wipe; survival
set_at botania:bifrost_perm $AX $AZ
hold minecraft:iron_pickaxe; mine $AX $AZ
same "8B2 a permanent bifrost block drops itself (jar loot table)" "$(held_and_dropped botania:bifrost_perm 12)" 1
skip "8B2 visual: rainbow sparkles and the beacon colour cycle (hue (gameTime x 5) % 360), and pick-block giving the rod, are not observable through sunrise-ctl"

echo "== 8D4: the runic altar makes a player head from a named name tag or a written book"
wipe; survival
put botania:runic_altar $AX $AZ
HEAD_IN=(minecraft:skeleton_skull botania:pixie_dust minecraft:prismarine_crystals minecraft:golden_apple)
altar_items(){ field items $AX $AZ | awk -F, '{ print ($0 == "" ? 0 : NF) }'; }
for i in "${HEAD_IN[@]}" minecraft:name_tag; do drop_y "$Y.8" "$i" $AX $AZ; w 4; done
w 40
same "8D4 an unnamed name tag matches nothing: the altar asks for no mana" "$(field cap $AX $AZ)" 0
cmd "kill @e[type=minecraft:item]"
air_at $AX $AZ; put botania:runic_altar $AX $AZ
for i in "${HEAD_IN[@]}"; do drop_y "$Y.8" "$i" $AX $AZ; w 4; done
drop_with "$Y.8" minecraft:name_tag '"minecraft:custom_name":"Botanist"' $AX $AZ; w 40
same "8D4 a named name tag fills the altar's five slots" "$(altar_items)" 5
same "8D4 and the head recipe asks for 22500 mana" "$(field cap $AX $AZ)" 22500
bmana $AX $AZ 22500; w 3
drop_y "$Y.8" botania:livingrock $AX $AZ 1; w 3
cmd "item replace entity @s hotbar.7 with botania:twig_wand"; w 3; c select 8 >/dev/null; w 2
click_point $AX $AZ "$Y.75" "$AZ.5"; w 8
same "8D4 the wand crafts one player head" "$(held_and_dropped minecraft:player_head 12)" 1
check "8D4 that carries the name tag's name as its profile" "$(slot_data minecraft:player_head '.components."minecraft:profile"') $(data_value "entity @e[type=minecraft:item,nbt={Item:{id:\"minecraft:player_head\"}},limit=1] Item.components")" "Botanist"
same "8D4 the altar's slots are cleared and its mana used" "$(altar_items)/$(field mana $AX $AZ)" 0/0
SKIN=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
book_in(){ # PAGE: a fresh altar with the four other ingredients and a written book titled Skinned
  wipe; survival
  put botania:runic_altar $AX $AZ
  for i in "${HEAD_IN[@]}"; do drop_y "$Y.8" "$i" $AX $AZ; w 4; done
  drop_with "$Y.8" minecraft:written_book "\"minecraft:written_book_content\":{title:\"Skinned\",author:\"Botanist\",pages:[\"$1\"]}" $AX $AZ; w 40
}
book_in "no skin here"
same "8D4 a written book with no texture on its pages matches nothing" "$(field cap $AX $AZ)" 0
book_in "$SKIN"
same "8D4 a book whose page is a texture hash fills the five slots for 22500 mana" "$(altar_items)/$(field cap $AX $AZ)" 5/22500
bmana $AX $AZ 22500; w 3
drop_y "$Y.8" botania:livingrock $AX $AZ 1; w 3
cmd "item replace entity @s hotbar.7 with botania:twig_wand"; w 3; c select 8 >/dev/null; w 2
click_point $AX $AZ "$Y.75" "$AZ.5"; w 8
same "8D4 the wand crafts one player head from the book" "$(held_and_dropped minecraft:player_head 12)" 1
head="$(slot_data minecraft:player_head '.components."minecraft:profile"') $(data_value "entity @e[type=minecraft:item,nbt={Item:{id:\"minecraft:player_head\"}},limit=1] Item.components")"
want=$(printf '{"textures":{"SKIN":{"url":"https://textures.minecraft.net/texture/%s"}}}' $SKIN | base64 -w0)
check "8D4 named after the book's title" "$head" "Skinned"
check "8D4 and wearing the skin its page names" "$head" "$want"
home

echo "== 8L1: the Lexica has the slice-8 entries, the elven trade and lore pages and the elven model"
wipe; creative
ENTRIES=assets/botania/lexicon/entries
BOOK_ENTRIES=(alfhomancy/intro alfhomancy/elf_resources alfhomancy/elven_lore alfhomancy/elf_message mana/dreamwood_spreader tools/elf_gear tools/rainbow_rod
              misc/head_creating misc/decorative_blocks generating_flowers/kekimurus mana/spark_upgrades mana/spark_changer devices/mana_conjuration)
for e in alfhomancy misc; do
  if [ -f "assets/botania/lexicon/categories/$e.json" ]; then ok "8L1 the book ships the $e category"; else no "8L1 the book ships the $e category" "missing"; fi
done
for e in "${BOOK_ENTRIES[@]}"; do
  if [ -f "$ENTRIES/$e.json" ]; then ok "8L1 the book ships $e"; else no "8L1 the book ships $e" "$ENTRIES/$e.json is missing"; fi
done
check "8L1 the pool entry has the managlass page (pool11)" "$(grep -s 'botania.page.pool11' $ENTRIES/mana/pool.json)" "pool11"
check "8L1 the elven trade page kind is in the alfhomancy entries" "$(grep -rls 'elven_trade' $ENTRIES 2>/dev/null | head -3)" "alfhomancy"
nocheck "8L1 no book file was skipped at load" "$(grep -F '[botania] lexicon:' "$GAMELOG")" "skipped"
check "8X3 the portal multiblock page is text, not a drawn layout (a .port line in the intro)" "$(grep -hoE '\.port"' $ENTRIES/alfhomancy/intro.json 2>/dev/null | head -1)" "port"
for e in "${BOOK_ENTRIES[@]}"; do
  [ -f "$ENTRIES/$e.json" ] && book_entry 8L1 s8 "${e%/*}" "${e#*/}"
done
book_entry 8L1 s8 mana pool
c close >/dev/null 2>&1; w 6
hold botania:lexicon; c look 0 90 >/dev/null; w 6
shot s8-lexicon-plain.png
hold "botania:lexicon[botania:elven_unlock=true]"; w 6
shot s8-lexicon-elven.png
drawn "8L1 a Lexica with the elven unlock draws the gold elven model in the hotbar" F3C81B 20 "0.31 0.90 0.39 1.0" 100 s8-lexicon-elven.png s8-lexicon-plain.png
c look 0 0 >/dev/null
skip "8L1 visual: jar text, elven trade overlay and lore pages (tests/results/s8-book-*.png)"
home

echo "== 8X4: the Great Fairy Ring is not in this slice"
same "8X4 no botania:pixie_ring recipe" "$(recipe_known botania:pixie_ring)" no
r=$(say "give @s botania:pixie_ring")
if echo "$r" | grep -q '"success": *false\|rror\|nknown'; then ok "8X4 botania:pixie_ring is not an item yet"; else no "8X4 botania:pixie_ring is not an item yet" "$r"; fi
cmd "clear @s"

echo "== left for phase 2"
open_gate x 1000000 1000000
step_to 62
toss botania:manasteel_ingot
step 6
same "8G7 before the restart the core is open and holds one ingot" "$(pfield state)/$(pfield stacks)" on_z/1
t_open=$(pfield ticksOpen)
thaw
w 5
save_and_relaunch
w 40
c options-set chatVisibility 2 >/dev/null
same "8G7 the open state survives the restart" "$(pfield state)" on_z
same "8G7 and the held stack" "$(pfield stacks)" 1
t_after=$(pfield ticksOpen)
if isnum "$t_open" && isnum "$t_after" && [ "$t_after" -gt "$t_open" ]; then ok "8G7 ticksOpen kept counting from where it was ($t_open -> $t_after)"; else no "8G7 ticksOpen kept counting" "[$t_open] -> [$t_after]"; fi
same "8G7 the pylons are still lit" "$(pyl_lit)" true/true
frozen
toss botania:manasteel_ingot
step 7
same "8G7 a second ingot completes the trade begun before the restart" "$(items_of botania:elementium_ingot)/$(pfield stacks)" 1/0
thaw
nocheck "8D1 no missing botania texture over the whole run" "$(grep -i "missing texture" "$GAMELOG" | grep -i botania)" "botania"

c options-set chatVisibility 0 >/dev/null
shutdown
ingame_finish
