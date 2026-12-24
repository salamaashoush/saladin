"""Trees and brush.

A crown is a few lumps, each a solid ball shingled with leaves that hang
outward and down, so it is closed from above at any distance. Every detail
level keeps the same lumps: only the leaves on them get fewer and larger, and
the outline does not change as the camera climbs.
"""

import math

from mathutils import Vector, noise

from kit import linear, mixed, scaled
from sculpt import CLOTH, LEAF, TIMBER, Sculpt

BARK, PALE_BARK, GREY_BARK, PALM_BARK = linear(0x6B4E35), linear(0x9A8468), linear(0x81766A), linear(0x8A6A45)
GOLDEN = math.pi * (3 - math.sqrt(5))


def lump(s, centre, radii, dark, light, detail, leaves=64, leaf=0.145, hang=0.55, span=None, others=()):
    """`span` is the crown's (bottom, top), for the light that reaches down it."""
    c, r = Vector(centre), Vector(radii if isinstance(radii, tuple) else (radii,) * 3)
    if detail == 2:
        r *= 1.12
    low, high = span or (c.y - r.y, c.y + r.y)
    seg, rings = ((8, 5), (6, 4), (6, 3))[detail]
    own = s.random.uniform(0.90, 1.10)

    def tone(p, more=0.0):
        t = 0.55 * (p.y - low) / max(0.01, high - low) + 0.45 * ((p.y - c.y) / r.y * 0.5 + 0.5)
        return scaled(mixed(dark, light, max(0.0, min(1.0, t + more))), own)

    rows = []
    for k in range(rings + 1):
        a = -math.pi / 2 * 0.92 + math.pi * 0.96 * k / rings
        y = c.y + math.sin(a) * r.y
        w = max(0.05, math.cos(a))
        rows.append((y, r.x * w, r.z * w, 0, 0, tone(Vector((c.x, y, c.z)), 0.02 if detail else -0.10)))
    bump = s.random.uniform(0, 50)
    s.loft(rows, light, LEAF, seg=seg, at=(c.x, c.z), fold=lambda a, t: 1 + 0.16 * noise.noise(Vector((math.cos(a) * 1.6, math.sin(a) * 1.6, t * 3 + bump))))
    count = (leaves, round(leaves * 0.36), 0)[detail]
    size = leaf * (1.0, 1.55, 0)[detail]
    points, faces, colors = [], [], []
    for i in range(count):
        y = 1 - (i + 0.5) / count * 1.62
        ring = math.sqrt(max(0.0, 1 - y * y))
        a = i * GOLDEN + bump
        d = Vector((math.cos(a) * ring, y, math.sin(a) * ring))
        root = c + Vector((d.x * r.x, d.y * r.y, d.z * r.z)) * 0.93
        if any(((root.x - o.x) / q.x) ** 2 + ((root.y - o.y) / q.y) ** 2 + ((root.z - o.z) / q.z) ** 2 < 0.72 for o, q in others):
            continue
        # From here on `d` is the way the surface faces, which on a flat lump is not the way out of it.
        d = Vector((d.x / r.x, d.y / r.y, d.z / r.z)).normalized()
        down = Vector((d.x, -hang - 0.35 * abs(d.y), d.z)) if ring > 0.25 else Vector((math.cos(a), -0.25, math.sin(a)))
        down = (down - d * down.dot(d) * 0.72).normalized()
        across = d.cross(down).normalized()
        n = down.cross(across).normalized()
        if n.dot(d) < 0:
            n = -n
        long, wide = size * s.random.uniform(0.8, 1.25), size * s.random.uniform(0.42, 0.58)
        lift = size * 0.22
        base = len(points)
        points += [root - down * long * 0.42 + n * lift * 0.4, root + across * wide + n * lift * 0.35, root + down * long * 0.72 + n * lift, root - across * wide + n * lift * 0.35, root + n * lift * 1.25]
        ridge = scaled(tone(root, 0.10), s.random.uniform(0.84, 1.18))
        colors += [scaled(ridge, 0.82), scaled(ridge, 0.9), scaled(ridge, 1.12), scaled(ridge, 0.9), ridge]
        order = [(0, 1, 4), (1, 2, 4), (2, 3, 4), (3, 0, 4)] if detail == 0 else [(0, 1, 2), (0, 2, 3)]
        test = (points[base + 1] - points[base]).cross(points[base + 2] - points[base])
        faces += [tuple(base + j for j in (f if test.dot(d) > 0 else f[::-1])) for f in order]
    if points:
        s.add(points, faces, colors, LEAF)


def crown(s, lumps, dark, light, detail, **settings):
    bodies = [(Vector(c), Vector(r if isinstance(r, tuple) else (r,) * 3)) for c, r in lumps]
    span = (min(c.y - r.y for c, r in bodies), max(c.y + r.y for c, r in bodies))
    for i, (c, r) in enumerate(bodies):
        lump(s, c, tuple(r), dark, light, detail, span=span, others=bodies[:i] + bodies[i + 1 :], **settings)


def trunk(s, path, radii, color, detail, flare=1.6):
    seg = (8, 6, 4)[detail]
    path = [Vector(p) for p in path]
    if detail == 0 and flare:
        path = [path[0], path[0].lerp(path[1], 0.14), *path[1:]]
        radii = [radii[0] * flare, radii[0], *radii[1:]]
    s.tube(path, list(radii), [scaled(color, 0.75), *[color] * (len(path) - 1)], TIMBER, seg=seg)


def scatter(s, count, reach, y, size, squash=0.8, rise=0.0):
    """Lumps about a crown's axis: one in the middle and the rest around it."""
    out = [((0, y + rise, 0), (size * 1.12, size * squash * 1.1, size * 1.12))]
    start = s.random.uniform(0, math.tau)
    for i in range(count):
        a = start + math.tau * i / count + s.random.uniform(-0.22, 0.22)
        r = reach * s.random.uniform(0.82, 1.12)
        k = size * s.random.uniform(0.78, 1.06)
        out.append(((math.cos(a) * r, y + s.random.uniform(-0.16, 0.12), math.sin(a) * r), (k, k * squash, k)))
    return out


def broadleaf(n, detail):
    """Oak: wide, heavy, low."""
    s = Sculpt("oak", n)
    dark, light = linear(0x2F471D), linear(0x74953C)
    y = (1.25, 1.35, 1.15)[n - 1]
    trunk(s, [(0, -0.05, 0), (0.04, 0.45, 0.02), (0.0, 0.95, 0.0)], [0.12, 0.095, 0.08], BARK, detail)
    lumps = scatter(s, (6, 5, 6)[n - 1], 0.56, y, 0.46, rise=0.18)
    lumps += [((s.random.uniform(-0.25, 0.25), y + 0.50, s.random.uniform(-0.25, 0.25)), (0.42, 0.34, 0.42))]
    if detail < 2:
        for c, _ in lumps[1:4]:
            s.tube([(0, 0.62, 0), (c[0] * 0.75, c[1] - 0.12, c[2] * 0.75)], [0.055, 0.03], BARK, TIMBER, seg=5)
    crown(s, lumps, dark, light, detail)
    return s


def broadleaf_tall(n, detail):
    """Plane: a pale trunk and a crown in three storeys."""
    s = Sculpt("plane", n)
    dark, light = linear(0x35502A), linear(0x93AE4C)
    lean = (0.05, -0.08, 0.0)[n - 1]
    trunk(s, [(0, -0.05, 0), (lean, 0.7, 0), (lean * 0.5, 1.6, 0)], [0.115, 0.09, 0.06], PALE_BARK, detail)
    lumps = scatter(s, 5, 0.46, 1.32, 0.38, rise=0.1) + [((x, y + 0.60, z), r) for (x, y, z), r in scatter(s, 4, 0.32, 1.30, 0.37)]
    lumps += [((lean, 2.36, 0), (0.33, 0.36, 0.33))]
    crown(s, lumps, dark, light, detail, leaves=50)
    return s


def olive(n, detail):
    """Split, twisted bole under a loose silver crown."""
    s = Sculpt("olive", n)
    dark, light = linear(0x4B5836), linear(0x9BA872)
    spread = (0.30, 0.22, 0.36)[n - 1]
    trunk(s, [(0, -0.05, 0), (-0.08, 0.30, 0.03), (-spread, 0.78, 0.05)], [0.13, 0.085, 0.05], GREY_BARK, detail, flare=1.7)
    s.tube([(0.02, 0.16, 0), (0.12, 0.42, -0.04), (spread, 0.82, -0.06)], [0.10, 0.065, 0.04], GREY_BARK, TIMBER, seg=(7, 5, 4)[detail])
    lumps = [((-spread * 1.25, 1.02, 0.05), (0.37, 0.28, 0.36)), ((spread * 1.25, 1.06, -0.05), (0.39, 0.30, 0.36)), ((0.02, 1.26, 0.06), (0.38, 0.27, 0.36)), ((0.06, 1.0, 0.40), (0.30, 0.23, 0.28)), ((-0.02, 1.02, -0.38), (0.32, 0.24, 0.28))]
    crown(s, lumps, dark, light, detail, leaves=52, leaf=0.12)
    return s


def cedar(n, detail):
    """Level plates of foliage, wide at the base and flat at the top."""
    s = Sculpt("cedar", n)
    dark, light = linear(0x223E2A), linear(0x5E8450)
    tall = (2.7, 2.35, 3.0)[n - 1]
    trunk(s, [(0, -0.05, 0), (0, tall * 0.5, 0), (0, tall * 0.93, 0)], [0.13, 0.085, 0.03], BARK, detail)
    storeys = 5
    lumps = []
    for k in range(storeys):
        t = k / (storeys - 1)
        y, reach = 0.62 + t * (tall - 0.75), 0.68 * (1 - t) + 0.10
        arms = (4, 4, 3, 3, 1)[k]
        for i in range(arms):
            a = k * 0.9 + n + math.tau * i / arms
            r = 0.0 if arms == 1 else reach * s.random.uniform(0.82, 1.08)
            w = (0.42 - 0.13 * t) * s.random.uniform(0.92, 1.1)
            lumps.append(((math.cos(a) * r, y + s.random.uniform(-0.05, 0.05), math.sin(a) * r), (w, 0.115, w)))
            if detail == 0 and r:
                s.tube([(0, y - 0.10, 0), (math.cos(a) * r * 0.9, y - 0.05, math.sin(a) * r * 0.9)], [0.04, 0.018], BARK, TIMBER, seg=4)
    crown(s, lumps, dark, light, detail, leaves=36, leaf=0.115, hang=0.12)
    return s


def pine(n, detail):
    """Aleppo and stone pine: a leaning bare trunk under a flat-bottomed parasol."""
    s = Sculpt("pine", n)
    dark, light = linear(0x3A5526), linear(0x86A24B)
    lean = (0.16, -0.10, 0.05)[n - 1]
    top = (1.72, 1.95, 1.50)[n - 1]
    trunk(s, [(0, -0.05, 0), (lean * 0.3, top * 0.45, 0.02), (lean, top, 0)], [0.10, 0.075, 0.05], linear(0x80543A), detail)
    lumps = [((x + lean, y, z), (r[0], r[1] * (0.72 if i else 1.0), r[2])) for i, ((x, y, z), r) in enumerate(scatter(s, 5, 0.42, top, 0.36, squash=0.62, rise=0.16))]
    if detail < 2:
        for c, _ in lumps[1:]:
            s.tube([(lean * 0.7, top * 0.72, 0), (c[0], c[1] - 0.08, c[2])], [0.035, 0.018], linear(0x80543A), TIMBER, seg=4)
    crown(s, lumps, dark, light, detail, leaves=54, leaf=0.125, hang=0.2)
    return s


def cypress(n, detail):
    s = Sculpt("cypress", n)
    dark, light = linear(0x223A22), linear(0x567A3E)
    tall, wide = (2.7, 2.2, 3.1)[n - 1], (0.27, 0.25, 0.30)[n - 1]
    trunk(s, [(0, -0.05, 0), (0, 0.35, 0)], [0.07, 0.06], BARK, detail)
    lumps = [((s.random.uniform(-0.025, 0.025), 0.18 + tall * t, s.random.uniform(-0.025, 0.025)), (wide * w, tall * h, wide * w)) for t, w, h in ((0.20, 0.88, 0.19), (0.43, 1.0, 0.22), (0.66, 0.78, 0.20), (0.85, 0.45, 0.17))]
    crown(s, lumps, dark, light, detail, leaves=52, leaf=0.15, hang=1.6)
    return s


def acacia(n, detail):
    """Thorn tree of the dry country: forked stems and thin level canopies."""
    s = Sculpt("acacia", n)
    dark, light = linear(0x4A5626), linear(0x98A04C)
    trunk(s, [(0, -0.05, 0), (0.03, 0.45, 0)], [0.085, 0.06], GREY_BARK, detail)
    lumps = []
    for i in range(4):
        a = n * 1.3 + math.tau * i / 4 + s.random.uniform(-0.3, 0.3)
        r, y = (0.50, 0.44, 0.48, 0.10)[i], (1.24, 1.32, 1.20, 1.42)[i]
        tip = (math.cos(a) * r, y, math.sin(a) * r)
        s.tube([(0.03, 0.42, 0), (tip[0] * 0.5, 0.82, tip[2] * 0.5), (tip[0], y - 0.03, tip[2])], [0.045, 0.030, 0.015], GREY_BARK, TIMBER, seg=(5, 4, 3)[detail])
        lumps.append((tip, (0.50, 0.10, 0.48)))
    crown(s, lumps, dark, light, detail, leaves=44, leaf=0.11, hang=0.1)
    return s


def palm(n, detail):
    s = Sculpt("palm", n)
    tall, lean = (2.15, 1.75, 2.5)[n - 1], (0.18, -0.12, 0.28)[n - 1]
    path = [Vector((lean * t * t, -0.05 + (tall + 0.05) * t, 0)) for t in (0, 0.25, 0.5, 0.75, 1.0)]
    if detail == 0:
        # Old leaf bases ring the trunk.
        stops, radii = [], []
        for i in range(15):
            t = i / 14
            for k in (0.0, 0.8):
                at = min(1.0, t + k / 14)
                stops.append((lean * at * at, -0.05 + (tall + 0.05) * at, 0))
                radii.append((0.060 if k else 0.082) * (1.35 - 0.35 * min(1, t * 4)))
        s.tube(stops, radii, [scaled(PALM_BARK, 0.8 if i % 2 else 1.1) for i in range(len(stops))], TIMBER, seg=7)
    else:
        s.tube(path, 0.072, PALM_BARK, TIMBER, seg=5)
    head = path[-1]
    dark, light = linear(0x3F5E26), linear(0x9DB850)
    fronds = (22, 15, 11)[detail]
    for i in range(fronds):
        a, t = i * GOLDEN, (i + 0.5) / fronds
        rise, long = 0.95 - 1.25 * t, s.random.uniform(0.86, 1.05)
        side, out = Vector((-math.sin(a), 0, math.cos(a))), Vector((math.cos(a), 0, math.sin(a)))
        steps = (7, 4, 3)[detail]
        spine = [head + out * (long * u * (0.95 - 0.12 * u * u)) + Vector((0, 0.05 + rise * u - 0.92 * u * u * long, 0)) for u in (k / steps for k in range(steps + 1))]
        old = scaled(mixed(light, dark, 0.15 + 0.75 * t), s.random.uniform(0.88, 1.1))
        points, faces, colors = [], [], []
        for k in range(steps):
            p, q = spine[k], spine[k + 1]
            u = (k + 0.6) / steps
            wide = 0.24 * math.sin(math.pi * min(1.0, 0.18 + u * 0.80)) * (1.0, 1.05, 1.0)[detail]
            for hand in (-1, 1):
                base = len(points)
                tip = q + side * hand * wide + Vector((0, -wide * 0.42, 0)) + (q - p) * 0.35
                # A leaflet stops short of the next one, which saws the frond's edge.
                inner = p.lerp(q, 0.92)
                points += [p, inner, tip, p, inner, tip]
                colors += [scaled(old, 0.72), scaled(old, 0.8), scaled(old, 1.12)] * 2
                front = (0, 1, 2) if (inner - p).cross(tip - p).y > 0 else (0, 2, 1)
                faces += [tuple(base + j for j in front), tuple(base + 3 + j for j in front[::-1])]
        s.add(points, faces, colors, LEAF)
    if detail < 2:
        for i in range(3):
            a = 1.1 + i * 2.1
            s.ball((head.x + math.cos(a) * 0.12, head.y - 0.13, math.sin(a) * 0.12), (0.065, 0.11, 0.065), linear(0xB0702A), CLOTH, seg=6, rings=3)
    return s


def sapling(n, detail):
    s = Sculpt("sapling", n)
    trunk(s, [(0, -0.03, 0), (0.02, 0.35, 0)], [0.028, 0.02], BARK, detail, flare=1.2)
    lumps = [((0.02, 0.62, 0), (0.24, 0.27, 0.24)), ((0.10, 0.45, 0.06), (0.17, 0.14, 0.17)), ((-0.08, 0.50, -0.06), (0.17, 0.15, 0.17))]
    if n == 2:
        lumps = [((0, 0.60, 0), (0.17, 0.34, 0.17)), ((0.05, 0.38, 0.03), (0.20, 0.17, 0.20))]
    crown(s, lumps, linear(0x3E5A22), linear(0x9AB548), detail, leaves=26, leaf=0.11)
    return s


SHRUBS = {
    # dark, light, blossom
    1: (0x3B4A22, 0x8A9A48, None),
    2: (0x44542E, 0x93A568, None),
    3: (0x42561F, 0x8FA63C, 0xF2C230),
    4: (0x34522B, 0x7FA04A, 0xE0708C),
}


def shrub(n, detail):
    """1 kermes oak, 2 sage, 3 broom in flower, 4 oleander in flower."""
    s = Sculpt("shrub", n)
    dark, light, blossom = SHRUBS[n]
    tall = (0.20, 0.15, 0.25, 0.30)[n - 1]
    lumps = [((x * 1.0, y + tall * 0.75, z), (r[0], r[1], r[2])) for (x, y, z), r in scatter(s, (3, 4, 3, 3)[n - 1], 0.21, 0.0, 0.21, squash=tall / 0.21)]
    crown(s, lumps, linear(dark), linear(light), detail, leaves=26, leaf=0.10, hang=0.4)
    if blossom:
        tint = linear(blossom)
        for (x, y, z), r in lumps:
            for i in range((9, 5, 2)[detail]):
                a, up = i * GOLDEN + x * 9, s.random.uniform(0.35, 0.98)
                ring = math.sqrt(1 - up * up)
                size = (0.026, 0.038, 0.060)[detail]
                s.ball((x + math.cos(a) * ring * r[0] * 1.08, y + up * r[1] * 1.10, z + math.sin(a) * ring * r[2] * 1.08), (size, size * 0.8, size), scaled(tint, s.random.uniform(0.85, 1.15)), CLOTH, seg=4, rings=2)
    return s


def blade(s, root, tip, wide, color, bend=0.0):
    """Leaf blade seen from both sides, folded once where it droops."""
    root, tip = Vector(root), Vector(tip)
    along = tip - root
    side = Vector((along.z, 0, -along.x))
    side = side.normalized() if side.length > 1e-4 else Vector((1, 0, 0))
    side = side * wide / 2
    middle = root.lerp(tip, 0.55) + Vector((0, bend, 0))
    front = [root - side, root + side, middle + side * 0.9, middle - side * 0.9, tip]
    tints = [scaled(color, 0.78), scaled(color, 0.78), color, color, scaled(color, 1.2)]
    faces = [(0, 1, 2, 3), (3, 2, 4)]
    s.add(front + front, faces + [tuple(5 + i for i in f[::-1]) for f in faces], tints * 2, LEAF)


def reeds(n, detail):
    """Stand of reeds: green blades, pale stalks and brown or plumed heads."""
    s = Sculpt("reeds", n)
    spread = (0.26, 0.42, 0.34)[n - 1]
    green, straw = linear(0x86A04A), linear(0xCDBA76)
    for i in range((30, 14, 8)[detail] + (8 if n == 2 and not detail else 0)):
        a, r = i * GOLDEN, spread * math.sqrt((i + 0.5) / 34)
        x, z = math.cos(a) * r, math.sin(a) * r * (0.6 if n == 2 else 1)
        tall, lean = s.random.uniform(0.55, 1.05), s.random.uniform(0.08, 0.32)
        way = a + s.random.uniform(-0.8, 0.8)
        wide = (0.038, 0.060, 0.095)[detail]
        blade(s, (x, -0.03, z), (x + math.cos(way) * lean, tall, z + math.sin(way) * lean), wide, scaled(mixed(green, straw, s.random.random() ** 2 * 0.7), s.random.uniform(0.85, 1.12)), bend=0.06)
    for i in range((11, 6, 4)[detail]):
        a, r = i * GOLDEN + 1, spread * 0.9 * math.sqrt((i + 0.5) / 11)
        x, z = math.cos(a) * r, math.sin(a) * r * (0.6 if n == 2 else 1)
        tall = s.random.uniform(0.92, 1.28)
        tip = (x + s.random.uniform(-0.08, 0.08), tall, z + s.random.uniform(-0.08, 0.08))
        s.tube([(x, 0, z), tip], (0.014 if detail < 2 else 0.022), straw, TIMBER, seg=3, caps=False)
        if n == 3:
            s.ball((tip[0] + 0.02, tall + 0.06, tip[2]), (0.045, 0.13, 0.035), linear(0xCDB58A), CLOTH, seg=5, rings=3)
        else:
            s.ball((tip[0], tall, tip[2]), (0.032, 0.095, 0.032), linear(0x6A4326), CLOTH, seg=(6, 5, 4)[detail], rings=3 if not detail else 2)
    return s


def _of(build, n):
    return lambda detail: build(n, detail)


PLANTS = {}
for build, name, count in ((broadleaf, "tree_broadleaf", 3), (broadleaf_tall, "tree_broadleaf_tall", 3), (olive, "tree_olive", 3), (cedar, "tree_cedar", 3), (pine, "tree_pine", 3), (cypress, "tree_cypress", 3), (acacia, "tree_acacia", 3), (palm, "tree_palm", 3), (sapling, "prop_sapling", 2), (shrub, "prop_shrub", 4), (reeds, "prop_reeds", 3)):
    for n in range(1, count + 1):
        PLANTS[f"{name}_{n}"] = (_of(build, n), 3)
