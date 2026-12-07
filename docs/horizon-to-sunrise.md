# Horizon mod API 0.2 → Sunrise `mod_api` (814d486)

How `docs/horizon/lib.rs.horizon` (Horizon `0b14f8a`) maps onto `src/content/<block>.rs` + `src/mana.rs` at Sunrise Dev
`814d486`. `src/runtime.rs` is unchanged (byte-identical to the scaffold, its 20 tests green).

## Hooks and Parts

| Horizon | Sunrise | Notes |
|---|---|---|
| `#[mod_api::horizon_mod] impl Hooks` | `#[mod_api::sunrise_mod] impl Hooks` | still exactly one, at the crate root |
| `#[mod_api::horizon_part]` | `#[mod_api::sunrise_part]` | `BlockEntityPart` still needs an empty annotated `impl BlockPart` beside it |
| `r.block_entity_type(id).blocks(&[..]).build()` | same | returns a `BlockEntityTypeKey`; the bare id gets the mod's namespace |
| `r.block_entity_part(&ty, P)` | same | `Result<(), BlockEntityPartError>` |
| `r.item_part(item_key, P)` | same | |
| `BlockEntityPart::block_entity_ticks` (`event.ticks = true`) | — (gone) | a type ticks as soon as a Part implements `block_entity_tick` |
| `BlockEntityPart::block_entity_tick(&self, host, event)` with `event.pos`, `event.entity.nbt`, `event.reply` | `block_entity_tick(&self, event)` with `event.subject: BlockEntityScope` | no host argument and no reply; see "The tick" below |
| `ItemPart::on_block_placed_by(host, event)`; level from `placer.level(host)` or `level_in_place` | same method; `event.level` is given | `event.placer` is `Option<PlayerRef>` |
| `Hooks::right_click_block(HostSide, event) -> Flow` | same | must also set `*event.cancellation_result` to claim (trap 4) |
| `Hooks::register_commands` pushing `Command::new/op(usage)` + `Hooks::run_mod_command` | `register_commands` pushing `Command::new/op(usage).executes(fn)` | no `run_mod_command`: each usage carries its executor `fn(&mut dyn ServerHost, &CommandSource, &CommandInvocation) -> Result<i32, Box<Text>>` |

## Host calls

| Horizon | Sunrise |
|---|---|
| `level_in_place(host)` (scan `host.levels()` for `in_place`) | `view.level()` inside `event.subject.with_view` |
| `event.entity.nbt` (read and write the payload, written back by the reply) | `view.nbt()` to read; `view.set_nbt(key, Some(tag))` per field, then `handle.set_changed(event.subject.host())` |
| `host.block_entity(level, pos)?.data(host)` | same |
| `entity.merge_data(host, compound)` | same (`/data merge` semantics: load, `setChanged`, `sendBlockUpdated`) |
| `level.block(host, pos)` + `BlockKey` compare | same |
| `level.entities_in(host, min, max) -> Option<Vec<EntityRef>>` | `level.visit_entities_in(host, min, max, &mut \|e\| ControlFlow::Continue(()))` |
| `host.item_entity(entity)` | same |
| `item.stack(host)` | `item.with_stack(host, \|s\| s.project()).flatten()` (owned copy) |
| `item.set_stack(host, stack)` | `item.set_stack(host, Some(stack))` |
| `item.entity().remove(host, RemovalReason::Discarded)` | same |
| `host.item_burn_time(ItemKey)`, `host.item_crafting_remainder(&ItemStack)` | same |
| `placer.entity().rotation(host) -> Option<[f32; 2]>` | same |
| `host.level(click.dimension.key().id())` | `host.player(click.player)?.level(host)` |
| `player.action_bar(host, Text)` | same |
| `host.commands().feedback(Text)` | `host.commands().feedback(Text, broadcast_to_admins)`; failures are the executor's `Err(Box<Text>)` |
| `invocation.literals[1]` dispatch | one executor per usage |
| `invocation.dimension.id(host)` → `host.level(&id)` | `invocation.dimension.id(host)` (`Option<&str>`) → `host.level(id)` |
| `level.game_time(host)` | same |

## The tick

```rust
let Some((level, pos, flower)) = event.subject.with_view(|v| (v.level(), v.position(), read(v.nbt()))) else { return };
let host = event.subject.host();     // no view is live while the host is borrowed
// ... world reads and writes through `host` ...
event.subject.with_view(|mut v| { v.set_nbt(..); v.handle() })  // re-borrow to write, then
handle.set_changed(event.subject.host());                         // mark the chunk unsaved
```

## Persistence

Every block-entity value is a field of its own saved compound, under upstream's key (`mana`, `burnTime`, `age`,
`rotationX`, `rotationY`, `canShootBurst`, plus slice 2's firing lock `burstUuid`, `pingbackTicks`,
`lastPingbackX/Y/Z`). Slice 1's simulated flight (`ticksLeft`, `payload`, `arrival`) was replaced in slice 2 by the
saved `botania:mana_burst` entity (`botania:burst_state` attachment in `src/content/burst.rs`). A chunk save writes
both the block entities and any in-flight burst entity so mana, burn, age, aim and bursts survive save and reload.
The codec is each block's `src/content/<block>.rs` (unit-tested); a migrated slice-1 save with a burst in flight
delivers its saved slice-1 `arrival` mana (136 is only the 13-block case) once on load to the newly traced receiver,
or loses it if the trace finds none, and drops the legacy keys. Not chosen for block entities:
`BlockEntityPartState` attachments, which are typed but invisible to `/data get block` and need a codec per value.

## Traps

1. **The tick has no host and no reply.** `event.subject` lends a view *or* the host, never both
   (`compile_fail` if you try). Read what you need from the view first, return from the loan, then take the host.
2. **A ticker's view writes do not mark the chunk unsaved.** Without `BlockEntityRef::set_changed` the state is
   live but a save can drop it. `set_nbt` returns whether the field changed, so mark only then.
3. **`block_entity_ticks` is gone.** There is nothing to opt into; implementing `block_entity_tick` is the opt-in.
4. **`Flow::Cancel` alone does not claim a click.** The cancel answers `cancellation_result`, whose default `Pass`
   goes on to the item's use and then the other hand. Set `InteractionResult::Success`, and answer only
   `Hand::Main`: an empty main hand also fires an off-hand click, which would print the readout twice.
5. **Commands are executors, not a global hook.** There is no `run_mod_command`; an executor that returns `Err`
   prints the text in red to the source and stores 0 for `execute store`.
6. **`feedback` goes to the command's source**, not the local player: a player (while `sendCommandFeedback` is on),
   the console and RCON always. This is what makes `/botania info` answer whoever ran it.
7. **Entity queries are visitors.** `visit_entities_in` borrows the host for the visit; collect the `EntityRef`s,
   then read each one.
8. **A dropped item's stack is lent.** `with_stack` gives an `ItemStackView`; `project()` makes the owned
   `ItemStack` that `item_crafting_remainder` and `set_stack` need.

## Block definitions

`data/botania/sunrise/block/*.json` were checked against the SDK's `BlockDeclaration` / `BlockProperties`
(`.sunrise/sdk/api/crates/sunrise-mod-vocab/src/content/content_declarations.rs`) and the content-mods page:
`template`, `properties.{hardness, explosion_resistance, requires_tool, sounds, occludes}` and the top-level
`shapes` / `collision_shapes` default-only tables are all current spellings and shapes. No schema difference was
found, so the files are unchanged. `sounds` names a vanilla block (`minecraft:stone`, `minecraft:oak_planks`).
