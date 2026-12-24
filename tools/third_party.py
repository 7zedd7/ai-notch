#!/usr/bin/env python3
"""Prints the licenses of everything that is built into the released program.

usage: tools/third_party.py x86_64-unknown-linux-gnu|x86_64-pc-windows-gnullvm [folder with the Windows build tools]
"""
import json
import subprocess
import sys
from pathlib import Path

target = sys.argv[1]
meta = json.loads(subprocess.run(["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target], check=True, capture_output=True, text=True).stdout)
packages, nodes = ({p["id"]: p for p in meta["packages"]}, {n["id"]: n for n in meta["resolve"]["nodes"]})
seen, todo = set(), [meta["resolve"]["root"]]
while todo:
    if (i := todo.pop()) not in seen:
        seen.add(i)
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
seen.remove(meta["resolve"]["root"])

texts = {}  # the text of a license: who uses it
for p in sorted((packages[i] for i in seen), key=lambda p: p["name"]):
    files = [f for f in sorted(Path(p["manifest_path"]).parent.iterdir()) if f.is_file() and f.name.lower().startswith(("licen", "copy", "notice"))]
    who = f"{p['name']} {p['version']} ({p['license']}) {p['repository'] or ''}"
    for text in [f.read_text(errors="replace").strip() for f in files] or [f"{p['license']}, by {', '.join(a.split(' <')[0] for a in p['authors']) or 'its authors'}. The package holds no text of it."]:
        texts.setdefault(text, []).append(who)

print("ai-notch is under the MIT license (https://github.com/7zedd7/ai-notch). Built into it are the works below, unchanged.")
if len(sys.argv) > 2:
    tools = Path(sys.argv[2])
    print("The sources of cairo 1.18.4 and pixman 0.46.4 are at https://cairographics.org/releases/; cairo is used under the MPL 1.1.")
    for who, file in [("cairo 1.18.4 https://cairographics.org", "src/cairo/COPYING"), ("cairo 1.18.4", "src/cairo/COPYING-MPL-1.1"),
                      ("pixman 0.46.4 https://www.pixman.org", "src/pixman/COPYING"), ("the runtime of llvm-mingw https://github.com/mstorsjo/llvm-mingw", "llvm/LICENSE.TXT"),
                      ("the runtime of mingw-w64 https://www.mingw-w64.org", "llvm/x86_64-w64-mingw32/share/mingw32/COPYING.MinGW-w64-runtime.txt")]:
        texts.setdefault((tools / file).read_text(errors="replace").strip(), []).append(who)
for text, who in texts.items():
    print("\n" + "=" * 100, *who, "-" * 100, text, sep="\n")
