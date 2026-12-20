#!/usr/bin/env python3
"""Prepares Claude's three icon sprites (working / approval / idle) from the full-size 2D renders.

Usage: tools/make_claude_icons.py WORKING.png APPROVAL.png IDLE.png [OUT_DIR=assets/claude]

The working sprite's "..." is removed (the app animates it). All three are cropped to ONE shared box, so the character sits at the same spot in every
state, and downscaled with Lanczos on premultiplied alpha (no dark or white fringe on edges).
The bottom-right corner (where an image generator puts its watermark) is left out of the crop.
"""
import sys
from pathlib import Path
from PIL import Image

STORE_H = 96  # px: a 27 px icon at 3x scale

names = ["working", "approval", "idle"]
srcs = [Image.open(p).convert("RGBA") for p in sys.argv[1:4]]
out = Path(sys.argv[4] if len(sys.argv) > 4 else "assets/claude")
for im in srcs:
    # any pixel with real alpha is transparent already; a solid background would show as all-opaque
    assert im.getchannel("A").getextrema()[0] == 0, "expected a transparent background"

boxes = []
for im in srcs:
    w, h = im.size
    alpha = im.getchannel("A").point(lambda v: 255 if v > 8 else 0)
    alpha.paste(0, (int(w * 0.8), int(h * 0.85), w, h))  # drop the watermark corner
    boxes.append(alpha.getbbox())
box = (min(b[0] for b in boxes), min(b[1] for b in boxes), max(b[2] for b in boxes), max(b[3] for b in boxes))
size = (round((box[2] - box[0]) * STORE_H / (box[3] - box[1])), STORE_H)
for name, im in zip(names, srcs):
    im = im.crop(box)
    small = im.convert("RGBa").resize(size, Image.LANCZOS).convert("RGBA")
    if name == "working":
        # the "..." is drawn by the app as an animated typing wave (src/claude.rs DOTS), so clear it
        w, h = small.size
        small.paste((0, 0, 0, 0), (int(w * 0.62), 0, w, int(h * 0.28)))
    small.save(out / f"{name}.png", optimize=True)
    print(out / f"{name}.png", small.size)
