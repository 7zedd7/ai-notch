#!/usr/bin/env python3
"""Builds assets/pets/claude.png (a ChatGPT-pet-layout sprite sheet) from Clawd's animated
emotion sheet in JohnHeibel/ClaudeAnimationBase (MIT): docs/emotions.webp.

usage: tools/make_claude_sheet.py path/to/emotions.webp assets/pets/claude.png
"""
import sys
from PIL import Image

SRC_CELL_W, SRC_ROW_H, CROP_H = 120, 135, 106   # source grid: 8 columns x 4 rows, label below
CELL_W, CELL_H, COLS, ROWS = 96, 104, 8, 8      # half of the 192x208 pet cell, rows 0-7
# pet row -> (emotion column, emotion row, frames); unused rows stay transparent
LAYOUT = {
    0: ((3, 2), 6),  # idle      <- sleepy
    6: ((6, 1), 6),  # waiting   <- surprised (with "!")
    7: ((0, 2), 6),  # running   <- thinking ("...")
}

def key(cell):
    """Paper, ground line and shadow are light and grey: make them transparent."""
    px = cell.load()
    for y in range(cell.height):
        for x in range(cell.width):
            r, g, b, _ = px[x, y]
            lum, sat = (r + g + b) / 3, max(r, g, b) - min(r, g, b)
            keep = lum < 95 or sat > 42
            px[x, y] = (r, g, b, 255 if keep else 0)
    # black marks floating off the body ("...", "z") would vanish on the dark notch: lighten them
    body = [[False] * cell.width for _ in range(cell.height)]
    for y in range(cell.height):
        for x in range(cell.width):
            r, g, b, a = px[x, y]
            body[y][x] = a and r > 120 and r - b > 60
    R = 4
    for y in range(cell.height):
        for x in range(cell.width):
            r, g, b, a = px[x, y]
            if a and (r + g + b) / 3 < 95:
                near = any(body[yy][xx] for yy in range(max(0, y - R), min(cell.height, y + R + 1))
                           for xx in range(max(0, x - R), min(cell.width, x + R + 1)))
                if not near:
                    px[x, y] = (225, 225, 232, 255)
    return cell

def main(src, dst):
    im = Image.open(src)
    n = im.n_frames
    sheet = Image.new("RGBA", (CELL_W * COLS, CELL_H * ROWS), (0, 0, 0, 0))
    for row, ((ec, er), frames) in LAYOUT.items():
        for f in range(frames):
            im.seek(f * n // frames)
            cell = im.convert("RGBA").crop((ec * SRC_CELL_W, er * SRC_ROW_H, (ec + 1) * SRC_CELL_W, er * SRC_ROW_H + CROP_H))
            cell = key(cell)
            scale = min(CELL_W / cell.width, CELL_H / cell.height)
            size = (round(cell.width * scale), round(cell.height * scale))
            cell = cell.convert("RGBa").resize(size, Image.LANCZOS).convert("RGBA")  # premultiplied: no halos
            sheet.paste(cell, (f * CELL_W + (CELL_W - size[0]) // 2, row * CELL_H + CELL_H - size[1]))
    sheet.save(dst, optimize=True)

if __name__ == "__main__":
    main(*sys.argv[1:3])
