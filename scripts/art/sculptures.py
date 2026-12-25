"""Write the vertex-coloured models: people, mounts, engines and nature.

    blender -b --factory-startup -noaudio -t 4 -P scripts/art/sculptures.py -- [--only prefix,prefix] [--out DIR]
"""

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

from landmarks.city import layout
from nature import NATURE
from people.life import LIFE
from people.roster import KINDS
from people.ships import SHIPS
from people.wild import WILD
from people.works import WORKS
from town.life import document

ROOT = Path(__file__).resolve().parents[2]

MOVING = tuple(f"Wheel{end}{side}" for end in "FB" for side in "LR") + ("Windlass", "Bucket")


def catalogue():
    """(name, builder, settings) of every model, in the order it is written."""
    for kind, spec in KINDS.items():
        for n in range(1, spec["variants"] + 1):
            yield f"{kind}_{n}", lambda n=n, spec=spec: spec["build"](n).finish(), {**spec, "folder": "units"}
    for name, (folder, build) in (WORKS | SHIPS | WILD).items():
        yield name, lambda build=build: build().shade(alone=MOVING), {"folder": folder}
    for name, (build, levels) in LIFE.items():
        for detail in range(levels):
            yield name + (f"_lod{detail}" if detail else ""), lambda build=build, detail=detail: build(detail=detail).shade(alone=MOVING).reduced(), {"folder": "props"}
    for name, (build, levels) in NATURE.items():
        for detail in range(levels):
            reach = 0.45 if name.startswith(("tree", "cliff")) else 0.22
            yield name + (f"_lod{detail}" if detail else ""), lambda build=build, detail=detail, reach=reach: build(detail).shade(reach=reach, depth=0.80), {"folder": "props"}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--only")
    parser.add_argument("--out", type=Path, default=ROOT / "assets" / "models_v2")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else [])
    prefixes = tuple(args.only.split(",")) if args.only else ("",)
    for name, build, spec in catalogue():
        if not name.startswith(prefixes):
            continue
        model = build()
        model.write(args.out / spec["folder"] / f"{name}.glb")
        low, high = model.bounds()
        print(f"MADE {name}: {model.triangles()} triangles, {high[0] - low[0]:.2f} x {high[2] - low[2]:.2f} x {high[1]:.2f}")
    roster = {kind: {k: spec[k] for k in ("variants", "motion", "tunic", "caparison")} for kind, spec in KINDS.items()}
    (args.out / "units" / "roster.json").write_text(json.dumps(roster, indent=1) + "\n")
    # Game axes about the city's centre: x east, z toward the default camera, turn about +y in degrees.
    city = [{"piece": f"{piece}_neutral", "x": round(x, 4), "z": round(-y, 4), "turn": turn} for piece, x, y, turn in layout()]
    (args.out / "buildings" / "holy_city.json").write_text(json.dumps(city, indent=1) + "\n")
    (args.out / "props" / "town_life.json").write_text(json.dumps(document(), indent=1) + "\n")


if __name__ == "__main__":
    main()
