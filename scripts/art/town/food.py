"""Farm, mill, bakery and the waterside buildings.

A mill's rotor is a separate node, `Rotor`, at its axle. The Crusader rotor turns
about its local Y axis (it faces the front); the Ayyubid one about the vertical.
Fishery and harbour face the water with their front, -Y.
"""

import math

from mathutils import Vector

from kit import CLOTH, CREAM, IRON, METAL, TEAM, TIMBER, WOOD, Drum, Kit, Plane, linear, scaled

from fort.style import STYLES, cross, edges

from . import parts as p

DARK_TILE, SHINGLE, REED = 0x7D4A36, 0x6F5B44, 0x9C8655


def _kit(kind, faction, low, seed):
    return Kit(f"{kind}_{faction}", STYLES[faction], low, seed=seed)


def _threshing_floor(kit, x, y, r):
    kit.disc(x, y, r, 0.014, color=scaled(linear(0xB49A66), 1.0), segments=14)
    if not kit.low:
        for i in range(90):
            a, k = kit.random.uniform(0, math.tau), r * math.sqrt(kit.random.uniform(0, 0.92))
            q, turn = (x + math.cos(a) * k, y + math.sin(a) * k, 0.018), kit.random.uniform(0, math.pi)
            kit.beam(q, (q[0] + math.cos(turn) * 0.07, q[1] + math.sin(turn) * 0.07, 0.020), 0.008, scaled(p.STRAW, kit.random.uniform(0.8, 1.3)), CLOTH)
    for i in range(13):
        a = i / 13 * math.tau
        kit.block((x + math.cos(a) * r, y + math.sin(a) * r, 0.025), (0.13, 0.07, 0.06), yaw=a + math.pi / 2)


def handcart(kit, x, y, load=None):
    for side in (-1, 1):
        p.wheel(kit, (x + side * 0.16, y, 0.12), (1, 0, 0), 0.12, 0.024)
        kit.beam((x + side * 0.11, y - 0.42, 0.14), (x + side * 0.11, y + 0.22, 0.20), 0.028)
    kit.block((x, y + 0.02, 0.21), (0.26, 0.40, 0.05), color=scaled(TIMBER, 1.4), surface=WOOD)
    for side in (-1, 1):
        kit.block((x + side * 0.13, y + 0.02, 0.27), (0.025, 0.40, 0.10), color=scaled(TIMBER, 1.2), surface=WOOD)
    if load == "hay":
        p.haystack(kit, x, y + 0.02, 0.15, 0.20, 0.23)
    elif load:
        for dy in (-0.08, 0.10):
            p.sack(kit, x, y + dy, 0.23, 0.075)


def farm(faction, low):
    """Yard with a small byre; the crop itself is drawn by the field."""
    kit = _kit("farm", faction, low, 81)
    if faction == "crusader":
        walls = p.shell(kit, -0.84, 0.18, 0.02, 0.84, 0, 1.12)
        p.gable(kit, -0.84, 0.18, 0.02, 0.84, 1.12, 0.36, color=SHINGLE, finish="stone")
        p.door(kit, walls[0], 0.30, arched=False)
        p.window(kit, walls[0], 0.66, 0.24, 0.12, 0.14)
        p.fence(kit, [(-0.90, 0.10), (-0.90, -0.88), (0.10, -0.88)])
    else:
        walls = p.shell(kit, -0.84, 0.18, 0.02, 0.84, 0, 1.16, "plaster", color=p.MUD)
        p.flat_roof(kit, -0.84, 0.18, 0.02, 0.84, 1.16, rim=0.07, color=0xC9AD80)
        p.door(kit, walls[0], 0.30, pointed=True, color=p.TURQUOISE)
        p.window(kit, walls[0], 0.66, 0.26, 0.12, 0.14, shutters=False)
        for a, b in (((-0.88, -0.88), (-0.88, 0.14)), ((-0.88, -0.88), (0.10, -0.88))):
            size = (0.09, 1.02, 0.22) if a[0] == b[0] else (0.98, 0.09, 0.22)
            kit.block(((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, 0.11), size, color=linear(p.MUD), chamfer=0.025)
        p.haystack(kit, -0.62, 0.55, 0.16, 0.20, 0.64)
    p.awning(kit, walls[1], 0.06, 0.60, 1.1, reach=0.34, drop=0.10, stripes=5)
    _threshing_floor(kit, -0.34, -0.38, 0.36)
    p.haystack(kit, 0.64, 0.62, 0.25, 0.46)
    p.haystack(kit, 0.42, 0.16, 0.16, 0.26)
    handcart(kit, 0.58, -0.44, "hay")
    for x, y in ((0.20, 0.36), (0.22, 0.56)):
        p.sack(kit, x, y, r=0.075)
    p.jar(kit, -0.72, 0.06, r=0.055, h=0.17)
    _plough(kit, -0.36, -0.40)
    kit.flag(0.88, 0.90, 0.0, height=0.95, width=-0.36, drop=0.20)
    return kit


def _plough(kit, x, y):
    kit.beam((x - 0.24, y - 0.05, 0.05), (x + 0.26, y + 0.08, 0.13), 0.036, scaled(TIMBER, 1.4))
    kit.beam((x - 0.18, y - 0.04, 0.06), (x - 0.34, y - 0.10, 0.28), 0.028, scaled(TIMBER, 1.4))
    kit.beam((x - 0.14, y - 0.02, 0.09), (x - 0.02, y + 0.0, 0.015), 0.045, IRON, METAL)


FRUIT = (0xE08A2C, 0xC9472F, 0x8E9A3A)


def orchard(faction, low):
    """A walled yard with a press under an awning; the trees are drawn by the field."""
    kit = _kit("orchard", faction, low, 87)
    if faction == "crusader":
        walls = p.shell(kit, -0.86, 0.30, -0.12, 0.86, 0, 1.12)
        p.gable(kit, -0.86, 0.30, -0.12, 0.86, 1.12, 0.32, color=SHINGLE, finish="stone")
        p.door(kit, walls[0], 0.38, arched=False)
        p.fence(kit, [(-0.90, 0.20), (-0.90, -0.90), (0.40, -0.90)])
    else:
        walls = p.shell(kit, -0.86, 0.30, -0.12, 0.86, 0, 1.14, "plaster", color=p.MUD)
        p.flat_roof(kit, -0.86, 0.30, -0.12, 0.86, 1.14, rim=0.07, color=0xC9AD80)
        p.door(kit, walls[0], 0.38, pointed=True, color=p.TURQUOISE)
        for a, b in (((-0.90, -0.90), (-0.90, 0.24)), ((-0.90, -0.90), (0.40, -0.90))):
            size = (0.09, 1.14, 0.24) if a[0] == b[0] else (1.30, 0.09, 0.24)
            kit.block(((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, 0.12), size, color=linear(p.MUD), chamfer=0.025)
    p.awning(kit, walls[1], 0.02, 0.54, 1.06, reach=0.46, drop=0.10, stripes=5)
    _press(kit, -0.34, -0.36)
    for i, (x, y) in enumerate(((0.12, 0.46), (0.12, 0.66), (0.28, 0.56), (0.46, -0.62), (0.62, -0.56))):
        _fruit_basket(kit, x, y, FRUIT[i % 3])
    for x, y, r, h in ((-0.76, 0.16, 0.075, 0.24), (-0.60, 0.14, 0.065, 0.21), (-0.70, 0.00, 0.055, 0.17)):
        p.jar(kit, x, y, r=r, h=h)
    # A ladder left against the wall by whoever picked last.
    for x in (0.50, 0.66):
        kit.beam((x, 0.30, 0.0), (x + 0.02, 0.80, 0.03), 0.026, scaled(TIMBER, 1.6))
    for k in range(6):
        t = 0.08 + k * 0.165
        kit.beam((0.49, 0.30 + t * 0.5, 0.02), (0.69, 0.30 + t * 0.5, 0.02), 0.020, scaled(TIMBER, 1.8))
    kit.flag(0.88, 0.90, 0.0, height=0.95, width=-0.36, drop=0.20)
    return kit


def _fruit_basket(kit, x, y, hue):
    p.basket(kit, x, y, 0, scaled(TIMBER, 1.9), 0.10)
    g = p.GOODS * kit.man
    r = 0.034 * g
    for k in range(6):
        a = k * math.tau / 5
        fx, fy, fz = (x, y, 0.19 * g) if k == 5 else (x + math.cos(a) * 0.055 * g, y + math.sin(a) * 0.055 * g, 0.15 * g)
        tint = scaled(linear(hue), 0.85 + 0.06 * k)
        p.lathe(kit, fx, fy, fz, [(r * 0.6, 0), (r, r * 0.8), (r * 0.7, r * 1.6), (0.004, r * 1.9)], [tint] * 4, CLOTH, sides=6)


def _press(kit, x, y):
    """Edge runner on its stone bed, and the pole a donkey turns it by."""
    stone = linear(0xA79C88)
    p.lathe(kit, x, y, 0, [(0.33, 0), (0.33, 0.13), (0.29, 0.15), (0.27, 0.11), (0.06, 0.11)], [scaled(stone, k) for k in (0.75, 1.0, 1.1, 0.6, 0.55)], sides=16, smooth=False)
    kit.beam((x, y, 0.10), (x, y, 0.44), 0.055, scaled(TIMBER, 1.1))
    p.wheel(kit, (x + 0.16, y, 0.27), (1, 0, 0), 0.155, 0.10, 0)
    kit.beam((x - 0.10, y, 0.30), (x + 0.62, y - 0.02, 0.33), 0.040, scaled(TIMBER, 1.4))


WHEEL_AT = (0.0, -1.16, 0.84)
WHEEL_R = 1.12


def noria(faction, low):
    """Great undershot wheel in the stream, a pier to carry its axle, and the
    channel it fills. The front stands to the water."""
    kit = _kit("noria", faction, low, 88)
    kit.pivots = {"Rotor": WHEEL_AT}
    x, y, z = WHEEL_AT
    crusader = faction == "crusader"
    # The pier behind the wheel, a masonry triangle as at Hama.
    for a, b in edges(p.rect(-0.62, -0.94, 0.62, -0.62)):
        kit.masonry(Plane(a, b, -0.35, 0.46), course=0.14, brick=0.27, shade=0.95)
    kit.floor(-0.62, -0.94, 0.62, -0.62, 0.465, tile=0.2)
    for a, b in edges(p.rect(-0.30, -0.92, 0.30, -0.62)):
        kit.masonry(Plane(a, b, 0.46, 1.42), course=0.14, brick=0.24)
    kit.floor(-0.30, -0.92, 0.30, -0.62, 1.425, tile=0.2)
    kit.beam((x, y - 0.20, z), (x, -0.80, z), 0.13, scaled(TIMBER, 0.8))
    # The channel on its arches, back to the fields.
    for top, y0, y1 in ((1.42, -0.62, 0.20), (1.42, 0.20, 0.96)):
        kit.block((0, (y0 + y1) / 2, top - 0.08), (0.36, y1 - y0, 0.14), chamfer=0.012)
        for side in (-1, 1):
            kit.block((side * 0.145, (y0 + y1) / 2, top + 0.045), (0.07, y1 - y0, 0.11), chamfer=0.010)
        kit.block((0, (y0 + y1) / 2, top + 0.015), (0.22, y1 - y0, 0.03), color=linear(0x3F7F93), surface=METAL, chamfer=0.0, spread=0.0)
    for y0 in (0.14, 0.84):
        for a, b in edges(p.rect(-0.17, y0 - 0.11, 0.17, y0 + 0.11)):
            kit.masonry(Plane(a, b, 0, 1.28), course=0.14, brick=0.20)
    if crusader:
        p.gable(kit, -0.36, -0.96, 0.36, -0.58, 1.62, 0.24, color=SHINGLE, ends=(True, True))
        for px in (-0.28, 0.28):
            for py in (-0.90, -0.64):
                kit.beam((px, py, 1.42), (px, py, 1.64), 0.05)
    else:
        kit.dome(0, -0.77, 0.20, 1.44, 0x4E8E8C, ribs=10, rise=1.15, finial=True)
    # Where the channel ends the water drops into a trough.
    for a, b in edges(p.rect(-0.86, 0.52, -0.30, 0.92)):
        kit.masonry(Plane(a, b, 0, 0.26), course=0.13, brick=0.2)
    kit.block((-0.58, 0.72, 0.21), (0.50, 0.34, 0.03), color=linear(0x3F7F93), surface=METAL, spread=0.0)
    kit.beam((-0.14, 0.80, 1.38), (-0.50, 0.74, 1.10), 0.07, scaled(TIMBER, 1.2))
    for jx, jy in ((0.52, 0.30), (0.66, 0.42)):
        p.jar(kit, jx, jy)
    p.fence(kit, [(0.90, -0.40), (0.90, 0.90), (0.30, 0.90)])
    kit.flag(0.52, -0.78, 0.46, height=1.05, width=0.36, drop=0.20)
    _water_wheel(kit)
    return kit


def _water_wheel(kit):
    burnt, framed = kit.state == "burnt", kit.state == "frame"
    if not kit.state:
        kit.part = "Rotor"
    hub = Vector(WHEEL_AT)
    count = 16
    oak = scaled(TIMBER, 1.25)
    # Fire takes the upper half; the carpenters have only got as far as the spokes.
    stands = [not burnt or i in (9, 10, 11, 12, 14) for i in range(count)]

    def rim(i, r, y):
        a = i / count * math.tau
        return hub + Vector((math.cos(a) * r, y, math.sin(a) * r))

    kit.beam(hub + Vector((0, -0.16, 0)), hub + Vector((0, 0.16, 0)), 0.17, scaled(TIMBER, 0.85))
    for i in range(count):
        for y in (-0.10, 0.10):
            if stands[i]:
                kit.beam(rim(i, WHEEL_R, y), rim(i + 1, WHEEL_R, y), 0.045, oak)
                if not framed:
                    kit.beam(rim(i, WHEEL_R * 0.72, y), rim(i + 1, WHEEL_R * 0.72, y), 0.030, oak)
            if i % 2 == 0:
                kit.beam(hub + Vector((0, y, 0)), rim(i, WHEEL_R * (1.0 if stands[i] else kit.random.uniform(0.25, 0.6)), y), 0.040, scaled(TIMBER, 1.05))
        if framed or not stands[i]:
            continue
        out = (rim(i, 1, 0) - hub).normalized()
        q = rim(i, WHEEL_R + 0.05, 0)
        along = Vector((-out.z, 0, out.x))
        # A paddle for the stream to push, and a box for the water it lifts.
        kit.beam(q - out * 0.14, q + out * 0.12, 0.024, scaled(TIMBER, 1.3))
        for sign, tint in ((1, scaled(TIMBER, 1.7)), (-1, scaled(TIMBER, 1.4))):
            face = [q + out * 0.12 + Vector((0, 0.15, 0)), q + out * 0.12 - Vector((0, 0.15, 0)), q - out * 0.10 - Vector((0, 0.15, 0)), q - out * 0.10 + Vector((0, 0.15, 0))]
            kit.add([v + along * 0.014 * sign for v in face], [(3, 2, 1, 0) if sign > 0 else (0, 1, 2, 3)], tint, WOOD)
        m = rim(i + 0.5, WHEEL_R * 0.86, 0)
        kit.beam(m - along * 0.10, m + along * 0.10, 0.13, scaled(linear(0x7D5B3C), 1.15))
    kit.part = "Body"


def mill_crusader(low=False):
    """Stone tower mill with four canvas sails."""
    kit = _kit("mill", "crusader", low, 82)
    hub = (0.06, -0.60, 2.22)
    kit.pivots = {"Rotor": hub}
    kit.masonry(Drum(0.06, 0.16, 0.60, 0.545, 0, 0.36), course=0.15, brick=0.26, relief=0.008, shade=0.95)
    tower = Drum(0.06, 0.16, 0.54, 0.41, 0.36, 2.06)
    kit.masonry(tower, course=0.13, brick=0.22)
    kit.string_course(tower, 0.35, reach=0.03, height=0.04)
    for angle, z in ((0.62, 0.62), (0.62, 1.20), (2.2, 0.9)):
        kit.loop(tower, (angle % math.tau) / math.tau * tower.length, z, width=0.10, tall=0.18)
    p.lathe(kit, 0.06, 0.16, 2.05, [(0.40, 0), (0.47, 0.01), (0.47, 0.06), (0.42, 0.07)], scaled(TIMBER, 1.1), WOOD, sides=12, smooth=False)
    kit.cone_roof(0.06, 0.16, 0.48, 2.1, 0.50, SHINGLE, sides=12)
    kit.beam((0.06, 0.10, 2.22), (0.06, -0.59, 2.22), 0.085, scaled(TIMBER, 0.9))
    porch = p.shell(kit, -0.22, -0.52, 0.34, -0.26, 0, 1.12)
    p.gable(kit, -0.22, -0.52, 0.34, -0.22, 1.12, 0.22, axis="y", over=0.05, color=SHINGLE, ends=(True, False))
    p.door(kit, porch[0], 0.28)
    _sails(kit, hub)
    for x, y in ((0.62, -0.40), (0.76, -0.30), (0.70, -0.52)):
        p.flour(kit, x, y)
    p.flour(kit, 0.69, -0.40, 0.17 * p.GOODS)
    _millstone(kit, -0.66, -0.36)
    handcart(kit, -0.72, 0.30, "sacks")
    kit.cloth((0.47, -0.02, 1.9), (0.38, 0.92, 0), (0.92, -0.38, 0), 0.20, 0.50, cross)
    return kit


def _millstone(kit, x, y):
    stone = scaled(linear(0x9A9284), 1.0)
    p.lathe(kit, x, y, 0, [(0.17, 0), (0.175, 0.06), (0.16, 0.075), (0.05, 0.075), (0.045, 0.05)], [scaled(stone, k) for k in (0.8, 1, 1.1, 1.05, 0.4)], sides=14)


def _sails(kit, hub):
    kit.part = "Rotor"
    x, y, z = hub
    for i in range(4):
        a = i * math.pi / 2 + 0.32
        d, n = Vector((math.cos(a), 0, math.sin(a))), Vector((-math.sin(a), 0, math.cos(a)))
        c = Vector(hub) - Vector((0, 0.03, 0))
        kit.beam(c, c + d * 0.86, 0.042, scaled(TIMBER, 1.3))
        for k in range(5 if kit.low else 6):
            q = c + d * (0.24 + k * (0.60 / (4 if kit.low else 5)))
            kit.beam(q, q + n * 0.25, 0.016, scaled(TIMBER, 1.5))
        for w in (0.12, 0.24):
            kit.beam(c + d * 0.24 + n * w, c + d * 0.84 + n * w, 0.016, scaled(TIMBER, 1.5))
        near, far = c + d * 0.25 - Vector((0, 0.014, 0)), c + d * 0.83 - Vector((0, 0.014, 0))
        steps = 1 if kit.low else 8
        for k in range(steps):
            s, t = near.lerp(far, k / steps), near.lerp(far, (k + 1) / steps)
            points = [s + n * 0.02, t + n * 0.02, t + n * 0.24, s + n * 0.24]
            color = TEAM if k >= steps * 0.72 or kit.low else scaled(CREAM, kit.random.uniform(0.88, 1.0))
            kit.add(points, [(0, 1, 2, 3)], color, CLOTH)
            kit.add([v + Vector((0, 0.008, 0)) for v in points], [(3, 2, 1, 0)], color, CLOTH)
    kit.beam((x, y + 0.03, z), (x, y - 0.07, z), 0.10, scaled(TIMBER, 0.9))
    kit.part = "Body"


def mill_ayyubid(low=False):
    """Khorasan windmill: upright vanes turning between two mud-brick wind walls."""
    kit = _kit("mill", "ayyubid", low, 83)
    base, top = 1.14, 2.24
    axle = (0.0, 0.24, base)
    kit.pivots = {"Rotor": axle}
    walls = p.shell(kit, -0.62, -0.28, 0.62, 0.76, 0, base, "plaster", color=0xCDB48A)
    p.flat_roof(kit, -0.62, -0.28, 0.62, 0.76, base, rim=0.05, color=0xCDB48A)
    for side in (-1, 1):
        x0, x1 = sorted((side * 0.62, side * 0.48))
        p.shell(kit, x0, -0.24, x1, 0.72, base, top, "plaster", color=0xCDB48A, footing=0)
        kit.block(((x0 + x1) / 2, 0.24, top + 0.02), (0.18, 1.0, 0.06), color=linear(0xCDB48A), chamfer=0.02)
        for y in (-0.20, 0.16, 0.52):
            kit.block((side * 0.66, y + 0.08, 0.98), (0.12, 0.12, 1.96), color=linear(0xC4A97E), taper=0.03, chamfer=0.02)
    for y in (0.10, 0.38):
        kit.beam((-0.60, y, top + 0.03), (0.60, y, top + 0.03), 0.055)
    kit.beam((0, 0.06, top + 0.05), (0, 0.42, top + 0.05), 0.06)
    p.door(kit, walls[0], 0.62, pointed=True, dark=kit.style["dark"], color=p.TURQUOISE)
    for u in (0.24, 1.0):
        p.window(kit, walls[0], u, 0.536, 0.12, 0.18, shutters=False)
    p.awning(kit, walls[1], 0.10, 0.74, 0.98, reach=0.30, drop=0.10)
    kit.part = "Rotor"
    kit.beam(axle, (0, 0.24, top + 0.06), 0.06, scaled(TIMBER, 1.1))
    for i in range(6):
        a = i / 6 * math.tau + 0.2
        d, side = Vector((math.cos(a), math.sin(a), 0)), Vector((-math.sin(a), math.cos(a), 0)) * 0.006
        c = Vector((0, 0.24, 0))
        for z in (base + 0.12, top - 0.08):
            kit.beam(c + Vector((0, 0, z)), c + d * 0.42 + Vector((0, 0, z)), 0.026, scaled(TIMBER, 1.4))
        lo, hi = Vector((0, 0, base + 0.13)), Vector((0, 0, top - 0.09))
        quad = [c + d * 0.13 + lo, c + d * 0.41 + lo, c + d * 0.41 + hi, c + d * 0.13 + hi]
        color = TEAM if i % 2 == 0 else scaled(CREAM, 0.92)
        kit.add([v - side for v in quad], [(0, 1, 2, 3)], color, CLOTH)
        kit.add([v + side for v in quad], [(3, 2, 1, 0)], color, CLOTH)
    kit.part = "Body"
    for x, y in ((-0.44, -0.48), (-0.28, -0.46), (-0.38, -0.60)):
        p.flour(kit, x, y)
    _millstone(kit, 0.52, -0.62)
    handcart(kit, -0.80, -0.30, "sacks")
    return kit


LOAF = 0x7D5A36


def bakery(faction, low):
    """House with a great domed oven at its side and bread cooling on the counter."""
    kit = _kit("bakery", faction, low, 84)
    crusader = faction == "crusader"
    if crusader:
        walls = p.shell(kit, -0.82, -0.12, 0.20, 0.78, 0, 1.14)
        p.gable(kit, -0.82, -0.12, 0.20, 0.78, 1.14, 0.46)
        p.window(kit, walls[0], 0.20, 0.528)
    else:
        walls = p.shell(kit, -0.82, -0.12, 0.20, 0.78, 0, 1.12, "plaster")
        p.flat_roof(kit, -0.82, -0.12, 0.20, 0.78, 1.12)
        p.window(kit, walls[0], 0.20, 0.528, shutters=False)
        for i in range(5):
            _loaf(kit, -0.62 + 0.15 * i, 0.10, 1.16)
        p.jar(kit, -0.10, 0.60, 1.14, r=0.05, h=0.16)
    p.door(kit, walls[0], 0.76, pointed=not crusader, dark=kit.style["dark"], color=TIMBER if crusader else p.TURQUOISE)
    oven = 0xB08A68 if crusader else 0xD0B68C
    kit.block((0.54, 0.34, 0.15), (0.72, 0.80, 0.30))
    p.lathe(kit, 0.59, 0.36, 0.30, [(0.34, 0), (0.345, 0.12), (0.30, 0.26), (0.19, 0.37), (0.07, 0.42)], [scaled(linear(oven), k) for k in (0.85, 0.95, 1.0, 1.05, 1.0)], sides=16)
    p.lathe(kit, 0.59, 0.36, 0.41, [(0.345, 0), (0.365, 0.012), (0.36, 0.035), (0.335, 0.045)], scaled(linear(oven), 0.8), sides=16)
    mouth = Plane((0.40, 0.03), (0.68, 0.03), 0.30, 0.58)
    kit.masonry(mouth, course=0.09, brick=0.11)
    kit.block((0.54, 0.15, 0.595), (0.32, 0.26, 0.04))
    for x in (0.40, 0.68):
        kit.block((x, 0.15, 0.44), (0.05, 0.24, 0.28))
    p.hatch(kit, mouth, 0.14, 0.15, 0.24, open_=True)
    if not low:
        p.patch(kit, mouth, 0.085, 0.195, 0.30, 0.36, 0.024, p.GLOW)
    p.chimney(kit, 0.54, 0.74, 0.30, 1.4, 0.17)
    kit.marks["Fire"] = [(0.54, 0.05, 0.38)]
    p.awning(kit, walls[0], 0.02, 0.50, 0.96, reach=0.44, drop=0.14)
    p.back_windows(kit, walls, 0.548, shutters=False)
    kit.block((-0.54, -0.40, 0.14), (0.50, 0.20, 0.28), color=scaled(TIMBER, 1.4), surface=WOOD)
    for i in range(4):
        for j in range(2):
            _loaf(kit, -0.72 + 0.12 * i, -0.45 + 0.10 * j, 0.28)
    kit.block((0.18, -0.62, 0.17), (0.56, 0.18, 0.025), color=scaled(TIMBER, 1.6), surface=WOOD)
    for x in (-0.06, 0.42):
        kit.beam((x, -0.62, 0), (x, -0.62, 0.16), 0.03)
    for i in range(5):
        _loaf(kit, -0.04 + 0.11 * i, -0.62, 0.185)
    kit.beam((0.76, 0.0, 0.02), (0.84, 0.16, 1.14), 0.022, scaled(TIMBER, 1.6))
    kit.block((0.845, 0.17, 1.18), (0.11, 0.02, 0.15), color=scaled(TIMBER, 1.6), surface=WOOD)
    p.logs(kit, 0.62, -0.28, 0.42, 3, 0.036, axis="x")
    for x, y in ((-0.86, -0.62), (-0.72, -0.70)):
        p.flour(kit, x, y, r=0.075, open_=True)
    return kit


def _loaf(kit, x, y, z, r=0.046):
    c = scaled(linear(LOAF), kit.placement.uniform(0.85, 1.25))
    p.lathe(kit, x, y, z, [(r * 0.95, 0), (r * 1.1, r * 0.3), (r * 0.6, r * 0.62)], [scaled(c, 0.75), c, scaled(c, 1.25)], CLOTH, sides=6)


def _boat(kit, x, y, length=0.62, yaw=0.0, z=0.0):
    """Clinker skiff, open hull."""
    c, s = math.cos(yaw), math.sin(yaw)
    stations = [(-0.5, 0.05, 0.16), (-0.3, 0.13, 0.12), (0, 0.155, 0.11), (0.3, 0.12, 0.12), (0.5, 0.01, 0.19)]
    hull, inner = scaled(linear(0x6E4F33), 1.1), scaled(linear(0x8A6844), 1.0)
    points = []
    for t, w, h in stations:
        for side, up in ((-w, h), (-w * 0.55, 0.0), (w * 0.55, 0.0), (w, h)):
            points.append((x + (t * length) * -s + side * c, y + (t * length) * c + side * s, z + up))
    # In triangles, for hull and lining to bend along the same line at the bows.
    quads = [(4 * j + i, 4 * j + i + 1, 4 * j + i + 5, 4 * j + i + 4) for j in range(4) for i in range(3)]
    faces = [f for a, b, c, d in quads for f in ((a, b, c), (a, c, d))]
    kit.add(points, [tuple(reversed(f)) for f in faces], hull, WOOD)
    kit.add([(a, b, d + 0.012) for a, b, d in points], faces, inner, WOOD)
    kit.add(points, [(0, 3, 2, 1), (16, 17, 18, 19)], hull, WOOD)
    for t in (-0.18, 0.14):
        q = (x + t * length * -s, y + t * length * c)
        kit.beam((q[0] - 0.13 * c, q[1] - 0.13 * s, z + 0.10), (q[0] + 0.13 * c, q[1] + 0.13 * s, z + 0.10), 0.035, scaled(TIMBER, 1.5))


def _net(kit, a, b, drop=0.30):
    """Net hung to dry over a rail."""
    a, b = Vector(a), Vector(b)
    kit.beam(a, b, 0.026)
    for q in (a, b):
        kit.beam((q.x, q.y, 0), q, 0.032)
    out = Vector(((b - a).y, -(b - a).x, 0)).normalized() * 0.05
    brown = scaled(linear(0x8C7A54), 1.0)
    count = 1 if kit.low else 9
    for i in range(count):
        s, t = a.lerp(b, i / count + 0.02), a.lerp(b, (i + (0.45 if count > 1 else 0.96)) / count)
        down = Vector((0, 0, -drop * (1 if kit.low else kit.random.uniform(0.8, 1.05))))
        for sign in (1, -1):
            quad = [s + out * sign + down, t + out * sign + down, t, s]
            kit.add(quad, [(0, 1, 2, 3) if sign > 0 else (3, 2, 1, 0)], scaled(brown, kit.random.uniform(0.8, 1.2)), CLOTH)


def _pier(kit, x0, x1, y0, y1, z=0.14):
    """Plank jetty from y0 (shore) out to y1."""
    length = abs(y1 - y0)
    count = 1 if kit.low else round(length / 0.085)
    for i in range(count):
        a, b = y0 + (y1 - y0) * i / count, y0 + (y1 - y0) * (i + 0.93) / count
        kit.block(((x0 + x1) / 2, (a + b) / 2, z), (x1 - x0, abs(b - a), 0.035), color=scaled(TIMBER, 1.5), surface=WOOD, spread=0.14, chamfer=0.004)
    posts = max(2, round(length / 0.36))
    for i in range(posts + 1):
        y = y0 + (y1 - y0) * i / posts
        for x in (x0 + 0.01, x1 - 0.01):
            kit.beam((x, y, -0.25), (x, y, z + 0.13), 0.05, scaled(TIMBER, 0.9))


def fishing_hut(faction, low):
    """One-tile hut whose jetty reaches a tile out over the water."""
    kit = _kit("fishing_hut", faction, low, 85)
    if faction == "crusader":
        walls = []
        for a, b in edges(p.rect(-0.42, -0.16, 0.30, 0.44)):
            kit.masonry(Plane(a, b, 0, 0.18), course=0.09, brick=0.17)
            wall = Plane(a, b, 0.18, 1.14)
            kit.boards(wall, scaled(TIMBER, 1.35), 0.07)
            walls.append(Plane(a, b, 0.0, 1.14))
        for x, y in p.rect(-0.42, -0.16, 0.30, 0.44):
            kit.beam((x, y, 0.1), (x, y, 1.16), 0.055, scaled(TIMBER, 0.8))
        p.gable(kit, -0.42, -0.16, 0.30, 0.44, 1.14, 0.36, over=0.02, color=SHINGLE)
    else:
        walls = p.shell(kit, -0.42, -0.16, 0.30, 0.44, 0, 1.14, "plaster")
        p.flat_roof(kit, -0.42, -0.16, 0.30, 0.44, 1.14, rim=0.07)
        kit.dome(-0.06, 0.14, 0.20, 1.16, 0xD9C8A2, ribs=8)
    p.door(kit, walls[0], 0.25, arched=faction != "crusader", pointed=True, color=TIMBER if faction == "crusader" else p.TURQUOISE)
    p.awning(kit, walls[0], 0.38, 0.70, 1.04, reach=0.28, drop=0.09, stripes=5)
    _pier(kit, -0.32, -0.02, -0.20, -1.34)
    _boat(kit, 0.20, -0.98, 0.70, 0.12, -0.03)
    _net(kit, (0.38, -0.34, 0.46), (0.38, 0.30, 0.46))
    p.barrel(kit, 0.10, -0.32, r=0.065, h=0.16)
    p.basket(kit, 0.24, -0.36, 0, linear(0x6F858C), 0.05)
    p.basket(kit, -0.17, -0.62, 0.155, linear(0x6F858C), 0.045)
    kit.flag(-0.30, -1.32, 0.12, height=0.62, width=0.19, drop=0.15)
    return kit


def harbour(faction, low):
    """Stone quay with a warehouse, a treadwheel crane and mooring posts."""
    kit = _kit("harbour", faction, low, 86)
    for a, b in edges(p.rect(-0.96, -0.86, 0.96, 0.92)):
        kit.masonry(Plane(a, b, -0.30, 0.16), course=0.15, brick=0.34, relief=0.012)
    kit.floor(-0.97, -0.87, 0.97, 0.93, 0.172, tile=0.21)
    if faction == "crusader":
        walls = p.shell(kit, -0.84, 0.04, 0.24, 0.82, 0.17, 0.98)
        p.gable(kit, -0.84, 0.04, 0.24, 0.82, 0.98, 0.44, color=DARK_TILE)
        p.window(kit, walls[0], 0.18, 0.56)
    else:
        walls = p.shell(kit, -0.84, 0.04, 0.24, 0.82, 0.17, 0.96, course=0.14)
        p.flat_roof(kit, -0.84, 0.04, 0.24, 0.82, 0.96)
        kit.dome(-0.30, 0.43, 0.26, 0.98, 0x4E8E8C, ribs=12, rise=1.1)
        p.window(kit, walls[0], 0.18, 0.56, shutters=False)
    p.door(kit, walls[0], 0.50, pointed=faction == "ayyubid", dark=kit.style["dark"])
    p.awning(kit, walls[0], 0.70, 1.06, 0.80, reach=0.32, drop=0.10, ground=0.17, stripes=5)
    _crane(kit, 0.58, -0.10, 0.17)
    for x in (-0.80, -0.28, 0.24, 0.80):
        p.lathe(kit, x, -0.76, 0.17, [(0.05, 0), (0.045, 0.10), (0.065, 0.12), (0.05, 0.15)], scaled(IRON, 1.2), METAL, sides=7)
    lids = [p.crate(kit, x, y, 0.17, s, yaw=x) for x, y, s in ((-0.565, -0.32, 0.19), (-0.435, -0.34, 0.17), (0.72, 0.62, 0.2))]
    p.crate(kit, -0.50, -0.33, max(lids[:2]), 0.16, yaw=-0.5)
    for x, y in ((0.46, 0.66), (0.58, 0.80), (-0.78, -0.42)):
        p.barrel(kit, x, y, 0.17)
    p.logs(kit, 0.0, -0.56, 0.5, 2, 0.04, axis="x", z=0.17)
    kit.flag(-0.88, -0.78, 0.17, height=1.05, width=0.40, drop=0.24)
    return kit


def _crane(kit, x, y, z):
    kit.block((x, y, z + 0.05), (0.42, 0.42, 0.10), color=scaled(TIMBER, 0.9), surface=WOOD)
    kit.beam((x, y, z), (x, y, z + 1.02), 0.085)
    kit.beam((x - 0.02, y + 0.34, z + 0.72), (x + 0.04, y - 0.72, z + 1.26), 0.065, scaled(TIMBER, 1.2))
    kit.beam((x, y, z + 0.45), (x + 0.02, y - 0.38, z + 1.05), 0.045)
    for a, b in (((x - 0.17, y, z + 0.1), (x, y, z + 0.6)), ((x + 0.17, y, z + 0.1), (x, y, z + 0.6))):
        kit.beam(a, b, 0.045)
    p.wheel(kit, (x + 0.10, y + 0.22, z + 0.40), (1, 0, 0), 0.24, 0.036, 8)
    lid = p.crate(kit, x + 0.04, y - 0.71, z + 0.32, 0.17, 0.4)
    kit.beam((x + 0.04, y - 0.71, z + 1.24), (x + 0.04, y - 0.71, lid - 0.01), 0.014, p.SACKING)


BUILDERS = {"mill_crusader": mill_crusader, "mill_ayyubid": mill_ayyubid}
for faction in STYLES:
    for piece in (farm, bakery, fishing_hut, harbour, orchard, noria):
        BUILDERS[f"{piece.__name__}_{faction}"] = lambda low=False, piece=piece, faction=faction: piece(faction, low)
