# Releasing Botania on the Sunrise mod registry

Prepared on `lane/release-prep`, after Avaritia's `docs/releasing.md`. **Nothing here has been run that publishes**: no
GitHub repository, no remote, no push, no tag, no release, no registry issue or pull request. Each step below that
does is marked **[Fitz]**.

Pin: Sunrise Dev 2026-12-02, `814d486` (`[native] sunrise` in `sunrise-mod.toml`, game 26.3). A Dev release names an
**exact build**, not a branch, so this mod fits that build only. Moving the pin is `cargo sunrise-mod pin <build>`.

## What is already in the repo

- `.github/workflows/sunrise-release.yml`: the caller workflow from `cargo sunrise-mod release setup` (it only writes
  this file; it neither tags nor pushes). It runs on `v*` tags and calls
  `sunrise-org/sunrise-mods/.github/workflows/release.yml@release-v1` with `path: .`.
- `page.toml`: summary, description (honest about scope: slice 1, three blocks, no recipes, see `PARITY.md`; credits
  Vazkii, says "an alteration, not endorsed", credits AdLf0208's Horizon port, names the Botania License) and
  categories `magic`, `technology` (both in the registry's `registry/categories.toml`, for native mods).
- `icon.png`: `tools/make_icon.py`, the Endoflame texture (Botania's, see `NOTICE`) scaled 16x to 256x256,
  nearest-neighbour. `tools/make_icon.py --check` verifies the file; both need Pillow.
- `[package] exclude` in `Cargo.toml`: the `.smod` carries `src/`, `Cargo.toml`, `Cargo.lock`, `assets/`, `data/`,
  `sunrise-mod.toml`, `LICENSE`, `NOTICE`, `README.md`, `icon.png` and the packer's `uses.json`. `docs/`, `tests/`,
  `tools/`, `ref/`, `PARITY.md` and `page/` (plus `page.toml`, which travels in the separate `botania.page.tar`) stay in
  the repo only. Checked on the 0.1.0-alpha.1 build (46 entries): none of them is in the `.smod`.
- Licence: `license = "LicenseRef-Botania-License"`, `license_url` to the Botania License text, `credits` and
  `authors` naming Vazkii, the Botania authors and AdLf0208.

## Still to do before a release

1. **Screenshots.** `page.toml` has a commented `[[screenshots]]` block with a TODO. The registry needs at least one
   (PNG or JPEG, 5 MiB each), and `cargo sunrise-mod check` prints
   `needed before release: page.toml: add at least one [[screenshots]] entry` until then. The game lane
   (`lane/s1-gamerun`) takes them; this lane does not run the game. Take them from a run on `814d486`, as Avaritia did.
2. **Parity.** `PARITY.md` is the claim the page points to. Release only what its rows say: the in-game rows are
   `untested` until the game lane has run `tests/ingame.sh`. Update the page text if the slice's scope changes.
3. **The version.** The manifest says `0.1.0-alpha.1`. `cargo sunrise-mod release <version>` rewrites
   `sunrise-mod.toml` and `Cargo.toml` itself and tags `v<version>`, so decide the number first (a pre-release SemVer
   is accepted). The tag must not already exist.
4. **Merge** this branch and the game lane's work into the branch you release from. `release` wants a clean tree, up
   to date with its upstream.

## Steps **[Fitz]**

1. **[Fitz]** Create the public repository `Nugwa628/Botania-Sunrise` and push `main` (this repo has no remote yet).
   Review first: the history is public, and `docs/horizon/` and `LICENSE` are AdLf0208's, kept under the Botania
   License (see `NOTICE`). `docs/plan.md` point 2 asks whether to tell AdLf0208 before the repo goes public.
2. **[Fitz]** Enable GitHub Actions on the repository (Settings, Actions) and keep it public. The registry follows the
   repository's own numeric ID (`gh api repos/Nugwa628/Botania-Sunrise --jq .id`); a fork gets another.
3. **[Fitz]** Register once on `sunrise-org/sunrise-mods`, either with a "Register a repository" issue:

   ```sh
   gh issue create -R sunrise-org/sunrise-mods --title "Register Nugwa628/Botania-Sunrise" \
     --body "### Repository

   https://github.com/Nugwa628/Botania-Sunrise"
   ```

   or at <https://playsunrise.net/mods/submit>. The registry opens a registration PR and answers on the issue. **The
   registration PR must merge first.** If you open a registry PR by hand, every commit needs `Signed-off-by`
   (`git commit -s`), or the DCO check fails.
4. **[Fitz]** Dry run: `cargo sunrise-mod release 0.1.0-alpha.1 --check` (changes nothing; needs a clean tree and the
   registered remote).
5. **[Fitz]** Release: `cargo sunrise-mod release 0.1.0-alpha.1` (or with `--pull-request` if `main` takes only pull
   requests). It refreshes the caller, commits the version bump signed off, pushes the branch, then pushes the tag
   `v0.1.0-alpha.1`. The shared workflow builds the `.smod` and the page bundle, attests them and publishes a GitHub
   release.
6. The registry bot (every 10 minutes) opens one release PR for the newest published release; it checks hashes,
   attestations, a scan and a build against the pinned SDK, then a reviewer approves. After the merge the mod appears
   in Discover.

## The Botania License and the registry

Botania is under the Botania License (<https://botaniamod.net/license.html>; `LICENSE` is the text, verbatim). How a
registry release meets it (the full clause-by-clause account is in `NOTICE` and `docs/plan.md` section 1):

- **A free listing only.** The registry lists and installs for free, and this port is never sold, behind ads, URL
  shorteners, donations or a paywall. That meets the licence's non-monetary clause. Do not add any of those to the
  repository, the page or the release.
- **The source is public.** The GitHub repository is public, and native mods ship their source: `src/`,
  `Cargo.toml`, `Cargo.lock` and the manifest are inside the `.smod`. That meets the copyleft clause (open source,
  redistributable, modifiable, under the same licence).
- **`LICENSE` and `NOTICE` travel in the `.smod`** (checked in the build above), carrying the attribution to Vazkii,
  the statement that this is an alteration and not endorsed, and the AdLf0208 credit. The page description repeats
  them.
- **Registry policy accepts it.** `MOD-POLICY.md` says each project is under the licence its manifest names and that
  "the registry accepts non-commercial licences". `license = "LicenseRef-Botania-License"` is an SPDX `LicenseRef`;
  other registered projects use the same form (`LicenseRef-SunriseCreatures-Art`). `MOD-POLICY.md` is marked a draft
  that its owner has not reviewed, and the reviewers' `AGENTS.md` tells them not to police licences. The point is
  Fitz's to confirm in the registration thread if anyone asks.
- **API clause.** No Botania API code (`src/main/java/vazkii/botania/api`) is used, and no Java was copied.

## Registry policy check (2026-12-07)

MOD-POLICY.md asks that a project contain no Minecraft game files or assets and no tables or values generated from
them. `tools/policy_audit.py` (standard library only, reads only) hashes with SHA-256 every non-empty tracked file and
every blob over 100 bytes reachable from any ref in the repository's git history, and compares them with the
26,602 asset, data and shader files (25,795 distinct hashes: every file under `assets/` and `data/`, including
`assets/minecraft/shaders`, plus `pack.mcmeta` and `pack.png`) of the Sunrise 26.3 client resources at `814d486`
(`~/.local/share/sunrise-dev/814d486/sunrise-linux-x86_64/.local/sunrise-client/26.3`).

Result at the head of `lane/release-prep` (every ref of the local repo, so the other lane branches count too): 67
tracked files and 68 history blobs hashed. **No match.** The tool was checked to detect a planted copy (a file of this repo placed in a fake resources
directory is reported as a tracked and a history match, exit 1 under `--strict`).

One thing the tool skips by design: empty files. `page/.gitkeep` (0 bytes) has the same hash as the resources'
`.mcassetsroot` marker files, which carries no content. Run it again before the release: `tools/policy_audit.py`.

The audit also hashes what the content manifests generate, so it needs the pinned Botania jar (`$BOTANIA_JAR`, or
the default under `~/.cache/botania-sunrise/`). Without the jar it stops with exit 2 and audits nothing.

What the repository does hold from or about Minecraft, and why that is not a Minecraft asset:

- `assets/botania/` textures, models and blockstates are Botania's own, from the Botania 1.20.1-456 jar (`NOTICE`).
  None equals a vanilla file byte for byte (that is the audit).
- Block definitions (`data/botania/sunrise/block/*.json`) name vanilla templates (`minecraft:poppy`,
  `minecraft:stone`) by id only, and models name `minecraft:block/block`, `minecraft:item/generated` and sounds by id.
  These are references, not copied values.
- `data/minecraft/tags/block/mineable/{axe,pickaxe}.json` list only Botania's own blocks.
- Screenshots to come under `page/` are pictures of the game running, as the registry's page format expects; they are
  excluded from the `.smod`.
- Licences: the Botania License for everything (`NOTICE` per-file table). Sunrise itself is not shipped: the mod
  links only the `sunrise-mod-api` crate from the pinned SDK.

## Rules that will matter

- The repository ID is the repo's own; the watcher follows the ID.
- Actions must be on, the repo public, and the tag new (`v<version>` at the root).
- The first release proposed is the newest one; one release PR per project at a time.
- Native mods ship source and `Cargo.lock`; the launcher builds them on the player's computer.
