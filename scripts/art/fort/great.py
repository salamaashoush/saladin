"""Castle works larger than one tile: the gatehouse and the two towers."""

import scale
from kit import TIMBER, WOOD, Arch, Drum, Kit, Plane, scaled

from .gatehouse import leaves, passage
from .parts import hatch, round_tower, square_tower
from .style import PLASTER, STYLES, TILE, cross, edges, loop_corners, roundel, scatter



def gatehouse_wide(faction, low=False):
    """Two towers flanking a passage one tile wide; the wall line runs along X and lands on their sides."""
    kit = Kit(f"gatehouse_wide_{faction}", STYLES[faction], low, seed=51)
    ayyubid = faction == "ayyubid"
    dark, top, front = kit.style["dark"], kit.deck("gatehouse"), 0.40
    half, clear = scale.GATE_WIDTH / 2 * kit.man, scale.GATE * kit.man
    leaves(kit, -0.14, half, clear)
    for a, b in (((-half, -front), (half, -front)), ((half, front), (-half, front))):
        wall = Plane(a, b, 0, top, mitre=0)
        arch = Arch(half, half * 1.72, 0, clear, pointed=ayyubid)
        kit.masonry(wall, course=0.13 if dark else 0.15, brick=0.24, arch=arch, dark=dark)
        kit.arch_ring(wall, arch, width=0.085, dark=dark, count=8)
        kit.parapet(a, b, top, reach=0.05, corbels=4, corbel_height=0.15)
        out = -1 if a[1] < 0 else 1
        kit.cloth((0, a[1], top - 0.10), (-out, 0, 0), (0, out, 0), 0.24, 0.52, roundel if ayyubid else cross)
        for u in (0.18, 0.82):
            kit.loop(wall, u * wall.length, (clear + top) / 2)
    passage(kit, front, half, clear + 0.05)
    if kit.state != "frame":
        kit.floor(-half, -front, half, front, top + 0.012)
    hatch(kit, 0, 0.1, top + 0.012, 0.18 * kit.man)
    side = (1 - half) / 2
    for x in (-half - side, half + side):
        if ayyubid:
            square_tower(kit, x, 0, side - 0.05, 0.44, 0, top + 0.42, foot=0.03, foot_height=0.40, loops=(0.42, 0.72), corbels=4, reach=0.035, course=0.16, relief=0.013, launch=False)
        else:
            r, y = side - 0.05, 0.14
            for end in (-y, y):
                round_tower(kit, x, end, r, top + 0.42, foot=0.03, foot_height=0.40, reach=0.035, launch=False)
            for face, ends in ((x + r, (-y, y)), (x - r, (y, -y))):
                kit.masonry(Plane((face, ends[0]), (face, ends[1]), 0, top + 0.42, mitre=0))
            kit.floor(x - r, -y, x + r, y, top + 0.435)
        kit.flag(x - 0.05, 0.12, top + 0.44, height=0.55, width=0.26, drop=0.18)
        kit.launch += [(x, -0.46, top), (x, 0.46, top)]
    return kit


def tower_large(faction, low=False):
    """2x2 wall tower, tall enough to command the high wall."""
    kit = Kit(f"tower_large_{faction}", STYLES[faction], low, seed=52)
    top = kit.deck("tower")
    if faction == "crusader":
        round_tower(kit, 0, 0, 0.78, top, foot=0.16, foot_height=0.85, reach=0.08)
        shaft = Drum(0, 0, 0.78, 0.77, 0.85, top)
        for i in range(8):
            kit.loop(shaft, (i + 0.5) / 8 * shaft.length, top - 0.85)
        kit.masonry(Drum(0.18, 0.22, 0.27, 0.26, top, top + 0.86), brick=0.18)
        kit.cone_roof(0.18, 0.22, 0.34, top + 0.84, 0.46, TILE, sides=10)
        for angle, along, out in ((0, (1, 0, 0), (0, -1, 0)), (1, (0, 1, 0), (1, 0, 0))):
            kit.cloth((out[0] * 0.80, out[1] * 0.80, top - 0.28), along, out, 0.42, 0.95, cross)
        kit.flag(-0.30, -0.2, top + 0.01, height=0.85, width=0.50, drop=0.28)
    else:
        square_tower(kit, 0, 0, 0.78, 0.78, 0, top, foot=0.13, foot_height=0.62, loops=(0.42, 0.80), bands=(1.42,), corbels=9, reach=0.07, relief=0.013, course=0.16)
        for a, b in edges(loop_corners(0, 0, 0.78, 0.78)):
            wall = Plane(a, b, 0.62, top)
            for u in (0.2, 0.8):
                kit.loop(wall, u * wall.length, top - 0.5)
        for a, b in edges(loop_corners(0.16, 0.18, 0.28, 0.28)):
            kit.masonry(Plane(a, b, top, top + 0.80), course=0.12, brick=0.2, dark=kit.style["dark"])
        kit.block((0.16, 0.18, top + 0.82), (0.64, 0.64, 0.05))
        kit.dome(0.16, 0.18, 0.25, top + 0.84, PLASTER, ribs=10, rise=1.1)
        for along, out in (((1, 0, 0), (0, -1, 0)), ((0, 1, 0), (1, 0, 0))):
            kit.cloth((out[0] * 0.78, out[1] * 0.78, 1.36), along, out, 0.40, 0.70, roundel, swallow=True)
        kit.flag(-0.34, -0.2, top + 0.01, height=0.85, width=0.50, drop=0.28)
    scatter(kit, 0.86, 10, radius=(0.03, 0.06))
    return kit


def great_tower(faction, low=False):
    """3x3 platform tower that carries an engine; the roof is left clear for it."""
    kit = Kit(f"great_tower_{faction}", STYLES[faction], low, seed=53)
    top, ayyubid = kit.deck("great_tower"), faction == "ayyubid"
    square_tower(kit, 0, 0, 1.16, 1.16, 0, top, foot=0.24, foot_height=0.95, loops=(), bands=(1.95,), corbels=12, reach=0.09, relief=0.013 if ayyubid else 0.010, course=0.17, brick=0.33)
    corners = loop_corners(0, 0, 1.16, 1.16)
    for a, b in edges(corners):
        wall = Plane(a, b, 0.95, top)
        for u in (0.2, 0.5, 0.8):
            kit.loop(wall, u * wall.length, top - 0.59, width=0.05, tall=0.34)
        for u in (0.35, 0.65):
            kit.loop(wall, u * wall.length, 1.48, width=0.045, tall=0.34)
    if ayyubid:
        for x, y in corners:
            square_tower(kit, x * 0.93, y * 0.93, 0.27, 0.27, 0, top + 0.86, foot=0.12, foot_height=0.95, loops=(0.78,), corbels=3, pitch=0.2, reach=0.045, relief=0.013, course=0.16, launch=False)
    else:
        for x, y in corners:
            round_tower(kit, x * 0.96, y * 0.96, 0.27, top + 0.80, foot=0.06, foot_height=0.95, merlons=8, reach=0.05, launch=False)
    kit.block((0, 0, top + 0.03), (1.10, 1.10, 0.05), color=scaled(TIMBER, 1.1), surface=WOOD)
    if not low:
        for i in range(9):
            kit.block((-0.48 + i * 0.12, 0, top + 0.062), (0.108, 1.08, 0.02), color=scaled(TIMBER, 1.25), surface=WOOD, spread=0.15, chamfer=0.004)
    emblem = roundel if ayyubid else cross
    for along, out in (((1, 0, 0), (0, -1, 0)), ((0, 1, 0), (1, 0, 0))):
        kit.cloth((out[0] * 1.16, out[1] * 1.16, top - 0.31), along, out, 0.46, 0.60, emblem, swallow=ayyubid)
    for x, y in ((corners[0], corners[2])[i] for i in (0, 1)):
        kit.flag(x * 0.94, y * 0.94, top + 0.82 + 0.05 * ayyubid, height=0.8, width=0.38, drop=0.24)
    scatter(kit, 1.38, 18)
    return kit


BUILDERS = {
    f"{piece.__name__}_{faction}": (lambda low=False, piece=piece, faction=faction: piece(faction, low))
    for piece in (gatehouse_wide, tower_large, great_tower)
    for faction in STYLES
}
