# Let a mod read and reset a creeper's swell

**DRAFT — not filed**

On Sunrise Dev `814d486`, a native mod cannot read or write how far a creeper has swollen. A search of `crates/sunrise-mod-vocab/src` and of the generated `host.rs` for `swell` finds nothing: no `CreeperRef`, no `MobRef` creeper view, no NBT key the host reads back into the live entity, and no goal handle for the swell goal. A mod can clear a creeper's target (`MobRef::set_target`) and add or remove goals, but the countdown itself (`Creeper.swell`, vanilla's `swell` and `oldSwell`, `swellDir` and `maxSwell`/`getSwellDir`) is out of reach.

Botania's Tigerseye sets the swell of every creeper in its box to 2 on every tick (`TigerseyeBlockEntity.tickFlower` through the `CreeperAccessor` mixin), so a creeper that was about to explode winds back down instead of going off. Slice 9 ships the Tigerseye with the target clear and the avoid goal only, and a creeper on the last tick of its fuse can still explode (parity rows 9M2 and 9X6, difference D6). The player-visible behaviour (the creeper stops chasing and walks away) is the same; the guarantee "never explodes next to a Tigerseye" is not.

Please add a creeper accessor, `CreeperRef::{swell, set_swell}` (or a general `MobRef` view that exposes it for creepers), reading and writing the current swell in ticks, and the fuse and power flags next to it (`max_swell`, `powered`, `ignited`). Writing `swell` must also reset the `swell_dir` the AI step reads, so the next `SwellGoal` tick starts from the value written. A write to a non-creeper answers an error.

**Acceptance check.** Summon a creeper next to a mod flower that sets `swell` to 2 on every tick. Ignite it with flint and steel and let it run 40 ticks: it never explodes and `swell` reads 2 or 3. Remove the flower: the creeper swells from where it was and explodes after `max_swell - 2` more ticks. Read `swell` on a creeper that was never ignited: it reads 0.
