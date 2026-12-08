# Offer a worn accessory slot (rings, belts, charms) to native mods

**DRAFT — not filed**

On Sunrise Dev `814d486`, a native mod can describe an accessory place and nothing more. `ItemPlace::Mod { provider, key }` (`crates/sunrise-mod-vocab/src/block/item_place.rs:153`) names a place that a registered `PlaceProvider` reads and writes, and `Registrar::place_provider` (`crates/sunrise-mod-vocab/src/parts/items.rs:261–263`) says it is "as an accessory mod exposes its slots". The SDK has no slot UI and no Curios or Trinkets equivalent that mods agree on, so a mod that wants a worn slot must build the screen, the saving and the ticking itself.

Botania's rings, belts, pendants and charms are worn in an accessory slot upstream (Curios on Forge, Trinkets on Fabric). Slice 7 ships the Bands of Mana and Aura, and they work from the main inventory and the offhand instead (parity row 7X1). Slice 13's baubles (Magnet Ring, Sojourner's Sash and the rest) need a worn slot, because a belt or ring that does its work from any inventory slot is a different item.

Please expose one accessory-slot facility through `Registrar` or the content package format. A mod declares slot kinds (ring, belt, amulet, charm), a count for each, and whether a slot shows in the player's inventory screen. The engine saves the worn stacks with the player, shows them in a screen section, ticks them like the main inventory, offers them to `ItemPlace` through `PlayerSlot`-like reads, and lets a stack say which kinds it fits. Keep `ItemPlace::Mod` for mods that bring their own store.

**Acceptance check.** Declare one ring slot and one ring item. Put the ring in the slot through the inventory screen, confirm that `inventory_tick` runs for it on the server, that it survives save and reload, and that a handler reading player places sees it. Confirm that a ring in the main inventory is not treated as worn.
