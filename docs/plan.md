# Botania for Sunrise: licence plan, inventory and slice plan

Written 2026-12-07 at the scaffold (`slice-1`). Pin: Sunrise Dev 2026-12-02 `814d486`.

## 1. Licence plan

Sources read: AdLf0208/botania `LICENSE` (the Botania License, verbatim, retrieved 2026-11-12) and
`LICENSE-NOTICE.md`; <https://botaniamod.net/license.html>; sunrise-mods `MOD-POLICY.md` and `scanner/README.md`.

- The Horizon port has **no licence of its own**: its `LICENSE` is the Botania License itself, so AdLf0208's code
  (`runtime.rs`, the JSON written for 26.3) reaches us under the Botania License, and so does this port.
- The licence allows Use, Share and Adapt. For an adaptation that uses code or assets it requires:
  **attribution** to Vazkii, plus a statement that the work is altered; **copyleft** (the project is open source,
  can be redistributed and modified, and its licence carries a similar clause); and **non-monetary** distribution
  (no charge, ads, URL shorteners or paywalls). The **API clause** applies only if Botania API code is used, which it
  isn't, and the **External clause** applies only to files marked under another licence. None of the carried files is.
- What we ship: `LICENSE` (verbatim), `NOTICE` (credits, alteration statement, the AdLf0208 credit, the four clauses
  and a file-by-origin table), `license = "LicenseRef-Botania-License"`, and `credits` and `authors` in
  `sunrise-mod.toml`. The source is always in the `.smod`, because native mods ship their source.
- **Registry:** MOD-POLICY says each project is under the licence its manifest names and that non-commercial licences
  are accepted. The scanner does not check licences. `sunrise-port-pack` already sorts `LicenseRef-*` into the
  `custom` kind. A free registry listing meets the non-monetary clause, and public source on GitHub plus the `.smod`
  meets copyleft. **Conclusion: a later non-monetary publication looks allowed.**
- MOD-POLICY "no Minecraft files": the carried textures and models are Botania's, not Mojang's. Block templates
  name vanilla blocks by id only. Before a release, rerun Avaritia's hash audit against the 26.3 client resources.

**Points for Fitz** (none blocks local work):
1. The Botania License has a "Personal Permission Clause" and was written for CurseForge-style distribution. Nothing
   in it needs permission for an open-source, free port, and asking Vazkii is discouraged by the licence itself.
   Do you agree we rely on the licence and don't ask?
2. AdLf0208 published under the Botania License, so their permission is not required either. Crediting them is
   both courteous and required by the attribution clause, because their code is a Botania alteration. Do you want
   to notify them before a public repo goes up?
3. The future public repo `Nugwa628/Botania-Sunrise` and any registry registration wait for your OK.

## 2. Inventory

### Horizon port (AdLf0208/botania @ `0e2c4b6`, 2 commits)

- `src/runtime.rs` (729 lines, 20 tests): pure arithmetic, imported unchanged here (20/20 pass on `cargo test`).
- `src/lib.rs` (709 lines): 3 block-entity Parts (flower, spreader, pool), 1 item Part (the spreader's
  `on_block_placed_by` aim), the `right_click_block` pool readout, `register_commands` / `run_mod_command` for
  `/botania info|mana|aim`. Kept as `docs/horizon/lib.rs.horizon`; to be ported to `mod_api` 814d486. The Sunrise
  SDK is a fork of the Horizon SDK, so this is mostly renames (`horizon_part` → `sunrise_part`, `.horizon/` →
  `.sunrise/`).
- Content: 3 blockstates, 4 shape models plus 3 block and 3 item models, 3 item definitions, 11 textures (including
  livingwood log textures for the spreader), `en_us.json`, 3 loot tables, 3 block definitions
  (`data/botania/horizon/block` → `data/botania/sunrise/block`, same schema), 2 mineable tags.
- Tests: `tools/e2e.sh` (not in the repo snapshot's tooling here; its assertions are listed in `VALIDATION.md`).
- Deviations 1-12 in `docs/horizon/notes.md`. Most important: the burst is simulated; the receiver is found by an
  axis scan up to 16 blocks; the pool readout is an empty-hand click; there is no comparator, BER, particles or
  sounds; `/botania` commands exist for the harness only.

### Official Botania 1.20.1-456 (catalogue level only; jar: 679 blockstates, 896 items, 2,100 recipes)

- Generating flowers: 14 (Endoflame is the only one ported; then Hydroangeas, Thermalily, Munchdew, Entropinnyum,
  Gourmaryllis, Narslimmus, Kekimurus, Spectrolus, Rafflowsia, Shulk Me Not, Dandelifeon, Rosa Arcana, plus
  FluidGenerator base).
- Functional flowers: 27 (Jaded Amaranthus, Hopperhock, Exoflame, Orechid, Clayconia, Agricarnation, Bellethorn,
  Tangleberrie, …).
- Mana blocks: 18 (spreader variants, pool variants, Runic Altar, Mana Enchanter, Terrestrial Agglomeration Plate,
  Alchemy/Conjuration Catalysts, Mana Pump, Prism, Splitter, Void, Bellows, Detector, Drum, Brewery, Life Imbuer,
  Turntable, Power Generator).
- Items: about 50 core items, 26 lenses, 33 baubles, 13 rods, 5 tools, plus terrasteel/elementium/manasteel gear.
- Entities: 21 (ManaBurst, Spark, CorporeaSpark, Pixie, Gaia Guardian, Magic Missile, …).
- Special recipes: 26 custom recipe types/serializers (gog_alternation, mana upgrade, petal apothecary, runic altar,
  mana infusion, elven trade, pure daisy, terra plate, brew, orechid).

## 3. Slice plan

### First `.smod` (slice 1 = Horizon parity), version `0.1.0-alpha.1`

Same three blocks, the same numbers and the same harness commands as the Horizon port, verified in game by
`tests/ingame.sh`. Improvements over Horizon where the engine now allows them cheaply, each a PARITY row:
`/botania info` answers any command source (H1); save and reload of all state (E10, S10, P6).

### Lanes for slice 1

| Lane | Work | Worker |
|---|---|---|
| A `lane/s1-rust` | Port `lib.rs` to `mod_api` 814d486 (3 BE types and Parts, item Part, pool click, commands). No game run. | opus, `claudeAgent` |
| B `lane/s1-ingame` | `tests/ingame.sh` via sunrise-ctl (offscreen, own socket and game dir), reproducing the Horizon e2e plus give/place/reload. Written against A's commands; the coordinator runs it after A merges, as the only game lane. | opus, `claudeAgent_sirus_claude` |
| C `lane/engine-check` | Read-only check of 814d486 APIs: custom entity (`declare_general_entity`) for a real burst, `analog_output` for comparators, `block_entity_submit` for the core, particles and sounds, and multi-player command feedback. Writes `docs/engine-checks.md` and draft issues text; no upstream filing. | `codex` gpt-6.2-sol |

### Later slices (each its own PARITY section)

1. **Slice 2: the burst and pool polish.** A real mana burst entity (if C confirms), comparator output, the pool
   pulling into spreaders, the spreader core BER, particles and sounds.
2. **Slice 3: materials and crafting.** Petals and mystical flowers, the Petal Apothecary, the Pure Daisy,
   livingrock/livingwood, the Mana Pool infusion (manasteel, mana pearl, mana diamond), and the jar's recipes for the
   slice-1 blocks (including `gog_alternation`). After this slice the blocks no longer need `/give`.
3. **Slice 4: wand and lexicon.** Wand of the Forest binding and HUD (replaces the click readout), and the Lexica
   via GuideME if it is available at the pin.
4. **Slice 5+: catalogues.** The remaining generating flowers, functional flowers, Runic Altar and runes, spreader and
   pool variants, lenses, sparks, mana items, Terrestrial Agglomeration Plate, Alfheim and Gaia.

### Likely engine-blocked (to confirm in lane C)

The burst entity (unless `declare_general_entity` covers a moving, colliding, synced entity), the wand HUD overlay,
Patchouli-style lexicon pages, and multi-player action-bar feedback. The comparator, BER and particles appear to
have hooks at 814d486 (`analog_output`, `block_entity_submit`, `register_particle_providers`).

## 4. In-game verification of slice 1

`tests/ingame.sh`, modelled on Avaritia's, uses `cargo sunrise-mod run --resources <prepared 26.3> -- --control
--offscreen --control-socket $XDG_RUNTIME_DIR/botania-s1.sock --game-dir ~/code/botania-port/run/game-s1
--world BotaniaIngame --creative --test-terrain`. It drives the game with `sunrise-ctl command`, reads state through
`/botania info`, and writes `tests/results/ingame-<commit>.log`, then relaunches to check save and reload. It runs
only one game at a time and never in a window.
