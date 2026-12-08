# Let a mod occlude a vibration on its path

**DRAFT — not filed**

On Sunrise Dev `814d486`, the only vibration surface a native mod sees is `vanilla_game_event` (`crates/sunrise-mod-vocab/src/hooks/vanilla_game_event.rs`, `mod_api_generated.rs:9235`). It runs once per game event, with the dimension, the event id, the position and the causing entity, and a cancel drops the event for every listener: sculk sensors, wardens, allays and the calibrated sensors alike. Vanilla decides occlusion per listener and per path: `VibrationSystem.Listener.isOccluded(level, from, to)` answers true when a wool block lies on the line between the source and that listener. No hook gives a mod that per-listener question.

Botania's Bergamute mutes sounds and also blocks vibrations: `VibrationSystemListenerMixin.isOccluded` returns true for any path that passes within range of a Bergamute that is not powered. Slice 9 ships the sound muting (the client `sound_play` hook) and leaves out the vibration half (parity rows 9F10 and 9X7, open decision O6 = A). The only mod-side imitation is to cancel every game event whose source lies in a Bergamute's range, which also hides it from a sensor outside the range and from one on a path that does not cross the flower.

Please add a hook `vibration_occluded(level, from, to, listener_kind, occluded: &mut bool)` with a `ServerHost` (so the mod can read its own flower index), fired where vanilla calls `isOccluded` and run after the wool test. A mod may set `occluded` to true; it may not clear a vanilla answer of true.

**Acceptance check.** Place a sculk sensor and a mod block whose hook sets `occluded` to true for any path passing within 4 blocks of it. Drop an item 3 blocks from the sensor, on the far side of the mod block: the sensor does not trigger (its `power` stays 0). Drop an item 3 blocks from the sensor with no mod block on the path: the sensor triggers. A wool block on the path still occludes with the mod loaded and without it.
