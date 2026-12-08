# Let an item decide whether its wearer walks on powder snow

**DRAFT — not filed**

On Sunrise Dev `814d486`, powder snow's collision answers for the entity that asks, and leather boots hold a wearer up (`crates/sunrise-mod-vocab/src/block/state_collision.rs:11`: "powder snow (leather boots, falling)"). The vocabulary has the reading side for freezing: `#minecraft:freeze_immune_wearables` and `Host::living_can_freeze` (`crates/sunrise-mod-vocab/src/host/living.rs:295`). A mod item has no way to say that its wearer may walk on powder snow. NeoForge's `IItemExtension#canWalkOnPowderedSnow` has no `ItemPart` counterpart, and a search of `crates/sunrise-mod-vocab` finds no hook of that kind.

Botania's Manaweave Boots return true from that extension upstream, so their wearer stands on powder snow. The port ships the boots and tags them `#minecraft:freeze_immune_wearables`, so the wearer does not freeze. The wearer still sinks into the block (parity row 7X3, engine-blocked).

Please add an `ItemPart` hook, `can_walk_on_powder_snow(stack, wearer) -> bool`, and use it where the engine decides whether powder snow's collision shape is solid for an entity (the leather-boots check). A vanilla item keeps its answer: leather boots true, everything else false. A mod item may answer true.

**Acceptance check.** Register an armour item whose hook returns true. Place a two-block column of powder snow and drop a survival player wearing it onto the top. The player stands on the top block and does not sink. A player with plain iron boots sinks as before, and leather boots still hold up.
