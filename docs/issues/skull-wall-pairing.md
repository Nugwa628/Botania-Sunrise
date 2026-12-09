# Pair a mod's standing skull block with its wall block

**DRAFT — not filed**

On Sunrise Dev `814d486`, the item for a mod skull places vanilla's own pair. A mod declares a standing skull block (`botania:gaia_head`) and a wall skull block (`botania:gaia_wall_head`) on the `player_head` and `player_wall_head` templates, but nothing tells the placement code that the two belong together. Used on the floor the item places `botania:gaia_head`; used on the side of a block it places `minecraft:player_wall_head`, a plain vanilla player head that has lost the mod's block and its drop (parity row 10X10, `tests/ingame-s10.sh` check 10X10). `botania:gaia_wall_head` can only be set by command.

Upstream does this with `StandingAndWallBlockItem(floor, wall)`: the wall block is placed when the clicked face is a side and the wall block's state is valid there.

Please let a skull item name its wall block (a `wall_block` key beside `block`), and place that block, in its facing state, when the item is used on the side of a block.

**Acceptance check.** Register a skull item with `block = botania:gaia_head` and `wall_block = botania:gaia_wall_head`, use it on the north face of a stone block: the block placed is `botania:gaia_wall_head[facing=north]`, and breaking it drops the item.
