# Botania for Sunrise

A port of [Botania](https://github.com/VazkiiMods/Botania), created by **Vazkii**, to
[Sunrise](https://github.com/sunrise-org/sunrise) (Minecraft: Java Edition 26.3 rewritten in Rust), as a native
`.smod`. It is ported from AdLf0208's [Horizon port](https://github.com/AdLf0208/botania) of Botania 1.20.1-456.
**This project is an alteration of Botania, not Botania itself**, and it is not endorsed by Botania's authors.
Licence: the Botania License ([`LICENSE`](LICENSE), [`NOTICE`](NOTICE)).

## Slices 1–4: the mana loop, burst entity, materials, Wand of the Forest and Lexica Botania

| Feature | Behaviour (from the Horizon port and Botania 1.20.1-456) |
|---|---|
| Endoflame (`botania:endoflame`) | Burns a dropped fuel item in a 7×7×7 box for `min(32000, burn time) / 2` ticks, making 3 mana every 2 ticks into a 300-mana buffer. Binds once on its first tick to the nearest Mana Spreader within 6 blocks; the Wand of the Forest can rebind it. |
| Mana Spreader (`botania:mana_spreader`) | Holds 1,000 mana and pulls mana from adjacent pools (except its own receiver). Fires a 160-mana burst entity (`botania:mana_burst`) at 0.2 blocks a tick to the first receiver on its traced path, other spreaders included; walls stop it. A burst loses 4 mana a tick from flight tick 60, leaves a green wisp trail, and spawns impact wisps and a sparkle on stop. Rendered with a body turned to its aim and a rotating, bobbing core. |
| Mana Pool (`botania:mana_pool`) | Holds 1,000,000 mana and drives redstone comparators (0 empty, 1–15 with mana). Infuses thrown items (one per tick while mana lasts, without re-infusing outputs) via 7 infusion recipes into Manasteel Ingot/Block, Mana Pearl, Mana Diamond/Block and Mana Powder (the Manasteel Nugget is crafted from an ingot). |
| Petal Apothecary (`botania:apothecary_default`) | Fills from a thrown water or lava bucket (returning an empty bucket; lava ignites thrown items). In water, accepts up to 16 thrown items (one per slot), crafts the Pure Daisy and Endoflame when a seed is thrown, refills from the last recipe or returns the last item on empty-hand click, drives comparators (15 with water, 0 otherwise), and drops itself and its contents on a player break. |
| Pure Daisy (`botania:pure_daisy`) | Scans its 8 horizontal neighbours in order, converting stone to livingrock, logs to livingwood logs (keeping axis) and the vanilla conversions (netherrack, soul sand, ice, packed ice, water, end stone) in 1,193–1,200 ticks per cell, with timers surviving save/reload. |
| Mystical flowers, petals & Floral Fertilizer | 16 colours of mystical flowers, tall flowers (grown with bone meal), petals (which place buried petals), petal blocks, and Floral Fertilizer (places 3–4 mystical flowers within x/z ±3, y ±2). One-colour flower patches generate in overworld chunks (excluding mushroom fields). |
| Livingrock & livingwood families | 37 livingrock and livingwood blocks (slabs, stairs, walls, bricks, planks, fence, fence gate, logs and stripped variants via axe), dropping and crafting/stonecutting as in the jar. |
| Wand of the Forest (`botania:twig_wand`) | Crafted from three Livingwood Twigs and two mystical petals (keeping their colours on the top and bottom tips). Sneak-right-click air toggles Bind Mode / Function Mode. Bind Mode binds Endoflames to spreaders (within 6 blocks) and aims spreaders at a target block, drawing a rainbow bind beam when a bind succeeds; Function Mode aims a spreader from a clicked face. In either mode, sneak-click rotates rotatable blocks and toggles a Mana Pool's `outputting` flag (saved; no effect until mana items ship). Holding the wand shows the mana HUD on pools, spreaders and Endoflames. |
| Lexica Botania (`botania:lexicon`) | Simple built-in guidebook (no external book dependency) crafted from a book and any sapling, with 3 categories and 11 entries covering the shipped mana loop, flowers, apothecary, Pure Daisy, wand and their recipes, with Patchouli-matched page layout and resizing. |
| Recipes & stews | 195 recipes (crafting, smelting, stonecutting, `twig_wand`, apothecary, infusion, Pure Daisy, and 16 mystical-flower suspicious stews with 4 s per-colour effects), including the slice-1 blocks, recipe awards on apothecary/infusion crafts, and vanilla recipe book entries. |

Slice 2 adds the `botania:mana_burst` entity with green wisp trail and impact particles, pool comparator output, spreaders pulling from adjacent pools, and the rotating spreader core renderer. Slice 3 adds the Petal Apothecary, the Pure Daisy, Mana Pool infusion and 7 infusion recipes, the 16 mystical flowers, double flowers, petals, petal blocks, buried petals and Floral Fertilizer, overworld flower worldgen, the livingrock and livingwood families, and 192 crafting recipes and mystical-flower stews. Slice 4 adds the Wand of the Forest (binding, aiming, block rotation, HUD, rainbow bind beam and petal-coloured crafting), Livingwood Twigs, and the built-in Lexica Botania.

What is and isn't at parity: [`PARITY.md`](PARITY.md). Plan and later slices: [`docs/plan.md`](docs/plan.md).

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
```

Pinned to Sunrise Dev 2026-12-02 (`814d486`).
