"""Citadel in the manner of Aleppo: paved glacis, twin rectangular salients
flanking a striped portal, and a domed audience hall over the ramparts."""

import math

import scale
from kit import CREAM, Arch, Drum, Kit, Plane, linear, mixed, scaled

from .parts import hatch, portcullis, recess, square_tower
from .style import KEEP_WALK, PLASTER, STYLES, edges, loop_corners, roundel, scatter

FOOT, WALL = 1.36, 1.08
GLACIS, WALK, COURT = 0.56, KEEP_WALK, KEEP_WALK - 0.50
# How far the citadel stands above the mass it was first drawn at.
LIFT = KEEP_WALK - 1.50
SETBACK = 0.24


def build(low=False, tier=2):
    """First a gate and a low hall, then a towered citadel, at last a palace of domes over it."""
    kit = Kit(f"keep_{('low_', '', 'high_')[tier - 1]}ayyubid", STYLES["ayyubid"], low)
    _enceinte(kit)
    _salients(kit, (1.98, 2.28, 2.62)[tier - 1] + LIFT)
    _portal(kit)
    _hall(kit, (1.92, 2.42, 2.94)[tier - 1] + LIFT)
    back = (None, 2.10 + LIFT, 3.10 + LIFT)[tier - 1]
    if back:
        square_tower(kit, 0.98, 0.98, 0.36, 0.36, 0.0, back, foot=0.10, foot_height=0.60, loops=(0.52,) if tier == 2 else (0.36, 0.80), corbels=4)
        square_tower(kit, 1.10, 0.08, 0.24, 0.24, 0.0, back - 0.36 if tier == 2 else 2.06 + LIFT, foot=0.10, foot_height=0.58, loops=(), corbels=3, reach=0.05, launch=False)
        kit.cloth((1.34, 0.08, 1.50 + LIFT), (0, 1, 0), (1, 0, 0), 0.30, 0.74, roundel, swallow=True)
    if tier == 3:
        kit.dome(0.98, 0.98, 0.25, back + 0.02, PLASTER, rise=1.15, finial=True)
        for x, y in ((0.36, 0.30), (0.36, 0.72)):
            kit.masonry(Drum(x, y, 0.19, 0.19, COURT, 1.62 + LIFT, segments=12), course=0.13, brick=0.18)
            kit.dome(x, y, 0.20, 1.63 + LIFT, PLASTER, rise=1.10)
        kit.flag(0.82, -1.04, 2.64 + LIFT, height=0.62, width=0.40, drop=0.21)
    elif back:
        hatch(kit, 0.98, 0.98, back + 0.012)
        kit.flag(0.98, 0.98, back + 0.02, height=0.66, width=0.42, drop=0.22)
    scatter(kit, FOOT - 0.01, 22, gate=0.6)
    return kit


def _enceinte(kit):
    kit.floor(-WALL, SETBACK - WALL, WALL, WALL, COURT, color=scaled(linear(PLASTER), 0.88))
    lean = FOOT - WALL
    foot, head = _rectangle(FOOT), _rectangle(WALL)
    for (a, b), (c, d) in zip(edges(foot), edges(head)):
        kit.masonry(Plane(a, b, 0, GLACIS, 0, lean), course=0.19, brick=0.42, relief=0.006, spread=0.04, shade=0.95)
        wall = Plane(a, b, GLACIS, WALK, lean, lean)
        kit.masonry(wall, course=0.16, brick=0.30, relief=0.013)
        kit.string_course(wall, GLACIS - 0.01, count=9)
        kit.crenellate(c, d, WALK)
        walk = Plane(c, d, COURT, WALK, 0.24, 0.24)
        edge = Plane(c, d, COURT, WALK)
        points = [walk.at(0, COURT), walk.at(0, WALK + 0.012), walk.at(walk.length, WALK + 0.012), walk.at(walk.length, COURT),
                  edge.at(0, WALK + 0.012), edge.at(edge.length, WALK + 0.012)]
        kit.add(points, [(0, 1, 2, 3), (4, 5, 2, 1)], scaled(mixed(kit.stone, kit.warm, 0.5), 0.98))


def _rectangle(half):
    """Curtain outline, set back at the front so the gate stands proud of it."""
    return [(-half, SETBACK - half), (half, SETBACK - half), (half, half), (-half, half)]


def _salients(kit, top):
    for x in (-0.82, 0.82):
        walls = square_tower(kit, x, -1.04, 0.31, 0.34, 0.0, top, foot=0.09, foot_height=0.62, loops=(0.42,), bands=(1.62 + LIFT,),
                             corbels=5, reach=0.05, course=0.16, relief=0.013)
        for u in (0.33, 0.67):
            for wall in walls[:2]:
                kit.loop(wall, u * wall.length, top - 0.38, width=0.05, tall=0.20)
        hatch(kit, x, -1.04, top + 0.012)
        kit.cloth((x, -1.38, 1.58 + LIFT), (1, 0, 0), (0, -1, 0), 0.32, 0.84, roundel, swallow=True)
    kit.flag(-0.82, -1.04, top + 0.02, height=0.62, width=0.40, drop=0.21)


def _portal(kit):
    half, front, top = 0.52, -1.20, 1.92 + LIFT
    face = Plane((-half, front), (half, front), 0, top)
    arch = Arch(half, scale.GATE_WIDTH * kit.man, 0, scale.GATE * kit.man)
    kit.masonry(face, course=0.115, brick=0.30, relief=0.008, arch=arch, dark=kit.style["dark"])
    kit.arch_ring(face, arch, width=0.10, proud=0.035, dark=kit.style["dark"], count=7)
    recess(kit, face, arch, 0.18, linear(0x2A1F16))
    portcullis(kit, 0, front + 0.09, scale.GATE_WIDTH / 2 * kit.man, scale.GATE * kit.man, lambda x: arch.height(x + half) - 0.02)
    _inscription(kit, face, 1.46 + LIFT, 0.15)
    kit.crenellate((-half, front - 0.02), (half, front - 0.02), top, depth=0.12)
    kit.floor(-half, front - 0.04, half, -0.80, top + 0.012)
    kit.masonry(Plane((half, -0.80), (-half, -0.80), COURT, top + 0.1, mitre=0))
    kit.launch += [(-0.3, front, top + 0.2), (0.3, front, top + 0.2)]


def _inscription(kit, wall, z, height):
    """Cream marble band with a running dark script."""
    u0, u1, d = 0.06, wall.length - 0.06, 0.030
    corners = [(u0, z), (u1, z), (u1, z + height), (u0, z + height)]
    points = [wall.at(u, h, d) for u, h in corners] + [wall.at(u, h, -0.02) for u, h in corners]
    kit.add(points, [(0, 1, 2, 3), (4, 5, 1, 0), (5, 6, 2, 1), (6, 7, 3, 2), (7, 4, 0, 3)], scaled(CREAM, 0.95))
    if kit.low:
        return
    ink, u, i = linear(0x3E5A58), u0 + 0.03, 0
    while u < u1 - 0.04:
        width = 0.014 + 0.012 * (i * 7 % 3)
        rise = height * (0.35 + 0.14 * (i * 5 % 4))
        base = z + height * 0.18
        kit.add([wall.at(u, base, d + 0.002), wall.at(u + width, base, d + 0.002), wall.at(u + width, base + rise, d + 0.002), wall.at(u, base + rise, d + 0.002)], [(0, 1, 2, 3)], ink)
        u, i = u + width + 0.012, i + 1
    kit.add([wall.at(u0 + 0.03, z + height * 0.18, d + 0.003), wall.at(u1 - 0.03, z + height * 0.18, d + 0.003),
             wall.at(u1 - 0.03, z + height * 0.28, d + 0.003), wall.at(u0 + 0.03, z + height * 0.28, d + 0.003)], [(0, 1, 2, 3)], ink)


def _hall(kit, top):
    x, y, half = -0.56, 0.56, 0.68
    sill = top - 0.62
    corners = loop_corners(x, y, half, half)
    dark = kit.style["dark"]
    for a, b in edges(corners):
        kit.masonry(Plane(a, b, 0.45, sill), course=0.16, brick=0.30, relief=0.013)
        upper = Plane(a, b, sill, top)
        kit.masonry(upper, course=0.155, brick=0.28)
        kit.string_course(upper, sill - 0.02, count=6)
        for u in (0.24, 0.5, 0.76):
            _window(kit, upper, u * upper.length, sill + 0.10, dark)
            if sill > 2.2 + LIFT:
                _window(kit, upper, u * upper.length, sill - 0.52, dark)
        kit.crenellate(a, b, top, depth=0.10)
        kit.launch.append(tuple((upper.at(upper.length / 2, sill - 0.1))))
    kit.quoins([(px, py, math.copysign(1, px - x), math.copysign(1, py - y)) for px, py in corners], 0.60, sill - 0.04, proud=0.010)
    kit.floor(x - half, y - half, x + half, y + half, top + 0.012, color=scaled(linear(PLASTER), 0.90))
    drum = Drum(x, y, 0.45, 0.44, top, top + 0.32, segments=16)
    kit.masonry(drum, course=0.13, brick=0.20)
    kit.string_course(drum, top + 0.28, reach=0.035, height=0.05)
    for i in range(8):
        kit.loop(drum, (i + 0.5) / 8 * drum.length, top + 0.14, width=0.06, tall=0.14)
    kit.dome(x, y, 0.45, top + 0.33, PLASTER, rise=1.12, finial=True)
    kit.cloth((x, y - half, sill - 0.08), (1, 0, 0), (0, -1, 0), 0.40, 0.60, roundel)
    _windcatcher(kit, x + 0.45, y + 0.45, top)


def _window(kit, wall, u, z, dark):
    """Paired arched light with striped head, surface detail only."""
    if kit.low:
        return
    arch = Arch(u, 0.15, z, z + 0.33)
    ring = [(u - 0.075, z)] + [(p, h) for p, h, _, _ in arch.curve(5)] + [(u + 0.075, z)]
    kit.add([wall.at(p, h, 0.017) for p, h in ring], [tuple(range(len(ring)))[::-1]], linear(0x1D1611))
    curve = arch.curve(5)
    for i, (p, q) in enumerate(zip(curve, curve[1:])):
        w = 0.035
        points = [wall.at(p[0], p[1], 0.020), wall.at(p[0] + p[2] * w, p[1] + p[3] * w, 0.020), wall.at(q[0] + q[2] * w, q[1] + q[3] * w, 0.020), wall.at(q[0], q[1], 0.020)]
        kit.add(points, [(0, 1, 2, 3)], linear(dark) if i % 2 else scaled(kit.warm, 1.05))
    kit.add([wall.at(u - 0.10, z - 0.03, 0.022), wall.at(u + 0.10, z - 0.03, 0.022), wall.at(u + 0.10, z, 0.022), wall.at(u - 0.10, z, 0.022)], [(0, 1, 2, 3)], scaled(kit.warm, 1.08))


def _windcatcher(kit, x, y, z):
    """Malqaf: a scoop with a raking roof, open to the prevailing wind."""
    w, back, front = 0.12, 0.42, 0.24
    plaster = scaled(linear(PLASTER), 0.92)
    a, b, c, d = loop_corners(x, y, w, w)
    points = [(*a, z), (*b, z), (*c, z), (*d, z), (*a, z + front), (*b, z + front), (*c, z + back), (*d, z + back)]
    kit.add(points, [(0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7), (4, 5, 6, 7)], [scaled(plaster, 0.9)] * 4 + [plaster] * 4)
    if not kit.low:
        kit.add([(x - 0.08, y - w - 0.004, z + 0.10), (x + 0.08, y - w - 0.004, z + 0.10), (x + 0.08, y - w - 0.004, z + 0.21), (x - 0.08, y - w - 0.004, z + 0.21)], [(0, 1, 2, 3)], linear(0x1D1611))
