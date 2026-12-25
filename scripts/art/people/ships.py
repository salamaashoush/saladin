"""Warships: the galley both sides row, the Franks' round ship, the fire galley."""

import math

from mathutils import Vector

from sculpt import CLOTH, METAL, STONE, TEAM, TIMBER, Sculpt, linear, scaled

from .body import BRASS, CREAM, DARK_STEEL, STEEL
from .works import IRON, OAK, PINE, ROPE, TARRED, beam, hull, pennant, spin

PITCHED = linear(0x3A2B20)
CLAY = linear(0xA9663F)
SKIN = linear(0xA9764F)
COATS = [linear(c) for c in (0x8D7A5A, 0x6E5B45, 0xA08A62, 0x7C6A58, 0x94683F)]


def deck(m, half, long, y, tone=PINE, share=0.92, step=0.16):
    count = int(long * 0.86 / step)
    for i in range(count):
        z = (i - (count - 1) / 2) * step
        w = half(z) * share
        if w > 0.06:
            m.box((0, y, z), (w * 2, 0.030, step * 0.94), scaled(tone, 0.84 + 0.10 * (i % 3)), TIMBER)


def oars(m, half, sheer, first, last, count, reach, out=0.0):
    """One bank a side, blades just under water and trailing."""
    for x in (-1, 1):
        for i in range(count):
            z = first + (last - first) * i / (count - 1)
            pin = Vector((x * (half(z) + out), sheer(z) + 0.02, z))
            tip = Vector((x * (half(z) + out + reach), -0.05, z - 0.20))
            m.tube([pin - (tip - pin) * 0.15, pin, tip], [0.010, 0.012, 0.010], PINE, TIMBER, 5)
            m.box(tip + Vector((x * 0.05, -0.02, -0.02)), (0.16, 0.022, 0.062), OAK, TIMBER, spin(-0.42 * x, "Z"))
            m.box(pin, (0.034, 0.060, 0.034), TARRED, TIMBER)


def outrigger(m, half, sheer, first, last, out):
    """The box beside the hull that carries the thole pins."""
    steps = 9
    for x in (-1, 1):
        rail = [Vector((x * (half(z) + out), sheer(z) + 0.005, z)) for z in (first + (last - first) * i / steps for i in range(steps + 1))]
        m.tube(rail, 0.022, OAK, TIMBER, 5)
        for i in range(0, steps + 1):
            z = rail[i].z
            m.tube([(x * half(z) * 0.96, sheer(z) - 0.10, z), rail[i]], 0.012, TARRED, TIMBER, 4)


def shields(m, half, sheer, first, last, count, kite, out=0.0):
    for x in (-1, 1):
        for i in range(count):
            z = first + (last - first) * i / (count - 1)
            c = Vector((x * (half(z) + out + 0.03), sheer(z) + 0.09, z))
            tint = TEAM if i % 2 == 0 else CREAM
            kind = CLOTH if tint == TEAM else STONE
            if kite:
                m.slab([(-0.075, 0.09), (0.0, 0.12), (0.075, 0.09), (0.06, -0.03), (0.0, -0.17), (-0.06, -0.03)], 0.018, lambda a, b, d, c=c, x=x: (c.x + d * x, c.y + b, c.z + a), tint, kind)
                m.ball(c + Vector((0.016 * x, 0.03, 0)), 0.018, BRASS, METAL, 6, 3)
            else:
                m.tube([c, c + Vector((0.020 * x, 0, 0)), c + Vector((0.038 * x, 0, 0))], [0.112, 0.108, 0.045], tint, kind, 12)
                m.tube([c + Vector((0.034 * x, 0, 0)), c + Vector((0.060 * x, 0, 0))], [0.034, 0.010], BRASS, METAL, 8)


def hand(m, at, faction, coat, seated=True, bow=False):
    """One of the crew, no closer than a deckhand is ever looked at."""
    x, y, z = at
    lift = 0.0 if seated else 0.20
    if seated:
        for s in (-1, 1):
            m.tube([(x + s * 0.045, y + 0.05, z), (x + s * 0.055, y + 0.07, z + 0.13), (x + s * 0.055, y - 0.05, z + 0.15)], [0.040, 0.034, 0.026], scaled(coat, 0.7), CLOTH, 5)
    else:
        m.loft([(y, 0.060, 0.050), (y + 0.22, 0.075, 0.060)], scaled(coat, 0.7), CLOTH, 7, at=(x, z))
    base = y + lift
    m.loft([(base, 0.080, 0.062), (base + 0.12, 0.076, 0.058), (base + 0.22, 0.094, 0.058), (base + 0.27, 0.042, 0.040)], coat, CLOTH, 8, at=(x, z))
    head = (x, base + 0.335, z + 0.010)
    m.ball(head, (0.046, 0.056, 0.050), SKIN, STONE, 8, 5)
    if faction == "crusader":
        m.ball((x, base + 0.350, z), (0.053, 0.050, 0.056), STEEL if bow else CREAM, METAL if bow else CLOTH, 8, 4, low=0.05)
    else:
        m.ball((x, base + 0.372, z), (0.062, 0.036, 0.064), CREAM, CLOTH, 8, 4)
    reach = 0.20 if seated else 0.17
    for s in (-1, 1):
        m.tube([(x + s * 0.090, base + 0.22, z), (x + s * 0.105, base + 0.13, z + reach * 0.5), (x + s * 0.050, base + (0.13 if seated else 0.20), z + reach)], [0.028, 0.024, 0.018], coat, CLOTH, 5)
    if bow:
        m.tube([(x, base + 0.42, z + reach - 0.05), (x, base + 0.32, z + reach + 0.02), (x, base + 0.20, z + reach + 0.03), (x, base + 0.08, z + reach + 0.02), (x, base - 0.02, z + reach - 0.05)], [0.005, 0.010, 0.011, 0.010, 0.005], TARRED, TIMBER, 4)


def rowers(m, half, first, last, count, y, faction, share=0.52):
    for i in range(count):
        z = first + (last - first) * i / (count - 1)
        for x in (-1, 1):
            hand(m, (x * half(z) * share, y, z), faction, COATS[(i * 2 + (x > 0)) % len(COATS)])


def lateen(m, foot_z, step_y, tall, yard, sheet_z, stripes, lean=0.10, fat=0.30):
    """A mast with a slanting yard and the three-cornered sail under it."""
    top = Vector((0, tall, foot_z + lean))
    m.tube([(0, step_y, foot_z), top], [0.046, 0.028], PINE, TIMBER, 8)
    a = Vector((0.03, tall * 0.50, foot_z + yard * 0.50))
    b = Vector((0.03, tall * 1.20, foot_z - yard * 0.42))
    m.tube([a, a.lerp(b, 0.5) + Vector((0, 0.03, 0)), b], [0.016, 0.030, 0.012], PINE, TIMBER, 6)
    clew = Vector((0.14, tall * 0.34, sheet_z))

    def cloth(u, v):
        p = a.lerp(b, u).lerp(a.lerp(clew, u), v)
        swell = fat * math.sin(math.pi * min(1.0, u * 1.08)) * math.sin(math.pi * (v * 0.86 + 0.06))
        return p + Vector((swell, 0, 0))

    for i in range(stripes):
        tint = TEAM if i % 2 == 0 else CREAM
        m.sheet(lambda u, v, i=i: cloth(u, (i + v) / stripes), 10, 3, tint, CLOTH if tint == TEAM else STONE)
    for i in range(7):
        p = a.lerp(b, (i + 0.5) / 7)
        m.tube([p + Vector((0, 0.03, 0)), p - Vector((0, 0.045, 0))], 0.012, ROPE, CLOTH, 5)
    m.tube([clew, (0.10, step_y + 0.24, sheet_z - 0.30)], 0.008, ROPE, CLOTH, 4)
    m.tube([top, (0, tall + 0.26, top.z)], 0.010, PINE, TIMBER, 5)
    return top


def shrouds(m, half, sheer, top, spread):
    for x in (-1, 1):
        for z in spread:
            m.tube([(x * half(z), sheer(z), z), top], 0.007, ROPE, CLOTH, 4)


def rudders(m, half, sheer, z):
    for x in (-1, 1):
        w = half(z) + 0.05
        m.tube([(x * w, sheer(z) + 0.26, z + 0.10), (x * (w + 0.05), -0.16, z - 0.14)], [(0.018, 0.018), (0.018, 0.075)], OAK, TIMBER, 6)


def ram(m, z, color=BRASS):
    """The spur: rides just over the water and breaks oars and ribs."""
    m.tube([(0, 0.12, z - 0.42), (0, 0.10, z), (0, 0.13, z + 0.26), (0, 0.15, z + 0.44)], [(0.085, 0.080), (0.070, 0.062), (0.046, 0.040), (0.010, 0.010)], PITCHED, TIMBER, 8)
    m.tube([(0, 0.125, z + 0.20), (0, 0.15, z + 0.46)], [(0.056, 0.050), (0.012, 0.012)], color, METAL, 8)
    m.tube([(0, 0.122, z + 0.16), (0, 0.127, z + 0.21)], 0.062, IRON, METAL, 8)


def merlons(m, x, y, z, wide, deep, high, tint, count=3):
    """The parapet of a fighting castle: boards with a tooth cut between them."""
    for side in (-1, 1):
        for i in range(count):
            f = (i + 0.5) / count - 0.5
            paint = tint if i % 2 == 0 else CREAM
            kind = CLOTH if paint == TEAM else STONE
            m.box((x + side * wide / 2, y + high / 2, z + f * deep), (0.030, high, deep / count * 0.68), paint, kind)
            m.box((x + f * wide, y + high / 2, z + side * deep / 2), (wide / count * 0.68, high, 0.030), paint, kind)
        m.box((x + side * wide / 2, y + 0.035, z), (0.036, 0.07, deep), OAK, TIMBER)
        m.box((x, y + 0.035, z + side * deep / 2), (wide, 0.07, 0.036), OAK, TIMBER)


def castle(m, z, low, high, wide, deep, tint=TEAM):
    for x in (-1, 1):
        for e in (-1, 1):
            beam(m, (x * wide * 0.44, low, z + e * deep * 0.42), (x * wide * 0.48, high, z + e * deep * 0.46), 0.046, TARRED)
        beam(m, (x * wide * 0.45, low + 0.03, z - deep * 0.42), (x * wide * 0.47, high - 0.03, z + deep * 0.44), 0.024, OAK)
    m.box((0, high, z), (wide, 0.040, deep), PINE, TIMBER)
    merlons(m, 0, high + 0.02, z, wide, deep, 0.17, tint)


def awning(m, half, sheer, z, long, tint):
    """The captain's tilt over the stern."""
    w = half(z) * 0.92 + 0.05
    base = sheer(z)

    def arch(u, v):
        a = math.pi * u
        return (-w * math.cos(a), base + 0.10 + 0.34 * math.sin(a) ** 0.8, z + long * (v - 0.5))

    for i in range(4):
        paint = tint if i % 2 == 0 else CREAM
        m.sheet(lambda u, v, i=i: arch(u, (i + v) / 4), 10, 2, paint, CLOTH if paint == TEAM else STONE)
    for v in (0.0, 0.5, 1.0):
        m.tube([arch(i / 8, v) for i in range(9)], 0.014, OAK, TIMBER, 4)


def swan(m, z, y, tint):
    """A stern post that curls forward over the helmsman."""
    m.tube([(0, y * 0.5, z), (0, y + 0.16, z - 0.10), (0, y + 0.36, z - 0.13), (0, y + 0.52, z - 0.08), (0, y + 0.61, z + 0.03), (0, y + 0.60, z + 0.15), (0, y + 0.48, z + 0.24)], [(0.045, 0.040), (0.042, 0.038), (0.038, 0.034), (0.034, 0.030), (0.029, 0.026), (0.022, 0.020), (0.010, 0.010)], TARRED, TIMBER, 7)
    m.ball((0, y + 0.46, z + 0.25), 0.036, tint, METAL, 7, 4)


def galley(faction):
    m = Sculpt(f"galley_{faction}")
    frank = faction == "crusader"
    long = 4.30
    half, sheer = hull(m, long, 0.47, 0.36, 0.20, OAK if frank else scaled(OAK, 0.86), TEAM, 0.35)
    deck(m, half, long, 0.17)
    m.box((0, 0.255, -0.10), (0.20, 0.070, 2.70), OAK, TIMBER)
    for i in range(9):
        z = -1.20 + i * 0.28
        m.box((0, 0.27, z), (half(z) * 1.9, 0.030, 0.075), scaled(PINE, 0.9), TIMBER)
    rowers(m, half, -1.20, 1.04, 9, 0.285, faction)
    for x, z in ((-0.13, 1.34), (0.14, 1.40), (0.0, 1.55)):
        hand(m, (x, 0.62, z), faction, TEAM, seated=False, bow=True)
    hand(m, (0.0, 0.28, -1.72), faction, TEAM, seated=False)
    outrigger(m, half, sheer, -1.32, 1.12, 0.13)
    oars(m, half, sheer, -1.24, 1.04, 10, 0.62, 0.13)
    shields(m, half, sheer, -1.18, 0.98, 8, frank, 0.13)
    ram(m, long / 2 - 0.02)
    castle(m, 1.42, 0.20, 0.60, 0.56, 0.52)
    awning(m, half, sheer, -1.52, 0.56, TEAM)
    swan(m, -long / 2 + 0.03, 0.62, BRASS)
    rudders(m, half, sheer, -1.66)
    top = lateen(m, 0.32, 0.10, 1.95, 2.30, -0.98, 5 if frank else 3, fat=0.26)
    shrouds(m, half, sheer, top, (-0.10, 0.62))
    pennant(m, (0, 2.20, top.z), 0.62, 0.17)
    if frank:
        m.tube([(0, 1.66, 1.68), (0, 0.62, 1.68)], 0.012, PINE, TIMBER, 5)
        m.sheet(lambda u, v: (0.02 * math.sin(u * 5), 1.62 - 0.34 * v, 1.67 - 0.36 * u), 5, 3, TEAM, CLOTH)
    else:
        m.tube([(0, 1.52, 1.66), (0, 0.62, 1.66)], 0.012, PINE, TIMBER, 5)
        m.ball((0, 1.55, 1.66), 0.040, BRASS, METAL, 8, 5)
        pennant(m, (0, 1.48, 1.65), 0.40, 0.20)
    return m


def round_ship(faction):
    """High sides, two masts and a castle at each end: a wall that sails."""
    m = Sculpt(f"round_ship_{faction}")
    long = 4.10
    half, sheer = hull(m, long, 0.80, 0.86, 0.32, OAK, TEAM, 0.12, planks=7)
    deck(m, half, long, 0.60)
    for x in (-1, 1):
        for y in (0.30, 0.56):
            wale = [Vector((x * (half(z) * (0.90 if y < 0.4 else 0.985) + 0.030), y + 0.10 * abs(z) ** 2 * 0.30, z)) for z in (-1.55 + 0.31 * i for i in range(11))]
            m.tube(wale, (0.026, 0.030), TARRED, TIMBER, 5)
        for i in range(5):
            z = -0.92 + i * 0.46
            m.box((x * (half(z) + 0.022), 0.60, z), (0.05, 0.085, 0.085), PITCHED, TIMBER)
    castle(m, -1.36, 0.70, 1.34, 1.08, 0.86)
    m.box((0, 0.98, -1.36), (0.92, 0.50, 0.66), scaled(PINE, 0.92), TIMBER)
    for x in (-0.28, 0.0, 0.28):
        m.box((x, 1.02, -1.02), (0.13, 0.20, 0.02), PITCHED, TIMBER)
    castle(m, 1.50, 0.74, 1.30, 0.80, 0.58)
    m.tube([(0, 0.98, 1.86), (0, 1.36, 2.62)], [0.042, 0.022], PINE, TIMBER, 7)
    first = lateen(m, 0.62, 0.60, 2.70, 2.30, -0.42, 6, fat=0.40)
    second = lateen(m, -0.66, 0.60, 2.15, 1.70, -1.42, 4, fat=0.28)
    shrouds(m, half, sheer, first, (0.22, 0.52, 0.86))
    shrouds(m, half, sheer, second, (-0.98, -0.62))
    m.tube([first, (0, 1.34, 2.58)], 0.008, ROPE, CLOTH, 4)
    m.tube([(0, 2.44, 0.71), (0, 2.62, 0.71)], [0.10, 0.17], OAK, TIMBER, 10)
    m.tube([(0, 2.62, 0.71), (0, 2.66, 0.71)], 0.18, TARRED, TIMBER, 10)
    pennant(m, (0, 2.94, first.z), 0.66, 0.20)
    pennant(m, (0, 2.38, second.z), 0.46, 0.16)
    shields(m, half, sheer, -0.74, 1.04, 6, True)
    rudders(m, half, sheer, -1.52)
    for x, y, z in ((-0.30, 1.36, -1.50), (0.28, 1.36, -1.58), (0.32, 1.36, -1.14), (-0.20, 1.32, 1.58), (0.18, 1.32, 1.50), (-0.52, 0.615, 0.62), (0.50, 0.615, -0.42)):
        hand(m, (x, y, z), faction, TEAM, seated=False, bow=True)
    hand(m, (0.0, 1.36, -1.30), faction, TEAM, seated=False)
    for x, z in ((-0.10, 0.92), (0.16, 0.22), (-0.38, -0.52)):
        hand(m, (x, 0.615, z), faction, COATS[0 if x < 0 else 2], seated=False)
    # her boat, lashed amidships
    m.loft([(0.68, 0.05, 0.22), (0.76, 0.13, 0.34), (0.84, 0.16, 0.39)], OAK, TIMBER, 12, at=(0.30, -0.10), caps=(True, False))
    for i, (x, z) in enumerate(((-0.42, 0.18), (-0.40, -0.10), (-0.26, 0.04), (0.42, 0.52))):
        m.tube([(x, 0.62, z), (x, 0.72, z), (x, 0.82, z)], [0.068, 0.082, 0.068], scaled(OAK, 0.9 + 0.08 * i), TIMBER, 9)
        m.tube([(x, 0.665, z), (x, 0.685, z)], 0.080, IRON, METAL, 9)
    return m


def fire_galley(faction):
    """Low and quick, with a brass siphon in the bow and jars of naphtha behind it."""
    m = Sculpt(f"fire_galley_{faction}")
    long = 3.75
    half, sheer = hull(m, long, 0.45, 0.32, 0.18, PITCHED, TEAM, 0.45)
    deck(m, half, long, 0.15, scaled(PINE, 0.8))
    m.box((0, 0.22, -0.15), (0.18, 0.060, 2.10), OAK, TIMBER)
    outrigger(m, half, sheer, -1.12, 0.62, 0.11)
    oars(m, half, sheer, -1.05, 0.55, 8, 0.56, 0.11)
    rowers(m, half, -1.00, 0.10, 6, 0.24, faction)
    hand(m, (-0.13, 0.165, 0.74), faction, COATS[4], seated=False)
    hand(m, (0.20, 0.165, 0.86), faction, COATS[1], seated=False)
    hand(m, (0.0, 0.24, -1.52), faction, TEAM, seated=False)
    # wet hides hung over the forward rail
    for x in (-1, 1):
        for i in range(3):
            z = 0.72 + i * 0.27
            m.sheet(lambda u, v, z=z, x=x: (x * (half(z + (u - 0.5) * 0.25) + 0.05 + 0.012 * math.sin(u * 9)), sheer(z) + 0.09 - 0.25 * v - 0.02 * math.sin(u * 6), z + (u - 0.5) * 0.25), 4, 3, (scaled(CLAY, 0.62), scaled(CLAY, 0.80), scaled(CLAY, 0.52))[i], CLOTH)
    # siphon on its trestle, with bellows and a cauldron
    for x in (-1, 1):
        beam(m, (x * 0.17, 0.16, 1.02), (x * 0.05, 0.60, 1.10), 0.036, TARRED)
        beam(m, (x * 0.17, 0.16, 1.26), (x * 0.05, 0.60, 1.14), 0.036, TARRED)
    m.tube([(0, 0.60, 0.72), (0, 0.63, 1.20), (0, 0.72, 1.72)], [0.070, 0.056, 0.040], BRASS, METAL, 10)
    m.tube([(0, 0.71, 1.68), (0, 0.735, 1.82), (0, 0.75, 1.90)], [0.050, 0.082, 0.060], BRASS, METAL, 10)
    m.tube([(0, 0.750, 1.885), (0, 0.752, 1.905)], 0.050, DARK_STEEL, METAL, 10)
    for z in (0.86, 1.12, 1.40):
        m.tube([(0, 0.60 + (z - 0.72) * 0.10, z - 0.02), (0, 0.60 + (z - 0.72) * 0.10, z + 0.02)], 0.074, IRON, METAL, 10)
    m.loft([(0.20, 0.10, 0.10), (0.28, 0.17, 0.17), (0.42, 0.18, 0.18), (0.52, 0.11, 0.11), (0.56, 0.13, 0.13)], BRASS, METAL, 12, at=(0, 0.62))
    m.tube([(0, 0.52, 0.62), (0, 0.60, 0.74)], 0.040, BRASS, METAL, 8)
    for x, z in ((-0.24, 0.30), (0.24, 0.28), (-0.20, 0.06), (0.22, 0.04), (0.0, 0.34)):
        m.loft([(0.17, 0.045, 0.045), (0.23, 0.080, 0.080), (0.31, 0.076, 0.076), (0.37, 0.034, 0.034), (0.40, 0.044, 0.044)], CLAY, STONE, 9, at=(x, z))
        m.tube([(x, 0.395, z), (x, 0.425, z)], [0.036, 0.030], CREAM, CLOTH, 7)
    shields(m, half, sheer, -1.02, 0.42, 6, False, 0.11)
    awning(m, half, sheer, -1.34, 0.50, TEAM)
    swan(m, -long / 2 + 0.03, 0.58, BRASS)
    rudders(m, half, sheer, -1.46)
    ram(m, long / 2 - 0.05, DARK_STEEL)
    top = lateen(m, -0.18, 0.10, 1.80, 1.90, -1.22, 3, fat=0.24)
    shrouds(m, half, sheer, top, (-0.55, 0.10))
    pennant(m, (0, 2.05, top.z), 0.56, 0.18)
    return m


SHIPS = {}
for side in ("crusader", "ayyubid"):
    for build in (galley, round_ship, fire_galley):
        SHIPS[f"{build.__name__}_{side}"] = ("units", lambda b=build, s=side: b(s))
