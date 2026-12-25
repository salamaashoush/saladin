"""Hospitaller castle: round towers grown out of a steep talus, tall square donjon."""

import math

import scale
from kit import GOLD, METAL, Arch, Kit, Plane, linear, mixed, scaled

from .parts import hatch, portcullis, recess, round_tower, square_tower
from .style import KEEP_WALK, STYLES, TILE, cross, edges, loop_corners, scatter

FOOT, WALL = 1.36, 1.06
TALUS, WALK, COURT = 0.72, KEEP_WALK, KEEP_WALK - 0.50
# How far the ward stands above the mass it was first drawn at.
LIFT = KEEP_WALK - 1.62


TOWERS = {
    1: ((0.98, -0.98, 0.33, 1.86 + LIFT),),
    2: ((0.98, -0.98, 0.37, 2.08 + LIFT), (-0.98, -0.98, 0.37, 2.08 + LIFT), (0.98, 0.98, 0.35, 1.94 + LIFT)),
    3: ((0.98, -0.98, 0.40, 2.46 + LIFT), (-0.98, -0.98, 0.40, 2.46 + LIFT), (0.98, 0.98, 0.38, 2.30 + LIFT)),
}


def build(low=False, tier=2):
    """First a squat donjon behind one tower, then a towered ward, at last a great tower with a turret at each corner."""
    kit = Kit(f"keep_{('low_', '', 'high_')[tier - 1]}crusader", STYLES["crusader"], low)
    _enceinte(kit)
    for x, y, r, top in TOWERS[tier]:
        round_tower(kit, x, y, r, top)
        hatch(kit, x, y, top + 0.012)
    donjon = (2.34, 3.02, 3.56)[tier - 1] + LIFT
    _donjon(kit, -0.68, 0.68, 0.55, donjon)
    if tier == 3:
        for dx in (-0.53, 0.53):
            for dy in (-0.53, 0.53):
                round_tower(kit, -0.68 + dx, 0.68 + dy, 0.155, donjon + 0.86, foot=0.02, foot_height=0.60, merlons=6, reach=0.04, loop=0.86, launch=False)
        kit.flag(-0.98, -0.98, 2.48 + LIFT, height=0.66, width=0.42, drop=0.22)
    _hall(kit)
    _gate(kit)
    kit.flag(0.98, -0.98, TOWERS[tier][0][3] + 0.02, height=0.66, width=0.42, drop=0.22)
    scatter(kit, FOOT - 0.01, 26, gate=0.55)
    return kit


def _enceinte(kit):
    kit.floor(-WALL, -WALL, WALL, WALL, COURT, color=scaled(mixed(kit.stone, kit.warm, 0.6), 1.08))
    for index, (a, b) in enumerate(edges(loop_corners(0, 0, FOOT, FOOT))):
        lean = FOOT - WALL
        kit.masonry(Plane(a, b, 0, TALUS, 0, lean), course=0.18, brick=0.36, relief=0.007, spread=0.045, shade=0.94)
        wall = Plane(a, b, TALUS, WALK, lean, lean)
        kit.masonry(wall)
        kit.string_course(wall, TALUS - 0.01, count=9)
        if index:
            for u in (0.36, 0.64):
                kit.loop(wall, u * wall.length, 1.12 + LIFT * 0.6)
        inner = (WALL / FOOT)
        a, b = (a[0] * inner, a[1] * inner), (b[0] * inner, b[1] * inner)
        kit.parapet(a, b, WALK, reach=0.07, corbels=8)
        _wall_walk(kit, a, b)


def _wall_walk(kit, a, b):
    walk = Plane(a, b, COURT, WALK, 0.24, 0.24)
    pale = scaled(mixed(kit.stone, kit.warm, 0.5), 0.95)
    inner = [walk.at(0, z) for z in (COURT, WALK + 0.012)] + [walk.at(walk.length, z) for z in (WALK + 0.012, COURT)]
    kit.add(inner, [(0, 1, 2, 3)], scaled(kit.stone, 0.95))
    outer = Plane(a, b, COURT, WALK)
    kit.add([outer.at(0, WALK + 0.012), outer.at(outer.length, WALK + 0.012), inner[2], inner[1]], [(0, 1, 2, 3)], pale)


def _donjon(kit, x, y, half, top):
    corners = loop_corners(x, y, half, half)
    square_tower(kit, x, y, half, half, 0.5, top, loops=(0.42,), bands=(1.60 + LIFT,), reach=0.075, corbels=6, course=0.155)
    for a, b in edges(corners):
        wall = Plane(a, b, 0.5, top)
        for u in (0.40, 0.60):
            kit.loop(wall, u * wall.length, top - 0.26, width=0.07, tall=0.24)
    kit.quoins([(px, py, math.copysign(1, px - x), math.copysign(1, py - y)) for px, py in corners], 0.62, top - 0.05)
    eave = loop_corners(x, y, 0.40, 0.40)
    apex = (x, y, top + 0.95)
    for a, b in edges(eave):
        kit.tiles((*a, top + 0.42), (*b, top + 0.42), apex, apex, TILE, row=0.10, tile=0.10)
        kit.add([(*a, top), (*b, top), (*b, top + 0.43), (*a, top + 0.43)], [(0, 1, 2, 3)], scaled(kit.stone, 0.9))
    kit.cloth((x, y - half, top - 0.42), (1, 0, 0), (0, -1, 0), 0.46, 0.88, cross)
    kit.cloth((x + half, y, top - 0.42), (0, 1, 0), (1, 0, 0), 0.46, 0.88, cross)
    kit.cloth((WALL, -0.06, 1.44 + LIFT), (0, 1, 0), (1, 0, 0), 0.40, 0.70, cross)
    kit.flag(x, y, top + 0.90, height=0.70, width=0.62, drop=0.30)


def _hall(kit):
    x0, x1, y0, y1, eave, ridge = 0.24, 0.84, -0.40, 0.62, 1.62 + LIFT, 2.10 + LIFT
    middle, over = (x0 + x1) / 2, 0.06
    for a, b in edges([(x0, y0), (x1, y0), (x1, y1), (x0, y1)]):
        kit.masonry(Plane(a, b, COURT, eave), course=0.13, brick=0.24)
    for y, order in ((y0, (0, 1, 2)), (y1, (1, 0, 2))):
        kit.add([(x0, y, eave), (x1, y, eave), (middle, y, ridge)], [order], kit.tone((middle, y, ridge), 0.02))
    low0, low1, top0, top1 = y0 - over, y1 + over, (middle, y0 - over, ridge), (middle, y1 + over, ridge)
    kit.tiles((x0 - over, low1, eave - 0.04), (x0 - over, low0, eave - 0.04), top1, top0, TILE)
    kit.tiles((x1 + over, low0, eave - 0.04), (x1 + over, low1, eave - 0.04), top0, top1, TILE)
    kit.block((middle, (low0 + low1) / 2, ridge + 0.035), (0.07, low1 - low0, 0.05), color=scaled(linear(TILE), 1.2), chamfer=0.02)
    kit.block((middle, y0 - 0.02, ridge + 0.17), (0.035, 0.035, 0.26), color=GOLD, surface=METAL)
    kit.block((middle, y0 - 0.02, ridge + 0.21), (0.15, 0.035, 0.035), color=GOLD, surface=METAL)


def _gate(kit):
    half, front, top = 0.46, -1.35, 1.86 + LIFT
    face = Plane((-half, front), (half, front), 0, top)
    arch = Arch(half, scale.GATE_WIDTH * kit.man, 0, scale.GATE * kit.man)
    kit.masonry(face, brick=0.25, arch=arch)
    kit.masonry(Plane((half, front), (half, -0.98), 0, top, mitre=0), brick=0.25)
    kit.masonry(Plane((-half, -0.98), (-half, front), 0, top, mitre=0), brick=0.25)
    kit.arch_ring(face, arch)
    recess(kit, face, arch, 0.20, linear(0x2A1F16))
    portcullis(kit, 0, front + 0.10, scale.GATE_WIDTH / 2 * kit.man, scale.GATE * kit.man, lambda x: arch.height(x + half) - 0.02)
    kit.parapet((-half, front), (half, front), top, reach=0.05, corbels=5)
    for a, b in (((half, front), (half, -0.90)), ((-half, -0.90), (-half, front))):
        kit.crenellate((a[0], a[1]), (b[0], b[1]), top, depth=0.12)
    kit.floor(-half, front - 0.05, half, -0.86, top + 0.012)
    kit.masonry(Plane((half, -0.90), (-half, -0.90), COURT, top + 0.1, mitre=0), brick=0.25)
    for side in (-1, 1):
        kit.cloth((side * 0.375, front, 1.62 + LIFT), (1, 0, 0), (0, -1, 0), 0.14, 0.60)
    kit.launch += [(-0.3, front, top + 0.2), (0.3, front, top + 0.2)]
