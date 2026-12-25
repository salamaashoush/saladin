"""What shows above the ground of the work done under it: the hidden hatch of a
sally port, the shed over the mouth of a gallery, and the earth carried out."""

import math

import scale
from kit import CLOTH, IRON, METAL, TIMBER, VOID, WOOD, Kit, linear, scaled

from .style import STYLES

EARTH, TURF, HIDE = linear(0x7A5F40), linear(0x6C7F3E), linear(0x7C5B3C)
WIDE = scale.touch("door_width")
POST = 0.055


def heap(kit, x, y, reach, tall, color, clods, flat=1.0, sides=13):
    """Tipped earth: steep, uneven, with clods run down its foot."""
    steps = ((1.0, 0.0), (0.80, 0.30), (0.52, 0.72), (0.22, 0.95))
    points = []
    for r, z in steps:
        for i in range(sides):
            a, k = (i + 0.5 * z) / sides * math.tau, reach * r * kit.placement.uniform(0.86, 1.10)
            points.append((x + k * math.cos(a), y + k * math.sin(a) * flat, tall * z * (kit.placement.uniform(0.86, 1.12) if z else 1)))
    points.append((x, y, tall))
    last = (len(steps) - 1) * sides
    faces = [(j * sides + i, j * sides + (i + 1) % sides, (j + 1) * sides + (i + 1) % sides, (j + 1) * sides + i) for j in range(len(steps) - 1) for i in range(sides)]
    faces += [(last + i, last + (i + 1) % sides, last + sides) for i in range(sides)]
    kit.add(points, faces, color)
    for i in range(clods):
        a, r = kit.placement.uniform(0, math.tau), kit.placement.uniform(0.45, 1.04)
        size = kit.placement.uniform(0.035, 0.085)
        rest = max(0.0, tall * (1 - r) * 1.15)
        kit.detail = i % 3
        kit.block((x + reach * r * math.cos(a), y + reach * r * math.sin(a) * flat, rest + size * 0.25), (size, size * 0.8, size * 0.7), yaw=a * 3, color=scaled(color, kit.placement.uniform(0.75, 1.2)), chamfer=0.012)
    kit.detail = 0


def postern(faction, low):
    """A hatch let into a turfed bank, low enough to pass for a swell of the
    ground. It opens toward -Y, down a stair."""
    kit = Kit(f"postern_{faction}", STYLES[faction], low, seed=61)
    top = kit.height("postern")
    sides, steps = 18, ((0.50, 0.0), (0.42, 0.42), (0.29, 0.80), (0.13, 0.98))
    points = []
    for r, z in steps:
        for i in range(sides):
            a, k = (i + 0.5 * z) / sides * math.tau, r * kit.placement.uniform(0.92, 1.08)
            points.append((k * math.cos(a) * 1.02, 0.06 + k * math.sin(a) * 0.86, top * z * (kit.placement.uniform(0.86, 0.98) if z else 1)))
    last = (len(steps) - 1) * sides
    points.append((0, 0.06, top * 0.94))
    # The hatch lies along this slope, its foot in the grass and its head under the crown.
    half, foot, head = WIDE / 2 + 0.02, (-0.46, 0.035), (-0.02, top * 0.86)
    rise = (head[1] - foot[1]) / (head[0] - foot[0])
    points = [(x, y, max(0.0, min(z, foot[1] + (y - foot[0]) * rise - 0.05)) if y < 0.10 and abs(x) < half + 0.12 else z) for x, y, z in points]
    faces = [(j * sides + i, j * sides + (i + 1) % sides, (j + 1) * sides + (i + 1) % sides, (j + 1) * sides + i) for j in range(len(steps) - 1) for i in range(sides)]
    faces += [(last + i, last + (i + 1) % sides, last + sides) for i in range(sides)]
    kit.add(points, faces, TURF, smooth=True)
    long = math.hypot(head[0] - foot[0], head[1] - foot[1])
    along = ((head[0] - foot[0]) / long, (head[1] - foot[1]) / long)

    def slope(x, far, up):
        return (x, foot[0] + along[0] * far - along[1] * up, foot[1] + along[1] * far + along[0] * up)

    def slab(x0, x1, f0, f1, up, thick, color, surface):
        corners = [slope(x, f, u) for u in (up - thick, up) for x, f in ((x0, f0), (x1, f0), (x1, f1), (x0, f1))]
        kit.add(corners, [(4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)], color, surface)

    for side in (-1, 1):
        for i in range(4):
            f0, f1 = long * i / 4, long * (i + 1) / 4 - 0.008
            wide = 0.085 + 0.02 * (i % 2)
            slab(*sorted((side * half, side * (half + wide))), f0, f1, 0.05 + 0.006 * (i % 3), 0.14, kit.tone((side, i, 0)), 0)
    slab(-half - 0.09, half + 0.09, long, long + 0.09, 0.055, 0.14, kit.tone((0, 9, 0)), 0)
    planks = 4
    for i in range(planks):
        x0, x1 = (-half + 0.004 + (2 * half - 0.004) * (i + k) / planks for k in (0, 1))
        slab(x0, x1 - 0.006, 0.01, long - 0.01, 0.028 + 0.003 * (i % 2), 0.04, scaled(TIMBER, kit.placement.uniform(0.75, 1.1)), WOOD)
    for far in (0.24, 0.74):
        slab(-half + 0.01, half - 0.01, long * far - 0.017, long * far + 0.017, 0.042, 0.014, IRON, METAL)
    slab(-0.022, 0.022, long * 0.47, long * 0.53, 0.05, 0.02, IRON, METAL)
    for x, y, z in ((-0.36, -0.10, 0.12), (0.37, -0.02, 0.12), (-0.27, 0.20, 0.22), (0.22, 0.24, 0.24), (0.33, -0.28, 0.02), (-0.12, 0.18, 0.27)):
        for i in range(6 if low else 11):
            a = i * 2.4
            tuft = 0.05 + 0.04 * (i % 3)
            kit.beam((x + 0.3 * tuft * math.cos(a), y + 0.3 * tuft * math.sin(a), z - 0.04), (x + tuft * math.cos(a), y + tuft * math.sin(a), z + kit.placement.uniform(0.07, 0.14)), 0.012, scaled(TURF, kit.placement.uniform(0.9, 1.6)))
    return kit


def gallery(faction, low):
    """A shed on posts, roofed with wet hides, over a pit that goes in toward -Y."""
    kit = Kit(f"gallery_{faction}", STYLES[faction], low, seed=62)
    ridge, eave = kit.height("gallery"), kit.height("gallery") * 0.62
    wide, deep = 0.33, 0.46
    rim = [(-wide * 0.8, -deep), (wide * 0.8, -deep), (wide * 0.7, 0.28), (-wide * 0.7, 0.28)]
    kit.add([(x, y, 0.012) for x, y in rim], [(0, 1, 2, 3)], VOID)
    for (ax, ay), (bx, by) in zip(rim, rim[1:] + rim[:1]):
        kit.beam((ax, ay, 0.03), (bx, by, 0.03), 0.05)
    for y in (-deep, -deep / 6, 0.30):
        for side in (-1, 1):
            kit.beam((side * wide, y, 0), (side * wide, y, eave), POST)
            kit.beam((side * (wide + 0.05), y, eave - 0.02), (0, y, ridge - 0.02), POST * 0.8)
        kit.beam((-wide, y, eave), (wide, y, eave), POST * 0.8)
    for side in (-1, 1):
        kit.beam((side * wide, -deep - 0.02, eave), (side * wide, 0.32, eave), POST)
        cuts = 4
        for i in range(cuts):
            y0, y1 = (-deep - 0.03 + (deep + 0.37) * (i + k) / cuts for k in (0, 1.06))
            tint = scaled(HIDE, kit.placement.uniform(0.72, 1.22))
            low_z, out = eave - kit.placement.uniform(0.05, 0.11), wide + 0.09
            lift = 0.012 + 0.006 * (i % 2)
            near = [(side * out, y0, low_z), (side * out, y1, low_z + 0.02), (0, y1, ridge + lift), (0, y0, ridge + lift)]
            under = [(x * 0.97, y, z - 0.02) for x, y, z in near]
            ring = (0, 1, 2, 3) if side > 0 else (3, 2, 1, 0)
            kit.add(near + under, [ring, tuple(4 + n for n in reversed(ring)), (0, 4, 5, 1), (1, 5, 6, 2), (3, 7, 4, 0)], tint, CLOTH)
    kit.beam((0, -deep - 0.05, ridge + 0.02), (0, 0.36, ridge + 0.02), POST * 0.8)
    kit.beam((0.12, 0.22, 0.0), (0.12, -0.34, -0.10), 0.03)
    for i in range(3):
        kit.block((wide + 0.10, 0.12 - i * 0.02, 0.03 + i * 0.045), (0.06, 0.40, 0.04), color=scaled(TIMBER, 0.9 + 0.1 * i), surface=WOOD, yaw=0.08 * i, chamfer=0.006)
    return kit


def spoil(faction, low):
    kit = Kit(f"spoil_{faction}", STYLES[faction], low, seed=63)
    tall = kit.height("spoil")
    heap(kit, 0, 0, 0.42, tall, EARTH, 14 if low else 40)
    kit.block((0.30, -0.26, 0.09), (0.17, 0.17, 0.13), color=scaled(HIDE, 0.9), surface=WOOD, yaw=0.5, chamfer=0.03)
    kit.beam((-0.16, -0.18, tall * 0.4), (-0.04, -0.36, tall * 0.4 + 0.34), 0.022)
    return kit


BUILDERS = {
    f"{piece.__name__}_{faction}": lambda low=False, piece=piece, faction=faction: piece(faction, low)
    for faction in STYLES
    for piece in (postern, gallery, spoil)
}
