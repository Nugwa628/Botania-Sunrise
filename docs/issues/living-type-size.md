# Let a living type set its size and eye height

**DRAFT — not filed**

On Sunrise Dev `814d486`, a mod's living entity type takes its collision box and eye height from the template it is built on. The keys a living type accepts (`attributes`, `template`, spawn and goal settings) have no `width`, `height` or `eye_height`, so a mod that wants a different body must pick the nearest vanilla template and live with its size.

Botania's Gaia Guardian is a player-shaped boss, 0.6 wide by 1.8 tall. The port builds it on the zombie template (the only humanoid template with the goal and attribute surface it needs), so it is 0.6 × 1.95: 0.15 blocks taller than upstream, with a matching eye height. The hit box is therefore a little taller than the model the client draws (parity rows 10X1 and 10G10).

Please accept optional `width`, `height` and `eye_height` keys (and, ideally, a `category`) on a living type's data file, applied to its dimensions as `EntityType.Builder::sized` and `eyeHeight` are in vanilla.

**Acceptance check.** Register a living type on the zombie template with `width = 0.6`, `height = 1.8`, `eye_height = 1.62`, summon it and read its `Pos`-relative bounding box: the box is 0.6 × 1.8 and `/data get entity` on a raycast from its eyes starts at 1.62.
