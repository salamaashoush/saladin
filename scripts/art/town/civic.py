"""Homes, stores, market and shrine."""

import math

from kit import CREAM, GOLD, METAL, TIMBER, VOID, WOOD, Arch, Drum, Kit, Plane, linear, scaled

from fort.style import PLASTER, STYLES, TILE, cross, edges, roundel

from . import parts as p


def _kit(kind, faction, low, seed):
    return Kit(f"{kind}_{faction}", STYLES[faction], low, seed=seed)


def _jetty(kit, x0, y0, x1, y1, z0, z1):
    """Plastered storey in a dark timber frame, leaning out over the one below."""
    walls = p.shell(kit, x0, y0, x1, y1, z0, z1, "plaster", color=0xE6DCC4, footing=0)
    kit.block(((x0 + x1) / 2, (y0 + y1) / 2, z0 + 0.02), (x1 - x0 + 0.05, y1 - y0 + 0.05, 0.07), color=scaled(TIMBER, 0.9), surface=WOOD, chamfer=0.012)
    for wall in walls:
        posts = max(3, round(wall.length / 0.32))
        for i in range(posts + 1):
            u = min(max(wall.length * i / posts, 0.03), wall.length - 0.03)
            kit.beam(wall.at(u, z0, 0.012), wall.at(u, z1, 0.012), 0.050, scaled(TIMBER, 0.95))
        kit.beam(wall.at(0, z1 - 0.03, 0.014), wall.at(wall.length, z1 - 0.03, 0.014), 0.055, scaled(TIMBER, 0.95))
        for i in (0, posts - 1):
            a, b = wall.length * i / posts, wall.length * (i + 1) / posts
            low, high = (a, b) if i else (b, a)
            kit.beam(wall.at(low, z0 + 0.04, 0.010), wall.at(high, z1 - 0.05, 0.010), 0.038, scaled(TIMBER, 0.95))
        for i in range(1, posts - 1):
            p.window(kit, wall, wall.length * (i + 0.5) / posts, (z0 + z1) / 2 + 0.01, 0.13, 0.20, shutters=False)


def house_crusader(low=False, tall=False):
    """Stone burgess house: tiled upper floor, lean-to and an outside stair. The tall one has a jettied timber storey."""
    kit = _kit("house_tall" if tall else "house", "crusader", low, 61)
    walls = p.shell(kit, -0.72, -0.20, 0.50, 0.72, 0, 1.12)
    p.back_windows(kit, walls, 0.74)
    if tall:
        _jetty(kit, -0.78, -0.30, 0.56, 0.78, 1.12, 1.66)
    kit.string_course(walls[0], 0.60, reach=0.03, height=0.04)
    kit.string_course(walls[1], 0.60, reach=0.03, height=0.04)
    if tall:
        p.gable(kit, -0.78, -0.30, 0.56, 0.78, 1.66, 0.52, finish="plaster")
    else:
        p.gable(kit, -0.72, -0.20, 0.50, 0.72, 1.12, 0.50)
    p.door(kit, walls[0], 0.98, 0.24, 0.50)
    for u in (0.22, 0.62):
        p.window(kit, walls[0], u, 0.78)
    p.window(kit, walls[0], 0.98, 0.78)
    for u in (0.28, 0.64):
        p.window(kit, walls[1], u, 0.78)
    side = p.shell(kit, 0.50, -0.02, 0.88, 0.66, 0, 0.60)
    kit.tiles((0.95, -0.08, 0.58), (0.95, 0.72, 0.58), (0.50, -0.08, 0.86), (0.50, 0.72, 0.86), TILE)
    p.door(kit, side[1], 0.34, 0.24, 0.42, arched=False)
    p.awning(kit, walls[0], 0.06, 0.70, 0.58, reach=0.34)
    kit.block((-0.36, -0.42, 0.15), (0.50, 0.16, 0.30), color=scaled(TIMBER, 1.5), surface=WOOD)
    for i, color in enumerate((0xB9472F, 0xC98A2E, 0x6E8B3D)):
        p.basket(kit, -0.52 + i * 0.16, -0.42, 0.30, linear(color), 0.065)
    p.chimney(kit, -0.48, 0.48, 1.7 if tall else 1.2, 2.34 if tall else 1.80)
    p.logs(kit, -0.80, 0.30, 0.55, 3, 0.036)
    p.barrel(kit, 0.62, -0.18)
    p.jar(kit, 0.80, -0.20)
    kit.cloth((0.42, -0.20, 1.08), (1, 0, 0), (0, -1, 0), 0.16, 0.34)
    p.fence(kit, [(-0.88, -0.30), (-0.88, -0.78), (-0.30, -0.78)])
    _garden(kit, -0.80, -0.72, -0.38, -0.52)
    return kit


def _garden(kit, x0, y0, x1, y1):
    kit.block(((x0 + x1) / 2, (y0 + y1) / 2, 0.012), (x1 - x0, y1 - y0, 0.03), color=linear(0x5B4430))
    for i in range(4):
        for j in range(2):
            x, y = x0 + (i + 0.5) * (x1 - x0) / 4, y0 + (j + 0.5) * (y1 - y0) / 2
            p.lathe(kit, x, y, 0.02, [(0.03, 0), (0.045, 0.03), (0.02, 0.06)], linear(0x5E7A35), 3, sides=5)


def house_ayyubid(low=False, tall=False):
    """Courtyard house: two flat-roofed volumes, a lattice bay and a shaded terrace. The tall one stacks a third above them."""
    kit = _kit("house_tall" if tall else "house", "ayyubid", low, 62)
    ground = p.shell(kit, -0.80, -0.22, 0.78, 0.78, 0, 0.74, "plaster")
    p.flat_roof(kit, -0.80, -0.22, 0.78, 0.78, 0.74)
    upper = p.shell(kit, -0.80, 0.02, 0.08, 0.78, 0.74, 1.42, "plaster", footing=0)
    p.back_windows(kit, upper, 1.02, shutters=False)
    p.flat_roof(kit, -0.80, 0.02, 0.08, 0.78, 1.42, color=0xD9C8A2)
    p.door(kit, ground[0], 0.98, 0.26, 0.52, pointed=True, dark=kit.style["dark"], color=p.TURQUOISE)
    for u in (0.22, 0.55):
        p.window(kit, ground[0], u, 0.34, 0.13, 0.20, shutters=False)
    p.window(kit, ground[1], 0.35, 0.34, shutters=False)
    p.window(kit, ground[1], 0.70, 0.34, shutters=False)
    p.lattice_bay(kit, upper[0], 0.44, 0.92)
    p.window(kit, upper[1], 0.40, 1.02, 0.16, 0.22, color=p.TURQUOISE)
    if tall:
        top = p.shell(kit, -0.80, 0.24, -0.16, 0.78, 1.42, 1.96, "plaster", color=0xE2D3B0, footing=0)
        p.flat_roof(kit, -0.80, 0.24, -0.16, 0.78, 1.96)
        p.lattice_bay(kit, top[0], 0.32, 1.54, width=0.30, height=0.28, reach=0.11)
        p.window(kit, top[1], 0.28, 1.62, 0.13, 0.20, color=p.TURQUOISE)
        kit.dome(-0.48, 0.52, 0.19, 1.98, PLASTER, ribs=8)
        side = p.shell(kit, 0.30, 0.34, 0.78, 0.78, 0.74, 1.24, "plaster", footing=0)
        p.flat_roof(kit, 0.30, 0.34, 0.78, 0.78, 1.24, color=0xD9C8A2)
        p.window(kit, side[0], 0.24, 0.94, 0.13, 0.20, color=p.TURQUOISE)
        p.window(kit, side[1], 0.22, 0.94, 0.13, 0.20, shutters=False)
    else:
        kit.dome(-0.50, 0.50, 0.20, 1.44, PLASTER, ribs=8)
    p.awning(kit, upper[1], 0.06, 0.70, 1.30, reach=0.44, drop=0.13, ground=0.76)
    p.side_stair(kit, -0.22, -0.78, -0.30, 0.44, count=5)
    p.awning(kit, ground[0], 0.72, 1.24, 0.66, reach=0.26, drop=0.10, posts=False, stripes=5)
    for x, y, z in ((0.66, 0.10, 0.76) if tall else (0.60, 0.62, 0.76), (0.66, -0.04, 0.76) if tall else (0.46, 0.66, 0.76), (0.62, -0.34, 0), (0.50, -0.40, 0)):
        p.jar(kit, x, y, z, r=0.055, h=0.19)
    p.crate(kit, 0.86, 0.10, size=0.15)
    p.sack(kit, 0.88, 0.32)
    _palm(kit, -0.66, -0.62)
    return kit


def _palm(kit, x, y, height=1.25):
    """Date palm: slim ringed trunk under a crown of arched fronds."""
    lean, rings = 0.10, 6
    for i in range(rings):
        a, b = i / rings, (i + 1) / rings
        p.log(kit, (x + lean * a * a, y, height * a), (x + lean * b * b, y, height * b), 0.042 - 0.010 * a, linear(0x7D6445))
    top = (x + lean, y, height)
    for i in range(9):
        angle = i / 9 * math.tau + 0.2
        c, s = math.cos(angle), math.sin(angle)
        spine = [(0.0, 0.0), (0.13, 0.09), (0.26, 0.05), (0.36, -0.09)]
        widths = (0.02, 0.07, 0.06, 0.01)
        points = []
        for (r, h), w in zip(spine, widths):
            points += [(top[0] + c * r - s * w, top[1] + s * r + c * w, height + h - 0.02), (top[0] + c * r, top[1] + s * r, height + h + 0.015), (top[0] + c * r + s * w, top[1] + s * r - c * w, height + h - 0.02)]
        green = scaled(linear(0x5F7A35), kit.placement.uniform(0.8, 1.2))
        colors = [scaled(green, k) for k in (0.8, 1.15, 0.8)] * 4
        faces = [f for j in range(3) for f in ((3 * j, 3 * j + 1, 3 * j + 4, 3 * j + 3), (3 * j + 1, 3 * j + 2, 3 * j + 5, 3 * j + 4))]
        kit.add(points, faces, colors, 3)


def granary_crusader(low=False):
    """Timber grain barn on staddle stones under a deep roof."""
    kit = _kit("granary", "crusader", low, 63)
    for x in (-0.60, 0.0, 0.60):
        for y in (-0.38, 0.12, 0.62):
            p.lathe(kit, x, y, 0, [(0.075, 0), (0.05, 0.13), (0.10, 0.14), (0.10, 0.18)], scaled(kit.stone, 0.95), sides=8)
    kit.block((0, 0.12, 0.215), (1.52, 1.26, 0.07), color=scaled(TIMBER, 0.95), surface=WOOD)
    walls = []
    for a, b in edges(p.rect(-0.72, -0.46, 0.72, 0.70)):
        wall = Plane(a, b, 0.25, 0.98)
        kit.boards(wall, scaled(TIMBER, 1.35), 0.09)
        walls.append(wall)
    for x, y in p.rect(-0.72, -0.46, 0.72, 0.70):
        kit.beam((x, y, 0.24), (x, y, 1.0), 0.075, scaled(TIMBER, 0.8))
    for wall in walls[:2]:
        for z in (0.29, 0.94):
            p.bar(kit, wall, wall.length / 2, z, wall.length, 0.055, 0.035, scaled(TIMBER, 0.8))
    p.gable(kit, -0.72, -0.46, 0.72, 0.70, 0.98, 0.62, over=0.13, finish="wood", color=0x6F5B44)
    kit.block((0, -0.50, 1.16), (0.44, 0.40, 0.42), color=scaled(TIMBER, 1.3), surface=WOOD)
    p.gable(kit, -0.22, -0.70, 0.22, 0.0, 1.36, 0.20, axis="y", over=0.05, ends=(True, False), finish="wood", color=0x6F5B44)
    if not low:
        face = Plane((-0.22, -0.70), (0.22, -0.70), 0.95, 1.37)
        p.patch(kit, face, 0.11, 0.33, 1.02, 1.30, 0.012, VOID)
    kit.beam((0, -0.66, 1.42), (0, -0.92, 1.42), 0.045)
    kit.beam((0, -0.89, 1.42), (0, -0.89, 0.72), 0.014, p.SACKING)
    p.sack(kit, 0, -0.89, 0.56, 0.075)
    p.door(kit, walls[0], 0.36, 0.30, 0.50, arched=False)
    p.steps(kit, -0.54, -0.18, -0.50, 3, 0.08, 0.10)
    for x, y in ((0.30, -0.66), (0.47, -0.62), (0.40, -0.78), (0.62, -0.70)):
        p.sack(kit, x, y, open_=scaled(p.STRAW, 1.05) if x == 0.40 else None)
    p.sack(kit, 0.38, -0.66, 0.15)
    p.barrel(kit, 0.86, -0.36)
    kit.cloth((0.46, -0.505, 0.90), (1, 0, 0), (0, -1, 0), 0.24, 0.46, cross)
    return kit


def granary_ayyubid(low=False):
    """Beehive silos of banded mud plaster on a common plinth."""
    kit = _kit("granary", "ayyubid", low, 64)
    p.shell(kit, -0.86, -0.36, 0.86, 0.86, 0, 0.20, course=0.10)
    kit.floor(-0.86, -0.36, 0.86, 0.86, 0.205)
    for x, y, r, h in ((-0.42, 0.42, 0.40, 1.42), (0.42, 0.44, 0.40, 1.52), (0.0, 0.02, 0.33, 1.12)):
        _silo(kit, x, y, r, h)
    p.steps(kit, 0.42, 0.78, -0.36, 2, 0.10, 0.11)
    kit.beam((-0.20, -0.42, 0.2), (-0.12, -0.24, 0.98), 0.026)
    kit.beam((-0.04, -0.44, 0.2), (0.04, -0.26, 0.98), 0.026)
    for i in range(6):
        t = (i + 0.5) / 6
        kit.beam((-0.20 + 0.08 * t, -0.42 + 0.18 * t, 0.2 + 0.78 * t), (-0.04 + 0.08 * t, -0.44 + 0.18 * t, 0.2 + 0.78 * t), 0.020)
    back = Plane((-0.84, -0.36), (-0.30, -0.36), 0, 0.90)
    p.awning(kit, back, 0.0, 0.54, 0.86, reach=0.34, drop=0.12)
    for u in (0.04, 0.50):
        kit.beam((-0.84 + u, -0.35, 0.2), (-0.84 + u, -0.35, 0.86), 0.034)
    for i, (x, y) in enumerate(((-0.72, -0.52), (-0.56, -0.50), (-0.64, -0.64), (0.62, -0.72), (0.78, -0.62))):
        p.sack(kit, x, y, open_=scaled(p.STRAW, 1.05) if i % 2 == 0 else None)
    p.jar(kit, 0.74, -0.24, 0.2)
    p.jar(kit, 0.60, -0.26, 0.2, r=0.055)
    kit.flag(0.42, 0.44, 1.70, height=0.42, width=0.32, drop=0.18)
    return kit


def _silo(kit, x, y, r, h):
    profile = [(1.0, 0), (1.03, 0.18), (1.0, 0.40), (0.88, 0.62), (0.66, 0.80), (0.38, 0.92), (0.16, 0.98)]
    base = linear(0xCDB48A)
    p.lathe(kit, x, y, 0.2, [(r * a, h * b) for a, b in profile], [scaled(base, k) for k in (0.78, 0.95, 1.0, 1.02, 1.05, 1.05, 1.0)], sides=16)
    if not kit.low:
        for k in range(1, 7):
            t = k / 8
            i = next(i for i in range(len(profile) - 1) if profile[i + 1][1] >= t)
            (r0, h0), (r1, h1) = profile[i], profile[i + 1]
            radius = r * (r0 + (r1 - r0) * (t - h0) / (h1 - h0))
            p.lathe(kit, x, y, 0.2 + h * t - 0.014, [(radius * 0.99, 0), (radius + 0.014, 0.008), (radius + 0.012, 0.022), (radius * 0.97, 0.032)], scaled(linear(0xA98C62), 0.95), sides=16)
    top = 0.2 + h
    p.lathe(kit, x, y, top - 0.03, [(r * 0.20, 0), (r * 0.24, 0.05), (r * 0.10, 0.09)], scaled(TIMBER, 1.2), WOOD, sides=8)
    front = y - r * 1.02
    kit.block((x, front, 0.40), (0.20, 0.07, 0.26), color=scaled(TIMBER, 1.2), surface=WOOD)


def storehouse_crusader(low=False, large=False):
    """Long stone warehouse with a wagon door. The large one has a loft above and a crane to fill it."""
    kit = _kit("storehouse_large" if large else "storehouse", "crusader", low, 65)
    head = 1.46 if large else 0.92
    walls = p.shell(kit, -0.86, -0.18, 0.62, 0.80, 0, head)
    p.back_windows(kit, walls, 0.60, 0.11, 0.14, shutters=False)
    p.gable(kit, -0.86, -0.18, 0.62, 0.80, head, 0.52, color=0x7D4A36)
    if large:
        p.back_windows(kit, walls, 1.14, 0.11, 0.14, shutters=False)
        kit.string_course(walls[0], 0.94, reach=0.03, height=0.04)
        kit.string_course(walls[1], 0.94, reach=0.03, height=0.04)
        for u in (0.16, 1.22):
            p.window(kit, walls[0], u, 1.12, 0.12, 0.18)
        p.window(kit, walls[1], 0.49, 1.12, 0.13, 0.20)
        loft = walls[0]
        p.patch(kit, loft, 0.52, 0.86, 1.00, 1.34, 0.020, scaled(TIMBER, 0.45))
        p.bar(kit, loft, 0.69, 0.98, 0.44, 0.045, 0.10)
        p.bar(kit, loft, 0.69, 1.36, 0.42, 0.045, 0.05)
        kit.beam((-0.17, -0.10, 1.52), (-0.17, -0.62, 1.52), 0.055, scaled(TIMBER, 1.2))
        kit.beam((-0.17, -0.18, 1.26), (-0.17, -0.46, 1.50), 0.040, scaled(TIMBER, 1.1))
        kit.beam((-0.17, -0.58, 1.50), (-0.17, -0.58, 1.02), 0.014, linear(0x8B7650))
        p.crate(kit, -0.17, -0.58, 0.86, 0.17, yaw=0.4)
    for u in (0.02, 0.98, 1.46):
        kit.block((-0.86 + u, -0.21, 0.36), (0.12, 0.12, 0.72), taper=0.012)
    p.door(kit, walls[0], 0.50, 0.50, 0.70)
    p.door(kit, walls[0], 1.22, 0.24, 0.50, arched=False)
    p.door(kit, walls[1], 0.49, 0.42, 0.62)
    for u in (0.24, 0.74):
        p.window(kit, walls[1], u, 0.72, 0.10, 0.12, shutters=False)
    p.awning(kit, walls[0], 0.86, 1.46, 0.80, reach=0.42)
    for x, y, z, s in ((0.10, -0.42, 0, 0.19), (0.31, -0.40, 0, 0.17), (0.20, -0.42, 0.19, 0.16), (0.76, 0.62, 0, 0.2), (0.75, 0.40, 0, 0.17)):
        p.crate(kit, x, y, z, s, yaw=x * 0.7)
    for x, y in ((-0.76, -0.42), (-0.60, -0.48), (0.55, -0.34)):
        p.barrel(kit, x, y)
    p.barrel(kit, -0.68, -0.60)
    p.logs(kit, 0.62, -0.72, 0.6, 3, 0.05, axis="x")
    _stone_pile(kit, -0.18, -0.74)
    kit.flag(-0.86, 0.31, head + 0.50, height=0.46, width=0.36, drop=0.20)
    return kit


def _stone_pile(kit, x, y):
    for i, (dx, dy, dz) in enumerate(((0, 0, 0), (0.17, 0.01, 0), (-0.16, 0.02, 0), (0.08, 0.12, 0), (-0.08, 0.12, 0), (0.05, 0.05, 0.10), (-0.10, 0.06, 0.10))):
        kit.block((x + dx, y + dy, dz + 0.05), (0.155, 0.11, 0.10), yaw=0.1 * (i % 3 - 1), spread=0.10)


def storehouse_ayyubid(low=False, large=False):
    """Khan: vaulted bays opening on an arcade. The large one has rooms for merchants above."""
    kit = _kit("storehouse_large" if large else "storehouse", "ayyubid", low, 66)
    dark = kit.style["dark"]
    walls = p.shell(kit, -0.86, -0.08, 0.86, 0.82, 0, 0.80, course=0.14)
    p.back_windows(kit, walls, 0.50, 0.11, 0.14, shutters=False)
    front = walls[0]
    for i in range(3):
        u = front.length * (i + 0.5) / 3
        arch = Arch(u, 0.36, 0, 0.62)
        if not low:
            count = 10
            for k in range(count):
                u0, u1 = u - 0.18 + k * 0.036, u - 0.18 + (k + 1) * 0.036
                p.patch(kit, front, u0, u1, 0, min(arch.height(u0), arch.height(u1)) + 0.01, 0.018, VOID if i != 1 else scaled(TIMBER, kit.random.uniform(1, 1.4)))
        kit.arch_ring(front, arch, width=0.06, proud=0.032, dark=dark, count=5)
        x = -0.86 + u
        if not large:
            _vault(kit, x, -0.08, 0.82, 0.27, 0.86)
    kit.block((0, -0.08, 0.84), (1.80, 0.10, 0.10))
    kit.block((0, 0.82, 0.84), (1.80, 0.10, 0.10))
    for x in (-0.86, 0.86):
        kit.block((x, 0.37, 0.84), (0.10, 1.0, 0.10))
    if large:
        kit.floor(-0.88, -0.10, 0.88, 0.84, 0.885, color=scaled(linear(PLASTER), 0.90))
        upper = p.shell(kit, -0.82, 0.10, 0.82, 0.80, 0.86, 1.42, "plaster", footing=0)
        p.back_windows(kit, upper, 1.08, 0.11, 0.16, shutters=False)
        p.flat_roof(kit, -0.82, 0.10, 0.82, 0.80, 1.42)
        for i in range(4):
            p.window(kit, upper[0], upper[0].length * (i + 0.5) / 4, 1.04, 0.15, 0.24, color=p.TURQUOISE)
        for x in (-0.42, 0.42):
            kit.dome(x, 0.46, 0.23, 1.44, PLASTER, ribs=8)
        p.lattice_bay(kit, upper[1], 0.35, 0.96, width=0.32, height=0.30)
    p.awning(kit, front, 0.06, 0.56, 0.74, reach=0.36, stripes=5)
    p.awning(kit, front, 1.17, 1.66, 0.74, reach=0.36, stripes=5)
    for x, y, z, s in ((-0.70, -0.30, 0, 0.17), (-0.52, -0.28, 0, 0.15), (-0.62, -0.29, 0.17, 0.14), (0.44, -0.62, 0, 0.18)):
        p.crate(kit, x, y, z, s, yaw=x)
    for x, y in ((0.50, -0.30), (0.66, -0.28), (0.60, -0.42)):
        p.sack(kit, x, y, color=scaled(p.SACKING, 0.9))
    for x, y in ((0.20, -0.56), (0.06, -0.64), (0.14, -0.74)):
        p.jar(kit, x, y, r=0.06, h=0.24)
    p.logs(kit, -0.58, -0.74, 0.55, 3, 0.045, axis="x")
    _stone_pile(kit, -0.18, -0.44)
    kit.flag(-0.84, 0.80, 1.46 if large else 0.86, height=0.72, width=0.36, drop=0.20)
    return kit


def _vault(kit, x, y0, y1, r, z, color=PLASTER):
    """Barrel vault running along Y, closed at the front."""
    n, base = (6 if kit.low else 18), linear(color)
    curve = [(x + math.cos(math.pi * i / n) * r, z + math.sin(math.pi * i / n) * r * 0.72) for i in range(n + 1)]
    lengths = 1 if kit.low else 12
    points, colors = [], []
    for j in range(lengths + 1):
        for cx, cz in curve:
            points.append((cx, y0 + (y1 - y0) * j / lengths, cz))
            colors.append(scaled(base, 0.94 + kit.random.uniform(-0.04, 0.06)))
    m = n + 1
    kit.add(points, [(j * m + i, (j + 1) * m + i, (j + 1) * m + i + 1, j * m + i + 1) for j in range(lengths) for i in range(n)], colors, smooth=True)
    kit.add([(cx, y0 - 0.002, cz) for cx, cz in curve], [tuple(range(m))], scaled(kit.warm, 0.95))
    kit.add([(cx, y1 + 0.002, cz) for cx, cz in curve], [tuple(reversed(range(m)))], scaled(kit.warm, 0.95))


def _stall(kit, x, y, width, depth, goods, team=True, height=0.62):
    """Counter under a striped cloth, serving toward -Y."""
    top = 0.26
    kit.block((x, y, top / 2), (width, depth, top), color=scaled(TIMBER, 1.35), surface=WOOD)
    back = Plane((x - width / 2, y + depth / 2 + 0.05), (x + width / 2, y + depth / 2 + 0.05), 0, height + 0.12)
    p.awning(kit, back, -0.03, width + 0.03, height + 0.12, reach=depth * 0.80, drop=0.10, stripes=5, team=team, posts=False)
    for u in (-0.03, width + 0.03):
        kit.beam((x - width / 2 + u, y + depth / 2 + 0.04, 0), (x - width / 2 + u, y + depth / 2 + 0.04, height + 0.12), 0.034)
    for i, color in enumerate(goods):
        p.basket(kit, x - width / 2 + (i + 0.5) * width / len(goods), y - depth * 0.22, top, linear(color), min(0.07, width / len(goods) * 0.46))


FRUIT = (0xB9472F, 0xC98A2E, 0x6E8B3D, 0xD0B040)
SPICE = (0xB5532A, 0xC9A23A, 0x7A3B2A, 0x8C9A4A)


def market_crusader(low=False):
    """Market cross on steps among stalls."""
    kit = _kit("market", "crusader", low, 67)
    for r, z in ((0.36, 0.0), (0.27, 0.08), (0.18, 0.16)):
        p.lathe(kit, 0, 0.02, z, [(r, 0), (r, 0.08)], scaled(kit.stone, 1.0), sides=8, smooth=False)
    kit.beam((0, 0.02, 0.24), (0, 0.02, 1.16), 0.085, scaled(kit.stone, 1.05), 0)
    kit.block((0, 0.02, 1.18), (0.16, 0.16, 0.07))
    kit.block((0, 0.02, 1.34), (0.055, 0.055, 0.28), color=scaled(kit.stone, 1.1))
    kit.block((0, 0.02, 1.38), (0.22, 0.055, 0.055), color=scaled(kit.stone, 1.1))
    _stall(kit, -0.52, 0.56, 0.56, 0.24, FRUIT)
    _stall(kit, 0.50, 0.58, 0.58, 0.24, SPICE)
    _stall(kit, -0.54, -0.42, 0.50, 0.24, FRUIT[1:])
    _stall(kit, 0.56, -0.40, 0.54, 0.24, (0x8A6B4A, 0xD8C49A, 0x9C4A34))
    for x, y in ((-0.10, 0.74), (0.04, 0.82), (0.92, -0.10)):
        p.barrel(kit, x, y)
    p.crate(kit, -0.18, -0.62, size=0.17, yaw=0.3)
    p.crate(kit, 0.14, -0.72, size=0.15, yaw=0.9)
    p.sack(kit, -0.90, -0.10)
    p.sack(kit, -0.90, 0.10, open_=scaled(p.STRAW, 1.0))
    return kit


def market_ayyubid(low=False):
    """Suq: a domed fountain kiosk with stalls and carpets around it."""
    kit = _kit("market", "ayyubid", low, 68)
    dark = kit.style["dark"]
    for x, y in p.rect(-0.26, -0.20, 0.26, 0.32):
        kit.block((x, y, 0.36), (0.10, 0.10, 0.72))
    kit.block((0, 0.06, 0.05), (0.78, 0.78, 0.10))
    p.lathe(kit, 0, 0.06, 0.10, [(0.17, 0), (0.18, 0.12), (0.15, 0.125), (0.14, 0.10)], [scaled(kit.warm, 1.1)] * 3 + [linear(0x4F8C93)], sides=8, smooth=False)
    for a, b in edges(p.rect(-0.31, -0.25, 0.31, 0.37)):
        wall = Plane(a, b, 0.52, 0.80)
        kit.masonry(wall, course=0.07, brick=0.16, dark=dark)
    kit.block((0, 0.06, 0.82), (0.72, 0.72, 0.05))
    kit.dome(0, 0.06, 0.30, 0.84, 0x4E8E8C, ribs=12, rise=1.1, finial=True)
    _stall(kit, -0.62, 0.60, 0.52, 0.24, SPICE)
    _stall(kit, 0.62, 0.60, 0.52, 0.24, FRUIT)
    _stall(kit, -0.62, -0.40, 0.52, 0.24, SPICE[::-1])
    _stall(kit, 0.62, -0.42, 0.52, 0.24, FRUIT[::-1])
    for x, y, w, color in ((-0.10, -0.66, 0.24, 0x8E2F2A), (0.16, -0.68, 0.20, 0x2F5A66)):
        _carpet(kit, x, y, w, 0.40, linear(color))
    for x, y in ((-0.06, 0.70), (0.08, 0.78), (-0.92, 0.08), (0.92, 0.10)):
        p.jar(kit, x, y, r=0.062, h=0.24)
    p.sack(kit, 0.90, -0.10, open_=linear(0xC9A23A))
    return kit


def _carpet(kit, x, y, w, d, color):
    kit.add([(x - w / 2, y - d / 2, 0.015), (x + w / 2, y - d / 2, 0.015), (x + w / 2, y + d / 2, 0.015), (x - w / 2, y + d / 2, 0.015)], [(0, 1, 2, 3)], color, 3)
    if kit.low:
        return
    for k, c in ((0.84, CREAM), (0.76, color), (0.40, linear(0xC9963A)), (0.30, scaled(color, 0.7))):
        a, b = w / 2 * k, d / 2 * (1 - (1 - k) * w / d)
        z = 0.016 + (1 - k) * 0.004
        kit.add([(x - a, y - b, z), (x + a, y - b, z), (x + a, y + b, z), (x - a, y + b, z)], [(0, 1, 2, 3)], c, 3)


def mosque_crusader(low=False):
    """Romanesque chapel; keeps the file name the game uses for the shrine."""
    kit = _kit("mosque", "crusader", low, 69)
    nave = p.shell(kit, -0.44, -0.66, 0.44, 0.62, 0, 1.16)
    p.gable(kit, -0.44, -0.66, 0.44, 0.62, 1.16, 0.46, axis="y")
    for side in (-1, 1):
        x0, x1 = sorted((side * 0.44, side * 0.78))
        aisle = p.shell(kit, x0, -0.46, x1, 0.50, 0, 0.62)
        outer, inner = side * 0.85, side * 0.44
        a, b = ((outer, -0.52, 0.60), (outer, 0.56, 0.60))
        c, d = ((inner, -0.52, 0.90), (inner, 0.56, 0.90))
        kit.tiles(*((a, b, c, d) if side > 0 else (b, a, d, c)), TILE)
        for y, front in ((-0.46, True), (0.50, False)):
            end = [(side * 0.78, y, 0.61), (side * 0.44, y, 0.61), (side * 0.44, y, 0.88), (side * 0.78, y, 0.63)]
            kit.add(end, [(3, 2, 1, 0) if (side > 0) == front else (0, 1, 2, 3)], scaled(kit.stone, 0.95))
        wall = aisle[1 if side > 0 else 3]
        for u in (0.16, 0.48, 0.80):
            kit.block((side * 0.80, -0.46 + u, 0.24), (0.09, 0.09, 0.48), taper=0.010)
        for u in (0.32, 0.64):
            kit.loop(wall, u, 0.38, width=0.07, tall=0.24)
        for u in (0.3, 0.64, 0.98):
            kit.loop(nave[1 if side > 0 else 3], u, 1.02, width=0.06, tall=0.15)
    apse = Drum(0, 0.62, 0.32, 0.32, 0, 0.88, segments=14)
    kit.masonry(apse, course=0.13, brick=0.2)
    kit.cone_roof(0, 0.62, 0.37, 0.87, 0.30, TILE, sides=14)
    p.door(kit, nave[0], 0.44, 0.30, 0.60, color=linear(0x6E3426))
    _rose(kit, nave[0], 0.44, 0.92, 0.14)
    for x in (-0.13, 0.13):
        kit.block((x, -0.60, 1.74), (0.08, 0.14, 0.34))
    kit.block((0, -0.60, 1.60), (0.36, 0.18, 0.12))
    kit.block((0, -0.60, 1.93), (0.38, 0.18, 0.06))
    kit.tiles((-0.20, -0.71, 1.95), (-0.20, -0.49, 1.95), (0, -0.71, 2.08), (0, -0.49, 2.08), TILE)
    kit.tiles((0.20, -0.71, 1.95), (0.20, -0.49, 1.95), (0, -0.71, 2.08), (0, -0.49, 2.08), TILE)
    p.lathe(kit, 0, -0.60, 1.69, [(0.075, 0), (0.05, 0.10), (0.02, 0.15)], scaled(GOLD, 0.75), METAL, sides=8)
    kit.block((0, -0.60, 2.22), (0.035, 0.035, 0.30), color=GOLD, surface=METAL)
    kit.block((0, -0.60, 2.27), (0.17, 0.035, 0.035), color=GOLD, surface=METAL)
    for x in (-0.33, 0.33):
        kit.cloth((x, -0.66, 0.98), (1, 0, 0), (0, -1, 0), 0.15, 0.56, cross)
    p.steps(kit, -0.26, 0.26, -0.66, 2, 0.05, 0.10)
    return kit


def _rose(kit, wall, u, z, r):
    """Wheel window."""
    n = 10 if kit.low else 20
    ring = [(math.cos(i / n * math.tau), math.sin(i / n * math.tau)) for i in range(n)]
    for i in range(n):
        (c0, s0), (c1, s1) = ring[i], ring[(i + 1) % n]
        points = [wall.at(u + c * k * r, z + s * k * r, d) for k, d in ((1.25, 0.03), (0.98, 0.03)) for c, s in ((c0, s0), (c1, s1))]
        kit.add(points, [(0, 1, 3, 2)], scaled(kit.stone, 1.08))
    kit.add([wall.at(u + c * r, z + s * r, 0.018) for c, s in ring], [tuple(range(n))], linear(0x2A3340))
    if kit.low:
        return
    for i in range(8):
        a = i / 8 * math.tau
        c, s = math.cos(a), math.sin(a)
        w = 0.010
        kit.add([wall.at(u - s * w, z + c * w, 0.026), wall.at(u + s * w, z - c * w, 0.026), wall.at(u + c * r + s * w, z + s * r - c * w, 0.026), wall.at(u + c * r - s * w, z + s * r + c * w, 0.026)], [(0, 1, 2, 3)], scaled(kit.stone, 1.05))


def mosque_ayyubid(low=False):
    """Prayer hall under a ribbed dome with a square, tapering minaret."""
    kit = _kit("mosque", "ayyubid", low, 70)
    dark = kit.style["dark"]
    hall = p.shell(kit, -0.80, -0.30, 0.52, 0.82, 0, 0.86, course=0.14)
    p.back_windows(kit, hall, 0.38, 0.12, 0.24, shutters=False)
    for a, b in edges(p.rect(-0.80, -0.30, 0.52, 0.82)):
        kit.crenellate(a, b, 0.86, depth=0.07, base=0.05, height=0.12, pitch=0.19)
    kit.floor(-0.80, -0.30, 0.52, 0.82, 0.872, color=scaled(linear(PLASTER), 0.95))
    x, y = -0.14, 0.28
    for a, b in edges(p.rect(x - 0.42, y - 0.42, x + 0.42, y + 0.42)):
        kit.masonry(Plane(a, b, 0.86, 1.08), course=0.11, brick=0.2)
    kit.block((x, y, 1.10), (0.90, 0.90, 0.05))
    drum = Drum(x, y, 0.38, 0.38, 1.12, 1.30, segments=16)
    kit.masonry(drum, course=0.09, brick=0.16)
    for i in range(10):
        kit.loop(drum, (i + 0.5) / 10 * drum.length, 1.21, width=0.06, tall=0.10)
    kit.dome(x, y, 0.39, 1.31, 0x4E8E8C, ribs=16, rise=1.12, finial=True)
    porch = p.shell(kit, -0.38, -0.56, 0.10, -0.28, 0, 1.06, course=0.10, brick=0.22, dark=dark)
    p.door(kit, porch[0], 0.24, 0.26, 0.66, pointed=True, dark=dark, color=linear(0x4B3A2A))
    kit.crenellate((-0.38, -0.54), (0.10, -0.54), 1.06, depth=0.07, base=0.05, height=0.12, pitch=0.16)
    kit.floor(-0.38, -0.56, 0.10, -0.28, 1.07)
    for u in (0.3, 0.6, 0.9):
        p.window(kit, hall[1], u, 0.38, 0.12, 0.24, shutters=False)
    _minaret(kit, 0.70, -0.34)
    for px in (-0.60, 0.33):
        kit.cloth((px, -0.30, 0.82), (1, 0, 0), (0, -1, 0), 0.17, 0.40, roundel)
    p.steps(kit, -0.36, 0.08, -0.56, 2, 0.05, 0.09)
    p.lathe(kit, -0.62, -0.66, 0, [(0.17, 0), (0.18, 0.13), (0.15, 0.135), (0.14, 0.11)], [scaled(kit.warm, 1.05)] * 3 + [linear(0x4F8C93)], sides=8, smooth=False)
    return kit


def _minaret(kit, x, y):
    dark = kit.style["dark"]
    for half, z0, z1, striped in ((0.17, 0, 1.72, None), (0.13, 1.78, 2.36, dark)):
        for a, b in edges(p.rect(x - half, y - half, x + half, y + half)):
            wall = Plane(a, b, z0, z1)
            kit.masonry(wall, course=0.11, brick=0.17, dark=striped)
            kit.loop(wall, wall.length / 2, (z0 + z1) / 2 + 0.2, width=0.05, tall=0.18)
        kit.block((x, y, z1 + 0.025), (half * 2 + 0.16, half * 2 + 0.16, 0.05))
        kit.detail += 1
        for i in range(8):
            a = i / 8 * math.tau
            kit.block((x + math.cos(a) * (half + 0.055), y + math.sin(a) * (half + 0.055), z1 + 0.085), (0.045, 0.045, 0.08))
        kit.detail -= 1
    p.lathe(kit, x, y, 2.41, [(0.085, 0), (0.085, 0.22), (0.12, 0.23), (0.12, 0.26)], scaled(linear(PLASTER), 1.0), sides=8, smooth=False)
    kit.dome(x, y, 0.095, 2.67, 0x4E8E8C, ribs=8, rise=1.3, finial=True)


BUILDERS = {
    f"{kind}_{faction}": globals()[f"{kind}_{faction}"]
    for kind in ("house", "granary", "storehouse", "market", "mosque")
    for faction in STYLES
}
for faction in STYLES:
    BUILDERS[f"house_tall_{faction}"] = lambda low=False, piece=globals()[f"house_{faction}"]: piece(low, tall=True)
    BUILDERS[f"storehouse_large_{faction}"] = lambda low=False, piece=globals()[f"storehouse_{faction}"]: piece(low, large=True)
