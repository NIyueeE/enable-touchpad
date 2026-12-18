#!/usr/bin/env python3
"""Regenerate the app icon and tray-state icons from assets/src/.

Needs Pillow (`apt install python3-pil` or `pip install pillow`).
The 16px ico layer comes from src16.png (the hand-tuned small variant);
every other size is Lanczos-downscaled from src64.png. The .ico uses
PNG-compressed entries (Vista+), one layer per size: 16/24/32/48/64.

The enabled/idle tray icon is `icon_32.png`. `icon_off_32.png` is the
disabled state (desaturated, dimmed and slashed); `icon_layer_32.png` is the
held mouse-layer state (green-tinted touchpad with a status dot).
"""

import io
import struct
from pathlib import Path

from PIL import Image, ImageDraw, ImageOps

HERE = Path(__file__).parent


def png_bytes(image: Image.Image) -> bytes:
    buf = io.BytesIO()
    image.save(buf, format="PNG", optimize=True)
    return buf.getvalue()


def off_icon(base: Image.Image) -> Image.Image:
    """Desaturated, dimmed touchpad with a diagonal slash."""
    gray = ImageOps.grayscale(base)
    off = Image.merge("RGBA", (*gray.convert("RGB").split(), base.getchannel("A")))
    pixels = off.load()
    for y in range(off.height):
        for x in range(off.width):
            red, green, blue, alpha = pixels[x, y]
            pixels[x, y] = (
                red * 62 // 100,
                green * 62 // 100,
                blue * 62 // 100,
                alpha,
            )
    draw = ImageDraw.Draw(off)
    draw.line([(9, 25), (25, 7)], fill=(17, 24, 26, 255), width=5)
    draw.line([(9, 25), (25, 7)], fill=(214, 225, 225, 255), width=2)
    return off


def layer_icon(base: Image.Image) -> Image.Image:
    """Green-tinted touchpad with a status dot for the held layer."""
    tinted = ImageOps.colorize(
        ImageOps.grayscale(base),
        black=(10, 25, 22),
        white=(190, 245, 222),
    ).convert("RGBA")
    tinted.putalpha(base.getchannel("A"))
    draw = ImageDraw.Draw(tinted)
    draw.ellipse((18, 1, 30, 13), fill=(8, 20, 17, 255))
    draw.ellipse((19, 2, 29, 12), fill=(94, 213, 164, 255))
    draw.ellipse((20.5, 3.5, 24, 7), fill=(225, 255, 241, 255))
    return tinted


def main() -> None:
    src64 = Image.open(HERE / "src" / "src64.png").convert("RGBA")
    src16 = Image.open(HERE / "src" / "src16.png").convert("RGBA")

    layers = [(16, png_bytes(src16))]
    for size in (24, 32, 48, 64):
        layers.append((size, png_bytes(src64.resize((size, size), Image.LANCZOS))))

    out = struct.pack("<HHH", 0, 1, len(layers))
    offset = 6 + 16 * len(layers)
    blobs = []
    for size, data in layers:
        out += struct.pack("<BBBBHHII", size, size, 0, 0, 1, 32, len(data), offset)
        blobs.append(data)
        offset += len(data)
    for blob in blobs:
        out += blob
    (HERE / "icon.ico").write_bytes(out)

    base32 = src64.resize((32, 32), Image.LANCZOS)
    base32.save(HERE / "icon_32.png", optimize=True)
    off_icon(base32).save(HERE / "icon_off_32.png", optimize=True)
    layer_icon(base32).save(HERE / "icon_layer_32.png", optimize=True)
    src16.save(HERE / "icon_16.png", optimize=True)
    print(
        f"wrote icon.ico ({len(out)} bytes, {len(layers)} layers), "
        "icon_32.png, icon_off_32.png, icon_layer_32.png, icon_16.png"
    )


if __name__ == "__main__":
    main()
