# Botania for Sunrise

A port of [Botania](https://github.com/VazkiiMods/Botania), created by **Vazkii**, to
[Sunrise](https://github.com/sunrise-org/sunrise) (Minecraft: Java Edition 26.3 rewritten in Rust), as a native
`.smod`. It is ported from AdLf0208's [Horizon port](https://github.com/AdLf0208/botania) of Botania 1.20.1-456.
**This project is an alteration of Botania, not Botania itself**, and it is not endorsed by Botania's authors.
Licence: the Botania License ([`LICENSE`](LICENSE), [`NOTICE`](NOTICE)).

## Slices 1–2: the mana loop, burst entity and pool polish

| Block | Behaviour (from the Horizon port and Botania 1.20.1-456) |
|---|---|
| Endoflame (`botania:endoflame`) | Burns a dropped fuel item in a 7×7×7 box for `min(32000, burn time) / 2` ticks, making 3 mana every 2 ticks into a 300-mana buffer. Hands its mana to the nearest Mana Spreader within 6 blocks. |
| Mana Spreader (`botania:mana_spreader`) | Holds 1,000 mana and pulls mana from adjacent pools (except its own receiver). Fires a 160-mana burst entity (`botania:mana_burst`) at 0.2 blocks a tick to the first receiver on its traced path, other spreaders included; walls stop it. A burst loses 4 mana a tick from flight tick 60, leaves a green wisp trail, spawns impact wisps and a sparkle on stop, and plays the spreader fire sound. Rendered with a body turned to its aim and a rotating, bobbing core. |
| Mana Pool (`botania:mana_pool`) | Holds 1,000,000 mana and drives redstone comparators (0 empty, 1–15 with mana). |

Slice 2 adds the `botania:mana_burst` entity with green wisp trail and impact particles, the spreader fire sound, pool comparator output, spreaders pulling from adjacent pools, and the rotating spreader core renderer.

What is and isn't at parity: [`PARITY.md`](PARITY.md). Plan and later slices: [`docs/plan.md`](docs/plan.md).

## Upgrading from 0.1

Existing slice-1 worlds load cleanly: endoflames, spreaders (mana and aim) and pools keep their state. A burst that was in flight in a slice-1 world delivers its saved slice-1 arrival mana (its old 136 mana at 13 blocks) once on load, to the newly traced receiver. If the trace finds none, that mana is lost.

## Build

```sh
cargo test
cargo sunrise-mod build     # target/sunrise-mod/botania.smod
cargo sunrise-mod check
tests/ingame.sh             # slice 1 in game, via sunrise-ctl, offscreen
tests/ingame-s2.sh          # slice 2 in game, via sunrise-ctl, offscreen
```

Pinned to Sunrise Dev 2026-12-02 (`814d486`).
