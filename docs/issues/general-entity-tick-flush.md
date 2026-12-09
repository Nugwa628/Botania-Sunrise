# Do not let a general entity's removal in a tick shift the entities still to tick

**DRAFT — not filed**

On Sunrise Dev `814d486`, a general entity's tick part that removes entities during the pass (`discard`, or an explosion that discards its source) can make the engine's per-level tick loop index past the end of its entity list: the server panics with an out-of-bounds index while the same pass is still walking the list the removal just shortened.

Botania's Babylon weapons (20 per Key of the King's Law) retire themselves by exploding on their target and discarding. With the discard inside the tick they panicked the server as soon as two retired in one tick. The port now queues the retirement and flushes it from the level's post-tick event (`src/content/relics/babylon_weapon.rs`, `flush`), which is a workaround, not a fix.

Please remove entities after the tick pass (or iterate over a snapshot), so a part may discard its own entity, or another's, from inside a tick.

**Acceptance check.** Spawn 20 general entities whose tick part discards its own entity on the same tick: the pass ends with all 20 gone and no panic.
