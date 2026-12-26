"""Thick wall as a tile kit, so a wall may be any number of tiles deep.

Every wall tile gets one `wall_top` (the walkway) raised to the wall's height and,
for each of its edges:
    wall_side    where the neighbour is not wall; authored on the -Y edge
    wall_broken  where the neighbour has fallen: the core laid open in ragged steps
    wall_end     where the neighbour is a gate or tower: closes the core, leaves the walkway open
    wall_rise    besides, where the walk of the next tile lies lower
    wall_corner  where two such edges meet; authored at (+X, -Y)
    wall_inner   where both neighbours are wall but the diagonal is not; same corner:
                 the faces stand back from the tile's edge, and it fills the notch
Pieces turn in quarter steps. A stair is a tile of its own that climbs from its
-Y edge to the wall behind its +Y edge.
"""

import math

import scale
from kit import TIMBER, VOID, WOOD, Kit, Plane, mixed, scaled

from .style import STYLES, edges, loop_corners

HEIGHTS = {"low": scale.deck("wall"), "high": scale.deck("high_wall")}
FACE, TALUS = 0.44, 0.34
RAIL_DEPTH, RAIL, MERLON = 0.13, scale.SILL, scale.MERLON
PIER = 0.12
POLES, SPIKES = scale.height("palisade"), scale.height("stakes")


def wall_side(faction, height, low, cut="a"):
    """`cut` a has an arrow loop, b a pier and putlog holes, c a mended patch and a drain."""
    top = HEIGHTS[height]
    kit = Kit(f"wall_side_{height}_{cut}_{faction}", STYLES[faction], low, seed=41 + 100 * (ord(cut) - 97))
    a, b = (-0.5, -FACE), (0.5, -FACE)
    deep = 0.013 if faction == "ayyubid" else 0.010
    kit.masonry(Plane(a, b, 0, TALUS, FACE - 0.5, 0, mitre=0), course=0.17, brick=0.33, relief=0.007, shade=0.94, runs=True)
    face = Plane(a, b, TALUS, top, mitre=0)
    kit.masonry(face, course=0.15, brick=0.27, relief=deep, runs=True)
    kit.string_course(face, TALUS - 0.01, count=4, reach=0.035, height=0.045)
    if cut == "a":
        kit.loop(face, 0.5, TALUS + (top - TALUS) * 0.55, tall=0.24)
    elif cut == "b":
        kit.block((-0.24, -FACE - 0.012, (TALUS + top) / 2 - 0.06), (0.21, 0.085, top - TALUS - 0.16), taper=0.008)
        kit.block((-0.24, -FACE - 0.018, TALUS + 0.02), (0.25, 0.11, 0.09))
        if not low:
            for u, z in ((0.62, 0.36), (0.86, 0.36), (0.62, 0.74), (0.86, 0.74)):
                at = TALUS + (top - TALUS) * z
                kit.add([face.at(u + du, at + dz, 0.0155) for du, dz in ((-0.025, -0.025), (0.025, -0.025), (0.025, 0.025), (-0.025, 0.025))], [(0, 1, 2, 3)], VOID)
    else:
        if not low:
            middle = TALUS + (top - TALUS) * 0.42
            for i in range(9):
                u, z = 0.66 + kit.random.uniform(-0.17, 0.17), middle + kit.random.uniform(-0.17, 0.17)
                w, h = kit.random.uniform(0.04, 0.075), kit.random.uniform(0.03, 0.05)
                kit.add([face.at(u + a * w, z + b * h, 0.0150 + 0.0006 * i) for a, b in ((-1, -1), (1, -0.8), (0.9, 1), (-0.9, 0.9))], [(0, 1, 2, 3)], scaled(mixed(kit.warm, kit.stone, kit.random.random()), kit.random.uniform(0.86, 1.10)))
        kit.block((-0.20, -FACE - 0.045, top - 0.16), (0.10, 0.17, 0.08))
        if not low:
            for i in range(6):
                z1 = top - 0.20 - i * 0.12
                kit.add([face.at(u, z, 0.0165) for u, z in ((0.27 + 0.004 * i, z1 - 0.12), (0.335 - 0.006 * i, z1 - 0.12), (0.335, z1), (0.27, z1))], [(0, 1, 2, 3)], scaled(kit.mortar, 0.62 + 0.05 * i))
    kit.string_course(face, top - 0.05, count=4, reach=0.045, height=0.06)
    y = -FACE + RAIL_DEPTH / 2 - 0.045
    _run(kit, y, top, RAIL_DEPTH, RAIL)
    _run(kit, -FACE + RAIL_DEPTH, top - 0.005, 0.11, 0.05)
    for x in (-0.25, 0.25):
        kit.merlon((x, y, top + RAIL), 0, scale.MERLON_WIDTH, RAIL_DEPTH, MERLON)
    return kit


def _run(kit, y, z, deep, tall, chamfer=0.010):
    """A length of coping that goes on in the next tile: square ends, and one
    colour in all of them."""
    near, far = y - deep / 2, y + deep / 2
    profile = [(near, z), (near, z + tall), (far, z + tall), (far, z)]
    if not kit.low:
        profile[1:3] = [(near, z + tall - chamfer), (near + chamfer, z + tall), (far - chamfer, z + tall), (far, z + tall - chamfer)]
    n = len(profile)
    points = [(x, *p) for x in (-0.5, 0.5) for p in profile]
    faces = [(i, n + i, n + i + 1, i + 1) for i in range(n - 1)]
    faces += [tuple(range(n)), tuple(range(2 * n - 1, n - 1, -1))]
    kit.add(points, faces, scaled(mixed(kit.stone, kit.warm, 0.3), 1.03))


def wall_end(faction, height, low):
    top = HEIGHTS[height]
    kit = Kit(f"wall_end_{height}_{faction}", STYLES[faction], low, seed=50)
    kit.masonry(Plane((-0.5, -0.485), (0.5, -0.485), 0, TALUS, mitre=0), course=0.17, brick=0.30, relief=0.007, shade=0.94)
    kit.masonry(Plane((-0.5, -0.485), (0.5, -0.485), TALUS, top, mitre=0), course=0.15, brick=0.27)
    return kit


def wall_broken(faction, height, low):
    """Torn end facing a breach on the -Y edge: face stones still in place, rubble core spilling between."""
    top = HEIGHTS[height]
    kit = Kit(f"wall_broken_{height}_{faction}", STYLES[faction], low, seed=51)
    core = scaled(mixed(kit.mortar, kit.warm, 0.35), 0.95)
    rows = round(top / 0.15)
    kit.add([(-0.5, -0.36, 0), (0.5, -0.36, 0), (0.5, -0.36, top), (-0.5, -0.36, top)], [(0, 1, 2, 3)], scaled(core, 0.8))
    for row in range(rows):
        z = (row + 0.5) / rows * top
        slope = 0.20 * (1 - z / top) ** 1.3
        for side in (-1, 1):
            long = 0.15 + slope + kit.placement.uniform(-0.05, 0.06)
            kit.block((side * 0.405, -0.36 - long / 2 + 0.03, z), (0.17, long, top / rows - 0.008), spread=0.08)
        kit.detail = 1
        for i in range(5):
            x, size = -0.27 + i * 0.135 + kit.placement.uniform(-0.03, 0.03), kit.placement.uniform(0.10, 0.17)
            deep = slope + kit.placement.uniform(0.02, 0.12)
            kit.block((x, -0.36 - deep / 2 + 0.03, z + kit.placement.uniform(-0.03, 0.03)), (size, deep, size * 0.85), yaw=kit.placement.uniform(-0.5, 0.5), color=scaled(mixed(core, kit.stone, kit.placement.random()), kit.placement.uniform(0.8, 1.08)), chamfer=0.016)
        kit.detail = 0
    kit.merlon((-0.41, -0.41, top), 0.2, 0.15, 0.10, MERLON * 0.8)
    kit.block((0.40, -0.42, top + 0.05), (0.16, 0.12, 0.10), yaw=0.4)
    kit.block((0.12, -0.43, top + 0.03), (0.14, 0.11, 0.08), yaw=1.0)
    return kit


def wall_corner(faction, height, low):
    """Pier that swallows the ends of two sides and rises a little over them."""
    top = HEIGHTS[height] + RAIL
    kit = Kit(f"wall_corner_{height}_{faction}", STYLES[faction], low, seed=42)
    c = 0.5 - PIER + 0.012
    for a, b in edges(loop_corners(c, -c, PIER, PIER)):
        kit.masonry(Plane(a, b, 0, top), course=0.155, brick=0.17, relief=0.010)
    kit.block((c, -c, top + 0.03), (PIER * 2 + 0.05, PIER * 2 + 0.05, 0.06))
    kit.merlon((c, -c, top + 0.06), 0, PIER * 1.7, PIER * 1.7, MERLON + 0.03)
    return kit


def wall_inner(faction, height, low):
    top = HEIGHTS[height]
    kit = Kit(f"wall_inner_{height}_{faction}", STYLES[faction], low, seed=43)
    c, half = 0.5 - 0.055, 0.07
    for a, b in edges(loop_corners(c, -c, half, half)):
        kit.masonry(Plane(a, b, 0, top), course=0.155, brick=0.14, relief=0.008)
    kit.block((c, -c, top + RAIL / 2), (0.16, 0.16, RAIL))
    kit.merlon((c, -c, top + RAIL), 0, 0.14, 0.14, MERLON)
    return kit


def wall_top(faction, low):
    kit = Kit(f"wall_top_{faction}", STYLES[faction], low, seed=44)
    kit.floor(-0.5, -0.5, 0.5, 0.5, 0.0, color=scaled(mixed(kit.stone, kit.warm, 0.5), 0.88), tile=0.17)
    return kit


def wall_rise(faction, low):
    """The step down to a walk that lies lower, hung from the -Y edge."""
    kit = Kit(f"wall_rise_{faction}", STYLES[faction], low, seed=46)
    y, deep, rows = -0.499, HEIGHTS["low"], 1 if low else round(HEIGHTS["low"] / 0.15)
    for row in range(rows):
        z0, z1 = -deep * (row + 1) / rows, -deep * row / rows
        kit.add([(-FACE, y, z0), (FACE, y, z0), (FACE, y, z1), (-FACE, y, z1)], [(0, 1, 2, 3)], scaled(mixed(kit.stone, kit.warm, 0.5), kit.random.uniform(0.80, 0.92)))
    return kit


def stair(faction, height, low):
    top = HEIGHTS[height]
    kit = Kit(f"stair_{height}_{faction}", STYLES[faction], low, seed=45)
    steps, width = round(top / scale.touch("tread")), 0.36
    pale = scaled(mixed(kit.stone, kit.warm, 0.5), 1.02)
    for i in range(steps):
        y0, z = -0.5 + i / steps, (i + 1) / steps * top
        kit.block((0, (y0 + 0.5) / 2, z - top / steps / 2), (width * 2, 0.5 - y0, top / steps), color=pale, chamfer=0.012)
    for side in (-1, 1):
        x0, x1 = side * width, side * (width + 0.11)
        out = [(x1, -0.5, 0), (x1, 0.5, 0), (x1, 0.5, top + RAIL), (x1, -0.38, 0.26), (x1, -0.5, 0.26)]
        inner = [(x0, y, z) for _, y, z in out]
        order = (0, 1, 2, 3, 4)
        faces = [order, tuple(i + 5 for i in reversed(order)), (4, 3, 8, 9), (3, 2, 7, 8), (0, 4, 9, 5), (2, 1, 6, 7)]
        if side < 0:
            faces = [tuple(reversed(f)) for f in faces]
        kit.add(out + inner, faces, scaled(kit.mortar, 1.1))
        if not low:
            _raked_stones(kit, side * (width + 0.11), side, top)
        kit.block((side * (width + 0.055), -0.43, 0.30), (0.13, 0.13, 0.09))
    return kit


def _raked_stones(kit, x, side, top):
    """Masonry on a cheek wall, each course ending where the slope cuts it."""
    rows = round(top / 0.15)
    for row in range(rows):
        z0, z1 = row / rows * top, (row + 1) / rows * top
        start = -0.5 if z1 <= 0.27 else -0.38 + (z1 - 0.26) / (top + RAIL - 0.26) * 0.88
        if 0.5 - start < 0.08:
            continue
        ends = ((x, start), (x, 0.5)) if side > 0 else ((x, 0.5), (x, start))
        kit.masonry(Plane(*ends, z0, z1, mitre=0), course=0.15, brick=0.24)


def breach(faction, low):
    """Fallen wall tile: a crossable heap with the broken core still standing in it."""
    kit = Kit(f"breach_{faction}", STYLES[faction], low, seed=46)
    core = scaled(mixed(kit.mortar, kit.warm, 0.3), 0.92)
    rings, sides = (0.47, 0.34, 0.17), 10
    heights = (0.0, 0.10, 0.24)
    points = []
    for r, z in zip(rings, heights):
        for i in range(sides):
            a = i / sides * math.tau
            k = r * kit.placement.uniform(0.74, 1.04)
            points.append((k * math.cos(a), k * math.sin(a), z * kit.placement.uniform(0.7, 1.25)))
    points.append((0.02, 0, 0.31))
    faces = [(j * sides + i, j * sides + (i + 1) % sides, (j + 1) * sides + (i + 1) % sides, (j + 1) * sides + i) for j in range(2) for i in range(sides)]
    faces += [(2 * sides + i, 2 * sides + (i + 1) % sides, 3 * sides) for i in range(sides)]
    kit.add(points, faces, core)
    for i in range(44):
        r = kit.placement.uniform(0.02, 0.44)
        a = kit.placement.uniform(0, math.tau)
        x, y = r * math.cos(a), r * math.sin(a)
        size = [kit.placement.uniform(*span) for span in ((0.09, 0.19), (0.07, 0.13), (0.06, 0.11))]
        yaw, rest = kit.placement.uniform(0, 3.1), 0.30 * (1 - (r / 0.47) ** 1.5)
        kit.detail = i % 3
        kit.block((x, y, rest + size[2] * 0.28), size, yaw=yaw, chamfer=0.014, spread=0.10)
    kit.detail = 0
    for x, y, z, yaw in ((-0.30, 0.16, 0.22, 0.4), (0.24, -0.20, 0.24, 1.9)):
        kit.merlon((x, y, z), yaw, 0.18, 0.10, 0.17)
    kit.beam((-0.38, -0.22, 0.10), (0.16, 0.10, 0.40), 0.05)
    kit.beam((0.10, 0.36, 0.08), (0.30, -0.02, 0.36), 0.045)
    return kit


def _stake(kit, x, y, height, width, lean=(0, 0)):
    """Sharpened log."""
    c = scaled(TIMBER, kit.placement.uniform(1.1, 1.5))
    sides = 5 if kit.low else 8
    points = []
    for r, z in ((width / 2, 0), (width / 2 * 0.95, height - width * 1.3)):
        for i in range(sides):
            a = i / sides * math.tau
            points.append((x + lean[0] * z + r * math.cos(a), y + lean[1] * z + r * math.sin(a), z))
    points.append((x + lean[0] * height, y + lean[1] * height, height))
    faces = [(i, (i + 1) % sides, sides + (i + 1) % sides, sides + i) for i in range(sides)]
    faces += [(sides + i, sides + (i + 1) % sides, 2 * sides) for i in range(sides)]
    kit.add(points, faces, [scaled(c, 0.7)] * sides + [c] * sides + [scaled(c, 1.7)], WOOD)


def palisade(faction, low):
    """Post for a palisade tile; arms link neighbours as wall arms do."""
    kit = Kit(f"palisade_{faction}", STYLES[faction], low, seed=47)
    for x, y in ((0, 0), (0.09, 0.05), (-0.08, 0.06), (0.05, -0.09), (-0.06, -0.08)):
        _stake(kit, x, y, kit.placement.uniform(0.86, 1.0) * POLES, 0.125)
    kit.beam((-0.12, -0.13, POLES * 0.55), (0.12, -0.13, POLES * 0.55), 0.045)
    kit.beam((-0.12, 0.13, POLES * 0.55), (0.12, 0.13, POLES * 0.55), 0.045)
    return kit


def palisade_arm(faction, low):
    kit = Kit(f"palisade_arm_{faction}", STYLES[faction], low, seed=48)
    for i in range(5):
        _stake(kit, 0.05 + i * 0.1, kit.placement.uniform(-0.012, 0.012), kit.placement.uniform(0.84, 0.97) * POLES, 0.100)
    for z in (POLES * 0.32, POLES * 0.68):
        for side in (-1, 1):
            kit.beam((0, side * 0.068, z), (0.5, side * 0.068, z), 0.042, scaled(TIMBER, 0.85))
    return kit


def stakes(faction, low):
    """Leaning stakes against cavalry, points toward -Y."""
    kit = Kit(f"stakes_{faction}", STYLES[faction], low, seed=49)
    for row, y in enumerate((0.28, 0.02)):
        for i in range(4):
            x = -0.36 + i * 0.235 + row * 0.08
            _stake(kit, x, y, kit.placement.uniform(0.82, 1.0) * SPIKES, 0.05, (kit.placement.uniform(-0.08, 0.08), -0.62))
        kit.beam((-0.44, y - 0.17 * SPIKES / 0.7, SPIKES * 0.42), (0.44, y - 0.17 * SPIKES / 0.7, SPIKES * 0.45), 0.045)
        for x in (-0.36, 0.36):
            kit.beam((x, y - 0.17 * SPIKES / 0.7, 0), (x, y - 0.17 * SPIKES / 0.7, SPIKES * 0.5), 0.05)
    return kit


BUILDERS = {}
for faction in STYLES:
    for piece in (wall_top, wall_rise, breach, palisade, palisade_arm, stakes):
        BUILDERS[f"{piece.__name__}_{faction}"] = lambda low=False, piece=piece, faction=faction: piece(faction, low)
    for piece in (wall_side, wall_broken, wall_end, wall_corner, wall_inner, stair):
        for height in HEIGHTS:
            BUILDERS[f"{piece.__name__}_{height}_{faction}"] = lambda low=False, piece=piece, faction=faction, height=height: piece(faction, height, low)
    for cut in "bc":
        for height in HEIGHTS:
            BUILDERS[f"wall_side_{height}_{cut}_{faction}"] = lambda low=False, faction=faction, height=height, cut=cut: wall_side(faction, height, low, cut)
