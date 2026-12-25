"""Towers and wall rings shared by the keeps and the freestanding pieces."""

import math

import scale
from kit import TIMBER, WOOD, Drum, Plane, linear, scaled

from .style import edges, loop_corners

QUARTERS = [i * math.pi / 2 for i in range(4)]


def square_tower(kit, x, y, w, d, z0, z1, foot=0.0, foot_height=0.5, loops=(0.45,), bands=(), reach=0.07, corbels=5, pitch=scale.PITCH, launch=True, **stone):
    """Rectangular tower, half extents w by d. `foot` is how far the talus spreads."""
    corners = loop_corners(x, y, w, d)
    walls = []
    for a, b in edges(corners):
        wall = Plane(a, b, z0 + (foot_height if foot else 0), z1)
        kit.masonry(wall, **stone)
        if foot:
            kit.masonry(Plane(a, b, z0, z0 + foot_height, -foot, 0), course=0.17, brick=0.32, relief=0.007, shade=0.94)
            kit.string_course(wall, z0 + foot_height - 0.01, count=4)
        for fraction in loops:
            kit.loop(wall, wall.length / 2, z0 + (z1 - z0) * fraction)
        for z in bands:
            kit.string_course(wall, z, count=5)
        kit.parapet(a, b, z1, reach=reach, corbels=corbels, pitch=pitch)
        walls.append(wall)
    kit.floor(x - w - reach, y - d - reach, x + w + reach, y + d + reach, z1 + 0.012)
    if launch:
        z = z0 + (z1 - z0) * 0.6
        kit.launch += [(x, y - d, z), (x + w, y, z), (x, y + d, z), (x - w, y, z)]
    return walls


def round_tower(kit, x, y, r, z1, foot=0.12, foot_height=0.8, merlons=None, reach=0.07, loop=0.48, launch=True):
    """Drum rising out of a conical talus."""
    base = Drum(x, y, r + foot, r + 0.015, 0, foot_height)
    shaft = Drum(x, y, r, r - 0.012, foot_height, z1)
    kit.masonry(base, course=0.17, brick=0.30, relief=0.007, shade=0.94)
    kit.masonry(shaft, course=0.15, brick=0.23)
    kit.string_course(shaft, foot_height - 0.02, reach=0.04)
    for angle in QUARTERS:
        u = angle / math.tau * shaft.length
        kit.loop(shaft, u + 0.03, foot_height + (z1 - foot_height) * loop)
    kit.disc(x, y, r + reach, z1 + 0.012)
    kit.ring_parapet(x, y, r, z1, merlons, reach=reach)
    if launch:
        kit.launch += [(x + math.cos(a) * r, y + math.sin(a) * r, z1 * 0.62) for a in QUARTERS]
    return shaft


def hatch(kit, x, y, z, size=0.18):
    kit.detail += 1
    kit.block((x, y, z + 0.015), (size, size, 0.03), color=scaled(TIMBER, 0.95), surface=WOOD)
    kit.detail -= 1


def portcullis(kit, x, y, half, top, crown):
    """Grille across an opening; `crown(x)` gives the clear height."""
    count = max(3, round(half * 2 / 0.075 / kit.man))
    for i in range(count):
        px = x - half + (i + 0.5) * 2 * half / count
        kit.beam((px, y, 0.0), (px, y, min(top, crown(px))), 0.020, linear(0x5A4632))
    for z in (top * 0.2, top * 0.4, top * 0.6):
        kit.beam((x - half, y - 0.004, z), (x + half, y - 0.004, z), 0.020, linear(0x5A4632))


def recess(kit, wall, arch, depth, color):
    """Side walls, soffit and back of an arched opening."""
    curve = [(arch.u - arch.width / 2, arch.z0)] + [(u, z) for u, z, _, _ in arch.curve(5)] + [(arch.u + arch.width / 2, arch.z0)]
    points = [wall.straight(u, z, d) for d in (0.0, -depth) for u, z in curve]
    n = len(curve)
    kit.add(points, [(i + 1, i, n + i, n + i + 1) for i in range(n - 1)], scaled(kit.mortar, 0.85))
    kit.add([wall.straight(u, z, -depth) for u, z in curve], [tuple(range(n))[::-1]], color, WOOD)

