# Botania engine checks at Sunrise Dev `814d486`

Source review at `814d486a73389a36d02a4e5b1e04e43edd13a439`. All proposed Botania behavior is **untested in game**. “Available” means the pin exposes enough API to implement the behavior. “Partly” means an engine service is missing but the feature can use the stated workaround. The Rust fragments show call sites with surrounding registration and Botania-specific helpers omitted.

In source references, `vocab/` means `.sunrise/sdk/api/crates/sunrise-mod-vocab/`. Other `crates/` and `docs/modding/src/` paths are in the pinned Sunrise checkout. The offline `cargo sunrise-mod hooks` results confirmed the hook names below. In particular, `run_mod_command` is absent at this pin.

| # | Feature | Availability |
|---|---|---|
| 1 | Moving, colliding, tracked mana burst | Available with gaps through a general entity and mod-owned impact logic (no client entity scan of general entities; zero-size box is likely culled) |
| 2 | Pool comparator | Available |
| 3 | Rotating spreader core | Available |
| 4 | Custom particles and positional sounds | Available for both effects. Partly for sound registration because numeric registry entries are unavailable to mods. |
| 5 | Source feedback, other players, console and action bar | Available |
| 6 | Wand HUD | Available |
| 7 | Spreader block tint | Available for the block variants |
| 8 | Custom recipes and tossed inputs | Partly through the shared recipe manager. Crafting and thrown-input machines are implementable. |
| 9 | Lexica through GuideME | Available with the separate pinned GuideME mod |
| 10 | Dedicated server and client | Available with matching both-side mods. Vanilla clients are refused during configuration. |
| 11 | Mystical flower world generation (biome modifiers) | Available as data only: the jar's `forge:` biome modifiers load; its configured features must be re-authored in 26.3's form |

## 1. Mana burst entity

`Registrar::declare_general_entity` creates a distinct type with dimensions, a save policy, a tracking distance in chunks and an update interval. A positive tracking distance is required for client pairing. Register the owner's `EntityPart` with `Registrar::entity_part`. Spawn it with `LevelRef::spawn_entity` and `EntitySpawn::new(SpawnBody::General)`. Set initial velocity before the spawn. The engine tracks position, velocity and rotation and pairs the row through `sunrise:general_entity`. Register render payload with `Registrar::register_attachment_type` and `AttachmentDescriptor::sync`. For a burst that must survive reload, choose `GeneralSavePolicy::Save` and give its state attachment a persistence codec. Reconcile the spreader's outstanding burst by identity so removal or reload cannot leave it unable to fire. `vocab/src/parts/entity_types.rs:149–201`, `vocab/src/parts/entities.rs:115–119`, `vocab/src/parts/attachment_types.rs:34–71,811`, `docs/modding/src/how-to/world/spawning.md:507–513`, `crates/sunrise-gameplay/src/game/network/lan_entities.rs:853–878`, `crates/sunrise-client-gameplay/src/game/network/remote/general_client.rs:1–12,109–128`.

`EntityPart::general_entity_tick` gets an `EntityServerScope` after the base tick. The type owns integration and impact rules. `EntityRef::move_by` resolves movement against physical colliders and returns actual displacement. For projectile-style contacts, use `LevelRef::clip` against block collision shapes and `LevelRef::ray_trace_nearest_entity` for eligible hitboxes, limiting the entity ray to the first block hit. Filter out the burst itself and apply Botania's target rules. Handle an unloaded column explicitly before advancing or delivering mana. A general row does not fire `projectile_impact` when it moves. `vocab/src/hooks/general_entity_tick.rs:4–34`, `vocab/src/entity/move_write_error.rs:84–120`, `vocab/src/world/types.rs:1502–1525`, `vocab/generated/mod_api_generated_host.rs:2767,3298–3320`.

Register an `EntityRenderer` through `Hooks::register_entity_renderers` and `event.renderers.register`. Its `submit` receives a frame with the interpolated pose and synced attachment snapshot. In game at this pin, however, two gaps apply to a `sized(0, 0)` general burst entity: the client has no entity scan/tick hook over general entities (`client_tick_post`'s `visit_entities_in` does not find them), and the zero-size box is culled so `submit` is never called (likely vanilla's `shouldRenderAtSqrDistance`). The burst therefore uses a no-op renderer and emits its trail from the server via `send_particles` (§4). Avaritia's `data/avaritia/sunrise/entity_type/endest_pearl.json:1–5` uses the separate content-template route with `minecraft:snowball`, an item and zero damage. That route gives a distinct thrown type with snowball flight, item rendering and the `projectile_impact` hook. Use it only if those flight semantics suffice. The general burst is declared in Rust and needs no entry under `data/botania/sunrise/entity_type/`. `docs/modding/src/how-to/client/entity-renderers.md:67–103,185–213`, `docs/modding/src/how-to/content-mods.md:973–1003`, `crates/sunrise-mod-package/src/content.rs:1163–1176`.

```rust
// Hooks::register
let _ = r.declare_general_entity("mana_burst", GeneralEntityCategory::Misc, 0.2, 0.2,
    None, GeneralSavePolicy::Save, false, false, false, None, 4, 1, 1, &[]);
r.entity_part("botania:mana_burst", BurstPart);
// Spreader server tick
let mut spawn = EntitySpawn::new(SpawnBody::General);
spawn.velocity = velocity;
let Some(burst) = level.spawn_entity(host, "botania:mana_burst", origin, &spawn) else { return };
// EntityPart::general_entity_tick, after reading handle, position and velocity
let stop = level.clip(host, from, to, ClipBlock::Collider, ClipFluid::None,
    CollisionContext::Entity(burst))?;
let end = loaded_segment_end(stop, to)?;
let target = level.ray_trace_nearest_entity(host, from, end, 0.1,
    Some(burst), &mut eligible_target)?;
resolve_hit_or_advance(host, burst, stop, target, end);
// Hooks::register_entity_renderers
event.renderers.register("botania:mana_burst".into(), Arc::new(BurstRenderer));
```

**Game check.** From two clients, watch the same burst hit a wall, a mob in front of a pool, then a clear pool. Check hit ordering, one delivery and one release of the spreader's firing lock. Repeat after saving mid-flight and near a loaded-chunk boundary.

## 2. Comparator output

Attach a `BlockPart` to the pool with `Registrar::block_part`. Set `HasAnalogOutputEvent.output` to true and answer `AnalogOutputEvent.output` on the authoritative level. The callback lends `LevelRandomHost`, which can read the block entity and its data without modifying the world. On a mana write that changes the quantized strength, ensure a comparator update. `BlockEntityRef::merge_data` and `set_changed` already notify comparators. For a mutation path without that notification, call `LevelRef::update_neighbors` with `NeighbourUpdate::OutputSignal` after the write. `vocab/src/hooks/has_analog_output.rs:4–20`, `vocab/src/hooks/analog_output.rs:4–35`, `vocab/src/world/types.rs:1940,2008`, `vocab/src/host/block_entities.rs:111–120,197–203`, `vocab/src/parts/blocks.rs:309`, `crates/sunrise-gameplay-common/src/game/blocks/level_access.rs:817–835`.

```rust
// BlockPart methods registered on botania:mana_pool
fn has_analog_output(&self, _: &dyn LevelHost, e: &mut HasAnalogOutputEvent) {
    e.output = true;
}
fn analog_output(&self, level: &mut dyn LevelRandomHost, e: &mut AnalogOutputEvent) {
    let data = level.block_entity([e.pos.x, e.pos.y, e.pos.z])
        .and_then(|be| level.block_entity_data(be));
    e.output = pool_signal(data.as_ref()); // Botania's 0..=15 scaling
}
// For a write path that does not already notify
level.update_neighbors(host, pos, state, NeighbourUpdate::OutputSignal)?;
```

**Game check.** Read the signal at empty, low and full mana, then drain the pool without replacing the block. Include a reading through a conductor.

## 3. Rotating spreader core

Attach the existing spreader `BlockEntityPart` with `Registrar::block_entity_part` and implement `block_entity_submit`. The draw origin is the block's lower north-west corner. `BlockEntityDrawContext` supports a pose stack, textured geometry, world light and a client animation clock. Use `rotate_about` per frame or `spin` with `keep` for a cached constant-speed core. If aim affects the rendering, send its fields in `block_entity_update_tag` and call `BlockEntityRef::sync` when a change needs explicit publication. The draw reads the client copy through `event.entity`. Set `"render_shape": "ENTITYBLOCK_ANIMATED"` on the spreader block so the chunk mesh omits it, then draw the aimed body (`draw.block`) and the spinning, bobbing core model (`draw.model`) each frame in `block_entity_submit` (see `src/client/spreader_render.rs`). `vocab/src/parts/block_entities.rs:281,307–313`, `vocab/src/hooks/block_entity_submit.rs:4–38`, `vocab/src/hooks/block_entity_update_tag.rs:4–10`, `vocab/src/host/draw.rs:335–399,583–606`, `vocab/generated/mod_api_generated_host.rs:118`, `crates/sunrise-client-gameplay/src/game/modding/native_block_entity_draw.rs:2346–2355`.

```rust
fn block_entity_submit(&self, _: &dyn ClientHost, e: &mut BlockEntitySubmitEvent<'_>) {
    let pivot = [0.5, 0.5, 0.5];
    let angle = e.draw.animation_time().rem_euclid(360.0) as f32; // upstream: 1° per tick
    // body first: rotate to the aim, e.draw.block(state); then the core as below
    e.draw.push();
    e.draw.rotate_about([0.0, 1.0, 0.0], angle, pivot);
    draw_core(e.draw, "botania:block/mana_spreader_core");
    e.draw.pop();
}
```

**Game check.** View the core from both clients at different angles and distances. Change spreader aim and reload the chunk. Check the new aim and that the core remains inside the casing.

## 4. Particles and positional sounds

**Particles.** `Registrar::register_particle_type` takes a map codec and a stream codec. Keep the `ParticleType<T>` for `Hooks::register_particle_providers` and register a sprite-set factory with `event.providers.register_sprite_set`. Put its sprite list in `assets/botania/particles/<path>.json`. `LevelRef::send_particles` encodes custom options for nearby clients. `ClientHost::add_particle` is exposed for local particles, but the client-side burst trail did not work in game (no client entity scan of general entities and the `0 × 0` box is culled by the renderer, §1), so the port uses the server-side `LevelRef::send_particles` route for both the trail and the impact. `vocab/src/parts/particles.rs:17–33`, `vocab/src/hooks/register_particle_providers.rs:4–40`, `vocab/generated/mod_api_generated_host.rs:3040–3056`, `docs/modding/src/how-to/client/particles-and-movement-queries.md:65–71,127–138`, `crates/sunrise-gameplay-common/src/game/network/lan_particle_data.rs:7–30`.

**Sounds.** Define `botania:spreader_fire` in `assets/botania/sounds.json`, with its OGG under `assets/botania/sounds/`. `LevelRef::play_sound` takes the event name and position. The engine sends an inline sound holder for a namespaced key absent from the built-in `minecraft:sound_event` registry. No public `Registrar` entry point or supported `data/<id>/sunrise/sound_event/` folder was found at this pin. Inline events are sufficient for Botania's effects. If a later feature requires a registered holder, use an inline `sound_id` wherever the target codec supports it. The [sound registration draft](issues/sound-event-registration.md) covers consumers that require a registry ID. `docs/modding/src/how-to/world/level-sounds.md:57–79`, `vocab/generated/mod_api_generated_host.rs:2997`, `crates/sunrise-sim/src/lan/containers.rs:175–199`, `crates/sunrise-sim/src/mod_content_biomes.rs:155–160`, `crates/sunrise-mod-package/src/content.rs:1928`.

```rust
// Hooks::register, retain this ParticleType<()> for both sides
let trail = r.register_particle_type("botania:mana_trail", false,
    ParticleMapCodec::unit(), ParticleStreamCodec::wire());
// Hooks::register_particle_providers
event.providers.register_sprite_set(trail, |_sprites| ManaTrailProvider);
// Server tick or impact
level.send_particles(host, &trail.options(()), None, at, [0.1; 3], 0.02, 4);
level.play_sound(host, "botania:spreader_fire", at,
    SoundSource::Blocks, 0.05, 0.7 + 0.3 * r, None); // ManaSpreaderBlockEntity.java:447–448
```

**Game check.** Fire with one client nearby and one out of range, then move the second client in and fire again. Check the sprite and positional sound after a client resource reload.

## 5. Command feedback and multiplayer action bar

Use `Hooks::register_commands` and `Command::new(...).executes(...)`. Inside the executor, `host.commands().feedback(text, false)` targets the original source, including console and RCON. Player success feedback follows `sendCommandFeedback`. A true second argument enables vanilla operator broadcasts under the source and gamerule rules. Arbitrary recipients can be looked up through `ServerHost::players().player_by_name` or `Host::player` and sent `PlayerRef::tell` or `PlayerRef::action_bar`. The action bar uses an overlay SystemChat packet. The server routes it to the selected live connection, with a separate path for the acting player while the hook is running. `docs/modding/src/how-to/entities/server-commands.md:3–22,152–178`, `vocab/src/host/services.rs:8–19,149–170,271`, `vocab/generated/mod_api_generated_host.rs:6502–6507`, `crates/sunrise-gameplay/src/game/modding/native_server_server.rs:1202–1237`.

```rust
event.commands.push(Command::new("botania info <pos:block_pos>")
    .executes(|host, _source, command| {
        let line = readout(host, command);
        host.commands().feedback(line, false)?;
        Ok(1)
    }));
// From a server-side interaction or command targeting a selected player
if let Some(player) = host.players().player_by_name(target_name) {
    player.action_bar(host, Text::literal("160/1000000"))?;
    // Use player.tell(host, text) for a chat line instead.
}
```

**Game check.** Run the query from the console and each of two players. Run it via `execute as` and verify the original source receives the reply. Send an action bar from the console to the second player while the first player watches. Verify the second player's client alone displays it.

## 6. Wand HUD

Use `Hooks::register_gui_layers` with `event.layers.register` or draw through `Hooks::render_gui_post`. In the layer, get `ClientHost::local_player`, resolve it with `Host::living` and check both hands through `LivingRef::with_hand_item`. Use `ClientHost::raycast` to identify the block. Read its client-side block entity with `Host::block_entity` and `BlockEntityRef::data` if readout fields are published through the same update-tag path as the spreader renderer. Await the first tag before showing mana. Draw with `DrawContext::text` or a small bar with `fill`. Custom paint can check `hud_mode()` for F1. `docs/modding/src/how-to/client/hud-drawing.md:20–31,114–130`, `vocab/src/host/menus.rs:7–9`, `vocab/src/entity/types.rs:311–321`, `vocab/src/host/client_view.rs:30–37,77–84`, `vocab/src/host/block_entities.rs:5–10`, `vocab/generated/mod_api_generated_host.rs:81`, `crates/sunrise-gameplay-common/src/game/modding/native_block_entity_read.rs:40–87`.

```rust
event.layers.register("botania:wand_readout".into(),
    GuiLayerPlacement::Above("minecraft:hotbar".into()), Box::new(|host, draw| {
        if host.hud_mode() != HudMode::AllVisible { return; }
        let Some(player) = host.local_player() else { return };
        let Some(living) = host.living(player.entity()) else { return };
        let holds_wand = [Hand::Main, Hand::Off].into_iter().any(|hand| {
            living.with_hand_item(host, hand, |stack| is_wand(host, stack)).unwrap_or(false)
        });
        if !holds_wand { return; }
        let Some(hit) = host.raycast(5.0) else { return };
        if let Some(line) = synced_readout(host, player, hit) {
            let [w, h] = draw.size();
            draw.text(&line, [w / 2.0 + 12.0, h / 2.0], 0xFFFF_FFFF, true);
        }
    }));
```

**Game check.** Hold the wand in each hand, look at a pool while another player fills it, then swap away and toggle F1. Check the same readout after joining a world with an already-filled pool.

## 7. Spreader block tint

Use `Hooks::register_block_tint_sources` and `event.sources.register(layers, blocks)` on the client. The model's `tintindex: 0` uses the first layer. For unique spreader IDs, give each its own `VanillaTint::Constant` layer. A shared block ID with a variant state can implement `BlockTintSource::color` and consult `BlockState::property` through the immutable `BlockMetadata`. The chunk mesher asks the source on worker threads. It has block and fluid states, light and biome data. Aim, mana or other block-entity-driven colours belong in the block-entity draw. Held-item tinting, if needed, has the separate `ItemPart::held_item_tint` hook. `vocab/src/hooks/register_block_tint_sources.rs:4–12,15–57`, `vocab/src/block/block_tint.rs:208–215,278`, `crates/sunrise-client-render/src/mesher/mod_tint.rs:177–217`, `vocab/src/hooks/held_item_tint.rs:4–35`.

```rust
fn register_block_tint_sources(&self, _: &RegistrationContext,
    e: &mut RegisterBlockTintSourcesEvent<'_>) {
    e.sources.register(vec![VanillaTint::Constant(0xFFFF_FFFF).into()],
        vec!["botania:mana_spreader".into()]);
    e.sources.register(vec![VanillaTint::Constant(0xFFAA_66FF).into()],
        vec!["botania:elven_spreader".into()]); // illustrative colour
}
```

**Game check.** Place two registered variants using the same tinted model, check the index-0 faces and untinted shell, then reload resources and recheck.

## 8. Custom recipes and thrown inputs

**Crafting.** Register `gog_alternation` with `Registrar::register_crafting_recipe_serializer` and implement `CraftingRecipeKind::{decode, write, matches, assemble}` plus `remaining_items` when needed. The file's JSON `type` is the serializer ID `botania:gog_alternation`. Its recipe type is `minecraft:crafting`. Match the wrapped pattern under a Garden of Glass mode encoded in the published recipe data, or derive it from inputs available to the matcher's `LoopContext`. The callback has generation-scoped tag, registry and setting reads. It receives no live level. Keep the chosen mode consistent between the authoritative server and client prediction. Mod crafting kinds have no vanilla recipe-book display at this pin. `vocab/src/parts/crafting_recipes.rs:55–100,238–251`, `vocab/src/world/phase.rs:851–880`, `docs/modding/src/how-to/items/crafting-recipe-kinds.md:3–39,84–89,121–127`, `crates/sunrise-sim/src/crafting/mod_kinds.rs:188–216`.

**Machine recipes.** Use `Registrar::register_recipe_type` and `register_raw_recipe_serializer` for each namespaced machine type. A read-only serializer can validate fields at load. Cache typed definitions from `Host::recipes_of_type` in the server `tags_updated` hook, and match live item stacks, mana, catalysts and apothecary state in the machine Part. `LevelRef::recipe_for` returns `RecipeLookupError::NotMatchable` for namespaced machine types. The [machine matcher draft](issues/custom-recipe-matching.md) describes this gap. The [crafting recipe-book draft](issues/custom-crafting-recipe-book.md) covers the separate display limitation. `vocab/src/parts/recipe_serializers.rs:54–78`, `vocab/src/host/recipes.rs:7–33`, `crates/sunrise-gameplay/src/game/modding/native_recipes_server.rs:13–24`, `docs/modding/src/how-to/items/crafting-recipe-kinds.md:91–118`, `docs/modding/src/how-to/items/reload-stable-recipes.md:6–36`.

**Thrown inputs.** In a server `BlockEntityPart::block_entity_tick`, use `LevelRef::visit_entities_in` over the receiving volume, `Host::item_entity` to narrow candidates and `ItemEntityRef::with_stack` to test them. Claim one eligible stack only after checking capacity and recipe conditions. `event.subject.transaction` can pair `ItemEntityRef::set_stack` or `EntityRef::discard` with a mana or inventory write. `LevelRef::spawn_item` is the output path, outside the dropped-item journal. Where replacement in place does not fit, retain pending output until delivery succeeds so an unsuccessful spawn cannot consume the recipe output. `vocab/src/hooks/block_entity_tick.rs:4–34`, `vocab/src/host/item_entities.rs:7–13`, `vocab/src/entity/types.rs:795–804`, `vocab/generated/mod_api_generated_host.rs:1342,2136,3252,3345`, `docs/modding/src/how-to/world/block-entities.md:36–59`.

```rust
// Hooks::register
r.register_crafting_recipe_serializer("gog_alternation", GogAlternation);
r.register_recipe_type("mana_infusion");
r.register_raw_recipe_serializer("mana_infusion", "mana_infusion");
r.register_recipe_type("petal_apothecary");
r.register_raw_recipe_serializer("petal_apothecary", "petal_apothecary");
// Server tags_updated, then machine tick
let recipes = host.recipes_of_type("botania:mana_infusion");
publish_infusion_recipes(decode_infusion(&recipes));
let mut candidate = None;
level.visit_entities_in(host, min, max, &mut |entity| {
    if let Some(item) = host.item_entity(entity).filter(|item| accepts(host, *item)) {
        candidate = Some(item);
        return ControlFlow::Break(());
    }
    ControlFlow::Continue(())
})?;
if let Some(item) = candidate {
    consume_and_store_result(&mut event.subject, item)?;
}
```

**Game check.** Toss a valid stacked input into a pool with enough mana and with insufficient mana. Test invalid inputs, two pools with nearby receiving volumes, a catalyst, reload of an overridden recipe, an apothecary seed trigger and both modes of the crafting wrapper.

## 9. Lexica and GuideME

The local GuideME-Sunrise checkout at `a6ec716` declares GuideME `0.1.6`, `side = "both"` and the exact Sunrise pin `814d486`. Its release notes report build, checks and unit tests at the pin, with gameplay still untested. GuideME is a separate mod. Avaritia declares it optional under `[dependencies]`. Its content-only route uses `assets/botania/ae2guide/index.md`, optional `guide.json` and page front matter for item associations. With GuideME installed, `/guideme botania` can open the guide. For a Lexica item that opens its own page, the exported Rust API is `guideme::open_page` guarded with `mod_api::if_installed!` inside a client hook. Keep the guide reachable from ordinary resources or docs when GuideME is absent. `GuideME-Sunrise/sunrise-mod.toml:1–19`, `GuideME-Sunrise/RELEASE-NOTES-0.1.6.md:9–12`, `GuideME-Sunrise/README.md:18–36,74–80`, `GuideME-Sunrise/src/api.rs:1–4,24–32`, `Avaritia-Sunrise/sunrise-mod.toml:20–22`, `docs/modding/src/concepts/dependencies.md:62–75`.

```rust
// Optional integration after declaring the guideme mod dependency.
// Execute on the logical client when the Lexica should open.
mod_api::if_installed!(host, guideme, {
    let _ = guideme::open_page("botania", None);
});
```

**Game check.** Open through the command and the Lexica item, check a page associated with the pool and verify behavior when both sides omit the optional dependency.

## 10. Dedicated server, Sunrise clients and vanilla clients

Use a standalone native server export with the package's `side = "both"` and install the matching mod version on each Sunrise client. The configuration exchange `sunrise:mod_list` checks both-side IDs and versions before play. A separate content-identity check covers registry compatibility. Vanilla and other non-Sunrise clients do not exchange a mod list and are disconnected before play when Botania is required. Changing the package to `side = "server"` cannot preserve the same content because its registered blocks, items and block entities require client declarations. The deployment path is a matching Sunrise client. The engine's refusal is intentional protocol behavior. `docs/modding/src/how-to/native-mods/12-standalone-server-export.md:3–25,51–59`, `docs/modding/src/how-to/content-mods.md:239–271`, `crates/sunrise-sim/src/lan/conn.rs:1768–1787,1855–1870`.

```rust
// Manifest uses side = "both"; no Rust handshake callback is needed.
fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
    let _ = r.block_entity_type("mana_pool").blocks(&["botania:mana_pool"]).build();
}
```

**Game check.** Join a standalone export from matching Sunrise, Sunrise without Botania, Sunrise with a different Botania version and a vanilla 26.3 client. Record configuration refusal for the last three cases and verify a matching session can see the registered pool and the rendered burst.

## 11. World generation and biome modifiers (mystical flowers)

Checked at `814d486` for slice 3 (`docs/slices/s3.md` §1.5). Upstream ships the generation as data in the jar: `data/botania/forge/biome_modifier/add_mystical_flowers.json` (`forge:add_features`, biomes `#botania:mystical_flower_spawnlist`, features `botania:mystical_flowers`, step `vegetal_decoration`), `remove_mystical_flowers.json` (`forge:remove_features` over `#botania:mystical_flower_blocklist`), the placed feature `worldgen/placed_feature/mystical_flowers.json` (count 2, `rarity_filter` 16, `in_square`, heightmap `MOTION_BLOCKING_NO_LEAVES`, `biome`) and 17 configured features: a `simple_random_selector` over 16 colour patches, each a `random_patch` (32 tries, xz spread 6, y spread 4) of the custom feature type `botania:mystical_flower` (`tall_chance` 0.05, a `simple_state_provider`) filtered to air. The feature (`vazkii/botania/common/world/MysticalFlowerFeature.java:38–58`) places the flower if it survives there; with chance `tall_chance` it places the colour's double flower when the cell above is empty and **nothing** otherwise.

**What the pin reads.** Biome modifiers in `data/<ns>/forge/biome_modifier/` with `forge:` types are applied as NeoForge's: every addition, then every removal, before any chunk generates, to the generator and the game's biome table (`docs/modding/src/how-to/content-mods.md:1601–1610`, `:1694`; `crates/sunrise-sim/src/mod_content_biomes.rs:1–6`, `:31`, `:428–429`). A tag entry with `"required": false` that names a missing tag is skipped (`mod_content_biomes.rs:646`); `c:` convention tags resolve built in, `forge:` tags do not (`content-mods.md:1731`). Configured features live in 26.3's `worldgen/feature/` directory, not `configured_feature/` (`content-mods.md:1609–1610`). A mod may register its own feature type with `Registrar::register_feature_type` (`vocab/src/parts/features.rs:18–39`), but its config is a flat record (`content-mods.md:1287–1288`) and the `FeatureContext` it runs with has no `Host` (`vocab/src/world/feature_type.rs:81–90`), so it cannot evaluate a `BlockStateProvider` (`vocab/src/world/datapack_registry.rs:250–263` needs a `Host` and `LevelRef`).

**26.3's own data** (the dev kit's `server-26.3.jar`) has no `minecraft:random_patch`: patches are a `count` + `offset` (trapezoid) + `block_predicate_filter` placement on the entry, and configured features have no `config` wrapper (`data/minecraft/worldgen/feature/forest_flowers.json`, `flower_default.json`; `placed_feature/flower_default.json`). `minecraft:simple_block` places both halves of a double plant (`forest_flowers.json` places `minecraft:lilac` `half=lower`) and checks survival; `minecraft:random_selector` takes `features: [{chance, feature}]` and a `default` (`bamboo_vegetation.json`). The flower support tag is `#minecraft:supports_vegetation` (`data/minecraft/tags/block/supports_vegetation.json`).

**Verdict: Available, data only, no Rust.** s3-petals follows this:

1. Ship the jar's two `forge/biome_modifier/*mystical_flowers.json` files unchanged and the spawnlist biome tag from the jar.
2. Author `botania:mystical_flower_blocklist` as `[{ "id": "#c:is_mushroom", "required": false }]`; the jar's `#forge:is_mushroom` and `#c:mushroom` do not exist at 26.3, so a copied blocklist would be empty and mushroom fields would grow flowers.
3. Author `data/botania/worldgen/feature/mystical_flowers.json` in 26.3's form: a `simple_random_selector` of 16 entries, each placing a `random_selector` (`chance 0.05` → `simple_block` of `<c>_double_flower` `half=lower`; `default` → `simple_block` of `<c>_mystical_flower`) with placement `count 32`, `offset` trapezoid x/z −6..6, y −4..4 (plateau 0: the same distribution as `random_patch`'s `nextInt(s+1) − nextInt(s+1)`), and `block_predicate_filter` `matching_block_tag minecraft:air`.
4. Copy `worldgen/placed_feature/mystical_flowers.json` from the jar unchanged.
5. Do not ship the jar's `configured_feature/` files, the mushroom modifiers, or its `minecraft` biome tag appends.

Differences from upstream: the draw order inside one try differs (the selector draws its chance before the survival check), so a seed's exact layout differs; it would anyway, since 1.20.1 and 26.3 terrain differ. The distribution, colours, patch size and tall chance are the same. A tall try that finds the cell above occupied places nothing, as upstream. Registering a Rust `botania:mystical_flower` type is possible but not needed, and its `to_place` would have to become a flat block id.

**Game check (single player).** In a fresh default-overworld world, `/place feature botania:mystical_flowers` on a grass field gives a one-colour patch; walk new chunks and count patches (about one per eight chunks); confirm none in mushroom fields; confirm no `biome modifier skipped` warning for `botania` in the log.
