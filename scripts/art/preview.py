"""Look at assets with the client's camera and light.

    blender -b --factory-startup -noaudio -t 8 -P scripts/art/preview.py -- --out FILE [--only a,b] [--view 3.3] [--behind] [--source] [--columns 4] [--spacing 3]

`--source` renders the detailed kit mesh without baking, which is the quick way
to iterate on shape. Without it the baked files in assets/models_v2 are used.
Names may be `castle_<faction>` or `town_<faction>` for an assembled scene.
"""

import argparse
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import bpy
from mathutils import Vector

import figures
import scale
import scenes
import studio
from assets import ASSETS
from sculptures import catalogue

ROOT = Path(__file__).resolve().parents[2]
BAKED, UNITS = ROOT / "assets" / "models_v2" / "buildings", ROOT / "assets" / "models" / "units"


MODELS = {name: (build, spec) for name, build, spec in catalogue()}


def place(name, at, yaw=0.0, z=0.0, source=False):
    faction = name.rsplit("_", 1)[1]
    team = studio.TEAM_COLORS[faction]
    if not source:
        root = studio.load(BAKED / f"{name}.glb", at, yaw, team, BAKED / name)
        root.location.z = z
        root.scale = [scale.grown(name)] * 3
        return
    mesh = bpy.data.meshes.get(name)
    if mesh:
        obj = bpy.data.objects.new(name, mesh)
        bpy.context.scene.collection.objects.link(obj)
    else:
        obj = ASSETS[name](False).build()
        obj.data.materials.append(studio.vertex_color_material(team, "Col"))
    obj.location, obj.rotation_euler = (at[0], at[1], z), (0, 0, yaw)
    obj.scale = [scale.grown(name)] * 3


def unit(name, at, yaw=0.0, z=0.0, holder="crusader"):
    """A soldier of the game, or one of the new figures and props, dyed for show."""
    faction = name.rsplit("_", 1)[-1]
    path = UNITS / f"{name}.glb"
    if name in MODELS:
        build, spec = MODELS[name]
        team = studio.TEAM_COLORS.get(faction if faction in studio.TEAM_COLORS else holder)
        shown = figures.show(build(), at, yaw, studio.srgb(team), spec.get("tunic", 0.0), z, spec["folder"] == "units")
        if spec["folder"] == "units":
            shown.scale = [scale.MAN / scale.LIBRARY["filed_man"]] * 3
    elif path.exists():
        studio.load(path, at, yaw, studio.TEAM_COLORS[faction]).location.z = z


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--only", default=",".join(ASSETS))
    parser.add_argument("--view", type=float, default=3.3)
    parser.add_argument("--behind", action="store_true")
    parser.add_argument("--source", action="store_true")
    parser.add_argument("--columns", type=int, default=4)
    parser.add_argument("--spacing", type=float, default=3.0)
    parser.add_argument("--size", default="1920x1080")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :])
    yaw = math.pi if args.behind else 0.0
    studio.reset(tuple(int(v) for v in args.size.split("x")), 96)
    studio.ground()
    right, up = studio.screen_axes(yaw)
    names = args.only.split(",")
    rows = math.ceil(len(names) / args.columns)
    for i, name in enumerate(names):
        column, row = i % args.columns, i // args.columns
        width = min(args.columns, len(names) - row * args.columns)
        origin = right * (column - (width - 1) / 2) * args.spacing - up * (row - (rows - 1) / 2) * args.spacing * 1.25
        kind, faction = name.rsplit("_", 1)
        if kind in scenes.SCENES:
            scenes.SCENES[kind](faction, origin, lambda *a, **k: place(*a, source=args.source, **k), lambda *a, faction=faction, **k: unit(*a, holder=faction, **k))
            continue
        place(name, origin, source=args.source)
        front = origin - up * args.spacing * 0.42 + right * args.spacing * 0.2
        if faction != "neutral":
            unit("settler_man_crusader_1", front)
    studio.camera(Vector((0, 0, 0.7)), args.view, yaw)
    studio.render(args.out.resolve())


if __name__ == "__main__":
    main()
