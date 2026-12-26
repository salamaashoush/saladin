"""Barracks, stable, siege workshop and field camp."""

import math

from mathutils import Vector

from kit import CLOTH, CREAM, IRON, METAL, TEAM, TIMBER, VOID, WOOD, Kit, Plane, linear, scaled

from fort.parts import round_tower, square_tower
from fort.style import PLASTER, STYLES, TILE, cross, edges, roundel

from . import parts as p
from .food import REED, SHINGLE


def _dummy(kit, x, y, team=True):
    """Straw man on a post."""
    kit.beam((x, y, 0), (x, y, 0.60), 0.034)
    kit.beam((x - 0.17, y, 0.42), (x + 0.17, y, 0.42), 0.030)
    p.lathe(kit, x, y, 0.20, [(0.055, 0), (0.085, 0.10), (0.095, 0.22), (0.045, 0.27)], TEAM if team else p.STRAW, CLOTH, sides=8)
    p.lathe(kit, x, y, 0.48, [(0.035, 0), (0.055, 0.05), (0.03, 0.11)], p.STRAW, CLOTH, sides=7)


def _target(kit, x, y):
    for side in (-1, 1):
        kit.beam((x + side * 0.12, y - 0.02, 0), (x, y + 0.02, 0.56), 0.026)
    kit.beam((x, y + 0.20, 0), (x, y + 0.02, 0.52), 0.026)
    n, c = 10 if kit.low else 20, Vector((x, y - 0.03, 0.34))
    for r, d, color in ((0.17, 0.0, scaled(p.STRAW, 1)), (0.12, 0.004, TEAM), (0.055, 0.008, CREAM)):
        if kit.low and d:
            continue
        ring = [c + Vector((math.cos(i / n * math.tau) * r, -d, math.sin(i / n * math.tau) * r)) for i in range(n)]
        kit.add(ring, [tuple(range(n))], color, CLOTH)
        if not d:
            kit.add([v + Vector((0, 0.04, 0)) for v in ring] + ring, [tuple(reversed(range(n)))] + [(i, (i + 1) % n, n + (i + 1) % n, n + i) for i in range(n)], color, CLOTH)


def barracks_crusader(low=False, large=False):
    """Barracks with a round stair tower and a drill yard. The large one is a hall of arms two floors high."""
    kit = Kit(f"barracks_{'large_' if large else ''}crusader", STYLES["crusader"], low, seed=101)
    head, top = (1.62, 2.40) if large else (1.10, 1.72)
    walls = p.shell(kit, -0.52, 0.02, 0.86, 0.84, 0, head, course=0.14)
    p.back_windows(kit, walls, 0.72, shutters=False)
    p.gable(kit, -0.52, 0.02, 0.86, 0.84, head, 0.50, color=TILE)
    if large:
        p.back_windows(kit, walls, 1.22, shutters=False)
        kit.string_course(walls[0], 1.12, reach=0.03, height=0.04)
        kit.string_course(walls[1], 1.12, reach=0.03, height=0.04)
        for u in (0.28, 0.56, 0.84, 1.12):
            p.window(kit, walls[0], u, 1.26, 0.14, 0.26, shutters=False)
        for u in (0.24, 0.58):
            p.window(kit, walls[1], u, 1.26, 0.14, 0.26, shutters=False)
        round_tower(kit, 0.71, 0.69, 0.190, 2.02, foot=0.05, foot_height=0.40, merlons=7, reach=0.045, launch=False)
        kit.flag(0.71, 0.69, 2.03, height=0.50, width=-0.36, drop=0.20)
        kit.cloth((-0.30, 0.02, 1.52), (1, 0, 0), (0, -1, 0), 0.20, 0.62, cross)
    kit.string_course(walls[0], 0.62, reach=0.03, height=0.04)
    round_tower(kit, -0.64, 0.14, 0.255, top, foot=0.06, foot_height=0.40, merlons=8, reach=0.05, launch=False)
    p.door(kit, walls[0], 0.72, wide=1.3, color=scaled(TIMBER, 1.1))
    for u in (0.40, 0.72, 1.06):
        p.window(kit, walls[0], u, 0.76, 0.13, 0.20, shutters=False)
    for u in (0.24, 0.58):
        p.window(kit, walls[1], u, 0.76, 0.13, 0.20, shutters=False)
    for u in (0.36, 1.12):
        p.shield(kit, walls[0], u, 0.42, 0.17)
    kit.cloth((0.72, 0.02, 1.06), (1, 0, 0), (0, -1, 0), 0.20, 0.44, cross)
    kit.cloth((0.86, 0.43, 0.60), (0, 1, 0), (1, 0, 0), 0.30, 0.42, cross)
    kit.flag(-0.64, 0.14, top + 0.01, height=0.60, width=0.42, drop=0.22)
    p.weapon_rack(kit, 0.62, -0.20, 0.46, 6)
    _dummy(kit, -0.44, -0.50)
    _dummy(kit, 0.02, -0.62)
    _target(kit, 0.62, -0.62)
    p.fence(kit, [(-0.90, -0.24), (-0.90, -0.90), (0.90, -0.90), (0.90, -0.40)])
    p.barrel(kit, -0.16, -0.12)
    p.crate(kit, -0.78, -0.30, size=0.16, yaw=0.3)
    return kit


def barracks_ayyubid(low=False, large=False):
    """Walled drill court with a tall striped iwan and a corner tower. The large one has an upper hall and a tower at both ends."""
    kit = Kit(f"barracks_{'large_' if large else ''}ayyubid", STYLES["ayyubid"], low, seed=102)
    gate, top = (1.76, 2.20) if large else (1.30, 1.52)
    dark = kit.style["dark"]
    walls = p.shell(kit, -0.86, 0.06, 0.86, 0.84, 0, 0.92, course=0.14)
    p.back_windows(kit, walls, 0.50, 0.11, 0.22, shutters=False)
    for a, b in edges(p.rect(-0.86, 0.06, 0.86, 0.84)):
        kit.crenellate(a, b, 0.92, depth=0.07, base=0.05, height=0.12, pitch=0.20)
    kit.floor(-0.86, 0.06, 0.86, 0.84, 0.935, color=scaled(linear(PLASTER), 0.95))
    iwan = p.shell(kit, -0.34, -0.06, 0.34, 0.30, 0, gate, course=0.11, dark=dark)
    kit.crenellate((-0.34, -0.03), (0.34, -0.03), gate, depth=0.07, base=0.05, height=0.13, pitch=0.17)
    kit.floor(-0.34, -0.06, 0.34, 0.30, gate + 0.01)
    if large:
        p.window(kit, iwan[0], 0.34, 1.28, 0.20, 0.32, shutters=False)
        hall = p.shell(kit, -0.60, 0.28, 0.54, 0.82, 0.94, 1.48, course=0.12)
        p.back_windows(kit, hall, 1.18, 0.11, 0.20, shutters=False)
        for a, b in edges(p.rect(-0.60, 0.28, 0.54, 0.82)):
            kit.crenellate(a, b, 1.48, depth=0.06, base=0.05, height=0.11, pitch=0.18)
        kit.floor(-0.60, 0.28, 0.54, 0.82, 1.495, color=scaled(linear(PLASTER), 0.95))
        kit.dome(-0.02, 0.56, 0.25, 1.50, PLASTER, ribs=10)
        square_tower(kit, -0.72, 0.70, 0.19, 0.19, 0, top, loops=(0.5, 0.82), corbels=3, pitch=0.16, reach=0.035, launch=False)
        kit.flag(-0.72, 0.70, top + 0.01, height=0.60, width=0.26, drop=0.20)
    p.door(kit, iwan[0], 0.34, wide=1.4, pointed=True, dark=dark, color=linear(0x4B3A2A))
    for u in (0.2, 0.5):
        p.window(kit, walls[1], u, 0.44, 0.11, 0.26, shutters=False)
    square_tower(kit, 0.72, 0.70, 0.19, 0.19, 0, top, loops=(0.8,), corbels=3, pitch=0.16, reach=0.035, launch=False)
    if not large:
        kit.dome(-0.42, 0.50, 0.24, 0.94, PLASTER, ribs=10)
    kit.flag(0.72, 0.70, top + 0.01, height=0.60, width=0.26, drop=0.20)
    for x in (-0.60, 0.60):
        kit.cloth((x, 0.06, 0.86), (1, 0, 0), (0, -1, 0), 0.20, 0.34, roundel, swallow=True)
    p.weapon_rack(kit, 0.60, -0.22, 0.44, 6)
    _dummy(kit, -0.50, -0.46)
    _dummy(kit, -0.10, -0.62)
    _target(kit, 0.46, -0.66)
    for a, b in (((-0.88, 0.02), (-0.88, -0.88)), ((-0.88, -0.88), (-0.30, -0.88)), ((0.30, -0.88), (0.88, -0.88)), ((0.88, -0.88), (0.88, -0.30))):
        size = (0.09, abs(b[1] - a[1]) + 0.09, 0.24) if a[0] == b[0] else (abs(b[0] - a[0]) + 0.09, 0.09, 0.24)
        kit.block(((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, 0.12), size, color=linear(p.MUD), chamfer=0.022)
    p.jar(kit, -0.72, -0.10, r=0.06)
    p.jar(kit, -0.58, -0.06, r=0.055)
    return kit


def stable(faction, low):
    """Row of open stalls on a paddock with hay and a trough."""
    kit = Kit(f"stable_{faction}", STYLES[faction], low, seed=103)
    crusader = faction == "crusader"
    finish = "stone" if crusader else "plaster"
    walls = p.shell(kit, -0.88, 0.52, 0.88, 0.86, 0, 1.04, finish)
    for u in (0.35, 0.88, 1.41):
        p.window(kit, walls[2], u, 0.72, 0.16, 0.12, shutters=False)
    for x in (-0.88, 0.78):
        p.shell(kit, x, 0.12, x + 0.10, 0.52, 0, 1.04, finish)
    front = Plane((-0.78, 0.52), (0.78, 0.52), 0, 1.04)
    if not low:
        p.patch(kit, front, 0, front.length, 0, 0.98, 0.019, scaled(TIMBER, 0.55))
    for i in range(5):
        x = -0.78 + i * 0.39
        kit.beam((x, 0.13, 0), (x, 0.13, 1.0), 0.065)
        if 0 < i < 4:
            kit.block((x, 0.32, 0.22), (0.035, 0.38, 0.44), color=scaled(TIMBER, 1.2), surface=WOOD)
    for i in range(4):
        x = -0.585 + i * 0.39
        if i != 1:
            kit.block((x, 0.13, 0.22), (0.32, 0.035, 0.30), color=scaled(TIMBER, 1.4), surface=WOOD)
            if not low:
                kit.beam((x - 0.14, 0.105, 0.09), (x + 0.14, 0.105, 0.35), 0.028, scaled(TIMBER, 1.0))
        p.haystack(kit, x, 0.42, 0.10, 0.12)
    kit.beam((-0.90, 0.13, 1.0), (0.90, 0.13, 1.0), 0.075)
    if crusader:
        p.gable(kit, -0.88, 0.12, 0.88, 0.86, 1.04, 0.46, color=SHINGLE)
        kit.block((0, 0.10, 1.26), (0.36, 0.30, 0.34), color=scaled(TIMBER, 1.3), surface=WOOD)
        p.gable(kit, -0.18, -0.05, 0.18, 0.40, 1.42, 0.18, axis="y", over=0.04, color=SHINGLE, ends=(True, False), finish="wood")
        p.haystack(kit, 0, -0.06, 0.09, 0.12, 1.14)
    else:
        p.flat_roof(kit, -0.88, 0.12, 0.88, 0.86, 1.04, beams=False)
        kit.dome(0.52, 0.52, 0.21, 1.06, PLASTER, ribs=8)
        p.haystack(kit, -0.50, 0.55, 0.20, 0.24, 1.08)
        roof = Plane((-0.88, 0.09), (0.88, 0.09), 0, 1.0)
        p.awning(kit, roof, 0.10, 1.66, 0.98, reach=0.30, drop=0.10, stripes=11)
    p.fence(kit, [(-0.90, 0.06), (-0.90, -0.90), (-0.16, -0.90)])
    p.fence(kit, [(0.24, -0.90), (0.90, -0.90), (0.90, 0.06)])
    kit.block((-0.48, -0.60, 0.09), (0.52, 0.20, 0.18), color=scaled(TIMBER, 1.3), surface=WOOD)
    kit.block((-0.48, -0.60, 0.182), (0.45, 0.13, 0.012), color=linear(0x4C7C88))
    p.haystack(kit, 0.64, -0.62, 0.20, 0.32)
    p.haystack(kit, 0.36, -0.70, 0.12, 0.18)
    p.barrel(kit, 0.02, -0.30, r=0.07, h=0.17)
    _saddle(kit, 0.60, -0.16)
    _saddle(kit, 0.30, -0.18)
    if crusader:
        for x in (-0.80, 0.80):
            kit.cloth((x + 0.03 * (x < 0) - 0.03 * (x > 0), 0.10, 0.96), (1, 0, 0), (0, -1, 0), 0.15, 0.40, cross)
    if crusader:
        kit.flag(0.88, 0.49, 1.5, height=0.46, width=-0.36, drop=0.20)
    else:
        kit.flag(-0.86, 0.84, 1.08, height=0.46, width=0.36, drop=0.20)
    return kit


def _saddle(kit, x, y):
    """Saddle and cloth over a rail."""
    kit.beam((x - 0.13, y, 0.28), (x + 0.13, y, 0.28), 0.034)
    for side in (-1, 1):
        kit.beam((x + side * 0.12, y - 0.06, 0), (x + side * 0.12, y, 0.28), 0.024)
        kit.beam((x + side * 0.12, y + 0.06, 0), (x + side * 0.12, y, 0.28), 0.024)
    w, points = 0.08, []
    for dy, dz in ((-0.075, 0.13), (-0.04, 0.29), (0, 0.315), (0.04, 0.29), (0.075, 0.13)):
        points += [(x - w, y + dy, dz), (x + w, y + dy, dz)]
    kit.add(points, [(2 * i, 2 * i + 1, 2 * i + 3, 2 * i + 2) for i in range(4)], TEAM, CLOTH)
    kit.block((x, y, 0.325), (0.09, 0.10, 0.035), color=linear(0x6B3F26), surface=WOOD, chamfer=0.012)


def siege_workshop(faction, low):
    """High timber shed over a half-built mangonel, with sawn beams and wheels about."""
    kit = Kit(f"siege_workshop_{faction}", STYLES[faction], low, seed=104)
    crusader = faction == "crusader"
    p.shell(kit, -0.88, 0.74, 0.88, 0.86, 0, 1.10, "stone" if crusader else "plaster")
    for x in (-0.84, -0.28, 0.28, 0.84):
        kit.beam((x, 0.02, 0), (x, 0.02, 1.10), 0.085)
        for side in (-1, 1):
            if abs(x + side * 0.22) < 0.86:
                kit.beam((x, 0.02, 0.86), (x + side * 0.20, 0.02, 1.08), 0.05)
        kit.beam((x, 0.02, 1.10), (x, 0.80, 1.10), 0.06)
    kit.beam((-0.90, 0.02, 1.10), (0.90, 0.02, 1.10), 0.085)
    if crusader:
        p.gable(kit, -0.86, 0.02, 0.86, 0.84, 1.13, 0.46, color=SHINGLE, over=0.10)
    else:
        for i in range(10):
            x = -0.88 + i * 0.195
            kit.beam((x, -0.14, 1.115), (x, 0.90, 1.275), 0.045, scaled(TIMBER, 1.25))
        kit.tiles((-0.94, -0.12, 1.14), (0.94, -0.12, 1.14), (-0.94, 0.92, 1.32), (0.94, 0.92, 1.32), REED, row=0.16, tile=0.05)
    _mangonel(kit, -0.20, 0.16)
    for x, y, lean in ((0.86, -0.18, 0.30), (0.74, -0.28, 0.30)):
        p.wheel(kit, (x, y, 0.18), (0.95, -0.25, 0.12), 0.17, 0.034)
    p.logs(kit, 0.52, -0.62, 0.70, 3, 0.055, axis="x")
    _trestle(kit, -0.56, -0.62)
    for i, (x, y) in enumerate(((0.10, -0.50), (0.20, -0.58), (0.06, -0.62), (0.13, -0.55))):
        r = 0.055
        p.lathe(kit, x, y, 0.08 if i == 3 else 0, [(r * 0.5, 0), (r, r * 0.8), (r * 0.8, r * 1.5), (r * 0.3, r * 1.9)], scaled(linear(0x8D857A), 1), sides=7)
    p.barrel(kit, 0.62, 0.30)
    p.crate(kit, 0.60, 0.56, size=0.2, yaw=0.2)
    cloth = cross if crusader else roundel
    for x in (-0.84, 0.84):
        kit.cloth((x, -0.03, 1.02), (1, 0, 0), (0, -1, 0), 0.20, 0.46, cloth, swallow=not crusader)
    if not crusader:
        face = Plane((-0.90, -0.05), (0.90, -0.05), 0, 1.14)
        p.awning(kit, face, 0.36, 1.44, 1.14, reach=0.20, drop=0.12, posts=False, stripes=9)
    return kit


def _trestle(kit, x, y):
    """Sawing trestles with a beam and a pile of chips."""
    for dx in (-0.22, 0.22):
        for side in (-1, 1):
            kit.beam((x + dx, y + side * 0.10, 0), (x + dx, y - side * 0.03, 0.27), 0.03)
    kit.beam((x - 0.38, y, 0.28), (x + 0.38, y, 0.28), 0.085, scaled(TIMBER, 1.7))
    p.lathe(kit, x, y - 0.02, 0, [(0.13, 0), (0.07, 0.03), (0.02, 0.045)], scaled(linear(0xC8A468), 1), CLOTH, sides=8)
    kit.block((x + 0.06, y - 0.01, 0.36), (0.012, 0.32, 0.07), color=scaled(IRON, 1.7), surface=METAL)


def _mangonel(kit, x, y):
    for side in (-1, 1):
        kit.beam((x + side * 0.17, y - 0.34, 0.15), (x + side * 0.17, y + 0.40, 0.15), 0.07, scaled(TIMBER, 1.5))
        kit.beam((x + side * 0.17, y + 0.02, 0.15), (x + side * 0.17, y + 0.02, 0.62), 0.06, scaled(TIMBER, 1.5))
        kit.beam((x + side * 0.17, y - 0.24, 0.17), (x + side * 0.17, y + 0.02, 0.52), 0.04, scaled(TIMBER, 1.3))
        for dy in (-0.24, 0.30):
            p.wheel(kit, (x + side * 0.235, y + dy, 0.12), (1, 0, 0), 0.12, 0.028)
    for dy, z in ((-0.30, 0.15), (0.36, 0.15), (0.02, 0.60)):
        kit.beam((x - 0.19, y + dy, z), (x + 0.19, y + dy, z), 0.06, scaled(TIMBER, 1.3))
    kit.beam((x, y + 0.12, 0.20), (x, y - 0.26, 0.86), 0.048, scaled(TIMBER, 1.8))
    p.lathe(kit, x, y - 0.27, 0.85, [(0.03, 0), (0.075, 0.05), (0.065, 0.055), (0.03, 0.03)], scaled(TIMBER, 0.9), WOOD, sides=8)


def _tent(kit, x, y, width, depth, height, team=True, yaw=0.0):
    """Ridge tent opening toward -Y before turning."""
    c, s = math.cos(yaw), math.sin(yaw)

    def at(u, v, z):
        return Vector((x + u * c - v * s, y + u * s + v * c, z))

    if kit.state:
        _tent_poles(kit, at, width, depth, height)
        return
    panels = 1 if kit.low else 8
    for side in (-1, 1):
        for i in range(panels):
            a, b = -depth / 2 + depth * i / panels, -depth / 2 + depth * (i + 1) / panels
            rows = 2 if kit.low else 4
            for k in range(rows):
                t0, t1 = k / rows, (k + 1) / rows
                quad = [at(side * width / 2 * (1 - t0) ** 0.86, a, height * t0), at(side * width / 2 * (1 - t0) ** 0.86, b, height * t0), at(side * width / 2 * (1 - t1) ** 0.86, b, height * t1), at(side * width / 2 * (1 - t1) ** 0.86, a, height * t1)]
                color = TEAM if team and k == rows - 1 else scaled(CREAM, kit.random.uniform(0.84, 0.98))
                kit.add(quad, [(0, 1, 2, 3) if side > 0 else (3, 2, 1, 0)], color, CLOTH)
    back = [at(-width / 2, depth / 2, 0), at(width / 2, depth / 2, 0), at(0, depth / 2, height)]
    kit.add(back, [(1, 0, 2)], scaled(CREAM, 0.85), CLOTH)
    front = [at(-width / 2, -depth / 2, 0), at(width / 2, -depth / 2, 0), at(0, -depth / 2, height)]
    kit.add(front, [(0, 1, 2)], scaled(CREAM, 0.80), CLOTH)
    if not kit.low:
        gap = [at(-width * 0.13, -depth / 2 - 0.006, 0), at(width * 0.13, -depth / 2 - 0.006, 0), at(0, -depth / 2 - 0.006, height * 0.78)]
        kit.add(gap, [(0, 1, 2)], VOID, CLOTH)
    kit.beam(at(0, -depth / 2 - 0.05, height), at(0, depth / 2 + 0.05, height), 0.024)
    for side in (-1, 1):
        kit.beam(at(side * width * 0.36, -depth / 2 - 0.10, 0.0), at(0, -depth / 2 - 0.01, height + 0.05), 0.018)


def _tent_poles(kit, at, width, depth, height):
    """A ridge tent before its canvas is on, or after the canvas has burnt off."""
    burnt = kit.state == "burnt"
    pole = scaled(TIMBER, 1.5)
    for end in (-1, 1):
        for side in (-1, 1):
            if burnt and (end, side) == (-1, 1):
                kit.beam(at(width * 0.55, -depth * 0.55, 0.015), at(-width * 0.2, -depth * 0.2, 0.02), 0.026, pole)
                continue
            kit.beam(at(side * width * 0.46, end * depth * 0.5, 0), at(0, end * depth * 0.5, height + 0.03), 0.026, pole)
    if burnt:
        kit.beam(at(0.04, -depth * 0.5, 0.02), at(0, depth * 0.5, height), 0.028, pole)
        _rag(kit, [at(-width * 0.44, depth * 0.5, 0), at(-width * 0.40, 0.02, 0), at(-width * 0.16, depth * 0.16, height * 0.62), at(-0.01, depth * 0.5, height * 0.96)])
        _ash(kit, at(0, 0, 0), max(width, depth) * 0.56)
        return
    kit.beam(at(0, -depth * 0.56, height), at(0, depth * 0.56, height), 0.028, pole)
    _canvas_roll(kit, at(-width * 0.12, -depth * 0.2, 0.05), at(width * 0.10, depth * 0.24, 0.05), 0.055)


def _canvas_roll(kit, a, b, r):
    p.log(kit, a, b, r, scaled(CREAM, 0.92))
    for t in (0.25, 0.75):
        middle = Vector(a).lerp(Vector(b), t)
        along = (Vector(b) - Vector(a)).normalized() * 0.012
        p.log(kit, middle - along, middle + along, r * 1.12, scaled(TIMBER, 1.1))


def _rag(kit, points):
    """Singed canvas left hanging, seen from both sides."""
    points = [Vector(q) for q in points]
    n = len(points)
    colors = [scaled(CREAM, 0.34 + 0.10 * (i % 3)) for i in range(n)]
    half = (points[1] - points[0]).cross(points[2] - points[0]).normalized() * 0.003
    sheet = [(0, i, i + 1) for i in range(1, n - 1)]
    kit.add([q + half for q in points], sheet, colors, WOOD)
    kit.add([q - half for q in points], [f[::-1] for f in sheet], colors, WOOD)


def _ash(kit, at, r):
    n = 9
    ring = [(at[0] + math.cos(i / n * math.tau) * r * (0.8 + 0.2 * (i * 5 % 3) / 2), at[1] + math.sin(i / n * math.tau) * r * (0.8 + 0.2 * (i * 7 % 3) / 2), 0.004) for i in range(n)]
    kit.add([*ring, (at[0], at[1], 0.022)], [(i, (i + 1) % n, n) for i in range(n)], linear(0x4A443D), WOOD)


def _pavilion_poles(kit, x, y, r, wall, height):
    burnt, n = kit.state == "burnt", 12
    pole = scaled(TIMBER, 1.5)
    kit.beam((x, y, 0), (x, y, height + 0.04 if not burnt else height * 0.92), 0.040, pole)
    for i in range(n):
        c, s = math.cos(i / n * math.tau), math.sin(i / n * math.tau)
        if burnt and i % 4 in (1, 2):
            continue
        kit.beam((x + c * r, y + s * r, 0), (x + c * r, y + s * r, wall), 0.026, pole)
        kit.beam((x + c * r, y + s * r, wall), (x, y, height * (0.90 if burnt else 0.97)), 0.024, pole)
        if not burnt:
            t = (i + 1) / n * math.tau
            kit.beam((x + c * r, y + s * r, wall), (x + math.cos(t) * r, y + math.sin(t) * r, wall), 0.022, pole)
    if burnt:
        _ash(kit, (x, y), r * 1.05)
        for i, k in ((3, 0.5), (7, 0.35), (11, 0.6)):
            a, b = (j / n * math.tau for j in (i, i + 1))
            _rag(kit, [(x + math.cos(a) * r, y + math.sin(a) * r, 0.0), (x + math.cos(b) * r, y + math.sin(b) * r, 0.0), (x + math.cos(b) * r, y + math.sin(b) * r, wall * k), (x + math.cos(a) * r, y + math.sin(a) * r, wall)])
        return
    _canvas_roll(kit, (x - 0.16, y - r - 0.12, 0.07), (x + 0.20, y - r - 0.06, 0.07), 0.07)


def _pavilion(kit, x, y, r, wall, height):
    """Round commander's tent with a striped roof and scalloped hem."""
    if kit.state:
        _pavilion_poles(kit, x, y, r, wall, height)
        return
    n = 12 if kit.low else 24
    ring = [(math.cos(i / n * math.tau), math.sin(i / n * math.tau)) for i in range(n)]
    for i in range(n):
        (c0, s0), (c1, s1) = ring[i], ring[(i + 1) % n]
        stripe = (i // (n // 12)) % 2 == 0

        def quad(r0, z0, r1, z1, color):
            kit.add([(x + c0 * r0, y + s0 * r0, z0), (x + c1 * r0, y + s1 * r0, z0), (x + c1 * r1, y + s1 * r1, z1), (x + c0 * r1, y + s0 * r1, z1)], [(0, 1, 2, 3)], color, CLOTH)

        cream = scaled(CREAM, kit.random.uniform(0.88, 0.98))
        quad(r * 1.03, 0, r, wall, cream)
        quad(r * 1.10, wall - 0.09, r * 1.10, wall, cream if stripe else TEAM)
        quad(r * 1.10, wall, r * 0.52, wall + (height - wall) * 0.42, TEAM if stripe else cream)
        quad(r * 0.52, wall + (height - wall) * 0.42, r * 0.06, height, TEAM if stripe else cream)
    if not kit.low:
        kit.add([(x - 0.11, y - r * 1.045, 0), (x + 0.11, y - r * 1.045, 0), (x + 0.03, y - r * 1.02, wall * 0.86), (x - 0.03, y - r * 1.02, wall * 0.86)], [(0, 1, 2, 3)], VOID, CLOTH)
    kit.flag(x, y, height - 0.04, height=0.42, width=0.30, drop=0.18)


def camp(faction, low):
    """Siege camp: pavilion, ridge tents, cook fire and stores."""
    kit = Kit(f"camp_{faction}", STYLES[faction], low, seed=105)
    _pavilion(kit, 0.12, 0.44, 0.40, 0.44, 1.02)
    _tent(kit, -0.60, 0.46, 0.44, 0.62, 0.46)
    _tent(kit, 0.70, -0.18, 0.40, 0.54, 0.42, yaw=-0.5)
    _tent(kit, -0.62, -0.34, 0.42, 0.56, 0.44, yaw=0.6)
    p.fire(kit, 0.06, -0.36, r=0.11)
    kit.beam((-0.10, -0.36, 0), (-0.06, -0.36, 0.30), 0.022)
    kit.beam((0.22, -0.36, 0), (0.18, -0.36, 0.30), 0.022)
    kit.beam((-0.10, -0.36, 0.29), (0.22, -0.36, 0.29), 0.020)
    p.lathe(kit, 0.06, -0.36, 0.15, [(0.03, 0), (0.06, 0.03), (0.055, 0.09), (0.065, 0.10), (0.04, 0.09)], scaled(IRON, 0.9), METAL, sides=8)
    p.weapon_rack(kit, 0.36, -0.72, 0.40, 5, 0.56)
    for x, y in ((-0.20, -0.72), (-0.06, -0.80)):
        p.sack(kit, x, y)
    p.barrel(kit, 0.66, 0.70)
    p.crate(kit, 0.84, 0.62, size=0.17, yaw=0.4)
    p.crate(kit, 0.80, 0.42, size=0.15, yaw=0.1)
    p.log(kit, (-0.16, -0.18, 0.04), (0.30, -0.20, 0.04), 0.04)
    return kit


BUILDERS = {"barracks_crusader": barracks_crusader, "barracks_ayyubid": barracks_ayyubid}
for faction in STYLES:
    for piece in (stable, siege_workshop, camp):
        BUILDERS[f"{piece.__name__}_{faction}"] = lambda low=False, piece=piece, faction=faction: piece(faction, low)
BUILDERS["barracks_large_crusader"] = lambda low=False: barracks_crusader(low, large=True)
BUILDERS["barracks_large_ayyubid"] = lambda low=False: barracks_ayyubid(low, large=True)
