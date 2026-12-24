#!/usr/bin/env python3
"""Shoots named scenes and compares them with an earlier set.

    python3 scripts/visual.py --bless                 # keep what is drawn now
    python3 scripts/visual.py                         # shoot again and compare
    python3 scripts/visual.py --scenes town,wall --out ~/shots --only-shoot

Every scene is stopped on an exact tick with one tick to a frame, so the same
build draws the same picture twice. A scene that changed leaves `<scene>.png`,
`<scene>.base.png` and `<scene>.diff.png`. Comparing needs ImageMagick.
"""

from __future__ import annotations

import argparse
import pathlib
import shutil
import subprocess
import sys

from playtest import ROOT, Client, Refused, buildings, sound

BASELINE = ROOT / "tests/visual"
TICK = 160
# The last bit of a blend is not a promise, even on one card.
TOLERANCE = 0.002

# How much ground each shows. The first few look at a real match, "start" at the
# Keep and the others at a place of that kind; the rest are the renderer's own.
PLACES = {"city": "City", "village": "Village", "well": "Well", "khan": "Khan"}
SCENES: dict[str, float | None] = {
    "start": 16,
    "city": 14,
    "village": 9,
    "well": 9,
    "khan": 9,
    "lineup": None,
    "poses": None,
    "buildings": None,
    "town": None,
    "wall": None,
    "works": None,
    "battle": None,
    "fire": None,
}


def shoot(scene: str, zoom: float | None, args: argparse.Namespace) -> pathlib.Path:
    show = {"SALADIN_OPEN": "1"} if scene in PLACES else {} if scene == "start" else {"SALADIN_SHOW": scene}
    folder = args.out / f".{scene}"
    game = Client(folder, args.binary, args.port, args.size, SALADIN_AUTO="1", SALADIN_FIXED_DT="0.05", **show)
    try:
        game.query("clock", pause_at=TICK)
        game.until("a match on the screen", lambda: game.query("client")["ready"], 120)
        game.until(f"tick {TICK}", lambda: game.query("clock")["frozen"], 60)
        camera = {}
        if "SALADIN_SHOW" not in show:
            sound(game)
            rows = game.rows()
            places = [s["at"] for s in rows["Site"].values() if s["kind"] == PLACES.get(scene)]
            at = places[0] if places else next(iter(buildings(rows, "Keep").values()))["at"]
            camera = {"pos": [at["tx"] + 0.5, at["ty"] + 0.5]}
        if args.zoom or zoom:
            camera["zoom"] = args.zoom or zoom
        picture = args.out / f"{scene}.png"
        game.ask(screenshot=str(picture), **({"camera": camera} if camera else {}))
    finally:
        game.close()
    faults = [line for line in (folder / "client.log").read_text().splitlines() if " ERROR " in line or "panicked at" in line]
    if faults:
        raise Refused(faults[0])
    shutil.rmtree(folder)
    return picture


def changed(new: pathlib.Path, old: pathlib.Path, diff: pathlib.Path) -> float:
    """Share of pixels that differ."""
    size = subprocess.run(["magick", "identify", "-format", "%w %h ", new, old], capture_output=True, text=True, check=True)
    w, h, *other = map(int, size.stdout.split())
    if other != [w, h]:
        return 1.0
    said = subprocess.run(["magick", "compare", "-metric", "AE", "-fuzz", "1%", new, old, diff], capture_output=True, text=True)
    return float(said.stderr.split()[0]) / (w * h)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--scenes", default=",".join(SCENES), help=f"comma list; default all: {', '.join(SCENES)}")
    parser.add_argument("--out", type=pathlib.Path, default=ROOT / "target/visual")
    parser.add_argument("--binary", type=pathlib.Path, default=ROOT / "target/debug/saladin-client")
    parser.add_argument("--port", type=int, default=7791)
    parser.add_argument("--size", default="1600x900")
    parser.add_argument("--zoom", type=float, help="tiles across, for every scene")
    what = parser.add_mutually_exclusive_group()
    what.add_argument("--bless", action="store_true", help="keep these pictures to compare with later")
    what.add_argument("--only-shoot", action="store_true", help="compare with nothing")
    args = parser.parse_args()
    names = args.scenes.split(",")
    if unknown := [n for n in names if n not in SCENES]:
        parser.error(f"unknown scenes: {', '.join(unknown)}")
    args.out = args.out.expanduser().resolve()
    BASELINE.mkdir(parents=True, exist_ok=True)

    wrong = 0
    for name in names:
        try:
            picture = shoot(name, SCENES[name], args)
        except Refused as why:
            print(f"  {name}: FAILED: {why}")
            wrong += 1
            continue
        base = BASELINE / picture.name
        if args.only_shoot:
            print(f"  {name}: {picture}")
        elif args.bless:
            shutil.copyfile(picture, base)
            print(f"  {name}: kept")
        elif not base.exists():
            print(f"  {name}: nothing to compare with; run --bless first")
            wrong += 1
        elif (share := changed(picture, base, args.out / f"{name}.diff.png")) > TOLERANCE:
            shutil.copyfile(base, args.out / f"{name}.base.png")
            print(f"  {name}: CHANGED, {share:.2%} of the picture; see {args.out}")
            wrong += 1
        else:
            print(f"  {name}: the same ({share:.3%})")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
