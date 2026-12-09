# Allow a mod core shader for entity and block entity renderers

**DRAFT — not filed**

On Sunrise Dev `814d486`, a mod can register a custom renderer for an entity or a block entity, and can register render pipelines for its own geometry, but not a core shader that the renderer of an entity type or a block entity can select for its model. The core shaders an entity render uses are the engine's.

Botania's Gaia Guardian and Gaia head are drawn with the `doppleganger` core shader (`shaders/core/doppleganger.vsh` and `.fsh`): the player-shaped model is drawn with a distortion and a grey-pink tint that grows with the boss's `invul_time` and fades with its health. The port ships the shader files, but cannot bind them, so the Guardian and the head draw the viewer's skin without the distortion (difference noted in parity row 10X2).

Please let a mod bind a core shader (vertex and fragment, with uniform values per draw, such as a float and a colour) in an entity or block entity renderer, from its own `assets/<mod>/shaders/core/`.

**Acceptance check.** A mod renderer for a living type selects its own `doppleganger` shader with a float uniform of 0.5: a screenshot shows the model drawn through that shader, and changing the uniform changes the render.
