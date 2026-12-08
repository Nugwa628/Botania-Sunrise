# Botania for Sunrise

A port of [Botania](https://github.com/VazkiiMods/Botania), created by **Vazkii**, to
[Sunrise](https://github.com/sunrise-org/sunrise) (Minecraft: Java Edition 26.3 rewritten in Rust), as a native
`.smod`. It is ported from AdLf0208's [Horizon port](https://github.com/AdLf0208/botania) of Botania 1.20.1-456.
**This project is an alteration of Botania, not Botania itself**, and it is not endorsed by Botania's authors.
Licence: the Botania License ([`LICENSE`](LICENSE), [`NOTICE`](NOTICE)).

## Slices 1–7: mana loop, flora, Runic Altar, lenses, sparks, catalysts, Terra Plate, Mana Enchanter, mana items & Manasteel/Manaweave gear

| Feature | Behaviour (from the Horizon port and Botania 1.20.1-456) |
|---|---|
| Generating flora (7 flowers) | **Endoflame** (burns dropped fuel), **Hydroangeas** (water, rain delay, 72,000-tick decay), **Thermalily** (lava, variable cooldown, comparator), **Gourmaryllis** (dropped food, 6-food history & streak), **Munchdew** (exposed leaves, cooldown), **Kekimurus** (cake slices; ships without apothecary recipe until Alfheim), and **Rosa Arcana** (player XP, XP orbs, item disenchanting). Each binds on its first tick to the nearest spreader within 6 blocks. |
| Functional flora (6 flowers) | **Jaded Amaranthus** (spawns mystical flowers), **Clayconia** (sand to clay balls), **Hopperhock** (moves dropped items into adjacent inventories with item-frame filters and wand filter cycling), **Bellethorne** (magic damage to non-player mobs), **Daffomill** (pushes items along its facing; sneak-wand turns it), and **Agricarnation** (binds, draws mana and shows HUD; plant growth is engine-blocked on three unexposed Sunrise SDK reads — see `PARITY.md` 5F4). Each binds on its first tick to the nearest Mana Pool within 10 blocks. |
| Mana Spreaders & lenses | **Mana Spreader** (pauses on redstone) and **Pulse Mana Spreader** (fires on redstone rising edge), holding 1,000 mana, pulling from adjacent pools, and firing traced burst entities (`botania:mana_burst`) with wisp trails, impact particles and rotating cores. Supports right-click **lenses** (Normal, Velocity, Potency, Resistance, Efficiency, Bounce, Gravity — affecting both live flight and trace), wool padding and scaffolding. |
| Mana Pools & catalysts | **Mana Pool** (1,000,000), **Diluted Mana Pool** (10,000), **Fabulous Mana Pool** (1,000,000, rainbow BER; ships without recipe until Alfheim), and **The Everlasting Guilty Pool** (creative-only infinite source). Comparators, wand HUD (with Mana Tablet transfer-direction icon), `outputting` mode charging/draining thrown mana items at 1,000 mana/tick, 11 base pool infusion recipes (Manasteel, Mana Pearl, Mana Diamond, Mana Powder, Mana Infused String, Mana Quartz, Biscuit of Totality, Mana in a Bottle) plus **Alchemy Catalyst** (86 recipes) and **Conjuration Catalyst** (19 recipes; ships without recipe until Alfheim) placed beneath a pool. |
| Sparks & Spark Tinkerer | **Mana Spark** (`botania:spark`) attaches above Mana Pools, Terrestrial Agglomeration Plates and Mana Enchanters (via right-click or dispenser), moving up to 1,000 mana/tick across 16 dye-coloured networks with mana-flow wisps, network indicator sparkles, entity rendering and wand HUD. Includes all 4 **Spark Augments** (Dispersive — charges nearby players' mana items at up to 1,000/tick, Dominant, Recessive, Isolated) and the **Spark Tinkerer** (swaps augments with adjacent sparks on redstone rising edge; augments and Tinkerer ship without recipes until Alfheim). |
| Mana items, rings & consumables | **Mana Tablet** (500,000 mana; creative variant; rendered on player hips), **Mana Mirror** (binds to a Mana Pool via sneak-use, backlog syncing), **Band of Mana** (500,000) and **Greater Band of Mana** (2,000,000, preserving mana on upgrade), **Band of Aura** (+5/50t) and **Greater Band of Aura** (+5/10t) — active from inventory & offhand without a Curios slot (`7X1`), **Biscuit of Totality**, **Mana in a Bottle** (6 swigs, 14 random effects + Pixie no-op until Slice 8), plus **Mana Infused String**, **Manaweave Cloth**, and the **Mana Quartz** block family. |
| Manasteel tools, Vitreous Pickaxe & armour | **Manasteel Pickaxe** (right-click places torches), **Shovel**, **Axe** (right-click places saplings), **Hoe**, **Sword**, **Shears** (full shears actions & drops), and **Vitreous Pickaxe** (drops glass blocks and panes intact) — all paying durability and self-repairing from carried mana. **Manasteel Armour** (10% full-set mana discount) and **Manaweave Robes** (40% full-set discount, freeze-immune; powder-snow walking engine-blocked `7X3`) with mana repair/damage protection and custom 64×128 armour models. |
| Terrestrial Agglomeration Plate & Terrasteel | **Terrestrial Agglomeration Plate** over its 3×3 Livingrock + Lapis Lazuli Block multiblock accepts Manasteel Ingot + Mana Pearl + Mana Diamond, draws 500,000 mana via sparks (with charging wisps and BER), and crafts **Terrasteel Ingots**, **Terrasteel Nuggets** and **Block of Terrasteel**. |
| Mana Pylon & Mana Enchanter | **Mana Pylon** (animated rotating crystal/ring BER, 8 enchanting power for vanilla enchanting tables, server particles when driving an enchanter). **Mana Enchanter** forms from a Lapis Lazuli Block + 6 Mana Pylons + 17 Obsidian (or Crying Obsidian) + 10 mystical flowers on a Wand click, enchants unenchanted items using dropped Enchanted Books without consuming the books, draws mana via sparks, and shows its glowing overlay BER and wand HUD. |
| Runic Altar & 16 runes | Accepts up to 16 ingredients by hand or drop, matches all 16 rune recipes, charges from mana bursts, crafts with Livingrock + Wand of the Forest (returning input runes), refills last recipe, drives comparators and shows the altar HUD. |
| Petal Apothecary & Pure Daisy | **Petal Apothecary** fills from thrown water/lava buckets, crafts the Pure Daisy, the Endoflame and 11 slice-5 flowers (13 recipes), refills last recipe, drives comparators and drops contents on break. **Pure Daisy** converts its 8 horizontal neighbours (stone, logs and vanilla conversions) in 1,193–1,200 ticks per cell. |
| Mystical flowers, petals & living families | 16 colours of mystical flowers, tall flowers, petals, buried petals, petal blocks, Floral Fertilizer, Redstone Root, overworld flower worldgen, and 37 livingrock/livingwood blocks. |
| Wand of the Forest (`botania:twig_wand`) | Crafted from three Livingwood Twigs and two mystical petals (keeping their colours on the top and bottom tips). Sneak-right-click air toggles Bind Mode / Function Mode. Bind Mode binds flora and aims spreaders (drawing a rainbow bind beam on a successful bind); Function Mode aims spreaders from a clicked face. In either mode, sneak-click rotates rotatable blocks and toggles a Mana Pool's `outputting` flag (charging vs draining thrown mana items). Holding the wand shows the mana HUD. |
| Lexica Botania (`botania:lexicon`) | Simple built-in guidebook (no external book dependency) crafted from a book and any sapling, with 7 categories and 43 entries covering the shipped mana loop, generating & functional flora, apothecary, Pure Daisy, Runic Altar, spreaders, lenses, pools, catalysts, sparks, Terra Plate, Mana Pylon, Mana Enchanter, mana items, rings, Manasteel/Manaweave gear, wand and their recipes, with Patchouli-matched layout, resizing and multi-spread index paging. |
| Recipes & stews | 386 recipes (crafting, smelting, stonecutting, `twig_wand`, `mana_upgrade` / `mana_upgrade_shapeless`, `lens_normal`, 13 apothecary, 116 infusion including 105 catalyst recipes, 8 Pure Daisy, 16 Runic Altar, 1 Terra Plate, and 16 mystical-flower suspicious stews), with vanilla recipe book entries. |

Slice 7 adds the Mana Item contract (`botania:mana_item`), Mana Tablet, Mana Mirror, Bands of Mana & Aura, Mana Pool `outputting` charging/draining & HUD tablet icon, Dispersive Spark player charging, Manasteel tools & Vitreous Pickaxe, Manasteel & Manaweave armour with custom 64×128 models, Mana in a Bottle, Biscuit of Totality, Mana Infused String & Mana Quartz blocks, and 7 new Lexica Botania entries across 2 new categories (`tools`, `baubles`).

What is and isn't at parity: [`PARITY.md`](PARITY.md). Plan and later slices: [`docs/plan.md`](docs/plan.md), [`docs/slices/roadmap.md`](docs/slices/roadmap.md).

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
```

Pinned to Sunrise Dev 2026-12-02 (`814d486`).
