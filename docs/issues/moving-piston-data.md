# Let a mod read a moving piston's block entity

**DRAFT — not filed**

On Sunrise Dev `814d486`, `Host::block_entity` answers `None` at a `minecraft:moving_piston` position (`crates/sunrise-gameplay-common/src/game/modding/native_block_entity_read.rs:40`): a moving piston is kept apart from the level's other block entities. `/data get block` at the same position prints its `blockState`, `facing`, `extending` and `source` through its own path (`moving_piston_data`, `crates/sunrise-gameplay/src/game/administration/commands/data.rs:385`), so the server has the data and only the mod API cannot reach it.

Botania's Entropinnyum marks a primed TNT as unethical when a neighbouring moving piston is carrying TNT away from it (a TNT duper), and pays 3 mana for it instead of 6 500 (`EntropinnyumBlockEntity`). The port runs that check from `entity_join_level`, but it always reads no block entity, so a duper's TNT pays the full 6 500 (gap G5, parity row 9X2). Verified in game: with the piston mid-push, the hook sees the `minecraft:moving_piston` block and no block entity.

Please answer a moving piston through `Host::block_entity` as other block entities are answered, with at least read access to the same compound `/data get block` prints.

**Acceptance check.** Push a TNT block with a piston and, in the same tick, call `block_entity(level, pos).data(host)` at the moving position from a mod hook: it returns a compound with `blockState`, `facing` and `extending`.
