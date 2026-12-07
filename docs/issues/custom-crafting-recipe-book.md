# Expose recipe-book displays for registered crafting serializers

**DRAFT — not filed**

Sunrise Dev `814d486` supports custom crafting through `Registrar::register_crafting_recipe_serializer` and `CraftingRecipeKind`. These recipes can match, assemble and track learned IDs, but the crafting recipe book has no mod-provided display for them. See `docs/modding/src/how-to/items/crafting-recipe-kinds.md:84–89`.

Botania can implement its `gog_alternation` wrapper through this serializer route and document the pattern in the Lexica. To expose the same recipe in the vanilla-style crafting book, please allow an optional display and placement description on registered crafting serializers. The description should support the active input alternatives and output, including cases where world rules select the active pattern.

**Acceptance check.** Register and learn a custom grid recipe. With the same mod on server and client, verify that the crafting book shows its inputs and output and that placement targets a grid the server accepts. Verify that a custom recipe without display metadata still matches after manual placement.
