# Give the `critical_hit` event its attacker and target

**DRAFT — not filed**

On Sunrise Dev `814d486`, the `critical_hit` hook (`api.rs:3364`, event at `api.rs:15063`) reports the target's kind and the damage multiplier, and lets a mod change the multiplier. It does not say who struck or who was struck. `attack_entity` (`api.rs:2203`) carries the target, and `host.players().acting_player()` names the attacker, but neither is tied to the critical hit that follows, and `acting_player()` is not set for every attack path.

Botania's Ancient Wills depend on the attacker and the target: Dharok's will multiplies a critical hit by the attacker's helmet, and several others apply an effect to the target of a critical hit. The port records the acting player and target in `attack_entity`, reads that record from `critical_hit` and clears it at the end of the tick (difference D2, parity row 10X7). This covers a player's melee swing; a critical hit that does not go through `attack_entity` has no record to read, so the wills do nothing for it.

Please add `attacker` and `target` entity ids (the attacker optional) to the `critical_hit` event.

**Acceptance check.** In a mod's `critical_hit` hook, read the event: for a player's critical melee hit on a zombie it names the player and the zombie.
