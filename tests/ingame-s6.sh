#!/bin/bash
# Botania slice 6 in game: sparks and augments, Spark Tinkerer, catalysts, Mana Pylon and Enchanter, terra plate, terrasteel, Lexica (docs/slices/s6.md §8).
# shellcheck source=tests/lib/ingame-common.sh
source "$(dirname "$0")/lib/ingame-common.sh"
ingame_init 6

# One arena (x, z 0..40, blocks at Y), wiped between cases so no spark, pool or book reaches into the next one.
AX=20; AZ=20; CTX=38; CTZ=36
SX=$((AX - 3)); DX=$((AX + 3)) # a source and a target 6 apart, inside the sparks' 12-block reach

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
set_at(){ cmd "setblock $2 $Y $3 $1"; w 2; } # STATE X Z
air_at(){ cmd "setblock $1 $Y $2 minecraft:air"; w 2; }
pool_at(){ put botania:mana_pool "$1" "$2"; bmana "$1" "$2" "$3"; } # X Z MANA
spent(){ # LABEL BEFORE AFTER LO HI: BEFORE - AFTER in range
  if isnum "$2" && isnum "$3"; then between "$1" $(($2 - $3)) "$4" "$5"; else no "$1" "before [$2] after [$3]"; fi
}
grew(){ # LABEL BEFORE AFTER LO HI: AFTER - BEFORE in range
  if isnum "$2" && isnum "$3"; then between "$1" $(($3 - $2)) "$4" "$5"; else no "$1" "before [$2] after [$3]"; fi
}
field(){ parse "$1" "$(info "$2" "$3")"; }        # KEY X Z
sfield(){ parse "$1" "$(spark_info "$2" "$3")"; } # KEY X Z: of the spark above the block at X Y Z
sparks(){ entity_count "type=botania:spark"; }
hold(){ cmd "item replace entity @s hotbar.0 with $1 ${2:-1}"; w 2; c select 1 >/dev/null; w 2; } # ITEM [N]
empty_hand(){ c select 9 >/dev/null; w 2; }
wand_hand(){ cmd "item replace entity @s hotbar.7 with botania:twig_wand"; w 3; c select 8 >/dev/null; w 2; }
clear_offhand(){ cmd "item replace entity @s weapon.offhand with minecraft:air"; w 2; }
survival(){ cmd "gamemode survival"; cmd "clear @s"; w 2; }
creative(){ cmd "gamemode creative"; cmd "clear @s"; w 2; }
click_top(){ # X Z [sneak]: right-click the top of the block at X Y Z from 2 south
  ptp "$1.5" $Y "$(($2 + 2)).5"; w 3
  [ "${3:-}" = sneak ] && { c key shift down >/dev/null; w 2; }
  c look-at block "$1" $Y "$2" up >/dev/null || c look-at "$1.5" "$Y.1" "$2.5" >/dev/null # the driver finds no face on a 3/16 block
  w 2
  target_is "$1" "$Y" "$2" || no "SETUP crosshair on $1 $Y $2" "$(c looking-at | head -c 200)"
  c mouse right click >/dev/null; w 4
  [ "${3:-}" = sneak ] && { c key shift up >/dev/null; w 2; }
  return 0
}
break_by_hand(){ # X Z: a survival player mines the block at X Y Z with an iron pickaxe, then steps away
  survival; hold minecraft:iron_pickaxe
  ptp "$1.5" $Y "$(($2 + 2)).5"; w 3
  c break "$1" $Y "$2" >/dev/null; w 2
  home
}
face_spark(){ ptp "$1.5" $Y "$(($2 + 2)).5"; w 3; c look-at "$1.5" "$((Y + 1)).5" "$2.5" >/dev/null; w 2; } # X Z
click_spark(){ # X Z [sneak]: right-click the spark above the block at X Y Z with the held item
  ptp "$1.5" $Y "$(($2 + 2)).5"; w 3
  [ "${3:-}" = sneak ] && { c key shift down >/dev/null; w 2; }
  c look-at "$1.5" "$((Y + 1)).5" "$2.5" >/dev/null; w 2
  c mouse right click >/dev/null; w 4 # `looking-at` does not report general entities, so the caller's readout is the proof
  [ "${3:-}" = sneak ] && { c key shift up >/dev/null; w 2; }
  return 0
}
spark_on(){ # X Z [UPGRADE] [COLOUR]: a spark placed by hand on the block at X Z, then augmented and dyed by hand
  clear_offhand
  hold botania:spark
  click_top "$1" "$2"
  if [ "${3:-none}" != none ]; then hold "botania:spark_upgrade_$3"; click_spark "$1" "$2"; fi
  if [ "${4:-white}" != white ]; then hold "minecraft:$4_dye"; click_spark "$1" "$2"; fi
  home
  same "SETUP the spark on $1 $Y $2" "$(sfield upgrade "$1" "$2")/$(sfield network "$1" "$2")" "${3:-none}/${4:-white}"
}
flow(){ # LABEL SRC_X SRC_Z DST_X DST_Z TICKS WANT: with ticking frozen, TICKS ticks move exactly WANT mana
  local s0 d0 s1 d1
  cmd "tick freeze"; sleep 1
  s0=$(mana "$2" "$3"); d0=$(mana "$4" "$5")
  step "$6"
  s1=$(mana "$2" "$3"); d1=$(mana "$4" "$5")
  cmd "tick unfreeze"
  spent "$1: the source loses $7" "$s0" "$s1" "$7" "$7"
  grew "$1: the target gains $7" "$d0" "$d1" "$7" "$7"
}
pair(){ # SOURCE_UPGRADE TARGET_UPGRADE: a pool of 500000 at SX and an empty one at DX, each with its spark
  wipe
  put botania:mana_pool $DX $AZ; spark_on $DX $AZ "$2"
  put botania:mana_pool $SX $AZ; spark_on $SX $AZ "$1"
  bmana $SX $AZ 500000
  w 5
}
platform(){ # X Z: the livingrock and lapis 3x3 under a plate
  local dx dz block
  for dx in -1 0 1; do
    for dz in -1 0 1; do
      block=botania:livingrock
      (((dx + dz) % 2 != 0)) && block=minecraft:lapis_block
      cmd "setblock $(($1 + dx)) $((Y - 1)) $(($2 + dz)) $block"
    done
  done
  w 2
}
plate_at(){ platform "$1" "$2"; put botania:terra_plate "$1" "$2"; } # X Z
INPUTS=(botania:manasteel_ingot botania:mana_pearl botania:mana_diamond)
plate_inputs(){ local i; for i in "${INPUTS[@]}"; do drop_y "$Y.5" "$i" "$1" "$2"; done; w 5; } # X Z
gives_as(){ # ROW ID NAME: /give works and its feedback carries the jar's English name
  local r
  r=$(say "give @s $2")
  if echo "$r" | grep -q '"success": *true' && echo "$r" | grep -qF "$3"; then ok "$1 /give $2 names it $3"
  else no "$1 /give $2 names it $3" "$r"; fi
}
heard_once(){ # LABEL SOUND BEFORE
  local after
  after=$(heard_count "$2")
  if isnum "$3" && isnum "$after"; then between "$1 (the client heard $2)" $((after - $3)) 1 1; else no "$1" "heard [$3] -> [$after]"; fi
}
craft_data(){ # ROW RECIPE: craft data/botania/recipe/RECIPE.json at the crafting table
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

launch fresh
ingame_platform -2 -2 44 44 $AX $((AZ + 12))
c options-set chatVisibility 2 >/dev/null  # chat would cover the HUD box; restored before the shutdown
cmd "gamerule spawn_mobs false"
wipe

echo "== 6K1: the slice-6 content registers with jar names, textures and its crafting recipes"
nocheck "6K1 no missing botania texture at load" "$(grep -i "missing texture" "$GAMELOG" | grep -i botania)" "botania"
for e in "spark:Spark" "spark_upgrade_dispersive:Spark Augment: Dispersive" "spark_upgrade_dominant:Spark Augment: Dominant" \
         "spark_upgrade_recessive:Spark Augment: Recessive" "spark_upgrade_isolated:Spark Augment: Isolated" \
         "spark_changer:Spark Tinkerer" "alchemy_catalyst:Alchemy Catalyst" "conjuration_catalyst:Conjuration Catalyst" \
         "mana_pylon:Mana Pylon" "terra_plate:Terrestrial Agglomeration Plate" "terrasteel_ingot:Terrasteel Ingot" \
         "terrasteel_nugget:Terrasteel Nugget" "terrasteel_block:Block of Terrasteel" "enchanter:Mana Enchanter"; do
  cmd "clear @s"; gives_as 6K1 "botania:${e%%:*}" "${e#*:}"
done
cmd "clear @s"
put minecraft:crafting_table $CTX $CTZ
for r in spark alchemy_catalyst mana_pylon terra_plate; do craft_data 6K1 "$r"; done
creative

echo "== 6X1: augments, Spark Tinkerer and Conjuration Catalyst craft now that Alfheim ships (slice 8, 8D1)"
same "6X1 control: the recipe manager knows botania:spark" "$(recipe_known botania:spark)" yes
same "6X1 control: one shipped recipe makes botania:alchemy_catalyst" "$(makes botania:alchemy_catalyst)" 1
for r in spark_upgrade_dispersive spark_upgrade_dominant spark_upgrade_recessive spark_upgrade_isolated spark_changer conjuration_catalyst; do
  same "6X1 the recipe manager has botania:$r" "$(recipe_known "botania:$r")" yes
  same "6X1 one shipped recipe makes botania:$r" "$(makes "botania:$r")" 1
  craft_data 6X1 "$r"
done
creative

echo "== 6C1, 6C2, 6X2: 117 catalyst recipes ship, 5 are deferred, short_grass is respelled" # slice 7 added mana_quartz_deconstruct and four plain infusions, slice 8 elf_quartz_deconstruct and mana_glass, slice 9 the 10 petites, hydroangeas_motif (catalyst) and grass_seeds (plain)
same "6C1 shipped infusion recipes with and without a catalyst" "$(python3 -c '
import json
from pathlib import Path
docs = [json.loads(p.read_text()) for p in Path("data/botania/recipe/mana_infusion").glob("*.json")]
n = sum("catalyst" in d for d in docs)
print(n, len(docs) - n)')" "117 13"
deferred=0
for r in blaze_quartz_deconstruct dark_quartz_deconstruct lavender_quartz_deconstruct red_quartz_deconstruct sunny_quartz_deconstruct; do
  [ -e "data/botania/recipe/mana_infusion/$r.json" ] && deferred=$((deferred + 1))
  same "6X2 the deferred recipe botania:mana_infusion/$r stays out" "$(recipe_known "botania:mana_infusion/$r")" no
done
same "6X2 none of the 5 deferred recipes ships" "$deferred" 0
for r in agricarnation_chibi bellethorn_chibi bubbell_chibi clayconia_chibi hopperhock_chibi jiyuulia_chibi marimorphosis_chibi \
         rannuncarpus_chibi solegnolia_chibi tangleberrie_chibi hydroangeas_motif grass_seeds; do
  same "6X2 the recipe manager has botania:mana_infusion/$r (slice 9)" "$(recipe_known "botania:mana_infusion/$r")" yes
done
same "6X2 elf_quartz_deconstruct ships (slice 8)" "$(recipe_known botania:mana_infusion/elf_quartz_deconstruct)" yes
for r in grass grass_to_fern dead_bush_to_grass; do
  file=data/botania/recipe/mana_infusion/$r.json
  check "6C2 $r names minecraft:short_grass" "$(cat "$file" 2>/dev/null)" '"minecraft:short_grass"'
  nocheck "6C2 $r no longer names minecraft:grass" "$(cat "$file" 2>/dev/null)" '"minecraft:grass"'
  same "6C2 the recipe manager has mana_infusion/$r" "$(recipe_known "botania:mana_infusion/$r")" yes
done

ALC=botania:alchemy_catalyst; CON=botania:conjuration_catalyst; BARE=minecraft:dirt
infuse(){ # ROW UNDER INPUT OUTPUT [COUNT MANA]: INPUT thrown into a pool over UNDER; OUTPUT none means nothing happens
  local under=${2#*:}
  air_at $AX $AZ; cmd "setblock $AX $((Y - 1)) $AZ $2"
  cmd "kill @e[type=minecraft:item]"; pool_at $AX $AZ 100000; w 8 # a leftover item would be infused by the new pool
  pool_drop "$3" $AX $AZ; w 12
  if [ "$4" = none ]; then
    same "$1 ${3#*:} over $under stays as it was" "$(dropped "$3" 30)" 1
    spent "$1 ${3#*:} over $under costs nothing" 100000 "$(mana $AX $AZ)" 0 0
  else
    same "$1 ${3#*:} over $under becomes $5 x ${4#*:}" "$(dropped "$4" 30)" "$5"
    spent "$1 ${3#*:} over $under costs $6" 100000 "$(mana $AX $AZ)" "$6" "$6"
  fi
}
wipe
infuse 6C1 $ALC  minecraft:oak_log     minecraft:spruce_log 1 40
infuse 6C1 $CON  minecraft:oak_log     none
infuse 6C1 $BARE minecraft:oak_log     none
infuse 6C2 $ALC  minecraft:short_grass minecraft:fern 1 500
infuse 6C2 $CON  minecraft:short_grass minecraft:short_grass 2 800
infuse 6C2 $BARE minecraft:short_grass botania:grass_seeds 1 2500 # slice 9's plain grass_seeds recipe: no catalyst needed
infuse 6C2 $ALC  minecraft:dead_bush   minecraft:short_grass 1 500
infuse 6C2 $CON  minecraft:dead_bush   none
infuse 6C2 $BARE minecraft:dead_bush   none
infuse 6C1 $CON  minecraft:coal        minecraft:coal 2 2100
infuse 6C1 $ALC  minecraft:coal        none
infuse 6C1 $BARE minecraft:coal        none
infuse 6C1 $ALC  minecraft:cobblestone minecraft:sand 1 50
infuse 6C1 $CON  minecraft:cobblestone none
infuse 6C1 $BARE minecraft:cobblestone none
infuse 6C1 $ALC  minecraft:iron_ingot  botania:manasteel_ingot 1 3000
infuse 6X2 $ALC  botania:elf_quartz    botania:quartz_elven 4 25 # slice 8: the 17th deferred recipe ships
skip "6C3 the pool's catalyst overlay render is not ported"

echo "== 6K2: a spark attaches once to a pool or plate; an off-hand dye sets its network"
wipe; survival; clear_offhand
put botania:mana_pool $AX $AZ
hold botania:spark 3; click_top $AX $AZ
same "6K2 a spark attaches on a mana pool" "$(sparks)" 1
same "6K2 and is used up in survival" "$(inv_count botania:spark)" 2
same "6K2 white, with no augment" "$(sfield network $AX $AZ)/$(sfield upgrade $AX $AZ)" white/none
same "6K2 and visible" "$(sfield invis $AX $AZ)" false
click_top $AX $AZ
same "6K2 a second spark is refused" "$(sparks)" 1
same "6K2 and stays in the hand" "$(inv_count botania:spark)" 2
set_at minecraft:stone $((AX + 4)) $AZ; click_top $((AX + 4)) $AZ
same "6K2 none attaches to stone" "$(sparks)" 1
put botania:mana_pool $((AX - 4)) $AZ
cmd "item replace entity @s weapon.offhand with minecraft:red_dye 2"; w 2
click_top $((AX - 4)) $AZ
same "6K2 an off-hand dye sets the network" "$(sfield network $((AX - 4)) $AZ)" red
same "6K2 and one dye is used" "$(inv_count minecraft:red_dye)" 1
clear_offhand
for v in diluted_pool creative_pool fabulous_pool; do
  wipe
  put "botania:$v" $AX $AZ
  hold botania:spark; click_top $AX $AZ
  same "6K2 a spark attaches on the $v" "$(sparks)" 1
done
wipe; plate_at $AX $AZ
hold botania:spark; click_top $AX $AZ
same "6K2 a spark attaches on the plate" "$(sfield upgrade $AX $AZ)" none
creative; put botania:mana_pool $((AX + 4)) $AZ; hold botania:spark; click_top $((AX + 4)) $AZ
same "6K2 in creative the spark is kept" "$(inv_count botania:spark)" 1

echo "== 6K9: a dispenser attaches a spark"
wipe
put botania:mana_pool $AX $AZ
set_at "minecraft:dispenser[facing=east]" $((AX - 1)) $AZ
cmd "item replace block $((AX - 1)) $Y $AZ container.0 with botania:spark 2"
in_dispenser(){ test_count "items block $((AX - 1)) $Y $AZ container.* botania:spark"; }
set_at minecraft:redstone_block $((AX - 2)) $AZ; w 10
same "6K9 the dispenser attaches one spark to the pool in front" "$(sparks)/$(sfield upgrade $AX $AZ)" 1/none
same "6K9 and uses it up" "$(in_dispenser)" 1
air_at $((AX - 2)) $AZ; w 10; set_at minecraft:redstone_block $((AX - 2)) $AZ; w 10
same "6K9 a pool that has one gets no second" "$(sparks)" 1
same "6K9 and the dispenser keeps the item" "$(in_dispenser)" 1

echo "== 6K8: a spark whose block is gone drops itself and its augment"
wipe; creative
put botania:mana_pool $AX $AZ; spark_on $AX $AZ dominant
cmd "clear @s"; air_at $AX $AZ; w 15
same "6K8 the spark is gone" "$(sparks)" 0
same "6K8 it drops a spark" "$(dropped botania:spark 30)" 1
same "6K8 and its augment" "$(dropped botania:spark_upgrade_dominant 30)" 1

echo "== 6K7, 6X3: a sneaking wand click takes the augment, then the spark; a plain one shows the network"
wipe; creative
put botania:mana_pool $AX $AZ; spark_on $AX $AZ dominant
put botania:mana_pool $((AX + 5)) $AZ; spark_on $((AX + 5)) $AZ
survival; wand_hand; click_spark $AX $AZ
same "6K7 a plain click leaves the augment" "$(sfield upgrade $AX $AZ)" dominant
same "6K7 and both sparks" "$(sparks)" 2
click_spark $AX $AZ; shot s6-spark-indicator.png
skip "6K7 visual: a sparkle line to the other spark of the network (tests/results/s6-spark-indicator.png)"
skip "6X3 sent level-wide; one player cannot tell who else would see it"
click_spark $AX $AZ sneak
same "6K7 a sneaking click removes the augment" "$(sfield upgrade $AX $AZ)" none
same "6K7 and drops it" "$(held_and_dropped botania:spark_upgrade_dominant 30)" 1
same "6K7 the spark stays" "$(sparks)" 2
wand_hand; click_spark $AX $AZ sneak
same "6K7 a second sneaking click removes the spark" "$(sparks)" 1
same "6K7 and drops it" "$(held_and_dropped botania:spark 30)" 1

echo "== 6K5: networks are dye colours (scenario B)"
wipe; creative
plate_at $DX $AZ; spark_on $DX $AZ
put botania:mana_pool $SX $AZ; spark_on $SX $AZ
plate_inputs $DX $AZ
bmana $SX $AZ 500000; w 5
flow "6K5 white to white over 10 ticks" $SX $AZ $DX $AZ 10 10000
survival; hold minecraft:red_dye 2; click_spark $SX $AZ
same "6K5 a dye click recolours the pool's spark" "$(sfield network $SX $AZ)" red
same "6K5 and uses one dye" "$(inv_count minecraft:red_dye)" 1
click_spark $SX $AZ
same "6K5 the same colour again uses none" "$(inv_count minecraft:red_dye)" 1
home; w 5
flow "6K5 red to white moves nothing" $SX $AZ $DX $AZ 10 0
click_spark $DX $AZ
same "6K5 the plate's spark turns red too" "$(sfield network $DX $AZ)" red
home; w 5
flow "6K5 red to red moves again" $SX $AZ $DX $AZ 10 10000

echo "== 6K3: a sparked pool feeds sparked plates, at most 1000 a tick each, split evenly"
wipe; creative
WX=$((AX - 4)); EX=$((AX + 4))
plate_at $WX $AZ; spark_on $WX $AZ
plate_at $EX $AZ; spark_on $EX $AZ
put botania:mana_pool $AX $AZ; spark_on $AX $AZ
plate_inputs $WX $AZ; plate_inputs $EX $AZ
w 5
cmd "tick freeze"; sleep 1
w0=$(mana $WX $AZ); e0=$(mana $EX $AZ)
bt mana $AX $Y $AZ 1000 >/dev/null
step 1
grew "6K3 1000 mana between two plates: 500 west" "$w0" "$(mana $WX $AZ)" 500 500
grew "6K3 and 500 east" "$e0" "$(mana $EX $AZ)" 500 500
same "6K3 and the pool is empty" "$(mana $AX $AZ)" 0
w0=$(mana $WX $AZ); e0=$(mana $EX $AZ)
bt mana $AX $Y $AZ 600000 >/dev/null
step 10
grew "6K3 with plenty, 1000 a tick each: west" "$w0" "$(mana $WX $AZ)" 10000 10000
grew "6K3 and east" "$e0" "$(mana $EX $AZ)" 10000 10000
same "6K3 out of the pool" "$(mana $AX $AZ)" 580000
same "6K3 the pool's spark lists both plates" "$(sfield outgoing $AX $AZ)" 2
cmd "tick unfreeze"

echo "== 6K4: Dominant pulls, Recessive pushes, Isolated takes no part"
creative
for e in none:none:0 none:dominant:10000 recessive:none:10000 recessive:dispersive:10000 recessive:dominant:0 \
         recessive:recessive:0 recessive:isolated:0 isolated:dominant:0 isolated:none:0; do
  IFS=: read -r from to want <<< "$e"
  pair "$from" "$to"
  flow "6K4 a $from pool beside a $to pool, 10 ticks" $SX $AZ $DX $AZ 10 "$want"
done
wipe; creative
plate_at $DX $AZ; spark_on $DX $AZ
put botania:mana_pool $SX $AZ; spark_on $SX $AZ isolated
plate_inputs $DX $AZ
bmana $SX $AZ 500000; w 5
flow "6K4 a plate registering with an isolated pool is fed" $SX $AZ $DX $AZ 10 10000

echo "== 6K6: no shipped item holds mana, so Dispersive gives none and otherwise acts as plain"
wipe; creative
plate_at $DX $AZ; spark_on $DX $AZ
put botania:mana_pool $SX $AZ; spark_on $SX $AZ dispersive
bmana $SX $AZ 500000
survival; hold botania:lexicon; ptp "$SX.5" $Y "$((AZ + 2)).5"; w 40
spent "6K6 a player in range is given nothing" 500000 "$(mana $SX $AZ)" 0 0
home; plate_inputs $DX $AZ; w 5
flow "6K6 it feeds a plate like a plain spark" $SX $AZ $DX $AZ 10 10000

echo "== 6K10: the spark's renderer and wand HUD"
wipe; creative
put botania:mana_pool $SX $AZ; spark_on $SX $AZ dominant red
put botania:mana_pool $DX $AZ; spark_on $DX $AZ recessive blue
cmd "clear @s"; face_spark $SX $AZ; empty_hand; w 4; shot s6-spark-nowand.png
wand_hand; w 4; shot s6-spark-wand.png
face_spark $DX $AZ; w 4; shot s6-spark-recessive-wand.png
home
skip "6K10 visual: sprite, network star, rune and the HUD's name, augment and colour (tests/results/s6-spark-*.png)"
nocheck "6K10 phantom ink is not shipped, so a spark cannot be hidden" "$(say "give @s botania:phantom_ink")" '"success": *true'

echo "== 6T1: the Spark Tinkerer"
wipe; creative
TZ=$((AZ - 1)) # the redstone block's cell, north of the Tinkerer
put botania:mana_pool $((AX + 1)) $AZ; spark_on $((AX + 1)) $AZ
set_at "minecraft:comparator[facing=east]" $((AX - 1)) $AZ
put botania:spark_changer $AX $AZ
t_augment(){ field augment $AX $AZ; }
spark_has(){ sfield upgrade $((AX + 1)) $AZ; }
pulse(){ set_at minecraft:redstone_block $AX $TZ; w 6; }
release(){ air_at $AX $TZ; w 4; }
put_augment(){ survival; hold "botania:spark_upgrade_$1"; click_top $AX $AZ; home; } # UPGRADE
same "6T1 a new Tinkerer is empty and starts powered" "$(t_augment)/$(field powered $AX $AZ)/$(field comparator $AX $AZ)" none/true/0
survival; hold minecraft:stick; click_top $AX $AZ
same "6T1 it takes only augments" "$(t_augment)" none
put_augment dominant
same "6T1 a right-click puts an augment in" "$(t_augment)" botania:spark_upgrade_dominant
same "6T1 out of the hand" "$(inv_count botania:spark_upgrade_dominant)" 0
same "6T1 comparator ordinal + 1 = 3" "$(comp_signal $((AX - 1)) $AZ)" 3
pulse
same "6T1 a signal on a Tinkerer still marked powered swaps nothing" "$(spark_has)" none
release
same "6T1 signal 0 clears powered" "$(field powered $AX $AZ)" false
pulse
same "6T1 a rising signal gives the spark the augment" "$(spark_has)" dominant
same "6T1 and the Tinkerer is empty" "$(t_augment)" none
same "6T1 comparator 0 when empty" "$(comp_signal $((AX - 1)) $AZ)" 0
w 30
same "6T1 staying powered swaps no more" "$(spark_has)/$(t_augment)" dominant/none
release; pulse
same "6T1 the next rising signal takes it back" "$(spark_has)/$(t_augment)" none/botania:spark_upgrade_dominant
release
survival; empty_hand; click_top $AX $AZ
same "6T1 an empty hand takes the augment back" "$(t_augment)/$(inv_count botania:spark_upgrade_dominant)" none/1
put_augment dominant; pulse; release
same "6T1 the spark takes dominant again" "$(spark_has)" dominant
put_augment recessive
same "6T1 comparator 4 with a recessive augment" "$(comp_signal $((AX - 1)) $AZ)" 4
pulse; release
same "6T1 two different augments are exchanged" "$(spark_has)/$(t_augment)" recessive/botania:spark_upgrade_dominant
break_by_hand $AX $AZ
same "6T1 breaking it drops the augment" "$(held_and_dropped botania:spark_upgrade_dominant 30)" 1

echo "== 6Y1: a Mana Pylon counts as 8 bookshelves"
wipe
set_at minecraft:enchanting_table $AX $AZ
offer(){ # sets OFFER to the third level cost the table at AX AZ offers a diamond sword
  OFFER=
  survival
  cmd "item replace entity @s hotbar.0 with minecraft:diamond_sword"; w 2
  ptp "$AX.5" $Y "$((AZ + 1)).5"; w 3
  open_block $AX $AZ station 6Y1 "the enchanting table" || return
  c click-slot 0 shift >/dev/null; w 10
  OFFER=$(c menu | python3 -c 'import json, sys; print(json.load(sys.stdin)["info"]["costs"][2])' 2>/dev/null)
  c close >/dev/null; w 3
}
offer; between "6Y1 control: no bookshelf, at most level 8" "$OFFER" 0 8
put botania:mana_pylon $((AX + 2)) $AZ
offer; between "6Y1 one pylon: 8 power, level 16..20" "$OFFER" 16 20
put botania:mana_pylon $((AX - 2)) $AZ
offer; same "6Y1 two pylons reach level 30" "$OFFER" 30
same "6Y2 a lone pylon is not activated" "$(field activated $((AX + 2)) $AZ)/$(field center $((AX + 2)) $AZ)" false/none
creative

# The s6.md §5.4 pattern as "dx:dz" from the lapis block, written for axis z.
OBSIDIAN=(-2:-1 -2:0 -2:1 -1:-2 -1:0 -1:2 0:-2 0:-1 0:0 0:1 0:2 1:-2 1:0 1:2 2:-1 2:0 2:1)
FLOWERS=(-3:-4 -3:4 -1:-1 -1:1 0:-5 0:5 1:-1 1:1 3:-4 3:4)
PYLONS=(-3:-4 -3:4 0:-5 0:5 3:-4 3:4)
cell(){ # AXIS DX:DZ: sets CX CZ to that pattern cell, turned for AXIS
  local dx=${2%:*} dz=${2#*:}
  if [ "$1" = z ]; then CX=$((AX + dx)); CZ=$((AZ + dz)); else CX=$((AX + dz)); CZ=$((AZ + dx)); fi
}
pattern(){ # AXIS: the enchanter layout around a lapis block at AX AZ
  local o
  for o in "${OBSIDIAN[@]}"; do cell "$1" "$o"; cmd "setblock $CX $((Y - 1)) $CZ minecraft:obsidian"; done
  cell "$1" 2:0; cmd "setblock $CX $((Y - 1)) $CZ minecraft:crying_obsidian"
  for o in "${FLOWERS[@]}"; do cell "$1" "$o"; cmd "setblock $CX $Y $CZ botania:white_mystical_flower"; done
  for o in "${PYLONS[@]}"; do cell "$1" "$o"; cmd "setblock $CX $((Y + 1)) $CZ botania:mana_pylon"; done
  cmd "setblock $AX $Y $AZ minecraft:lapis_block"; w 3
}
wand_click(){ wand_hand; click_top $AX $AZ; }
formed(){ # AXIS: a wiped arena with a formed, empty enchanter at AX AZ, the player in survival
  wipe; pattern "$1"; creative; wand_click; home
  check "SETUP the enchanter formed ($1)" "$(block_state $AX $Y $AZ)" "botania:enchanter\[.*axis=$1"
  survival
}
efield(){ field "$1" $AX $AZ; } # KEY
book(){ # ENCHANT LEVEL DX: an enchanted book DX blocks east of the enchanter
  cmd "summon minecraft:item $((AX + $3)).5 $Y.1 $AZ.5 {Item:{id:\"minecraft:enchanted_book\",count:1,components:{\"minecraft:stored_enchantments\":{\"minecraft:$1\":$2}}}}"
}
start(){ hold minecraft:diamond_sword; click_top $AX $AZ; wand_click; } # put a sword in and click with the wand
list_len(){ if [ -z "$1" ]; then echo 0; else echo "$1" | tr , '\n' | wc -l; fi; }
pylon_states(){ # AXIS KEY...: how many of the six pylons answer what
  local axis=$1 o I k line
  shift
  for o in "${PYLONS[@]}"; do
    cell "$axis" "$o"
    I=$(say "botania info $CX $((Y + 1)) $CZ")
    line=
    for k in "$@"; do line+=" $(parse "$k" "$I")"; done
    echo "${line# }"
  done | sort | uniq -c | sed -E 's/^ +//'
}

echo "== 6E1: the wand forms the enchanter from a lapis block in the pattern"
wipe; pattern z
cell z 0:5; cmd "setblock $CX $((Y + 1)) $CZ minecraft:air"; w 2
creative; wand_click
check "6E1 with a pylon missing it stays lapis" "$(block_state $AX $Y $AZ)" "minecraft:lapis_block"
cmd "setblock $CX $((Y + 1)) $CZ botania:mana_pylon"
cell z 1:0; cmd "setblock $CX $((Y - 1)) $CZ minecraft:dirt"; w 2
wand_click
check "6E1 with an obsidian missing it stays lapis" "$(block_state $AX $Y $AZ)" "minecraft:lapis_block"
cmd "setblock $CX $((Y - 1)) $CZ minecraft:obsidian"; w 2
h0=$(heard_count botania:enchanter_form)
wand_click
check "6E1 the full pattern forms a Mana Enchanter along z" "$(block_state $AX $Y $AZ)" "botania:enchanter\[.*axis=z"
heard_once "6E1 forming plays its sound" botania:enchanter_form "$h0"
same "6E1 the readout shows the axis" "$(efield axis)" z
wipe; pattern x; creative; wand_click
check "6E1 the turned pattern forms along x" "$(block_state $AX $Y $AZ)" "botania:enchanter\[.*axis=x"

echo "== 6E2: only valid, compatible books are gathered, one per 20 ticks"
formed z
hold minecraft:enchanted_book; click_top $AX $AZ
same "6E4 a book is not taken as the item" "$(efield item)" none
hold minecraft:stick; click_top $AX $AZ
same "6E4 nor is an unenchantable item" "$(efield item)" none
hold minecraft:diamond_sword; click_top $AX $AZ
same "6E4 an enchantable item goes in" "$(efield item)" minecraft:diamond_sword
same "6E4 out of the hand" "$(inv_count minecraft:diamond_sword)" 0
empty_hand; click_top $AX $AZ
same "6E4 an idle enchanter gives it back" "$(efield item)/$(inv_count minecraft:diamond_sword)" none/1
book sharpness 1 5
start; w 40
same "6E2 a book outside the 5x5 does not start it" "$(efield stage)" idle
cmd "kill @e[type=minecraft:item]"
book efficiency 1 2
wand_click; w 60
same "6E2 a book that cannot apply to a sword gathers nothing" "$(efield stage)/$(list_len "$(efield enchants)")" idle/0

formed z
book sharpness 1 2; book unbreaking 1 -2
start
cmd "tick freeze"; sleep 1
h0=$(heard_count botania:ding)
gathered(){ # one enchantment is listed for every 20 stage ticks, up to the two books
  local I t want
  I=$(info $AX $AZ)
  t=$(parse stageTicks "$I")
  same "6E2 still gathering" "$(parse stage "$I")" gatherenchants
  if ! isnum "$t"; then no "6E2 one book per 20 ticks" "$I"; return; fi
  want=$((t / 20)); [ "$want" -gt 2 ] && want=2
  same "6E2 after $t stage ticks, one book per 20" "$(list_len "$(parse enchants "$I")")" "$want"
}
gathered; step 20; gathered; step 20; gathered; step 20
I=$(info $AX $AZ); echo "  6E2 gathered: $I"
same "6E2 with no third book it moves on to the mana" "$(parse stage "$I")" gathermana
grew "6E2 each gathered book dings" "$h0" "$(heard_count botania:ding)" 2 2
same "6E3 Sharpness I with Unbreaking I asks for 78750" "$(parse cap "$I")" 78750
cmd "tick unfreeze"

formed z
book sharpness 1 2; book smite 1 -2
start; home; w 80
same "6E2 of two incompatible enchantments one is gathered" "$(efield stage)/$(list_len "$(efield enchants)")" gathermana/1

echo "== 6E3, 6E4, 6Y2: spark-fed mana, 100 ticks of enchanting, 20 of reset"
formed z
PX=$((AX + 6))
put botania:mana_pool $PX $AZ
creative; spark_on $AX $AZ; spark_on $PX $AZ
same "6K2 a spark attaches on the enchanter" "$(sfield upgrade $AX $AZ)" none
survival
bmana $PX $AZ 10000
book sharpness 1 2
start; h0=$(heard_count botania:ding); home
w 90
I=$(info $AX $AZ); echo "  6E3 waiting for mana: $I"
same "6E3 it waits for mana" "$(parse stage "$I")" gathermana
same "6E3 Sharpness I asks for 24937" "$(parse cap "$I")" 24937
same "6E3 the sparked pool gave all it had" "$(parse mana "$I")/$(mana $PX $AZ)" 10000/0
same "6E2 the readout lists the enchantment" "$(parse enchants "$I")" minecraft:sharpness=1
heard_once "6E2 one book, one ding" botania:ding "$h0"
same "6Y2 the six pylons are activated toward the enchanter" "$(pylon_states z activated center)" "6 true $AX,$Y,$AZ"
empty_hand; click_top $AX $AZ
same "6E4 a working enchanter keeps the item" "$(efield item)/$(inv_count minecraft:diamond_sword)" minecraft:diamond_sword/0
face_spark $AX $AZ; shot s6-enchanter-gathering.png
wand_hand; c look-at block $AX $Y $AZ up >/dev/null; w 4; shot s6-enchanter-hud.png
skip "6Y2 visual: wisps from the pylons toward the enchanter (tests/results/s6-enchanter-gathering.png)"
skip "6E3 visual: the floating item, the floor overlay and the HUD's progress pie (tests/results/s6-enchanter-*.png)"
home
h0=$(heard_count botania:enchanter_enchant)
bmana $PX $AZ 100000
w 25
cmd "tick freeze"; sleep 1
I=$(info $AX $AZ); T=$(parse stageTicks "$I"); echo "  6E4 enchanting: $I"
same "6E3 once full it enchants" "$(parse stage "$I")" doenchant
same "6E3 having drawn exactly the 14937 it still needed" "$(mana $PX $AZ)" 85063
same "6Y2 and the pylons go dark" "$(pylon_states z activated)" "6 false"
if isnum "$T" && [ "$T" -lt 99 ]; then
  step $((99 - T))
  same "6E4 still enchanting at 99 stage ticks" "$(efield stage)" doenchant
  step 2
  same "6E4 then it resets" "$(efield stage)" reset
  heard_once "6E4 enchanting plays its sound" botania:enchanter_enchant "$h0"
  step 22
  same "6E4 and is idle 20 ticks later" "$(efield stage)/$(list_len "$(efield enchants)")" idle/0
else
  no "6E4 timing of the enchant and reset stages" "stageTicks [$T]"
fi
cmd "tick unfreeze"; w 3
same "6E2 the book is not consumed" "$(dropped minecraft:enchanted_book 30)" 1
empty_hand; click_top $AX $AZ
check "6E4 the sword comes back with Sharpness I" "$(data_value "entity @s Inventory[{id:\"minecraft:diamond_sword\"}].components")" 'sharpness": *1'

echo "== 6E5: a broken pattern reverts to lapis and drops the item"
formed z
book sharpness 1 2
start; home; w 40
h0=$(heard_count botania:enchanter_fade)
cell z 1:0; cmd "setblock $CX $((Y - 1)) $CZ minecraft:dirt"; w 10
check "6E5 an obsidian removed while it works: lapis block again" "$(block_state $AX $Y $AZ)" "minecraft:lapis_block"
heard_once "6E5 reverting plays its sound" botania:enchanter_fade "$h0"
same "6E5 and the sword drops" "$(dropped minecraft:diamond_sword 30)" 1
formed z
cell z 0:5; cmd "setblock $CX $((Y + 1)) $CZ minecraft:air"; w 20
check "6E5 an idle enchanter notices a missing pylon too" "$(block_state $AX $Y $AZ)" "minecraft:lapis_block"
formed z
hold minecraft:diamond_sword; click_top $AX $AZ; home
break_by_hand $AX $AZ
same "6E4 breaking the enchanter drops the item" "$(held_and_dropped minecraft:diamond_sword 30)" 1
same "6E5 and a block of lapis" "$(held_and_dropped minecraft:lapis_block 30)" 1
creative

echo "== 6P1, 6P2: the plate's platform, recipe, comparator and decay"
wipe
platform $AX $AZ
set_at "minecraft:comparator[facing=east]" $((AX - 1)) $AZ
put botania:terra_plate $AX $AZ; w 5
I=$(info $AX $AZ); echo "  6P1 empty plate: $I"
same "6P1 the platform is recognised" "$(parse platform "$I")" true
same "6P2 empty: no recipe, no mana, comparator 0" "$(parse recipe "$I")/$(parse mana "$I")/$(parse comparator "$I")" none/0/0
cmd "setblock $((AX + 1)) $((Y - 1)) $((AZ + 1)) minecraft:dirt"; w 5
same "6P1 a corner of dirt breaks the platform" "$(field platform $AX $AZ)" false
platform $AX $AZ; w 3
plate_inputs $AX $AZ
I=$(info $AX $AZ)
same "6P1 the three inputs match the terrasteel recipe" "$(parse recipe "$I")" botania:terra_plate/terrasteel_ingot
same "6P1 which asks for 500000" "$(parse cap "$I")" 500000
for e in 1:1 250000:7 499999:14; do
  bmana $AX $AZ "${e%:*}"; w 4
  same "6P2 comparator ${e#*:} at ${e%:*} mana" "$(comp_signal $((AX - 1)) $AZ)/$(field comparator $AX $AZ)" "${e#*:}/${e#*:}"
done
bmana $AX $AZ 100000; w 4
cmd "tick freeze"; sleep 1
cmd "kill @e[type=minecraft:item,nbt={Item:{id:\"botania:mana_pearl\"}},limit=1]"
m0=$(mana $AX $AZ)
step 10
spent "6P2 with an input gone it loses 1000 a tick" "$m0" "$(mana $AX $AZ)" 10000 10000
same "6P2 and has no recipe" "$(field recipe $AX $AZ)" none
cmd "tick unfreeze"; w 110
same "6P2 down to 0, comparator 0" "$(mana $AX $AZ)/$(comp_signal $((AX - 1)) $AZ)" 0/0

echo "== 6P3: a right-click drops a recipe input on the plate"
wipe; plate_at $AX $AZ; survival
hold botania:manasteel_ingot 2; click_top $AX $AZ; home
same "6P3 one ingot leaves the hand" "$(inv_count botania:manasteel_ingot)" 1
same "6P3 and lies on the plate" "$(dropped botania:manasteel_ingot 30)" 1
hold minecraft:stick; click_top $AX $AZ; home
same "6P3 a stick is no input and stays" "$(inv_count minecraft:stick)/$(dropped minecraft:stick 30)" 1/0
hold botania:mana_pearl; click_top $AX $AZ; home
hold botania:mana_diamond; click_top $AX $AZ; home; w 5
same "6P3 dropped by hand, the three make the recipe" "$(field recipe $AX $AZ)" botania:terra_plate/terrasteel_ingot

echo "== 6P1: a sparked pool charges the plate to 500000 and terrasteel appears (scenarios A and Q)"
wipe; creative
platform $AX $AZ
set_at "minecraft:comparator[facing=east]" $((AX - 1)) $AZ
put botania:terra_plate $AX $AZ; spark_on $AX $AZ
PX=$((AX + 4))
put botania:mana_pool $PX $AZ; spark_on $PX $AZ
cmd "clear @s"
h0=$(heard_count botania:terrasteel_craft)
bmana $PX $AZ 600000
plate_inputs $AX $AZ
flow "6K3 the pool feeds the plate 1000 a tick" $PX $AZ $AX $AZ 20 20000
long_wait 230
between "6P2 the comparator rises with the charge" "$(comp_signal $((AX - 1)) $AZ)" 4 12
ptp "$AX.5" $((Y + 1)) "$((AZ + 2)).5"; w 3; c look-at $AX.5 $Y.2 $AZ.5 >/dev/null; w 3; shot s6-plate-charging.png
skip "6P1 visual: the pulsing overlay and the spiralling wisps (tests/results/s6-plate-charging.png)"
home
long_wait 300
same "6P1 a terrasteel ingot appears" "$(dropped botania:terrasteel_ingot 30)" 1
for i in "${INPUTS[@]}"; do same "6P1 the ${i#*:} is used up" "$(dropped "$i" 30)" 0; done
same "6P1 for exactly 500000 out of the pool" "$(mana $PX $AZ)" 100000
same "6P1 the plate is empty again" "$(mana $AX $AZ)/$(comp_signal $((AX - 1)) $AZ)" 0/0
heard_once "6P1 crafting plays its sound" botania:terrasteel_craft "$h0"
read -r ix iy iz <<< "$(entity_pos 'type=minecraft:item,nbt={Item:{id:"botania:terrasteel_ingot"}},limit=1')"
float_between "6P1 the ingot rests on the plate, over its centre (x)" "${ix:-}" $AX.4 $AX.6
float_between "6P1 at y + 0.2" "${iy:-}" $Y.15 $Y.25
float_between "6P1 over its centre (z)" "${iz:-}" $AZ.4 $AZ.6

echo "== 6P4: terrasteel block and nugget conversions"
wipe
put minecraft:crafting_table $CTX $CTZ
for r in terrasteel_block conversions/terrasteel_block_deconstruct conversions/terrasteel_from_nugget conversions/terrasteel_to_nugget; do
  craft_data 6P4 "$r"
done
creative
skip "6X4 visual: plain alpha overlays instead of the rune shaders (tests/results/s6-plate-charging.png, s6-enchanter-gathering.png)"

echo "== 6L1: the Lexica has the slice-6 entries, catalyst infusion pages and the terrasteel page"
wipe
BOOK_ENTRIES=(
  basics/terrasteel mana/sparks mana/spark_upgrades mana/spark_changer
  devices/pylon devices/mana_alchemy devices/mana_conjuration devices/mana_enchanting
)
for e in "${BOOK_ENTRIES[@]}"; do
  if [ -f "assets/botania/lexicon/entries/$e.json" ]; then ok "6L1 the book ships $e"; else no "6L1 the book ships $e" "assets/botania/lexicon/entries/$e.json is missing"; fi
done
ENTRIES=assets/botania/lexicon/entries
check "6L1 the terrasteel entry has the terra plate page" "$(grep -Es '"type": *"(botania:)?(terrasteel|terra_plate)"' $ENTRIES/basics/terrasteel.json)" '"type"'
check "6L1 and names the terrasteel recipe" "$(grep -s 'terra_plate/terrasteel_ingot' $ENTRIES/basics/terrasteel.json)" "terrasteel_ingot"
for e in mana_alchemy mana_conjuration; do
  check "6L1 $e has mana infusion pages" "$(grep -Es '"type": *"(botania:)?mana_infusion"' $ENTRIES/devices/$e.json)" "mana_infusion"
done
nocheck "6L1 no book file was skipped at load" "$(grep -F '[botania] lexicon:' "$GAMELOG")" "skipped"
book_point(){ # CATEGORY [ENTRY]: "x y" GUI pixels of its row, laid out as src/content/lexicon.rs does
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
print(mid + 16 + 20, top + 14 + row * 11 + 5)
PY
}
pictures_differ(){ python3 -c 'import sys; from PIL import Image, ImageChops; a, b = (Image.open(p).convert("RGB") for p in sys.argv[1:3]); sys.exit(0 if ImageChops.difference(a, b).getbbox() else 1)' "$1" "$2" 2>/dev/null; }
book_entry(){ # CATEGORY ENTRY: open the book, click through to the entry and shoot its first four spreads
  local pt x y name="s6-book-$1-$2" k
  c close >/dev/null 2>&1; w 4
  hold botania:lexicon; home; c look 0 0 >/dev/null; w 2
  c use-item >/dev/null; w 10
  pt=$(book_point "$1")
  if [ -z "$pt" ]; then no "6L1 open $1/$2" "no category row for $1"; return; fi
  read -r x y <<< "$pt"; c click-at "$x" "$y" >/dev/null; w 6
  shot "$name-list.png"
  pt=$(book_point "$1" "$2")
  if [ -z "$pt" ]; then no "6L1 open $1/$2" "no entry row"; return; fi
  read -r x y <<< "$pt"; c click-at "$x" "$y" >/dev/null; w 6
  shot "$name-0.png"
  if pictures_differ "tests/results/$name-list.png" "tests/results/$name-0.png"; then ok "6L1 $1/$2 opens from the book"
  else no "6L1 $1/$2 opens from the book" "the click changed nothing"; fi
  for k in 1 2 3; do c key right tap >/dev/null; w 5; shot "$name-$k.png"; done
}
for e in "${BOOK_ENTRIES[@]}"; do
  [ -f "$ENTRIES/$e.json" ] && book_entry "${e%/*}" "${e#*/}"
done
c close >/dev/null 2>&1; w 6
skip "6L1 visual: jar text, the catalyst under the infusion input and the terrasteel page (tests/results/s6-book-*.png)"

echo "== left for phase 2"
formed z
book sharpness 1 2
start; home
creative
RX=6; QX=12; BZ=6; TX=34; PZ=30
put botania:mana_pool $QX $BZ; spark_on $QX $BZ none red
put botania:mana_pool $RX $BZ; spark_on $RX $BZ recessive red
bmana $RX $BZ 500000
put botania:spark_changer $TX $BZ
survival; hold botania:spark_upgrade_isolated; click_top $TX $BZ; home
plate_at $TX $PZ; plate_inputs $TX $PZ; bmana $TX $PZ 123000
creative; w 60
same "SETUP the enchanter waits for mana before the save" "$(efield stage)" gathermana
save_and_relaunch
w 40
c options-set chatVisibility 2 >/dev/null
same "6K2 the spark's network and augment survive the restart" "$(sfield network $RX $BZ)/$(sfield upgrade $RX $BZ)" red/recessive
same "6K2 and the other spark's" "$(sfield network $QX $BZ)/$(sfield upgrade $QX $BZ)" red/none
flow "6K4 the transfer lists are rebuilt after the restart" $RX $BZ $QX $BZ 10 10000
same "6T1 the Tinkerer's augment survives the restart" "$(field augment $TX $BZ)" botania:spark_upgrade_isolated
same "6P1 the plate's mana and recipe survive the restart" "$(mana $TX $PZ)/$(field recipe $TX $PZ)" 123000/botania:terra_plate/terrasteel_ingot
I=$(info $AX $AZ); echo "  6E3 after the restart: $I"
same "6E3 the enchanter's stage and item survive the restart" "$(parse stage "$I")/$(parse item "$I")" gathermana/minecraft:diamond_sword
same "6E3 with its cost and enchantments" "$(parse cap "$I")/$(parse enchants "$I")" 24937/minecraft:sharpness=1
nocheck "6K1 no missing botania texture over the whole run" "$(grep -i "missing texture" "$GAMELOG" | grep -i botania)" "botania"

c options-set chatVisibility 0 >/dev/null
shutdown
ingame_finish
