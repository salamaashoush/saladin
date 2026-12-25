"""Shapes the landmarks share."""

import math

from mathutils import Vector

import scale
from kit import GOLD, METAL, TIMBER, VOID, WOOD, Arch, Drum, Kit, Plane, linear, scaled

from fort.parts import recess
from fort.style import PLASTER, STYLES, edges
from town import parts as p

IVORY = {"stone": 0xD3C7AC, "mortar": 0x91856A, "warm": 0xDCC59A, "merlon": "stepped", "dark": 0xB78462}
FIELD = {"stone": 0xB3A284, "mortar": 0x75674C, "warm": 0xC0A67A, "merlon": "stepped", "dark": 0x8A644C}
OLD_STONE = {"stone": 0xBDB19A, "mortar": 0x7B7058, "warm": 0xB99C72, "merlon": "capped", "dark": None}
BLUE = 0x2F6E86
GILT = 0xD9A53A
LEAD = 0x6F8288
WATER = linear(0x3C7F88)


def kit(name, style, low, seed):
    return Kit(name, style, low, seed=seed)


def ring(sides, r, turn=None, x=0.0, y=0.0):
    turn = math.pi / sides - math.pi / 2 if turn is None else turn
    return [(x + math.cos(turn + i * math.tau / sides) * r, y + math.sin(turn + i * math.tau / sides) * r) for i in range(sides)]


def poly_floor(k, corners, z, color):
    k.add([(x, y, z) for x, y in corners], [tuple(range(len(corners)))], color)


def gilt_dome(k, x, y, r, z, color=GILT, rise=1.25, ribs=16, star=True):
    k.dome(x, y, r, z, color, ribs=ribs, rise=rise)
    top = z + 1.16 * r * rise
    size = r * 0.10
    p.lathe(k, x, y, top - 0.02, [(size, 0), (size * 1.3, size * 1.2), (size * 0.5, size * 2.2), (size * 0.8, size * 3.4), (size * 0.15, size * 6.5)], GOLD, METAL, sides=6)


def arcade(k, wall, count, z1, width, dark=None, fill=VOID, depth=0.10, columns=True):
    """Row of pointed arches with dark backs."""
    for i in range(count):
        u = wall.length * (i + 0.5) / count
        arch = Arch(u, width, wall.z0, z1)
        if not k.low:
            for j in range(10):
                a, b = u - width / 2 + width * j / 10, u - width / 2 + width * (j + 1) / 10
                p.patch(k, wall, a, b, wall.z0, min(arch.height(a), arch.height(b)) + 0.006, 0.016, fill)
        k.arch_ring(wall, arch, width=0.05, proud=0.034, dark=dark, count=4)


def cypress(k, x, y, metres=5.0, z=0.0):
    first = len(k.vertices)
    h = scale.drawn(metres) * k.man
    green = linear(0x3E5233)
    p.log(k, (x, y, z), (x, y, z + h * 0.2), h * 0.035)
    r = h * 0.13
    p.lathe(k, x, y, z + h * 0.10, [(r * 0.5, 0), (r, h * 0.16), (r * 0.95, h * 0.42), (r * 0.62, h * 0.68), (r * 0.10, h * 0.92)], [scaled(green, t) for t in (0.55, 0.85, 1.0, 1.12, 1.25)], 3, sides=7)
    k.stand_aside(first)


def olive(k, x, y, metres=3.2, z=0.0):
    first = len(k.vertices)
    h = scale.drawn(metres) * k.man
    p.log(k, (x, y, z), (x + 0.03, y, z + h * 0.45), h * 0.06, linear(0x77654C))
    for dx, dy, dz, r in ((0, 0, 0.62, 0.30), (0.20, 0.06, 0.52, 0.22), (-0.18, -0.05, 0.54, 0.23), (0.02, 0.18, 0.55, 0.2)):
        r *= h
        p.lathe(k, x + dx * h, y + dy * h, z + dz * h - r * 0.6, [(r * 0.4, 0), (r, r * 0.55), (r * 0.85, r * 1.1), (r * 0.2, r * 1.5)], [scaled(linear(0x7A8558), t) for t in (0.6, 0.92, 1.08, 1.2)], 3, sides=7)
    k.stand_aside(first)


def palm(k, x, y, metres=5.0):
    from town.civic import _palm

    _palm(k, x, y, scale.drawn(metres) * k.man)


def flat_house(k, x0, y0, x1, y1, h, color=PLASTER, finish="plaster", door=None, rim=0.09, dome=False, z=0.0, windows=2, beams=True):
    walls = p.shell(k, x0, y0, x1, y1, z, z + h, finish, color, footing=0.10 if z == 0 else 0)
    p.flat_roof(k, x0, y0, x1, y1, z + h, rim=rim, color=color, beams=beams, thick=0.06)
    for wall in walls:
        count, room = windows if wall.length > 0.5 else 1, scale.DOOR_WIDTH * k.man / 2 + 0.06
        for i in range(count):
            u = wall.length * (i + 0.5) / count
            if door is not None and wall is walls[door] and i == 0 and wall.length > room * 2 - 0.06:
                p.door(k, wall, max(u, room), pointed=True)
            elif door is not None and wall is walls[door] and u < room * 2 + 0.08:
                continue
            elif h > 0.42:
                p.window(k, wall, u, z + h * 0.52, 0.075, 0.12, shutters=False)
    if dome:
        r = min(x1 - x0, y1 - y0) * 0.36
        k.dome((x0 + x1) / 2, (y0 + y1) / 2, r, z + h + 0.03, color, ribs=8, rise=0.95)
    return walls
