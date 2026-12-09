# Let a living type decide whether it can be pushed or leashed

**DRAFT — not filed**

On Sunrise Dev `814d486`, a mod's living type cannot override `isPushable` or `canBeLeashed`: the living keys and the `MobRef` host surface have no setter for either, so a type inherits what its template does. The Guardian's template keeps the vanilla rules.

Botania's Gaia Guardian is not pushable while it is in its spawn animation and is never leashable. The port blocks the goals that would walk it, but cannot turn off pushing or leashing, so those two rules differ from upstream (difference D1, parity row 10X1).

Please add living-type keys (`pushable`, `leashable`) or `MobRef` setters (`set_pushable`, `set_leashable`) so a mod can express both, with the pushable one callable every tick.

**Acceptance check.** A living type with `leashable = false` refuses a lead used on it, and a mob whose `set_pushable(false)` was called in the tick does not move when a player walks into it.
