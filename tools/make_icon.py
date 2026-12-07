#!/usr/bin/env python3
"""Writes icon.png: Botania's Endoflame block texture (assets/botania/textures/block/endoflame.png, from the Botania
1.20.1-456 jar, see NOTICE), scaled 16x with nearest-neighbour to 256x256 over a flat dark backdrop (the sprite has
transparent pixels). No Minecraft texture is used.
`--check` verifies icon.png is what this script would write. Needs Pillow."""
import io, sys
from pathlib import Path
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "assets/botania/textures/block/endoflame.png"
BACKDROP = (28, 22, 38, 255)


def render() -> bytes:
    sprite = Image.open(SRC).convert("RGBA").resize((256, 256), Image.NEAREST)
    icon = Image.new("RGBA", (256, 256), BACKDROP)
    icon.alpha_composite(sprite)
    out = io.BytesIO()
    icon.save(out, "PNG", optimize=True)
    return out.getvalue()


if __name__ == "__main__":
    data = render()
    target = ROOT / "icon.png"
    if "--check" in sys.argv:
        ok = target.exists() and target.read_bytes() == data
        print("icon.png up to date" if ok else "icon.png differs: run tools/make_icon.py")
        sys.exit(0 if ok else 1)
    target.write_bytes(data)
    print(f"wrote {target} ({len(data)} bytes)")
