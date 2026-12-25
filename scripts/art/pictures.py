"""Pictures for the build menu of what is laid in the ground and has no model.

    blender -b --factory-startup -noaudio -P scripts/art/pictures.py -- [--out DIR]
"""

import argparse
import math
import random
import sys
from pathlib import Path

sys.path[:0] = [str(Path(__file__).parent), str(Path(__file__).parent / "landmarks")]

import bpy
from mathutils import Vector

import scale
import studio
from icons import frame
from kit import linear, scaled
from landmarks.common import FIELD, kit

ROOT = Path(__file__).resolve().parents[2]
TURF, EARTH, COBBLE = linear(0x6E8238), linear(0x9A7F58), linear(0xB0A084)
LONG, BROAD, DEEP = 3.0, 2.6, 0.32


def sod(k, x0, x1, top, rng):
    """A strip of cut turf with grass on it."""
    k.block(((x0 + x1) / 2, 0, top - DEEP / 2), (x1 - x0, LONG, DEEP), color=scaled(EARTH, 0.7), chamfer=0.03)
    k.block(((x0 + x1) / 2, 0, top), (x1 - x0, LONG, 0.06), color=TURF, chamfer=0.03)
    for _ in range(int((x1 - x0) * LONG * 60)):
        x, y = rng.uniform(x0 + 0.05, x1 - 0.05), rng.uniform(-LONG / 2 + 0.05, LONG / 2 - 0.05)
        tall, lean = rng.uniform(0.07, 0.17), rng.uniform(-0.05, 0.05)
        k.beam((x, y, top), (x + lean, y + lean, top + tall), 0.018, scaled(TURF, rng.uniform(0.8, 1.5)), 3)


def road():
    k, rng = kit("road", FIELD, False, 91), random.Random(3)
    half = 0.86
    sod(k, -BROAD / 2, -half, 0.05, rng)
    sod(k, half, BROAD / 2, 0.05, rng)
    k.block((0, 0, -DEEP / 2), (half * 2 + 0.1, LONG, DEEP), color=EARTH, chamfer=0.02)
    pitch = scale.touch("stone") / 1.6
    rows, across = int(LONG / pitch), int(half * 2 / pitch)
    for row in range(rows):
        for n in range(across + 1):
            x = -half + (n + 0.5 * (row % 2)) * pitch + rng.uniform(-0.02, 0.02)
            y = -LONG / 2 + (row + 0.5) * pitch + rng.uniform(-0.02, 0.02)
            if abs(x) > half - rng.uniform(0.04, 0.22) or rng.random() < 0.05:
                continue
            crown = 0.05 * (1 - (x / half) ** 2)
            size = pitch * rng.uniform(0.82, 0.96)
            k.block((x, y, crown), (size, size * rng.uniform(0.85, 1.0), 0.10), color=scaled(COBBLE, rng.uniform(0.72, 1.12)), yaw=rng.uniform(-0.2, 0.2), chamfer=0.035)
    return k


def ditch():
    k, rng = kit("ditch", FIELD, False, 92), random.Random(5)
    half, down = 0.80, -0.75
    sod(k, -BROAD / 2, -half, 0.05, rng)
    sod(k, half, BROAD / 2, 0.05, rng)
    end = LONG / 2
    for side in (-1, 1):
        foot, lip = side * 0.28, side * half
        face = [(lip, -end, 0.03), (lip, end, 0.03), (foot, end, down), (foot, -end, down)]
        k.add(face, [(0, 1, 2, 3) if side < 0 else (3, 2, 1, 0)], scaled(EARTH, 0.85 if side < 0 else 0.7))
        k.block((side * (half + 0.24), 0, down / 2 - 0.02), (0.5, LONG, -down), color=scaled(EARTH, 0.7), chamfer=0.0)
        for _ in range(26):
            t = rng.random()
            k.block((lip + (foot - lip) * t, rng.uniform(-end + 0.1, end - 0.1), 0.03 + (down - 0.03) * t), (0.13, 0.11, 0.09), color=scaled(EARTH, rng.uniform(0.6, 1.15)), yaw=rng.uniform(0, 3), chamfer=0.02)
    k.block((0, 0, down - 0.05), (0.6, LONG, 0.1), color=scaled(EARTH, 0.5), chamfer=0.0)
    return k


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, default=ROOT / "assets" / "models_v2" / "buildings")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else [])
    for name, build in (("road", road), ("ditch", ditch)):
        studio.reset((256, 256), 96, transparent=True)
        shape = build().build()
        shape.data.materials.clear()
        shape.data.materials.append(studio.vertex_color_material(studio.TEAM_COLORS["neutral"], shape.data.color_attributes[0].name))
        shape.rotation_euler.z = math.radians(-62)
        bpy.context.view_layer.update()
        frame(studio.camera(Vector((0, 0, 0)), 10))
        studio.render(args.out.resolve() / f"{name}_neutral.png")
        print(f"MADE {name}")


if __name__ == "__main__":
    main()
