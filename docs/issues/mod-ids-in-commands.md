# Let `/attribute` and `/summon` reach a mod's attributes and general entities

**DRAFT — not filed**

On Sunrise Dev `814d486`, two vanilla commands do not work with content a native mod declares. Both were seen in game with Botania's slice 8.

- `/attribute @s botania:pixie_spawn_chance get` answers `Can't find element 'botania:pixie_spawn_chance' of type 'minecraft:attribute'`. The attribute is declared with `declare_attribute`, added to the player with `modify_entity_attributes`, listed by `data get entity @s attributes`, and item modifiers on it apply. Only the command's resource argument does not list it (`crates/sunrise-command/src/args.rs`, `ArgType::Resource`).
- `/summon botania:pixie ~ ~ ~` answers `Unable to summon entity` and logs `refusing general entity record: general entity envelope field "UUID" is malformed`. The type is declared summonable. `/summon botania:pixie ~ ~ ~ {UUID:[I;1,2,3,4]}` works: the summon path hands the record to `read_general_record` (`crates/sunrise-gameplay-common/src/game/entities/general.rs`), which requires a `UUID` that `summon_from_compound` never adds.

Please list mod attributes in the command registry, and give a summoned general entity a fresh UUID when its compound has none, as `spawn_general_entity` already does for `LevelRef::spawn_entity`.

**Acceptance check.** With a mod that declares an attribute on the player and a summonable general entity: `/attribute @s mod:attr get` prints its value and `base set` changes it, and `/summon mod:entity ~ ~ ~` with no NBT spawns one with a UUID of its own, twice in a row.
