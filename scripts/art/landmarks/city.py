"""The Holy City: pale stone, one great gilt dome above a white terrace, and a ring of walls.

It is built from parts the client sets out once per map (`LAYOUT`), so the ring
and the quarters reuse their textures. Nothing here copies a real monument.
"""

import math

from mathutils import Vector

import scale
from kit import CREAM, GOLD, METAL, TIMBER, VOID, WOOD, Arch, Drum, Plane, linear, scaled

from fort.parts import recess, round_tower
from fort.style import PLASTER, edges
from town import parts as p

from .common import BLUE, GILT, IVORY, LEAD, WATER, arcade, cypress, flat_house, gilt_dome, kit, olive, poly_floor, ring

APOTHEM = 6.3
SIDE = 2 * APOTHEM * math.tan(math.pi / 8)
TOWER = 0.56
WALL = SIDE - 2 * TOWER * 0.86
WALK, TOP = scale.deck("city_wall"), scale.deck("city_tower")


# The plan has no room to grow, so what must stand higher is stretched, and the
# domes keep their round.
STOREYS = ((0.0, 0.0), (0.36, 0.48), (0.70, 0.96), (1.62, 2.34), (1.80, 2.52), (2.36, 3.32))


def _raised(z):
    for (a, ra), (b, rb) in zip(STOREYS, STOREYS[1:]):
        if z <= b:
            return ra + (z - a) * (rb - ra) / (b - a)
    return z + STOREYS[-1][1] - STOREYS[-1][0]


def sanctuary(low=False):
    """Two terraces, a colonnaded octagon and the dome that is seen from everywhere."""
    k = kit("sanctuary", IVORY, low, 201)
    dark, blue = IVORY["dark"], linear(BLUE)
    for half, z0, z1 in ((2.55, 0.0, 0.36), (1.95, 0.36, 0.70)):
        for a, b in edges(p.rect(-half, -half, half, half)):
            wall = Plane(a, b, z0, z1, -0.05, 0)
            k.masonry(wall, course=0.09, brick=0.26)
            k.string_course(wall, z1 - 0.05, count=10, reach=0.03, height=0.05)
        k.floor(-half, -half, half, half, z1, color=scaled(linear(0xE2D8C0), 0.96), tile=0.24)
    for turn in range(4):
        c, s = ((1, 0), (0, 1), (-1, 0), (0, -1))[turn]
        for base, reach, z0, z1 in ((2.55, 0.42, 0.0, 0.36), (1.95, 0.34, 0.36, 0.70)):
            for i in range(5):
                t = i / 5
                along = base + reach * (1 - t) / 2
                size = (0.86, reach * (1 - t) + 0.02) if c == 0 else (reach * (1 - t) + 0.02, 0.86)
                k.block((c * along, s * along, z0 + (z1 - z0) * (t + 0.1)), (*size, (z1 - z0) / 5), chamfer=0.008)
    # Free-standing arches at the heads of the upper stairs.
    for turn in range(4):
        yaw = turn * math.pi / 2
        c, s = math.cos(yaw), math.sin(yaw)
        place = lambda x, y: (x * c - y * s, x * s + y * c)
        for x in (-0.48, -0.16, 0.16, 0.48):
            px, py = place(x, -1.86)
            p.lathe(k, px, py, 0.70, [(0.055, 0), (0.040, 0.05), (0.036, 0.40), (0.060, 0.46)], scaled(linear(0xE6DCC6), 1.0), sides=6)
        px, py = place(0, -1.86)
        k.block((px, py, 1.225), (1.14, 0.12, 0.13), yaw=yaw)
        k.block((px, py, 1.31), (1.20, 0.16, 0.04), yaw=yaw, color=scaled(linear(0xE6DCC6), 1.02))
    corners = ring(8, 1.32)
    walls = [Plane(a, b, 0.70, 1.62) for a, b in edges(corners)]
    for i, wall in enumerate(walls):
        k.masonry(wall, course=0.09, brick=0.22)
        arcade(k, wall, 2, 1.20, 0.27, dark, fill=linear(0x2B3A44) if i % 2 else VOID)
        if not k.low:
            p.patch(k, wall, 0.02, wall.length - 0.02, 1.33, 1.53, 0.014, blue, 0)
            for j in range(9):
                u = wall.length * (j + 0.5) / 9
                p.patch(k, wall, u - 0.022, u + 0.022, 1.36, 1.50, 0.019, linear(0xD9B65C) if j % 2 else CREAM, 0)
        k.string_course(wall, 1.62, count=4, reach=0.05, height=0.06)
        k.crenellate(corners[i], corners[(i + 1) % 8], 1.68, depth=0.07, base=0.04, height=0.10, pitch=0.17)
    poly_floor(k, ring(8, 1.34), 1.69, scaled(linear(LEAD), 1.1))
    for i in range(8):
        a = math.pi / 8 + i * math.tau / 8 - math.pi / 2
        k.block((math.cos(a) * 1.33, math.sin(a) * 1.33, 1.18), (0.16, 0.16, 0.98), yaw=a, taper=0.008)
        k.block((math.cos(a) * 1.33, math.sin(a) * 1.33, 1.76), (0.20, 0.20, 0.08), yaw=a)
        gilt_dome(k, math.cos(a) * 1.33, math.sin(a) * 1.33, 0.095, 1.80, rise=1.3, ribs=8)
    k.cone_roof(0, 0, 1.22, 1.70, 0.24, LEAD, sides=16)
    drum = Drum(0, 0, 0.88, 0.88, 1.78, 2.36, segments=24)
    k.masonry(drum, course=0.075, brick=0.18)
    for i in range(16):
        u = (i + 0.5) / 16 * drum.length
        if not k.low:
            p.patch(k, drum, u - 0.055, u + 0.055, 1.90, 2.18, 0.016, linear(0x274A5C), 0)
            for j in range(3):
                p.patch(k, drum, u + 0.095 + 0.05 * j, u + 0.146 + 0.05 * j, 1.88, 2.20, 0.017, blue, 0)
    k.string_course(drum, 2.32, reach=0.05, height=0.07)
    gilt_dome(k, 0, 0, 0.90, 2.39, rise=1.26, ribs=20)
    # Four towers of two kinds: this place belongs to more than one people.
    for sx, sy, kind in ((-1, -1, "bell"), (1, -1, "call"), (1, 1, "bell"), (-1, 1, "call")):
        x, y = sx * 2.20, sy * 2.20
        half = 0.23
        for a, b in edges(p.rect(x - half, y - half, x + half, y + half)):
            wall = Plane(a, b, 0.34, 1.98)
            k.masonry(wall, course=0.085, brick=0.18)
            for z in (0.95, 1.55):
                k.loop(wall, wall.length / 2, z, width=0.06, tall=0.18)
            k.string_course(wall, 1.24, count=3, reach=0.025, height=0.04)
        k.block((x, y, 2.01), (0.60, 0.60, 0.07))
        if kind == "bell":
            for dx, dy in p.rect(-0.17, -0.17, 0.17, 0.17):
                k.block((x + dx, y + dy, 2.23), (0.09, 0.09, 0.38))
            k.block((x, y, 2.45), (0.50, 0.50, 0.07))
            p.lathe(k, x, y, 2.12, [(0.10, 0), (0.07, 0.12), (0.02, 0.20)], scaled(GOLD, 0.8), METAL, sides=8)
            top = 2.485
            for a, b in edges(p.rect(x - 0.26, y - 0.26, x + 0.26, y + 0.26)):
                k.tiles((*a, top), (*b, top), (x, y, top + 0.46), (x, y, top + 0.46), LEAD, row=0.09, tile=0.08)
            k.beam((x, y, top + 0.40), (x, y, top + 0.62), 0.024, GOLD, METAL)
        else:
            upper = Drum(x, y, 0.155, 0.145, 2.05, 2.52, segments=10)
            k.masonry(upper, course=0.09, brick=0.12, dark=BLUE)
            k.disc(x, y, 0.27, 2.55, segments=12)
            p.lathe(k, x, y, 2.50, [(0.15, 0), (0.25, 0.05), (0.25, 0.09)], scaled(k.stone, 1.08), sides=9)
            p.lathe(k, x, y, 2.59, [(0.10, 0), (0.10, 0.18), (0.13, 0.19)], scaled(k.stone, 1.0), sides=8)
            gilt_dome(k, x, y, 0.125, 2.78, rise=1.35, ribs=8)
    for x, y in ((-1.62, -0.85), (1.62, 0.85), (-1.62, 0.85), (1.62, -0.85)):
        cypress(k, x, y, 4.3, 0.70)
    for x, y in ((-2.25, -0.95), (2.25, 0.95), (-2.25, 0.95), (2.25, -0.95)):
        olive(k, x, y, 2.5, 0.36)
    p.lathe(k, -1.30, -1.42, 0.70, [(0.17, 0), (0.18, 0.12), (0.145, 0.125), (0.14, 0.10)], [scaled(k.stone, 1.05)] * 3 + [WATER], sides=8, smooth=False)
    for x in (-0.62, 0.62):
        k.flag(x, -2.44, 0.36, height=0.92, width=0.42 if x > 0 else -0.42, drop=0.24)
    k.vertices = [(x, y, _raised(z)) for x, y, z in k.vertices]
    return k


def ring_wall(low=False):
    """One side of the octagon, outward -Y, with a walk behind the battlements."""
    k = kit("city_wall", IVORY, low, 202)
    half, d = WALL / 2, 0.24
    outer = Plane((-half, -d), (half, -d), 0.26, WALK, mitre=0)
    k.masonry(Plane((-half, -d), (half, -d), 0, 0.26, -0.09, 0, mitre=0), course=0.13, brick=0.32, shade=0.94)
    k.masonry(outer, course=0.14, brick=0.30)
    k.masonry(Plane((half, d), (-half, d), 0, WALK, mitre=0), course=0.14, brick=0.30)
    k.string_course(outer, WALK - 0.30, count=12, reach=0.03, height=0.05)
    k.floor(-half, -d, half, d, WALK + 0.01)
    k.crenellate((-half, -d + 0.05), (half, -d + 0.05), WALK, depth=0.10)
    for i in range(7):
        k.loop(outer, WALL * (i + 0.5) / 7, WALK * 0.55, width=0.045, tall=0.24)
    for i in range(1, 7, 2):
        k.block((-half + WALL * i / 7, -d - 0.04, WALK * 0.40), (0.20, 0.10, WALK * 0.80), taper=0.014)
    k.rubble([(k.placement.uniform(-half, half), -d - 0.10, k.placement.uniform(0.05, 0.10)) for _ in range(14)], color=0xA79A80)
    return k


def ring_tower(low=False):
    k = kit("city_tower", IVORY, low, 203)
    round_tower(k, 0, 0, TOWER, TOP, foot=0.10, foot_height=0.60, reach=0.06, launch=False)
    inner = Drum(0, 0, 0.34, 0.33, TOP + 0.01, TOP + 0.72, segments=12)
    k.masonry(inner, course=0.10, brick=0.17)
    k.string_course(inner, TOP + 0.68, reach=0.03, height=0.05)
    k.dome(0, 0, 0.35, TOP + 0.73, 0xE4D8BE, ribs=10, rise=0.95, finial=True)
    return k


def ring_gate(low=False):
    """Twin-towered gate in the place of a wall side. The passage is a clear 1.3 wide and 1.8 high."""
    k = kit("city_gate", IVORY, low, 204)
    half, d, dark = WALL / 2, 0.24, IVORY["dark"]
    for side in (-1, 1):
        a, b = sorted((side * 0.95, side * half))
        k.masonry(Plane((a, -d), (b, -d), 0, WALK, mitre=0), course=0.14, brick=0.30)
        k.masonry(Plane((b, d), (a, d), 0, WALK, mitre=0), course=0.14, brick=0.30)
        k.floor(a, -d, b, d, WALK + 0.01)
        k.crenellate((a, -d + 0.05), (b, -d + 0.05), WALK, depth=0.10)
        x = side * 1.12
        walls = p.shell(k, x - 0.42, -0.52, x + 0.42, 0.44, 0, TOP, course=0.14, brick=0.26)
        k.loop(walls[0], 0.42, TOP * 0.55, width=0.05, tall=0.26)
        k.string_course(walls[0], TOP * 0.74, count=3)
        k.floor(x - 0.42, -0.52, x + 0.42, 0.44, TOP + 0.01)
        for a, b in edges(p.rect(x - 0.42, -0.52, x + 0.42, 0.44)):
            k.crenellate(a, b, TOP, depth=0.09, pitch=0.42)
        k.dome(x, -0.04, 0.27, TOP + 0.02, GILT, ribs=10, rise=1.05, finial=True)
        k.cloth((x, -0.52, TOP * 0.70), (1, 0, 0), (0, -1, 0), 0.30, 0.74)
    front = Plane((-0.72, -0.40), (0.72, -0.40), 0, WALK + 0.42, mitre=0)
    arch = Arch(0.72, 1.30, 0, 1.80)
    k.masonry(front, course=0.12, brick=0.22, arch=arch, dark=dark)
    recess(k, front, arch, 0.74, VOID)
    k.arch_ring(front, arch, width=0.10, proud=0.05, dark=dark, count=8)
    back = Plane((0.72, 0.36), (-0.72, 0.36), 0, WALK + 0.42, mitre=0)
    k.masonry(back, course=0.12, brick=0.22, arch=Arch(0.72, 1.30, 0, 1.80))
    k.arch_ring(back, Arch(0.72, 1.30, 0, 1.80), width=0.10, proud=0.05, dark=dark, count=8)
    k.floor(-0.72, -0.40, 0.72, 0.36, WALK + 0.43)
    k.crenellate((-0.72, -0.38), (0.72, -0.38), WALK + 0.42, depth=0.09, pitch=0.48)
    if not k.low:
        for j in range(7):
            p.patch(k, front, 0.20 + j * 0.155, 0.30 + j * 0.155, WALK + 0.16, WALK + 0.30, 0.018, linear(BLUE if j % 2 else GILT), 0)
    return k


def quarter(low, seed, plan, extras):
    k = kit(f"quarter{seed}", IVORY, low, seed)
    for x0, y0, x1, y1, h, door, dome, upper in plan:
        h = 0.94 + (h - 0.5) * 0.5
        tint = (PLASTER, 0xE3D8BF, 0xD2BB92, 0xDCCDAE)[k.placement.randrange(4)]
        flat_house(k, x0, y0, x1, y1, h, tint, "plaster" if k.placement.random() < 0.6 else "stone", door, dome=dome, beams=not dome)
        if upper:
            ux0, uy0, ux1, uy1, uh = upper
            flat_house(k, ux0, uy0, ux1, uy1, uh * 1.4, tint, "plaster", z=h, windows=1)
    extras(k)
    # Streets are laid out at a comfortable drawing size, then grown to a man's.
    k.vertices = [(x * 1.27, y * 1.27, z * 1.22) for x, y, z in k.vertices]
    return k


def ground(low=False):
    """Paving inside the ring: worn flags, four processional ways and a square about the terrace."""
    k = kit("city_ground", IVORY, low, 207)
    outer = ring(8, (APOTHEM - 0.1) / math.cos(math.pi / 8))
    poly_floor(k, outer, 0.02, scaled(linear(0xC4B593), 0.95))
    if low:
        return k
    for i in range(-31, 31):
        for j in range(-31, 31):
            x, y = (i + 0.5) * 0.205, (j + 0.5) * 0.205
            if max(abs(x), abs(y), (abs(x) + abs(y)) / math.sqrt(2)) > APOTHEM - 0.18:
                continue
            road = min(abs(x), abs(y), abs(abs(x) - abs(y)) / 1.414) < 0.55 or max(abs(x), abs(y)) < 3.05
            tone = scaled(linear(0xE0D5BB if road else 0xC2B08B), k.random.uniform(0.86, 1.06))
            w = 0.098
            jitter = 0.0 if road else k.random.uniform(-0.02, 0.02)
            k.add([(x - w, y - w + jitter, 0.026), (x + w, y - w, 0.026), (x + w, y + w + jitter, 0.026), (x - w, y + w, 0.026)], [(0, 1, 2, 3)], tone)
    return k


def quarter_a(low=False):
    def extras(k):
        cypress(k, 0.18, -0.30, 5.2)
        cypress(k, 0.34, -0.44, 4.1)
        wall = Plane((-1.05, -0.70), (-0.30, -0.70), 0, 0.9)
        p.awning(k, wall, 0.05, 0.62, 0.84, reach=0.26, drop=0.10, stripes=5, team=False)
        for x, y in ((-0.20, -0.82), (0.02, -0.84), (0.92, -0.88)):
            p.jar(k, x, y, r=0.05, h=0.16)

    return quarter(low, 205, (
        (-1.05, -0.70, -0.30, 0.02, 0.62, 0, False, (-1.05, -0.40, -0.56, 0.02, 0.42)), (-1.10, 0.10, -0.38, 0.86, 0.80, 0, True, None),
        (-0.30, 0.02, 0.44, 0.80, 0.56, 0, False, (-0.10, 0.36, 0.44, 0.80, 0.46)), (0.50, -0.76, 1.12, 0.02, 0.70, 0, True, None),
        (0.52, 0.10, 1.10, 0.88, 0.50, 0, False, (0.52, 0.46, 0.94, 0.88, 0.40)),
    ), extras)


def quarter_b(low=False):
    def extras(k):
        olive(k, 0.12, -0.44, 2.9)
        p.awning(k, Plane((0.35, -0.80), (1.10, -0.80), 0, 0.9), 0.08, 0.66, 0.84, reach=0.24, drop=0.10, stripes=5, team=False)
        x, y = -0.16, 0.42
        for a, b in edges(p.rect(x - 0.15, y - 0.15, x + 0.15, y + 0.15)):
            k.masonry(Plane(a, b, 0, 1.95), course=0.12, brick=0.16)
        k.block((x, y, 1.98), (0.40, 0.40, 0.06))
        for dx, dy in p.rect(-0.11, -0.11, 0.11, 0.11):
            k.block((x + dx, y + dy, 2.13), (0.06, 0.06, 0.26))
        k.block((x, y, 2.28), (0.34, 0.34, 0.05))
        k.dome(x, y, 0.13, 2.30, BLUE, ribs=8, rise=1.2, finial=True)
        p.crate(k, 0.96, -1.0 + 0.08, size=0.13)

    return quarter(low, 206, (
        (-1.10, -0.82, -0.36, -0.16, 0.56, 0, False, None), (-1.06, -0.08, -0.34, 0.82, 0.70, 0, False, (-1.06, 0.26, -0.56, 0.82, 0.44)),
        (0.35, -0.80, 1.10, -0.14, 0.52, 0, False, (0.62, -0.62, 1.10, -0.14, 0.42)), (0.06, 0.02, 0.62, 0.84, 0.66, 0, True, None), (0.70, -0.04, 1.12, 0.84, 0.86, 0, False, None),
    ), extras)


def layout():
    """(piece, x, y, turn in degrees) about the City's centre; +y is away from the default camera."""
    rows = [("city_ground", 0, 0, 0), ("sanctuary", 0, 0, 0)]
    for i in range(8):
        turn = i * 45
        a = math.radians(turn - 90)
        rows.append(("city_gate" if i % 2 == 0 else "city_wall", math.cos(a) * APOTHEM, math.sin(a) * APOTHEM, turn))
        b = a + math.pi / 8
        rows.append(("city_tower", math.cos(b) * APOTHEM / math.cos(math.pi / 8), math.sin(b) * APOTHEM / math.cos(math.pi / 8), turn))
    for i in range(8):
        # One pair of quarters stands either side of each processional road.
        a = math.radians(i * 45 + 22.5 - 90)
        inward = i * 45 + 22.5
        rows.append(("city_quarter_a" if i % 2 else "city_quarter_b", math.cos(a) * 4.60, math.sin(a) * 4.60, inward))
    return rows


BUILDERS = {"city_ground_neutral": ground, "sanctuary_neutral": sanctuary, "city_wall_neutral": ring_wall, "city_tower_neutral": ring_tower, "city_gate_neutral": ring_gate, "city_quarter_a_neutral": quarter_a, "city_quarter_b_neutral": quarter_b}
