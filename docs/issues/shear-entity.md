# Let a mod shear an entity as a player with a stack

**DRAFT — not filed**

On Sunrise Dev `814d486`, the only shear surfaces a native mod sees are interception hooks: `is_shearable` (`crates/sunrise-mod-vocab/src/hooks/is_shearable.rs:27`), `player_shear_entity` (`player_shear_entity.rs:19`), `block_shear_entity` (`block_shear_entity.rs:13`) and `on_sheared` (`on_sheared.rs:28`). They let a mod answer a question or react to a shear that the engine is already doing. A search of `crates/sunrise-mod-vocab/src` and `host.rs` for `fn [a-z_]*shear` finds no host call that makes the engine shear a given entity. NeoForge's `IShearable#onSheared(player, stack, level, pos, fortune)` and Forge's `IForgeShearable` are calls a mod makes; the SDK has the notification half only.

Botania's Elementium Shears, held and in use, shear the first ready shearable within 12 blocks every 5 ticks and pay one point of durability each (`ElementiumShearsItem.onUseTick`, `ShearsItem` use animation BOW, use duration 72 000). The port ships the item with the use duration and animation, and its click-shearing works as the Manasteel Shears' (parity row 8T5). The held-use area shearing cannot be done: the item's tick has no way to shear a sheep, a mooshroom or a snow golem and drop the right wool or mushrooms.

Please add a host call on `LevelRef` or `EntityRef`, `shear_entity(entity, player, stack) -> Option<Vec<ItemStack>>`, that runs the engine's own shearing for that entity: the `is_shearable` check, the vanilla shear action for the type (sheep wool by colour, mooshroom, snow golem pumpkin, bogged mushrooms, copper golem), the shear sound, the drops with fortune from `stack`, and the `on_sheared` and `player_shear_entity` hooks. It answers `None` when the entity cannot be sheared. The caller pays durability itself.

**Acceptance check.** In a mod item's `on_use_tick`, call it on a sheep within range: the sheep loses its wool, wool drops, the shear sound plays, and a second call on the same sheep returns `None`. Confirm a baby sheep, an already sheared sheep and a non-shearable entity answer `None`, and that the `on_sheared` hook fires once per successful call.
