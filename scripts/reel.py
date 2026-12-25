#!/usr/bin/env python3
"""Films a recorded match close up, and looks for what flickers in it.

    python3 scripts/reel.py match.war --out ~/reel
    python3 scripts/reel.py match.war --out ~/reel --from 6 --to 14 --each 60 --zoom 6

The match is any recording: one from the Chronicles page, or a replay that
`arena.py` kept. Every --each seconds of it the camera goes to what is worth a
look (a fight, men on the march, work in the town) and takes --frames pictures
with the camera still. A spot of the picture that changes for a single frame
and then changes back is a glitch or a very quick arm: each strip is ranked by
the largest such spot, and the frames round it are laid side by side.
"""

from __future__ import annotations

import argparse
import json
import math
import pathlib
import subprocess
import sys

from playtest import ROOT, Client, xy

FLASH = """
import sys, json, pathlib
import numpy as np
from PIL import Image
from scipy import ndimage
out = pathlib.Path(sys.argv[1])
for name in sys.argv[2:]:
    files = sorted(out.glob(f"{name}_*.png"))
    seen = [np.asarray(Image.open(f).convert("RGB")).astype(np.int16) for f in files]
    best = (0, 0, None)
    for i in range(1, len(seen) - 1):
        away = np.minimum(abs(seen[i] - seen[i - 1]).max(2), abs(seen[i] - seen[i + 1]).max(2))
        back = abs(seen[i + 1] - seen[i - 1]).max(2)
        spots, n = ndimage.label((away > 45) & (back < 18))
        if n:
            size = ndimage.sum_labels(spots > 0, spots, range(1, n + 1))
            k = int(size.argmax())
            if size[k] > best[0]:
                y, x = ndimage.center_of_mass(spots == k + 1)
                best = (int(size[k]), i, (int(x), int(y)))
    size, i, at = best
    if at:
        half = 90
        x, y = (min(max(v, half), m - half) for v, m in zip(at, (seen[0].shape[1], seen[0].shape[0])))
        strip = Image.new("RGB", (half * 6 * 2, half * 2 * 2))
        for k in range(3):
            tile = Image.fromarray(seen[i - 1 + k][y - half : y + half, x - half : x + half].astype(np.uint8))
            strip.paste(tile.resize((half * 4, half * 4), Image.LANCZOS), (k * half * 4, 0))
        strip.save(out / f"flash-{name}.png")
    pick = [seen[round(k * (len(seen) - 1) / 5)] for k in range(6)]
    h, w, _ = pick[0].shape
    sheet = Image.new("RGB", (w * 3 // 2, h))
    for k, p in enumerate(pick):
        sheet.paste(Image.fromarray(p.astype(np.uint8)).resize((w // 2, h // 2), Image.LANCZOS), (k % 3 * (w // 2), k // 3 * (h // 2)))
    sheet.save(out / f"sheet-{name}.jpg", quality=88)
    print(json.dumps({"name": name, "flash": size, "frame": i, "at": at}))
"""


def shelve(recording: pathlib.Path, data: pathlib.Path) -> None:
    body = recording.read_bytes()
    if not body.startswith(b"SLDC"):
        cover = json.dumps({"title": recording.stem, "detail": "filmed"}).encode()
        body = b"SLDC" + len(cover).to_bytes(4, "little") + cover + body
    shelf = data / "saladin/recordings"
    shelf.mkdir(parents=True, exist_ok=True)
    (shelf / "1.war").write_bytes(body)


def subjects(rows: dict) -> dict[str, list[float]]:
    """What is worth a look now, and where it is."""
    owner, body = rows.get("Owner", {}), rows.get("Body", {})
    men: dict[int, list[tuple[float, float]]] = {}
    for man, company in rows.get("Member", {}).items():
        men.setdefault(company, []).append(xy(body[man]["pos"]))
    middle = {c: [sum(p[0] for p in m) / len(m), sum(p[1] for p in m) / len(m)] for c, m in men.items()}
    out: dict[str, list[float]] = {}
    near = [
        (math.dist(middle[a], middle[b]), a, b)
        for a in middle
        for b in middle
        if a < b and owner.get(str(a)) != owner.get(str(b))
    ]
    if near and min(near)[0] < 6:
        _, a, b = min(near)
        out["fight"] = [(p + q) / 2 for p, q in zip(middle[a], middle[b])]
    legs = [(len(men[int(c)]), int(c)) for c, r in rows.get("Route", {}).items() if int(c) in men and r]
    if legs:
        out["march"] = middle[max(legs)[1]]
    sites = [b for b in rows.get("Building", {}).values() if b["state"] != "Standing"]
    if sites:
        corner = sites[-1]["at"]
        out["site"] = [corner["tx"] + 1.0, corner["ty"] + 1.0]
    hands = [xy(body[k]["pos"]) for k in rows.get("Settler", {}) if k in body]
    if hands:
        out["work"] = list(max(hands, key=lambda p: sum(math.dist(p, q) < 5 for q in hands)))
    return out


def main() -> int:
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("recording", type=pathlib.Path)
    ask.add_argument("--out", type=pathlib.Path, required=True)
    ask.add_argument("--binary", type=pathlib.Path, default=ROOT / "target/release/saladin-client")
    ask.add_argument("--port", type=int, default=7790)
    ask.add_argument("--size", default="1280x720")
    ask.add_argument("--from", dest="start", type=float, default=0.5, help="minutes into the match")
    ask.add_argument("--to", type=float, default=99)
    ask.add_argument("--each", type=float, default=60, help="seconds of the match between looks")
    ask.add_argument("--frames", type=int, default=24)
    ask.add_argument("--zoom", type=float, default=7)
    ask.add_argument("--only", default="", help="of fight, march, site, work")
    args = ask.parse_args()
    shelve(args.recording, args.out / "data")
    game = Client(args.out, args.binary, args.port, args.size, SALADIN_FIXED_DT="0.004", SALADIN_UNCAPPED="1")
    names = []
    try:
        game.until("the title", lambda: game.button("Page(Replays)"), 90)
        game.click("Page(Replays)")
        game.click("Open(")
        game.until("the match", lambda: (c := game.query("client"))["screen"] == "Playing" and c["ready"], 120)
        due = int(args.start * 60 * 20)
        while due < args.to * 60 * 20:
            game.speed(16)
            game.query("clock", pause=False)
            last = -1
            while (now := game.query("tick"))["tick"] < due and now["phase"] != "Over" and now["tick"] != last:
                last = now["tick"]
                game.query("clock", pause_at=due)
                for _ in range(200):
                    if game.query("clock")["frozen"]:
                        break
            if now["phase"] == "Over" or game.query("tick")["tick"] < due:
                break
            game.speed(1)
            game.query("interface", shown=False)
            for what, at in subjects(game.rows()).items():
                if args.only and what not in args.only.split(","):
                    continue
                name = f"{due // 1200:02}{due // 20 % 60:02}-{what}"
                names.append(name)
                game.ask(screenshot=str(args.out / ".aim.png"), camera={"pos": at, "zoom": args.zoom})
                game.query("clock", pause=False)
                for n in range(args.frames):
                    game.ask(screenshot=str(args.out / f"{name}_{n:03}.png"))
                game.query("clock", pause=True)
            due += int(args.each * 20)
    finally:
        game.close()
    look = ["uv", "run", "-q", "--with", "numpy", "--with", "pillow", "--with", "scipy", "python", "-c", FLASH, str(args.out), *names]
    found = [json.loads(line) for line in subprocess.run(look, check=True, capture_output=True, text=True).stdout.splitlines()]
    for f in sorted(found, key=lambda f: -f["flash"]):
        print(f"{f['name']}: largest spot of one frame {f['flash']} pixels" + (f" in frame {f['frame']} at {f['at']}" if f["at"] else ""))
    return 0


if __name__ == "__main__":
    sys.exit(main())
