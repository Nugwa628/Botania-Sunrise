# Allow engine recipe lookup for mod-owned machine inputs

**DRAFT — not filed**

On Sunrise Dev `814d486`, native mods can register a custom recipe type with `Registrar::register_recipe_type` and a raw or read-only serializer. Recipes load into the server's published table and can be enumerated with `Host::recipes_of_type`. Passing the same namespaced type to `LevelRef::recipe_for` returns `RecipeLookupError::NotMatchable` before examining the inputs. See `crates/sunrise-gameplay/src/game/modding/native_recipes_server.rs:13–24` and `crates/sunrise-mod-vocab/src/host/recipes.rs:9–33`.

Botania's mana pool and petal apothecary need matching over machine-specific inputs, such as a dropped stack and catalyst or an unordered petal inventory. The workaround is to cache decoded recipe definitions on the server's `tags_updated` event, then perform matching in the Part.

Please expose a registration route for a machine recipe's typed decode and match callbacks. A query should use the level's current published recipe generation and return the selected recipe and assembled result. The machine should still own inventory and mana mutations.

**Acceptance check.** Register a namespaced type with a catalyst-dependent matcher. Verify a matching and nonmatching query, then override or remove the recipe with a datapack and verify that the next lookup uses the reloaded generation.
