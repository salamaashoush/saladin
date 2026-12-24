"""Freestanding towers and the watchtowers they are upgraded into."""

import math

from kit import GOLD, IRON, METAL, TIMBER, VOID, WOOD, Drum, Kit, Plane, linear, scaled

from .parts import hatch, round_tower, square_tower
from .style import PLASTER, STYLES, TILE, cross, edges, loop_corners, roundel, scatter


def tower_crusader(low=False):
    kit = Kit("tower_crusader", STYLES["crusader"], low, seed=11)
    round_tower(kit, 0, 0, 0.385, 2.05, foot=0.090, foot_height=0.62, merlons=9, reach=0.058)
    hatch(kit, 0.05, 0.12, 2.06)
    _drum_banner(kit, 0.385, 1.86, cross)
    kit.flag(0, -0.05, 2.06, height=0.72, width=0.40, drop=0.22)
    scatter(kit, 0.42, 6, radius=(0.03, 0.05))
    return kit


def tower_ayyubid(low=False):
    kit = Kit("tower_ayyubid", STYLES["ayyubid"], low, seed=12)
    square_tower(kit, 0, 0, 0.355, 0.355, 0, 2.05, foot=0.11, foot_height=0.50, loops=(0.74,), bands=(1.28,), corbels=5, pitch=0.21, course=0.16, relief=0.013)
    hatch(kit, 0.05, 0.12, 2.06)
    for along, out in (((1, 0, 0), (0, -1, 0)), ((0, 1, 0), (1, 0, 0))):
        point = (out[0] * 0.355, out[1] * 0.355, 1.24)
        kit.cloth(point, along, out, 0.26, 0.62, roundel, swallow=True)
    kit.flag(0, -0.05, 2.06, height=0.72, width=0.40, drop=0.22)
    scatter(kit, 0.44, 6, radius=(0.03, 0.05))
    return kit


def watchtower_crusader(low=False):
    """Drum carrying a timber fighting gallery under a tiled cone."""
    kit = Kit("watchtower_crusader", STYLES["crusader"], low, seed=13)
    kit.masonry(Drum(0, 0, 0.47, 0.365, 0, 0.62), course=0.17, brick=0.30, relief=0.007, shade=0.94)
    shaft = Drum(0, 0, 0.355, 0.325, 0.62, 2.40)
    kit.masonry(shaft, brick=0.22)
    kit.string_course(shaft, 0.60, reach=0.04)
    for i in range(4):
        kit.loop(shaft, (i / 4) * shaft.length + 0.03, 1.12)
    sides = 10
    for i in range(sides):
        a0, a1 = (k * math.tau / sides for k in (i, i + 1))
        p, q = ((math.cos(a) * 0.455, math.sin(a) * 0.455) for a in (a0, a1))
        wall = Plane(p, q, 2.34, 2.74)
        kit.boards(wall)
        if not kit.low:
            u, z = wall.length / 2, 2.60
            kit.add([wall.at(u - 0.06, z - 0.05, 0.02), wall.at(u + 0.06, z - 0.05, 0.02), wall.at(u + 0.06, z + 0.05, 0.02), wall.at(u - 0.06, z + 0.05, 0.02)], [(0, 1, 2, 3)], VOID, WOOD)
        kit.beam((*p, 2.32), (*p, 2.78), 0.045)
        middle = (a0 + a1) / 2
        c, s = math.cos(middle), math.sin(middle)
        kit.beam((c * 0.30, s * 0.30, 2.02), (c * 0.435, s * 0.435, 2.35), 0.040)
    kit.disc(0, 0, 0.455, 2.36, color=scaled(TIMBER, 0.6), segments=sides)
    kit.cone_roof(0, 0, 0.495, 2.74, 0.62, TILE, sides=sides)
    _drum_banner(kit, 0.345, 1.98, cross, drop=0.72)
    kit.flag(0, 0, 3.30, height=0.50, width=0.38, drop=0.20)
    kit.launch += [(math.cos(a) * 0.46, math.sin(a) * 0.46, 2.58) for a in (0, math.pi / 2, math.pi, 3 * math.pi / 2)]
    scatter(kit, 0.42, 6, radius=(0.03, 0.05))
    return kit


def watchtower_ayyubid(low=False):
    """Square shaft, a stepped second stage and a domed lantern with a beacon."""
    kit = Kit("watchtower_ayyubid", STYLES["ayyubid"], low, seed=14)
    square_tower(kit, 0, 0, 0.345, 0.345, 0, 2.02, foot=0.12, foot_height=0.55, loops=(0.36,), bands=(1.16,), corbels=5, pitch=0.205, course=0.16, relief=0.013)
    half = 0.225
    for a, b in edges(loop_corners(0, 0, half, half)):
        wall = Plane(a, b, 2.03, 2.74)
        kit.masonry(wall, course=0.115, brick=0.20, dark=kit.style["dark"])
        kit.loop(wall, wall.length / 2, 2.42, width=0.09, tall=0.26)
    kit.block((0, 0, 2.765), (0.56, 0.56, 0.06), color=scaled(kit.warm, 1.02))
    for x, y in loop_corners(0, 0, 0.17, 0.17):
        kit.block((x, y, 2.90), (0.065, 0.065, 0.22), color=scaled(kit.warm, 1.0))
    kit.block((0, 0, 2.85), (0.16, 0.16, 0.10), color=IRON, surface=METAL)
    kit.block((0, 0, 2.92), (0.11, 0.11, 0.06), color=linear(0xE0702A))
    kit.block((0, 0, 3.035), (0.46, 0.46, 0.05), color=scaled(kit.warm, 1.02))
    kit.dome(0, 0, 0.20, 3.06, PLASTER, ribs=8, rise=1.05)
    for along, out in (((1, 0, 0), (0, -1, 0)), ((0, 1, 0), (1, 0, 0))):
        kit.cloth((out[0] * 0.345, out[1] * 0.345, 1.78), along, out, 0.26, 0.60, roundel, swallow=True)
    kit.flag(-0.27, 0.27, 2.03, height=1.30, width=0.38, drop=0.20)
    scatter(kit, 0.45, 6, radius=(0.03, 0.05))
    return kit


def _drum_banner(kit, r, z, emblem, drop=0.80):
    """Banners on the two faces the default camera sees."""
    for angle in (-math.pi / 2, 0.0):
        c, s = math.cos(angle), math.sin(angle)
        kit.cloth((c * (r + 0.005), s * (r + 0.005), z), (-s, c, 0), (c, s, 0), 0.26, drop, emblem)


BUILDERS = {
    "tower_crusader": tower_crusader,
    "tower_ayyubid": tower_ayyubid,
    "watchtower_crusader": watchtower_crusader,
    "watchtower_ayyubid": watchtower_ayyubid,
}
