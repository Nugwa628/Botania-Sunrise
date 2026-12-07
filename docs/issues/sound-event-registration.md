# Expose registration for namespaced sound events

**DRAFT — not filed**

On Sunrise Dev `814d486`, a native mod can ship `assets/<namespace>/sounds.json` and play an event by name with `LevelRef::play_sound`. Unknown names are sent as inline holders by `crates/sunrise-sim/src/lan/containers.rs:175–199`. This works for positional Botania effects. Some data consumers validate a bare sound key against the static `minecraft:sound_event` registry. The biome sound loader at `crates/sunrise-sim/src/mod_content_biomes.rs:155–171` is one example. The content-package admission list at `crates/sunrise-mod-package/src/content.rs:1928` has no sound event declarations.

Particle types already have this path. `Registrar::register_particle_type` (`crates/sunrise-mod-vocab/src/parts/particles.rs:17–33`) declares a networked type with its codecs, and `register_particle_providers` attaches the client side. Botania's `botania:wisp` and `botania:sparkle` use it. Sound events have no equivalent, so Botania's first sound, the spreader's `botania:spreader_fire`, goes inline.

Please expose a namespaced sound-event declaration through `Registrar` or the content package format. The declaration should resolve in registered-holder consumers and use consistent registry identities on a matching dedicated server and client. Keep inline holders available for existing packs.

**Acceptance check.** Declare one mod sound, resolve it as a bare registered holder in a data field, and play it by position on a matching multiplayer client. Confirm that an ordinary inline mod sound and a vanilla registered sound continue to play. For Botania's current effects, the inline call is the workaround.
