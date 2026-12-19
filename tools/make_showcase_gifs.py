#!/usr/bin/env python3
"""Turns the raw frames written by `cargo test showcase` into the README's looping GIFs and the
repo's social-preview PNG.

usage: tools/make_showcase_gifs.py <frames dir> <output dir>
"""
import pathlib
import sys

from PIL import Image

src, dst = map(pathlib.Path, sys.argv[1:3])
for raw in sorted(src.glob("*.raw")):
    name, size, count = raw.stem.split("-")
    w, h = map(int, size.split("x"))
    data, n = raw.read_bytes(), int(count)
    step = w * h * 4
    frames = [Image.frombytes("RGBA", (w, h), data[i * step:(i + 1) * step], "raw", "BGRA").convert("RGB") for i in range(n)]
    # a palette per frame: smooth gradients (the arch) without banding
    gif = [f.quantize(colors=255, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.FLOYDSTEINBERG) for f in frames]
    if n == 1:  # a still: PNG
        out = dst / f"social-{name}.png"
        frames[0].save(out, optimize=True)
        print(out, f"{out.stat().st_size // 1024} KB")
        continue
    out = dst / f"showcase-{name}.gif"
    gif[0].save(out, save_all=True, append_images=gif[1:], duration=50, loop=0, optimize=True, disposal=1)
    print(out, f"{out.stat().st_size // 1024} KB")
