# Slices after slice 5: catalogue roadmap

Written 2026-12-08 with the slice-5 spec (`s5.md`). Pin: Sunrise Dev 2026-12-02 `814d486`. This is a candidate order,
not a commitment: each slice gets its own spec (`sN.md`, same format as `s2.md`–`s5.md`) written against the real head
of the slice before it, and its own `## Slice N:` section in `PARITY.md`. Sizes are rough Rust line counts for the
mod, tests included, judged from slices 2–5; they are for ordering lanes, not for scheduling. Counts come from the
1.20.1-456 jar (`~/.cache/botania-sunrise/Botania-1.20.1-456-FORGE.jar`): block and item ids from
`assets/botania/lang/en_us.json` (974 `block.botania.*` / `item.botania.*` names, including potted and floating
variants), classes from `javap`, recipes from `data/botania/recipes/`.

Every slice up to and including slice 13 is single player (D2), as slices 1–5 are. Multiplayer and server testing is
slice 14, after the content.

**Ordering rule.** A slice comes after every slice whose items its recipes or mechanics need. The dependency chain
that fixes the order: sparks feed the Terra Plate; the Terra Plate makes terrasteel, which opens the Alfheim portal's
pylons and the Gaia ritual; Alfheim makes elementium, pixie dust, dragonstone and the bifrost, which unlock slice 5's
deferred items (Kekimurus recipe, fabulous pool, elven spreader); Gaia makes gaia spirit for the gaia spreader and the
relics. Mana items and the remaining flowers depend only on slices 1–5 and can move earlier or run beside the chain.

## Slice 6: sparks, catalysts and the Terra Plate

Mana Spark (`spark`), the four spark augments (`spark_upgrade_{dispersive,dominant,recessive,isolated}`), the Spark
Tinkerer (`spark_changer`), the Alchemy and Conjuration Catalysts (pool infusion catalysts cut in slice 3, and the
`mana_infusion` recipes that need them, part of the jar's 139), the Mana Pylon, the Mana Enchanter (the wand's lapis
branch cut in slice 4), the Terrestrial Agglomeration Plate (`terra_plate`, one `terra_plate` recipe) and terrasteel
(ingot, nugget, block): about 15 ids. Mechanics: the spark is a general entity attached to a block (`SparkBaseEntity`,
`ManaSparkEntity`), sparks on pools and the plate move mana between each other by augment rules, the plate checks its
livingrock/lapis multiblock and draws from sparks, the enchanter checks its pylon and flower ring. **Engine checks:**
general entities that sit on a block and survive its reload (slice 2's burst proves most of it); right-click on a
general entity with an item (augments, wand); a client line or particle beam between two entities; multiblock
pattern checks are plain block reads. Rough size **≈ 2 200**.

## Slice 7: mana items and manasteel gear

Mana Tablet (and the creative one), Mana Mirror, Mana Ring and Greater Mana Ring, Aura Ring and Greater Aura Ring,
Mana Cookie, Mana Bottle, Mana Quartz family, manasteel tools and armour (cut in slice 3), Manaweave cloth and
armour, the Glass Pickaxe, and the pool's `outputting` mode that charges items (slice 4 shipped the toggle only):
about 35 ids. Mechanics: mana stored on an item (a component), items in a pool charging or discharging by
`outputting`, tools paying durability with mana from the player's inventory, the mana tablets in the pool wand HUD
(cut in slice 4). Rings are worn: **engine check** for an accessory slot API at the pin (the jar uses Curios/Trinkets
through `XplatAbstractions`); if none exists, the rings work from the main inventory as a recorded difference, and the
check becomes an engine issue. Also: an item bar for mana (vanilla durability-bar hooks). Rough size **≈ 1 800**.

## Slice 8: Alfheim

The Alfheim portal (`alfheim_portal`) and Natura Pylon, the 15 `elven_trade` recipes (items thrown into an open portal
come back traded), the dreamwood family (logs, planks, stairs, slabs, walls, fences, framed and glimmering variants;
dreamwood twig and Dreamwood Wand), elementium (ingot, nugget, block, tools, armour), pixie dust, dragonstone, elf
quartz and elf glass families, bifrost blocks, shimmerrock family, the Rainbow Rod (`bifrost_perm` source), the Elven
Mana Spreader (slice-5 `ELVEN` variant: 240 burst mana, 1 000 capacity, colour `0xFF45C4`), the elven Lexica edition, and the slice-5
deferrals: the Kekimurus recipe, both fabulous-pool recipes and the `runic_altar_head` recipe. About 62 ids by the
jar's names. Mechanics: the portal multiblock (livingwood frame, glimmering livingwood, pylons on pools) that costs
200 000 mana once at opening (at tick 50) and 500 mana per trade (with no per-tick upkeep), item-entity consumption and trade, a portal render. **Engine checks:** a translucent animated
block render for the portal plane; reading and spawning item entities near a block every tick at a fixed rate (slice
3's apothecary already does a smaller version). Alfheim is not a dimension in this version: no dimension API needed.
Rough size **≈ 2 600** (much of it data).

## Slice 9: the remaining flowers

Generating: Entropinnyum, Narslimmus, Spectrolus, Dandelifeon (a Game-of-Life cell grid), Rafflowsia, Shulk Me Not (6
flowers). Functional: Bergamute, Bubbell, Dreadthorn, Exoflame, Fallen Kanade, Heisei Dream, Hyacidus, Jiyuulia,
Labellia, Loonium, Marimorphosis (8 `marimorphosis` recipes), Medumone, Orechid and Orechid Ignem (16 `orechid`
recipes plus the ignem set), Pollidisiac, Rannuncarpus, Solegnolia, Spectranthemum, Tangleberrie, Tigerseye,
Vinculotus (21 flowers), the Manastar, the Petite (chibi) variants of slice 5's and these flowers, floating flowers
(cut in slice 3) and potted flowers. About 231 ids, most of them variants (`s9.md` §11.1). Mechanics are per flower,
each small, so this slice fans out widest: one lane per two or three flowers, as slice 5. **Engine checks:** mob
spawning with a cause (Loonium, Narslimmus), mob AI goals (Tigerseye's creeper avoid goal, Bergamute's sound muting,
Heisei Dream's mob retargeting), primed-TNT fuse reads (Entropinnyum), Enderman teleport events (Vinculotus),
structure detection and loot table rolls (Loonium). Rough size **≈ 4 500**.

## Slice 10: Gaia Guardian and relics

The Gaia ritual (a beacon, four Gaia Pylons and a clear arena; a terrasteel ingot or, for Guardian II, a Gaia Spirit
Ingot used on the beacon), the Gaia Guardian I and II (`GaiaGuardianEntity`) with its arena rules, mob waves, magic
landmines and Guardian II's magic missiles (`MagicMissileEntity`, reused by Slice 13's Rod of the Unstable
Reservoir), gaia spirit and gaia ingot, the Gaia Mana Spreader (the spreader's fourth variant: 640 burst mana, 6 400
capacity), the relics (Ring of Thor, Odin, Loki, Key of the King's Law with `BabylonWeaponEntity`, Eye of the Flugel,
Fruit of Grisaia, Dice of Fate), the ancient wills and the terrasteel armour set bonus, Terra Blade/Truncator/Shatterer,
the two Gaia records and the gaia head: 32 ids (`s10.md` §11.1). There are no pink withers in the fight (the Pink Wither
is the Pinkinator's, Slice 13). **Engine checks:** a custom living mob with AI and attributes (not a general entity), a
boss bar (`vocab/src/hooks/boss_bar.rs` exists; check the host side), damage source rules and invulnerability frames,
player teleport inside a radius, relic soulbinding (an owner on a stack), custom music discs. Rough size **≈ 4 000**.

## Slice 11: corporea

Corporea Spark, Master and Creative sparks, Corporea Index (chat requests like "64 cobblestone"), Funnel, Interceptor,
Retainer, Crystal Cube, the corporea block family: 15 ids. Mechanics: a network of sparks over inventories, item
requests and delivery, the index's player movement lock and chat parsing. **Engine checks:** server chat interception
before broadcast (`vocab/src/hooks/server_chat.rs`), reading and extracting from any container (the Hopperhock check
of slice 5 covers part), a block-entity renderer for the floating item in the crystal cube. Rough size **≈ 2 400**.

## Slice 12: brewery and incense

The Botanical Brewery, the 20 `brew` recipes, Brew Vial and Flask, Incense Stick and Plate, Blood Pendant: 7 ids plus
the brews as data. Mechanics: brews are potion-effect sets with mana costs; the brewery consumes a container and
ingredients with mana; incense applies an area effect over time. **Engine checks:** custom potion contents on an item
(the vanilla `potion_contents` component may suffice), applying mob effects to players in an area
(`vocab/src/host/effects.rs`). Rough size **≈ 1 200**.

## Slice 13: rods, remaining lenses, devices and decoration

The 13 rods (Seas, Hells, Highlands, Lands, Shaded Mesa, Shifting Crust, Skies, Depths, Plentiful Mantle, Molten
Core, Unstable Reservoir, Terra Firma; the Rainbow Rod ships in slice 8), the other 18 lenses plus lens dyeing and composite
lenses, the Mana Prism, Spreader Turntable, Mana Pump and pool minecart, Mana Detector, Mana Void, Bellows,
Distributor, Hovering Hourglass, Animated Torch, Force Relay, Cocoon, Tiny Potato, Starfield Creator, Teru Teru Bozu,
Avatar, Cacophonium, Ender Overseer, Fel Pumpkin, platforms, the remaining baubles (about 45 of the jar's 87 bauble
and cosmetic names, many cosmetic only) and the decorative families. About 200 ids, mostly data and small block
entities. **Engine checks:** projectiles other than the burst (Rod of the Skies' tornado, Rod of the Unstable
Reservoir's missiles, `MagicMissileEntity`), player flight (the Flügel Tiara, which stays here: its recipe needs `ender_air_bottle` and its variants the
`nbt_output_wrapper` recipe type; the Star and Thunder Swords also wait for `ender_air_bottle`), block placement from
an item at range. Rough size **≈ 5 000**, fanned into many narrow lanes.

## Slice 14: multiplayer and server testing

Everything shipped so far, tested with two clients and a dedicated server, after the content slices. Work: the
`docs/engine-checks.md` §5 and §10 items (command feedback and action bar per player, dedicated-server boot, Sunrise
and vanilla clients), every HUD and screen fed only by synced data (slices 4, 5, 7 read client block-entity data;
check nothing reads server state on the client), sounds and particles heard and seen by the second player, item
pickup and thrown-item races between two players (apothecary, altar, Gourmaryllis, Hopperhock), wand binding by one
player seen by the other, chunk unload with bursts in flight on a server, and corporea chat requests from two players.
A second in-game suite (`tests/ingame-mp.sh`) with two clients; then a private server pass outside this repo. Rough
size **≈ 800** of fixes plus the suite, depending on what the earlier slices left client-only.

## Not planned

Garden of Glass (a separate world preset and its quest content), the Lexica's GuideME edition (slice 4 decided the
built-in book), and integrations with other mods (`if_installed!`) until a Sunrise mod asks for one.
