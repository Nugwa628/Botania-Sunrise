#!/bin/bash
# Botania slice 5 in game: six generating and six functional flowers, the Runic Altar, spreader, lens and pool variants, the new Lexica entries (docs/slices/s5.md §8).
# shellcheck source=tests/lib/ingame-common.sh
source "$(dirname "$0")/lib/ingame-common.sh"
ingame_init 5

# One arena (x, z 0..40, blocks at Y), wiped between cases so no flower, pool or leaf reaches into the next one.
AX=20; AZ=20; CTX=38; CTZ=36

home(){ ptp $AX.5 $Y $((AZ + 12)).5; w 4; } # 12 south: clear of items and orbs, inside the 16-block sound range
wipe(){
  cmd "tick unfreeze"
  cmd "fill 0 $Y 0 40 $((Y + 6)) 40 minecraft:air"
  cmd "fill 0 $((Y - 3)) 0 40 $((Y - 1)) 40 minecraft:dirt"
  w 3
  cmd "kill @e[type=!minecraft:player]"; w 2
  cmd "kill @e[type=minecraft:item]"; cmd "kill @e[type=minecraft:experience_orb]"
  home
}
set_at(){ cmd "setblock $2 $Y $3 $1"; w 2; } # STATE X Z: for block states `put` cannot match
air_at(){ cmd "setblock $1 $Y $2 minecraft:air"; w 2; }
merge(){ cmd "data merge block $1 $Y $2 $3"; w 2; } # X Z SNBT
merge_now(){ cmd "data merge block $1 $Y $2 $3"; sleep 1; } # the same under `tick freeze`
smana(){ merge "$1" "$2" "{mana:$3}"; } # X Z N: for blocks `/botania mana` does not know
pool_at(){ put botania:mana_pool "$1" "$2"; bmana "$1" "$2" "$3"; } # X Z MANA
total_mana(){ # X1 Z1 X2 Z2: the mana of two blocks together
  local a b
  a=$(mana "$1" "$2"); b=$(mana "$3" "$4")
  if isnum "$a" && isnum "$b"; then echo $((a + b)); else echo "[$a]+[$b]"; fi
}
spent(){ # LABEL BEFORE AFTER LO HI: BEFORE - AFTER in range
  if isnum "$2" && isnum "$3"; then between "$1" $(($2 - $3)) "$4" "$5"; else no "$1" "before [$2] after [$3]"; fi
}
grew(){ # LABEL BEFORE AFTER LO HI: AFTER - BEFORE in range
  if isnum "$2" && isnum "$3"; then between "$1" $(($3 - $2)) "$4" "$5"; else no "$1" "before [$2] after [$3]"; fi
}
positive(){ if isnum "$2" && [ "$2" -gt 0 ]; then ok "$1 (=$2)"; else no "$1" "got [$2], want > 0"; fi; } # LABEL VALUE
field(){ parse "$1" "$(info "$2" "$3")"; } # KEY X Z
same_num(){ if isnum "$3"; then same "$@"; else no "$1" "no number to compare with: [$3]"; fi; } # LABEL GOT WANT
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
chest_has(){ test_count "items block $1 $Y $2 container.* $3"; } # X Z ITEM
hold(){ cmd "item replace entity @s hotbar.0 with $1 ${2:-1}"; w 2; c select 1 >/dev/null; w 2; } # ITEM [N]
empty_hand(){ c select 9 >/dev/null; w 2; }
wand_hand(){ cmd "item replace entity @s hotbar.7 with botania:twig_wand"; w 3; c select 8 >/dev/null; w 2; }
wand_function(){ # a wand in function mode in the selected slot
  wand_hand
  [ "$(data_value "entity @s SelectedItem.components.\"botania:wand\".bindMode")" = 0 ] || sneak_air
  same "SETUP the wand is in function mode" "$(data_value "entity @s SelectedItem.components.\"botania:wand\".bindMode")" 0
}
click_flower(){ # X Z [sneak]: right-click the flower with the held item
  ptp "$1.5" $Y "$(($2 + 2)).5"; w 3
  [ "${3:-}" = sneak ] && { c key shift down >/dev/null; w 2; }
  aim_flower "$1" "$2"
  c mouse right click >/dev/null; w 3
  [ "${3:-}" = sneak ] && { c key shift up >/dev/null; w 2; }
  return 0
}
click_point(){ # X Z PY PZ [sneak]: right-click the block at X Y Z with the crosshair on (X+.5, PY, PZ), from 2.5 south
  ptp "$1.5" $Y "$(($2 + 2)).5"; w 3
  [ "${5:-}" = sneak ] && { c key shift down >/dev/null; w 2; }
  c look-at "$1.5" "$3" "$4" >/dev/null; w 2
  target_is "$1" "$Y" "$2" || no "SETUP crosshair on $1 $Y $2" "$(c looking-at | head -c 200)"
  c mouse right click >/dev/null; w 4
  [ "${5:-}" = sneak ] && { c key shift up >/dev/null; w 2; }
  return 0
}
click_spreader(){ click_point "$1" "$2" "$Y.5" "$2.875" "${3:-}"; } # X Z [sneak]: the spreader's south face
click_altar(){ click_point "$1" "$2" "$Y.75" "$2.5"; }             # X Z: the altar's top
look_for_hud(){ # X Z [flower]
  ptp "$1.5" $Y "$(($2 + 3)).5"; w 3
  if [ "${3:-}" = flower ]; then aim_flower "$1" "$2"; else c look-at block "$1" $Y "$2" >/dev/null; fi
  w 3
}
hud_colour(){ # LABEL NAME X Z HEX [flower]: the wand HUD draws in HEX, against the same view with an empty hand
  local n
  look_for_hud "$3" "$4" "${6:-}"
  empty_hand; w 4; shot "s5-$2-nowand.png"
  wand_hand; w 4; shot "s5-$2-wand.png"
  n=$(hud_px "tests/results/s5-$2-wand.png" "tests/results/s5-$2-nowand.png" "$5")
  if isnum "$n" && [ "$n" -gt 30 ]; then ok "$1 ($n px of 0x$5)"; else no "$1" "$n px of 0x$5"; fi
}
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
apothecary_craft(){ # ROW FLOWER: water, the jar recipe's ingredients and reagent thrown into an apothecary
  local file=data/botania/recipe/petal_apothecary/$2.json parsed kind result count reagent rest ings ing
  if [ ! -f "$file" ] || ! parsed=$(resolve_recipe "$file"); then no "$1 apothecary recipe $2" "$file missing or unresolvable"; return; fi
  read -r kind result count reagent rest <<< "$parsed"
  read -r -a ings <<< "$rest"
  if [ "$kind" != APOTHECARY ]; then no "$1 apothecary recipe $2" "unexpected kind: $parsed"; return; fi
  air_at $AX $AZ; put botania:apothecary_default $AX $AZ
  cmd "kill @e[type=minecraft:item]"; pstand $AX $AZ
  bowl_drop minecraft:water_bucket $AX $AZ; w 8
  cmd "kill @e[type=minecraft:item]"; w 2
  for ing in "${ings[@]}"; do bowl_drop "$ing" $AX $AZ; w 3; done
  w 5
  bowl_drop "$reagent" $AX $AZ; w 12
  same "$1 the apothecary makes $2 from its jar recipe" "$(held_and_dropped "$result")" "$count"
  cmd "kill @e[type=minecraft:item]"; cmd "clear @s"
}
recipe_known(){ # ID: yes when the server's recipe manager has it
  cmd "recipe take @s *"
  if say "recipe give @s $1" | grep -q '"success": *true'; then echo yes; else echo no; fi
}
basin(){ # FLUID X0 Z0 X1 Z1: sources over X0..X1 x Z0..Z1 walled with stone, so nothing flows onto the flower
  cmd "fill $(($2 - 1)) $Y $3 $(($4 + 1)) $Y $5 minecraft:stone"
  cmd "fill $2 $Y $(($3 - 1)) $4 $Y $(($5 + 1)) minecraft:stone"
  cmd "fill $2 $Y $3 $4 $Y $5 minecraft:$1"
  w 2
}
feed(){ # FOOD WAIT: drop FOOD on the flower at AX AZ and wait
  drop_at "$1" $AX $AZ
  w "$2"
}

launch fresh
ingame_platform -2 -2 44 44 $AX $((AZ + 12))
c options-set chatVisibility 2 >/dev/null  # chat would cover the HUD box; restored before the shutdown
cmd "gamerule spawn_mobs false"
cmd "fillbiome 0 $((Y - 3)) 0 40 $((Y + 7)) 40 minecraft:plains"
check "SETUP the arena is a rain biome (plains)" "$(say "execute if biome $AX $Y $AZ minecraft:plains")" '"success": *true'
wipe

echo "== 5G1: the 12 flowers register with jar names, textures and apothecary recipes"
nocheck "5G1 no missing botania texture at load" "$(grep -i "missing texture" "$GAMELOG" | grep -i botania)" "botania"
for e in "hydroangeas:Hydroangeas" "thermalily:Thermalily" "gourmaryllis:Gourmaryllis" "munchdew:Munchdew" "kekimurus:Kekimurus" \
         "rosa_arcana:Rosa Arcana" "jaded_amaranthus:Jaded Amaranthus" "hopperhock:Hopperhock" "clayconia:Clayconia" \
         "agricarnation:Agricarnation" "bellethorn:Bellethorne" "daffomill:Daffomill" "redstone_root:Redstone Root"; do
  cmd "clear @s"; gives_as 5G1 "botania:${e%%:*}" "${e#*:}"
done
cmd "clear @s"
for f in hydroangeas thermalily gourmaryllis munchdew rosa_arcana jaded_amaranthus hopperhock clayconia agricarnation bellethorn daffomill; do
  apothecary_craft 5G1 "$f"
done
air_at $AX $AZ

echo "== 5X1: Kekimurus has no recipe until pixie dust ships"
same "5X1 control: the recipe manager knows petal_apothecary/hydroangeas" "$(recipe_known botania:petal_apothecary/hydroangeas)" yes
same "5X1 the recipe manager has no petal_apothecary/kekimurus" "$(recipe_known botania:petal_apothecary/kekimurus)" no
same "5X1 no shipped recipe makes botania:kekimurus" "$(grep -rl '"botania:kekimurus"' data/botania/recipe | wc -l)" 0

echo "== 5G2: Hydroangeas drinks a lone water source, keeps an infinite one, faster in rain"
wipe
basin water $((AX + 1)) $((AZ + 1)) $((AX + 1)) $((AZ + 1))
put botania:hydroangeas $AX $AZ
w 60
check "5G2 a lone water source is removed" "$(block_state $((AX + 1)) $Y $((AZ + 1)))" "minecraft:air"
between "5G2 one source gives 40 burn ticks of 1 mana per 3" "$(mana $AX $AZ)" 13 14
same "5G2 capacity 150" "$(field cap $AX $AZ)" 150
same "5G2 the burn is over" "$(field burn $AX $AZ)" 0
wipe
basin water $((AX + 1)) $((AZ + 1)) $((AX + 2)) $((AZ + 2))
put botania:hydroangeas $AX $AZ
rate(){ # LABEL LO HI: mana per tick of the flower at AX AZ over 120 ticks
  local a b r
  smana $AX $AZ 0
  a=$(info $AX $AZ); w 120; b=$(info $AX $AZ)
  r=$(python3 -c 'import sys; m0, m1, t0, t1 = map(float, sys.argv[1:5]); print(f"{(m1 - m0) / (t1 - t0):.3f}")' \
    "$(parse mana "$a")" "$(parse mana "$b")" "$(parse t "$a")" "$(parse t "$b")" 2>/dev/null)
  float_between "$1" "$r" "$2" "$3"
}
rate "5G2 clear weather: about 1 mana per 3 ticks" 0.29 0.36
check "5G2 a source with two source neighbours is not removed" "$(block_state $((AX + 1)) $Y $((AZ + 1)))" "minecraft:water"
cmd "weather rain"; w 120
rate "5G2 rain: about 1 mana per 2 ticks" 0.44 0.53
cmd "weather clear"; w 40

echo "== 5G3: Hydroangeas decays into a dead bush after 72000 ticks"
wipe
put botania:hydroangeas $AX $AZ
cmd "tick freeze"; sleep 1
merge_now $AX $AZ "{passiveDecayTicks:71999}"
same "5G3 the readout shows the decay counter" "$(field decay $AX $AZ)" 71999
step 2
cmd "tick unfreeze"; w 3
check "5G3 past 72000 a dead bush takes its place" "$(block_state $AX $Y $AZ)" "minecraft:dead_bush"
same "5G3 and no flower item drops" "$(dropped botania:hydroangeas 30)" 0

echo "== 5G4: Thermalily burns lava, cools down by its strength and drives a comparator"
wipe
set_at "minecraft:comparator[facing=east]" $((AX - 1)) $AZ
put botania:thermalily $AX $AZ
h0=$(heard_count botania:thermalily)
basin lava $((AX + 1)) $((AZ + 1)) $((AX + 1)) $((AZ + 1))
w 30
I=$(info $AX $AZ); echo "  5G4 burning: $I"
check "5G4 the lava source is removed" "$(block_state $((AX + 1)) $Y $((AZ + 1)))" "minecraft:air"
heard_once "5G4 drinking plays the flower's sound" botania:thermalily "$h0"
between "5G4 one source burns 600 ticks" "$(parse burn "$I")" 500 600
S=$(parse strength "$I")
between "5G4 the rolled cooldown strength is 1..15" "$S" 1 15
if isnum "$S"; then same "5G4 the cooldown is 400 x strength" "$(parse cooldown "$I")" $((400 * S)); else no "5G4 the cooldown is 400 x strength" "$I"; fi
same "5G4 +45 a tick fills the 750 buffer" "$(parse mana "$I")" 750
same "5G4 the comparator reads 0 while burning" "$(comp_signal $((AX - 1)) $AZ)" 0
cmd "tick freeze"; sleep 1
merge_now $AX $AZ "{mana:0}"
step 10
same "5G4 ten burning ticks give 450" "$(mana $AX $AZ)" 450
merge_now $AX $AZ "{burnTime:1}"
step 6
same "5G4 the burn ends" "$(field burn $AX $AZ)" 0
same_num "5G4 after the burn the comparator reads the strength" "$(comp_signal $((AX - 1)) $AZ)" "$S"
cmd "tick unfreeze"
smana $AX $AZ 0; w 40
c0=$(field cooldown $AX $AZ)
basin lava $((AX + 1)) $((AZ + 1)) $((AX + 1)) $((AZ + 1))
w 6
I=$(info $AX $AZ)
check "5G4 lava fed during the cooldown is used up" "$(block_state $((AX + 1)) $Y $((AZ + 1)))" "minecraft:air"
same "5G4 and starts no burn" "$(parse burn "$I")" 0
same_num "5G4 and keeps the strength" "$(parse strength "$I")" "$S"
if isnum "$S" && isnum "$c0"; then
  between "5G4 and restarts the cooldown (was $c0)" "$(parse cooldown "$I")" $((400 * S - 20)) $((400 * S))
else no "5G4 and restarts the cooldown" "cooldown [$c0], strength [$S]"; fi
wipe
put botania:mana_spreader $AX $((AZ + 3)); baim $AX $((AZ + 3)) east
pool_at $((AX + 4)) $((AZ + 3)) 0
put botania:thermalily $AX $AZ
basin lava $((AX + 1)) $((AZ - 1)) $((AX + 1)) $((AZ - 1))
w 80
same "5G4 it binds to the spreader" "$(field binding $AX $AZ)" "$AX,$Y,$((AZ + 3))"
positive "5G4 its mana reaches a pool through the spreader" "$(mana $((AX + 4)) $((AZ + 3)))"

echo "== 5G5: Gourmaryllis digests food; repeats yield less; six foods are remembered"
wipe
put botania:gourmaryllis $AX $AZ
same "5G5 capacity 18144" "$(field cap $AX $AZ)" 18144
feed minecraft:cooked_beef 10
I=$(info $AX $AZ); echo "  5G5 digesting: $I"
same "5G5 cooked beef is eaten" "$(dropped minecraft:cooked_beef 30)" 0
same "5G5 it digests 8 x 8 x 70 = 4480" "$(parse digesting "$I")" 4480
between "5G5 for food x 10 = 80 ticks" "$(parse cooldown "$I")" 50 75
same "5G5 no mana before it is digested" "$(parse mana "$I")" 0
feed minecraft:carrot 6
same "5G5 food offered while digesting is destroyed" "$(dropped minecraft:carrot 30)" 0
same "5G5 and leaves the digestion as it was" "$(field digesting $AX $AZ)" 4480
same "5G5 and is not remembered" "$(field foods $AX $AZ)" 1
w 80
same "5G5 4480 mana after the digestion" "$(mana $AX $AZ)" 4480
feed minecraft:cooked_beef 100
same "5G5 the same food again yields half (+2240)" "$(mana $AX $AZ)" 6720
same "5G5 with streak 0" "$(field streak $AX $AZ)" 0
feed minecraft:carrot 50
same "5G5 a new food starts a streak (+630)" "$(mana $AX $AZ)" 7350
same "5G5 with streak 1" "$(field streak $AX $AZ)" 1
for food in minecraft:potato minecraft:apple minecraft:bread minecraft:cookie minecraft:melon_slice; do feed "$food" 70; done
I=$(info $AX $AZ); echo "  5G5 after seven different foods: $I"
same "5G5 seven different foods leave six remembered" "$(parse foods "$I")" 6
G_STREAK=$(parse streak "$I")
cmd "gamemode survival"; cmd "clear @s"
pstand $AX $AZ
cmd "setblock $AX $Y $AZ minecraft:air destroy"; w 10
c collect 8 >/dev/null; w 5
same "5G5 breaking it drops one Gourmaryllis" "$(inv_count botania:gourmaryllis)" 1
ptp "$AX.5" $Y "$((AZ + 3)).5"; w 3
c place $AX $Y $AZ botania:gourmaryllis >/dev/null; w 5
I=$(info $AX $AZ)
same "5G5 the replaced flower still remembers its foods" "$(parse foods "$I")" 6
same_num "5G5 and its streak" "$(parse streak "$I")" "$G_STREAK"
cmd "gamemode creative"

echo "== 5G6: Munchdew eats exposed leaves every 4 ticks, then rests"
wipe
cmd "fill $((AX - 1)) $((Y + 3)) $((AZ - 1)) $((AX + 1)) $((Y + 3)) $((AZ + 1)) minecraft:oak_leaves[persistent=true]"
put botania:munchdew $AX $AZ
w 80
I=$(info $AX $AZ); echo "  5G6 after the meal: $I"
same "5G6 all nine leaves are eaten" "$(count_blocks '^minecraft:oak_leaves$' $((AX - 1)) $((Y + 3)) $((AZ - 1)) $((AX + 1)) $((Y + 3)) $((AZ + 1)))" 0
same "5G6 160 mana a leaf" "$(parse mana "$I")" 1440
same "5G6 without drops" "$(dropped minecraft:oak_sapling 30)" 0
same "5G6 the meal is over" "$(parse ate "$I")" false
between "5G6 the 1600-tick cooldown runs" "$(parse cooldown "$I")" 1500 1600
cmd "setblock $AX $((Y + 3)) $AZ minecraft:oak_leaves[persistent=true]"; w 30
same "5G6 it eats nothing while cooling down" "$(mana $AX $AZ)" 1440
M_COOL=$(field cooldown $AX $AZ)
cmd "gamemode survival"; cmd "clear @s"
pstand $AX $AZ
cmd "setblock $AX $Y $AZ minecraft:air destroy"; w 10
c collect 8 >/dev/null; w 5
ptp "$AX.5" $Y "$((AZ + 3)).5"; w 3
c place $AX $Y $AZ botania:munchdew >/dev/null; w 5
if isnum "$M_COOL"; then between "5G6 the cooldown survives a break and replace" "$(field cooldown $AX $AZ)" $((M_COOL - 200)) "$M_COOL"
else no "5G6 the cooldown survives a break and replace" "no cooldown read before the break"; fi
cmd "gamemode creative"

echo "== 5G7: Kekimurus eats a slice every 80 ticks, seven to a cake"
wipe
set_at minecraft:cake $((AX + 3)) $AZ
put botania:kekimurus $AX $AZ
long_wait 430
check "5G7 five slices in 430 ticks" "$(block_state $((AX + 3)) $Y $AZ)" "bites=5"
same "5G7 1800 mana a slice" "$(mana $AX $AZ)" 9000
w 100
check "5G7 with no room for 1800 it stops" "$(block_state $((AX + 3)) $Y $AZ)" "bites=5"
bmana $AX $AZ 0
long_wait 180
check "5G7 the seventh slice removes the cake" "$(block_state $((AX + 3)) $Y $AZ)" "minecraft:air"
same "5G7 two more slices give 3600" "$(mana $AX $AZ)" 3600

echo "== 5G8: Rosa Arcana takes player experience and orbs, and disenchants into orbs"
wipe
put botania:rosa_arcana $AX $AZ
same "5G8 capacity 6000" "$(field cap $AX $AZ)" 6000
cmd "gamemode survival"; cmd "clear @s"
cmd "xp set @s 0 points"; cmd "xp set @s 0 levels"
ptp "$((AX + 1)).5" $Y "$AZ.5"; w 5
cmd "xp add @s 10 points"; w 40
between "5G8 a player standing by it gives 50 mana a point" "$(mana $AX $AZ)" 500 550
same "5G8 and is left with no level" "$(data_value "entity @s XpLevel")" 0
home
hud_colour "5G8 the Rosa Arcana wand HUD draws in its colour" rosa $AX $AZ FF8EF8 flower
home; bmana $AX $AZ 0
cmd "summon minecraft:experience_orb $AX.5 $Y.3 $AZ.5 {Value:7}"; w 10
same "5G8 an orb of 7 gives 350" "$(mana $AX $AZ)" 350
bmana $AX $AZ 0
cmd "summon minecraft:item $AX.5 $Y.3 $AZ.5 {Item:{id:\"minecraft:enchanted_book\",count:1,components:{\"minecraft:stored_enchantments\":{\"minecraft:sharpness\":5}}}}"
h0=$(heard_count botania:arcane_rose_disenchant)
w 100
same "5G8 the enchanted book becomes a plain book" "$(dropped minecraft:book 30)" 1
same "5G8 the enchanted book is gone" "$(dropped minecraft:enchanted_book 30)" 0
heard_once "5G8 disenchanting plays its sound" botania:arcane_rose_disenchant "$h0"
between "5G8 Sharpness V (cost 45) comes back as orbs the flower eats" "$(mana $AX $AZ)" 1000 2250
cmd "kill @e[type=minecraft:item]"
cmd "summon minecraft:item $AX.5 $Y.3 $AZ.5 {Item:{id:\"minecraft:enchanted_book\",count:1,components:{\"minecraft:stored_enchantments\":{\"minecraft:sharpness\":1,\"minecraft:vanishing_curse\":1}}}}"
w 40
same "5G8 a cursed book stays an enchanted book" "$(dropped minecraft:enchanted_book 30)" 1
same "5G8 and keeps only the curse" "$(entity_count 'type=minecraft:item,nbt={Item:{components:{"minecraft:stored_enchantments":{"minecraft:vanishing_curse":1}}}}')" 1
same "5G8 its other enchantment is gone" "$(entity_count 'type=minecraft:item,nbt={Item:{components:{"minecraft:stored_enchantments":{"minecraft:sharpness":1}}}}')" 0
cmd "gamemode creative"

echo "== 5F1: functional flowers bind to the nearest pool within 10 and draw from it"
wipe
put botania:mana_pool $((AX + 11)) $AZ
put botania:clayconia $AX $AZ
w 5
same "5F1 a pool 11 blocks away is out of reach" "$(field binding $AX $AZ)" none
air_at $AX $AZ
pool_at $((AX + 10)) $AZ 10000
put botania:clayconia $AX $AZ
w 5
same "5F1 a pool exactly 10 blocks away binds" "$(field binding $AX $AZ)" "$((AX + 10)),$Y,$AZ"
same "5F1 it fills its 640 buffer" "$(mana $AX $AZ)" 640
same "5F1 out of that pool" "$(mana $((AX + 10)) $AZ)" 9360
air_at $AX $AZ
pool_at $((AX - 6)) $AZ 1000; pool_at $AX $((AZ + 3)) 1000
put botania:clayconia $AX $AZ
w 5
same "5F1 the nearest pool wins (3 away, not 6)" "$(field binding $AX $AZ)" "$AX,$Y,$((AZ + 3))"

echo "== 5F2: Jaded Amaranthus plants mystical flowers (100 each, every 30 ticks); redstone stops it"
wipe
pool_at $((AX + 6)) $AZ 10000
set_at minecraft:redstone_block $AX $((AZ - 1))
put botania:jaded_amaranthus $AX $AZ
mystical(){ count_blocks '^botania:[a-z_]+_mystical_flower$' $((AX - 4)) $((Y - 2)) $((AZ - 4)) $((AX + 4)) $((Y + 5)) $((AZ + 4)); }
w 100
same "5F2 powered: no flowers" "$(mystical)" 0
between "5F2 the readout shows the signal" "$(field redstone $AX $AZ)" 1 15
air_at $AX $((AZ - 1))
w 160
cmd "tick freeze"; w 2
n=$(mystical); t=$(total_mana $((AX + 6)) $AZ $AX $AZ)
cmd "tick unfreeze"
between "5F2 unpowered: flowers appear within x/z +-4" "$n" 3 6
if isnum "$n"; then spent "5F2 100 mana a flower" 10000 "$t" $((100 * n)) $((100 * n)); else no "5F2 100 mana a flower" "flowers [$n]"; fi

echo "== 5F3: Clayconia turns sand into clay balls (80 each, every 5 ticks)"
wipe
pool_at $AX $((AZ + 7)) 10000
for dx in -4 -3 -2 2 3 4; do set_at minecraft:sand $((AX + dx)) $AZ; done
put botania:clayconia $AX $AZ
w 60
same "5F3 all six sand blocks are gone" "$(count_blocks '^minecraft:sand$' $((AX - 5)) $((Y - 3)) $((AZ - 5)) $((AX + 5)) $((Y + 3)) $((AZ + 5)))" 0
same "5F3 six clay balls lie there" "$(dropped minecraft:clay_ball 30)" 6
spent "5F3 80 mana a ball" 10000 "$(total_mana $AX $((AZ + 7)) $AX $AZ)" 480 480

echo "== 5F4: Agricarnation binds, draws and shows; growth is engine-blocked"
wipe
pool_at $((AX + 3)) $AZ 10000
set_at minecraft:farmland $((AX - 2)) $AZ
put botania:agricarnation $AX $AZ
w 10
same "5F1 the Agricarnation binds to its pool" "$(field binding $AX $AZ)" "$((AX + 3)),$Y,$AZ"
same "5F1 and fills its 200 buffer" "$(mana $AX $AZ)" 200
same "5F1 out of that pool" "$(mana $((AX + 3)) $AZ)" 9800
same "5F1 its readout shows no redstone signal" "$(field redstone $AX $AZ)" 0
hud_colour "5F1 the Agricarnation wand HUD draws in its colour" agricarnation $AX $AZ 8EF828 flower
skip "5F4 engine-blocked: growth needs is_randomly_ticking, is_valid_bonemeal_target and Class::Vegetation, which the SDK does not expose"
skip "5F1 visual: the HUD icon is the mana pool (tests/results/s5-agricarnation-wand.png)"

echo "== 5F5: Hopperhock moves items into inventories; range 6 / 10; frame filters; the wand cycles the filter"
wipe
set_at minecraft:chest $AX $((AZ - 1))
put botania:hopperhock $AX $AZ
drop_at minecraft:apple $AX $AZ 5
drop_at minecraft:stick $AX $AZ 8
w 90
same "5F5 without mana an item 5 away goes into the chest" "$(chest_has $AX $((AZ - 1)) minecraft:apple)" 1
same "5F5 without mana an item 8 away stays" "$(dropped minecraft:stick 30)" 1
pool_at $AX $((AZ + 4)) 1000
air_at $AX $AZ; put botania:hopperhock $AX $AZ
w 90
same "5F5 with mana the range is 10: the item 8 away is taken" "$(chest_has $AX $((AZ - 1)) minecraft:stick)" 1
spent "5F5 moving it cost 1 mana" 1000 "$(total_mana $AX $((AZ + 4)) $AX $AZ)" 1 1
same "5F5 capacity 20" "$(field cap $AX $AZ)" 20
set_at minecraft:redstone_block $((AX + 1)) $AZ
drop_at minecraft:bone $AX $AZ 3
w 90
same "5F5 powered: nothing is picked up" "$(dropped minecraft:bone 30)" 1
air_at $((AX + 1)) $AZ
w 20
same "5F5 unpowered again: it is" "$(chest_has $AX $((AZ - 1)) minecraft:bone)" 1

wipe
cmd "setblock $((AX + 1)) $Y $AZ minecraft:chest[facing=south,type=right]"
cmd "setblock $((AX + 2)) $Y $AZ minecraft:chest[facing=south,type=left]"; w 3
check "SETUP the chests joined" "$(block_state $((AX + 1)) $Y $AZ)" "type=right"
cmd "summon minecraft:item_frame $((AX + 2)).5 $Y.5 $((AZ + 1)).5 {Facing:3b,Item:{id:\"minecraft:apple\",count:1}}"; w 3
same "SETUP an item frame with an apple on the far half" "$(entity_count "type=minecraft:item_frame")" 1
put botania:hopperhock $AX $AZ
filter_case(){ # MODE APPLES_IN DIRT_IN: drop one apple and one dirt 4 blocks west and count what the chest took
  local a0 d0 a1 d1
  same "5F5 the readout shows filter $1" "$(field filter $AX $AZ)" "$1"
  a0=$(chest_has $((AX + 1)) $AZ minecraft:apple); d0=$(chest_has $((AX + 1)) $AZ minecraft:dirt)
  drop_at minecraft:apple $AX $AZ -4; drop_at minecraft:dirt $AX $AZ -4
  w 90
  a1=$(chest_has $((AX + 1)) $AZ minecraft:apple); d1=$(chest_has $((AX + 1)) $AZ minecraft:dirt)
  grew "5F5 filter $1: apples taken (framed on the other half)" "$a0" "$a1" "$2" "$2"
  grew "5F5 filter $1: dirt taken" "$d0" "$d1" "$3" "$3"
  cmd "kill @e[type=minecraft:item]"
}
filter_case 0 1 0
cmd "gamemode creative"; wand_function
click_flower $AX $AZ sneak
filter_case 1 0 1
wand_function; click_flower $AX $AZ sneak
filter_case 2 1 1
look_for_hud $AX $AZ flower; wand_function; w 4; shot s5-hopperhock-wand.png
skip "5F5 visual: the filter's name under the HUD bar (tests/results/s5-hopperhock-wand.png)"
click_flower $AX $AZ sneak
same "5F5 a third sneak-click cycles back to filter 0" "$(field filter $AX $AZ)" 0

echo "== 5F6: Bellethorne hurts mobs (4; witches 20) for 24 mana a hit, never players"
wipe
cmd "time set midnight"; cmd "difficulty easy"
pool_at $((AX + 8)) $AZ 10000
put botania:bellethorn $AX $AZ
w 5
same "5F6 it fills its 1000 buffer" "$(mana $AX $AZ)" 1000
cmd "gamemode survival"; cmd "effect give @s minecraft:instant_health 1 10"; ptp "$AX.5" $Y "$((AZ + 3)).5"; w 40
same "5F6 a player in range is not hurt" "$(data_value "entity @s Health")" 20.0
spent "5F6 and costs no mana" 9000 "$(mana $((AX + 8)) $AZ)" 0 0
home
one_hit(){ # TYPE TAG HEALTH: summon a still mob 3 away under freeze, step one scan, read its health and the mana spent
  local before
  cmd "tick freeze"; sleep 1
  before=$(total_mana $((AX + 8)) $AZ $AX $AZ)
  cmd "summon minecraft:$1 $((AX - 3)).5 $Y $AZ.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,Tags:[\"$2\"]}"
  step 5
  same "5F6 one scan leaves a $1 with $3 health" "$(data_value "entity @e[tag=$2,limit=1] Health")" "$3"
  spent "5F6 and costs 24" "$before" "$(total_mana $((AX + 8)) $AZ $AX $AZ)" 24 24
  cmd "tick unfreeze"
}
one_hit zombie s5_zombie 16.0
w 80
same "5F6 repeated hits kill the zombie" "$(entity_count "tag=s5_zombie")" 0
cmd "kill @e[type=minecraft:item]"; cmd "kill @e[type=minecraft:experience_orb]"
# A witch takes 15 % of magic damage: 20 becomes 3.
one_hit witch s5_witch 23.0
cmd "kill @e[tag=s5_witch]"
set_at minecraft:redstone_block $AX $((AZ - 1))
cmd "summon minecraft:zombie $((AX - 3)).5 $Y $AZ.5 {NoAI:1b,Silent:1b,PersistenceRequired:1b,Tags:[\"s5_zombie2\"]}"
w 40
same "5F6 powered: the zombie is not hurt" "$(data_value "entity @e[tag=s5_zombie2,limit=1] Health")" 20.0
cmd "kill @e[tag=s5_zombie2]"
cmd "difficulty peaceful"; cmd "time set day"

echo "== 5F7: Daffomill pushes items the way it faces; the wand turns it; redstone stops it"
wipe
pool_at $((AX + 6)) $((AZ + 6)) 10000
cmd "gamemode creative"; hold botania:daffomill
ptp "$AX.5" $Y "$((AZ + 3)).5"; w 3
c place $AX $Y $AZ botania:daffomill >/dev/null; w 5
same "5F7 placed by a player looking north, it faces north" "$(field facing $AX $AZ)" north
push(){ # LABEL DX DZ AXIS SIGN WANT: an item at +DX +DZ moves along AXIS (x|z) by WANT=moves|stays over 40 ticks
  local p0 p1 d
  cmd "kill @e[type=minecraft:item]"; w 2
  cmd "summon minecraft:item $((AX + $2)).5 $Y.1 $((AZ + $3)).5 {Item:{id:\"minecraft:stick\",count:1}}"
  p0=$(entity_pos "type=minecraft:item,limit=1")
  w 40
  p1=$(entity_pos "type=minecraft:item,limit=1")
  d=$(python3 -c 'import sys; i = "xyz".index(sys.argv[3]); print(f"{(float(sys.argv[2].split()[i]) - float(sys.argv[1].split()[i])) * int(sys.argv[4]):.2f}")' "$p0" "$p1" "$4" "$5" 2>/dev/null)
  if [ "$6" = moves ]; then float_between "$1" "$d" 0.5 40; else float_between "$1" "$d" -0.1 0.1; fi
}
home
push "5F7 an item in front is pushed north" 0 -3 z -1 moves
w0=$(total_mana $((AX + 6)) $((AZ + 6)) $AX $AZ)
w 200
spent "5F7 each 20-tick wind costs 1 mana" "$w0" "$(total_mana $((AX + 6)) $((AZ + 6)) $AX $AZ)" 9 12
between "5F7 the readout shows the running wind" "$(field wind $AX $AZ)" 0 20
wand_function; click_flower $AX $AZ
same "5F7 a plain wand click does not turn it" "$(field facing $AX $AZ)" north
click_flower $AX $AZ sneak
same "5F7 a sneaking wand click turns it clockwise: east" "$(field facing $AX $AZ)" east
home
push "5F7 now items to the east are pushed east" 3 0 x 1 moves
push "5F7 and items to the north no longer move" 0 -3 z -1 stays
set_at minecraft:redstone_block $((AX - 1)) $AZ
same "5F7 powered: the readout says so" "$(field powered $AX $AZ)" true
push "5F7 powered: no push" 3 0 x 1 stays
air_at $((AX - 1)) $AZ

echo "== 5A1: the Runic Altar and its 16 runes"
wipe
for e in "runic_altar:Runic Altar" "rune_water:Rune of Water" "rune_fire:Rune of Fire" "rune_earth:Rune of Earth" "rune_air:Rune of Air" \
         "rune_spring:Rune of Spring" "rune_summer:Rune of Summer" "rune_autumn:Rune of Autumn" "rune_winter:Rune of Winter" \
         "rune_mana:Rune of Mana" "rune_lust:Rune of Lust" "rune_gluttony:Rune of Gluttony" "rune_greed:Rune of Greed" \
         "rune_sloth:Rune of Sloth" "rune_wrath:Rune of Wrath" "rune_envy:Rune of Envy" "rune_pride:Rune of Pride"; do
  cmd "clear @s"; gives_as 5A1 "botania:${e%%:*}" "${e#*:}"
done
nocheck "5A1 no missing botania texture so far" "$(grep -i "missing texture" "$GAMELOG" | grep -i botania)" "botania"
put minecraft:crafting_table $CTX $CTZ
craft_data 5A1 runic_altar
craft_data 5A1 runic_altar_alt
same "5A1 16 runic altar recipes ship" "$(find data/botania/recipe/runic_altar -name '*.json' 2>/dev/null | wc -l)" 16
same "5A1 none of them is the head recipe" "$(grep -rl 'botania:runic_altar_head' data/botania/recipe | wc -l)" 0

# Survival from here: a creative crafter gets no runes back.
cmd "gamemode survival"; cmd "clear @s"
AIR_ITEMS=(botania:mana_powder botania:manasteel_ingot minecraft:white_carpet minecraft:feather minecraft:string)
altar_throw(){ local i; for i in "$@"; do drop_y "$Y.8" "$i" $AX $AZ; w 4; done; }
altar_items(){ field items $AX $AZ | awk -F, '{ print ($0 == "" ? 0 : NF) }'; }
altar_craft(){ # MANA: charge the altar, put a livingrock on it and click it with the wand
  bmana $AX $AZ "$1"; w 3
  drop_y "$Y.8" botania:livingrock $AX $AZ 2; w 3
  wand_hand; click_altar $AX $AZ
  w 8
}
put botania:runic_altar $AX $AZ
set_at "minecraft:comparator[facing=west]" $((AX + 1)) $AZ
put botania:mana_spreader $((AX - 4)) $AZ; baim $((AX - 4)) $AZ east
bmana $((AX - 4)) $AZ 320; w 20
same "5A3 an idle altar reads 0 of 0 mana" "$(field mana $AX $AZ)/$(field cap $AX $AZ)" 0/0
same "5A3 and takes no burst" "$(mana $((AX - 4)) $AZ)" 320
same "5A3 comparator 0 when idle" "$(comp_signal $((AX + 1)) $AZ)" 0

hold minecraft:feather 2; click_altar $AX $AZ
same "5A1 a right-click puts one item in" "$(field items $AX $AZ)" minecraft:feather
same "5A1 and takes it from the hand" "$(inv_count minecraft:feather)" 1
empty_hand; click_altar $AX $AZ
same "5A1 an empty hand takes it back" "$(altar_items)" 0
same "5A1 into the inventory" "$(inv_count minecraft:feather)" 2
cmd "clear @s"; hold botania:livingrock 1; click_altar $AX $AZ
same "5A1 livingrock is not stored" "$(altar_items)" 0
same "5A1 it is dropped on top" "$(held_and_dropped botania:livingrock)" 1
cmd "kill @e[type=minecraft:item]"; cmd "clear @s"

h0=$(heard_count botania:rune_altar_start)
altar_throw "${AIR_ITEMS[@]}"
w 80
I=$(info $AX $AZ); echo "  5A1 charging: $I"
same "5A1 thrown items fill the slots" "$(altar_items)" 5
same "5A1 the Rune of Air recipe asks for 5200 mana" "$(parse cap "$I")" 5200
heard_once "5A1 a matched recipe plays its start sound" botania:rune_altar_start "$h0"
same "5A3 a charging altar takes the bursts" "$(parse mana "$I")" 320
same "5A3 and empties the spreader" "$(mana $((AX - 4)) $AZ)" 0
same "5A3 signal 1 while charging" "$(parse signal "$I")" 1
same "5A3 comparator 1 while charging" "$(comp_signal $((AX + 1)) $AZ)" 1
look_for_hud $AX $AZ; empty_hand; w 4; shot s5-altar-charging.png
bmana $AX $AZ 5200; w 5
same "5A3 signal 2 when full" "$(field signal $AX $AZ)" 2
same "5A3 comparator 2 when full" "$(comp_signal $((AX + 1)) $AZ)" 2
bmana $((AX - 4)) $AZ 160; w 20
same "5A3 a full altar takes no burst" "$(mana $((AX - 4)) $AZ)" 160
look_for_hud $AX $AZ; wand_hand; w 4; shot s5-altar-full.png
skip "5A5 visual: the items ring, the progress and the output (tests/results/s5-altar-charging.png, s5-altar-full.png)"

h0=$(heard_count botania:rune_altar_craft)
altar_craft 5200
I=$(info $AX $AZ); echo "  5A1 crafted: $I"
same "5A1 livingrock + wand makes 2 Runes of Air" "$(held_and_dropped botania:rune_air)" 2
same "5A1 and uses one livingrock of two" "$(held_and_dropped botania:livingrock)" 1
same "5A1 the slots are cleared" "$(altar_items)" 0
same "5A1 the mana is used" "$(parse mana "$I")" 0
between "5A1 the altar cools down" "$(parse cooldown "$I")" 1 60
heard_once "5A1 crafting plays its sound" botania:rune_altar_craft "$h0"
shot s5-altar-crafted.png

echo "== 5A4: an empty hand refills the last recipe within 400 ticks"
w 70
cmd "kill @e[type=minecraft:item]"; cmd "clear @s"
for k in 0 1 2 3 4; do cmd "item replace entity @s hotbar.$k with ${AIR_ITEMS[$k]} 1"; done
w 3; empty_hand; click_altar $AX $AZ
same "5A4 the five inputs go back in" "$(altar_items)" 5
same "5A4 out of the inventory" "$(inv_count minecraft:feather)" 0
altar_craft 5200
same "5A4 and craft again" "$(held_and_dropped botania:rune_air)" 2
long_wait 420
cmd "kill @e[type=minecraft:item]"; cmd "clear @s"
for k in 0 1 2 3 4; do cmd "item replace entity @s hotbar.$k with ${AIR_ITEMS[$k]} 1"; done
w 3; empty_hand; click_altar $AX $AZ
same "5A4 after 400 ticks nothing is refilled" "$(altar_items)" 0
same "5A4 and the inventory keeps the inputs" "$(inv_count minecraft:feather)" 1
cmd "clear @s"

echo "== 5A1, 5A2: all 16 jar recipes; runes used as inputs come back"
for file in data/botania/recipe/runic_altar/*.json; do
  name=$(basename "$file" .json)
  if ! parsed=$(resolve_recipe "$file"); then no "5A1 runic recipe $name" "missing or unresolvable"; continue; fi
  read -r kind result count cost rest <<< "$parsed"
  read -r -a ings <<< "$rest"
  if [ "$kind" != RUNIC ]; then no "5A1 runic recipe $name" "unexpected kind: $parsed"; continue; fi
  cmd "clear @s"; cmd "kill @e[type=minecraft:item]"; bmana $AX $AZ 0; w 2
  altar_throw "${ings[@]}"
  same "5A1 $name asks for $cost mana" "$(field cap $AX $AZ)" "$cost"
  altar_craft "$cost"
  same "5A1 $name makes $count x $result" "$(held_and_dropped "$result")" "$count"
  runes=(); for i in "${ings[@]}"; do case $i in botania:rune_*) runes+=("$i") ;; esac; done
  for r in "${runes[@]}"; do same "5A2 $name gives back its $r" "$(held_and_dropped "$r")" 1; done
  if [ "$name" = autumn ]; then
    same "5A2 autumn uses up its other inputs (spider eye)" "$(held_and_dropped minecraft:spider_eye)" 0
    same "5A2 and the leaves" "$(held_and_dropped minecraft:oak_leaves)" 0
  fi
  w 70
done
cmd "clear @s"; cmd "kill @e[type=minecraft:item]"
altar_throw minecraft:feather minecraft:string
cmd "setblock $AX $Y $AZ minecraft:air destroy"; w 10
same "5A1 breaking the altar drops its feather" "$(held_and_dropped minecraft:feather)" 1
same "5A1 and its string" "$(held_and_dropped minecraft:string)" 1
cmd "gamemode creative"; cmd "clear @s"

SX=$((AX - 6)) # spreader lanes run east from SX on row AZ
pulse_aim(){ merge "$1" "$2" "{rotationX:$3f,rotationY:$4f}"; } # X Z RX RY: `/botania aim` knows only the mana spreader
power(){ set_at minecraft:redstone_block "$1" $(($2 - 1)); }      # X Z: a signal from the north
unpower(){ air_at "$1" $(($2 - 1)); }

echo "== 5S1: the Pulse Mana Spreader fires once per rising edge, with or without a receiver"
wipe
cmd "clear @s"; gives_as 5S1 botania:redstone_spreader "Pulse Mana Spreader"
put minecraft:crafting_table $CTX $CTZ
craft_data 5S1 redstone_spreader
cmd "gamemode creative"; cmd "clear @s"; home
put botania:redstone_spreader $SX $AZ; pulse_aim $SX $AZ 180.0 0.0
put botania:mana_pool $((SX + 4)) $AZ
smana $SX $AZ 1000; w 40
same "5S1 the readout shows the redstone variant" "$(field variant $SX $AZ)" redstone
same "5S1 unpowered it does not fire" "$(mana $SX $AZ)" 1000
power $SX $AZ; w 40
same "5S1 a rising edge fires one burst" "$(mana $SX $AZ)" 840
same "5S1 which lands" "$(mana $((SX + 4)) $AZ)" 160
w 60
same "5S1 staying powered fires no second burst" "$(mana $SX $AZ)" 840
unpower $SX $AZ; w 10; power $SX $AZ; w 40
same "5S1 the next rising edge fires again" "$(mana $((SX + 4)) $AZ)" 320
unpower $SX $AZ; bmana $((SX + 4)) $AZ 1000000; smana $SX $AZ 160; w 5
power $SX $AZ; w 40
same "5S1 it fires at a full receiver too" "$(mana $SX $AZ)" 0
unpower $SX $AZ; pulse_aim $SX $AZ 0.0 90.0; smana $SX $AZ 160; w 5
same "5S1 aimed up it has no receiver" "$(field receiver $SX $AZ)" none
power $SX $AZ; w 10
same "5S1 and fires all the same" "$(mana $SX $AZ)" 0
unpower $SX $AZ; w 100
air_at $((SX + 4)) $AZ
pool_at $((SX + 1)) $AZ 5000
pulse_aim $SX $AZ 180.0 0.0
w 10
same "5S1 it pulls from the pool it is aimed at" "$(mana $SX $AZ)" 1000
same "5S1 out of that pool" "$(mana $((SX + 1)) $AZ)" 4000
air_at $((SX + 1)) $AZ; put botania:mana_pool $((SX + 4)) $AZ; w 5
hud_colour "5S1 the pulse spreader's HUD draws in red" pulse-hud $SX $AZ FF0000

echo "== 5S2: an ordinary spreader does not fire while powered"
wipe
put botania:mana_spreader $SX $AZ; baim $SX $AZ east
put botania:mana_pool $((SX + 4)) $AZ
power $SX $AZ
bmana $SX $AZ 160; w 40
same "5S2 the readout shows the mana variant" "$(field variant $SX $AZ)" mana
same "5S2 powered: the spreader keeps its mana" "$(mana $SX $AZ)" 160
same "5S2 and the pool stays empty" "$(mana $((SX + 4)) $AZ)" 0
unpower $SX $AZ; w 40
same "5S2 unpowered: it fires" "$(mana $((SX + 4)) $AZ)" 160

echo "== 5S3: right-click inserts, swaps and removes lenses, padding and scaffolding"
wipe
put botania:mana_spreader $SX $AZ; baim $SX $AZ up
cmd "gamemode survival"; cmd "clear @s"
same "5S3 a new spreader has no lens" "$(field lens $SX $AZ)" none
h0=$(heard_count botania:spreader_add_lens)
hold botania:lens_speed; click_spreader $SX $AZ
same "5S3 holding a lens inserts it" "$(field lens $SX $AZ)" botania:lens_speed
same "5S3 and takes it from the hand" "$(inv_count botania:lens_speed)" 0
heard_once "5S3 inserting plays its sound" botania:spreader_add_lens "$h0"
hold botania:lens_power; click_spreader $SX $AZ
same "5S3 another lens swaps in" "$(field lens $SX $AZ)" botania:lens_power
same "5S3 and the old one returns to the inventory" "$(inv_count botania:lens_speed)" 1
look_for_hud $SX $AZ; wand_hand; w 4; shot s5-spreader-lens-wand.png
skip "5S3 visual: the lens in the renderer and the HUD's lens line (tests/results/s5-spreader-lens-wand.png)"
h0=$(heard_count botania:spreader_remove_lens)
cmd "clear @s"; empty_hand; click_spreader $SX $AZ
same "5S3 an empty hand takes the lens out" "$(field lens $SX $AZ)" none
same "5S3 into the inventory" "$(inv_count botania:lens_power)" 1
heard_once "5S3 removing plays its sound" botania:spreader_remove_lens "$h0"
cmd "clear @s"
h0=$(heard_count botania:spreader_cover)
hold minecraft:white_wool; click_spreader $SX $AZ
same "5S3 wool pads the spreader (taken from the hand)" "$(inv_count minecraft:white_wool)" 0
same "5S3 paddingColor is saved (white is 0)" "$(block_nbt $SX $AZ paddingColor)" 0
heard_once "5S3 padding plays its sound" botania:spreader_cover "$h0"
hold minecraft:red_wool; click_spreader $SX $AZ
same "5S3 another wool swaps and returns the old padding" "$(inv_count minecraft:white_wool)" 1
same "5S3 and the padding is now red (14)" "$(block_nbt $SX $AZ paddingColor)" 14
cmd "clear @s"
h0=$(heard_count botania:spreader_scaffold)
hold minecraft:scaffolding 2; click_spreader $SX $AZ
check "5S3 scaffolding sets has_scaffolding" "$(block_state $SX $Y $AZ)" "has_scaffolding=true"
same "5S3 and takes one" "$(inv_count minecraft:scaffolding)" 1
heard_once "5S3 scaffolding plays its sound" botania:spreader_scaffold "$h0"
shot s5-spreader-padded.png
skip "5S3 visual: padding and scaffolding models (tests/results/s5-spreader-padded.png)"
h0=$(heard_count botania:spreader_un_scaffold)
cmd "clear @s"; empty_hand; click_spreader $SX $AZ sneak
check "5S3 a sneaking empty hand removes the scaffolding" "$(block_state $SX $Y $AZ)" "has_scaffolding=false"
same "5S3 and returns it" "$(inv_count minecraft:scaffolding)" 1
heard_once "5S3 removing scaffolding plays its sound" botania:spreader_un_scaffold "$h0"
h0=$(heard_count botania:spreader_uncover)
cmd "clear @s"; empty_hand; click_spreader $SX $AZ
same "5S3 with no lens an empty hand removes the padding" "$(inv_count minecraft:red_wool)" 1
heard_once "5S3 removing padding plays its sound" botania:spreader_uncover "$h0"

echo "== 5L1: the lenses change the burst as s5.md §5.4"
wipe
cmd "gamemode creative"
for e in "lens_normal:Mana Lens" "lens_speed:Velocity Lens" "lens_power:Potency Lens" "lens_time:Resistance Lens" \
         "lens_efficiency:Efficiency Lens" "lens_bounce:Bounce Lens" "lens_gravity:Gravity Lens"; do
  cmd "clear @s"; gives_as 5L1 "botania:${e%%:*}" "${e#*:}"
done
put minecraft:crafting_table $CTX $CTZ
for l in lens_normal lens_speed lens_power lens_time lens_efficiency lens_bounce lens_gravity; do craft_data 5L1 "$l"; done
lens_lane(){ # LENS DISTANCE: a fresh spreader aimed east with LENS inserted and a pool DISTANCE away
  wipe
  put botania:mana_spreader $SX $AZ; baim $SX $AZ east
  put botania:mana_pool $((SX + $2)) $AZ
  cmd "gamemode survival"; cmd "clear @s"
  hold "botania:$1"; click_spreader $SX $AZ
  same "5L1 $1 is in the spreader" "$(field lens $SX $AZ)" "botania:$1"
  home
}
lands(){ # LABEL BURST DISTANCE WANT: the spreader fires exactly one burst of BURST and the pool gets WANT
  bmana $SX $AZ "$2"; w 130
  same "$1: spends $2" "$(mana $SX $AZ)" 0
  same "$1: the pool gets $4" "$(mana $((SX + $3)) $AZ)" "$4"
}
lens_lane lens_normal 13;     lands "5L1 Mana Lens at 13 blocks (unchanged: 160, loss from tick 60)" 160 13 148
lens_lane lens_speed 13
bmana $SX $AZ 120; w 2
read -r t1 x1 _ _ <<< "$(burst_at)"; w 10; read -r t2 x2 _ _ <<< "$(burst_at)"
spd=$(python3 -c 'import sys; x1, x2, t1, t2 = map(float, sys.argv[1:5]); print(f"{(x2 - x1) / (t2 - t1):.3f}")' "${x1:-}" "${x2:-}" "${t1:-}" "${t2:-}" 2>/dev/null)
float_between "5L1 Velocity Lens: 0.4 blocks a tick" "$spd" 0.36 0.44
w 60
same "5L1 Velocity Lens at 13 blocks (120 mana, -8 from tick 20): the pool gets 24" "$(mana $((SX + 13)) $AZ)" 24
lens_lane lens_power 13;      lands "5L1 Potency Lens at 13 blocks (320 mana, 0.17 b/t, -8 from tick 60)" 320 13 208
lens_lane lens_time 13;       lands "5L1 Resistance Lens at 13 blocks (no loss before tick 135)" 160 13 160
lens_lane lens_efficiency 20; lands "5L1 Efficiency Lens at 20 blocks (-0.8 from tick 66)" 160 20 135
wipe
cmd "fill $((SX + 1)) $((Y - 3)) $AZ $((SX + 12)) $((Y - 1)) $AZ minecraft:air"
cmd "setblock $((SX + 10)) $((Y - 2)) $AZ botania:mana_pool"
put botania:mana_spreader $SX $AZ; baim $SX $AZ east
w 10
same "5L1 Gravity Lens control: without it the trace misses the sunken pool" "$(field receiver $SX $AZ)" none
cmd "gamemode survival"; cmd "clear @s"
hold botania:lens_gravity; click_spreader $SX $AZ; home
same "5L1 Gravity Lens: the trace curves down into the pool" "$(field receiver $SX $AZ)" "$((SX + 10)),$((Y - 2)),$AZ"
bmana $SX $AZ 160; w 20
read -r _ _ y1 _ <<< "$(burst_at)"
float_between "5L1 Gravity Lens: the burst falls in flight" "${y1:-}" $((Y - 3)) $Y.48
w 80
same "5L1 Gravity Lens: the sunken pool gets 160" "$(parse mana "$(say "botania info $((SX + 10)) $((Y - 2)) $AZ")")" 160

echo "== 5L2: the Bounce Lens reflects a burst off a wall into a pool behind the spreader"
bounce(){ # [LENS]: a pulse spreader fires at a wall, then is removed so the returning burst can pass
  wipe
  put botania:redstone_spreader $((SX + 4)) $AZ; pulse_aim $((SX + 4)) $AZ 180.0 0.0
  cmd "fill $((SX + 10)) $Y $AZ $((SX + 10)) $((Y + 1)) $AZ minecraft:stone"
  put botania:mana_pool $((SX + 2)) $AZ
  if [ -n "${1:-}" ]; then cmd "gamemode survival"; cmd "clear @s"; hold "botania:$1"; click_spreader $((SX + 4)) $AZ; fi
  home
  smana $((SX + 4)) $AZ 160
  cmd "tick freeze"; sleep 1
  cmd "setblock $((SX + 4)) $Y $((AZ - 1)) minecraft:redstone_block"
  step 3
  same "SETUP the pulse spreader fired" "$(burst_count)" 1
  cmd "setblock $((SX + 4)) $Y $((AZ - 1)) minecraft:air"
  cmd "setblock $((SX + 4)) $Y $AZ minecraft:air"
  cmd "tick unfreeze"
  w 90
}
burst_count(){ entity_count "type=botania:mana_burst"; }
bounce
same "5L2 control: without a lens the burst dies at the wall" "$(mana $((SX + 2)) $AZ)" 0
bounce lens_bounce
between "5L2 Bounce Lens: the burst comes back and lands in the pool behind" "$(mana $((SX + 2)) $AZ)" 140 160
check "5L2 the wall is untouched" "$(block_state $((SX + 10)) $Y $AZ)" "minecraft:stone"

echo "== 5L3: a spreader with a lens fires only with the lens's burst mana"
lens_lane lens_power 4
bmana $SX $AZ 319; w 40
same "5L3 Potency Lens: 319 mana does not fire" "$(mana $SX $AZ)" 319
same "5L3 and the pool stays empty" "$(mana $((SX + 4)) $AZ)" 0
lands "5L3 Potency Lens with 320" 320 4 320
cmd "gamemode creative"; cmd "clear @s"

down_spreader(){ # X Z: a mana spreader two above the pool at X Z, aimed down (a diluted pool is too low to hit from the side)
  cmd "setblock $1 $((Y + 2)) $2 botania:mana_spreader"; w 2
  bt aim "$1" $((Y + 2)) "$2" down >/dev/null; w 5
}
above_mana(){ cmd "data merge block $1 $((Y + 2)) $2 {mana:$3}"; w "${4:-40}"; }               # X Z N [WAIT]
above_left(){ parse mana "$(say "botania info $1 $((Y + 2)) $2")"; }                            # X Z

echo "== 5P1: the Diluted Mana Pool caps at 10000"
wipe
cmd "clear @s"; gives_as 5P1 botania:diluted_pool "Diluted Mana Pool"
put minecraft:crafting_table $CTX $CTZ
craft_data 5P1 diluted_pool
cmd "gamemode creative"; cmd "clear @s"; home
put botania:diluted_pool $AX $AZ
set_at "minecraft:comparator[facing=west]" $((AX + 1)) $AZ
w 5
same "5P1 capacity 10000" "$(field cap $AX $AZ)" 10000
cmd "botania mana $AX $Y $AZ 5000"; w 5
same "5P1 comparator 7 at half" "$(comp_signal $((AX + 1)) $AZ)" 7
smana $AX $AZ 9900
down_spreader $AX $AZ
above_mana $AX $AZ 160
same "5P1 a burst past the cap stops at 10000" "$(mana $AX $AZ)" 10000
same "5P1 manaCap is saved" "$(block_nbt $AX $AZ manaCap)" 10000
same "5P1 comparator 15 when full" "$(comp_signal $((AX + 1)) $AZ)" 15

echo "== 5P2: the Everlasting Guilty Pool always reports 1000000"
wipe
cmd "clear @s"; gives_as 5P2 botania:creative_pool "The Everlasting Guilty Pool"
cmd "clear @s"
set_at "minecraft:comparator[facing=west]" $((AX + 1)) $AZ
put botania:creative_pool $AX $AZ
w 5
same "5P2 with 0 stored it reports 1000000" "$(field mana $AX $AZ)" 1000000
same "5P2 comparator 15" "$(comp_signal $((AX + 1)) $AZ)" 15
down_spreader $AX $AZ
above_mana $AX $AZ 160
same "5P2 it takes no bursts" "$(above_left $AX $AZ)" 160
put botania:clayconia $AX $((AZ + 4))
w 10
same "5P2 a flower draws from it" "$(mana $AX $((AZ + 4)))" 640
same "5P2 without emptying it" "$(field mana $AX $AZ)" 1000000
stand $AX $AZ
drop_y "$Y.8" minecraft:iron_ingot $AX $AZ; w 10
same "5P2 infusion draws from it too" "$(held_and_dropped botania:manasteel_ingot)" 1
same "5P2 and it is still full" "$(field mana $AX $AZ)" 1000000

echo "== 5P3, 5X2: the Fabulous Mana Pool is a mana pool with a rainbow render and no recipe"
wipe
cmd "clear @s"; gives_as 5P3 botania:fabulous_pool "Fabulous Mana Pool"
cmd "clear @s"
put botania:fabulous_pool $AX $AZ
w 5
same "5P3 capacity 1000000" "$(field cap $AX $AZ)" 1000000
smana $AX $AZ 500000
down_spreader $AX $AZ
above_mana $AX $AZ 160
same "5P3 a burst adds its mana" "$(mana $AX $AZ)" 500160
air_at $AX $((AZ - 1)); cmd "setblock $AX $((Y + 2)) $AZ minecraft:air"
ptp "$AX.5" $Y "$((AZ + 2)).5"; w 3; c look-at block $AX $Y $AZ >/dev/null; empty_hand; w 4
shot s5-fabulous-a.png; w 60; shot s5-fabulous-b.png
skip "5P3 visual: the body's hue cycles (tests/results/s5-fabulous-a.png vs s5-fabulous-b.png)"
same "5X2 control: the recipe manager knows botania:diluted_pool" "$(recipe_known botania:diluted_pool)" yes
same "5X2 no shipped recipe makes botania:fabulous_pool" "$(grep -rl '"botania:fabulous_pool"' data/botania/recipe | wc -l)" 0

echo "== 5B1: the Lexica has the slice-5 entries and the runic altar page"
wipe
BOOK_ENTRIES=(
  generating_flowers/hydroangeas generating_flowers/thermalily generating_flowers/gourmaryllis generating_flowers/munchdew
  generating_flowers/kekimurus generating_flowers/arcanerose
  functional_flowers/jaded_amaranthus functional_flowers/hopperhock functional_flowers/clayconia functional_flowers/agricarnation
  functional_flowers/bellethorne functional_flowers/daffomill
  basics/rune_altar mana/redstone_spreader mana/lens mana/diluted_pool
)
for e in "${BOOK_ENTRIES[@]}"; do
  if [ -f "assets/botania/lexicon/entries/$e.json" ]; then ok "5B1 the book ships $e"; else no "5B1 the book ships $e" "assets/botania/lexicon/entries/$e.json is missing"; fi
done
check "5B1 the rune altar entry has runic altar pages" "$(grep -E '"type": *"(botania:)?runic_altar"' assets/botania/lexicon/entries/basics/rune_altar.json 2>/dev/null)" "runic_altar"
check "5B1 a pool page shows the diluted pool recipe" "$(grep -s 'botania:diluted_pool' assets/botania/lexicon/entries/mana/diluted_pool.json)" "botania:diluted_pool"
nocheck "5B1 no book file was skipped at load" "$(grep -F '[botania] lexicon:' "$GAMELOG")" "skipped"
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
  local pt x y name="s5-book-$1-$2" k
  c close >/dev/null 2>&1; w 4
  hold botania:lexicon; home; c look 0 0 >/dev/null; w 2
  c use-item >/dev/null; w 10
  pt=$(book_point "$1")
  if [ -z "$pt" ]; then no "5B1 open $1/$2" "no category row for $1"; return; fi
  read -r x y <<< "$pt"; c click-at "$x" "$y" >/dev/null; w 6
  shot "$name-list.png"
  pt=$(book_point "$1" "$2")
  if [ -z "$pt" ]; then no "5B1 open $1/$2" "no entry row"; return; fi
  read -r x y <<< "$pt"; c click-at "$x" "$y" >/dev/null; w 6
  shot "$name-0.png"
  if pictures_differ "tests/results/$name-list.png" "tests/results/$name-0.png"; then ok "5B1 $1/$2 opens from the book"
  else no "5B1 $1/$2 opens from the book" "the click changed nothing"; fi
  for k in 1 2 3; do c key right tap >/dev/null; w 5; shot "$name-$k.png"; done
}
for e in "${BOOK_ENTRIES[@]}"; do
  [ -f "assets/botania/lexicon/entries/$e.json" ] && book_entry "${e%/*}" "${e#*/}"
done
c close >/dev/null 2>&1; w 6
skip "5B1 visual: jar text and recipe pages, the runic altar page above all (tests/results/s5-book-*.png)"

echo "== left for phase 2"
wipe
cmd "gamemode survival"; cmd "clear @s"
put botania:mana_spreader $SX $AZ; baim $SX $AZ up
hold botania:lens_time; click_spreader $SX $AZ
put botania:runic_altar $AX $AZ
altar_throw "${AIR_ITEMS[@]}"
bmana $AX $AZ 1234
cmd "gamemode creative"
put botania:hopperhock $AX $((AZ + 6))
merge $AX $((AZ + 6)) "{filterType:2}"
put botania:daffomill $((AX + 8)) $((AZ + 6))
merge $((AX + 8)) $((AZ + 6)) "{orientation:4}"
put botania:diluted_pool $((AX + 8)) $AZ; smana $((AX + 8)) $AZ 4321
home; w 10
D_FACING=$(field facing $((AX + 8)) $((AZ + 6)))
same "SETUP the daffomill faces west before the save" "$D_FACING" west
save_and_relaunch
w 20
c options-set chatVisibility 2 >/dev/null
same "5S3 the lens survived the restart" "$(field lens $SX $AZ)" botania:lens_time
same "5A1 the altar's items survived the restart" "$(altar_items)" 5
same "5A3 and its mana" "$(mana $AX $AZ)" 1234
same "5F5 the filter survived the restart" "$(field filter $AX $((AZ + 6)))" 2
same "5F7 the facing survived the restart" "$(field facing $((AX + 8)) $((AZ + 6)))" west
same "5P1 the diluted pool kept its mana" "$(mana $((AX + 8)) $AZ)" 4321
same "5P1 and its capacity" "$(field cap $((AX + 8)) $AZ)" 10000
nocheck "5G1 no missing botania texture over the whole run" "$(grep -i "missing texture" "$GAMELOG" | grep -i botania)" "botania"

c options-set chatVisibility 0 >/dev/null
shutdown
ingame_finish
