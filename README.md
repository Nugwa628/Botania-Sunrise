# Botania for Sunrise

A port of [Botania](https://github.com/VazkiiMods/Botania), created by **Vazkii**, to
[Sunrise](https://github.com/sunrise-org/sunrise) (Minecraft: Java Edition 26.3 rewritten in Rust), as a native
`.smod`. It is ported from AdLf0208's [Horizon port](https://github.com/AdLf0208/botania) of Botania 1.20.1-456.
**This project is an alteration of Botania, not Botania itself**, and it is not endorsed by Botania's authors.
Licence: the Botania License ([`LICENSE`](LICENSE), [`NOTICE`](NOTICE)).

## Slice 1: the mana loop

| Block | Behaviour (from the Horizon port and Botania 1.20.1-456) |
|---|---|
| Endoflame (`botania:endoflame`) | Burns a dropped fuel item in a 7×7×7 box for `min(32000, burn time) / 2` ticks, making 3 mana every 2 ticks into a 300-mana buffer. Hands its mana to the nearest Mana Spreader within 6 blocks. |
| Mana Spreader (`botania:mana_spreader`) | Holds 1,000 mana. Fires a 160-mana burst at 0.2 blocks a tick toward the first Mana Pool along its aim. A burst loses 4 mana a tick from flight tick 60. |
| Mana Pool (`botania:mana_pool`) | Holds 1,000,000 mana. |

What is and isn't at parity: [`PARITY.md`](PARITY.md). Plan and later slices: [`docs/plan.md`](docs/plan.md).

## Build

```sh
cargo test
cargo sunrise-mod build     # target/sunrise-mod/botania.smod
cargo sunrise-mod check
tests/ingame.sh             # in game, via sunrise-ctl, offscreen
```

Pinned to Sunrise Dev 2026-12-02 (`814d486`).
