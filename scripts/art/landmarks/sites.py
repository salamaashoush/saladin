"""Villages, wells, the khan, posts, bridges and ruins."""

import math

from mathutils import Vector

import scale
from kit import CLOTH, CREAM, GOLD, METAL, TEAM, TIMBER, UP, VOID, WOOD, Arch, Drum, Plane, linear, scaled

from fort.parts import recess, round_tower
from fort.style import PLASTER, TILE, edges
from town import parts as p
from town.civic import _carpet, _garden, _stall, _stone_pile, _vault, FRUIT, SPICE

from .common import BLUE, FIELD, IVORY, OLD_STONE, WATER, arcade, cypress, flat_house, kit, olive, palm

EARTH = linear(0x9A7F55)
THATCH = 0x9C8350


def banner(k, x, y, h=1.5):
    """Holder's mark: the pole every site keeps, bare of any faction's design."""
    first = len(k.vertices)
    k.beam((x, y, 0), (x, y, h), 0.040, scaled(TIMBER, 1.2))
    k.block((x, y, h + 0.02), (0.07, 0.07, 0.07), color=GOLD, surface=METAL)
    k.beam((x - 0.02, y - 0.02, h - 0.06), (x + 0.44, y - 0.02, h - 0.06), 0.026)
    k.cloth((x + 0.23, y - 0.02, h - 0.07), (1, 0, 0), (0, -1, 0), 0.40, 0.62, swallow=True)
    k.cloth((x + 0.23, y + 0.04, h - 0.07), (-1, 0, 0), (0, 1, 0), 0.40, 0.62, swallow=True)
    for a in range(5):
        k.block((x + math.cos(a * 1.26) * 0.09, y + math.sin(a * 1.26) * 0.09, 0.04), (0.12, 0.10, 0.09), yaw=a)
    k.stand_aside(first)


def patch_field(k, x0, y0, x1, y1, crop):
    k.block(((x0 + x1) / 2, (y0 + y1) / 2, 0.015), (x1 - x0, y1 - y0, 0.04), color=linear(0x6A5033))
    rows = max(2, round((y1 - y0) / 0.13))
    for i in range(rows):
        y = y0 + (y1 - y0) * (i + 0.5) / rows
        k.block(((x0 + x1) / 2, y, 0.06), (x1 - x0 - 0.06, 0.06, 0.08), color=linear(crop), surface=3, taper=0.014, spread=0.12)


def village_a(low=False):
    """Hill hamlet: flat roofs stepped about a threshing floor."""
    k = kit("village_a", FIELD, low, 220)
    flat_house(k, -1.75, 0.35, -0.75, 1.35, 1.25, PLASTER, "plaster", 0)
    flat_house(k, -1.75, 0.80, -1.10, 1.35, 0.78, PLASTER, "plaster", z=1.25, windows=1)
    flat_house(k, -0.55, 0.85, 0.45, 1.75, 1.22, 0xCDB389, "stone", 0, dome=True, beams=False)
    flat_house(k, 0.80, 0.55, 1.80, 1.40, 1.2, 0xD3BD94, "plaster", 0)
    flat_house(k, 1.20, 0.90, 1.80, 1.40, 0.69, 0xD3BD94, "plaster", z=1.2, windows=1)
    flat_house(k, -1.80, -1.20, -1.00, -0.45, 1.17, 0xC7AB7E, "stone", 1)
    k.disc(0.15, -0.30, 0.62, 0.02, color=scaled(linear(0xC9B07A), 1.0), segments=20)
    for i in range(22):
        a = i / 22 * math.tau
        k.block((0.15 + math.cos(a) * 0.64, -0.30 + math.sin(a) * 0.64, 0.03), (0.15, 0.09, 0.08), yaw=a + math.pi / 2, spread=0.12)
    p.haystack(k, 0.02, -0.18, 0.20, 0.34)
    p.haystack(k, 0.98, 0.18, 0.17, 0.30)
    patch_field(k, 0.95, -1.75, 1.85, -0.70, 0xA9963F)
    patch_field(k, -0.75, -1.80, 0.65, -1.20, 0x6E8238)
    p.fence(k, [(0.86, -0.62), (1.92, -0.62), (1.92, -1.84)])
    olive(k, -0.45, 0.30, 3.2)
    olive(k, 1.55, 0.02, 2.9)
    p.fire(k, -0.55, -0.55)
    for x, y in ((-0.92, 0.10), (-0.80, 0.02), (0.66, 0.70)):
        p.jar(k, x, y, r=0.055, h=0.19)
    p.sack(k, 0.60, -0.62)
    banner(k, -1.30, -0.12)
    return k


def village_b(low=False):
    """Oasis hamlet: domed mud houses under palms, round a pool."""
    k = kit("village_b", FIELD, low, 221)
    for x, y, r, h in ((-1.25, 0.95, 0.60, 0.80), (0.02, 1.35, 0.54, 0.74), (1.28, 1.00, 0.62, 0.82), (-1.38, -0.32, 0.52, 0.72), (1.42, -0.18, 0.52, 0.72)):
        base = linear(0xCBAE7E)
        p.lathe(k, x, y, 0, [(r * 1.06, 0), (r * 1.02, h * 0.5), (r * 0.98, h), (r * 0.86, h + r * 0.45), (r * 0.55, h + r * 0.95), (r * 0.12, h + r * 1.22)], [scaled(base, t) for t in (0.70, 0.95, 1.0, 1.04, 1.06, 1.0)], sides=14)
        front = Plane((x - 0.27, y - r * 1.16), (x + 0.27, y - r * 1.16), 0, 1.12, mitre=0)
        k.block((x, y - r * 0.72, 0.55), (0.60, r * 0.86, 1.10), color=scaled(base, 0.98))
        p.door(k, front, 0.27, arched=False, color=p.TURQUOISE)
    p.lathe(k, 0.05, 0.10, -0.02, [(0.62, 0), (0.64, 0.07), (0.52, 0.075), (0.50, 0.045)], [scaled(k.stone, 0.95)] * 3 + [WATER], sides=11)
    for x, y, h in ((-0.66, 0.42, 1.45), (0.72, 0.55, 1.65), (0.62, -0.42, 1.30), (-0.62, -0.42, 1.20), (0.66, 1.62, 1.55)):
        palm(k, x, y, h)
    patch_field(k, -1.80, -1.80, -0.45, -0.85, 0x5F7F39)
    patch_field(k, 0.60, -1.84, 1.80, -1.20, 0x77893C)
    k.block((0.06, -1.05, 0.02), (0.10, 1.20, 0.05), color=WATER)
    wall = Plane((-0.95, 0.52), (-0.35, 0.52), 0, 0.6)
    p.awning(k, Plane((1.08, -0.80), (1.76, -0.80), 0, 1.1), 0.0, 0.60, 1.04, reach=0.36, drop=0.10, stripes=5, team=False)
    for u in (1.12, 1.70):
        k.beam((u, -0.79, 0), (u, -0.79, 1.04), 0.034)
    for x, y in ((0.80, -0.30), (0.72, -0.48), (0.80, -0.66)):
        p.basket(k, x, y, 0, linear(FRUIT[int(x * 10) % 4]), 0.07)
    banner(k, -0.30, -0.95)
    return k


def village_c(low=False):
    """Burgess village: tiled stone cottages, a chapel-less green and a cart shed."""
    k = kit("village_c", OLD_STONE, low, 222)
    for x0, y0, x1, y1, axis in ((-1.75, 0.60, -0.65, 1.35, "x"), (0.60, 0.75, 1.75, 1.50, "x"), (-1.75, -0.95, -1.00, 0.10, "y"), (1.05, -0.60, 1.80, 0.35, "y")):
        walls = p.shell(k, x0, y0, x1, y1, 0, 1.14, course=0.12)
        p.gable(k, x0, y0, x1, y1, 1.14, 0.46, axis=axis, color=THATCH if axis == "y" else TILE, finish="stone")
        front = walls[0] if axis == "x" else walls[1 if x0 < 0 else 3]
        p.door(k, front, front.length * 0.35, arched=False)
        p.window(k, front, front.length * 0.78, 0.60, 0.12, 0.17)
        p.window(k, walls[2], walls[2].length * 0.5, 0.60, 0.12, 0.17)
    p.chimney(k, -0.92, 1.05, 1.3, 1.86, 0.15)
    p.lathe(k, 0, 0.20, 0, [(0.24, 0), (0.25, 0.20), (0.18, 0.21), (0.17, 0.14)], [k.stone] * 3 + [WATER], sides=9)
    for s in (-1, 1):
        k.beam((s * 0.22, 0.20, 0.1), (s * 0.22, 0.20, 0.96), 0.04)
    k.beam((-0.27, 0.20, 0.94), (0.27, 0.20, 0.94), 0.045)
    k.beam((0, 0.20, 0.94), (0, 0.20, 0.36), 0.014, p.SACKING)
    olive(k, 0.25, 1.35, 4.0)
    olive(k, -0.55, -0.15, 2.8)
    patch_field(k, -0.70, -1.80, 0.55, -0.80, 0xB3A045)
    patch_field(k, 0.80, -1.80, 1.80, -0.95, 0x6E8238)
    p.fence(k, [(-0.78, -1.86), (-0.78, -0.72), (0.62, -0.72)])
    _garden(k, -1.75, -1.75, -0.95, -1.20)
    p.haystack(k, 0.72, -0.35, 0.20, 0.36)
    p.logs(k, -0.42, 0.92, 0.45, 3, 0.04)
    p.wheel(k, (-0.62, 1.40, 0.16), (0.2, 1, 0), 0.15)
    banner(k, 0.62, 0.40)
    return k


def well(low=False):
    """Domed well-house with a wheel, a trough and shade."""
    k = kit("well", FIELD, low, 223)
    k.disc(0, 0, 0.92, 0.02, color=scaled(linear(0xB79E72), 1.0), segments=18)
    p.lathe(k, 0, 0.12, 0, [(0.37, 0), (0.38, 0.27), (0.27, 0.28), (0.26, 0.16)], [scaled(k.stone, t) for t in (0.8, 1.05, 1.1)] + [WATER], sides=10)
    for x, y in p.rect(-0.40, -0.28, 0.40, 0.52):
        k.block((x, y, 0.60), (0.12, 0.12, 1.20), taper=0.008)
    for a, b in edges(p.rect(-0.46, -0.34, 0.46, 0.58)):
        wall = Plane(a, b, 1.08, 1.38)
        k.masonry(wall, course=0.10, brick=0.2)
        k.string_course(wall, 1.34, count=3, reach=0.035, height=0.05)
    k.add([(x, y, 1.08) for x, y in p.rect(-0.46, -0.34, 0.46, 0.58)], [(3, 2, 1, 0)], VOID)
    k.floor(-0.46, -0.34, 0.46, 0.58, 1.39)
    k.dome(0, 0.12, 0.40, 1.40, PLASTER, ribs=12, rise=0.95, finial=False)
    k.beam((-0.45, 0.12, 1.10), (0.45, 0.12, 1.10), 0.05)
    k.beam((0, 0.12, 1.10), (0, 0.12, 0.30), 0.014, p.SACKING)
    k.block((0, -0.62, 0.11), (0.92, 0.26, 0.22))
    k.block((0, -0.62, 0.215), (0.80, 0.15, 0.03), color=WATER)
    for x, y in ((0.62, -0.35), (0.72, -0.20), (-0.66, -0.28)):
        p.jar(k, x, y, r=0.062, h=0.22)
    palm(k, -0.74, 0.55, 6.1)
    palm(k, 0.70, 0.62, 5.0)
    k.rubble([(math.cos(a) * 0.86, math.sin(a) * 0.86, 0.06) for a in (0.2, 0.9, 1.9, 2.8, 3.6, 5.7)])
    banner(k, 0.56, 0.22, 1.75)
    return k


def spring(low=False):
    """Water breaking from a rock face into a stone basin, with reeds and a votive niche."""
    k = kit("spring", FIELD, low, 224)
    k.detail -= 1
    k.rubble([(-0.35, 0.60, 0.46), (0.28, 0.68, 0.52), (-0.72, 0.42, 0.30), (0.72, 0.46, 0.32), (0.0, 0.78, 0.40), (-0.05, 0.50, 0.32)], color=0xA8977A)
    k.detail += 1
    for x, y, z, r in ((-0.10, 0.62, 0.30, 0.30), (0.26, 0.70, 0.34, 0.26)):
        k.detail -= 1
        k.rubble([(x, y, r)], z=z, color=0xB09E80)
        k.detail += 1
    p.lathe(k, 0, -0.12, 0, [(0.60, 0), (0.62, 0.16), (0.50, 0.17), (0.48, 0.11)], [scaled(k.stone, 0.85), scaled(k.stone, 1.05), scaled(k.stone, 1.1), WATER], sides=11, squash=0.74)
    for i in range(3):
        k.add([(-0.09 + 0.02 * i, 0.36 - 0.05 * i, 0.52 - 0.13 * i), (0.09 - 0.01 * i, 0.36 - 0.05 * i, 0.52 - 0.13 * i), (0.10, 0.31 - 0.05 * i, 0.38 - 0.13 * i), (-0.08, 0.31 - 0.05 * i, 0.38 - 0.13 * i)], [(3, 2, 1, 0)], mixed_water(i))
    for i in range(16):
        a = 2.2 + i * 0.35 if i < 8 else -0.9 + (i - 8) * 0.12
        x, y, h = math.cos(a) * 0.72, -0.12 + math.sin(a) * 0.50, k.placement.uniform(0.28, 0.48)
        k.beam((x, y, 0), (x + 0.04 * math.cos(a * 5), y, h), 0.018, linear(0x6E8A3E), 3)
    olive(k, -0.62, 0.02, 2.6)
    for x, y in ((0.55, -0.55), (0.70, -0.42)):
        p.jar(k, x, y, r=0.060, h=0.21)
    banner(k, 0.42, -0.70, 1.3)
    return k


def mixed_water(i):
    return scaled(linear(0xB9D6D4), 1.0 - 0.08 * i)


def khan(low=False):
    """Walled inn round a court: one great door, vaulted stables, corner turrets, goods everywhere."""
    k = kit("khan", FIELD, low, 225)
    dark, h = FIELD["dark"], 1.50
    outer = p.shell(k, -1.80, -1.62, 1.80, 1.82, 0, h, course=0.14, brick=0.26)
    court = [(-1.02, -0.80), (-1.02, 1.05), (1.02, 1.05), (1.02, -0.80)]
    for a, b in edges(court):
        wall = Plane(a, b, 0, h)
        k.masonry(wall, course=0.14, brick=0.24)
        arcade(k, wall, 4, 1.16, 0.36, dark)
    k.floor(-1.02, -0.80, 1.02, 1.05, 0.02, color=scaled(linear(0xBFA878), 1.0), tile=0.3)
    for x0, y0, x1, y1 in ((-1.80, -1.62, 1.80, -0.80), (-1.80, 1.05, 1.80, 1.82), (-1.80, -0.80, -1.02, 1.05), (1.02, -0.80, 1.80, 1.05)):
        k.floor(x0, y0, x1, y1, h + 0.02, color=scaled(linear(PLASTER), 0.9), tile=0.3)
    for a, b in edges(p.rect(-1.80, -1.62, 1.80, 1.82)):
        k.crenellate(a, b, h, depth=0.08, base=0.06, height=0.13, pitch=0.25)
    for x, y in p.rect(-1.80, -1.62, 1.80, 1.82):
        turret = Drum(x * 0.985, y * 0.985, 0.25, 0.23, 0, 1.86, segments=12)
        k.masonry(turret, course=0.13, brick=0.2)
        k.string_course(turret, 1.82, reach=0.035)
        k.dome(x * 0.985, y * 0.985, 0.25, 1.87, PLASTER, ribs=8, rise=0.8)
    for i in range(5):
        x = -1.40 + 0.70 * i
        k.dome(x, 1.44, 0.24, h + 0.02, PLASTER, ribs=8, rise=0.75)
    for side in (-1, 1):
        for i in range(2):
            k.dome(side * 1.41, -0.30 + 0.72 * i, 0.24, h + 0.02, PLASTER, ribs=8, rise=0.75)
    porch = p.shell(k, -0.60, -1.86, 0.60, -1.30, 0, 2.30, course=0.12, brick=0.22, dark=dark)
    arch = Arch(0.60, 0.72, 0, 1.76)
    if not k.low:
        for j in range(10):
            a, b = 0.24 + 0.072 * j, 0.312 + 0.072 * j
            p.patch(k, porch[0], a, b, 0, min(arch.height(a), arch.height(b)), 0.016, VOID)
        p.patch(k, porch[0], 0.12, 1.08, 2.02, 2.16, 0.018, linear(BLUE), 0)
    k.arch_ring(porch[0], arch, width=0.09, proud=0.05, dark=dark, count=7)
    k.floor(-0.60, -1.86, 0.60, -1.30, 2.31)
    for a, b in edges(p.rect(-0.60, -1.86, 0.60, -1.30)):
        k.crenellate(a, b, 2.30, depth=0.08, base=0.05, height=0.14, pitch=0.2)
    p.lathe(k, 0, 0.15, 0.02, [(0.25, 0), (0.26, 0.16), (0.20, 0.165), (0.19, 0.12)], [scaled(k.stone, 1.05)] * 3 + [WATER], sides=8, smooth=False)
    palm(k, 0.52, 0.62, 6.5)
    for x, y, c in ((-0.55, 0.60, SPICE), (-0.60, -0.42, FRUIT)):
        _stall(k, x, y, 0.52, 0.24, c, team=False, height=0.80)
    for x, y, z, s in ((0.60, -0.42, 0, 0.17), (0.78, -0.40, 0, 0.15), (0.68, -0.42, 0.17, 0.13)):
        p.crate(k, x, y, z * p.GOODS, s, yaw=x)
    front = outer[0]
    p.awning(k, front, 0.32, 1.02, 1.20, reach=0.30, stripes=5, team=False)
    p.awning(k, front, 2.58, 3.28, 1.20, reach=0.30, stripes=5, team=False)
    for x, y in ((-1.35, -1.78), (-1.18, -1.82), (1.05, -1.80), (1.25, -1.78)):
        p.sack(k, x, y)
    _carpet(k, 1.45, -1.84 + 0.02, 0.20, 0.26, linear(0x8E2F2A))
    for x in (-0.60, 0.60):
        k.flag(x, -1.60, 2.38, height=0.60, width=0.38 if x > 0 else -0.38, drop=0.22)
    return k


def post(low=False):
    """Watch post for a ford or a bridge head: a drystone turret with a beacon."""
    k = kit("post", FIELD, low, 226)
    drum = Drum(0, 0.10, 0.50, 0.42, 0, 2.10, segments=14)
    k.masonry(drum, course=0.12, brick=0.22, relief=0.014, spread=0.09)
    k.loop(drum, drum.length * 0.75, 1.40)
    k.disc(0, 0.10, 0.50, 2.11)
    k.ring_parapet(0, 0.10, 0.42, 2.10, corbels=10, reach=0.05)
    for a in (0.5, 2.0, 3.6, 5.2):
        k.beam((math.cos(a) * 0.12, 0.10 + math.sin(a) * 0.12, 2.12), (math.cos(a) * 0.05, 0.10 + math.sin(a) * 0.05, 2.78), 0.030)
    p.lathe(k, 0, 0.10, 2.76, [(0.10, 0), (0.17, 0.10), (0.15, 0.11), (0.05, 0.13)], [scaled(TIMBER, 0.8), scaled(TIMBER, 0.9), p.GLOW, p.GLOW], METAL, sides=7)
    k.marks["Fire"] = [(0, 0.10, 2.90)]
    p.side_stair(k, -0.42, -0.80, -0.10, 0.55, count=5)
    p.fence(k, [(-0.86, 0.70), (-0.86, -0.75), (0.30, -0.86)])
    p.weapon_rack(k, 0.60, -0.42, 0.4, 5, 0.55)
    p.fire(k, -0.45, -0.68 + 0.05, r=0.09)
    p.barrel(k, 0.74, 0.12)
    banner(k, 0.50, 0.52, 1.7)
    return k


SPAN, ROAD = 2.0, 0.92


def _parapets(k, a, b):
    for side in (-1, 1):
        y = side * (ROAD + 0.05)
        first, last = Vector((a[0], y, a[1])), Vector((b[0], y, b[1]))
        pieces = 1 if k.low else 6
        for i in range(pieces):
            m0, m1 = first.lerp(last, i / pieces), first.lerp(last, (i + 1) / pieces)
            tone = k.tone(m0 + UP, 0.05)
            gap = 0.004 if not k.low else 0
            points = [(m0.x + gap, y - 0.07, m0.z - 0.02), (m1.x - gap, y - 0.07, m1.z - 0.02), (m1.x - gap, y + 0.07, m1.z - 0.02), (m0.x + gap, y + 0.07, m0.z - 0.02)]
            points += [(px, py, pz + scale.SILL) for px, py, pz in points]
            k.add(points, [(4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)], [scaled(tone, t) for t in (0.85,) * 4 + (1.08,) * 4])


def _paving(k, x0, x1, z0, z1):
    nx, ny = (1, 1) if k.low else (max(2, round((x1 - x0) / 0.17)), 9)
    for i in range(nx):
        for j in range(ny):
            a, b = i / nx, (i + 1) / nx
            c, d = -ROAD + 2 * ROAD * j / ny, -ROAD + 2 * ROAD * (j + 1) / ny
            corners = [(x0 + (x1 - x0) * u, y, z0 + (z1 - z0) * u) for u, y in ((a, c), (b, c), (b, d), (a, d))]
            k.add(corners, [(0, 1, 2, 3)], scaled(k.warm, k.random.uniform(0.80, 1.02)))


DECK = 0.62


def bridge_span(low=False):
    """One arch, 2 tiles along X, road 1.84 wide at z 0.62. Piers reach 0.6 below the water."""
    k = kit("bridge_span", OLD_STONE, low, 227)
    drop = 0.60
    for sign in (-1, 1):
        a, b = ((-SPAN / 2, -ROAD - 0.10), (SPAN / 2, -ROAD - 0.10)) if sign < 0 else ((SPAN / 2, ROAD + 0.10), (-SPAN / 2, ROAD + 0.10))
        wall = Plane(a, b, -drop, DECK, mitre=0)
        arch = Arch(SPAN / 2, 1.44, -drop, 0.42, pointed=True)
        k.masonry(wall, course=0.13, brick=0.26, arch=arch)
        k.arch_ring(wall, arch, width=0.12, proud=0.03, count=9)
        k.string_course(wall, DECK - 0.05, count=8, reach=0.04, height=0.05)
        for x in (-SPAN / 2, SPAN / 2):
            # Each neighbour brings the other half of the cutwater.
            inward = 1 if x < 0 else -1
            y0, tip = sign * (ROAD + 0.10), sign * (ROAD + 0.46)
            for z0, z1, s in ((-drop, 0.20, 1.0), (0.20, 0.34, 0.55)):
                base = [(x, tip * 1.0 if s == 1 else y0 + (tip - y0) * s), (x + inward * 0.27 * s, y0)]
                quad = [(*base[0], z0), (*base[1], z0), (*base[1], z1), (base[0][0], base[0][1] if s < 1 else base[0][1], z1)]
                flip = (inward * sign) > 0
                k.add(quad, [(3, 2, 1, 0) if flip else (0, 1, 2, 3)], scaled(k.tone((x, y0, 0.3)), 0.96))
                cap = [(x, y0, z1), (x + inward * 0.27 * s, y0, z1), (base[0][0], base[0][1], z1)]
                k.add(cap, [(0, 1, 2) if (inward * -sign) < 0 else (2, 1, 0)], scaled(k.stone, 1.06))
    curve = [(-0.72, -drop)] + [(u - SPAN / 2, z) for u, z, _, _ in Arch(SPAN / 2, 1.44, -drop, 0.42).curve(8)] + [(0.72, -drop)]
    points = [(x, y, z) for y in (-ROAD - 0.10, ROAD + 0.10) for x, z in curve]
    n = len(curve)
    k.add(points, [(n + i, n + i + 1, i + 1, i) for i in range(n - 1)], scaled(k.mortar, 0.9))
    _paving(k, -SPAN / 2, SPAN / 2, DECK, DECK)
    _parapets(k, (-SPAN / 2, DECK), (SPAN / 2, DECK))
    return k


def bridge_end(low=False):
    """Ramp from the bank at x -0.8 up to the deck at x 0.8, with a pair of bollards."""
    k = kit("bridge_end", OLD_STONE, low, 228)
    half, foot = 0.80, 0.05
    for sign in (-1, 1):
        y = sign * (ROAD + 0.10)
        rows = 1 if k.low else 5
        for row in range(rows):
            z0, z1 = -0.6 + (DECK + 0.6) * row / rows, -0.6 + (DECK + 0.6) * (row + 1) / rows
            start = lambda z: -half + 2 * half * max(0.0, (z - foot) / (DECK - foot))
            columns = 1 if k.low else 6
            for i in range(columns):
                left = [start(z) + (half - start(z)) * i / columns for z in (z0, z1)]
                right = [start(z) + (half - start(z)) * (i + 1) / columns for z in (z0, z1)]
                quad = [(left[0], y, z0), (right[0], y, z0), (right[1], y, z1), (left[1], y, z1)]
                k.add(quad, [(0, 1, 2, 3) if sign < 0 else (3, 2, 1, 0)], k.tone((left[0], y, z0 + 0.6), 0.09))
        for x, z in ((-half + 0.04, foot),):
            k.block((x, sign * (ROAD + 0.05), z + 0.18), (0.20, 0.20, 0.46), taper=0.02)
            k.block((x, sign * (ROAD + 0.05), z + 0.44), (0.25, 0.25, 0.07), chamfer=0.02)
    _paving(k, -half, half, foot, DECK)
    _parapets(k, (-half + 0.1, foot), (half, DECK))
    return k


def _broken_column(k, x, y, h, r=0.12, capital=False, z=0.0):
    k.block((x, y, z + 0.05), (r * 2.9, r * 2.9, 0.10))
    p.lathe(k, x, y, z + 0.10, [(r * 1.25, 0), (r * 1.05, 0.05), (r, 0.10), (r * 0.90, h)], scaled(k.stone, 1.06), sides=9)
    if capital:
        p.lathe(k, x, y, z + 0.10 + h, [(r * 0.95, 0), (r * 1.35, 0.13), (r * 1.4, 0.15)], scaled(k.stone, 1.1), sides=9)
        k.block((x, y, z + h + 0.28), (r * 3.0, r * 3.0, 0.06))
    else:
        k.block((x + r * 0.2, y, z + 0.10 + h), (r * 1.2, r * 1.1, 0.09), yaw=0.5, taper=r * 0.2)


def _drum(k, x, y, yaw, r=0.12, long=0.30):
    d = Vector((math.cos(yaw), math.sin(yaw), 0)) * long / 2
    p.log(k, Vector((x, y, r * 0.9)) - d, Vector((x, y, r * 0.9)) + d, r, scaled(k.stone, 0.95))


def ruin_temple(low=False):
    """Stylobate with standing and fallen columns, older than anyone fighting here."""
    k = kit("ruin_temple", OLD_STONE, low, 230)
    for half_x, half_y, z in ((1.42, 0.98, 0.07), (1.28, 0.84, 0.19)):
        k.block((0, 0, z), (half_x * 2, half_y * 2, 0.14 if z < 0.1 else 0.12))
    k.floor(-1.27, -0.83, 1.27, 0.83, 0.255, tile=0.27)
    for x, y, h, cap in ((-1.08, -0.64, 1.35, True), (-0.36, -0.64, 1.35, True), (0.36, -0.64, 0.82, False), (1.08, -0.64, 0.30, False), (-1.08, 0.64, 1.35, True), (-0.36, 0.64, 1.35, True), (0.36, 0.64, 1.35, True), (1.08, 0.64, 0.55, False)):
        _broken_column(k, x, y, h, 0.125, cap, 0.25)
    k.block((-0.72, -0.64, 2.05), (1.10, 0.30, 0.18))
    k.block((-0.36, 0.64, 2.05), (1.80, 0.30, 0.18))
    k.block((-0.72, 0.64, 2.17), (1.00, 0.36, 0.08))
    for x, y, a in ((0.55, -1.08, 0.3), (0.95, -1.16, 0.7), (1.45, -0.55, 1.4), (0.2, 0.1, 0.9), (0.62, 0.05, 1.1)):
        _drum(k, x, y, a)
    k.block((0.75, 0.15, 0.36), (0.60, 0.24, 0.20), yaw=0.5)
    k.rubble([(k.placement.uniform(-1.5, 1.5), k.placement.choice((-1.12, 1.10)), k.placement.uniform(0.05, 0.13)) for _ in range(14)], color=0xA99B80)
    return k


def ruin_aqueduct(low=False):
    """Two and a half arches of an aqueduct that no longer goes anywhere."""
    k = kit("ruin_aqueduct", OLD_STONE, low, 231)
    d, pitch = 0.20, 1.08
    for i, x in enumerate((-1.62, -0.54, 0.54, 1.62)):
        top = 2.0 if i < 3 else 1.05
        for a, b in edges(p.rect(x - 0.20, -d, x + 0.20, d)):
            k.masonry(Plane(a, b, 0, min(top, 1.36)), course=0.14, brick=0.22, relief=0.014, spread=0.08)
        k.block((x, 0, 0.08), (0.52, 0.52, 0.16))
        k.block((x, 0, min(top, 1.36) - 0.01), (0.48, 0.46, 0.07))
    for x in (-1.08, 0.0):
        for sign in (-1, 1):
            a, b = ((x - pitch / 2, -d), (x + pitch / 2, -d)) if sign < 0 else ((x + pitch / 2, d), (x - pitch / 2, d))
            wall = Plane(a, b, 1.36, 2.12, mitre=0)
            arch = Arch(pitch / 2, 0.68, 1.36, 1.72, pointed=False)
            k.masonry(wall, course=0.12, brick=0.2, arch=arch, relief=0.013, spread=0.08)
            k.arch_ring(wall, arch, width=0.09, proud=0.02, count=6)
        curve = [(x + u - pitch / 2, z) for u, z, _, _ in Arch(pitch / 2, 0.68, 1.36, 1.72, pointed=False).curve(6)]
        n = len(curve)
        k.add([(px, y, z) for y in (-d, d) for px, z in curve], [(n + i, n + i + 1, i + 1, i) for i in range(n - 1)], scaled(k.mortar, 0.9))
    k.floor(-1.62, -d, 0.54, d, 2.13)
    for x0, x1 in ((-1.64, -1.62), (0.52, 0.55)):
        k.block(((x0 + x1) / 2, 0, 1.74), (0.05, d * 2 - 0.02, 0.76))
    for y in (-0.15, 0.15):
        k.block((-0.60, y, 2.20), (2.00, 0.09, 0.15))
    for x, z, w in ((0.66, 1.50, 0.30), (0.74, 1.66, 0.24), (0.62, 1.86, 0.26), (0.60, 2.04, 0.18), (1.58, 1.16, 0.30)):
        k.block((x, 0, z), (w, 0.38, 0.17), yaw=0.04)
    for i in range(9):
        k.block((k.placement.uniform(0.7, 1.75), k.placement.uniform(-0.72, 0.72), 0.07), (0.26, 0.19, 0.16), yaw=k.placement.uniform(0, 3), spread=0.10)
    k.rubble([(k.placement.uniform(-1.8, 1.8), k.placement.uniform(-0.55, 0.55), k.placement.uniform(0.05, 0.12)) for _ in range(16)], color=0xA99B80)
    return k


def ruin_fort(low=False):
    """Stump of a tower with one tall corner left, its walls run down to grass."""
    k = kit("ruin_fort", OLD_STONE, low, 232)
    k.style = {**OLD_STONE, "merlon": "capped"}
    outline = p.rect(-0.95, -0.80, 0.75, 0.90)
    heights = {0: (0.50, 1.55), 1: (0.30, 0.62), 2: (1.05, 0.40), 3: (1.80, 0.95)}
    for i, (a, b) in enumerate(edges(outline)):
        length = math.dist(a, b)
        steps = 5
        h0, h1 = heights[i]
        for j in range(steps):
            t0, t1 = j / steps, (j + 1) / steps
            q0 = (a[0] + (b[0] - a[0]) * t0, a[1] + (b[1] - a[1]) * t0)
            q1 = (a[0] + (b[0] - a[0]) * t1, a[1] + (b[1] - a[1]) * t1)
            h = max(0.18, h0 + (h1 - h0) * (t0 + t1) / 2 + k.placement.uniform(-0.13, 0.13))
            out = Vector((b[1] - a[1], -(b[0] - a[0]), 0)) / length
            inner0, inner1 = (q0[0] - out.x * 0.22, q0[1] - out.y * 0.22), (q1[0] - out.x * 0.22, q1[1] - out.y * 0.22)
            wall = Plane(q0, q1, 0, h, mitre=0)
            k.masonry(wall, course=0.13, brick=0.22, relief=0.014, spread=0.08)
            k.masonry(Plane(inner1, inner0, 0, h, mitre=0), course=0.13, brick=0.22, relief=0.012, spread=0.08)
            k.masonry(Plane(inner0, q0, 0, h, mitre=0), course=0.13, brick=0.16)
            k.masonry(Plane(q1, inner1, 0, h, mitre=0), course=0.13, brick=0.16)
            k.add([(*q0, h), (*q1, h), (*inner1, h), (*inner0, h)], [(0, 1, 2, 3)], scaled(k.stone, 0.92))
            m = ((q0[0] + inner1[0]) / 2, (q0[1] + inner1[1]) / 2)
            size, turn = k.placement.uniform(0.10, 0.21), k.placement.uniform(0, 1.5)
            if (i + j) % 3:
                k.block((*m, h + size * 0.25), (size, 0.16, size * 0.62), yaw=turn, spread=0.1)
    k.disc(-0.10, 0.05, 0.86, 0.02, color=scaled(linear(0x8C8A54), 1.0), segments=12)
    for _ in range(16):
        k.block((k.placement.uniform(-0.6, 1.3), k.placement.uniform(-1.15, 0.6), 0.06), (0.22, 0.17, 0.15), yaw=k.placement.uniform(0, 3), spread=0.1)
    olive(k, 0.12, 0.30, 3.0)
    k.rubble([(k.placement.uniform(-1.2, 1.2), k.placement.uniform(-1.2, 1.1), k.placement.uniform(0.05, 0.12)) for _ in range(18)], color=0xA99B80)
    return k


BUILDERS = {f"{build.__name__}_neutral": build for build in (village_a, village_b, village_c, well, spring, khan, post, bridge_span, bridge_end, ruin_temple, ruin_aqueduct, ruin_fort)}
