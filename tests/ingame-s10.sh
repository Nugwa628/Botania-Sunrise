#!/bin/bash
# Botania slice 10 in game: the Gaia Guardian, the relics, terrasteel gear and the old-save phase (docs/slices/s10.md §10.3, §10.4).
# shellcheck source=tests/lib/ingame-common.sh
source "$(dirname "$0")/lib/ingame-common.sh"
OLD_WORLD=BotaniaIngameS10Old
NEW_WORLD=BotaniaIngameS10
WORLD=$OLD_WORLD
ingame_init 10
WORLD=$NEW_WORLD

# The arena: a beacon at BX Y BZ on 3 x 3 iron, four Gaia pylons, radius 12 clear. The lab (crafting and enchanting tables) stands outside the wiped box.
BX=24; BZ=24; CTX=46; CTZ=6; ETX=46; ETZ=14
GG=botania:doppleganger
OLD_TAG=${S10_OLD_TAG:-v0.9.0-alpha.1}
OLD_DIR=${S10_SCRATCH:-${TMPDIR:-/tmp}}/botania-s10-old

old_cleanup(){ # the temporary v0.9.0-alpha.1 checkout and its target/, pass or fail
  local size
  [ -e "$OLD_DIR" ] || return 0
  size=$(du -sh "$OLD_DIR/target" 2>/dev/null | cut -f1)
  git worktree remove --force "$OLD_DIR" >/dev/null 2>&1
  rm -rf "$OLD_DIR"
  git worktree prune
  echo "  removed $OLD_DIR (target/ freed ${size:-0})"
}
trap 'shutdown; old_cleanup' EXIT

home(){ ptp $BX.5 $Y $((BZ + 3)).5; w 4; } # inside the arena, 3 south of the beacon
wipe(){
  cmd "tick unfreeze"
  cmd "fill 0 $Y 0 42 $((Y + 12)) 42 minecraft:air"
  cmd "fill 0 $((Y - 3)) 0 42 $((Y - 1)) 42 minecraft:dirt"
  w 5
  cmd "kill @e[type=!minecraft:player]"; w 2
  cmd "kill @e[type=minecraft:item]"; cmd "kill @e[type=minecraft:experience_orb]"
  cmd "effect clear @s"; cmd "time set day"; cmd "weather clear"; cmd "difficulty easy"
  home
}
arena(){ # the ritual's ground, Normal difficulty
  local dx dz
  wipe
  cmd "fill $((BX - 1)) $((Y - 1)) $((BZ - 1)) $((BX + 1)) $((Y - 1)) $((BZ + 1)) minecraft:iron_block"
  cmd "setblock $BX $Y $BZ minecraft:beacon"
  for dx in -4 4; do for dz in -4 4; do cmd "setblock $((BX + dx)) $((Y + 1)) $((BZ + dz)) botania:gaia_pylon"; done; done
  cmd "difficulty normal"; w 3
}
night(){ cmd "time set midnight"; cmd "difficulty easy"; }
step(){ # TICKS: under `tick freeze`; waits for the game clock, since a slow server outlasts a fixed sleep
  local from now
  from=$(gametime)
  cmd "tick step $1"; sleep $(($1 / 20 + 1))
  for _ in $(seq 1 180); do
    now=$(gametime)
    [ $((now - from)) -ge "$1" ] && return 0
    sleep 1
  done
  no "SETUP $1 ticks are stepped" "only $((now - from))"
}
cell_is(){ test_count "block $1 $2 $3 $4"; }                             # X Y Z BLOCK-OR-TAG
with_effect(){ entity_count "$1,nbt={active_effects:[{id:\"minecraft:$2\"}]}"; } # SELECTOR EFFECT
table(){ cmd "setblock $CTX $Y $CTZ minecraft:crafting_table"; }
php(){ local v; v=$(data_value "entity @s Health"); echo "${v%.*}"; }       # the player's health, whole
hpof(){ local v; v=$(data_value "entity @e[$1,limit=1] Health"); python3 -c 'import sys; print(round(float(sys.argv[1])))' "$v" 2>/dev/null || echo absent; } # SELECTOR: the nearest whole health
vec(){ # SELECTOR PATH IDX: element IDX of a list value (Pos, Motion)
  data_value "entity $1 $2" | python3 -c '
import re, sys
v = re.findall(r"-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?", sys.stdin.read())
i = int(sys.argv[1])
print(v[i] if len(v) > i else "")' "$3" 2>/dev/null
}
dist_from(){ python3 -c 'import math, sys; a = [float(v) for v in sys.argv[1:4]]; b = [float(v) for v in sys.argv[4:7]]; print(f"{math.dist(a, b):.2f}")' "$@"; } # X Y Z X Y Z
engage(){ # the Guardian 2 blocks north of the player, who looks at it (a /damage command lends the hooks no attacker, so blows are real clicks)
  local px py pz gz
  px=$(vec @s Pos 0); py=$(vec @s Pos 1); pz=$(vec @s Pos 2)
  gz=$(python3 -c 'import sys; print(float(sys.argv[1]) - 2)' "$pz")
  cmd "tp @e[type=$GG,limit=1] $px $py $gz"
  c look-at "$px" "$(python3 -c 'import sys; print(float(sys.argv[1]) + 1)' "$py")" "$gz" >/dev/null
  step 2
}
swing(){ cmd "attribute @s minecraft:attack_damage base set $1"; c mouse left click >/dev/null; step 1; cmd "attribute @s minecraft:attack_damage base set 1"; } # N: a left click with N attack damage, then the tick that handles it
hit(){ engage; swing "$1"; } # N: a player's blow, under tick freeze
starve(){ local f t; for t in 1 2 3 4 5 6; do cmd "effect give @s minecraft:hunger 30 255 true"; w 40; f=$(data_value entity @s foodLevel); [ "${f:-20}" -le 14 ] && break; done; cmd "effect clear @s"; } # hungry enough to eat: food at 14 or less
kill_blow(){ local t; for t in 1 2 3 4 5; do hit 50; step 25; [ "$(guardians)" = 0 ] && return; done; } # blows 25 ticks apart until the Guardian is gone (one blow can miss)
gx(){ kv "$1" "$(self_info)"; }                                            # KEY: a field of the Guardian's readout
gpos(){ entity_pos "type=$GG,limit=1"; }
guardians(){ entity_count "type=$GG"; }
mines(){ entity_count "type=botania:magic_landmine"; }
pixies(){ entity_count "type=botania:pixie"; }
gattr(){ # ATTRIBUTE: the Guardian's value
  say "attribute @e[type=$GG,limit=1] minecraft:$1 get" | python3 -c '
import json, re, sys
chat = " ".join(str(x) for x in json.load(sys.stdin).get("chat", []))
m = re.search(r" is (-?[0-9.]+)", chat)
if m:
    v = float(m.group(1))
    print(int(v) if v == int(v) else v)' 2>/dev/null
}
fighter(){ survival; cmd "attribute @s minecraft:max_health base set 1000"; cmd "effect give @s minecraft:instant_health 1 20 true"; w 4; }
sneak_use(){ c key shift down >/dev/null; w 2; use_on_block "$@"; c key shift up >/dev/null; w 2; } # X Y Z [FACE]: use_on_block while sneaking (a plain click opens the beacon's screen)
ritual(){ fighter; hold "$1" 2; home; sneak_use $BX $Y $BZ up; w 4; } # ITEM: held in survival and used on the beacon, sneaking
GSEQ=0
gsummon(){ GSEQ=$((GSEQ + 1)); say "${3:-}summon $1 $2 {UUID:[I;10,0,0,$GSEQ]${4:+,$4}}"; } # TYPE POS [PREFIX] [NBT-FIELDS]: a general entity needs a UUID in its /summon tag
tablet(){ slot_set "${1:-1}" "botania:mana_tablet[botania:mana_item={mana:${2:-400000}}]"; w 2; } # [SLOT] [MANA]: a charged tablet for the mana-costing items
tab_mana(){ slot_mana "${1:-1}"; }
quiet(){ cmd "kill @e[type=minecraft:item]"; cmd "kill @e[type=minecraft:experience_orb]"; }
count_of(){ held_and_dropped "$1" 30; } # ITEM
craft_cells(){ table; craft_table_cells "$@"; } # ROW LABEL WANT COUNT SLOT=ITEM...: craft at the lab's table, in survival

chat_on(){ c options-set chatVisibility 0 >/dev/null; w 2; }  # the refusal and dice messages are read from the chat
chat_off(){ c options-set chatVisibility 2 >/dev/null; w 2; }
launch_head(){ launch "$1"; c options-set chatVisibility 2 >/dev/null; cmd "gamerule spawn_mobs false"; }

# ---- Phase 0 and 1: a v0.9.0-alpha.1 world on this build (§10.4, row 10D4) --------------------------------------------------
SPX=(10 14 18); SPZ=10
old_fixtures(){
  ingame_platform -2 -2 44 44 20 32
  put botania:mana_spreader 10 $SPZ; baim 10 $SPZ east; bmana 10 $SPZ 700
  put botania:redstone_spreader 14 $SPZ; baim 14 $SPZ up; bmana 14 $SPZ 300
  put botania:elven_spreader 18 $SPZ; cmd "data merge block 18 $Y $SPZ {rotationX:90.0f,rotationY:0.0f}"; bmana 18 $SPZ 1000
  survival; hold botania:lens_speed
  ptp 10.5 $Y "$((SPZ + 2)).5"; w 3; c interact 10 $Y $SPZ south >/dev/null; w 4
  creative
  put botania:mana_pylon 10 20; put botania:natura_pylon 14 20
  cmd "setblock 30 $Y 10 minecraft:chest"; w 2
  cmd "item replace block 30 $Y 10 container.0 with botania:elementium_pickaxe[minecraft:damage=17,minecraft:enchantments={\"minecraft:efficiency\":3}]"
  cmd "item replace block 30 $Y 10 container.1 with botania:manasteel_sword[minecraft:damage=9,minecraft:enchantments={\"minecraft:sharpness\":2}]"
  cmd "item replace block 30 $Y 10 container.2 with botania:manasteel_helmet[minecraft:damage=5,minecraft:enchantments={\"minecraft:protection\":3}]"
  cmd "item replace block 30 $Y 10 container.3 with botania:elementium_chestplate[minecraft:damage=3]"
  cmd "item replace block 30 $Y 10 container.4 with botania:mana_tablet[botania:mana_item={mana:123456}]"
  gsummon botania:pixie "24.5 $((Y + 2)) 40.5" >/dev/null
  w 10
}
old_snapshot(){ # one line per fixture: spreaders, pylons, the chest, pixies, Gaia boss bars
  local x i
  for x in "${SPX[@]}"; do
    i=$(info "$x" $SPZ)
    echo "spreader$x $(parse variant "$i") cap $(parse cap "$i") rotation $(parse rotation "$i") lens $(parse lens "$i")" # the mana moves as the spreaders fire at each other: it is bounded below, not compared
  done
  for x in 10 14; do echo "pylon$x activated $(parse activated "$(bt info "$x" $Y 20)")"; done
  echo "chest $(data_value block 30 $Y 10 Items | md5sum | cut -c1-12) tablet $(data_value block 30 $Y 10 'Items[{Slot:4b}].components."botania:mana_item".mana')"
  echo "pixies $(pixies)"
  echo "bars $(bar_count 'Guardian of Gaia')"
}
SNAP0=
if [ "${S10_SKIP_OLD:-}" = 1 ]; then
  skip "10D4 the v0.9.0-alpha.1 world (S10_SKIP_OLD=1)"
elif ! git rev-parse -q --verify "refs/tags/$OLD_TAG" >/dev/null; then
  no "10D4 the $OLD_TAG tag exists" "no such tag in this clone"
else
  echo "== phase 0: $OLD_TAG builds in $OLD_DIR and saves the fixtures of §10.4"
  old_cleanup >/dev/null
  mkdir -p "$(dirname "$OLD_DIR")"
  if git worktree add --detach "$OLD_DIR" "$OLD_TAG" >/dev/null 2>&1; then
    [ -e .sunrise ] && [ ! -e "$OLD_DIR/.sunrise" ] && ln -s "$PWD/.sunrise" "$OLD_DIR/.sunrise"
    WORLD=$OLD_WORLD
    LAUNCH_DIR=$OLD_DIR CARGO_TARGET_DIR=$OLD_DIR/target launch fresh
    old_fixtures
    SNAP0=$(old_snapshot)
    while IFS= read -r l0; do echo "  before: $l0"; done <<< "$SNAP0"
    c save >/dev/null; sleep 3
    shutdown
    old_cleanup
    echo "== phase 1: this build loads the old world"
    launch again
    c options-set chatVisibility 2 >/dev/null
    w 40
    SNAP1=$(old_snapshot)
    while IFS= read -r l0; do echo "  after:  $l0"; done <<< "$SNAP1"
    while IFS= read -r l0; do
      key=${l0%% *}
      same "10D4 $key keeps its state" "$(grep "^$key " <<< "$SNAP1")" "$l0"
    done <<< "$SNAP0"
    for x in "${SPX[@]}"; do between "10D4 spreader $x holds at most 1000" "$(mana "$x" $SPZ)" 0 1000; done
    same "10D4 and its capacity is still 1000, read from the block" "$(parse cap "$(info 10 $SPZ)")" 1000
    same "10D4 the mana tablet keeps its 123456" "$(data_value block 30 $Y 10 'Items[{Slot:4b}].components."botania:mana_item".mana')" 123456
    same "10D4 no botania:gaia boss bar exists after the start-up sweep" "$(bar_count 'Guardian of Gaia')" 0
    skip "10D4 pixie type 0 and ArmorSet tests: the pixie's type and the set bonus are not readable on the old save; the unchanged chest hash covers the stacks"
    c save >/dev/null; sleep 3
    shutdown
  else
    no "10D4 a worktree of $OLD_TAG" "git worktree add failed"
  fi
fi
WORLD=$NEW_WORLD
rm -rf "${GAME_DIR:?}/saves/${WORLD:?}"

# ---- The main world ----------------------------------------------------------------------------------------------------------
launch_head fresh
cmd "gamerule natural_health_regeneration false"
ingame_platform -2 -2 50 50 $BX $((BZ + 3))
cmd "gamerule do_mob_loot true"
arena

# ---- 10D1, 10D2, 10D3: ids, names, recipes, tags, discs ---------------------------------------------------------------------
echo "== 10D1: the slice-10 content registers with jar names, textures, tags, loot and recipes"
nocheck "10D1 no missing botania texture at load" "$(grep -i "missing texture" "$GAMELOG" | grep -i botania)" "botania"
nocheck "10D1 every botania standalone model loaded" "$(grep -E 'standalone model botania:.* not loaded' "$GAMELOG")" "botania"
nocheck "10D1 every botania tag binds with all its members" "$(grep -E "couldn't bind .* tag|skipped .* in tag" "$GAMELOG" | grep botania)" "botania"
NAMES=("life_essence:Gaia Spirit" "gaia_ingot:Gaia Spirit Ingot" "gaia_pylon:Gaia Pylon" "gaia_spreader:Gaia Mana Spreader" "gaia_head:Gaia Guardian's Head"
       "record_gaia_1:Scathed Music Disc" "record_gaia_2:Scathed Music Disc" "thor_ring:Ring of Thor" "odin_ring:Ring of Odin" "loki_ring:Ring of Loki"
       "king_key:Key of the King's Law" "flugel_eye:Eye of the Flügel" "infinite_fruit:The Fruit of Grisaia" "dice:Dice of Fate" "terra_sword:Terra Blade"
       "terra_axe:Terra Truncator" "terra_pick:Terra Shatterer" "terrasteel_helmet:Terrasteel Helmet" "terrasteel_chestplate:Terrasteel Chestplate"
       "terrasteel_leggings:Terrasteel Leggings" "terrasteel_boots:Terrasteel Boots" "ancient_will_ahrim:Will of Ahrim" "ancient_will_dharok:Will of Dharok"
       "ancient_will_guthan:Will of Guthan" "ancient_will_karil:Will of Karil" "ancient_will_torag:Will of Torag" "ancient_will_verac:Will of Verac")
same "10D1 27 slice-10 items are named (the wall head is a block with no item)" "${#NAMES[@]}" 27
for e in "${NAMES[@]}"; do cmd "clear @s"; gives_as 10D1 "botania:${e%%:*}" "${e#*:}"; done
cmd "clear @s"
cmd "setblock $((BX + 8)) $Y $BZ botania:gaia_wall_head[facing=north]"; w 2
check "10D1 botania:gaia_wall_head places" "$(block_state $((BX + 8)) $Y $BZ)" "botania:gaia_wall_head"
cmd "setblock $((BX + 8)) $Y $BZ minecraft:air"
for t in magic_landmine magic_missile babylon_weapon; do
  check "10D1 the $t entity type spawns" "$(gsummon "botania:$t" "$((BX + 8)) $((Y + 2)) $BZ")" '"success": *true'
  cmd "kill @e[type=botania:$t]"
done
check "10D1 the Guardian type spawns" "$(say "summon $GG $((BX + 8)) $((Y + 2)) $BZ")" '"success": *true'
cmd "kill @e[type=$GG]"; w 2
same "10D1 the entity type names are the jar's" "$(grep -cE '"entity.botania.(doppleganger|magic_landmine|magic_missile|babylon_weapon)"' assets/botania/lang/en_us.json)" 4
RECIPES10=(gaia_ingot gaia_pylon gaia_spreader terra_sword terra_axe terra_pick terrasteel_helmet terrasteel_chestplate terrasteel_leggings terrasteel_boots
           petal_apothecary/dandelifeon petal_apothecary/shulk_me_not)
DYN10=$(find data/botania/recipe -name 'ancient_will_attach.json' -o -name 'terra_pick_tipping.json' | wc -l)
same "10D1 14 slice-10 recipes ship (12 plain, the attach and tipping recipes dynamic)" "$((${#RECIPES10[@]} + DYN10))" 14
for r in "${RECIPES10[@]}"; do same "10D1 the recipe manager has botania:$r" "$(recipe_known "botania:$r")" yes; done
tagged(){ cmd "setblock $BX $Y $((BZ + 9)) $1"; w 2; same "10D1 ${1#*:} is in #$2" "$(cell_is $BX $Y $((BZ + 9)) "#$2")" 1; cmd "setblock $BX $Y $((BZ + 9)) minecraft:air"; } # BLOCK TAG
for b in minecraft:beacon botania:mana_pylon botania:natura_pylon botania:gaia_pylon; do tagged "$b" botania:gaia_break_blacklist; done
drops(){ # BLOCK: broken in survival with an iron pickaxe it drops itself
  wipe; survival
  cmd "setblock $BX $Y $((BZ + 9)) $1"; w 2
  hold minecraft:iron_pickaxe
  ptp "$BX.5" $Y "$((BZ + 11)).5"; w 3; c break "$BX" $Y "$((BZ + 9))" >/dev/null; w 3
  same "10D1 $1 is broken and drops itself" "$(held_and_dropped "$1" 12)" 1
}
for b in botania:gaia_pylon botania:gaia_spreader botania:gaia_head; do drops "$b"; done
echo "== 10D2: the new recipes"
wipe; creative
table
for r in gaia_ingot gaia_pylon gaia_spreader terra_sword terra_axe; do cmd "clear @s"; craft_data 10D2 "$r"; done
for f in dandelifeon shulk_me_not; do
  check "10D2 the $f recipe uses life_essence" "$(cat "data/botania/recipe/petal_apothecary/$f.json" 2>/dev/null)" "life_essence"
  same "10D2 exactly one recipe makes botania:$f" "$(makes "botania:$f")" 1
done
echo "== 10D3: the two Gaia discs play in a jukebox with their descriptions"
wipe; survival
for n in 1 2; do
  cmd "setblock $BX $Y $((BZ + 9)) minecraft:jukebox"; w 2
  hold "botania:record_gaia_$n"
  ptp "$BX.5" $Y "$((BZ + 12)).5"; w 3
  use_on_block "$BX" $Y "$((BZ + 9))" up
  w 40
  check "10D3 record_gaia_$n goes into the jukebox" "$(data_value block $BX $Y $((BZ + 9)) RecordItem)" "botania:record_gaia_$n"
  between "10D3 and it plays (ticks since the song started)" "$(data_value block $BX $Y $((BZ + 9)) ticks_since_song_started)" 1 100000
  cmd "setblock $BX $Y $((BZ + 9)) minecraft:air"
done
check "10D3 gaia_1 reads Kain Vinosec - Endure Emptiness" "$(cat assets/botania/lang/en_us.json)" "Kain Vinosec - Endure Emptiness"
check "10D3 gaia_2 reads Kain Vinosec - Fight For Quiescence" "$(cat assets/botania/lang/en_us.json)" "Kain Vinosec - Fight For Quiescence"
check "10D3 the songs name botania:music.gaia1 and gaia2" "$(cat data/botania/jukebox_song/*.json 2>/dev/null)" "music.gaia1"
check "10D3 and gaia2" "$(cat data/botania/jukebox_song/*.json 2>/dev/null)" "music.gaia2"

# ---- 10R1: refusals ----------------------------------------------------------------------------------------------------------
echo "== 10R1: refused with a stone block, on Peaceful, with three pylons, with a dirt block in the arena; nothing is spent"
chat_on
arena; fighter; hold botania:terrasteel_ingot 2; home
refused(){ # LABEL CHAT-PHRASE: the ingot is kept and no Guardian stands
  w 4
  same "10R1 $1: the ingot is kept" "$(inv_count botania:terrasteel_ingot)" 2
  same "10R1 $1: no Guardian" "$(guardians)" 0
  [ -n "${2:-}" ] && check "10R1 $1: the jar's message" "$(chat_lines 10)" "$2"
}
cmd "setblock $BX $Y $BZ minecraft:stone"; sneak_use $BX $Y $BZ up; refused "a stone block, not a beacon" ""
cmd "setblock $BX $Y $BZ minecraft:beacon"; cmd "difficulty peaceful"; sneak_use $BX $Y $BZ up; refused "Peaceful" "peaceful vibes of your world"
cmd "difficulty normal"
cmd "setblock $((BX + 4)) $((Y + 1)) $((BZ + 4)) minecraft:air"; sneak_use $BX $Y $BZ up; refused "three pylons" "configuration of catalyst pylons"
cmd "setblock $((BX + 4)) $((Y + 1)) $((BZ + 4)) botania:gaia_pylon"
cmd "setblock $((BX + 5)) $Y $BZ minecraft:dirt"; sneak_use $BX $Y $BZ up; refused "a dirt block in the arena" "ritual grounds might be improper"
cmd "setblock $((BX + 5)) $Y $BZ minecraft:air"
cmd "fill $((BX - 5)) $((Y - 2)) $((BZ + 8)) $((BX - 5)) $((Y - 1)) $((BZ + 8)) minecraft:air"; sneak_use $BX $Y $BZ up
refused "a two-block hole in the floor" "ritual grounds might be improper"
cmd "fill $((BX - 5)) $((Y - 2)) $((BZ + 8)) $((BX - 5)) $((Y - 1)) $((BZ + 8)) minecraft:dirt"
chat_off
skip "10R1 the three refusal messages are red (the chat colour is not read)"
echo "== 10G6 control: with no Guardian a bed in the arena works"
night
cmd "setblock $((BX - 3)) $Y $((BZ + 6)) minecraft:red_bed[facing=east,part=foot]"
cmd "setblock $((BX - 2)) $Y $((BZ + 6)) minecraft:red_bed[facing=east,part=head]"; w 3
use_on_block $((BX - 3)) $Y $((BZ + 6)) up; w 10
float_between "10G6 control: the player sleeps (lies on the bed's head) with no Guardian about" "$(vec @s Pos 0)" "$((BX - 2)).0" "$((BX - 2)).99"
cmd "time set day"; w 10
cmd "setblock $((BX - 3)) $Y $((BZ + 6)) minecraft:air"; cmd "setblock $((BX - 2)) $Y $((BZ + 6)) minecraft:air"
cmd "difficulty normal"; home; hold botania:terrasteel_ingot 2

# ---- 10R2, 10G1, 10G3: the first Guardian ------------------------------------------------------------------------------------
echo "== 10R2: the ritual spends the ingot and a Guardian rises over 160 ticks"
cmd "setblock $((BX + 5)) $Y $BZ minecraft:air"
sneak_use $BX $Y $BZ up; w 3
same "10R2 one ingot is spent" "$(inv_count botania:terrasteel_ingot)" 1
same "10R2 one Guardian of Gaia stands" "$(guardians)" 1
GP=$(gpos)
read -r GX GY GZ <<< "$GP"
float_between "10R2 it appears at beacon + (0.5, 3, 0.5): x" "${GX:-}" "$BX.3" "$BX.7"
float_between "10R2 y" "${GY:-}" "$((Y + 2)).8" "$((Y + 3)).3"
float_between "10R2 z" "${GZ:-}" "$BZ.3" "$BZ.7"
between "10R2 its health rose from 1 at about 2 a tick" "$(hpof "type=$GG")" 1 40
between "10R2 and it is invulnerable for about 160 ticks" "$(gx invul)" 140 160
same "10R2 one player is counted and the arena is Guardian I" "$(gx playerCount)/$(gx hardMode)" 1/false
check "10R2 its source is the beacon" "$(gx source)" "$BX, $Y, $BZ"
same "10R2 the boss bar \"Guardian of Gaia\" is shown" "$(bar_count 'Guardian of Gaia')" 1
GBAR=botania:gaia_$(uuid_of "@e[type=$GG,limit=1]")
frozen
before=$(hpof "type=$GG")
hit 50
step 1
between "10R2 while invulnerable a hit does nothing (it only gains health)" "$(hpof "type=$GG")" "$((before - 1))" "$((before + 10))"
before=$(hpof "type=$GG")
step 80
between "10R2 it has gained health 80 ticks on" "$(hpof "type=$GG")" $((before + 100)) 320
step 80
float_between "10R2 and reaches 320 after 160 ticks" "$(hpof "type=$GG")" 318 320
same "10R2 invul is 0 again" "$(gx invul)" 0
same "10R2 the bar's maximum is 100 x its health" "$(bar_num "$GBAR" max)" 32000
between "10R2 and its value follows the health" "$(bar_num "$GBAR" value)" 31800 32000
thaw
echo "== 10G1: a zombie's blow is refused; a 50-point player hit lands as 32; knockback; a teleport 4 ticks later"
cmd "summon minecraft:zombie $((BX + 10)).5 $Y $((BZ + 10)).5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"bt_z\"]}"
frozen
before=$(hpof "type=$GG")
cmd "damage @e[type=$GG,limit=1] 50 minecraft:mob_attack by @e[type=minecraft:zombie,tag=bt_z,limit=1]"
step 2
same "10G1 a zombie's blow does nothing" "$(hpof "type=$GG")" "$before"
engage
P0=$(gpos)
swing 50
same "10G1 the player's hit lands as 32" "$((before - $(hpof "type=$GG")))" 32
MX=$(vec "@e[type=$GG,limit=1]" Motion 0); MY=$(vec "@e[type=$GG,limit=1]" Motion 1); MZ=$(vec "@e[type=$GG,limit=1]" Motion 2)
float_between "10G1 it is knocked up" "$MY" 0.1 0.6
float_between "10G1 and back (horizontal speed)" "$(python3 -c 'import math, sys; print(math.hypot(float(sys.argv[1] or 0), float(sys.argv[2] or 0)))' "$MX" "$MZ")" 0.2 0.8
same "10G1 its teleport delay is set to 4" "$(gx tpDelay)" 4
swing 50
same "10G1 a second hit inside the 20 invulnerable ticks changes nothing" "$((before - $(hpof "type=$GG")))" 32
step 4
P1=$(gpos)
check "10G1 four ticks later it has teleported" "$(python3 -c 'import sys; print("moved" if sys.argv[1] != sys.argv[2] else "same")' "$P0" "$P1")" "moved"
read -r p1x p1y p1z <<< "$P1"
float_between "10G1 and stands within 12 of the beacon" "$(dist_from "${p1x:-0}" "${p1y:-0}" "${p1z:-0}" "$BX.5" "$Y" "$BZ.5")" 0 12.6
echo "== 10G3: the first teleport lays no landmines (it sets the flag); later ones 6; per-player Gaia pixies"
same "10G3 the first teleport lays no landmine" "$(mines)" 0
between "10G3 and 0 to 2 Gaia pixies for the one player" "$(pixies)" 0 2
thaw

# ---- 10G2: teleports ---------------------------------------------------------------------------------------------------------
echo "== 10G2: 20 teleports stay within 12 of the beacon; a player on the path takes 6; blocks along it are smashed"
cmd "kill @e[type=minecraft:zombie]"
frozen
step 20
HITS=0; BAD=0; FAR=0; PIX=0; MINES=0; L=0
for i in $(seq 1 20); do
  cmd "kill @e[type=botania:magic_landmine]"; cmd "kill @e[type=botania:pixie]"
  # a ceiling holds the knockback's lift; the blow pulls the Guardian about 1.5 blocks toward the player, who stands where it ends
  cmd "fill $((BX + 9)) $((Y + 2)) $((BZ - 1)) $((BX + 12)) $((Y + 2)) $((BZ + 4)) minecraft:stone"
  cmd "tp @s $((BX + 10)).5 $Y $((BZ + 2)).05"
  cmd "tp @e[type=$GG,limit=1] $((BX + 10)).5 $Y $BZ.3"
  c look-at "$((BX + 10)).5" "$((Y + 1))" "$BZ.3" >/dev/null
  step 24
  cmd "fill $((BX + 9)) $((Y + 2)) $((BZ - 1)) $((BX + 12)) $((Y + 2)) $((BZ + 4)) minecraft:stone"
  cmd "tp @s $((BX + 10)).5 $Y $((BZ + 2)).05"
  cmd "tp @e[type=$GG,limit=1] $((BX + 10)).5 $Y $BZ.3"
  c look-at "$((BX + 10)).5" "$((Y + 1))" "$BZ.3" >/dev/null
  b=$(php)
  swing 5
  step 5
  a=$(php)
  d=$((b - a))
  echo "  teleport $i: the player in the Guardian's way lost $d health, $(pixies) pixies, $(mines) mines"
  if [ "$d" -ge 4 ] && [ "$d" -le 9 ]; then HITS=$((HITS + 1)); elif [ "$d" != 0 ]; then BAD=$((BAD + 1)); fi
  read -r tx _ tz <<< "$(gpos)"
  if python3 -c 'import sys; sys.exit(0 if float(sys.argv[1]) <= 12.6 else 1)' "$(dist_from "${tx:-0}" "$Y" "${tz:-0}" "$BX.5" "$Y" "$BZ.5")"; then :; else FAR=$((FAR + 1)); fi
  PIX=$((PIX + $(pixies))); MINES=$((MINES + $(mines))); L=$((L + 1))
done
same "10G2 20 teleports were taken" "$L" 20
same "10G2 the Guardian stood within 12 of the beacon after every one" "$FAR" 0
same "10G2 a path through the player cost about 6 (4 to 9), nothing else" "$BAD" 0
between "10G2 and most of the 20 crossings landed (the destination is random: about 7 in 10)" "$HITS" 9 20
between "10G3 across the 20 teleports 120 landmines were laid" "$MINES" 100 130
between "10G3 and at most 4 Gaia pixies came per teleport (the ceiling of the path test keeps most from spawning)" "$PIX" 0 80
cmd "kill @e[type=botania:magic_landmine]"; cmd "kill @e[type=botania:pixie]"
step 24
cmd "tp @e[type=$GG,limit=1] $((BX + 8)).5 $Y $BZ.5"
cmd "setblock $((BX + 9)) $Y $BZ minecraft:stone"
step 3
same "10G2 a stone beside its path is smashed" "$(cell_is $((BX + 9)) $Y $BZ minecraft:stone)" 0
cmd "setblock $((BX + 4)) $((Y + 1)) $((BZ + 4)) botania:gaia_pylon"
thaw

# ---- 10G6: the arena's rules -------------------------------------------------------------------------------------------------
echo "== 10G6: pulled back at 12, beacon buffs removed, no sleeping, it vanishes with no players"
ptp "$((BX + 13)).5" $Y "$BZ.5"; w 24
float_between "10G6 13 blocks out the player is pulled back inside 12 of the beacon" "$(dist_from "$(vec @s Pos 0)" "$(vec @s Pos 1)" "$(vec @s Pos 2)" "$BX.5" "$Y" "$BZ.5")" 0 12.5
home
cmd "effect give @s minecraft:jump_boost 10 0 true"
frozen; step 5
same "10G6 a 10 second Jump Boost (not a beacon buff) is kept" "$(with_effect "type=minecraft:player" jump_boost)" 1
thaw
check "10G6 survival: flight is off" "$(data_value entity @s abilities.mayfly)" "0"
skip "10G6 starting flight in survival is cancelled: no command grants flight in survival"
cmd "gamemode creative"; w 6
same "10G6 a creative player keeps flight" "$(data_value entity @s abilities.mayfly)" 1
cmd "gamemode survival"; w 3
night
cmd "setblock $((BX - 3)) $Y $((BZ + 6)) minecraft:red_bed[facing=east,part=foot]"
cmd "setblock $((BX - 2)) $Y $((BZ + 6)) minecraft:red_bed[facing=east,part=head]"; w 3
use_on_block $((BX - 3)) $Y $((BZ + 6)) up; w 10
float_between "10G6 sleeping in a bed inside the live arena fails (the player stays where it stood)" "$(vec @s Pos 0)" "$((BX - 1)).2" "$((BX + 1)).8"
cmd "time set day"; cmd "difficulty normal"
echo "== 10G8: the boss bar during the fight"
same "10G8 the bar is listed during the fight" "$(bar_count 'Guardian of Gaia')" 1
between "10G8 its value is health x 100" "$(bar_num "$GBAR" value)" $(($(hpof "type=$GG") * 100 - 300)) $(($(hpof "type=$GG") * 100 + 300))
same "10G8 and one player sees it" "$(bar_num "$GBAR" players)" 1
skip "10G8 the bar's colour is pink (bossbar get has no colour query)"

# ---- 10G4, 10G7: the waves, death and drops ----------------------------------------------------------------------------------
echo "== 10G4: below 20 % it rises, is invulnerable and 900 ticks of mob waves follow"
cmd "kill @e[type=botania:magic_landmine]"; cmd "kill @e[type=botania:pixie]"
cmd "data merge entity @e[type=$GG,limit=1] {Health:60f}"
frozen
Y0=$(gpos | cut -d' ' -f2)
step 30
Y1=$(gpos | cut -d' ' -f2)
float_between "10G4 it has risen (y gained)" "$(python3 -c 'import sys; print(float(sys.argv[2]) - float(sys.argv[1]))' "${Y0:-0}" "${Y1:-0}")" 2 6
H0=$(hpof "type=$GG")
hit 20
step 2
same "10G4 and a hit changes nothing while the waves run" "$(hpof "type=$GG")" "$H0"
PEAK=0; FIRE_BAD=0
for _ in $(seq 1 11); do
  step 80
  n=$(entity_count "type=#minecraft:skeletons") ; z=$(entity_count "type=minecraft:zombie"); w2=$(entity_count "type=minecraft:witch"); p=$(pixies)
  total=$((n + z + w2 + p))
  [ "$total" -gt "$PEAK" ] && PEAK=$total
  [ "$z" -gt 0 ] && [ "$(with_effect "type=minecraft:zombie" fire_resistance)" != "$z" ] && FIRE_BAD=1
  cmd "kill @e[type=minecraft:zombie,nbt={HurtTime:0s}]" >/dev/null 2>&1
done
between "10G4 a wave brought at least 3 mobs (the largest count seen)" "$PEAK" 3 80
same "10G4 every wave zombie had Fire Resistance" "$FIRE_BAD" 0
thaw
echo "== 10G7: the waves end; the kill drops Spirit for the killer, clears Wither, mines and pixies"
frozen
for _ in $(seq 1 4); do step 20; [ "$(gx mobSpawnTicks)" = 0 ] && break; done
same "10G7 the wave counter has run out" "$(gx mobSpawnTicks)" 0
cmd "kill @e[type=!minecraft:player,type=!$GG]"
thaw
cmd "effect give @s minecraft:wither 30 0 true"
cmd "clear @s botania:life_essence"; quiet; w 2
w 25
cmd "data merge entity @e[type=$GG,limit=1] {Health:5f}"
frozen; step 5
kill_blow
thaw
w 10
same "10G7 the killer's Spirit is 8 (6 + 2)" "$(count_of botania:life_essence)" 8
same "10G7 Wither is cleared from the player" "$(with_effect "type=minecraft:player" wither)" 0
same "10G7 the Guardian, its mines and pixies are gone" "$(guardians)/$(mines)/$(pixies)" 0/0/0
same "10G8 the boss bar is gone after the death" "$(bar_count 'Guardian of Gaia')" 0
echo "  Endure Emptiness discs dropped (a 20 % chance, not asserted): $(count_of botania:record_gaia_1)"

echo "== 10G7: /kill during the waves drops nothing"
arena; ritual botania:terrasteel_ingot
frozen; step 165
cmd "data merge entity @e[type=$GG,limit=1] {Health:50f}"
hit 20
step 30
cmd "kill @e[type=$GG]"
step 3
thaw; w 5
same "10G7 a Guardian killed during the waves drops nothing" "$(count_of botania:life_essence)" 0

echo "== 10G6: with no player near, the Guardian vanishes"
arena; ritual botania:terrasteel_ingot
frozen; step 165
ptp 3.5 $Y 3.5
step 5
same "10G6 left alone it is discarded" "$(guardians)" 0
same "10G8 and its bar is gone" "$(bar_count 'Guardian of Gaia')" 0
thaw

# ---- 10R3, 10G5, 10G7, 10X1, 10X3, 10X4: Guardian II -------------------------------------------------------------------------
inv_prefix(){ # PREFIX: how many items of ids starting with PREFIX the player carries
  c inventory | python3 -c '
import json, sys
d = json.load(sys.stdin)
print(sum(n for k, n in d.get("counts", {}).items() if k.startswith(sys.argv[1])))' "$1" 2>/dev/null || echo 0
}
my_uuid(){ uuid_of @s; }
relics_held(){ # how many of the six relics the player carries
  c inventory | python3 -c '
import json, sys
c = json.load(sys.stdin).get("counts", {})
print(sum(c.get("botania:" + r, 0) for r in ("thor_ring", "odin_ring", "loki_ring", "king_key", "flugel_eye", "infinite_fruit")))' 2>/dev/null
}
echo "== 10R3: a Gaia Spirit Ingot summons Guardian II; 10X1: the body is not a zombie's"
arena; ritual botania:gaia_ingot
same "10R3 one Guardian" "$(guardians)" 1
same "10R3 hard mode, armour 15 and 320 maximum health for one player" "$(gx hardMode)/$(gattr armor)/$(gattr max_health)" true/15/320
frozen; step 165
same "10X1 it is not in #minecraft:zombies" "$(entity_count 'type=#minecraft:zombies')" 0
same "10X1 not a baby" "$(data_value "entity @e[type=$GG,limit=1] IsBaby")" 0
nocheck "10X1 and holds and wears nothing" "$(say "data get entity @e[type=$GG,limit=1] equipment")" 'id'
between "10X1 and daylight does not set it alight" "$(data_value "entity @e[type=$GG,limit=1] Fire")" -1 0
same "10X3 the boss bar is a vanilla custom bar" "$(bar_count 'Guardian of Gaia')" 1
echo "== 10G5: Guardian II fires missiles on 4 of every 15 ticks"
PEAKM=0; MHITS=0; HP=$(php)
for _ in $(seq 1 64); do
  step 1
  m=$(entity_count "type=botania:magic_missile")
  [ "$m" -gt "$PEAKM" ] && PEAKM=$m
  now=$(php)
  [ $((HP - now)) -ge 11 ] && [ $((HP - now)) -le 13 ] && MHITS=$((MHITS + 1))
  HP=$now
done
between "10G5 at least one missile was in flight over 64 ticks" "$PEAKM" 1 40
between "10G5 and an evil missile hit the player for 12 (one tick's health drop of 11 to 13)" "$MHITS" 1 40
thaw
echo "== 10G7: Guardian II drops 16 Spirit, a will, runes, a bound dice; 10X4: no Slice 13 drops"
cmd "kill @e[type=botania:magic_missile]"
cmd "data merge entity @e[type=$GG,limit=1] {Health:60f}"
frozen
step 30
for _ in $(seq 1 11); do step 80; cmd "kill @e[type=!minecraft:player,type=!$GG]"; done
for _ in $(seq 1 4); do step 20; [ "$(gx mobSpawnTicks)" = 0 ] && break; done
same "10G7 Guardian II's wave counter has run out" "$(gx mobSpawnTicks)" 0
thaw
cmd "clear @s"; quiet; w 25
cmd "data merge entity @e[type=$GG,limit=1] {Health:5f}"
frozen; step 5
kill_blow
thaw; w 12
same "10G7 the killer's Spirit is 16 (10 + 6)" "$(count_of botania:life_essence)" 16
same "10G7 one Ancient Will" "$(inv_prefix botania:ancient_will_)" 1
between "10G7 runes (1 to 6 rolls of 2 to 4)" "$(inv_prefix botania:rune_)" 2 24
same "10G7 and one Dice of Fate" "$(inv_count botania:dice)" 1
same "10G7 bound to the player who killed it" "$(slot_data botania:dice '.components."minecraft:custom_data".soulbindUUID')" "\"$(my_uuid)\""
for it in black_lotus blacker_lotus overgrowth_seed pinkinator; do
  check "10X4 botania:$it does not exist yet" "$(say "give @s botania:$it")" '"success": *false'
done
echo "== 10G10: the Guardian draws as a player; the arena ring"
arena; ritual botania:terrasteel_ingot
frozen; step 165; thaw
ptp "$BX.5" $Y "$((BZ + 9)).5"; w 6
c look-at "$BX.5" "$((Y + 2))" "$BZ.5" >/dev/null; w 10
hud; shot s10-guardian.png; hud
cmd "kill @e[type=$GG]"; cmd "kill @e[type=botania:magic_landmine]"; cmd "kill @e[type=botania:pixie]"; w 40
hud; shot s10-arena-empty.png; hud
drawn_diff "10G10 the Guardian and its arena draw over the empty ground" s10-guardian.png s10-arena-empty.png "0.25 0.15 0.75 0.85" 2500
skip "10G10 visual: a player-shaped model with the viewer's skin, the pixie's Gaia look, the Gaia music (tests/results/s10-guardian.png)"

# ---- 10G9: the head ----------------------------------------------------------------------------------------------------------
echo "== 10G9: an elementium axe kill drops a Gaia head at about 7.69 %"
GSTATE='"sunrise:attachments":{botania:{guardian_state:{value:{mobSpawnTicks:0,sourceX:24,sourceY:100,sourcesZ:24,playerCount:1,invulTime:0,aggro:0b,hardMode:0b}}}}' # a summoned Guardian with no arena is discarded on its first tick: give it the beacon at BX Y BZ
slay(){ # AXE N: N Guardians in turn, one health each, killed by clicks of the survival player holding AXE; the Gaia heads dropped
  local i
  wipe; survival; cmd "clear @s"; hold "$1"
  for i in $(seq 1 "$2"); do
    cmd "summon $GG $BX.5 $Y $((BZ + 1)).5 {Health:1f,$GSTATE}"
    c look-at "$BX.5" "$((Y + 1))" "$((BZ + 1)).5" >/dev/null; w 3
    c mouse left click >/dev/null; w 6
    cmd "kill @e[type=$GG]"; w 2
  done
  w 12
  held_and_dropped botania:gaia_head 40
}
same "10G9 control: an iron axe takes no Gaia head from 50 Guardians" "$(slay minecraft:iron_axe 50)" 0
HEADS=0
for _ in 1 2 3 4; do h=$(slay botania:elementium_axe 50); isnum "$h" && HEADS=$((HEADS + h)); done
between "10G9 the elementium axe took 4 to 28 heads from 200 Guardians (7.69 % = 15)" "$HEADS" 4 28

# ---- 10E1, 10E2: landmine and missile ----------------------------------------------------------------------------------------
echo "== 10E1: a landmine strikes after 55 ticks: 10 damage, Blindness, Wither III"
wipe; fighter
gsummon botania:magic_landmine "~ ~ ~" "execute at @s run " >/dev/null
frozen
H0=$(php)
step 50
same "10E1 after 50 ticks the mine waits and the player is unhurt" "$(mines)/$(php)" "1/$H0"
step 8
between "10E1 it dealt 10 magic damage (and a Wither tick)" "$((H0 - $(php)))" 10 12
same "10E1 Blindness and Wither amplifier 2 are on the player" "$(with_effect "type=minecraft:player" blindness)/$(entity_count 'type=minecraft:player,nbt={active_effects:[{id:"minecraft:wither",amplifier:2b}]}')" 1/1
same "10E1 and the mine is gone" "$(mines)" 0
thaw
echo "== 10E2: a good missile hits a mob for 7 (the evil one's 12 on a player is read in 10G5: a summoned missile has no evil flag)"
wipe; fighter; night
cmd "summon minecraft:zombie $BX.5 $Y $((BZ - 4)).5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"bt_z\"]}"
gsummon botania:magic_missile "$BX.5 $((Y + 2)) $((BZ - 2)).5" >/dev/null
frozen; step 30; thaw
same "10E2 a good missile hurt the zombie by 7" "$(hpof 'type=minecraft:zombie,tag=bt_z')" 13

# ---- 10B1, 10B2, 10B3: blocks ------------------------------------------------------------------------------------------------
echo "== 10B1: the Gaia spreader holds 6 400 and fires a 640 burst"
wipe; creative
SX=$((BX - 6))
put botania:gaia_spreader $SX $BZ; cmd "data merge block $SX $Y $BZ {rotationX:180.0f,rotationY:0.0f}"; w 2
put botania:mana_pool $((SX + 4)) $BZ
same "10B1 the readout shows the gaia variant and a capacity of 6400" "$(parse variant "$(info $SX $BZ)")/$(parse cap "$(info $SX $BZ)")" gaia/6400
bmana $SX $BZ 640; w 40
same "10B1 640 mana fire as one burst of 640 (the spreader is empty)" "$(mana $SX $BZ)" 0
same "10B1 which lands in the pool" "$(mana $((SX + 4)) $BZ)" 640
bmana $((SX + 4)) $BZ 1000000
bmana $SX $BZ 7000
same "10B1 7000 is clamped to the 6400 capacity" "$(mana $SX $BZ)" 6400
ptp "$SX.5" $Y "$((BZ + 4)).5"; w 4; c look-at "$SX.5" "$Y.5" "$BZ.5" >/dev/null 2>&1; w 4
hud; shot s10-gaia-spreader.png; hud
skip "10B1 colour 0x20FF20, loss 120 / 20.0 and motion 2.0 are not read in game; the model is in tests/results/s10-gaia-spreader.png"
echo "== 10B2: the Gaia pylon: enchanting power 15, lit beside a portal core"
offer(){ # sets OFFER to the third level cost the table at ETX ETZ offers a diamond sword
  OFFER=
  survival
  cmd "item replace entity @s hotbar.0 with minecraft:diamond_sword"; w 2
  ptp "$ETX.5" $Y "$((ETZ + 1)).5"; w 3
  open_block $ETX $ETZ station 10B2 "the enchanting table" || return
  c click-slot 0 shift >/dev/null; w 10
  OFFER=$(c menu | python3 -c 'import json, sys; print(json.load(sys.stdin)["info"]["costs"][2])' 2>/dev/null)
  c close >/dev/null; w 3
}
cmd "setblock $ETX $Y $ETZ minecraft:enchanting_table"
cmd "setblock $((ETX + 2)) $Y $ETZ botania:gaia_pylon"; w 2
offer; same "10B2 one Gaia Pylon (15 power) reaches level 30" "$OFFER" 30
cmd "setblock $((ETX + 2)) $Y $ETZ minecraft:air"
creative
CX=$((BX - 8)); CZ=$((BZ + 8))
put botania:gaia_pylon $((CX + 3)) $CZ
same "10B2 control: a lone pylon is dark" "$(parse activated "$(bt info $((CX + 3)) $Y $CZ)")" false
cmd "setblock $CX $Y $CZ botania:alfheim_portal"; w 70
same "10B2 beside a portal core it stays dark: only the portal's Natura scan lights a pylon, a Gaia pylon is never lit" "$(parse activated "$(bt info $((CX + 3)) $Y $CZ)")" false
check "10B2 and its readout names the Gaia variant" "$(bt info $((CX + 3)) $Y $CZ)" "Gaia Pylon"
ptp "$((CX + 3)).5" $Y "$((CZ + 5)).5"; w 4; c look-at "$((CX + 3)).5" "$Y.8" "$CZ.5" >/dev/null 2>&1; w 4
hud; shot s10-gaia-pylon.png; hud
skip "10B2 visual: the pink particles and the model (tests/results/s10-gaia-pylon.png)"
echo "== 10B3: the Gaia head places on a floor and a wall and can be worn"
wipe; survival
cmd "setblock $BX $Y $((BZ + 9)) minecraft:stone"; w 2
hold botania:gaia_head 2
ptp "$BX.5" $Y "$((BZ + 12)).5"; w 3
use_on_block $BX $Y $((BZ + 9)) up
check "10B3 on a floor it places as gaia_head" "$(block_state $BX $((Y + 1)) $((BZ + 9)))" "botania:gaia_head"
use_on_block $BX $Y $((BZ + 9)) south
check "10X10 on a wall the item places vanilla's wall head (no wall form pairing for a mod skull)" "$(block_state $BX $Y $((BZ + 10)))" "minecraft:player_wall_head"
cmd "item replace entity @s armor.head with botania:gaia_head"; w 2
same "10B3 and it is worn on the head" "$(slot_item 103)" botania:gaia_head
ptp "$BX.5" $Y "$((BZ + 12)).5"; w 3; c look-at "$BX.5" "$((Y + 1)).3" "$((BZ + 9)).5" >/dev/null 2>&1; w 4
hud; shot s10-gaia-head.png; hud
skip "10B3 visual: the head with the viewer's skin (tests/results/s10-gaia-head.png)"

# ---- 10K: the relics ---------------------------------------------------------------------------------------------------------
OTHER=11111111-2222-3333-4444-555555555555
other_ring(){ slot_set "$1" "botania:$2[minecraft:custom_data={soulbindUUID:\"$OTHER\"}]"; } # SLOT ID
echo "== 10K1: relics bind to their first holder; the wrong player takes 2 relic damage every 10 ticks"
wipe; cmd "difficulty easy"; fighter
ME=$(my_uuid)
slot_set 20 botania:odin_ring; w 15
same "10K1 an unbound relic binds to the player holding it" "$(slot_data 20 '.components."minecraft:custom_data".soulbindUUID')" "\"$ME\""
slot_set 20 botania:thor_ring; w 2
cmd "item replace entity @s weapon.mainhand with botania:thor_ring"; w 15
check "10K1 the readout names the owner" "$(self_info)" "$ME"
cmd "clear @s"
other_ring 20 thor_ring; w 2
H0=$(php); w 41
between "10K1 another player's relic costs 8 health over 40 ticks (2 every 10)" "$((H0 - $(php)))" 6 10
cmd "gamemode creative"; w 3
H0=$(php); w 41
same "10K1 a creative holder takes none" "$((H0 - $(php)))" 0
cmd "gamemode survival"; cmd "clear @s"
skip "10K1 tooltip lines (unbound, soulbound to NAME, not yours) are drawn client side"
echo "== 10K2: the Ring of Odin: +20 health, no fire, immune to fall and drowning (carried in the main inventory, 10X6)"
fighter
same "10K2 control: 1000 maximum health" "$(attr_value minecraft:max_health)" 1000
cmd "damage @s 5 minecraft:fall"; w 14; H0=$(php); cmd "damage @s 5 minecraft:fall"; w 2
same "10K2 control: fall damage hurts" "$((H0 - $(php)))" 5
cmd "execute at @s run setblock ~ ~ ~ minecraft:lava"; w 8
FIRE0=$(data_value entity @s Fire)
cmd "execute at @s run setblock ~ ~ ~ minecraft:air"; cmd "effect clear @s"
between "10K2 control: lava sets the player alight" "${FIRE0:-0}" 1 100000
slot_set 20 botania:odin_ring; w 15
same "10K2 the ring (slot 20, not in the hand) adds 20 health" "$(attr_value minecraft:max_health)" 1020
H0=$(php); cmd "damage @s 5 minecraft:fall"; w 14; cmd "damage @s 5 minecraft:drown"; w 2
same "10K2 fall and drowning damage are cancelled" "$((H0 - $(php)))" 0
cmd "execute at @s run setblock ~ ~ ~ minecraft:lava"; w 8
cmd "execute at @s run setblock ~ ~ ~ minecraft:air"; w 4
FIRE1=$(data_value entity @s Fire)
between "10X6 and the fire is put out" "${FIRE1:-0}" -100 0
cmd "clear @s"; w 8
same "10K2 without the ring the 20 health go again" "$(attr_value minecraft:max_health)" 1000
other_ring 20 odin_ring; w 15
same "10K2 another player's ring gives nothing" "$(attr_value minecraft:max_health)" 1000
cmd "clear @s"
echo "== 10K4: the Ring of Loki: cursors, placing on every cursor for mana, breaking on every cursor"
wipe; fighter
slot_set 20 botania:loki_ring; tablet 7; w 15
cmd "setblock $BX $Y $BZ minecraft:stone"; cmd "setblock $((BX + 2)) $Y $BZ minecraft:stone"; cmd "setblock $((BX + 2)) $Y $((BZ + 2)) minecraft:stone"; w 2
empty_hand
click_top $BX $BZ sneak
click_top $((BX + 2)) $BZ sneak
click_top $((BX + 2)) $((BZ + 2)) sneak
ptp "$((BX + 1)).5" $Y "$((BZ + 6)).5"; w 4; c look-at "$((BX + 1)).5" "$Y.5" "$((BZ + 1)).5" >/dev/null 2>&1; w 8
hud; shot s10-loki-cursors.png; hud
hold minecraft:cobblestone 20
M0=$(tab_mana 7); N0=$(inv_count minecraft:cobblestone)
click_top $BX $BZ sneak
same "10K4 a sneaking click with a block places it at every cursor offset" "$(cell_is $((BX + 2)) $((Y + 1)) $BZ minecraft:cobblestone)/$(cell_is $((BX + 2)) $((Y + 1)) $((BZ + 2)) minecraft:cobblestone)" 1/1
same "10K4 the blocks come from the stack (2 placed, one per cursor)" "$((N0 - $(inv_count minecraft:cobblestone)))" 2
between "10K4 and cost mana from the tablet" "$((M0 - $(tab_mana 7)))" 1 400000
hold botania:terra_pick; ptp "$BX.5" $Y "$((BZ + 2)).5"; w 3
c key shift down >/dev/null; w 2
c break $BX $Y $BZ >/dev/null; w 4
c key shift up >/dev/null; w 2
same "10K4 a sneaking Terra Shatterer breaks on every cursor" "$(cell_is $BX $Y $BZ minecraft:stone)/$(cell_is $((BX + 2)) $Y $BZ minecraft:stone)/$(cell_is $((BX + 2)) $Y $((BZ + 2)) minecraft:stone)" 0/0/0
skip "10K4 the 1023-cursor limit message and the wireframe are not driven"
echo "== 10K5: the Key of the King's Law: 20 weapons for 150 mana each, fired at the look target for 20 damage"
wipe; fighter; night
tablet 8
cmd "summon minecraft:zombie $BX.5 $Y $((BZ - 8)).5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"bt_z\"]}"
hold botania:king_key; w 8
c look-at "$BX.5" "$((Y + 1))" "$((BZ - 8)).5" >/dev/null; w 4
M0=$(tab_mana 8)
c use-item --hold 2.2 >/dev/null; w 40
same "10K5 20 weapons cost 3000 mana" "$((M0 - $(tab_mana 8)))" 3000
ZH=$(hpof 'type=minecraft:zombie,tag=bt_z')
same "10K5 the zombie fell to the weapons (20 damage: dead or gone)" "$([ "$ZH" = 0 ] || [ "$ZH" = absent ] && echo down || echo "alive $ZH")" down
same "10K5 and the power-3 explosion left the ground whole (ExplosionInteraction None)" "$(cell_is $BX $((Y - 1)) $((BZ - 8)) minecraft:dirt)" 1
tablet 8; hold botania:king_key; w 6
c look 180 0 >/dev/null; w 3
c mouse right down >/dev/null; w 30
cmd "tp @s $BX.5 $Y $((BZ - 10)).5 0 -25"; w 6
hud; shot s10-babylon-weapons.png; hud
GOLD=$(python3 -c '
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB")
print(sum(1 for r, g, b in im.getdata() if r > 210 and 150 < g < 235 and b < 120))' "tests/results/s10-babylon-weapons.png" 2>/dev/null || echo 0)
check "10K5 the charging weapons are drawn (gold weapon and rune pixels in the frame: $GOLD)" "$([ "${GOLD:-0}" -gt 1500 ] && echo drawn || echo "blank $GOLD")" "drawn"
c mouse right up >/dev/null; w 10
quiet; cmd "kill @e[type=botania:babylon_weapon]"
echo "== 10K6: the Eye of the Flügel binds a block and teleports for distance x 10 mana"
wipe; fighter
tablet 8
cmd "setblock $BX $Y $((BZ - 6)) minecraft:stone"; w 2
hold botania:flugel_eye; w 8
click_top $BX $((BZ - 6)) sneak
check "10K6 sneaking on a block saves a target" "$(slot_data 0 '.components."minecraft:custom_data"')" "target_"
ptp "$((BX + 20)).5" $Y "$BZ.5"; w 4
M0=$(tab_mana 8)
c use-item --hold 2.2 >/dev/null; w 8
float_between "10K6 it teleports onto the bound block (x)" "$(vec @s Pos 0)" "$BX.0" "$BX.9"
float_between "10K6 and on top of it (y: arrived 0.5 above, then settled)" "$(vec @s Pos 1)" "$((Y + 1)).0" "$((Y + 1)).6"
between "10K6 for about 10 mana per block of the 20 away" "$((M0 - $(tab_mana 8)))" 150 260
echo "== 10K7: the Fruit of Grisaia feeds a hungry player for 500 mana per tick"
wipe; fighter
tablet 8
starve
F0=$(data_value entity @s foodLevel)
hold botania:infinite_fruit; w 8
M0=$(tab_mana 8)
c use-item --hold 1.7 >/dev/null; w 6
F1=$(data_value entity @s foodLevel)
S=$((M0 - $(tab_mana 8)))
between "10K7 a hungry player's food rose (was ${F0:-?})" "${F1:-0}" $((${F0:-0} + 1)) 20
same "10K7 it cost whole multiples of 500 mana" "$((S % 500))" 0
between "10K7 and some mana" "$S" 500 100000
cmd "effect give @s minecraft:saturation 1 20 true"; w 8
M0=$(tab_mana 8)
c use-item --hold 1.7 >/dev/null; w 6
same "10K7 a full player pays nothing" "$((M0 - $(tab_mana 8)))" 0
echo "== 10K8: the Dice of Fate becomes a missing relic, bound; with all six a gift roll"
wipe; fighter
hold botania:dice; w 6
chat_on
c use-item >/dev/null; w 8
same "10K8 the dice is used up" "$(inv_count botania:dice)" 0
same "10K8 and became exactly one relic" "$(relics_held)" 1
check "10K8 and the chat says what it rolled" "$(chat_lines 10)" "The dice lands on"
chat_off
cmd "clear @s"
i=10; for r in thor_ring odin_ring loki_ring king_key flugel_eye infinite_fruit; do slot_set $i "botania:$r"; i=$((i + 1)); done
hold botania:dice; w 6
KINDS0=$(c inventory | python3 -c 'import json, sys; print(len(json.load(sys.stdin).get("counts", {})))' 2>/dev/null)
c use-item >/dev/null; w 8
same "10K8 with all six held the dice is still used up" "$(inv_count botania:dice)" 0
KINDS1=$(c inventory | python3 -c 'import json, sys; print(len(json.load(sys.stdin).get("counts", {})))' 2>/dev/null)
between "10K8 and a dice/roll gift arrived (distinct stacks held)" "${KINDS1:-0}" "${KINDS0:-1}" 40
cmd "clear @s"
other_ring 10 odin_ring; slot_set 11 botania:dice; hold botania:dice; w 6
cmd "item replace entity @s hotbar.0 with botania:dice[minecraft:custom_data={soulbindUUID:\"$OTHER\"}]"; w 4; c select 1 >/dev/null
c use-item >/dev/null; w 6
same "10K8 another player's dice does nothing" "$(inv_count botania:dice)" 2
cmd "clear @s"

# ---- Terra tools -------------------------------------------------------------------------------------------------------------
to_slot0(){ # ITEM: move the one stack of ITEM (a crafted result) to hotbar slot 1 and select it
  local n slot=
  for n in $(seq 0 35); do [ "$(slot_item "$n")" = "$1" ] && { slot=$n; break; }; done
  if [ -z "$slot" ]; then no "SETUP $1 is in the inventory" "not found"; return 1; fi
  [ "$slot" = 0 ] || { cmd "item replace entity @s hotbar.0 from entity @s $(slot_name "$slot")"; cmd "item replace entity @s $(slot_name "$slot") with minecraft:air"; }
  c select 1 >/dev/null; w 2
}
mine_here(){ ptp "$1.5" "$((Y + ${3:-0}))" "$(($2 + 2)).5"; w 3; c break "$1" $Y "$2" >/dev/null; w 4; } # X Z [DY]: break the block at X Y Z with the held item
echo "== 10T1: the Terra Blade's full-charge swing fires a burst that deals 8 to the first mob"
wipe; night; fighter
cmd "summon minecraft:zombie $BX.5 $Y $((BZ - 6)).5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"bt_z\"]}"
cmd "summon minecraft:zombie $BX.5 $Y $((BZ - 9)).5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"bt_z2\"]}"
hold botania:terra_sword
ptp "$BX.5" $Y "$((BZ + 3)).5"; w 4
c look-at "$BX.5" "$((Y + 1))" "$((BZ - 5)).5" >/dev/null; w 25
H0=$(heard_count botania:terrablade); D0=$(slot_damage 0)
c mouse left click >/dev/null; w 30
same "10T1 the first zombie lost 8 health" "$(hpof 'type=minecraft:zombie,tag=bt_z')" 12
same "10T1 the burst stopped at it: the zombie behind is unhurt" "$(hpof 'type=minecraft:zombie,tag=bt_z2')" 20
same "10T1 the swing cost 1 durability" "$(($(slot_damage 0) - D0))" 1
heard_once "10T1 the swing sound" botania:terrablade "$H0"
echo "== 10T2, 10K3: the Terra Shatterer: ranks by mana, the toggle, the area by rank and with a Ring of Thor"
slab(){ cmd "fill $((BX - 6)) $((Y - 2)) $((BZ - 6)) $((BX + 6)) $Y $((BZ + 6)) minecraft:stone"; w 2; }
layer(){ count_blocks '^minecraft:stone$' $((BX - 6)) $Y $((BZ - 6)) $((BX + 6)) $Y $((BZ + 6)); }
shatter(){ # LABEL MANA WANT [thor]: a pick of MANA, enabled, breaks the stone at BX Y BZ from above; the top layer loses WANT blocks
  local before after
  wipe; creative; slab
  slot_set 20 minecraft:air; [ "${4:-}" = thor ] && { slot_set 20 botania:thor_ring; w 15; }
  hold "$(with_mana botania:terra_pick "$2")"; w 3
  empty_hand; hold "$(with_mana botania:terra_pick "$2")"
  ptp "$BX.5" "$((Y + 3))" "$BZ.5"; w 4
  c look-at block $BX $Y $BZ up >/dev/null; w 3
  sneak_air; c look-at block $BX $Y $BZ up >/dev/null; w 3
  before=$(layer)
  c break $BX $Y $BZ >/dev/null; w 6
  after=$(layer)
  same "$1" "$((before - after))" "$3"
}
for e in "0:D" "10000:C" "1500000:B" "15000000:A" "150000000:S" "1500000000:SS"; do
  wipe; creative
  hold "$(with_mana botania:terra_pick "${e%%:*}")"; w 3
  same "10T2 mana ${e%%:*} is rank ${e#*:}" "$(kv rank "$(self_info)")" "${e#*:}"
done
wipe; creative
hold "$(with_mana botania:terra_pick 0)"; w 3; sneak_air
same "10T2 a rank D pick cannot be enabled" "$(kv enabled "$(self_info)")" false
hold "$(with_mana botania:terra_pick 1500000)"; w 3; sneak_air
same "10T2 a rank B pick toggles on with sneak and use" "$(kv enabled "$(self_info)")" true
sneak_air
same "10T2 and off again" "$(kv enabled "$(self_info)")" false
shatter "10T2 rank C breaks 1 block (range 0)" 10000 1
shatter "10T2 rank B breaks 3 x 3" 1500000 9
shatter "10T2 rank A breaks 5 x 5" 15000000 25
shatter "10T2 rank S breaks 7 x 7" 150000000 49
shatter "10K3 rank B with a Ring of Thor counts as A: 5 x 5" 1500000 25 thor
echo "  layers below the clicked one after the last break (informational): $(count_blocks '^minecraft:stone$' $((BX - 6)) $((Y - 1)) $((BZ - 6)) $((BX + 6)) $((Y - 1)) $((BZ + 6)))/169"
wipe; creative
hold "$(with_mana botania:terra_pick 1500000)"; w 3; sneak_air
M0=$(slot_mana 0); w 20
between "10T2 an enabled rank B pick drains its level in mana per tick (about 40 over 20 ticks)" "$((M0 - $(slot_mana 0)))" 30 60
sneak_air
echo "  (rank B drain is read with the pick enabled; the toggle sound botania:terra_pick_mode is not asserted)"
wipe; creative
put botania:mana_pool $BX $BZ; bmana $BX $BZ 100000
hold botania:twig_wand; click_top $BX $BZ sneak; home
same "10T2 SETUP the pool outputs" "$(parse outputting "$(info $BX $BZ)")" true
drop_with "$Y.6" botania:terra_pick '"botania:mana_item":{mana:0}' $BX $BZ; w 40
between "10T2 a pool charges a dropped pick" "$(data_value entity '@e[type=minecraft:item,limit=1]' 'Item.components."botania:mana_item".mana')" 1 100000
skip "10T2 rarity (UNCOMMON, RARE, EPIC by rank) and the four models: visual"
echo "== 10T3: the mana-upgrade recipe keeps the tablet's mana; tipping makes it delete disposable drops"
wipe; creative; survival
craft_cells 10T3 "the mana upgrade" botania:terra_pick 1 "100=botania:terrasteel_ingot" "101=botania:mana_tablet[botania:mana_item={mana:500000}]" "102=botania:terrasteel_ingot" \
  "103=botania:terrasteel_ingot" "104=botania:livingwood_twig" "105=botania:terrasteel_ingot" "107=botania:livingwood_twig"
same "10T3 the Shatterer carries the tablet's 500000 mana" "$(slot_mana botania:terra_pick)" 500000
wipe; survival
slot_set 0 botania:terra_pick; c select 1 >/dev/null; w 2
cmd "setblock $BX $Y $BZ minecraft:stone"; w 2
mine_here $BX $BZ
same "10T3 control: an untipped pick's stone drops cobblestone" "$(held_and_dropped minecraft:cobblestone 12)" 1
wipe; survival
craft_cells 10T3 "tipping" botania:terra_pick 1 "100=botania:terra_pick[botania:mana_item={mana:777}]" "101=botania:elementium_pickaxe"
to_slot0 botania:terra_pick
check "10T3 the readout says tipped" "$(self_info)" "tipped true"
cmd "setblock $BX $Y $BZ minecraft:stone"; w 2
mine_here $BX $BZ
same "10T3 a tipped pick deletes the cobblestone" "$(held_and_dropped minecraft:cobblestone 12)" 0
echo "== 10T4: the Terra Truncator fells a tree and a 40-log row stops 32 out"
wipe; survival
cmd "fill $((BX - 2)) $((Y + 4)) $((BZ - 2)) $((BX + 2)) $((Y + 6)) $((BZ + 2)) minecraft:oak_leaves[persistent=true]"
cmd "fill $BX $Y $BZ $BX $((Y + 5)) $BZ minecraft:oak_log"; w 2
TREE='^minecraft:oak_(log|leaves)$'
N0=$(count_blocks "$TREE" $((BX - 3)) $Y $((BZ - 3)) $((BX + 3)) $((Y + 8)) $((BZ + 3)))
hold botania:terra_axe
mine_here $BX $BZ
w 40
between "10T4 a whole tree stood (logs and leaves counted)" "$N0" 40 200
same "10T4 and every log and leaf of it fell" "$(count_blocks "$TREE" $((BX - 3)) $Y $((BZ - 3)) $((BX + 3)) $((Y + 8)) $((BZ + 3)))" 0
cmd "fill 2 $Y 6 41 $Y 6 minecraft:oak_log"; w 2
mine_here 2 6
w 60
R=$(count_blocks '^minecraft:oak_log$' 2 $Y 6 41 $Y 6)
between "10T4 of a 40-log row 30 to 34 fell (start range 32)" "$((40 - R))" 30 34
skip "10T4 the pace of 10 blocks per tick is not observable without freezing the client's break"
echo "== 10T5: tier stats and mana repair"
wipe; survival; fighter
hold botania:terra_sword; w 3
float_between "10T5 the Terra Blade's attack damage (3 + 4 + 1)" "$(attr_value minecraft:attack_damage)" 7 9
tablet 8 100000
slot_set 2 "botania:terra_axe[minecraft:damage=100]"; w 2
w 160
between "10T5 an inventory tablet repairs a damaged Truncator" "$(slot_damage 2)" 0 99
same "10T5 at 200 mana per point (twice the wear cost)" "$((100000 - $(tab_mana 8)))" "$((200 * (100 - $(slot_damage 2))))"

# ---- Terrasteel armour and the wills -----------------------------------------------------------------------------------------
echo "== 10A1: terrasteel armour: stats and the four upgrade recipes keep enchantments and damage"
wipe; creative
wear terrasteel; w 4
same "10A1 the full set gives armour 20" "$(attr_value minecraft:armor)" 20
same "10A1 toughness 12 (3 a piece)" "$(attr_value minecraft:armor_toughness)" 12
float_between "10A1 and knockback resistance 1.0 (defence / 20 a piece)" "$(attr_value minecraft:knockback_resistance)" 0.99 1.01
for e in "helmet:spring" "chestplate:summer" "leggings:autumn" "boots:winter"; do
  wipe; survival
  piece=${e%%:*}; rune=${e#*:}
  craft_cells 10A1 "terrasteel_$piece from the manasteel piece" "botania:terrasteel_$piece" 1 "100=botania:livingwood_twig" "101=botania:rune_$rune" "102=botania:livingwood_twig" \
    "103=botania:terrasteel_ingot" "104=botania:manasteel_${piece}[minecraft:enchantments={\"minecraft:protection\":3},minecraft:damage=11]" "105=botania:terrasteel_ingot" "107=botania:terrasteel_ingot"
  check "10A1 the $piece keeps Protection III" "$(slot_data "botania:terrasteel_$piece" '.components."minecraft:enchantments"')" "protection"
  same "10A1 and its 11 damage" "$(slot_damage "botania:terrasteel_$piece")" 11
done
wipe; survival; fighter
wear terrasteel
slot_set 2 "botania:terrasteel_chestplate[minecraft:damage=100]"
cmd "item replace entity @s armor.chest with botania:terrasteel_chestplate[minecraft:damage=100]"; tablet 8 100000; w 200
between "10A1 a worn piece repairs from the inventory tablet (damage left of 100)" "$(slot_damage 102)" 0 99
wipe; creative
cmd "summon minecraft:armor_stand $BX.5 $Y $((BZ - 6)).5 {ShowArms:1b}"; w 3
for e in head:helmet chest:chestplate legs:leggings feet:boots; do cmd "item replace entity @e[type=minecraft:armor_stand,limit=1] armor.${e%%:*} with botania:terrasteel_${e#*:}"; done
cmd "item replace entity @e[type=minecraft:armor_stand,limit=1] weapon.mainhand with botania:terra_sword"; w 4
ptp "$BX.5" $Y "$((BZ - 2)).5"; w 4; c look-at "$BX.5" "$((Y + 1)).2" "$((BZ - 6)).5" >/dev/null 2>&1; w 6
hud; shot s10-terrasteel.png; hud
skip "10A1 visual: TerrasteelArmorModel on an armour stand (tests/results/s10-terrasteel.png)"
echo "== 10A2: the set bonus: 20 % discount, regeneration, 10 mana every 10 ticks to mana items"
wipe; cmd "difficulty easy"; fighter
tablet 8
slot_set 0 botania:infinite_fruit; c select 1 >/dev/null
starve
M0=$(tab_mana 8); c use-item --hold 1.7 >/dev/null; w 6
S0=$((M0 - $(tab_mana 8)))
starve
wear terrasteel; c select 1 >/dev/null; w 4
G0=$(gametime); M0=$(tab_mana 8); c use-item --hold 1.7 >/dev/null; w 6
S1=$((M0 - $(tab_mana 8)))
GAIN=$((($(gametime) - G0) / 10 * 10)) # the set's own 10 mana per 10 ticks, from the ticks that passed
same "10A2 control: the fruit costs whole 500s" "$((S0 % 500))" 0
R=$(((S1 + GAIN) % 400)); [ "$R" -ge 375 ] && R=$((R - 400))
between "10A2 with the set it costs whole 400s (20 % off), within the set's own gain of $GAIN (net $S1, remainder $R)" "$R" -25 25
between "10A2 and it ran" "$S1" 300 100000
cmd "clear @s"; tablet 8 0; wear terrasteel; w 100
between "10A2 a tablet in the inventory gains 10 mana every 10 ticks (about 100 in 100)" "$(tab_mana 8)" 70 130
cmd "clear @s"; wipe; cmd "difficulty easy"; fighter
cmd "effect give @s minecraft:hunger 3 255 true"; w 50; cmd "effect clear @s"
FOOD=$(data_value entity @s foodLevel)
cmd "damage @s 50 minecraft:generic"; H0=$(php); w 170
same "10A2 control: no set, no healing" "$(php)" "$H0"
if isnum "${FOOD:-}" && [ "$FOOD" -ge 1 ] && [ "$FOOD" -le 17 ]; then
  wear terrasteel; H0=$(php); w 170
  between "10A2 with the set it heals 1 every 80 ticks (food $FOOD)" "$(($(php) - H0))" 1 4
else
  skip "10A2 regeneration: food could not be set between 1 and 17 (read ${FOOD:-nothing})"
fi
skip "10A2 the set tooltip (Will of the Ancients) is drawn client side"
echo "== 10A3: wills attach to the helmet, one of each, and act on a critical hit"
attach(){ # WILL: the helmet in hotbar.0 and the will through the table
  slot_set 1 "botania:ancient_will_$1"
  ptp "$CTX.5" $Y "$((CTZ + 2)).5"; w 3
  c look-at block "$CTX" $Y "$CTZ" >/dev/null; w 2
  open_block "$CTX" "$CTZ" inventory 10A3 "the crafting table" || return
  c click-slot 0 >/dev/null; c click-slot 100 >/dev/null
  c click-slot 1 >/dev/null; c click-slot 101 >/dev/null
  w 2; c click-slot 200 shift >/dev/null; w 2; c close >/dev/null; w 2
  to_slot0 botania:terrasteel_helmet
}
wipe; survival; table
slot_set 0 botania:terrasteel_helmet
attach dharok
check "10A3 the helmet lists Dharok" "$(self_info)" "[Dd]harok"
attach karil
check "10A3 and Karil" "$(self_info)" "[Kk]aril"
attach dharok
same "10A3 a second Dharok is not added (one of each)" "$(self_info | grep -oi dharok | wc -l)" 1
cmd "item replace entity @s armor.head from entity @s hotbar.0"; cmd "item replace entity @s hotbar.0 with minecraft:air"
slot_set 102 botania:terrasteel_chestplate; slot_set 101 botania:terrasteel_leggings; slot_set 100 botania:terrasteel_boots
fighter_keep(){ cmd "attribute @s minecraft:max_health base set 1000"; }
fighter_keep
night
crit_attempt(){ # a zombie below, the player falling onto it: whether the zombie carries Wither
  cmd "kill @e[type=minecraft:zombie]"
  cmd "summon minecraft:zombie $BX.5 $Y $BZ.5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"bt_z\"]}"
  hold minecraft:diamond_sword; w 2
  ptp "$BX.5" "$((Y + 3))" "$BZ.5"
  c look-at "$BX.5" "$((Y + 1))" "$BZ.5" >/dev/null
  for _ in 1 2 3 4 5 6; do c mouse left click >/dev/null; w 2; done
  with_effect "type=minecraft:zombie" wither
}
cmd "summon minecraft:zombie $BX.5 $Y $BZ.5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"bt_z\"]}"
hold minecraft:diamond_sword; ptp "$BX.5" $Y "$((BZ + 2)).5"; w 4
c look-at "$BX.5" "$((Y + 1))" "$BZ.5" >/dev/null; w 24
c mouse left click >/dev/null; w 4
same "10A3 control: a standing blow gives no Wither (not a critical hit)" "$(with_effect "type=minecraft:zombie" wither)" 0
GOT=0
for _ in 1 2 3 4; do GOT=$(crit_attempt); [ "$GOT" = 1 ] && break; done
same "10A3 a critical hit with Karil gives the zombie Wither (up to 4 falls tried)" "$GOT" 1
skip "10X7 will effects ride the attack record: the critical-hit event's own attacker is not observable"

# ---- 10L1: the Lexica --------------------------------------------------------------------------------------------------------
echo "== 10L1: the slice-10 Lexica entries, the Gaia spreader pages and the two apothecary pages"
wipe; creative
ENTRIES=assets/botania/lexicon/entries
BOOK10=(alfhomancy/gaia_ritual alfhomancy/gaia_ritual_hardmode alfhomancy/relics alfhomancy/relic_info alfhomancy/thor_ring alfhomancy/odin_ring
        alfhomancy/loki_ring alfhomancy/king_key alfhomancy/flugel_eye alfhomancy/infinite_fruit tools/terra_sword tools/terra_pick tools/terra_axe tools/terrasteel_armor)
same "10L1 14 slice-10 entries" "${#BOOK10[@]}" 14
for e in "${BOOK10[@]}"; do
  if [ -f "$ENTRIES/$e.json" ]; then ok "10L1 the book ships $e"; else no "10L1 the book ships $e" "$ENTRIES/$e.json is missing"; fi
done
check "10L1 the dreamwood spreader entry has the Gaia spreader pages" "$(cat "$ENTRIES/mana/dreamwood_spreader.json" 2>/dev/null)" "gaia"
for e in dandelifeon shulk_me_not; do
  check "10L1 the $e entry has its apothecary recipe page" "$(cat "$ENTRIES/generating_flowers/$e.json" 2>/dev/null)" "petal_apothecary"
done
nocheck "10L1 no book file was skipped at load" "$(grep -F '[botania] lexicon:' "$GAMELOG")" "skipped"
for e in "${BOOK10[@]}"; do
  [ -f "$ENTRIES/$e.json" ] && book_entry 10L1 s10 "${e%/*}" "${e#*/}"
done
book_entry 10L1 s10 mana dreamwood_spreader
c close >/dev/null 2>&1; w 6
skip "10L1 visual: jar text, the ritual multiblock page as text and the Gaia spreader pages (tests/results/s10-book-*.png)"

# ---- The differences ---------------------------------------------------------------------------------------------------------
echo "== 10X: the deliberate differences that can be observed"
same "10X5 no Guardian, relic or rank advancement ships" "$(find data/botania/advancement -name '*gaia*' -o -name '*relic*' -o -name '*rank*' -o -name '*doppleganger*' 2>/dev/null | wc -l)" 0
for it in flight_tiara star_sword thunder_sword ender_air_bottle; do
  check "10X8 botania:$it is not in this slice" "$(say "give @s botania:$it")" '"success": *false'
done
for f in gaia_guardian gaia_guardian_2; do
  if [ -f "data/botania/loot_table/$f.json" ]; then
    nocheck "10X9 $f carries no custom loot condition or function" "$(cat "data/botania/loot_table/$f.json")" "killed_by_player\|true_guardian_killer\|bind_uuid"
  else
    no "10X9 $f loot table exists" "data/botania/loot_table/$f.json is missing"
  fi
done
skip "10X2 the doppleganger core shader is not available to a mod (G4): the model draws without it"
skip "10X7 will effects ride the attack record, not the critical hit's own attacker: not observable"

# ---- Phase 2: a Guardian and an orphan boss bar over a save and reload -----------------------------------------------------
echo "== 10G8: the boss bar survives a save and reload mid-fight; a stray botania:gaia_ bar is swept"
arena; ritual botania:terrasteel_ingot
frozen; step 165; hit 20; step 2; thaw
cmd "bossbar add botania:gaia_00000000-0000-0000-0000-000000000000 \"Orphan\""
HP0=$(hpof "type=$GG")
echo "  before the restart: Guardian health $HP0, bars: $(bar_count 'Guardian of Gaia') Guardian, $(bar_count 'Orphan') orphan"
w 5
save_and_relaunch
w 40
c options-set chatVisibility 2 >/dev/null
same "10G8 the Guardian is back after the reload" "$(guardians)" 1
same "10G8 with exactly one boss bar of its own" "$(bar_count 'Guardian of Gaia')" 1
same "10G8 and the orphan bar was swept" "$(bar_count 'Orphan')" 0
between "10G8 it kept its health" "$(hpof "type=$GG")" $((HP0 - 5)) $((HP0 + 40))
same "10G8 and its state (mobSpawnTicks 900, Guardian I)" "$(gx mobSpawnTicks)/$(gx hardMode)" 900/false
cmd "kill @e[type=$GG]"; w 10
same "10G8 killed, its bar is removed" "$(bar_count 'Guardian of Gaia')" 0
nocheck "10D1 no missing botania texture over the whole run" "$(grep -i "missing texture" "$GAMELOG" | grep -i botania)" "botania"
c options-set chatVisibility 0 >/dev/null
shutdown
ingame_finish
