# Botania for Sunrise

A port of [Botania](https://github.com/VazkiiMods/Botania), created by **Vazkii**, to
[Sunrise](https://github.com/sunrise-org/sunrise) (Minecraft: Java Edition 26.3 rewritten in Rust), as a native
`.smod`. It is ported from AdLf0208's [Horizon port](https://github.com/AdLf0208/botania) of Botania 1.20.1-456.
**This project is an alteration of Botania, not Botania itself**, and it is not endorsed by Botania's authors.
Licence: the Botania License ([`LICENSE`](LICENSE), [`NOTICE`](NOTICE)).

## Slices 1–10: mana loop, all Botania flora, Runic Altar, lenses, sparks, catalysts, Terra Plate, Mana Enchanter, mana items, Manasteel/Manaweave/Elementium/Terrasteel gear, Alfheim, Gaia Guardian I & II, and relics

| Feature | Behaviour (from the Horizon port and Botania 1.20.1-456) |
|---|---|
| Gaia Guardian I & II | **Ritual of Gaia** (Beacon + 4 **Gaia Pylons** + Terrasteel Ingot for Guardian I or **Gaia Spirit Ingot** for Guardian II) summons the **Guardian of Gaia** (`botania:doppleganger`) with its 12-block arena ring, boss bar, teleporting & block-smashing AI, mob-spawn waves, **Magic Landmines**, **Magic Missiles**, Gaia Pixies, and drops (**Gaia Spirit**, runes, materials, **Ancient Wills**, **Dice of Fate**, **Gaia Head**, and both **Gaia Music Discs** — Endure Emptiness & Fight For Quiescence). |
| Relics & Dice of Fate | Soulbound relics dropped via the **Dice of Fate** (`botania:dice`): **Ring of Thor** (expands Terra Shatterer to a full cube +1 rank), **Ring of Odin** (+20 max health, fire extinguish, environmental damage immunities), **Ring of Loki** (cursor selection, multi-place & multi-break with wireframe outlines), **Key of the King's Law** (summons up to 20 exploding **Babylon Weapons**), **Eye of the Flügel** (cross-position teleportation), and **Fruit of Grisaia** (infinite mana-powered food). |
| Terra tools, Terrasteel armour & Ancient Wills | **Terra Blade** (fires mana bursts on swing), **Terra Truncator** (tree-felling swapper, range 32), **Terra Shatterer** (D→SS mana-rank progression, AoE mining up to 9×9 or cube with Ring of Thor, Elementium tipping), **Terrasteel Armour** (custom 64×128 model, 20% discount, passive mana & health regen, `armor_upgrade` preserving enchantments), **6 Ancient Wills** (Ahrim, Dharok, Guthan, Karil, Torag, Verac — attachable to Terrasteel Helmet for critical-hit effects), and the **Gaia Mana Spreader** (640 burst mana, 6,400 capacity). |
| Portal to Alfheim & Elven Trades | **Elven Gateway Core** (`botania:alfheim_portal`) in its 5×5 Livingwood + Glimmering Livingwood frame with 2+ **Natura Pylons** over Mana Pools opens on a Wand click (200,000 mana opening split across pylons, animated swirl BER, light 15) and runs all **15 Elven Trade recipes** (500 mana per trade: Dreamwood, Elementium, Pixie Dust, Dragonstone, Elf Quartz, Alfglass, return trades, and the **Elven Lexica Botania** upgrade; throwing Bread explodes the portal). |
| Elementium gear & Pixies | **Elementium Pickaxe** (voids `disposable` and non-sneaking `semi_disposable` drops), **Shovel** (breaks 2×2 falling-block columns), **Axe** (beheading drops via `elementium_axe_beheading`), **Hoe** (moistens tilled farmland), **Sword** (+pixie chance), and **Shears** (click shearing; held-use area shearing engine-blocked `8T5`). **Elementium Armour** (10% set discount, custom 64×128 winged model, `botania:pixie_spawn_chance` attribute) summons flying **Pixies** (`botania:pixie`) that chase attackers and inflict full-set debuffs; **Mana in a Bottle**'s Pixie Friend effect now spawns a live pixie (`7X4`). |
| Rod of the Bifrost & decorative families | **Rod of the Bifrost** builds temporary 3×3 rainbow bridges for 750 mana (600-tick decay, 600-tick cooldown; proficiency deferred to Slice 13 `8X5`), plus **Permanent Bifrost**, **Bifrost Pane**, **Shimmerrock** & **Shimmerwood**, **Dreamwood** & **Glimmering Livingwood** (26 blocks, 14 axe-stripping pairs, light 12 unstripped / 8 stripped), **Elf Quartz**, **Managlass** and **Alfglass** families. |
| Generating flora (13 flowers) | **Endoflame**, **Hydroangeas**, **Thermalily**, **Gourmaryllis**, **Munchdew**, **Kekimurus**, **Rosa Arcana**, plus Slice 9's **Entropinnyum** (consumes primed TNT; unethical-TNT moving-piston check engine-blocked `9X2`), **Narslimmus** (absorbs naturally spawned slimes & magma cubes), **Spectrolus** (16-colour wool cycle), **Dandelifeon** (Conway's Game of Life over **Cellular Blocks** `botania:cell_block`), **Rafflowsia** (eats placed Botania flowers with streak bonus), and **Shulk Me Not** (shulker-hit mob elimination). Each binds on its first tick to the nearest spreader within 6 blocks. |
| Functional flora (27 flowers) & Manastar | **Jaded Amaranthus**, **Clayconia**, **Hopperhock**, **Bellethorne**, **Daffomill**, **Agricarnation** (`5F4` engine-blocked), plus Slice 9's **Orechid** (16 ore recipes), **Orechid Ignem** (3 nether ore recipes), **Marimorphosis** (8 metamorphic stone recipes), **Loonium** (structure-aware mob spawning with dungeon/chest loot drops across 30 structure configs), **Exoflame** (furnace heating at 1.5× cook speed), **Fallen Kanade**, **Hyacidus**, **Medumone**, **Labellia** (renames items from name tags), **Pollidisiac** (animal breeding), **Rannuncarpus** (block placing with filter block), **Solegnolia** (magnet-suppressing query; caller arrives in Slice 13 `9F12`), **Spectranthemum** (item teleportation), **Tangleberrie**, **Jiyuulia**, **Dreadthorn**, **Bergamute** (halves nearby sounds; vibration occlusion engine-blocked `9X7`), **Bubbell** (underwater dry dome via `botania:fake_air`), **Heisei Dream**, **Tigerseye** (creeper swell suppression engine-blocked `9X6`), **Vinculotus** (redirects enderman teleports; 50-mana charge deferred one tick `9X8`), and the **Manastar** (mana gain/loss indicator). |
| Petite, floating & potted flowers | **10 Petite (chibi)** reduced-range flowers (Agricarnation, Bellethorne, Bubbell, Clayconia, Hopperhock, Jiyuulia, Marimorphosis, Rannuncarpus, Solegnolia, Tangleberrie), **68 Floating Flowers** (waterloggable, bobbing island BER with 10 island textures, snowball → snow island swap, composed item models), **87 Potted Flowers** (right-click potting on vanilla flower pots, pick-block), **16 Shiny Flowers**, **16 Metamorphic Stone & Cobblestone**, **3 Motifs**, and **Pasture Seeds** (`botania:grass_seeds`). |
| Mana Spreaders & lenses | **Mana Spreader** (pauses on redstone), **Pulse Mana Spreader** (fires on redstone rising edge), and **Elven Mana Spreader** (240 burst mana, 1.25× speed, pink burst, 1,000 capacity), pulling from adjacent pools and firing traced burst entities (`botania:mana_burst`) with wisp trails, impact particles and rotating cores. Supports right-click **lenses** (Normal, Velocity, Potency, Resistance, Efficiency, Bounce, Gravity — affecting both live flight and trace), wool padding and scaffolding. |
| Mana Pools & catalysts | **Mana Pool** (1,000,000), **Diluted Mana Pool** (10,000), **Fabulous Mana Pool** (1,000,000, rainbow BER, recipes unlocked in Slice 8), and **The Everlasting Guilty Pool** (creative-only infinite source). Comparators, wand HUD (with Mana Tablet transfer-direction icon), `outputting` mode charging/draining thrown mana items at 1,000 mana/tick, 12 base pool infusion recipes (including Managlass) plus **Alchemy Catalyst** (87 recipes, including `elf_quartz_deconstruct`) and **Conjuration Catalyst** (19 recipes, recipe unlocked in Slice 8) placed beneath a pool. |
| Sparks & Spark Tinkerer | **Mana Spark** (`botania:spark`) attaches above Mana Pools, Terrestrial Agglomeration Plates and Mana Enchanters (via right-click or dispenser), moving up to 1,000 mana/tick across 16 dye-coloured networks with mana-flow wisps, network indicator sparkles, entity rendering and wand HUD. Includes all 4 **Spark Augments** (Dispersive — charges nearby players' mana items at up to 1,000/tick, Dominant, Recessive, Isolated) and the **Spark Tinkerer** (swaps augments with adjacent sparks on redstone rising edge; recipes unlocked in Slice 8). |
| Mana items, rings & consumables | **Mana Tablet** (500,000 mana; creative variant; rendered on player hips), **Mana Mirror** (binds to a Mana Pool via sneak-use, backlog syncing), **Band of Mana** (500,000) and **Greater Band of Mana** (2,000,000, preserving mana on upgrade), **Band of Aura** (+5/50t) and **Greater Band of Aura** (+5/10t) — active from inventory & offhand without a Curios slot (`7X1`), **Biscuit of Totality**, **Mana in a Bottle** (6 swigs, all 15 random effects including Pixie Friend), plus **Mana Infused String**, **Manaweave Cloth**, and the **Mana Quartz** block family. |
| Manasteel tools, Vitreous Pickaxe & armour | **Manasteel Pickaxe** (right-click places torches, incl. wall torches), **Shovel**, **Axe** (right-click places saplings), **Hoe**, **Sword**, **Shears** (full shears actions & drops), and **Vitreous Pickaxe** (drops glass blocks and panes intact) — all paying durability and self-repairing from carried mana. **Manasteel Armour** (10% full-set mana discount) and **Manaweave Robes** (40% full-set discount, freeze-immune; powder-snow walking engine-blocked `7X3`) with mana repair/damage protection and custom 64×128 armour models. |
| Terrestrial Agglomeration Plate & Terrasteel | **Terrestrial Agglomeration Plate** over its 3×3 Livingrock + Lapis Lazuli Block (or Shimmerrock) multiblock accepts Manasteel Ingot + Mana Pearl + Mana Diamond, draws 500,000 mana via sparks (with charging wisps and BER), and crafts **Terrasteel Ingots**, **Terrasteel Nuggets** and **Block of Terrasteel**. |
| Mana Pylon, Natura Pylon & Mana Enchanter | **Mana Pylon** (8 enchanting power, animated BER) and **Natura Pylon** (15 enchanting power, green BER, activates Alfheim portal). **Mana Enchanter** forms from a Lapis Lazuli Block + 6 Mana Pylons + 17 Obsidian (or Crying Obsidian) + 10 mystical flowers on a Wand click, enchants unenchanted items using dropped Enchanted Books without consuming the books, draws mana via sparks, and shows its glowing overlay BER and wand HUD. |
| Runic Altar, 16 runes & player heads | Accepts up to 16 ingredients by hand or drop, matches all 16 rune recipes plus the **Player Head** (`botania:runic_altar_head`, via Name Tag or Written Book skin URL/hash), charges from mana bursts, crafts with Livingrock + Wand (returning input runes), refills last recipe, drives comparators and shows the altar HUD. |
| Petal Apothecary & Pure Daisy | **Petal Apothecary** fills from thrown water/lava buckets, crafts the Pure Daisy, the Endoflame and 12 flora (14 recipes including Kekimurus), refills last recipe, drives comparators and drops contents on break. **Pure Daisy** converts its 8 horizontal neighbours (stone, logs and vanilla conversions) in 1,193–1,200 ticks per cell. |
| Mystical flowers, petals & living families | 16 colours of mystical flowers, tall flowers, petals, buried petals, petal blocks, Floral Fertilizer, Redstone Root, overworld flower worldgen, and 37 livingrock/livingwood blocks. |
| Wands of the Forest (`botania:twig_wand`, `botania:dreamwood_wand`) | Crafted from three Livingwood or Dreamwood Twigs and two mystical petals (keeping their colours on the top and bottom tips). Sneak-right-click air toggles Bind Mode / Function Mode. Bind Mode binds flora and aims spreaders; Function Mode aims spreaders from a clicked face. Both wands work interchangeably on every Botania machine, spark, enchanter, altar and portal, and display the mana HUD. |
| Lexica Botania (`botania:lexicon`) | Built-in guidebook (no external book dependency) crafted from a book and any sapling, upgradeable to the **Elven Lexica** through the Alfheim portal, with 9 categories and 96 entries (including Alfhomancy, Gaia Ritual I & II, all 6 Relics, Terra tools, Terrasteel Armour, Gaia Spreader, and all generating, functional, petite, floating & shiny flora). |
| Recipes & stews | 664 recipes (crafting, smelting, stonecutting, `twig_wand`, `mana_upgrade` / `mana_upgrade_shapeless`, `armor_upgrade`, `ancient_will_attach`, `terra_pick_tipping`, `lens_normal`, 44 apothecary including Dandelifeon & Shulk Me Not, 130 infusion, 8 Pure Daisy, 17 Runic Altar including head crafting, 1 Terra Plate, 15 Elven Trades, 16 Orechid, 3 Orechid Ignem, 8 Marimorphosis, and 16 mystical-flower suspicious stews), with vanilla recipe book entries. |

Slice 10 adds the Gaia Guardian I & II boss fight (`botania:doppleganger`, Ritual of Gaia, Magic Landmines, Magic Missiles, Gaia Pylon, Gaia Head, Gaia Spirit & Gaia Spirit Ingot, both Gaia Music Discs), the Gaia Mana Spreader (640 burst / 6,400 cap), all 6 soulbound Relics & Dice of Fate (Rings of Thor/Odin/Loki, Key of the King's Law + Babylon Weapons, Eye of the Flügel, Fruit of Grisaia), Terra Blade, Terra Truncator, Terra Shatterer (D→SS + tipping), Terrasteel Armour + 6 Ancient Wills, unlocks the Dandelifeon & Shulk Me Not apothecary recipes (`9X1` now Same), and adds 14 Lexica Botania entries (96 total, 664 recipes).

What is and isn't at parity: [`PARITY.md`](PARITY.md). Plan and later slices: [`docs/plan.md`](docs/plan.md), [`docs/slices/roadmap.md`](docs/slices/roadmap.md).

## Upgrading from 0.9

Existing slice-9 worlds load cleanly (`tests/results/ingame-s10-88b9d50-run1.log` / `-run2.log`, phase 0–1 old-save check `10D4`): existing spreaders, pylons, tools, armour, pixies, Mana Tablets and saved mana keep working without interruption, and any orphaned Gaia boss bars are swept on load.

## Upgrading from 0.8

Existing slice-8 worlds load cleanly (`tests/results/oldsave-s8-on-s9-adbf87a.log`, 53/53 checks): existing pools, spreaders, sparks, pylons, enchanters, Terra Plates, Alfheim portals, mana items, Elementium/Manasteel/Manaweave gear and saved mana keep working without interruption.

## Upgrading from 0.7

Existing slice-7 worlds load cleanly (`tests/results/oldsave-s7-on-s8-ef963d1.log`, 53/53 checks): existing pools, spreaders, sparks, pylons, enchanters, Terra Plates, mana items, Manasteel/Manaweave gear and saved mana keep working, and existing Mana in a Bottle items now spawn live Pixies on the Pixie Friend roll.

## Upgrading from 0.6

Existing slice-6 worlds load cleanly (`tests/results/oldsave-s6-on-s7-359e6ab.log`, 41/41 checks): existing pools, spreaders, sparks, pylons, enchanters, Terra Plates and saved mana keep working, existing Mana Pools charge/drain thrown mana items per their `outputting` flag immediately, and existing Dispersive Sparks charge nearby players' mana items.

## Upgrading from 0.5

Existing slice-5 worlds load cleanly (`tests/results/oldsave-s5-on-s6-6538c5a.log`, 21/21 checks): existing pools, spreaders, flowers, altars and saved mana keep working, and existing Mana Pools accept Sparks and Alchemy/Conjuration Catalysts underneath immediately.

## Upgrading from 0.4

Existing slice-4 worlds load cleanly (`tests/results/oldsave-s4-on-s5-1b7a568.log`, 44/44 checks): existing mana loops, bound flowers, spreaders, pools (which gain `manaCap: 1000000` on their first tick) and mid-flight bursts keep working without interruption.

## Upgrading from 0.3

Existing slice-3 worlds load cleanly (`tests/results/oldsave-s3-on-s4-eb6aa0a.log`): existing Endoflames bind on their first tick to the nearest Mana Spreader within 6 blocks, the retired slice-1 `age` NBT key is dropped on save, and pools, spreaders and in-flight bursts keep their state. Empty-hand right-click on a Mana Pool no longer prints mana on the action bar (matching Botania); hold a Wand of the Forest to read the mana HUD instead.

## Upgrading from 0.2

Existing slice-2 worlds load cleanly (`tests/results/oldsave-s2-on-s3-ddcd61f.log`): endoflames (and their burn time), spreaders (mana and aim) and pools keep their state, and running coal loops keep firing. An in-flight burst entity survives the load and lands once (with no second delivery on a later relaunch), and existing pools infuse thrown items immediately.

## Upgrading from 0.1

Existing slice-1 worlds load cleanly: endoflames, spreaders (mana and aim) and pools keep their state. A burst that was in flight in a slice-1 world delivers its saved slice-1 arrival mana (its old 136 mana at 13 blocks) once on load, to the newly traced receiver. If the trace finds none, that mana is lost.

## Build

```sh
cargo test
cargo sunrise-mod build     # target/sunrise-mod/botania.smod
cargo sunrise-mod check
tests/ingame.sh             # slice 1 in game, via sunrise-ctl, offscreen
tests/ingame-s2.sh          # slice 2 in game, via sunrise-ctl, offscreen
tests/ingame-s3.sh          # slice 3 in game, via sunrise-ctl, offscreen
tests/ingame-s4.sh          # slice 4 in game, via sunrise-ctl, offscreen
tests/ingame-s5.sh          # slice 5 in game, via sunrise-ctl, offscreen
tests/ingame-s6.sh          # slice 6 in game, via sunrise-ctl, offscreen
tests/ingame-s7.sh          # slice 7 in game, via sunrise-ctl, offscreen
tests/ingame-s8.sh          # slice 8 in game, via sunrise-ctl, offscreen
tests/ingame-s9.sh          # slice 9 in game, via sunrise-ctl, offscreen
tests/ingame-s10.sh         # slice 10 in game, via sunrise-ctl, offscreen
```

Pinned to Sunrise Dev 2026-12-02 (`814d486`).
