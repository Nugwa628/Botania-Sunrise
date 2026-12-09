# Give loot rolls a killer and let a mod add loot conditions

**DRAFT — not filed**

On Sunrise Dev `814d486`, `roll_loot(table, origin, tool, entity)` (`host.rs:2878`) takes no killer or last-damage player, so a table's `killed_by_player` and `entity_properties` / `this` conditions cannot test who killed the entity. A mod also cannot register a loot condition type or a loot function type of its own, so a condition that is not in the engine's list can be written in a table's JSON only as one the engine knows.

Botania's Gaia Guardian loot tables (`gaia_guardian/materials`, `gaia_guardian/runes`) use conditions that need the killer and mod-defined conditions. The port keeps those conditions in code and calls `roll_loot` for the fixed pools only (difference D3, parity row 10X9).

Please (1) add an optional `killer` (player id) and `damage_source` to `roll_loot`, filling the `killer_entity` and `last_damage_player` loot context parameters, and (2) let a mod register loot condition and loot function types, as it can already register recipe serializers.

**Acceptance check.** `roll_loot` on a table with a `minecraft:killed_by_player` pool and a `killer` given returns that pool's items, and without one returns none; a mod-registered condition named in a table's JSON is evaluated by the engine.
