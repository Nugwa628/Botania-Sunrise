#!/bin/bash
# Botania slice 9 in game: the remaining flowers, Petite and floating flowers, pots, the Orechid family, the Loonium, Lexica (docs/slices/s9.md §10.3).
# shellcheck source=tests/lib/ingame-common.sh
source "$(dirname "$0")/lib/ingame-common.sh"
ingame_init 9

# One arena (x, z 0..40, blocks at Y), wiped between cases so no mob, pool, item or fake air reaches into the next one.
AX=20; AZ=20; CTX=38; CTZ=36
ALC=botania:alchemy_catalyst; BARE=minecraft:dirt

home(){ ptp $AX.5 $Y $((AZ + 12)).5; w 4; } # 12 south: out of pickup range, inside the 16-block sound range
wipe(){
  cmd "tick unfreeze"
  cmd "fill 0 $Y 0 40 $((Y + 16)) 40 minecraft:air"
  cmd "fill 0 $((Y - 3)) 0 40 $((Y - 1)) 40 minecraft:dirt"
  w 5
  cmd "kill @e[type=!minecraft:player]"; w 2
  cmd "kill @e[type=minecraft:item]"; cmd "kill @e[type=minecraft:experience_orb]"
  cmd "time set day"; cmd "weather clear"; cmd "difficulty peaceful"
  home
}
night(){ cmd "time set midnight"; cmd "difficulty easy"; }
pool_at(){ put botania:mana_pool "$1" "$2"; bmana "$1" "$2" "$3"; } # X Z MANA
fmana(){ cmd "data merge block $1 $Y $2 {mana:$3}"; w 2; }           # X Z MANA: any flower, through its saved data
field(){ parse "$1" "$(info "$2" "$3")"; }                          # KEY X Z
table(){ put minecraft:crafting_table $CTX $CTZ; }
items_of(){ entity_count "type=minecraft:item,nbt={Item:{id:\"$1\"}}"; } # ITEM: read on the server so it also works under `tick freeze`
cell_is(){ test_count "block $1 $2 $3 $4"; }                             # X Y Z BLOCK-OR-TAG
hp(){ data_value "entity @e[$1,limit=1] Health"; }                       # SELECTOR
with_effect(){ entity_count "$1,nbt={active_effects:[{id:\"minecraft:$2\"}]}"; } # SELECTOR EFFECT
mine(){ ptp "$1.5" $Y "$(($2 + 2)).5"; w 3; c break "$1" $Y "$2" >/dev/null; w 2; } # X Z: break the block at X Y Z with the held item
step(){ # TICKS: under `tick freeze`; waits for the game clock, since a slow server outlasts a fixed sleep
  local from now
  from=$(gametime)
  cmd "tick step $1"; sleep $(($1 / 20 + 1))
  for _ in $(seq 1 120); do
    now=$(gametime)
    [ $((now - from)) -ge "$1" ] && return 0
    sleep 1
  done
  no "SETUP $1 ticks are stepped" "only $((now - from))"
}
step_until_gone(){ # SELECTOR TICKS MAX: step TICKS at a time until nothing matches SELECTOR, at most MAX times
  local i
  for ((i = 0; i < $3; i++)); do
    [ "$(entity_count "$1")" = 0 ] && return 0
    step "$2"
  done
  return 1
}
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
bind_flower(){ # X Z TX TZ: the wand in bind mode selects the flower at X Y Z, then sneak-clicks the south face of the block at TX Y TZ
  ptp "$1.5" $Y "$(($2 + 2)).5"; w 3
  c key shift down >/dev/null; w 2
  aim_flower "$1" "$2"
  c mouse right click >/dev/null; w 3
  c key shift up >/dev/null; w 2
  ptp "$3.5" $Y "$(($4 + 2)).5"; w 3
  c interact "$3" $Y "$4" south --sneak >/dev/null || no "SETUP sneak-click $3 $Y $4" "sunrise-ctl interact refused"
  w 4
}
infuse(){ # ROW UNDER INPUT OUTPUT COUNT MANA: INPUT thrown into a pool of 100000 over UNDER becomes COUNT x OUTPUT for MANA
  local under=${2#*:}
  set_at minecraft:air $AX $AZ; cmd "setblock $AX $((Y - 1)) $AZ $2"
  cmd "kill @e[type=minecraft:item]"; pool_at $AX $AZ 100000; w 8
  pool_drop "$3" $AX $AZ; w 12
  same "$1 ${3#*:} over $under becomes $5 x ${4#*:}" "$(dropped "$4" 30)" "$5"
  spent "$1 ${3#*:} over $under costs $6" 100000 "$(mana $AX $AZ)" "$6" "$6"
}
mob_mark(){ echo "nbt={Tags:[\"$1\"]}"; } # TAG: the `tag=` selector option cannot carry a namespaced tag
vantage(){ # X YY Z LX LY LZ: stand on a glass block under X YY Z and look at LX LY LZ
  cmd "setblock $1 $(($2 - 1)) $3 minecraft:glass"
  ptp "$1.5" "$2" "$3.5"; w 6
  c look-at "$4" "$5" "$6" >/dev/null; w 10
}
frame(){ hud; shot "$1"; hud; } # FILENAME: a frame without the HUD
tagged(){ set_at "$1" $AX $AZ; same "9D1 ${1#*:} is in #$2" "$(cell_is $AX $Y $AZ "#$2")" 1; } # BLOCK TAG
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

launch fresh
ingame_platform -2 -2 44 44 $AX $((AZ + 12))
c options-set chatVisibility 2 >/dev/null  # chat would cover the HUD box; restored before the shutdown
cmd "gamerule spawn_mobs false"
wipe

# ---- 9D1: ids, names, recipes, tags, drops --------------------------------------------------------------------------------
echo "== 9D1: the slice-9 content registers with jar names, textures, tags, loot and recipes"
nocheck "9D1 no missing botania texture at load" "$(grep -i "missing texture" "$GAMELOG" | grep -i botania)" "botania"
nocheck "9D1 every botania standalone model loaded" "$(grep -E 'standalone model botania:.* not loaded' "$GAMELOG")" "botania"
nocheck "9D1 every botania tag binds with all its members" "$(grep -E "couldn't bind .* tag|skipped .* in tag" "$GAMELOG" | grep botania)" "botania"
NAMES=("entropinnyum:Entropinnyum" "narslimmus:Narslimmus" "spectrolus:Spectrolus" "dandelifeon:Dandelifeon" "rafflowsia:Rafflowsia" "shulk_me_not:Shulk Me Not"
       "bergamute:Bergamute" "bubbell:Bubbell" "dreadthorn:Dreadthorne" "exoflame:Exoflame" "fallen_kanade:Fallen Kanade" "heisei_dream:Heisei Dream"
       "hyacidus:Hyacidus" "jiyuulia:Jiyuulia" "labellia:Labellia" "loonium:Loonium" "marimorphosis:Marimorphosis" "medumone:Medumone" "orechid:Orechid"
       "orechid_ignem:Orechid Ignem" "pollidisiac:Pollidisiac" "rannuncarpus:Rannuncarpus" "solegnolia:Solegnolia" "spectranthemum:Spectranthemum"
       "tangleberrie:Tangleberrie" "tigerseye:Tigerseye" "vinculotus:Vinculotus" "manastar:Manastar"
       "agricarnation_chibi:Agricarnation Petite" "bellethorn_chibi:Bellethorne Petite" "clayconia_chibi:Clayconia Petite" "hopperhock_chibi:Hopperhock Petite"
       "bubbell_chibi:Bubbell Petite" "jiyuulia_chibi:Jiyuulia Petite" "marimorphosis_chibi:Marimorphosis Petite" "rannuncarpus_chibi:Rannuncarpus Petite"
       "solegnolia_chibi:Solegnolia Petite" "tangleberrie_chibi:Tangleberrie Petite"
       "black_floating_flower:Floating Black Flower" "blue_floating_flower:Floating Blue Flower" "brown_floating_flower:Floating Brown Flower"
       "cyan_floating_flower:Floating Cyan Flower" "gray_floating_flower:Floating Gray Flower" "green_floating_flower:Floating Green Flower"
       "light_blue_floating_flower:Floating Light Blue Flower" "light_gray_floating_flower:Floating Light Gray Flower" "lime_floating_flower:Floating Lime Flower"
       "magenta_floating_flower:Floating Magenta Flower" "orange_floating_flower:Floating Orange Flower" "pink_floating_flower:Floating Pink Flower"
       "purple_floating_flower:Floating Purple Flower" "red_floating_flower:Floating Red Flower" "white_floating_flower:Floating White Flower"
       "yellow_floating_flower:Floating Yellow Flower"
       "floating_agricarnation:Floating Agricarnation" "floating_agricarnation_chibi:Floating Agricarnation Petite" "floating_bellethorn:Floating Bellethorne"
       "floating_bellethorn_chibi:Floating Bellethorne Petite" "floating_bergamute:Floating Bergamute" "floating_bubbell:Floating Bubbell"
       "floating_bubbell_chibi:Floating Bubbell Petite" "floating_clayconia:Floating Clayconia" "floating_clayconia_chibi:Floating Clayconia Petite"
       "floating_daffomill:Floating Daffomill" "floating_dandelifeon:Floating Dandelifeon" "floating_dreadthorn:Floating Dreadthorne"
       "floating_endoflame:Floating Endoflame" "floating_entropinnyum:Floating Entropinnyum" "floating_exoflame:Floating Exoflame"
       "floating_fallen_kanade:Floating Fallen Kanade" "floating_gourmaryllis:Floating Gourmaryllis" "floating_heisei_dream:Floating Heisei Dream"
       "floating_hopperhock:Floating Hopperhock" "floating_hopperhock_chibi:Floating Hopperhock Petite" "floating_hyacidus:Floating Hyacidus"
       "floating_hydroangeas:Floating Hydroangeas" "floating_jaded_amaranthus:Floating Jaded Amaranthus" "floating_jiyuulia:Floating Jiyuulia"
       "floating_jiyuulia_chibi:Floating Jiyuulia Petite" "floating_kekimurus:Floating Kekimurus" "floating_labellia:Floating Labellia"
       "floating_loonium:Floating Loonium" "floating_manastar:Floating Manastar" "floating_marimorphosis:Floating Marimorphosis"
       "floating_marimorphosis_chibi:Floating Marimorphosis Petite" "floating_medumone:Floating Medumone" "floating_munchdew:Floating Munchdew"
       "floating_narslimmus:Floating Narslimmus" "floating_orechid:Floating Orechid" "floating_orechid_ignem:Floating Orechid Ignem"
       "floating_pollidisiac:Floating Pollidisiac" "floating_pure_daisy:Floating Pure Daisy" "floating_rafflowsia:Floating Rafflowsia"
       "floating_rannuncarpus:Floating Rannuncarpus" "floating_rannuncarpus_chibi:Floating Rannuncarpus Petite" "floating_rosa_arcana:Floating Rosa Arcana"
       "floating_shulk_me_not:Floating Shulk Me Not" "floating_solegnolia:Floating Solegnolia" "floating_solegnolia_chibi:Floating Solegnolia Petite"
       "floating_spectranthemum:Floating Spectranthemum" "floating_spectrolus:Floating Spectrolus" "floating_tangleberrie:Floating Tangleberrie"
       "floating_tangleberrie_chibi:Floating Tangleberrie Petite" "floating_thermalily:Floating Thermalily" "floating_tigerseye:Floating Tigerseye"
       "floating_vinculotus:Floating Vinculotus"
       "white_shiny_flower:Glimmering White Flower" "orange_shiny_flower:Glimmering Orange Flower" "magenta_shiny_flower:Glimmering Magenta Flower"
       "light_blue_shiny_flower:Glimmering Light Blue Flower" "yellow_shiny_flower:Glimmering Yellow Flower" "lime_shiny_flower:Glimmering Lime Flower"
       "pink_shiny_flower:Glimmering Pink Flower" "gray_shiny_flower:Glimmering Gray Flower" "light_gray_shiny_flower:Glimmering Light Gray Flower"
       "cyan_shiny_flower:Glimmering Cyan Flower" "purple_shiny_flower:Glimmering Purple Flower" "blue_shiny_flower:Glimmering Blue Flower"
       "brown_shiny_flower:Glimmering Brown Flower" "green_shiny_flower:Glimmering Green Flower" "red_shiny_flower:Glimmering Red Flower"
       "black_shiny_flower:Glimmering Black Flower"
       "grass_seeds:Pasture Seeds" "hydroangeas_motif:Hydroangeas Motif" "daybloom_motif:Daybloom Motif" "nightshade_motif:Nightshade Motif"
       "cell_block:Cellular Block"
       "metamorphic_desert_stone:Solite" "metamorphic_desert_cobblestone:Cobbled Solite" "metamorphic_forest_stone:Fuchsite"
       "metamorphic_forest_cobblestone:Cobbled Fuchsite" "metamorphic_fungal_stone:Mycelite" "metamorphic_fungal_cobblestone:Cobbled Mycelite"
       "metamorphic_mesa_stone:Rosy Talc" "metamorphic_mesa_cobblestone:Cobbled Rosy Talc" "metamorphic_mountain_stone:Gneiss"
       "metamorphic_mountain_cobblestone:Cobbled Gneiss" "metamorphic_plains_stone:Talc" "metamorphic_plains_cobblestone:Cobbled Talc"
       "metamorphic_swamp_stone:Cataclasite" "metamorphic_swamp_cobblestone:Cobbled Cataclasite" "metamorphic_taiga_stone:Lunite"
       "metamorphic_taiga_cobblestone:Cobbled Lunite")
same "9D1 143 slice-9 items are named (the 87 pots and fake_air have no item)" "${#NAMES[@]}" 143
for e in "${NAMES[@]}"; do cmd "clear @s"; gives_as 9D1 "botania:${e%%:*}" "${e#*:}"; done
cmd "clear @s"
COLOURS=(white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black)
SPECIALS=(); PETITES=()
for e in "${NAMES[@]}"; do
  id=${e%%:*}
  case $id in
    floating_*_chibi) ;;
    floating_*) SPECIALS+=("${id#floating_}") ;;
    *_chibi) PETITES+=("$id") ;;
  esac
done
same "9D1 42 special flowers have a floating form and 10 petites exist" "${#SPECIALS[@]}/${#PETITES[@]}" 42/10
POTTED=()
for col in "${COLOURS[@]}"; do POTTED+=("${col}_mystical_flower" "${col}_shiny_flower"); done
POTTED+=(hydroangeas_motif daybloom_motif nightshade_motif "${SPECIALS[@]}" "${PETITES[@]}")
same "9D1 87 potted flowers" "${#POTTED[@]}" 87
for p in "${POTTED[@]}"; do
  set_at "botania:potted_$p" $AX $AZ
  check "9D1 botania:potted_$p places" "$(block_state $AX $Y $AZ)" "botania:potted_$p"
done
set_at botania:fake_air $AX $AZ
check "9D1 botania:fake_air places" "$(block_state $AX $Y $AZ)" "botania:fake_air"
air_at $AX $AZ
GEN4=(entropinnyum narslimmus spectrolus rafflowsia)
FUN21=(bergamute bubbell dreadthorn exoflame fallen_kanade heisei_dream hyacidus jiyuulia labellia loonium marimorphosis medumone orechid orechid_ignem
       pollidisiac rannuncarpus solegnolia spectranthemum tangleberrie tigerseye vinculotus)
BIOMES=(desert forest fungal mesa mountain plains swamp taiga)
R9=(cell_block)
for col in "${COLOURS[@]}"; do R9+=("${col}_floating_flower" "${col}_shiny_flower"); done
for s in "${SPECIALS[@]}"; do R9+=("floating_$s"); done
for p in "${PETITES[@]}"; do R9+=("floating_$p" "mana_infusion/$p"); done
R9+=(mana_infusion/hydroangeas_motif mana_infusion/grass_seeds petal_apothecary/manastar petal_apothecary/daybloom_motif petal_apothecary/nightshade_motif)
for f in "${GEN4[@]}" "${FUN21[@]}"; do R9+=("petal_apothecary/$f"); done
for b in "${BIOMES[@]}"; do R9+=("smelting/metamorphic_${b}_stone"); done
ORE_RECIPES=$(cd data/botania/recipe && find orechid orechid_ignem marimorphosis -name '*.json' 2>/dev/null | sed 's/\.json$//' | sort)
while IFS= read -r r; do [ -n "$r" ] && R9+=("$r"); done <<< "$ORE_RECIPES"
same "9D1 160 slice-9 recipes ship (27 of them orechid, orechid_ignem and marimorphosis)" "${#R9[@]}" 160
same "9D1 the 27 ore recipes are 16 orechid, 3 orechid_ignem and 8 marimorphosis" "$(find data/botania/recipe/orechid -name '*.json' | wc -l)/$(find data/botania/recipe/orechid_ignem -name '*.json' | wc -l)/$(find data/botania/recipe/marimorphosis -name '*.json' | wc -l)" 16/3/8
for r in "${R9[@]}"; do same "9D1 the recipe manager has botania:$r" "$(recipe_known "botania:$r")" yes; done
tagged botania:entropinnyum botania:generating_special_flowers
tagged botania:bubbell botania:functional_special_flowers
tagged botania:manastar botania:misc_special_flowers
tagged botania:orechid botania:special_flowers
tagged botania:bubbell_chibi botania:mini_flowers
tagged botania:floating_endoflame botania:floating_flowers
tagged botania:floating_endoflame botania:special_floating_flowers
tagged botania:floating_entropinnyum botania:generating_floating_flowers
tagged botania:floating_bubbell botania:functional_floating_flowers
tagged botania:floating_bergamute botania:misc_floating_flowers
tagged botania:floating_manastar botania:misc_floating_flowers
tagged botania:white_floating_flower botania:mundane_floating_flowers
tagged botania:white_shiny_flower botania:shiny_flowers
tagged minecraft:granite botania:marimorphosis_convertable
tagged minecraft:tuff botania:marimorphosis_convertable
tagged botania:potted_hydroangeas minecraft:flower_pots
air_at $AX $AZ
drops(){ # BLOCK TOOL WANT: breaking BLOCK in survival with TOOL drops WANT once (the block's own item when WANT is omitted)
  wipe; survival
  set_at "$1" $AX $AZ
  hold "$2"
  mine $AX $AZ
  same "9D1 ${1#*:} is broken with ${2#*:} and drops ${3:-$1}" "$(held_and_dropped "${3:-$1}" 12)" 1
}
put botania:endoflame $((AX + 4)) $AZ  # a flower needs soil under it, which the platform gives
air_at $((AX + 4)) $AZ
for b in entropinnyum bubbell_chibi floating_hydroangeas white_floating_flower white_shiny_flower hydroangeas_motif; do drops "botania:$b" minecraft:iron_pickaxe; done
drops botania:metamorphic_forest_stone minecraft:iron_pickaxe botania:metamorphic_forest_cobblestone
drops botania:metamorphic_forest_cobblestone minecraft:iron_pickaxe
drops botania:potted_hydroangeas minecraft:iron_pickaxe botania:hydroangeas
same "9D1 and a potted flower drops its pot too" "$(held_and_dropped minecraft:flower_pot 12)" 1
wipe; survival
set_at botania:cell_block $AX $AZ; hold minecraft:iron_pickaxe; mine $AX $AZ
same "9D1 cell_block drops nothing without silk touch" "$(held_and_dropped botania:cell_block 12)" 0
set_at botania:cell_block $AX $AZ; hold 'minecraft:iron_pickaxe[minecraft:enchantments={"minecraft:silk_touch":1}]'; mine $AX $AZ
same "9D1 and itself with silk touch" "$(held_and_dropped botania:cell_block 12)" 1
wipe; creative; table
craft_data 9D1 cell_block
craft_data 9D1 white_shiny_flower
craft_data 9D1 white_floating_flower
craft_data 9D1 floating_endoflame
wipe; creative
infuse 9D1 $ALC botania:hydroangeas botania:hydroangeas_motif 1 2500
infuse 9D1 $BARE minecraft:short_grass botania:grass_seeds 1 2500

# ---- Generating flowers ---------------------------------------------------------------------------------------------------
echo "== 9E1, 9X2: Entropinnyum eats a fuse-1 primed TNT for 6 500 and ignores TNT while full; a piston duper's TNT is not recognised (engine-blocked)"
wipe; creative
put botania:entropinnyum $AX $AZ
same "9E1 the readout shows capacity 6500 and range 12" "$(field cap $AX $AZ)/$(field range $AX $AZ)" 6500/12
cmd "setblock $((AX + 3)) $Y $((AZ + 1)) minecraft:dirt"
before=$(heard_count botania:entropinnyum_happy)
frozen
cmd "summon minecraft:tnt $((AX + 3)).5 $Y $AZ.5 {fuse:40}"
step_until_gone "type=minecraft:tnt" 5 12 || no "9E1 the TNT is eaten" "still there after 60 ticks"
same "9E1 the TNT is gone and the flower holds 6500, its maximum" "$(entity_count type=minecraft:tnt)/$(mana $AX $AZ)" 0/6500
same "9E1 with no explosion: the dirt beside the TNT stands" "$(cell_is $((AX + 3)) $Y $((AZ + 1)) minecraft:dirt)" 1
thaw
heard_once "9E1 the happy sound" botania:entropinnyum_happy "$before"
frozen
cmd "setblock $((AX + 9)) $Y $((AZ + 1)) minecraft:dirt"
cmd "summon minecraft:tnt $((AX + 9)).5 $Y $AZ.5 {fuse:30}"
step 35
same "9E1 a full flower ignores a TNT in range: it explodes and takes the dirt" "$(cell_is $((AX + 9)) $Y $((AZ + 1)) minecraft:dirt)/$(mana $AX $AZ)" 0/6500
fmana $AX $AZ 0
cmd "setblock $((AX + 14)) $Y $((AZ + 1)) minecraft:dirt"
cmd "summon minecraft:tnt $((AX + 14)).5 $Y $AZ.5 {fuse:30}"
step 35
same "9E1 TNT 14 blocks away is outside the range: it explodes and the flower stays empty" "$(cell_is $((AX + 14)) $Y $((AZ + 1)) minecraft:dirt)/$(mana $AX $AZ)" 0/0
thaw
wipe; creative
put botania:entropinnyum $AX $AZ
cmd "setblock $((AX + 2)) $Y $((AZ + 3)) minecraft:piston[facing=east]"
cmd "setblock $((AX + 3)) $Y $((AZ + 3)) minecraft:tnt"
before=$(heard_count botania:entropinnyum_angry)
happy=$(heard_count botania:entropinnyum_happy)
frozen
cmd "setblock $((AX + 2)) $((Y + 1)) $((AZ + 3)) minecraft:redstone_block"
step 1
same "SETUP the piston is moving the TNT block away from the summon point" "$(cell_is $((AX + 4)) $Y $((AZ + 3)) minecraft:moving_piston)" 1
cmd "summon minecraft:tnt $((AX + 3)).5 $Y $((AZ + 3)).5 {fuse:30}"
step_until_gone "type=minecraft:tnt" 5 12 || no "9X2 the duper's TNT is eaten" "still there after 60 ticks"
same "9X2 the moving block is unreadable to mods, so a duper's TNT pays 6500, not 3" "$(mana $AX $AZ)" 6500
thaw
heard_once "9X2 and gets the happy sound" botania:entropinnyum_happy "$happy"
same "9X2 not the angry one" "$(heard_count botania:entropinnyum_angry)" "$before"

echo "== 9E2: Narslimmus eats naturally spawned slimes for 1 200 * 2^min(size, 4); summoned slimes are ignored"
wipe; creative
cmd "difficulty easy" # peaceful removes slimes
put botania:narslimmus $AX $AZ
same "9E2 the readout shows capacity 19200 and range 2" "$(field cap $AX $AZ)/$(field range $AX $AZ)" 19200/2
NAT='botania:narslimmus_natural'
slime(){ cmd "summon minecraft:slime $((AX + 1)).5 $Y $AZ.5 {Size:$1,NoAI:1b,PersistenceRequired:1b${2:+,Tags:[\"$NAT\"]}}"; } # SIZE-1 [natural]
frozen
slime 0
step 20
same "9E2 a summoned slime is ignored: it stays and nothing is paid" "$(entity_count type=minecraft:slime)/$(mana $AX $AZ)" 1/0
cmd "kill @e[type=minecraft:slime]"
before=$(heard_count botania:narslimmus_eat_small)
slime 0 natural
step 10
same "9E2 a marked size-1 slime is eaten for 2400" "$(entity_count type=minecraft:slime)/$(mana $AX $AZ)" 0/2400
thaw
heard_once "9E2 the small slurp" botania:narslimmus_eat_small "$before"
frozen
fmana $AX $AZ 0
before=$(heard_count botania:narslimmus_eat_big)
slime 1 natural
step 10
same "9E2 a marked size-2 slime gives 4800" "$(mana $AX $AZ)" 4800
thaw
heard_once "9E2 the big slurp" botania:narslimmus_eat_big "$before"
frozen
fmana $AX $AZ 0; slime 2 natural; step 10
same "9E2 size 3 gives 9600" "$(mana $AX $AZ)" 9600
fmana $AX $AZ 0; slime 3 natural; step 10
same "9E2 size 4 gives 19200, the maximum" "$(mana $AX $AZ)" 19200
fmana $AX $AZ 0; slime 4 natural; step 10
same "9E2 size 5 still gives 19200 (the exponent stops at 4)" "$(mana $AX $AZ)" 19200
cmd "summon minecraft:slime $((AX + 6)).5 $Y $AZ.5 {Size:0,NoAI:1b,PersistenceRequired:1b,Tags:[\"$NAT\"]}"
fmana $AX $AZ 0; step 20
same "9E2 a marked slime outside the box (range 2) is left alone" "$(entity_count type=minecraft:slime)/$(mana $AX $AZ)" 1/0
thaw
# a natural spawn: a slime chunk found from the seed, a stone floor under y 40, a long wait for the mob spawner
wipe
cmd "kill @e[type=minecraft:slime]"
SEED=$(say "seed" | grep -oE -- '-?[0-9]{6,}' | head -1)
SC=$(python3 -I - "${SEED:-0}" <<'PY' 2>/dev/null
import sys

seed = int(sys.argv[1])
mask = (1 << 48) - 1

def i32(v):
    v &= 0xFFFFFFFF
    return v - (1 << 32) if v & 0x80000000 else v

def next_int(s, bound):
    s = (s ^ 0x5DEECE66D) & mask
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

def is_slime(cx, cz):
    v = seed + i32(cx * cx * 4987142) + i32(cx * 5947611) + i32(cz * cz) * 4392871 + i32(cz * 389711)
    return next_int(v ^ 987234911, 10) == 0

for d in range(2, 12):
    for cx in range(-d, d + 1):
        for cz in range(-d, d + 1):
            if max(abs(cx), abs(cz)) == d and is_slime(cx, cz):
                print(cx, cz)
                sys.exit(0)
PY
)
if [ -z "$SC" ]; then
  skip "9E2 no slime chunk found from the seed [$SEED]: the natural-spawn mark is not exercised"
else
  read -r scx scz <<< "$SC"
  sx0=$((scx * 16)); sz0=$((scz * 16))
  cmd "forceload add $sx0 $sz0 $((sx0 + 15)) $((sz0 + 15))"; w 20
  cmd "fill $sx0 28 $sz0 $((sx0 + 15)) 28 $((sz0 + 15)) minecraft:stone"
  cmd "fill $sx0 29 $sz0 $((sx0 + 15)) 33 $((sz0 + 15)) minecraft:air"
  ptp "$((sx0 + 56)).5" $Y "$((sz0 + 8)).5"; w 40
  cmd "gamerule spawn_mobs true"; night
  cmd "summon minecraft:slime $((sx0 + 8)).5 29 $((sz0 + 8)).5 {Size:0,NoAI:1b,PersistenceRequired:1b}"
  made=0
  for _ in 1 2 3 4 5 6; do
    w 400
    made=$(entity_count "type=minecraft:slime,$(mob_mark "$NAT")")
    [ "$made" != 0 ] && break
  done
  cmd "gamerule spawn_mobs false"
  if [ "$made" = 0 ] || ! isnum "$made"; then
    skip "9E2 no slime spawned naturally in slime chunk $scx $scz in 2400 ticks (the mob spawner is probabilistic)"
  else
    all=$(entity_count "type=minecraft:slime,$(mob_mark "$NAT")")
    total=$(entity_count "type=minecraft:slime,nbt=!{Tags:[\"$NAT\"]}")
    ok "9E2 a slime that spawned naturally in slime chunk $scx $scz carries the mark ($all marked, $total not)"
    same "9E2 the one summoned in the same chunk does not" "$(entity_count "type=minecraft:slime,nbt={Size:0,NoAI:1b},nbt=!{Tags:[\"$NAT\"]}")" 1
  fi
  cmd "kill @e[type=minecraft:slime]"; cmd "forceload remove $sx0 $sz0 $((sx0 + 15)) $((sz0 + 15))"
  ptp $AX.5 $Y $((AZ + 12)).5; w 20
fi
wipe

echo "== 9E3: Spectrolus takes sheep (+5 000, a baby +1) and wool (+1 200) of its next colour only, and the colour cycles"
wipe; creative
put botania:spectrolus $AX $AZ
same "9E3 it starts on white (nextColor 0) with capacity 16000 and range 1" "$(field nextColor $AX $AZ)/$(field cap $AX $AZ)/$(field range $AX $AZ)" 0/16000/1
sheep(){ cmd "summon minecraft:sheep $AX.5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b,Color:$1b${2:+,$2}}"; } # COLOUR [EXTRA NBT]
frozen
sheep 0 "Age:-24000"
step 10
same "9E3 a white baby gives 1 and the colour moves on to orange" "$(mana $AX $AZ)/$(field nextColor $AX $AZ)" 1/1
cmd "kill @e[type=minecraft:sheep]"; fmana $AX $AZ 0; cmd "data merge block $AX $Y $AZ {nextColor:0}"; w 2
sheep 0
step 10
same "9E3 a white adult gives 5000 and the next colour is orange (1)" "$(mana $AX $AZ)/$(field nextColor $AX $AZ)" 5000/1
step 30
same "9E3 the sheep dies and drops nothing" "$(entity_count type=minecraft:sheep)/$(entity_count type=minecraft:item)" 0/0
sheep 0
step 30
same "9E3 a second white sheep is not the next colour: it dies and pays nothing" "$(entity_count type=minecraft:sheep)/$(mana $AX $AZ)/$(field nextColor $AX $AZ)" 0/5000/1
sheep 1 "Sheared:1b"
step 10
same "9E3 a sheared orange sheep gives nothing" "$(mana $AX $AZ)" 5000
cmd "kill @e[type=minecraft:sheep]"
sheep 1
step 10
same "9E3 an orange sheep gives 5000 more and the colour moves to magenta (2)" "$(mana $AX $AZ)/$(field nextColor $AX $AZ)" 10000/2
cmd "kill @e[type=minecraft:sheep]"
cmd "data merge block $AX $Y $AZ {nextColor:15}"; w 2
sheep 15
step 10
same "9E3 after black the colour wraps to white (0)" "$(field nextColor $AX $AZ)" 0
cmd "kill @e[type=minecraft:sheep]"; fmana $AX $AZ 0; cmd "data merge block $AX $Y $AZ {nextColor:1}"; w 2
drop_y "$Y.3" minecraft:white_wool $AX $AZ 1
step 10
same "9E3 white wool is not the next colour: it is destroyed and pays nothing" "$(items_of minecraft:white_wool)/$(mana $AX $AZ)" 0/0
cmd "kill @e[type=minecraft:item]"
drop_y "$Y.3" minecraft:orange_wool $AX $AZ 1
step 10
same "9E3 one orange wool is consumed for 1200" "$(items_of minecraft:orange_wool)/$(mana $AX $AZ)" 0/1200
thaw

echo "== 9E4: Dandelifeon steps Conway's Life every 10 ticks while powered and eats cells that reach its centre"
wipe; creative
put botania:dandelifeon $AX $AZ
same "9E4 the readout shows capacity 50000 and radius 12" "$(field cap $AX $AZ)/$(field radius $AX $AZ)" 50000/12
BX=$((AX + 7))
for dx in -1 0 1; do cmd "setblock $((BX + dx)) $Y $AZ botania:cell_block"; done
w 4
blinker(){ # the three cells at BX, AZ: H (a row), V (a column) or other
  local h v
  h=$(($(cell_is $((BX - 1)) $Y $AZ botania:cell_block) + $(cell_is $((BX + 1)) $Y $AZ botania:cell_block)))
  v=$(($(cell_is $BX $Y $((AZ - 1)) botania:cell_block) + $(cell_is $BX $Y $((AZ + 1)) botania:cell_block)))
  if [ "$h" = 2 ] && [ "$v" = 0 ]; then echo H; elif [ "$h" = 0 ] && [ "$v" = 2 ]; then echo V; else echo "other($h,$v)"; fi
}
frozen
step 40
same "9E4 unpowered, the blinker does not move in 40 ticks" "$(blinker)" H
cmd "setblock $((AX + 1)) $Y $AZ minecraft:redstone_block"
step 10; s1=$(blinker)
step 10; s2=$(blinker)
step 10; s3=$(blinker)
step 10; s4=$(blinker)
echo "  blinker after each 10 ticks: $s1 $s2 $s3 $s4"
vantage $((AX + 2)) $((Y + 9)) $((AZ + 5)) $((AX + 2)).5 $Y $AZ.5
frame s9-dandelifeon.png
home
if [ "$s1" != "$s2" ] && [ "$s1" = "$s3" ] && [ "$s2" = "$s4" ] && { [ "$s1" = H ] || [ "$s1" = V ]; } && { [ "$s2" = H ] || [ "$s2" = V ]; }; then
  ok "9E4 powered, the blinker flips between a row and a column once every 10 ticks"
else no "9E4 powered, the blinker flips between a row and a column once every 10 ticks" "$s1 $s2 $s3 $s4"; fi
thaw
wipe; creative
put botania:dandelifeon $AX $AZ
GX=$((AX - 9)); GZ=$((AZ - 9)) # a glider heading south-east for the centre
for c in "1 0" "2 1" "0 2" "1 2" "2 2"; do read -r gx gz <<< "$c"; cmd "setblock $((GX + gx)) $Y $((GZ + gz)) botania:cell_block"; done
w 4
frozen
cmd "setblock $AX $Y $((AZ + 1)) minecraft:redstone_block"
for _ in $(seq 1 14); do
  step 40
  [ "$(mana $AX $AZ)" != 0 ] && break
done
m=$(mana $AX $AZ)
if isnum "$m" && [ "$m" -gt 0 ] && [ $((m % 60)) = 0 ] && [ "$m" -le 50000 ]; then ok "9E4 a cell reaching the centre is eaten for 60 x its generation ($m mana)"; else no "9E4 a cell reaching the centre is eaten for 60 x its generation" "mana [$m], want a positive multiple of 60"; fi
step 40
same "9E4 the whole field dies after a meal (wipe)" "$(count_blocks '^botania:cell_block$' 0 $Y 0 40 $((Y + 2)) 40)" 0
thaw

echo "== 9E5: Rafflowsia eats a special flower every 40 ticks; the streak table and the repeat penalty"
wipe; creative
put botania:rafflowsia $AX $AZ
same "9E5 the readout shows capacity 638554 and range 5" "$(field cap $AX $AZ)/$(field range $AX $AZ)" 638554/5
frozen
EXP=(2000 4100 6300 8600) # STREAK 2000, 2100, 2200, 2300, each a different flower
i=0
for f in endoflame hydroangeas gourmaryllis thermalily; do
  put "botania:$f" $((AX + 2 + i)) $AZ
  step 45
  same "9E5 flower $((i + 1)) (${f}) is eaten: total ${EXP[$i]}, streak $i" "$(cell_is $((AX + 2 + i)) $Y $AZ botania:$f)/$(mana $AX $AZ)/$(field streakLength $AX $AZ)" "0/${EXP[$i]}/$i"
  i=$((i + 1))
done
check "9E5 the saved data lists what it ate" "$(block_nbt $AX $AZ lastFlowers)" "endoflame"
thaw
wipe; creative
put botania:rafflowsia $AX $AZ
frozen
put botania:endoflame $((AX + 2)) $AZ; step 45
same "9E5 the first flower gives 2000" "$(mana $AX $AZ)" 2000
put botania:endoflame $((AX + 2)) $AZ; step 45
same "9E5 the same flower again halves: 2000 / 2 more, and the streak stays 0" "$(mana $AX $AZ)/$(field streakLength $AX $AZ)" 3000/0
fmana $AX $AZ 638000
put botania:hydroangeas $((AX + 2)) $AZ; step 45
same "9E5 with under 2100 room left it eats nothing" "$(cell_is $((AX + 2)) $Y $AZ botania:hydroangeas)" 1
thaw

echo "== 9E6: Shulk Me Not takes a shulker's levitated enemy target for 75 000"
wipe; creative
night # zombies burn by day
put botania:shulk_me_not $AX $AZ
same "9E6 the readout shows capacity 75000 and range 8" "$(field cap $AX $AZ)/$(field range $AX $AZ)" 75000/8
cmd "summon minecraft:shulker $((AX + 2)).5 $Y $AZ.5 {PersistenceRequired:1b,Tags:[\"bt_sh\"]}"
cmd "summon minecraft:zombie $((AX + 5)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"bt_z\"],active_effects:[{id:\"minecraft:levitation\",duration:4000,amplifier:0}]}"
w 6
# the shulker takes the zombie that hurt it as its target (HurtByTargetGoal), the one writable way to give it a target
cmd "damage @e[type=minecraft:shulker,tag=bt_sh,limit=1] 1 minecraft:mob_attack by @e[type=minecraft:zombie,tag=bt_z,limit=1]"
step_until_gone "type=minecraft:zombie,tag=bt_z" 5 12 || true
same "9E6 the levitated zombie and the shulker are gone" "$(entity_count 'type=minecraft:zombie')/$(entity_count 'type=minecraft:shulker')" 0/0
same "9E6 and the flower holds 75000" "$(mana $AX $AZ)" 75000
wipe; creative
night
put botania:shulk_me_not $AX $AZ
cmd "summon minecraft:shulker $((AX + 2)).5 $Y $AZ.5 {PersistenceRequired:1b,Tags:[\"bt_sh\"]}"
cmd "summon minecraft:zombie $((AX + 5)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"bt_z\"]}"
w 6
cmd "damage @e[type=minecraft:shulker,tag=bt_sh,limit=1] 1 minecraft:mob_attack by @e[type=minecraft:zombie,tag=bt_z,limit=1]"
for _ in $(seq 1 20); do cmd "kill @e[type=minecraft:shulker_bullet]"; w 3; done # a bullet would give it levitation
same "9E6 control: a target with no levitation is left alone" "$(entity_count 'type=minecraft:zombie')/$(mana $AX $AZ)" 1/0

# ---- Functional flowers ---------------------------------------------------------------------------------------------------
echo "== 9F1: Bubbell grows a water-free sphere of fake air (range 12) for 4 mana a tick, and the water returns when it runs dry"
wipe; creative
cmd "fill $((AX - 13)) $Y $((AZ - 13)) $((AX + 13)) $((Y + 13)) $((AZ + 13)) minecraft:water"; w 8
put botania:bubbell $AX $AZ
same "9F1 the readout shows capacity 2000" "$(field cap $AX $AZ)" 2000
fmana $AX $AZ 2000
frozen
step 130
same "9F1 after 130 ticks the range has grown to 12" "$(field range $AX $AZ)" 12
same "9F1 water 3 blocks from the flower is fake air and water 13 away is still water" "$(cell_is $((AX + 3)) $((Y + 3)) $AZ botania:fake_air)/$(cell_is $((AX + 13)) $Y $AZ minecraft:water)" 1/1
n=$(count_blocks '^botania:fake_air$' $((AX - 13)) $Y $((AZ - 13)) $((AX + 13)) $((Y + 13)) $((AZ + 13)))
if isnum "$n" && [ "$n" -gt 1000 ]; then ok "9F1 the sphere holds $n fake air blocks"; else no "9F1 the sphere holds over 1000 fake air blocks" "$n"; fi
between "9F1 it has paid about 4 mana a tick (2000 -> ~1480)" "$(mana $AX $AZ)" 1440 1520
ptp "$AX.5" $Y "$((AZ + 8)).5"; w 6
c look-at "$AX.5" "$((Y + 3)).0" "$AZ.5" >/dev/null; w 10
frame s9-bubbell.png
step 40
same "9F1 the fake air stays while the flower has mana: water does not flow back in" "$(cell_is $((AX + 3)) $((Y + 3)) $AZ botania:fake_air)" 1
fmana $AX $AZ 0
thaw
cmd "gamerule random_tick_speed 300"
w 200
cmd "gamerule random_tick_speed 3"
left=$(count_blocks '^botania:fake_air$' $((AX - 13)) $Y $((AZ - 13)) $((AX + 13)) $((Y + 13)) $((AZ + 13)))
water=$(count_blocks '^minecraft:water$' $((AX - 13)) $Y $((AZ - 13)) $((AX + 13)) $((Y + 13)) $((AZ + 13)))
if isnum "$left" && isnum "$n" && [ "$left" -lt $((n / 20)) ] && [ "$water" -gt $((n / 2)) ]; then ok "9F1 with no mana the fake air returns to water ($n -> $left fake air, $water water)"; else no "9F1 with no mana the fake air returns to water" "fake air $n -> $left, water $water"; fi

echo "== 9F2: Exoflame keeps a furnace lit (+200 burn for 300) and adds half again to its cook speed"
wipe; creative
pool_at $AX $((AZ + 4)) 0
put botania:exoflame $AX $AZ
same "9F2 the readout shows capacity 300" "$(field cap $AX $AZ)" 300
FX=$((AX + 3)); CX=$((AX + 12))
cmd "setblock $FX $Y $AZ minecraft:furnace"; cmd "setblock $CX $Y $AZ minecraft:furnace"; w 3
cmd "item replace block $FX $Y $AZ container.0 with minecraft:raw_iron 8"
cmd "item replace block $CX $Y $AZ container.0 with minecraft:raw_iron 8"
ingots(){ test_count "items block $1 $Y $AZ container.2 minecraft:iron_ingot"; } # X: the furnace's output
w 20
same "9F2 with no mana the furnace stays unlit" "$(block_state $FX $Y $AZ | grep -c 'lit=true')" 0
fmana $AX $AZ 299
w 10
same "9F2 299 mana is not enough (the cost is 300): still unlit" "$(block_state $FX $Y $AZ | grep -c 'lit=true')" 0
frozen
cmd "item replace block $CX $Y $AZ container.1 with minecraft:coal 1"
bmana $AX $((AZ + 4)) 10000
step 150
same "9F2 with 300 mana it lights the furnace" "$(block_state $FX $Y $AZ | grep -c 'lit=true')" 1
same "9F2 and one 200-tick burn costs 300" "$((10000 + 299 - $(mana $AX $((AZ + 4))) - $(mana $AX $AZ)))" 300
same "9F2 it cooks faster: one ingot within 150 ticks here, none in the coal-fired furnace out of range" "$(ingots $FX)/$(ingots $CX)" 1/0
step 60
same "9F2 and the control furnace has its first ingot only after 200 ticks" "$(ingots $CX)" 1
thaw
wipe; creative
put botania:exoflame $AX $AZ
cmd "setblock $FX $Y $AZ minecraft:blast_furnace"; cmd "setblock $((AX - 3)) $Y $AZ minecraft:smoker"; w 3
cmd "item replace block $FX $Y $AZ container.0 with minecraft:raw_iron 8"
cmd "item replace block $((AX - 3)) $Y $AZ container.0 with minecraft:beef 8"
fmana $AX $AZ 300; w 10
fmana $AX $AZ 300; w 10
same "9F2 a blast furnace is lit too" "$(block_state $FX $Y $AZ | grep -c 'lit=true')" 1
same "9F2 and a smoker with food" "$(block_state $((AX - 3)) $Y $AZ | grep -c 'lit=true')" 1

echo "== 9F3: Fallen Kanade regenerates players and tamed pets, Hyacidus poisons, Medumone slows"
wipe; creative
cmd "difficulty easy"
put botania:fallen_kanade $AX $AZ
same "9F3 the readout shows capacity 900" "$(field cap $AX $AZ)" 900
fmana $AX $AZ 900
cmd "summon minecraft:wolf $((AX + 2)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b,Owner:[I;1,2,3,4],Tags:[\"bt_tame\"]}"
cmd "summon minecraft:wolf $((AX - 2)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"bt_wild\"]}"
cmd "summon minecraft:cow $AX.5 $Y $((AZ + 2)).5 {NoAI:1b,PersistenceRequired:1b}"
ptp "$((AX + 1)).5" $Y "$AZ.5"; w 3
frozen
step 6
same "9F3 the player and the tamed wolf regenerate" "$(with_effect type=minecraft:player regeneration)/$(with_effect 'type=minecraft:wolf,tag=bt_tame' regeneration)" 1/1
same "9F3 the wild wolf and the cow do not" "$(with_effect 'type=minecraft:wolf,tag=bt_wild' regeneration)/$(with_effect type=minecraft:cow regeneration)" 0/0
spent "9F3 two targets cost 120 each" 900 "$(mana $AX $AZ)" 240 240
thaw
wipe; creative
cmd "difficulty easy"
put botania:hyacidus $AX $AZ
same "9F3 Hyacidus: capacity 180" "$(field cap $AX $AZ)" 180
fmana $AX $AZ 180
cmd "summon minecraft:cow $((AX + 3)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b}"
cmd "summon minecraft:pig $((AX - 3)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b}"
ptp "$((AX + 1)).5" $Y "$AZ.5"; w 3
frozen
step 6
same "9F3 Hyacidus poisons the cow and the pig, not the player" "$(with_effect 'type=minecraft:cow' poison)/$(with_effect 'type=minecraft:pig' poison)/$(with_effect type=minecraft:player poison)" 1/1/0
spent "9F3 Hyacidus: 20 mana each" 180 "$(mana $AX $AZ)" 40 40
thaw
wipe; creative
cmd "difficulty easy"
put botania:medumone $AX $AZ
same "9F3 Medumone: capacity 4000" "$(field cap $AX $AZ)" 4000
fmana $AX $AZ 4000
cmd "summon minecraft:cow $((AX + 3)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b}"
cmd "summon minecraft:pig $((AX - 3)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b}"
frozen
step 3
same "9F3 Medumone gives the cow and the pig slowness 100" "$(entity_count 'type=minecraft:cow,nbt={active_effects:[{id:"minecraft:slowness",amplifier:100b}]}')/$(entity_count 'type=minecraft:pig,nbt={active_effects:[{id:"minecraft:slowness",amplifier:100b}]}')" 1/1
between "9F3 Medumone: 1 mana per entity a tick" "$((4000 - $(mana $AX $AZ)))" 2 12
thaw

echo "== 9F4: Labellia renames mobs and items around a named name tag for 500 mana"
wipe; creative
cmd "difficulty easy"
put botania:labellia $AX $AZ
same "9F4 the readout shows capacity 6000" "$(field cap $AX $AZ)" 6000
fmana $AX $AZ 6000
cmd "summon minecraft:cow $((AX + 2)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b}"
frozen
drop_y "$Y.3" minecraft:name_tag $AX $AZ 1
step 5
same "9F4 an unnamed name tag renames nothing and is not taken" "$(items_of minecraft:name_tag)/$(mana $AX $AZ)" 1/6000
cmd "kill @e[type=minecraft:item]"
drop_with "$Y.3" minecraft:name_tag '"minecraft:custom_name":"Botanist"' $AX $AZ
drop_y "$Y.3" minecraft:stick $((AX + 1)) $AZ 1
step 8
check "9F4 the cow is named Botanist" "$(data_value "entity @e[type=minecraft:cow,limit=1] CustomName")" "Botanist"
check "9F4 and so is the stick on the ground" "$(data_value "entity @e[type=minecraft:item,nbt={Item:{id:\"minecraft:stick\"}},limit=1] Item.components")" "Botanist"
same "9F4 the name tag is consumed" "$(items_of minecraft:name_tag)" 0
between "9F4 and the rename cost 500 (once, or per entity: two here)" "$((6000 - $(mana $AX $AZ)))" 500 1000
thaw

echo "== 9F5: Pollidisiac feeds animals by mode (adults, babies, all)"
wipe; creative
cmd "difficulty easy"
put botania:pollidisiac $AX $AZ
same "9F5 the readout shows capacity 120" "$(field cap $AX $AZ)" 120
wand_function
MODES=""; CLASSES=""
for round in 1 2 3; do
  cmd "kill @e[type=!minecraft:player]"; w 25 # a dying animal is still fed
  cmd "kill @e[type=minecraft:item]"; w 2
  mode=$(field mode $AX $AZ)
  fmana $AX $AZ 120
  cmd "summon minecraft:cow $((AX + 2)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"bt_ad\"]}"
  cmd "summon minecraft:cow $((AX - 2)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b,Age:-23960,Tags:[\"bt_ba\"]}"
  drop_y "$Y.3" minecraft:wheat $((AX + 2)) $AZ 1
  drop_y "$Y.3" minecraft:wheat $((AX - 2)) $AZ 1
  w 80 # a baby is offered food when its age is a multiple of 100
  love=$(data_value "entity @e[type=minecraft:cow,tag=bt_ad,limit=1] InLove")
  age=$(data_value "entity @e[type=minecraft:cow,tag=bt_ba,limit=1] Age")
  a=0; b=0
  isnum "$love" && [ "$love" -gt 0 ] && a=1
  isnum "$age" && [ "$age" -gt -23000 ] && b=1
  echo "  round $round, mode [$mode]: adult in love $love, baby age $age"
  MODES="$MODES $mode"; CLASSES="$CLASSES $a$b"
  click_flower $AX $AZ sneak
done
same "9F5 three modes by the wand: adults only, babies only, both" "$(echo "$CLASSES" | tr ' ' '\n' | sort | tr '\n' ' ')" " 01 10 11 "
same "9F5 and the readout names three different modes" "$(echo "$MODES" | tr ' ' '\n' | sort -u | grep -c .)" 3
cmd "kill @e[type=!minecraft:player]"; cmd "kill @e[type=minecraft:item]"; w 2
fmana $AX $AZ 120
cmd "summon minecraft:mooshroom $((AX + 2)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b,Type:\"brown\"}"
drop_y "$Y.3" minecraft:dandelion $((AX + 2)) $AZ 1
w 40
nocheck "9F5 a brown mooshroom fed a small flower has a stew effect" "$(data_value "entity @e[type=minecraft:mooshroom,limit=1] stew_effects")" "absent"
unset MODES CLASSES

echo "== 9F6: Rannuncarpus places block items on ground that matches the block under it"
wipe; creative
cmd "fill 0 $((Y - 1)) 0 40 $((Y - 1)) 40 minecraft:stone"
cmd "setblock $AX $((Y - 1)) $AZ minecraft:dirt"; cmd "setblock $((AX + 7)) $((Y - 1)) $AZ minecraft:dirt"
put botania:rannuncarpus $AX $AZ
same "9F6 the readout shows capacity 20, stateSensitive off" "$(field cap $AX $AZ)/$(field stateSensitive $AX $AZ)" 20/false
cobbles(){ count_blocks '^minecraft:cobblestone$' 0 $Y 0 40 $((Y + 2)) 40; }
fmana $AX $AZ 20
drop_y "$Y.3" minecraft:cobblestone $AX $AZ 1
w 120 # an item is only taken once it is 60 ticks old
same "9F6 with mana the range is 8: the dirt 7 away gets the block on top" "$(cell_is $((AX + 7)) $Y $AZ minecraft:cobblestone)/$(cobbles)" 1/1
cmd "setblock $((AX + 7)) $Y $AZ minecraft:air"; fmana $AX $AZ 0
drop_y "$Y.3" minecraft:cobblestone $AX $AZ 1
w 120
same "9F6 with no mana the range is 6: nothing is placed and the item is kept" "$(cobbles)/$(items_of minecraft:cobblestone)" 0/1
cmd "kill @e[type=minecraft:item]"
cmd "setblock $((AX + 3)) $((Y - 1)) $AZ minecraft:coarse_dirt"; cmd "setblock $((AX + 5)) $((Y - 1)) $AZ minecraft:air"
fmana $AX $AZ 20
drop_y "$Y.3" minecraft:cobblestone $AX $AZ 3
w 150
same "9F6 only ground that is the same block takes one (dirt does; coarse dirt and air do not)" "$(cell_is $((AX + 7)) $Y $AZ minecraft:cobblestone)/$(cell_is $((AX + 3)) $Y $AZ minecraft:cobblestone)/$(cell_is $((AX + 5)) $Y $AZ minecraft:cobblestone)" 1/0/0
wand_function
click_flower $AX $AZ sneak
same "9F6 the wand toggles stateSensitive on" "$(field stateSensitive $AX $AZ)" true
click_flower $AX $AZ sneak
same "9F6 and off again" "$(field stateSensitive $AX $AZ)" false

echo "== 9F7: Spectranthemum teleports items to its bind for 2 * count * sqrt(distance)"
wipe; creative
put botania:spectranthemum $AX $AZ
same "9F7 the readout shows capacity 5000" "$(field cap $AX $AZ)" 5000
put minecraft:stone $((AX + 9)) $AZ
wand_hand
bind_flower $AX $AZ $((AX + 9)) $AZ
check "9F7 the wand bound it to the block 9 away" "$(field bind $AX $AZ)$(field binding $AX $AZ)" "$((AX + 9)),$Y,$AZ"
fmana $AX $AZ 5000
cmd "kill @e[type=minecraft:item]"
drop_y "$Y.3" minecraft:stick $AX $AZ 1
w 90 # an item is only taken once it is 60 ticks old
read -r ix iy _ <<< "$(entity_pos "type=minecraft:item,limit=1")"
float_between "9F7 the stick lands on the bind (x)" "${ix:-}" "$((AX + 9)).2" "$((AX + 9)).8"
float_between "9F7 and (y)" "${iy:-}" "$((Y + 1)).0" "$((Y + 2)).2"
between "9F7 it cost 2 * count * distance = 18" "$((5000 - $(mana $AX $AZ)))" 17 19
cmd "kill @e[type=minecraft:item]"; fmana $AX $AZ 1
drop_y "$Y.3" minecraft:stick $AX $AZ 1
w 90
same "9F7 with too little mana the item stays" "$(items_of minecraft:stick)" 1
read -r ix _ _ <<< "$(entity_pos "type=minecraft:item,limit=1")"
float_between "9F7 and stays where it was (x)" "${ix:-}" "$AX.2" "$AX.8"

echo "== 9F8: Tangleberrie pulls living non-players in, Jiyuulia pushes them away"
wipe; creative
cmd "difficulty easy"
dist(){ python3 -c 'import math, sys; a = list(map(float, sys.argv[1:4])); b = list(map(float, " ".join(sys.argv[4:]).split())); print(f"{math.dist(a, b):.2f}")' "$@" 2>/dev/null; } # X Y Z X Y Z
fpos="$AX.5 $Y $AZ.5"
put botania:tangleberrie $AX $AZ
same "9F8 Tangleberrie: capacity 20, range 7" "$(field cap $AX $AZ)/$(field range $AX $AZ)" 20/7
fmana $AX $AZ 20
cmd "summon minecraft:cow $((AX + 6)).9 $Y $AZ.5 {PersistenceRequired:1b,attributes:[{id:\"minecraft:movement_speed\",base:0.0d}],Tags:[\"bt_far\"]}"
cmd "summon minecraft:cow $((AX + 3)).5 $Y $AZ.5 {PersistenceRequired:1b,attributes:[{id:\"minecraft:movement_speed\",base:0.0d}],Tags:[\"bt_near\"]}"
frozen
step 40
read -r fx fy fz <<< "$(entity_pos "type=minecraft:cow,tag=bt_far,limit=1")"
read -r nx ny nz <<< "$(entity_pos "type=minecraft:cow,tag=bt_near,limit=1")"
float_between "9F8 a cow 6.4 away is pulled in to the max distance 6 (distance)" "$(dist "${fx:-0}" "${fy:-0}" "${fz:-0}" "$fpos")" 4.5 6.15
float_between "9F8 a cow inside the max distance is left alone (distance)" "$(dist "${nx:-0}" "${ny:-0}" "${nz:-0}" "$fpos")" 2.9 3.1
between "9F8 about 1 mana per 4 ticks while it moves things" "$((20 - $(mana $AX $AZ)))" 9 12
thaw
wipe; creative
cmd "difficulty easy"
put botania:jiyuulia $AX $AZ
same "9F8 Jiyuulia: range 8" "$(field range $AX $AZ)" 8
fmana $AX $AZ "$(field cap $AX $AZ)"
cmd "summon minecraft:cow $((AX + 3)).5 $Y $AZ.5 {PersistenceRequired:1b,attributes:[{id:\"minecraft:movement_speed\",base:0.0d}],Tags:[\"bt_push\"]}"
cmd "summon minecraft:cow $((AX + 11)).5 $Y $AZ.5 {PersistenceRequired:1b,attributes:[{id:\"minecraft:movement_speed\",base:0.0d}],Tags:[\"bt_out\"]}"
ptp "$((AX - 2)).5" $Y "$AZ.5"; w 3
frozen
step 30
read -r px py pz <<< "$(entity_pos "type=minecraft:cow,tag=bt_push,limit=1")"
read -r ox oy oz <<< "$(entity_pos "type=minecraft:cow,tag=bt_out,limit=1")"
float_between "9F8 a cow 3 away is pushed away (distance)" "$(dist "${px:-0}" "${py:-0}" "${pz:-0}" "$fpos")" 4.5 40
float_between "9F8 a cow outside the range 8 is not (distance)" "$(dist "${ox:-0}" "${oy:-0}" "${oz:-0}" "$fpos")" 10.9 11.1
read -r mx _ _ <<< "$(entity_pos "type=minecraft:player,limit=1")"
float_between "9F8 the player is exempt (x)" "${mx:-}" "$((AX - 2)).3" "$((AX - 2)).7"
thaw

echo "== 9F9: Dreadthorn hurts adult animals for 30 mana a hit, as the Bellethorn hurts monsters"
wipe; creative
night # the control zombie burns by day
put botania:dreadthorn $AX $AZ
fmana $AX $AZ "$(field cap $AX $AZ)"
m0=$(mana $AX $AZ)
cmd "summon minecraft:cow $((AX + 2)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"bt_ad\"]}"
cmd "summon minecraft:cow $((AX - 2)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b,Age:-24000,Tags:[\"bt_ba\"]}"
cmd "summon minecraft:zombie $AX.5 $Y $((AZ + 2)).5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"bt_zo\"]}"
frozen
step 8
h=$(hp "type=minecraft:cow,tag=bt_ad")
if python3 -c 'import sys; sys.exit(0 if float(sys.argv[1]) < 10.0 else 1)' "${h:-10}" 2>/dev/null; then ok "9F9 the adult cow is hurt (health $h)"; else no "9F9 the adult cow is hurt" "health [$h]"; fi
same "9F9 the baby cow and the zombie are not" "$(hp 'type=minecraft:cow,tag=bt_ba')/$(hp 'type=minecraft:zombie,tag=bt_zo')" "10.0/20.0"
n=$(python3 -c 'import sys; print(round((10.0 - float(sys.argv[1])) / 4))' "${h:-10}" 2>/dev/null)
same "9F9 each hit cost 30 mana" "$((m0 - $(mana $AX $AZ)))" "$((30 * ${n:-0}))"
thaw

echo "== 9F10, 9X7: Bergamute mutes sounds near it on the client; redstone disables it; vibrations are not occluded (engine-blocked)"
wipe; creative
put botania:bergamute $AX $AZ
check "9F10 the readout answers" "$(info $AX $AZ)" "Bergamute"
ptp "$((AX + 4)).5" $Y "$((AZ + 6)).5"; w 4
mute(){ # X Z: how many times the client hears an orb pickup played at X Y Z
  local b a
  b=$(heard_count minecraft:entity.experience_orb.pickup)
  cmd "playsound minecraft:entity.experience_orb.pickup master @s $1 $Y.5 $2 1 1"; w 6
  a=$(heard_count minecraft:entity.experience_orb.pickup)
  if isnum "$b" && isnum "$a"; then echo $((a - b)); else echo "heard [$b] -> [$a]"; fi
}
near=$(mute $((AX + 1)).5 $AZ.5); far=$(mute $((AX + 9)).5 $AZ.5)
echo "  heard near the Bergamute: $near, 8 blocks beyond its range: $far"
if [ "$far" = 1 ] && [ "$near" = 0 ]; then
  ok "9F10 a sound within 4 blocks of the Bergamute is not heard, one far from it is"
  set_at minecraft:redstone_block $((AX + 1)) $AZ; w 5
  same "9F10 a redstone-powered Bergamute does not mute" "$(mute $((AX + 1)).5 $AZ.5)" 1
  set_at minecraft:air $((AX + 1)) $AZ
else
  skip "9F10 muting is not observable through the heard-sound count (near $near, far $far): the volume is scaled, not cancelled"
fi
set_at minecraft:sculk_sensor $((AX + 3)) $AZ
cmd "summon minecraft:snowball $((AX + 5)).5 $((Y + 3)) $AZ.5"; w 8
check "9X7 a vibration still reaches a sensor beside the Bergamute (no occlusion, G2)" "$(block_state $((AX + 3)) $Y $AZ)" "sculk_sensor_phase=\(active\|cooldown\)"
shot s9-bergamute.png
skip "9F10 the muted volume and the short sparkle are not observable here: traced by tests/results/probe-s9-bergamute-*.log"

echo "== 9F11: Manastar reads rising and falling neighbour pool mana"
wipe; creative
put botania:manastar $AX $AZ
pool_at $((AX + 1)) $AZ 1000
frozen
step 130
same "9F11 pool mana unchanged for 60+ ticks: state 0 (none)" "$(field state $AX $AZ)" 0
bmana $((AX + 1)) $AZ 5000
step 1 # the state holds only until the next 60-tick sample
check "9F11 pool mana up: increasing" "$(field state $AX $AZ)" "^\(increasing\|2\)$"
ptp "$AX.5" $Y "$((AZ + 3)).5"; thaw
for m in 6000 7000 8000 9000; do bmana $((AX + 1)) $AZ $m; w 4; done
shot s9-manastar-up.png
frozen
step 70
bmana $((AX + 1)) $AZ 100
step 1
check "9F11 pool mana down: decreasing" "$(field state $AX $AZ)" "^\(decreasing\|1\)$"
thaw
for m in 80 60 40 20; do bmana $((AX + 1)) $AZ $m; w 4; done
shot s9-manastar-down.png
skip "9F11 visual: red and blue wisps (tests/results/s9-manastar-up.png, s9-manastar-down.png)"

echo "== 9F12: Solegnolia registers and answers the magnet query (no reader until Slice 13)"
wipe; creative
put botania:solegnolia $AX $AZ
same "9F12 the readout shows capacity 1 and range 5" "$(field cap $AX $AZ)/$(field range $AX $AZ)" 1/5
set_at minecraft:redstone_block $((AX + 1)) $AZ
same "9F12 a powered Solegnolia reads redstone 15" "$(field redstone $AX $AZ)" 15

# ---- Mob flowers ----------------------------------------------------------------------------------------------------------
echo "== 9M1, 9X3: Heisei Dream turns monsters on each other for 100 mana each"
wipe; creative
night
zoms(){ # N: of the two zombies, how many are still at full health
  entity_count "type=minecraft:zombie,nbt={Health:20.0f}"
}
cmd "summon minecraft:zombie $((AX + 2)).5 $Y $AZ.5 {PersistenceRequired:1b,Tags:[\"bt_hz\"]}"
cmd "summon minecraft:zombie $((AX - 2)).5 $Y $AZ.5 {PersistenceRequired:1b,Tags:[\"bt_hz\"]}"
w 100
same "9M1 control: with no flower two zombies two blocks apart leave each other alone" "$(zoms)" 2
cmd "kill @e[type=!minecraft:player]"; w 2
put botania:heisei_dream $AX $((AZ + 3))
fmana $AX $((AZ + 3)) 1000
cmd "summon minecraft:zombie $((AX + 2)).5 $Y $AZ.5 {PersistenceRequired:1b,Tags:[\"bt_hz\"]}"
cmd "summon minecraft:zombie $((AX - 2)).5 $Y $AZ.5 {PersistenceRequired:1b,Tags:[\"bt_hz\"]}"
w 160
if [ "$(zoms)" != 2 ]; then ok "9M1 with the flower they fight each other (a zombie is hurt or dead)"; else no "9M1 with the flower they fight each other" "both zombies are at full health"; fi
between "9M1 it spent 100 per mob at least once" "$((1000 - $(mana $AX $((AZ + 3)))))" 100 1000
skip "9X3 the hurt-by-target ignore list is not edited (D3): not observable"

echo "== 9M2, 9X6: Tigerseye pacifies creepers (avoid, no player target) for 70 mana; it cannot reset a swell"
wipe; creative
night
CREEPER='{PersistenceRequired:1b,Tags:["bt_cr"]}'
creeper_at_player(){ # the player 8 south of the flower's cell, a creeper 4 north of it
  survival
  ptp "$AX.5" $Y "$((AZ + 8)).5"; w 4
  cmd "summon minecraft:creeper $AX.5 $Y $((AZ - 4)).5 $CREEPER"
}
creepers(){ entity_count 'type=minecraft:creeper,tag=bt_cr'; }
creeper_at_player
for _ in $(seq 1 15); do
  w 20
  [ "$(creepers)" = 0 ] && break
done
same "9M2 control: with no flower a creeper reaches the player and blows up" "$(creepers)" 0
float_between "9M2 control: and the blast hurts them (health)" "$(data_value "entity @s Health")" 0 19.5
creative
cmd "kill @e[type=!minecraft:player]"; cmd "effect give @s minecraft:instant_health 1 4"; w 30
wipe; creative; night
put botania:tigerseye $AX $AZ
same "9M2 the readout shows capacity 1000 and range 10" "$(field cap $AX $AZ)/$(field range $AX $AZ)" 1000/10
creeper_at_player
w 280
same "9M2 with no mana the flower still clears its target: no blast, and no mark" "$(creepers)/$(data_value "entity @s Health")/$(entity_count "type=minecraft:creeper,$(mob_mark botania:pacified)")" 1/20.0/0
creative
cmd "kill @e[type=!minecraft:player]"; w 30
fmana $AX $AZ 1000
creeper_at_player
w 20
same "9M2 a creeper in the box is marked botania:pacified and costs 70" "$(entity_count "type=minecraft:creeper,$(mob_mark botania:pacified)")/$((1000 - $(mana $AX $AZ)))" 1/70
w 280
same "9M2 it never reaches the player: it is still there and the player is unhurt" "$(entity_count 'type=minecraft:creeper,tag=bt_cr')/$(data_value "entity @s Health")" 1/20.0
creative
cmd "kill @e[type=!minecraft:player]"; w 2
fmana $AX $AZ 1000
cmd "summon minecraft:creeper $((AX + 9)).5 $Y $((AZ + 2)).5 {PersistenceRequired:1b,ignited:1b,Fuse:30,Tags:[\"bt_cr\"]}"
cmd "setblock $((AX + 9)) $Y $((AZ + 3)) minecraft:dirt"
w 60
same "9X6 a lit fuse is not reset (G1): the creeper still explodes and takes the dirt beside it" "$(entity_count 'type=minecraft:creeper,tag=bt_cr')/$(cell_is $((AX + 9)) $Y $((AZ + 3)) minecraft:dirt)" 0/0

echo "== 9M3, 9X8: Vinculotus redirects an enderman's teleport to a flower for 50 mana, charged on its next tick"
wipe; creative
cmd "difficulty easy"
VX=$((AX + 6))
put botania:vinculotus $VX $AZ
same "9M3 the readout shows capacity 500 and range 64" "$(field cap $VX $AZ)/$(field range $VX $AZ)" 500/64
fmana $VX $AZ 500
cmd "summon minecraft:enderman $((AX - 12)).5 $Y $AZ.5 {PersistenceRequired:1b,Tags:[\"bt_en\"]}"
w 4
for _ in $(seq 1 12); do
  cmd "damage @e[type=minecraft:enderman,tag=bt_en,limit=1] 1 minecraft:generic"; w 8
  [ "$(mana $VX $AZ)" != 500 ] && break
done
w 6
read -r ex ey ez <<< "$(entity_pos "type=minecraft:enderman,tag=bt_en,limit=1")"
float_between "9M3 the enderman lands within about 2 blocks of the flower" "$(dist "${ex:-0}" "${ey:-0}" "${ez:-0}" "$VX.5 $((Y + 1)).5 $AZ.5" 2>/dev/null || echo 99)" 0 2.6
spent=$((500 - $(mana $VX $AZ)))
if isnum "$spent" && [ "$spent" -ge 50 ] && [ $((spent % 50)) = 0 ]; then ok "9X8 the 50 mana a teleport is charged by the flower's next tick ($spent in all)"; else no "9X8 the 50 mana a teleport is charged by the flower's next tick" "spent [$spent]"; fi
cmd "kill @e[type=!minecraft:player]"; w 2
fmana $VX $AZ 50
cmd "summon minecraft:enderman $((AX - 12)).5 $Y $AZ.5 {PersistenceRequired:1b,Tags:[\"bt_en\"]}"
w 4
for _ in $(seq 1 12); do cmd "damage @e[type=minecraft:enderman,tag=bt_en,limit=1] 1 minecraft:generic"; w 8; done
same "9M3 a flower with 50 mana (not over 50) is ignored" "$(mana $VX $AZ)" 50

# ---- The Orechid family ---------------------------------------------------------------------------------------------------
echo "== 9O1: Orechid turns stone and deepslate into ores with the jar weights, every 100 ticks for 17 500"
wipe; creative
cmd "fill $((AX - 5)) $Y $((AZ - 5)) $((AX + 5)) $((Y + 2)) $((AZ + 5)) minecraft:stone"
cmd "fill $((AX - 5)) $Y $((AZ - 5)) $((AX + 5)) $((Y + 2)) $((AZ - 1)) minecraft:deepslate"
pool_at $AX $((AZ + 4)) 1000000
put botania:orechid $AX $AZ
same "9O1 the readout shows capacity 17500 and range 5" "$(field cap $AX $AZ)/$(field range $AX $AZ)" 17500/5
ORES='^minecraft:(deepslate_)?(coal|iron|redstone|copper|gold|emerald|lapis|diamond)_ore$'
ores(){ count_blocks "$ORES" $((AX - 5)) $Y $((AZ - 5)) $((AX + 5)) $((Y + 2)) $((AZ + 5)); }
set_at minecraft:redstone_block $((AX + 1)) $AZ
before=$(heard_count botania:orechid)
w 220
same "9O1 powered by redstone: no ore in 220 ticks" "$(ores)" 0
set_at minecraft:air $((AX + 1)) $AZ
frozen
step 3000
thaw
total=$(ores)
between "9O1 one ore every 100 ticks: about 30 in 3000" "$total" 28 31
coal=$(count_blocks '^minecraft:coal_ore$' $((AX - 5)) $Y $((AZ - 5)) $((AX + 5)) $((Y + 2)) $((AZ + 5)))
dcoal=$(count_blocks '^minecraft:deepslate_.*_ore$' $((AX - 5)) $Y $((AZ - 5)) $((AX + 5)) $((Y + 2)) $((AZ + 5)))
stoneores=$(count_blocks '^minecraft:(coal|iron|redstone|copper|gold|emerald|lapis|diamond)_ore$' $((AX - 5)) $Y $((AZ - 5)) $((AX + 5)) $((Y + 2)) $((AZ + 5)))
echo "  of $total ores: $stoneores stone ores, $coal of them coal, $dcoal deepslate ores"
if isnum "$dcoal" && isnum "$stoneores" && [ "$dcoal" -gt 0 ] && [ "$stoneores" -gt 0 ]; then ok "9O1 both stone and deepslate ores appear, each from its own block"; else no "9O1 both stone and deepslate ores appear" "stone $stoneores, deepslate $dcoal"; fi
if isnum "$coal" && isnum "$stoneores" && [ "$stoneores" -ge 8 ] && [ $((coal * 100)) -ge $((stoneores * 15)) ] && [ $((coal * 100)) -le $((stoneores * 95)) ]; then ok "9O1 coal is the commonest stone ore ($coal of $stoneores; weight 67415 of 117288)"; else no "9O1 coal is the commonest stone ore" "$coal of $stoneores"; fi
spent "9O1 each ore cost 17500 (30 ores = 525000, the flower holds one buffer)" 1000000 "$(mana $AX $((AZ + 4)))" 490000 560000
grew "9O1 the ores play botania:orechid" "$before" "$(heard_count botania:orechid)" 1 40

echo "== 9O2: Orechid Ignem works only in an ultrawarm dimension, from netherrack to nether ores"
wipe; creative
cmd "fill $((AX - 5)) $Y $((AZ - 5)) $((AX + 5)) $((Y + 2)) $((AZ + 5)) minecraft:netherrack"
pool_at $AX $((AZ + 4)) 1000000
put botania:orechid_ignem $AX $AZ
same "9O2 the readout shows capacity 20000" "$(field cap $AX $AZ)" 20000
NORES='^minecraft:(nether_quartz|nether_gold)_ore$|^minecraft:ancient_debris$'
nores(){ count_blocks "$NORES" $((AX - 5)) $Y $((AZ - 5)) $((AX + 5)) $((Y + 2)) $((AZ + 5)); }
w 320
same "9O2 in the Overworld nothing happens in 320 ticks, and no mana is spent" "$(nores)/$(($(mana $AX $AZ) + $(mana $AX $((AZ + 4)))))" 0/1000000
cmd "execute in minecraft:the_nether run tp @s 20 $((Y + 1)) 32"; w 60
ingame_platform -2 -2 44 44 $AX $((AZ + 12))
cmd "fill $((AX - 6)) $((Y - 4)) $((AZ - 6)) $((AX + 6)) $((Y - 2)) $((AZ + 6)) minecraft:dirt" # in the flower's range, outside the counted box
cmd "fill $((AX - 5)) $Y $((AZ - 5)) $((AX + 5)) $((Y + 2)) $((AZ + 5)) minecraft:netherrack"
pool_at $AX $((AZ + 4)) 1000000
put botania:orechid_ignem $AX $AZ
frozen
step 1200
thaw
n=$(nores)
between "9O2 in the Nether one ore every 100 ticks: about 12 in 1200" "$n" 11 13
q=$(count_blocks '^minecraft:nether_quartz_ore$' $((AX - 5)) $Y $((AZ - 5)) $((AX + 5)) $((Y + 2)) $((AZ + 5)))
if isnum "$q" && [ "$q" -ge 6 ]; then ok "9O2 nether quartz is the commonest (weight 19600 of 23383): $q of $n"; else no "9O2 nether quartz is the commonest" "$q of $n"; fi
cmd "execute in minecraft:overworld run tp @s $AX.5 $((Y + 1)) $((AZ + 12)).5"; w 60

echo "== 9O3: Marimorphosis makes metamorphic stone, 11 times likelier for the flower's own biome"
wipe; creative
cmd "fillbiome $((AX - 8)) $((Y - 4)) $((AZ - 8)) $((AX + 8)) $((Y + 8)) $((AZ + 8)) minecraft:forest"; w 10
cmd "fill $((AX - 8)) $Y $((AZ - 8)) $((AX + 8)) $((Y + 4)) $((AZ + 8)) minecraft:stone"
pool_at $AX $((AZ + 4)) 1000000
put botania:marimorphosis $AX $AZ
same "9O3 the readout shows capacity 1000 and range 8" "$(field cap $AX $AZ)/$(field range $AX $AZ)" 1000/8
meta(){ count_blocks "$1" $((AX - 8)) $Y $((AZ - 8)) $((AX + 8)) $((Y + 4)) $((AZ + 8)); } # REGEX
frozen
step 150
thaw
all=$(meta '^botania:metamorphic_[a-z]+_stone$')
forest=$(meta '^botania:metamorphic_forest_stone$')
if isnum "$all" && [ "$all" -ge 40 ]; then ok "9O3 about one stone every 2 ticks became metamorphic ($all in 150 ticks)"; else no "9O3 about one stone every 2 ticks became metamorphic" "$all"; fi
if isnum "$forest" && isnum "$all" && [ "$all" -gt 0 ] && [ $((forest * 100)) -ge $((all * 40)) ] && [ $((forest * 100)) -le $((all * 80)) ]; then ok "9O3 in a forest the forest stone is about 11/18 of them ($forest of $all)"; else no "9O3 in a forest the forest stone is about 11/18 of them" "$forest of $all"; fi
wipe; creative
cmd "fillbiome $((AX - 8)) $((Y - 4)) $((AZ - 8)) $((AX + 8)) $((Y + 8)) $((AZ + 8)) minecraft:plains"; w 10
cmd "fill $((AX - 8)) $Y $((AZ - 8)) $((AX + 8)) $((Y + 4)) $((AZ + 8)) minecraft:stone"
pool_at $AX $((AZ + 4)) 1000000
put botania:marimorphosis $AX $AZ
frozen
step 150
thaw
all=$(meta '^botania:metamorphic_[a-z]+_stone$')
plains=$(meta '^botania:metamorphic_plains_stone$')
forest=$(meta '^botania:metamorphic_forest_stone$')
if isnum "$plains" && isnum "$all" && [ "$all" -gt 0 ] && [ $((plains * 100)) -ge $((all * 40)) ] && [ $((forest * 100)) -le $((all * 25)) ]; then ok "9O3 in plains it is the plains stone instead ($plains of $all, forest $forest)"; else no "9O3 in plains it is the plains stone instead" "plains $plains, forest $forest of $all"; fi

# ---- The Loonium ----------------------------------------------------------------------------------------------------------
echo "== 9N1: Loonium loads its configs and, away from any structure, spawns from botania:default (the structure case is phase 3)"
same "9N1 30 loonium configs ship" "$(find data/botania/loonium_config -name '*.json' | wc -l)" 30
nocheck "9N1 every loonium config loads" "$(grep -F '[botania] loonium' "$GAMELOG")" "loonium"
LOON=$(mob_mark botania:loonium_drop)
wipe; creative
put botania:loonium $AX $AZ
same "9N1 the readout shows capacity 35000" "$(field cap $AX $AZ)" 35000
fmana $AX $AZ 35000
w 220
same "9N1 in peace it spawns nothing and keeps its mana" "$(entity_count "$LOON")/$(mana $AX $AZ)" 0/35000
same "9N1 with no structure under it detects none and rolls the default table" "$(field detectedStructure $AX $AZ)/$(field lootTable $AX $AZ)" none/botania:loonium/default
night
w 140
same "9N1 away from any structure it spawns one mob from botania:default" "$(entity_count "$LOON")/$(mana $AX $AZ)" 1/0
cmd "kill @e[type=!minecraft:player]"; w 2

# ---- Variants -------------------------------------------------------------------------------------------------------------
echo "== 9V1: the ten Petites work with their smaller ranges, and their shrinking recipes"
wipe; creative
for p in agricarnation:2 bellethorn:1 clayconia:2 hopperhock:1 jiyuulia:3 marimorphosis:2 rannuncarpus:2 solegnolia:1 tangleberrie:3; do
  id=${p%%:*}; want=${p#*:}
  set_at "botania:${id}_chibi" $AX $AZ
  same "9V1 ${id}_chibi has range $want" "$(field range $AX $AZ)" "$want"
done
air_at $AX $AZ
wipe; creative
for p in "${PETITES[@]}"; do infuse 9V1 $ALC "botania:${p%_chibi}" "botania:$p" 1 2500; done
wipe; creative
cmd "fill $((AX - 13)) $Y $((AZ - 13)) $((AX + 13)) $((Y + 13)) $((AZ + 13)) minecraft:water"; w 8
put botania:bubbell_chibi $AX $AZ
fmana $AX $AZ 2000
frozen
step 130
same "9V1 bubbell_chibi grows to range 6 only" "$(field range $AX $AZ)" 6
same "9V1 water 3 away is fake air, water 8 away is still water" "$(cell_is $((AX + 3)) $((Y + 3)) $AZ botania:fake_air)/$(cell_is $((AX + 8)) $Y $AZ minecraft:water)" 1/1
thaw
wipe; creative
put botania:hopperhock_chibi $AX $AZ
cmd "setblock $AX $Y $((AZ - 1)) minecraft:chest"
chest_has(){ test_count "items block $AX $Y $((AZ - 1)) container.* $1"; } # ITEM
drop_at minecraft:apple $AX $AZ 1; drop_at minecraft:stick $AX $AZ 3
w 90
same "9V1 hopperhock_chibi with no mana: range 1 takes the item 1 away and not the one 3 away" "$(chest_has minecraft:apple)/$(chest_has minecraft:stick)" 1/0
pool_at $AX $((AZ + 4)) 1000
air_at $AX $AZ; put botania:hopperhock_chibi $AX $AZ
drop_at minecraft:bone $AX $AZ 2; drop_at minecraft:dirt $AX $AZ 4
w 90
same "9V1 with mana its range is 2: the item 2 away is taken, 4 away is not" "$(chest_has minecraft:bone)/$(chest_has minecraft:dirt)" 1/0
wipe; creative
cmd "difficulty easy"
put botania:tangleberrie_chibi $AX $AZ
fmana $AX $AZ 20
cmd "summon minecraft:cow $((AX + 2)).9 $Y $AZ.5 {PersistenceRequired:1b,attributes:[{id:\"minecraft:movement_speed\",base:0.0d}],Tags:[\"bt_in\"]}"
cmd "summon minecraft:cow $((AX + 3)).9 $Y $AZ.5 {PersistenceRequired:1b,attributes:[{id:\"minecraft:movement_speed\",base:0.0d}],Tags:[\"bt_out\"]}"
frozen
step 40
read -r px py pz <<< "$(entity_pos "type=minecraft:cow,tag=bt_in,limit=1")"
read -r ox oy oz <<< "$(entity_pos "type=minecraft:cow,tag=bt_out,limit=1")"
float_between "9V1 tangleberrie_chibi (range 3, max distance 2) pulls a cow 2.4 away in to 2 (distance)" "$(dist "${px:-0}" "${py:-0}" "${pz:-0}" "$fpos")" 1.2 2.15
float_between "9V1 and leaves a cow 3.4 away alone (distance)" "$(dist "${ox:-0}" "${oy:-0}" "${oz:-0}" "$fpos")" 3.3 3.5
thaw
wipe; creative
cmd "difficulty easy"
put botania:jiyuulia_chibi $AX $AZ
fmana $AX $AZ "$(field cap $AX $AZ)"
cmd "summon minecraft:cow $((AX + 2)).5 $Y $AZ.5 {PersistenceRequired:1b,attributes:[{id:\"minecraft:movement_speed\",base:0.0d}],Tags:[\"bt_in\"]}"
cmd "summon minecraft:cow $((AX + 5)).5 $Y $AZ.5 {PersistenceRequired:1b,attributes:[{id:\"minecraft:movement_speed\",base:0.0d}],Tags:[\"bt_out\"]}"
frozen
step 30
read -r px py pz <<< "$(entity_pos "type=minecraft:cow,tag=bt_in,limit=1")"
read -r ox oy oz <<< "$(entity_pos "type=minecraft:cow,tag=bt_out,limit=1")"
float_between "9V1 jiyuulia_chibi (range 3) pushes a cow 2 away off (distance)" "$(dist "${px:-0}" "${py:-0}" "${pz:-0}" "$fpos")" 3.2 40
float_between "9V1 and leaves a cow 5 away alone (distance)" "$(dist "${ox:-0}" "${oy:-0}" "${oz:-0}" "$fpos")" 4.9 5.1
thaw
wipe; creative
put botania:bellethorn_chibi $AX $AZ
fmana $AX $AZ 1000
night
cmd "summon minecraft:zombie $((AX + 1)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"bt_in\"]}"
cmd "summon minecraft:zombie $((AX + 3)).5 $Y $AZ.5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"bt_out\"]}"
w 60
same "9V1 bellethorn_chibi (range 1) hurts the zombie beside it and not the one 3 away" "$(hp 'type=minecraft:zombie,tag=bt_in' | grep -c '^20\.0$')/$(hp 'type=minecraft:zombie,tag=bt_out')" "0/20.0"

echo "== 9V2: floating flowers work as the ground ones, render a bobbing island, and snow changes the island"
wipe; creative
put botania:floating_endoflame $AX $AZ
put botania:endoflame $((AX + 6)) $AZ
drop_y "$Y.8" minecraft:coal $AX $AZ 1
drop_y "$Y.8" minecraft:coal $((AX + 6)) $AZ 1
w 40
same "9V2 a floating Endoflame burns the coal like the ground one: the same mana in the same time" "$(mana $AX $AZ)" "$(mana $((AX + 6)) $AZ)"
if isnum "$(mana $AX $AZ)" && [ "$(mana $AX $AZ)" -gt 0 ]; then ok "9V2 and it made mana ($(mana $AX $AZ))"; else no "9V2 the floating Endoflame made mana" "$(mana $AX $AZ)"; fi
cmd "kill @e[type=minecraft:item]"
set_at "botania:floating_marimorphosis[waterlogged=true]" $((AX + 3)) $AZ
check "9V2 a floating flower can be waterlogged" "$(block_state $((AX + 3)) $Y $AZ)" "waterlogged=true"
air_at $((AX + 3)) $AZ
isle(){ data_value "block $1 $Y $2 floating.islandType" | tr '[:upper:]' '[:lower:]'; } # X Z
check "9V2 a new floating flower saves no island, which reads as grass" "$(isle $AX $AZ)" "^\\(grass\\|absent\\)$"
survival; hold minecraft:snowball
click_top $AX $AZ
check "9V2 right-clicking it with a snowball gives it a snow island" "$(isle $AX $AZ)" "snow"
hold minecraft:dirt
click_top $AX $AZ
check "9V2 and dirt changes nothing" "$(isle $AX $AZ)" "snow"
creative
wipe; creative
ptp "$AX.5" $Y "$((AZ + 6)).5"; w 4
c look-at "$AX.5" "$Y.5" "$AZ.5" >/dev/null; w 6
hud
shot s9-floating-empty.png
put botania:floating_endoflame $AX $AZ; w 6
shot s9-floating-a.png
w 25
shot s9-floating-b.png
hud
drawn_diff "9V2 a floating flower draws where the empty cell shows only the ground" s9-floating-a.png s9-floating-empty.png "0.35 0.30 0.65 0.75" 1500
drawn_diff "9V2 and the island bobs and turns between two frames" s9-floating-a.png s9-floating-b.png "0.35 0.30 0.65 0.75" 200
FLOATING=()
for e in "${NAMES[@]}"; do case ${e%%:*} in floating_*|*_floating_flower) FLOATING+=("${e%%:*}") ;; esac; done
same "9V2 68 floating flowers" "${#FLOATING[@]}" 68
for half in 0 1; do
  wipe; creative
  for i in $(seq 0 33); do set_at "botania:${FLOATING[$((half * 34 + i))]}" $((AX - 8 + 2 * (i % 9))) $((AZ - 6 + 3 * (i / 9))); done
  same "9V2 floating grid $((half + 1)) of 2 is placed" "$(count_blocks '^botania:(floating_|[a-z_]+_floating_flower$)' $((AX - 8)) $Y $((AZ - 6)) $((AX + 8)) $Y $((AZ + 3)))" 34
  vantage $AX $((Y + 5)) $((AZ + 9)) $AX.5 $Y $((AZ - 1)).5
  frame "s9-floating-all-$((half + 1)).png"
done
wipe; creative
ISLANDS=(GRASS DRY GOLDEN VIVID SCORCHED INFUSED MUTATED PODZOL MYCEL SNOW)
for i in $(seq 0 9); do
  x=$((AX - 4 + 2 * (i % 5))); z=$((AZ - 2 + 3 * (i / 5)))
  set_at botania:floating_endoflame $x $z
  cmd "data merge block $x $Y $z {floating:{islandType:\"${ISLANDS[$i]}\"}}"
done
w 5
same "9V2 the tenth island is saved as snow" "$(isle $((AX + 4)) $((AZ + 1)))" '"snow"'
vantage $AX $((Y + 3)) $((AZ + 6)) $AX.5 $Y $((AZ - 1)).5
frame s9-floating-islands.png
skip "9V2 visual: islands, bobbing and flower size (tests/results/s9-floating-*.png)"
home

echo "== 9V3, 9X9: flowers pot and unpot (87 pots)"
wipe
pot_cycle(){ # ITEM: a flower pots in survival (one is used) and in creative (none is), and an empty hand takes it back
  local id=${1#*:}
  wipe; survival
  set_at minecraft:flower_pot $AX $AZ
  hold "$1" 3
  click_top $AX $AZ
  check "9V3 right-clicking an empty pot with $id potted it" "$(block_state $AX $Y $AZ)" "botania:potted_$id"
  same "9V3 and survival used one of three" "$(inv_count "$1")" 2
  empty_hand
  click_top $AX $AZ
  check "9V3 an empty hand takes it out again, leaving the empty pot" "$(block_state $AX $Y $AZ)" "minecraft:flower_pot"
  same "9V3 and the flower is back (held or on the ground)" "$(held_and_dropped "$1" 12)" 3
  wipe; creative
  set_at minecraft:flower_pot $AX $AZ
  hold "$1" 3
  click_top $AX $AZ
  same "9V3 in creative it potted and used none" "$(inv_count "$1")/$(cell_is $AX $Y $AZ botania:potted_"$id")" 3/1
}
for it in botania:white_mystical_flower botania:white_shiny_flower botania:daybloom_motif botania:hydroangeas botania:entropinnyum botania:bubbell_chibi; do pot_cycle "$it"; done
wipe; survival
set_at minecraft:flower_pot $AX $AZ
hold minecraft:poppy 1
click_top $AX $AZ
check "9X9 control: a vanilla poppy still pots as minecraft:potted_poppy" "$(block_state $AX $Y $AZ)" "minecraft:potted_poppy"
wipe; creative
set_at botania:potted_hydroangeas $AX $AZ
ptp "$AX.5" $Y "$((AZ + 2)).5"; w 3
c look-at "$AX.5" "$Y.2" "$AZ.5" >/dev/null; w 2
target_is $AX $Y $AZ || no "SETUP crosshair on the potted flower" "$(c looking-at | head -c 200)"
c select 1 >/dev/null; c mouse middle click >/dev/null; w 4
same "9V3 pick-block on a potted Hydroangeas gives the Hydroangeas" "$(data_value "entity @s SelectedItem.id")" '"botania:hydroangeas"'
for half in 0 1; do
  wipe; creative
  for i in $(seq 0 43); do
    n=$((half * 44 + i))
    [ "$n" -lt 87 ] && set_at "botania:potted_${POTTED[$n]}" $((AX - 5 + i % 11)) $((AZ - 4 + 2 * (i / 11)))
  done
  same "9V3 potted grid $((half + 1)) of 2 is placed" "$(count_blocks '^botania:potted_' $((AX - 5)) $Y $((AZ - 4)) $((AX + 5)) $Y $((AZ + 2)))" $((44 - half))
  vantage $AX $((Y + 3)) $((AZ + 6)) $AX.5 $Y $((AZ - 1)).5
  frame "s9-potted-all-$((half + 1)).png"
done

echo "== 9X10: seeds do not change islands or plant grass yet"
wipe; survival
set_at minecraft:dirt $AX $AZ
hold botania:grass_seeds
click_top $AX $AZ
check "9X10 a right-click with Pasture Seeds leaves dirt as dirt" "$(block_state $AX $Y $AZ)" "minecraft:dirt"
creative

echo "== 9X1: Dandelifeon and Shulk Me Not have no recipe until life_essence (Slice 10)"
same "9X1 no apothecary recipe for the Dandelifeon or Shulk Me Not" "$(recipe_known botania:petal_apothecary/dandelifeon)/$(recipe_known botania:petal_apothecary/shulk_me_not)" no/no
same "9X1 and no shipped recipe makes either" "$(makes botania:dandelifeon)/$(makes botania:shulk_me_not)" 0/0
skip "9X4 Loonium applies its config nbt after finalizeSpawn (D4): not observable"

# ---- The Lexica -----------------------------------------------------------------------------------------------------------
echo "== 9L1: the Lexica has the slice-9 entries"
wipe; creative
ENTRIES=assets/botania/lexicon/entries
BOOK9=(generating_flowers/entropinnyum generating_flowers/narslimmus generating_flowers/spectrolus generating_flowers/dandelifeon generating_flowers/rafflowsia
       generating_flowers/shulk_me_not functional_flowers/bergamute functional_flowers/bubbell functional_flowers/dreadthorne functional_flowers/exoflame
       functional_flowers/fallen_kanade functional_flowers/heisei_dream functional_flowers/hyacidus functional_flowers/jiyuulia functional_flowers/labellia
       functional_flowers/loonium functional_flowers/marimorphosis functional_flowers/medumone functional_flowers/orechid functional_flowers/orechid_ignem
       functional_flowers/pollidisiac functional_flowers/rannuncarpus functional_flowers/solegnolia functional_flowers/spectranthemum
       functional_flowers/tangleberrie functional_flowers/tigerseye functional_flowers/vinculotus functional_flowers/flower_shrinking mana/manastar
       misc/shiny_flowers)
same "9L1 30 slice-9 entries" "${#BOOK9[@]}" 30
for e in "${BOOK9[@]}"; do
  if [ -f "$ENTRIES/$e.json" ]; then ok "9L1 the book ships $e"; else no "9L1 the book ships $e" "$ENTRIES/$e.json is missing"; fi
done
for e in functional_flowers/orechid_gog misc/flower_speed generating_flowers/orechid_gog; do
  if [ ! -f "$ENTRIES/$e.json" ]; then ok "9L1 the book leaves out $e (no Garden of Glass, no flower speed yet)"; else no "9L1 the book leaves out $e" "it ships"; fi
done
for e in dandelifeon shulk_me_not; do
  nocheck "9L1 the $e page has no apothecary recipe until life_essence (9X1)" "$(cat "$ENTRIES/generating_flowers/$e.json" 2>/dev/null)" "petal_apothecary"
done
nocheck "9L1 no book file was skipped at load" "$(grep -F '[botania] lexicon:' "$GAMELOG")" "skipped"
for e in "${BOOK9[@]}"; do
  [ -f "$ENTRIES/$e.json" ] && book_entry 9L1 s9 "${e%/*}" "${e#*/}"
done
c close >/dev/null 2>&1; w 6
skip "9L1 visual: jar text, flower pages and the shiny flower entry (tests/results/s9-book-*.png)"
home

# ---- Phase 2 --------------------------------------------------------------------------------------------------------------
echo "== left for phase 2"
wipe; creative
night
cmd "forceload add 0 0 60 60"
put botania:spectrolus $AX $AZ
cmd "data merge block $AX $Y $AZ {nextColor:5}"
put botania:rafflowsia $((AX + 8)) $AZ
frozen
put botania:endoflame $((AX + 10)) $AZ; step 45
put botania:hydroangeas $((AX + 10)) $AZ; step 45
thaw
R2=$(mana $((AX + 8)) $AZ)
S2=$(field streakLength $((AX + 8)) $AZ)
put botania:floating_endoflame $((AX - 8)) $AZ
survival; hold minecraft:snowball
click_top $((AX - 8)) $AZ
creative
set_at botania:potted_hydroangeas $((AX - 5)) $((AZ + 3))
put botania:tigerseye $((AX + 12)) $((AZ + 8))
fmana $((AX + 12)) $((AZ + 8)) 1000
cmd "summon minecraft:creeper $((AX + 14)).5 $Y $((AZ + 8)).5 {PersistenceRequired:1b,Tags:[\"bt_cr\"]}"
w 20
same "9M2 before the restart the creeper is pacified" "$(entity_count "type=minecraft:creeper,$(mob_mark botania:pacified)")" 1
cmd "setblock $((AX + 12)) $Y $((AZ + 8)) minecraft:air"
echo "  before the restart: Rafflowsia mana $R2, streak $S2"
w 5
save_and_relaunch
w 40
c options-set chatVisibility 2 >/dev/null
same "9E3 the Spectrolus keeps its next colour over a restart" "$(field nextColor $AX $AZ)" 5
same "9E5 the Rafflowsia keeps its mana and streak" "$(mana $((AX + 8)) $AZ)/$(field streakLength $((AX + 8)) $AZ)" "$R2/$S2"
check "9E5 and the flowers it ate" "$(block_nbt $((AX + 8)) $AZ lastFlowers)" "endoflame"
check "9V2 a floating flower keeps its snow island" "$(data_value "block $((AX - 8)) $Y $AZ floating.islandType" | tr '[:upper:]' '[:lower:]')" "snow"
same "9V3 a potted flower stays potted" "$(cell_is $((AX - 5)) $Y $((AZ + 3)) botania:potted_hydroangeas)" 1
same "9M2 the pacified creeper keeps its mark with the flower gone" "$(entity_count "type=minecraft:creeper,$(mob_mark botania:pacified)")" 1
cmd "difficulty easy"
survival
ptp "$((AX + 14)).5" $Y "$((AZ + 18)).5"; w 4
w 160
same "9M2 and still keeps away from the player after the reload" "$(entity_count 'type=minecraft:creeper,tag=bt_cr')/$(data_value "entity @s Health")" 1/20.0
creative
cmd "forceload remove 0 0 60 60"
nocheck "9D1 no missing botania texture over the whole run" "$(grep -i "missing texture" "$GAMELOG" | grep -i botania)" "botania"

shutdown

# ---- Phase 3 --------------------------------------------------------------------------------------------------------------
echo "== phase 3: 9N1, 9N2, 9X5 in a generated desert pyramid (a fresh default overworld)"
launch_overworld "${WORLD}Overworld" 1
c options-set chatVisibility 2 >/dev/null
cmd "gamerule spawn_mobs false"
read -r PX PZ <<< "$(say "locate structure minecraft:desert_pyramid" | grep -oE '\[-?[0-9]+, ~, -?[0-9]+\]' | head -1 | tr -d '[]~' | tr ',' ' ')"
if [ -z "${PX:-}" ]; then
  no "9N1 a desert pyramid is found" "locate answered nothing"
else
  LX=$((PX + 10)); LZ=$((PZ + 10))
  cmd "forceload add $((PX - 16)) $((PZ - 16)) $((PX + 36)) $((PZ + 36))"
  ptp $LX.5 150 $LZ.5; w 100
  FLOOR=$(c blocks $LX 40 $LZ $LX 120 $LZ | python3 -c '
import json, sys
ys = [e[1] for e in json.load(sys.stdin).get("blocks", []) if str(e[3]).startswith("minecraft:blue_terracotta")]
print(max(ys) if ys else "")' 2>/dev/null)
  echo "  desert pyramid at $PX $PZ, floor y ${FLOOR:-unknown}"
  Y=$((${FLOOR:-64} + 1))
  night
  cmd "setblock $LX $((Y - 1)) $LZ minecraft:dirt"
  ptp $LX.5 $Y $((LZ + 3)).5; w 10
  cmd "kill @e[type=!minecraft:player]"; w 25
  pool_at $LX $((LZ - 3)) 0
  put botania:loonium $LX $LZ
  fmana $LX $LZ 35000
  frozen
  step 5
  same "9N1 inside a desert pyramid it detects it" "$(field detectedStructure $LX $LZ)" "minecraft:desert_pyramid"
  same "9N1 and rolls its loot table" "$(field lootTable $LX $LZ)" "botania:loonium/minecraft/desert_pyramid"
  step 100
  thaw
  LOON=$(mob_mark botania:loonium_drop)
  same "9N1 after 100 ticks one mob has spawned with the drop mark" "$(entity_count "$LOON")" 1
  same "9X5 the mob is on a team" "$(entity_count "$LOON,team=!")" 1
  check "9X5 and the team is Loonium Monsters" "$(say "team list")" "Loonium Monsters"
  same "9N2 and marked for the slow despawn" "$(entity_count "$(mob_mark botania:loonium_slow_despawn)")" 1
  regen=$((1 - $(entity_count "$LOON,type=#minecraft:undead")))
  same "9N1 it has fire resistance and, unless undead, regeneration from the config" "$(with_effect "$LOON" fire_resistance)$(with_effect "$LOON" regeneration)" "1$regen"
  attr(){ # WORDS...: the number `attribute @e[loonium mob] minecraft:max_health WORDS` reports
    say "attribute @e[$LOON,limit=1] minecraft:max_health $*" | python3 -c '
import json, re, sys
chat = " ".join(str(x) for x in json.load(sys.stdin).get("chat", []))
m = re.search(r" is (-?[0-9.]+)", chat)
print(m.group(1) if m else "")' 2>/dev/null
  }
  base=$(attr base get); now=$(attr get)
  float_between "9N1 the max health is the base plus 200% of it (multiply_base 2.0)" "$(python3 -c 'import sys; print(float(sys.argv[1]) / float(sys.argv[2]))' "${now:-0}" "${base:-1}" 2>/dev/null)" 2.99 3.01
  cmd "kill @e[type=minecraft:item]"; w 2
  cmd "kill @e[$LOON]"; w 8
  same "9N2 killed, it drops exactly the one loot stack and nothing of its own" "$(entity_count 'type=minecraft:item')" 1
  same "9N1 the 35000 mana was spent once" "$(mana $LX $LZ)" 0
  cmd "kill @e[type=minecraft:item]"
  bmana $LX $((LZ - 3)) 1000000
  frozen
  for _ in $(seq 1 36); do
    step 50
    cmd "execute as @e[$LOON] run data merge entity @s {NoAI:1b}"
  done
  thaw
  same "9N1 after 1800 more ticks the nearby mobs stop at maxNearbyMobs 10" "$(entity_count "$LOON")" 10
  same "9N1 and only those ten were paid for (the flower holds the next 35000)" "$(mana $LX $((LZ - 3)))/$(mana $LX $LZ)" 615000/35000
  Y=100
fi
c options-set chatVisibility 0 >/dev/null
shutdown
ingame_finish
