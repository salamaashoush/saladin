"""The great building of a realm on a 5 by 5 plot, in three stages of work."""

import math

from mathutils import Vector

from kit import CREAM, GOLD, METAL, TIMBER, VOID, WOOD, Arch, Drum, Plane, linear, scaled

from fort.style import PLASTER, STYLES, TILE, cross, edges, roundel
from town import parts as p
from town.civic import _rose, _stone_pile

from .common import BLUE, LEAD, WATER, arcade, cypress, kit, palm

SLATE = 0x75483A


def scaffold(k, x0, y0, x1, y1, z1, lift=0.55, step=0.62):
    """Pole and plank staging around a rectangle, standing 0.16 off the work."""
    for (ax, ay), (bx, by) in edges(p.rect(x0 - 0.16, y0 - 0.16, x1 + 0.16, y1 + 0.16)):
        length = abs(bx - ax) + abs(by - ay)
        count = max(1, round(length / step))
        for i in range(count):
            x, y = ax + (bx - ax) * i / count, ay + (by - ay) * i / count
            k.beam((x, y, 0), (x, y, z1 + 0.22), 0.034, scaled(TIMBER, 1.35))
        for j in range(1, int(z1 / lift) + 1):
            z = j * lift
            k.beam((ax, ay, z), (bx, by, z), 0.028, scaled(TIMBER, 1.2))
            out = Vector((by - ay, -(bx - ax), 0)).normalized()
            middle = Vector(((ax + bx) / 2, (ay + by) / 2, z + 0.022)) - out * 0.065
            if (i + j) % 3 != 2:
                k.block(middle, (abs(bx - ax) or 0.12, abs(by - ay) or 0.12, 0.022), color=scaled(TIMBER, 1.6), surface=WOOD, chamfer=0.003)


def crane(k, x, y, h=2.2, reach=0.9, yaw=0.0):
    c, s = math.cos(yaw), math.sin(yaw)
    for dx, dy in p.rect(-0.18, -0.18, 0.18, 0.18):
        k.beam((x + dx, y + dy, 0), (x, y, h * 0.8), 0.05, scaled(TIMBER, 1.1))
    k.beam((x, y, 0.4), (x, y, h), 0.07, scaled(TIMBER, 1.2))
    tip = (x + c * reach, y + s * reach, h + 0.28)
    k.beam((x - c * reach * 0.35, y - s * reach * 0.35, h - 0.10), tip, 0.055, scaled(TIMBER, 1.3))
    k.beam(tip, (tip[0], tip[1], h - 0.55), 0.014, p.SACKING)
    k.block((tip[0], tip[1], h - 0.65), (0.22, 0.16, 0.16))
    p.wheel(k, (x - s * 0.24, y + c * 0.24, 0.42), (-s, c, 0), r=0.26, width=0.03)


def shell(k, stage, x0, y0, x1, y1, z0, z1, **stone):
    """`p.shell`, with a wall's thickness showing while there is no roof on it."""
    x0, x1, y0, y1 = min(x0, x1), max(x0, x1), min(y0, y1), max(y0, y1)
    walls = p.shell(k, x0, y0, x1, y1, z0, z1, **stone)
    if stage < 3:
        t = 0.11
        a, b, c, d = p.rect(x0 + t, y0 + t, x1 - t, y1 - t)
        for start, end in ((a, d), (d, c), (c, b), (b, a)):
            k.masonry(Plane(start, end, z0, z1), course=0.15, brick=0.24, shade=0.9)
        for (px, py), (qx, qy) in edges(p.rect(x0 + t / 2, y0 + t / 2, x1 - t / 2, y1 - t / 2)):
            k.block(((px + qx) / 2, (py + qy) / 2, z1 - 0.02), (abs(qx - px) + t, abs(qy - py) + t, 0.05), spread=0.08)
    return walls


def yard(k, spots):
    for x, y in spots[:2]:
        _stone_pile(k, x, y)
    if len(spots) > 2:
        p.logs(k, *spots[2], 0.7, 3, 0.05, axis="x")


def buttress(k, x, y, sx, sy, z, reach=0.24, width=0.15):
    """Stepped pier against a wall, thrown outward along (sx, sy)."""
    for share, top in ((1.0, 0.55), (0.62, 0.86), (0.34, 1.0)):
        size = reach * share
        k.block((x + sx * size / 2, y + sy * size / 2, z * top / 2), (size if sx else width, size if sy else width, z * top), taper=0.006)


def lancets(k, wall, count, z0, z1, width=0.13, start=0.5):
    for i in range(count):
        u = wall.length * (i + start) / (count - 1 + 2 * start) if count > 1 else wall.length / 2
        arch = Arch(u, width, z0, z1)
        if not k.low:
            for j in range(6):
                a, b = u - width / 2 + width * j / 6, u - width / 2 + width * (j + 1) / 6
                p.patch(k, wall, a, b, z0, min(arch.height(a), arch.height(b)) + 0.005, 0.016, linear(0x27333D))
            p.patch(k, wall, u - 0.006, u + 0.006, z0, z1 - 0.02, 0.020, scaled(k.stone, 1.05), 0)
        k.arch_ring(wall, arch, width=0.035, proud=0.026, count=3)


def cathedral(low, stage):
    """Latin cross with a lantern tower, twin western towers and a ring of buttresses."""
    k = kit("cathedral", STYLES["crusader"], low, 210)
    nave_top, aisle_top = (0.55, 0.45) if stage == 1 else (1.95, 1.02)
    nave = shell(k, stage, -0.56, -1.95, 0.56, 1.62, 0, nave_top, course=0.15, brick=0.26)
    arms = shell(k, stage, -1.86, 0.08, 1.86, 1.14, 0, min(nave_top, 1.95), course=0.15, brick=0.26)
    aisles = [shell(k, stage, side * 0.56, -1.72, side * 1.08, 0.08, 0, aisle_top, course=0.14, brick=0.24) for side in (-1, 1)]
    apse = Drum(0, 1.62, 0.52, 0.52, 0, nave_top * 0.9, segments=16)
    k.masonry(apse, course=0.14, brick=0.22)
    if stage < 3:
        k.disc(0, 1.62, 0.52, nave_top * 0.9 - 0.02, color=scaled(k.mortar, 1.1))
    for side, aisle in zip((-1, 1), aisles):
        outer = aisle[1 if side > 0 else 3]
        for i in range(4):
            y = -1.58 + i * 0.50
            buttress(k, side * 1.08, y, side, 0, aisle_top * 1.05, 0.22)
        if stage > 1:
            lancets(k, outer, 4, 0.34, 0.78, 0.13, start=0.62)
            lancets(k, nave[1 if side > 0 else 3], 6, 1.32, 1.76, 0.12)
        for y in (0.08, 1.14):
            buttress(k, side * 1.72, y, 0, -1 if y < 0.5 else 1, nave_top * 0.95, 0.20)
    if stage > 1:
        for wall in (arms[1], arms[3]):
            lancets(k, wall, 2, 0.70, 1.55, 0.18, start=0.8)
        for i in range(5):
            k.loop(apse, apse.length * (0.06 + 0.11 * i), 1.10, width=0.10, tall=0.50)
    tower_top = {1: 0.62, 2: 2.05, 3: 2.75}[stage]
    fronts = []
    for x in (-0.86, 0.86):
        walls = shell(k, stage, x - 0.36, -2.28, x + 0.36, -1.56, 0, tower_top, course=0.15, brick=0.24)
        fronts.append(walls[0])
        for sx in (-1, 1):
            k.block((x + sx * 0.36, -2.28, tower_top * 0.42), (0.13, 0.13, tower_top * 0.84), taper=0.012)
        if stage > 1:
            for wall in walls:
                k.string_course(wall, 1.18, count=3, reach=0.03)
                lancets(k, wall, 1, 1.36, 1.86, 0.17)
        if stage > 2:
            for wall in walls:
                lancets(k, wall, 2, 2.10, 2.58, 0.13, start=0.8)
                k.string_course(wall, 2.70, count=3, reach=0.045)
            foot = p.rect(x - 0.41, -2.33, x + 0.41, -1.51)
            for a, b in edges(foot):
                k.tiles((*a, 2.76), (*b, 2.76), (x, -1.92, 3.86), (x, -1.92, 3.86), LEAD, row=0.12, tile=0.10)
            for a, b in foot:
                p.lathe(k, a * 0.99 + x * 0.01, b * 0.99 - 1.92 * 0.01, 2.72, [(0.05, 0), (0.05, 0.12), (0.01, 0.34)], scaled(k.stone, 1.05), sides=6)
            k.beam((x, -1.92, 3.80), (x, -1.92, 4.10), 0.030, GOLD, METAL)
            k.beam((x - 0.08, -1.92, 4.01), (x + 0.08, -1.92, 4.01), 0.028, GOLD, METAL)
            k.cloth((x, -2.31, 1.16), (1, 0, 0), (0, -1, 0), 0.34, 0.98, cross)
    west = Plane((-0.50, -2.12), (0.50, -2.12), 0, 0.60 if stage == 1 else 2.20, mitre=0)
    if stage == 1:
        k.masonry(west, course=0.15, brick=0.24)
    else:
        k.masonry(west, course=0.14, brick=0.24)
        k.floor(-0.50, -2.12, 0.50, -1.9, 2.20)
        for i, r in enumerate((0.0, 0.07, 0.14)):
            k.arch_ring(west, Arch(0.5, 0.46 + 2 * r, 0, 0.92 + r), width=0.065, proud=0.12 - 0.035 * i, count=6)
        p.door(k, west, 0.5, 0.44, 0.76, color=linear(0x6E3426))
        _rose(k, west, 0.5, 1.54, 0.29)
    if stage == 2:
        for y in [-1.80 + 0.36 * i for i in range(10)]:
            for side in (-1, 1):
                k.beam((side * 0.60, y, 1.95), (0, y, 2.60), 0.055, scaled(TIMBER, 1.25))
        k.beam((0, -1.9, 2.60), (0, 1.6, 2.60), 0.06, scaled(TIMBER, 1.1))
        for side in (-1, 1):
            for x in (0.8, 1.15, 1.5, 1.8):
                for sy in (-1, 1):
                    k.beam((side * x, 0.61 + sy * 0.56, 1.95), (side * x, 0.61, 2.48), 0.05, scaled(TIMBER, 1.25))
    if stage == 3:
        p.gable(k, -0.56, -1.95, 0.56, 1.62, 1.95, 0.66, axis="y", color=SLATE, over=0.06)
        p.gable(k, -1.86, 0.08, 1.86, 1.14, 1.95, 0.62, axis="x", color=SLATE, over=0.06)
        for side in (-1, 1):
            outer, inner = side * 1.16, side * 0.56
            a, b, c, d = (outer, -1.78, 0.99), (outer, 0.08, 0.99), (inner, -1.78, 1.28), (inner, 0.08, 1.28)
            k.tiles(*((a, b, c, d) if side > 0 else (b, a, d, c)), SLATE)
        k.cone_roof(0, 1.62, 0.58, 1.74, 0.42, SLATE, sides=16)
        lantern = shell(k, stage, -0.50, 0.11, 0.50, 1.11, 2.10, 3.12, course=0.14, brick=0.22)
        for wall in lantern:
            lancets(k, wall, 3, 2.62, 3.00, 0.13, start=0.7)
            k.string_course(wall, 3.08, count=4, reach=0.05)
        for a, b in edges(p.rect(-0.56, 0.05, 0.56, 1.17)):
            k.tiles((*a, 3.14), (*b, 3.14), (0, 0.61, 3.98), (0, 0.61, 3.98), LEAD, row=0.12, tile=0.10)
        k.beam((0, 0.61, 3.90), (0, 0.61, 4.36), 0.036, GOLD, METAL)
        k.beam((-0.12, 0.61, 4.22), (0.12, 0.61, 4.22), 0.034, GOLD, METAL)
        k.block((0, 0.61, 3.99), (0.09, 0.09, 0.09), color=GOLD, surface=METAL)
        p.steps(k, -0.80, 0.80, -2.30, 3, 0.05, 0.05)
        for x, y in ((-1.9, -1.5), (1.9, -1.5), (-1.7, 1.8), (1.75, 1.85)):
            cypress(k, x, y, 0.95)
    else:
        scaffold(k, -1.22, -2.10 if stage == 1 else -1.35, 1.22, -0.30, 0.55 if stage == 1 else 1.7)
        crane(k, 1.95, -0.75, 1.5 if stage == 1 else 2.5, yaw=math.pi)
        yard(k, [(-1.9, -1.2), (1.85, 1.75), (-1.75, 1.9)])
        for x, y in ((-2.0, -0.55), (-1.9, -0.32)):
            p.barrel(k, x, y)
        k.flag(-2.2, -2.2, 0, height=1.1, width=0.42, drop=0.24)
        if stage == 1:
            k.floor(-0.56, -1.95, 0.56, 1.62, 0.06, color=scaled(linear(0x8A7452), 1.0))
            k.floor(-1.86, 0.08, 1.86, 1.14, 0.05, color=scaled(linear(0x8A7452), 1.0))
    return k


def madrasa(low, stage):
    """Four halls round a court: a tall banded portal, ribbed domes and one square minaret."""
    k = kit("madrasa", STYLES["ayyubid"], low, 211)
    dark, h = k.style["dark"], 0.50 if stage == 1 else 1.22
    outer = shell(k, stage, -2.20, -1.85, 2.20, 2.20, 0, h, course=0.15, brick=0.26)
    court = [(-1.02, -0.92), (-1.02, 1.05), (1.02, 1.05), (1.02, -0.92)]
    inner = [Plane(a, b, 0, h) for a, b in edges(court)]
    for wall in inner:
        k.masonry(wall, course=0.15, brick=0.24)
        if stage > 1:
            arcade(k, wall, 4, 0.86, 0.32, dark)
    k.floor(-1.02, -0.92, 1.02, 1.05, 0.03, color=scaled(linear(0xCBB68E), 1.0), tile=0.26)
    if stage > 1:
        for wall in outer[1:]:
            lancets(k, wall, 5, 0.46, 0.84, 0.13)
        for i in range(4):
            u = (0.42, 0.92, 3.48, 3.98)[i]
            arch = Arch(u, 0.26, 0.28, 0.94)
            if not k.low:
                p.patch(k, outer[0], u - 0.10, u + 0.10, 0.34, 0.74, 0.016, VOID)
            k.arch_ring(outer[0], arch, width=0.05, proud=0.03, dark=dark, count=4)
    if stage == 1:
        k.floor(-2.20, -1.85, 2.20, -0.92, 0.10, color=scaled(linear(0x8A7452), 1.0))
        k.floor(-2.20, 1.05, 2.20, 2.20, 0.10, color=scaled(linear(0x8A7452), 1.0))
        k.floor(-2.20, -0.92, -1.02, 1.05, 0.10, color=scaled(linear(0x8A7452), 1.0))
        k.floor(1.02, -0.92, 2.20, 1.05, 0.10, color=scaled(linear(0x8A7452), 1.0))
    else:
        for x0, y0, x1, y1 in ((-2.20, -1.85, 2.20, -0.92), (-2.20, 1.05, 2.20, 2.20), (-2.20, -0.92, -1.02, 1.05), (1.02, -0.92, 2.20, 1.05)):
            k.floor(x0, y0, x1, y1, h + 0.02, color=scaled(linear(PLASTER), 0.94), tile=0.35)
        if stage == 3:
            for a, b in edges(p.rect(-2.20, -1.85, 2.20, 2.20)):
                k.crenellate(a, b, h, depth=0.08, base=0.06, height=0.15, pitch=0.24)
            for a, b in edges(court):
                k.crenellate(a, b, h, depth=0.06, base=0.05, height=0.08, pitch=0.22)
    top = {1: 0.62, 2: 1.70, 3: 2.12}[stage]
    porch = shell(k, stage, -0.62, -2.24, 0.62, -1.55, 0, top, course=0.12, brick=0.24, dark=dark)
    if stage > 1:
        arch = Arch(0.62, 0.72, 0, 1.52)
        if not k.low:
            for j in range(12):
                a, b = 0.26 + 0.06 * j, 0.32 + 0.06 * j
                p.patch(k, porch[0], a, b, 0, min(arch.height(a), arch.height(b)), 0.015, scaled(linear(0x4A3A2A), 1.0))
            for row in range(4):
                for j in range(7 - row):
                    u = 0.62 + (j - (6 - row) / 2) * 0.092
                    p.patch(k, porch[0], u - 0.034, u + 0.034, 1.00 + row * 0.10, 1.07 + row * 0.10, 0.024, scaled(linear(PLASTER), 1.05), 0)
        k.arch_ring(porch[0], arch, width=0.10, proud=0.05, dark=dark, count=8)
        p.door(k, porch[0], 0.62, 0.36, 0.68, pointed=True, dark=dark, color=linear(0x5A4128))
        k.floor(-0.62, -2.24, 0.62, -1.55, top + 0.01)
    if stage == 3:
        if not k.low:
            p.patch(k, porch[0], 0.10, 1.14, 1.72, 1.92, 0.018, linear(BLUE), 0)
            for j in range(12):
                p.patch(k, porch[0], 0.14 + j * 0.083, 0.19 + j * 0.083, 1.76, 1.88, 0.023, linear(0xD9B65C), 0)
        for a, b in edges(p.rect(-0.62, -2.24, 0.62, -1.55)):
            k.crenellate(a, b, top, depth=0.08, base=0.05, height=0.16, pitch=0.21)
        for x in (-1.12, 1.12):
            k.cloth((x, -1.86, 1.12), (1, 0, 0), (0, -1, 0), 0.28, 0.78, roundel)
    # The prayer hall and the founder's tomb.
    for x, y, r, hall in ((0, 1.62, 0.54, True), (-1.62, -1.36, 0.42, False)):
        base = r + 0.08
        cube = shell(k, stage, x - base, y - base * 0.98, x + base, y + base * 0.98, h if stage > 1 else 0.1, {1: 0.55, 2: 1.45, 3: 1.52}[stage], course=0.12, brick=0.2)
        k.floor(x - base, y - base * 0.98, x + base, y + base * 0.98, {1: 0.12, 2: 1.45, 3: 1.525}[stage])
        if stage == 1:
            continue
        drum = Drum(x, y, r, r, 1.52, 1.80 if stage == 3 else 1.70, segments=20)
        k.masonry(drum, course=0.10, brick=0.16)
        if stage == 2:
            for i in range(10):
                a = i * math.tau / 10
                c, s = math.cos(a) * r * 0.95, math.sin(a) * r * 0.95
                k.beam((x + c, y + s, 1.70), (x + c * 0.72, y + s * 0.72, 1.70 + r * 0.75), 0.035, scaled(TIMBER, 1.3))
                k.beam((x + c * 0.72, y + s * 0.72, 1.70 + r * 0.75), (x, y, 1.70 + r * 1.2), 0.035, scaled(TIMBER, 1.3))
            continue
        for i in range(12):
            k.loop(drum, (i + 0.5) / 12 * drum.length, 1.66, width=0.08, tall=0.14)
        k.string_course(drum, 1.78, reach=0.03, height=0.05)
        k.dome(x, y, r + 0.01, 1.82, 0x3F8E92 if hall else 0x4E8E8C, ribs=20 if hall else 14, rise=1.22, finial=True)
    x, y, half = 1.72, -1.40, 0.30
    levels = {1: ((half, 0, 0.75),), 2: ((half, 0, 2.10),), 3: ((half, 0, 2.55), (0.23, 2.62, 3.20))}[stage]
    for n, (w, z0, z1) in enumerate(levels):
        for a, b in edges(p.rect(x - w, y - w, x + w, y + w)):
            wall = Plane(a, b, z0, z1)
            k.masonry(wall, course=0.13, brick=0.19, dark=dark if n else None)
            if stage > 1:
                for z in ((1.52, 2.05) if n == 0 else (2.90,)):
                    if z < z1 - 0.2:
                        k.loop(wall, wall.length / 2, z, width=0.08, tall=0.26)
                k.string_course(wall, z1 - 0.32, count=3, reach=0.025, height=0.04)
        if stage == 3:
            k.block((x, y, z1 + 0.03), (w * 2 + 0.20, w * 2 + 0.20, 0.07))
            for a, b in edges(p.rect(x - w - 0.08, y - w - 0.08, x + w + 0.08, y + w + 0.08)):
                k.crenellate(a, b, z1 + 0.06, depth=0.04, base=0.03, height=0.07, pitch=0.13)
    if stage == 3:
        p.lathe(k, x, y, 3.26, [(0.15, 0), (0.15, 0.32), (0.20, 0.34), (0.20, 0.38)], scaled(linear(PLASTER), 1.0), sides=8, smooth=False)
        k.dome(x, y, 0.165, 3.64, 0x3F8E92, ribs=10, rise=1.45, finial=True)
        p.lathe(k, 0, 0.06, 0.03, [(0.30, 0), (0.32, 0.16), (0.26, 0.165), (0.25, 0.12)], [scaled(k.warm, 1.05)] * 3 + [WATER], sides=8, smooth=False)
        for tx, ty in ((-0.68, 0.70), (0.68, 0.70), (-0.68, -0.58), (0.68, -0.58)):
            cypress(k, tx, ty, 0.72, 0.03)
        p.steps(k, -0.40, 0.40, -2.26, 2, 0.05, 0.10)
        palm(k, -2.02, -2.18, 1.0)
    else:
        scaffold(k, -1.0, -2.06, -0.75, -1.9, 0.5) if stage == 1 else scaffold(k, x - half, y - half, x + half, y + half, 2.0)
        crane(k, 1.30, 0.10 if stage == 1 else -0.05, 1.4 if stage == 1 else 2.2, yaw=math.pi * 0.9) if stage == 1 else crane(k, 0.15, 0.05, 2.1, yaw=2.6)
        yard(k, [(-0.5, -0.45), (0.62, 0.62), (0.45, -0.60)])
        k.flag(-2.3, -2.3, 0, height=1.1, width=0.42, drop=0.24)
    return k


BUILDERS = {}
for name, build, side in (("cathedral", cathedral, "crusader"), ("madrasa", madrasa, "ayyubid")):
    for stage in (1, 2, 3):
        BUILDERS[f"{name}{'' if stage == 3 else f'_stage{stage}'}_{side}"] = lambda low=False, b=build, s=stage: b(low, s)
