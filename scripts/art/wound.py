"""Finds faces that are wound the wrong way round.

    blender -b --factory-startup -P scripts/art/wound.py -- [--only a,b]

A stone, a pane or a plank laid on something else and wound backwards is missing
in the game and bakes black into what lies beneath it. Rays are sent at every
model from all round and above. The inside of an open shell may well be seen from
behind; a face with another close under it may not.
"""
import argparse
import math
import sys
from collections import Counter
from pathlib import Path

import bpy
from mathutils import Vector
from mathutils.bvhtree import BVHTree

sys.path.insert(0, str(Path(__file__).resolve().parent))
from assets import ASSETS  # noqa: E402
from kit import CLOTH  # noqa: E402

GRID = 110
TURNS = 8
TILTS = (12, 40, 75)
# Rays that slip through a seam or in at a window are no fault.
SOME = 30
# How far below a face lies what it is laid on.
UNDER = 0.06


def rays(low, high):
    centre, reach = (low + high) / 2, (high - low).length / 2
    for tilt in TILTS:
        for turn in range(TURNS):
            a, b = math.tau * (turn + 0.37) / TURNS, math.radians(tilt)
            back = Vector((math.cos(a) * math.cos(b), math.sin(a) * math.cos(b), math.sin(b)))
            side = back.cross(Vector((0, 0, 1))).normalized()
            up = side.cross(back)
            for i in range(GRID):
                for j in range(GRID):
                    u, v = (2 * (i + 0.5) / GRID - 1) * reach, (2 * (j + 0.5) / GRID - 1) * reach
                    yield centre + side * u + up * v + back * reach * 2, -back


def behind(kit):
    points = [Vector(p) for p in kit.vertices]
    tree = BVHTree.FromPolygons(points, kit.faces)
    low = Vector(map(min, zip(*points)))
    high = Vector(map(max, zip(*points)))
    seen, front = Counter(), Counter()
    for start, way in rays(low, high):
        at, normal, face, _ = tree.ray_cast(start, way)
        if face is None or kit.classes[face] == CLOTH:
            continue
        if normal.dot(way) < 0.2:
            front[face] += 1
            continue
        _, below, _, _ = tree.ray_cast(at - normal * 1e-4 + way * 1e-3, normal, UNDER)
        if below is not None and below.dot(normal) < -0.8:
            seen[face] += 1
    return Counter({face: n for face, n in seen.items() if n >= SOME and n > front[face]})


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--only", default=",".join(ASSETS))
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else [])
    bad = 0
    for name in args.only.split(","):
        for coarse in (False, True):
            kit = ASSETS[name](coarse)
            seen = behind(kit)
            total = sum(seen.values())
            if not seen:
                continue
            bad += 1
            print(f"FAIL {name} ({'game' if coarse else 'detailed'}): {total} rays met the back of {len(seen)} faces")
            for face, rays_met in seen.most_common(4):
                points = [Vector(kit.vertices[i]) for i in kit.faces[face]]
                at = sum(points, Vector()) / len(points)
                print(f"    {rays_met} at ({at.x:.2f}, {at.y:.2f}, {at.z:.2f}), {len(points)} corners")
    print(f"{bad} meshes wound wrong")
    raise SystemExit(bool(bad))


if __name__ == "__main__":
    main()
