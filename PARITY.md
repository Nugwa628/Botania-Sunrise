# PARITY — Botania for Sunrise, slice 1 (the mana loop)

Baseline: AdLf0208's Horizon port 0.2.0 (`0e2c4b6`), and behind it Botania 1.20.1-456. One row per behaviour.
Status is exactly one of **Same** / **deliberate difference** / **engine-blocked** / **missing** / **untested**.
**Same** needs an in-game run on this port, cited in the Evidence column. A unit test alone leaves a row
**untested**. Untested rows count against parity.

Pin: Sunrise Dev 2026-12-02 `814d486`. Parity line: **0 / 38 Same** (scaffold: no in-game run yet).

## Content and registration

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|
| C1 | `botania:endoflame` block + item register, `/give` works | Horizon e2e | untested | — |
| C2 | `botania:mana_spreader` block + item register, `/give` works | Horizon e2e | untested | — |
| C3 | `botania:mana_pool` block + item register, `/give` works | Horizon e2e | untested | — |
| C4 | Each block places and shows its Botania model and texture (no missing-texture cube) | jar models | untested | — |
| C5 | Each block drops itself (loot tables, 26.3 `condition` form) | Horizon CONTENT.md | untested | — |
| C6 | Endoflame: poppy template, no collision, flower soil | `copy(POPPY)` | untested | — |
| C7 | Spreader: 2..14 box shape, hardness 2, wood sound, axe | `copy(livingwood)` | untested | — |
| C8 | Pool: 0..8 half-height collision, strength (2, 10), stone sound, pickaxe, needs tool | `copy(livingrock)` | untested | — |
| C9 | English names from the jar's lang | jar lang | untested | — |

## Endoflame

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|
| E1 | No fuel → 0 mana | Horizon e2e | untested | — |
| E2 | Dropped dirt is not consumed (not fuel) | Horizon e2e | untested | — |
| E3 | Picks fuel from a 7×7×7 box (range 3); fuel outside is ignored | upstream `RANGE` 3 | untested | — |
| E4 | One coal → 800 burn ticks (`min(32000, burn)/2`; Horizon measured 771-778 in game) | upstream / Horizon e2e | untested | — |
| E5 | 3 mana every 2nd tick while burning (1197 from one coal from empty) | upstream | untested | — |
| E6 | Buffer caps at 300; with no spreader in 6 blocks it fills to 300 and stops | Horizon e2e | untested | — |
| E7 | Refuses items with a crafting remainder (lava bucket) and the spreader item | upstream | untested | — |
| E8 | Takes one item from a stack (stack shrinks by one; last item removed) | Horizon deviation 12 | untested | — |
| E9 | Hands its mana to the nearest spreader within 6 blocks every tick | `LINK_RANGE` 6 | untested | — |
| E10 | Burn state survives save/reload | — | untested | — |

## Mana Spreader

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|
| S1 | Capacity 1,000 | `Variant.MANA` | untested | — |
| S2 | First burst carries exactly 160 to a pool 2 blocks away | Horizon e2e | untested | — |
| S3 | A burst to a pool 13 blocks away arrives with 136 (−4/t from flight tick 60) | Horizon e2e | untested | — |
| S4 | Only one burst in flight; fires only with ≥160 stored and a receiver with room | upstream | untested | — |
| S5 | Aim = axis the placer looked along (item `on_block_placed_by`) | Horizon deviation 3 | untested | — |
| S6 | Receiver = first pool along the aim within 16 blocks | Horizon deviation 2 | deliberate difference | Horizon notes (no burst collision); re-check after B-entity lane |
| S7 | Visible travelling mana burst entity (particles, collision, lenses hook) | upstream `ManaBurstEntity` | missing | Horizon simulates flight; Sunrise entity support under investigation |
| S8 | Spreader pulls mana from an adjacent pool | upstream `commonTick` | missing | Horizon gap 6 |
| S9 | Moving core rendered | upstream BER | missing | Horizon deviation 9; `block_entity_submit` hook exists at 814d486 |
| S10 | Spreader state (mana, aim, in-flight burst) survives save/reload | — | untested | — |

## Mana Pool

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|
| P1 | Capacity 1,000,000; clamps at capacity | `MAX_MANA` | untested | — |
| P2 | A pool with no spreader stays at 0 | Horizon e2e | untested | — |
| P3 | Grows in whole 160-mana bursts while fed by a burning endoflame | Horizon e2e | untested | — |
| P4 | Empty-hand right click answers `N/1000000` on the action bar and is claimed | Horizon deviation 5 (upstream: wand HUD) | deliberate difference | — (still needs an in-game run) |
| P5 | Comparator output | upstream `getComparatorOutput` | missing | `analog_output` hook exists at 814d486 |
| P6 | Pool mana survives save/reload | — | untested | — |

## Harness and multiplayer

| # | Behaviour | Baseline | Status | Evidence |
|---|---|---|---|---|
| H1 | `/botania info <pos>` reports mana/capacity/burn/aim to the command source (any player, console) | Horizon (local player only) | untested | — |
| H2 | `/botania mana <pos> <n>` and `/botania aim <pos> <axis>` at op level 2 | Horizon | untested | — |
| H3 | Dedicated server + client join with the mod on both sides; vanilla client refused | `side = "both"` | untested | — |

## Out of slice 1 (counted separately, not in the parity line)

Petal Apothecary, petals, livingrock/livingwood, runes and the Runic Altar, Lexica Botania, the other 13 generating
and 27 functional flowers, spreader and pool variants, lenses, sparks, mana items, wand/HUD, particles, sounds,
recipes, infusion, Alfheim, Gaia. See `docs/plan.md`.
