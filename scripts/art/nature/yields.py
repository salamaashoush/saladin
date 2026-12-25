"""What the land gives: lodes to dig, wheat through its year, fish, and what older people left standing."""

import math

from mathutils import Matrix, Vector, noise

from kit import linear, mixed, scaled
from sculpt import CLOTH, LEAF, METAL, STONE, Sculpt

from .rocks import DEEP, MOSS, PALE, SOIL, WARM, block, weathered
from .trees import BARK, crown, trunk

FRESH = linear(0xE6DAC0)
RUST, OCHRE, ORE = linear(0x74452F), linear(0xA06C42), linear(0x453C42)
QUARTZ, GILT = linear(0xE9E4DA), linear(0xF2B62E)
TAR, STAIN = linear(0x14110F), linear(0x4B4036)


def _chips(s, count, reach, size, tint):
    for _ in range(count):
        a, own = s.random.uniform(0, math.tau), size * s.random.uniform(0.5, 1.2)
        r = reach * s.random.uniform(0.80, 1.12)
        block(s, (math.cos(a) * r, own * 0.20, math.sin(a) * r * 0.9), (own * 1.3, own * 0.7, own), turn=a * 5, tilt=(0.2, 0.1), cuts=2, bevel=0, tint=scaled(tint, s.random.uniform(0.85, 1.08)))


def lode_stone(n):
    """A quarry begun: beds of good limestone with a fresh pale face, and squared blocks ready to be carried."""
    s = Sculpt("lode_stone", n)
    flip = -1 if n == 2 else 1
    for x, z, w, d, high in ((-0.22, -0.26, 0.98, 0.74, 0.62), (0.40, -0.18, 0.66, 0.66, 0.40), (-0.52, 0.18, 0.52, 0.48, 0.26)):
        weathered(s, (x * flip, high * 0.40, z), (w * 1.15, high * 1.15, d * 1.15), turn=n * 0.9 + x, tilt=(0.07, 0.05 * flip), soft=20, planes=5, moss=0.45, sunk=0.10)
    # The working face, cut in steps.
    for k, (x, z, w, h, d) in enumerate(((0.02, 0.16, 0.50, 0.32, 0.34), (0.40, 0.24, 0.34, 0.20, 0.30))):
        block(s, (x * flip, h / 2 - 0.02, z), (w, h, d), turn=0.08 * flip, cuts=1, rough=0.03, bevel=0.05, tint=scaled(FRESH, 1.0 - 0.05 * k))
    ready = ((0.10, 0.62, 0.1), (0.42, 0.60, -0.3), (-0.26, 0.60, 0.5)) if n != 3 else ((0.30, 0.62, 0.2), (0.32, 0.61, 0.1))
    for k, (x, z, turn) in enumerate(ready):
        lift = 0.16 if n == 3 and k == 1 else 0.0
        block(s, (x * flip, 0.075 + lift, z), (0.26, 0.15, 0.17), turn=turn, cuts=0, rough=0.02, bevel=0.07, tint=scaled(FRESH, 0.94 + 0.04 * k))
    _chips(s, 9, 0.74, 0.09, FRESH)
    return s


def lode_iron(n):
    """Rusted gossan with dark ore showing in bands where it was struck."""
    s = Sculpt("lode_iron", n)

    def paint(p, up, seam, own):
        run = noise.noise(Vector((p.x * 5, p.y * 1.2, p.z * 5)) + Vector((n * 7, 0, 0)))
        own = mixed(own, OCHRE, max(0.0, min(0.7, 0.35 + run * 1.4)))
        return mixed(own, ORE, max(0.0, min(0.9, (noise.noise(p * 3.4 + Vector((0, n * 3, 0))) - 0.08) * 5)))

    for x, z, w, h, d in (((-0.16, -0.14, 0.94, 0.66, 0.78), (0.42, 0.10, 0.60, 0.42, 0.56), (-0.42, 0.38, 0.44, 0.26, 0.40)), ((0.18, -0.12, 0.90, 0.54, 0.84), (-0.42, 0.06, 0.62, 0.62, 0.54), (0.22, 0.46, 0.42, 0.26, 0.36)))[n - 1]:
        weathered(s, (x, h * 0.36, z), (w * 1.1, h * 1.2, d * 1.1), turn=x * 4 + n, tilt=(0.1, -0.08), soft=17, planes=9, tint=scaled(RUST, 1.1), paint=paint, sunk=0.09)
    for i in range(13):
        a, size = s.random.uniform(0.1, 3.0), s.random.uniform(0.05, 0.11)
        r = s.random.uniform(0.52, 0.74)
        block(s, (math.cos(a) * r, size * 0.32, math.sin(a) * r), (size * 1.3, size, size * 1.1), turn=a * 7, cuts=5, bevel=0.06, tint=scaled(ORE, s.random.uniform(0.9, 1.5)), surface=METAL if i % 3 == 0 else STONE)
    _chips(s, 7, 0.78, 0.07, OCHRE)
    return s


def lode_gold(n):
    """White quartz through dark rock, with the gold in it."""
    s = Sculpt("lode_gold", n)
    lean = 0.5 if n == 1 else -0.65

    def vein(p):
        return abs(p.x * math.cos(lean) + p.z * math.sin(lean) + 0.10 * noise.noise(p * 3)) / 0.10

    def paint(p, up, seam, own):
        return mixed(own, QUARTZ, max(0.0, min(1.0, 1.7 - vein(p))))

    for x, z, w, h, d in (((0.0, -0.10, 1.02, 0.66, 0.86), (0.46, 0.26, 0.50, 0.36, 0.46), (-0.48, 0.28, 0.46, 0.30, 0.44)), ((-0.12, 0.0, 0.94, 0.58, 0.92), (0.46, -0.18, 0.52, 0.48, 0.52), (0.30, 0.44, 0.38, 0.24, 0.36)))[n - 1]:
        weathered(s, (x, h * 0.36, z), (w * 1.1, h * 1.2, d * 1.1), turn=x * 3 + n, tilt=(0.08, 0.1), detail=4 if w > 0.9 else 3, soft=16, tint=scaled(DEEP, 1.05), paint=paint, moss=0.0, sunk=0.09)
    rock = [p for _, points, *_ in s.pieces for p in points if p.y > 0.10 and vein(p) < 0.9]
    s.random.shuffle(rock)
    heart = Vector((0, 0.1, 0))
    for p in rock[:26]:
        size = s.random.uniform(0.022, 0.048)
        out = p + (p - heart).normalized() * size * 0.3
        s.ball(out, (size, size * 0.8, size), scaled(GILT, s.random.uniform(0.9, 1.0)), STONE, seg=5, rings=3)
    for i in range(8):
        a, size = s.random.uniform(0, math.tau), s.random.uniform(0.05, 0.10)
        block(s, (math.cos(a) * 0.70, size * 0.3, math.sin(a) * 0.68), (size * 1.3, size * 0.9, size), turn=a * 5, cuts=4, bevel=0.06, tint=QUARTZ if i % 2 else scaled(DEEP, 1.1))
    return s


def lode_pitch(n):
    """Pitch come up out of the ground: a slow black pool in a ring of stained stone."""
    s = Sculpt("lode_pitch", n)
    wide = (0.62, 0.54)[n - 1]

    def shore(a):
        return wide * (1 + 0.16 * math.sin(2 * a + n) + 0.09 * math.sin(5 * a + 2 * n))

    seg = 28
    points, colors, faces = [], [], []
    for r, y, tint in ((1.26, -0.03, STAIN), (1.10, 0.035, scaled(STAIN, 0.7)), (0.98, 0.030, TAR)):
        for i in range(seg):
            a = math.tau * i / seg
            points.append((math.cos(a) * shore(a) * r, y, math.sin(a) * shore(a) * r * 0.86))
            colors.append(tint)
    for k in range(2):
        for i in range(seg):
            a, b = k * seg + i, k * seg + (i + 1) % seg
            faces.append((a, a + seg, b + seg, b))
    s.add(points, faces, colors, STONE)
    rim = [(math.cos(math.tau * i / seg) * shore(math.tau * i / seg) * 0.985, 0.032, math.sin(math.tau * i / seg) * shore(math.tau * i / seg) * 0.985 * 0.86) for i in range(seg)]
    s.add([(0, 0.045, 0), *rim], [(0, (i + 1) % seg + 1, i + 1) for i in range(seg)], TAR, METAL)
    for x, z, size in ((0.10, 0.12, 0.075), (-0.18, -0.06, 0.05), (0.26, -0.12, 0.04), (-0.05, 0.24, 0.03)):
        s.ball((x, 0.035, z), (size, size * 0.6, size), scaled(TAR, 1.3), METAL, seg=10, rings=4, low=0.0)

    def paint(p, up, seam, own):
        return mixed(own, TAR, max(0.0, min(0.92, 1.15 - p.y * 6 + 0.8 * noise.noise(p * 4))))

    count = 9
    for i in range(count):
        a = math.tau * (i + s.random.uniform(-0.3, 0.3)) / count + n
        if i in (2, 3):
            continue
        size = s.random.uniform(0.18, 0.36)
        r = shore(a) * 1.12 + size * 0.22
        weathered(s, (math.cos(a) * r, size * 0.28, math.sin(a) * r * 0.88), (size * 1.3, size * 1.05, size), turn=a * 3, detail=2, planes=7, soft=13, tint=scaled(DEEP, 1.1), paint=paint)
    return s


# -- wheat --------------------------------------------------------------

EARTH, LOOSE = linear(0x7A5B3C), linear(0xA58D66)
SPAN, ROWS = 1.90, 9
STRAW, GOLD, GREEN, YOUNG = linear(0xD9B565), linear(0xE3AE3C), linear(0x6E8F35), linear(0x93B444)


def _bed(s):
    """Ploughed earth, its edges buried so that it lies on uneven ground."""
    across, along = ROWS * 4, 10
    points, colors, faces = [], [], []
    # A plough turns where it can: no two furrows end alike.
    ends = [[s.random.uniform(0.90, 1.04) for _ in range(ROWS + 1)] for _ in range(2)]
    for i in range(across + 1):
        z = (i / across - 0.5) * SPAN
        row, part = divmod(i / 4, 1)
        reach = [side[int(row)] * (1 - part) + side[min(int(row) + 1, ROWS)] * part for side in ends]
        ridge = 0.5 - 0.5 * math.cos(math.tau * i / 4)
        for j in range(along + 1):
            x = (j / along - 0.5) * SPAN * reach[j > along / 2]
            rim = i in (0, across) or j in (0, along)
            inner = min(i / 4, (across - i) / 4, j, along - j)
            wave = noise.noise(Vector((x * 2.2, z * 5, 3)))
            points.append((x, -0.08 if rim else 0.012 + 0.050 * ridge + 0.012 * wave, z + 0.012 * wave))
            colors.append(mixed(LOOSE, scaled(EARTH, 0.66 + 0.40 * ridge + 0.12 * wave), min(inner * 0.75, 1)))
    for i in range(across):
        for j in range(along):
            a = i * (along + 1) + j
            faces.append((a, a + along + 1, a + along + 2, a + 1))
    s.add(points, faces, colors, STONE)


def _spike(s, foot, tip, wide, low, high, sides=3):
    """One blade, or a tuft of them seen from a horse."""
    foot, tip = Vector(foot), Vector(tip)
    knee = foot.lerp(tip, 0.55) + Vector((0, (tip.y - foot.y) * 0.10, 0))
    start = s.random.uniform(0, math.tau)
    ring = [Vector((math.cos(start + math.tau * k / sides), 0, math.sin(start + math.tau * k / sides))) for k in range(sides)]
    points = [foot + v * wide * 0.6 for v in ring] + [knee + v * wide for v in ring] + [tip]
    faces = [(k, k + sides, (k + 1) % sides + sides, (k + 1) % sides) for k in range(sides)]
    faces += [(k + sides, 2 * sides, (k + 1) % sides + sides) for k in range(sides)]
    s.add(points, faces, [low] * sides + [mixed(low, high, 0.6)] * sides + [high], LEAF)


def _ear(s, foot, way, long, wide, tint):
    foot, way = Vector(foot), Vector(way).normalized()
    side = way.cross(Vector((0.3, 0.1, 1))).normalized()
    other = way.cross(side)
    middle = foot + way * long * 0.42
    points = [foot, middle + side * wide, middle + other * wide, middle - side * wide, middle - other * wide, foot + way * long]
    faces = [(0, 1 + (k + 1) % 4, 1 + k) for k in range(4)] + [(5, 1 + k, 1 + (k + 1) % 4) for k in range(4)]
    s.add(points, faces, [scaled(tint, 0.72)] + [tint] * 4 + [scaled(tint, 1.1)], LEAF)


def _tufts(s, gap):
    for row in range(ROWS):
        z = ((row + 0.5) / ROWS - 0.5) * SPAN
        count = round((SPAN - 0.14) / gap)
        for i in range(count):
            x = ((i + 0.5) / count - 0.5) * (SPAN - 0.10)
            yield x + s.random.uniform(-0.3, 0.3) * gap, z + s.random.uniform(-0.028, 0.028)


def crop_stubble():
    s = Sculpt("crop_stubble")
    _bed(s)
    for x, z in _tufts(s, 0.085):
        high = s.random.uniform(0.05, 0.10)
        _spike(s, (x, 0.03, z), (x + s.random.uniform(-0.02, 0.02), 0.05 + high, z), 0.013, scaled(STRAW, 0.75), STRAW)
    # Sheaves stood together to dry.
    for x, z in ((-0.52, 0.42), (0.30, -0.10), (0.62, 0.58)):
        for k in range(6):
            a = math.tau * k / 6 + x
            foot, top = Vector((x + math.cos(a) * 0.105, 0.03, z + math.sin(a) * 0.105)), Vector((x + math.cos(a) * 0.035, 0.27, z + math.sin(a) * 0.035))
            s.tube([foot, foot.lerp(top, 0.62), top], [0.045, 0.030, 0.042], scaled(STRAW, 0.92), LEAF, seg=6)
            for j in range(3):
                b = a + (j - 1) * 0.8
                _ear(s, top, (math.cos(b) * 0.7, 1, math.sin(b) * 0.7), 0.11, 0.020, GOLD)
    return s


def crop_shoots():
    s = Sculpt("crop_shoots")
    _bed(s)
    for x, z in _tufts(s, 0.075):
        for _ in range(3):
            a, high = s.random.uniform(0, math.tau), s.random.uniform(0.09, 0.17)
            _spike(s, (x, 0.04, z), (x + math.cos(a) * 0.045, 0.05 + high, z + math.sin(a) * 0.045), 0.014, scaled(GREEN, 0.9), YOUNG)
    return s


def crop_green():
    s = Sculpt("crop_green")
    _bed(s)
    for x, z in _tufts(s, 0.080):
        for _ in range(4):
            a, high = s.random.uniform(0, math.tau), s.random.uniform(0.27, 0.43)
            _spike(s, (x, 0.03, z), (x + math.cos(a) * 0.085, high, z + math.sin(a) * 0.075), 0.021, scaled(GREEN, 0.55), mixed(GREEN, YOUNG, s.random.random()))
    return s


def crop_ripe():
    s = Sculpt("crop_ripe")
    _bed(s)
    for x, z in _tufts(s, 0.088):
        gust = noise.noise(Vector((x * 1.6, z * 1.6, 0))) * 0.10
        tint = mixed(STRAW, GOLD, s.random.uniform(0.2, 1.0))
        for _ in range(3):
            a, high = s.random.uniform(0, math.tau), s.random.uniform(0.36, 0.46)
            top = Vector((x + math.cos(a) * 0.045 + 0.05 + gust, high, z + math.sin(a) * 0.045))
            _spike(s, (x, 0.03, z), top, 0.017, scaled(STRAW, 0.55), scaled(tint, 0.9))
            _ear(s, top - Vector((0, 0.02, 0)), (0.42 + gust * 2 + math.cos(a) * 0.35, 1, math.sin(a) * 0.35), 0.135, 0.024, tint)
    return s


def crop_lodged():
    """Beaten flat by rain and past its day."""
    s = Sculpt("crop_lodged")
    _bed(s)
    for x, z in _tufts(s, 0.095):
        fall = noise.noise(Vector((x * 1.3, z * 1.3, 8))) * 3.0 + 0.4
        tint = scaled(mixed(STRAW, SOIL, s.random.uniform(0.25, 0.6)), 0.9)
        for _ in range(3):
            a = fall + s.random.uniform(-0.45, 0.45)
            long, high = s.random.uniform(0.20, 0.32), s.random.uniform(0.06, 0.14)
            top = Vector((x + math.cos(a) * long, high, z + math.sin(a) * long))
            _spike(s, (x, 0.03, z), top, 0.017, scaled(tint, 0.6), tint)
            _ear(s, top, (math.cos(a), -0.15, math.sin(a)), 0.11, 0.021, tint)
    return s


# -- orchard -------------------------------------------------------------

TURF, FRUIT, PETAL = linear(0x6B7D3A), (linear(0xE8872A), linear(0xD9482E), linear(0xEFA63A)), (linear(0xF6E9EA), linear(0xEDB9C4))


def _grove(name, dots=0, size=0.0, tints=()):
    """Four fruit trees in their dug rings, one quarter of an orchard's rows."""
    s = Sculpt(name)
    for x, z in ((-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)):
        x, z = x + s.random.uniform(-0.05, 0.05), z + s.random.uniform(-0.05, 0.05)
        s.loft([(-0.05, 0.27, 0.27, 0, 0, LOOSE), (0.030, 0.23, 0.23, 0, 0, EARTH), (0.012, 0.13, 0.13, 0, 0, scaled(EARTH, 0.7))], EARTH, STONE, seg=11, at=(x, z), fold=lambda a, t: 1 + 0.10 * math.sin(a * 3 + x * 9))
        high, lean = s.random.uniform(0.92, 1.08), s.random.uniform(-0.05, 0.05)
        trunk(s, [(x, -0.03, z), (x + lean, 0.24, z), (x + lean * 0.6, 0.52 * high, z)], [0.045, 0.036, 0.028], BARK, 0, flare=1.4)
        turn = s.random.uniform(0, math.tau)
        lumps = [((x + lean * 0.6, 0.86 * high, z), (0.27, 0.25, 0.27))]
        for k in range(4):
            a = turn + math.tau * k / 4
            lumps.append(((x + math.cos(a) * 0.19, (0.68 + 0.05 * (k % 2)) * high, z + math.sin(a) * 0.19), (0.215, 0.18, 0.215)))
        crown(s, lumps, linear(0x37551F), linear(0x86A83E), 0, leaves=30, leaf=0.095)
        for (cx, cy, cz), r in lumps:
            for i in range(dots):
                y = 0.92 - 1.35 * (i + 0.5) / dots
                a, ring = i * 2.399963 + cx * 9 + cz * 5, math.sqrt(max(0.0, 1 - y * y))
                p = Vector((cx + math.cos(a) * ring * r[0] * 1.08, cy + y * r[1] * 1.08, cz + math.sin(a) * ring * r[2] * 1.08))
                k = size * s.random.uniform(0.85, 1.15)
                s.ball(p, (k, k * 0.92, k), scaled(s.random.choice(tints), s.random.uniform(0.9, 1.1)), CLOTH, seg=5, rings=3)
    return s


def grove_leaf():
    return _grove("grove_leaf")


def grove_blossom():
    return _grove("grove_blossom", 17, 0.030, PETAL)


def grove_fruit():
    return _grove("grove_fruit", 7, 0.040, FRUIT)


# -- fish ---------------------------------------------------------------

BACK, SILVER, FOAM = linear(0x3E6470), linear(0xC9D6D4), linear(0xF2F6F3)


def _fish(s, at, way, long, pitch=0.0, bend=0.0):
    """`way` is the angle it swims at, `pitch` how steeply it leaps."""
    spine = ((0.0, 0.012, 0.010), (0.08, 0.075, 0.050), (0.30, 0.135, 0.080), (0.55, 0.105, 0.062), (0.80, 0.045, 0.026), (0.90, 0.032, 0.014))
    turn = Matrix.Rotation(-way, 3, "Y") @ Matrix.Rotation(pitch, 3, "Z")
    seg = 10

    def set_down(p):
        curve = bend * (p.x + 0.0) ** 2
        return Vector(at) + turn @ (Vector((p.x, p.y, p.z + curve)) * long)

    points, colors, faces = [], [], []
    for t, tall, wide in spine:
        for i in range(seg):
            a = math.tau * i / seg
            points.append(set_down(Vector((0.45 - t, math.sin(a) * tall, math.cos(a) * wide))))
            colors.append(mixed(SILVER, BACK, max(0.0, min(1.0, 0.45 + math.sin(a) * 1.3))))
    for k in range(len(spine) - 1):
        for i in range(seg):
            a, b = k * seg + i, k * seg + (i + 1) % seg
            faces.append((a, b, b + seg, a + seg))
    faces.append(tuple(range(seg))[::-1])
    s.add(points, faces, colors, METAL)
    fin = scaled(BACK, 0.8)
    for outline in (((-0.42, 0.0), (-0.60, 0.15), (-0.53, 0.0), (-0.60, -0.13)), ((0.12, 0.11), (-0.02, 0.21), (-0.14, 0.10))):
        flat = [set_down(Vector((x, y, 0.012))) for x, y in outline] + [set_down(Vector((x, y, -0.012))) for x, y in outline]
        n = len(outline)
        s.add(flat, [tuple(range(n)), tuple(range(2 * n - 1, n - 1, -1)), *((i, i + n, (i + 1) % n + n, (i + 1) % n) for i in range(n))], fin, METAL)


def _ripple(s, x, z, wide):
    seg = 16
    for r, thick in ((wide, 0.012), (wide * 1.7, 0.007)):
        points = [(x + math.cos(math.tau * i / seg) * (r + d), 0.012 + h, z + math.sin(math.tau * i / seg) * (r + d)) for d, h in ((-thick, 0), (0, 0.010), (thick, 0)) for i in range(seg)]
        s.add(points, [(k * seg + i, k * seg + (i + 1) % seg, (k + 1) * seg + (i + 1) % seg, (k + 1) * seg + i) for k in range(2) for i in range(seg) if (i + k * 5) % 8 != 3], linear(0x9CC6CF), STONE)


def _shoal(name, count, reach, long, leaps):
    """They circle; the whole of it is turned slowly by whoever draws it."""
    s = Sculpt(name)
    for i in range(count):
        a = math.tau * (i + s.random.uniform(-0.3, 0.3)) / count
        r = reach * s.random.uniform(0.45, 1.0)
        x, z = math.cos(a) * r, math.sin(a) * r
        ahead = math.atan2(-x, z)
        size = long * s.random.uniform(0.8, 1.15)
        if i in leaps:
            _fish(s, (x, 0.13 + size * 0.22, z), ahead, size, pitch=0.55 if i % 2 else -0.35, bend=0.25)
            _ripple(s, x - math.cos(ahead) * size * 0.45, z - math.sin(ahead) * size * 0.45, size * 0.24)
            for _ in range(5):
                drop = s.random.uniform(0.008, 0.018)
                s.ball((x + s.random.uniform(-0.16, 0.16), s.random.uniform(0.03, 0.18), z + s.random.uniform(-0.16, 0.16)), drop, FOAM, STONE, seg=5, rings=3)
        else:
            _fish(s, (x, -0.02, z), ahead, size, bend=0.18)
    return s


# -- ruins --------------------------------------------------------------

OLD = linear(0xD2C19C)


def _drum(s, x, z, low, high, wide, tilt=None, broken=False):
    """A fluted length of column; `tilt` lays it on its side toward that angle."""
    seg, long = 20, high - low
    points, colors, faces = [], [], []
    for k, share in enumerate((0.0, 0.04, 0.96, 1.0)):
        for i in range(seg):
            a = math.tau * i / seg
            r = wide * (1.0 if i % 2 else 0.90) * (0.95 if k in (0, 3) else 1.0)
            y = share * long
            if broken and k >= 2:
                y -= 0.10 * (1 + math.cos(a * 2 + x * 7)) + 0.05 * math.sin(3 * a)
            p = Vector((math.cos(a) * r, y, math.sin(a) * r))
            if tilt is None:
                p += Vector((x, low, z))
            else:
                p = Matrix.Rotation(-tilt, 3, "Y") @ Vector((p.y - long / 2, p.x + wide * 0.8, p.z)) + Vector((x, low, z))
            tone = scaled(OLD, (0.98 if i % 2 else 0.74) * (0.92 + 0.22 * noise.noise(p * 3)))
            green = max(0.0, min(0.6, 0.55 - p.y * 1.6 + 0.8 * noise.noise(p * 2.4)))
            points.append(p)
            colors.append(mixed(tone, MOSS, green * 0.7))
    for k in range(3):
        for i in range(seg):
            a, b = k * seg + i, k * seg + (i + 1) % seg
            faces.append((a, a + seg, b + seg, b) if tilt is None else (a, b, b + seg, a + seg))
    top, end = tuple(range(3 * seg, 4 * seg)), tuple(range(seg))
    faces += [top[::-1], end] if tilt is None else [top, end[::-1]]
    s.add(points, faces, colors, STONE)


def _ashlar(s, centre, size, turn=0.0, tilt=(0.0, 0.0), moss=0.5):
    block(s, centre, size, turn=turn, tilt=tilt, cuts=1, rough=0.035, bevel=0.05, tint=scaled(OLD, s.random.uniform(0.86, 1.04)), moss=moss)


def ruin_columns():
    """The corner of a temple nobody remembers the god of."""
    s = Sculpt("ruin_columns")
    for x in range(4):
        for z in range(3):
            if (x, z) not in ((3, 0), (3, 1)):
                _ashlar(s, (x * 0.60 - 0.90, 0.02, z * 0.60 - 0.60), (0.60, 0.22 + 0.02 * ((x + z) % 2), 0.60), moss=0.9)
    for x, z, high, broken in ((-0.90, -0.60, 1.62, False), (-0.30, -0.60, 1.62, False), (0.30, -0.60, 0.92, True), (-0.90, 0.0, 1.20, True), (-0.90, 0.60, 0.44, True), (0.30, 0.60, 0.30, True)):
        _ashlar(s, (x, 0.17, z), (0.40, 0.09, 0.40), moss=0.4)
        low, drums = 0.21, max(1, round(high / 0.5))
        for k in range(drums):
            _drum(s, x, z, low + high * k / drums, low + high * (k + 1) / drums, 0.150 - 0.012 * k, broken=broken and k == drums - 1)
        if not broken:
            s.loft([(low + high, 0.13, 0.13), (low + high + 0.08, 0.21, 0.21), (low + high + 0.10, 0.21, 0.21)], scaled(OLD, 0.95), STONE, seg=16, at=(x, z))
            _ashlar(s, (x, low + high + 0.14, z), (0.44, 0.09, 0.44))
    _ashlar(s, (-0.60, 2.10, -0.60), (1.12, 0.24, 0.36), moss=0.8)
    for x, z, a in ((0.95, -0.30, 0.5), (0.72, 0.18, 1.1), (1.12, 0.40, 2.3)):
        _drum(s, x, z, 0.0, 0.46, 0.14, tilt=a)
    _ashlar(s, (0.55, 0.06, 0.98), (0.44, 0.16, 0.30), turn=0.7, tilt=(0.2, 0.1))
    _chips(s, 10, 1.25, 0.12, OLD)
    return s


def ruin_arch():
    """One bay of an aqueduct, with the spring of the next."""
    s = Sculpt("ruin_arch")
    span, foot = 0.62, 0.92
    for side in (-1, 1):
        for k in range(4):
            _ashlar(s, (side * (span + 0.24), foot * (k + 0.5) / 4 - 0.03, 0), (0.50 - 0.01 * k, foot / 4 + 0.015, 0.56), moss=0.7 if k == 0 else 0.2)
        _ashlar(s, (side * (span + 0.24), foot + 0.02, 0), (0.60, 0.09, 0.64))
    stones = 11
    for k in range(stones):
        a = math.pi * (k + 0.5) / stones
        r = span + 0.13
        block(s, (math.cos(a) * r, foot + 0.06 + math.sin(a) * r, 0), (0.27, math.pi * r / stones * 1.04, 0.54), tilt=(0.0, a), cuts=0, rough=0.02, bevel=0.05, tint=scaled(OLD, 0.90 + 0.12 * (k % 2)))
    top = foot + 0.06 + span + 0.30
    for k in range(6):
        x = (k - 2.5) * 0.33
        if k == 5:
            continue
        _ashlar(s, (x, top + 0.06, 0), (0.34, 0.16, 0.58), moss=0.9)
    for side in (-1, 1):
        for k in range(3):
            if side > 0 and k == 2:
                continue
            _ashlar(s, (side * (span + 0.30), foot + 0.19 + k * 0.24, 0), (0.36 - (0.10 * k if k < 2 else 0.22), 0.25, 0.50), moss=0.2)
    for x, z, turn in ((-1.30, 0.36, 0.5), (-1.55, -0.10, 1.4), (-0.95, 0.52, 2.2), (0.20, 0.55, 0.3)):
        _ashlar(s, (x, 0.09, z), (0.32, 0.22, 0.26), turn=turn, tilt=(0.15, -0.2), moss=0.7)
    return s


def ruin_circle():
    """Stones set up before anybody wrote anything down."""
    s = Sculpt("ruin_circle")
    count = 8
    for i in range(count):
        a = math.tau * i / count + 0.2
        x, z = math.cos(a) * 1.05, math.sin(a) * 1.05
        high = (0.95, 0.80, 1.05, 0.34, 0.86, 1.10, 0.72, 0.92)[i]
        if i == 6:
            weathered(s, (x * 1.12, 0.09, z * 1.12), (0.92, 0.26, 0.40), turn=-a + 0.6, soft=12, tint=PALE, moss=1.0, sunk=0.08)
            continue
        lean = s.random.uniform(-0.12, 0.12)
        weathered(s, (x, high * 0.42, z), (0.24, high * 1.16, 0.46), turn=-a, tilt=(lean, lean * 0.7), soft=11, planes=7, tint=mixed(PALE, WARM, s.random.uniform(0.0, 0.5)), moss=0.9, sunk=0.16)
    weathered(s, (0.05, 0.08, 0.0), (0.72, 0.26, 0.46), turn=0.4, soft=14, tint=PALE, moss=0.6, sunk=0.06)
    return s


def _one(build):
    return (lambda detail: build(), 1)


YIELDS = {f"{build.__name__}_{n}": _one(lambda build=build, n=n: build(n)) for build, count in ((lode_stone, 3), (lode_iron, 2), (lode_gold, 2), (lode_pitch, 2)) for n in range(1, count + 1)}
YIELDS |= {build.__name__: _one(build) for build in (crop_stubble, crop_shoots, crop_green, crop_ripe, crop_lodged, grove_leaf, grove_blossom, grove_fruit, ruin_columns, ruin_arch, ruin_circle)}
YIELDS |= {"fish_school": _one(lambda: _shoal("fish_school", 7, 0.44, 0.30, (1, 4))), "fish_shoal": _one(lambda: _shoal("fish_shoal", 13, 0.74, 0.40, (1, 5, 10)))}
