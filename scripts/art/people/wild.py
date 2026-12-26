"""Deer, boar, gulls and fish, and what those who hunt them leave lying."""

import math

from mathutils import Matrix, Vector

from sculpt import CLOTH, LEATHER, STONE, TIMBER, Sculpt, linear, mixed, scaled

from . import mounts
from .body import CREAM, SOOT

COAT = LEATHER
DEER = {
    "Neck": (0, 0.620, 0.225), "Head": (0, 0.905, 0.385), "Tail": (0, 0.640, -0.330),
    "UpperF": (0.080, 0.560, 0.180), "LowerF": (0.086, 0.290, 0.185), "UpperB": (0.080, 0.560, -0.215), "LowerB": (0.088, 0.290, -0.300),
}
BOAR = {
    "Neck": (0, 0.400, 0.210), "Head": (0, 0.390, 0.330), "Tail": (0, 0.440, -0.350),
    "UpperF": (0.098, 0.300, 0.190), "LowerF": (0.100, 0.150, 0.195), "UpperB": (0.098, 0.300, -0.225), "LowerB": (0.102, 0.155, -0.270),
}


def _legs(m, table, body, dark, thick, foot):
    """Haunch and shoulder run up into the barrel, so nothing shows where they join."""
    for side, x in (("L", -1), ("R", 1)):
        for end in "FB":
            (ux, uy, uz), (lx, ly, lz) = table["Upper" + end], table["Lower" + end]
            back = end == "B"
            wide, deep = thick * (1.0 if back else 0.85), thick * (1.75 if back else 1.25)
            fz = lz + (0.055 if back else 0.012)
            m.part = f"Upper{end}{side}"
            m.tube(
                [(x * ux * 0.80, uy + deep * 0.75, uz), (x * ux, uy - 0.02, uz + (0.01 if back else 0)), (x * lx, (uy + ly) / 2 - 0.02, uz * 0.45 + lz * 0.55), (x * lx, ly - 0.012, lz)],
                [(wide * 0.55, deep * 0.70), (wide, deep), (wide * 0.62, deep * 0.52), (wide * 0.38, wide * 0.46)],
                [body, body, body, mixed(body, dark, 0.4)], COAT, 10,
            )
            m.part = f"Lower{end}{side}"
            m.tube(
                [(x * lx, ly + 0.015, lz), (x * lx, ly - 0.03, lz), (x * lx, ly * 0.45, (lz + fz) / 2), (x * lx, 0.050, fz), (x * lx, 0.025, fz + 0.012)],
                [wide * 0.42, wide * 0.38, wide * 0.24, wide * 0.30, wide * 0.32],
                [mixed(body, dark, 0.4), mixed(body, dark, 0.6), dark, dark, dark], COAT, 7,
            )
            for cleft in (-1, 1):
                m.loft([(0.0, foot * 0.62, foot), (foot * 1.15, foot * 0.40, foot * 0.55)], SOOT, STONE, 6, at=(x * lx + cleft * foot * 0.42, fz + 0.020))


def _antlers(m):
    horn, tip = linear(0x9C7B55), linear(0xD9C9A6)
    for x in (-1, 1):
        beam = [(x * 0.026, 0.985, 0.375), (x * 0.075, 1.060, 0.335), (x * 0.135, 1.160, 0.325), (x * 0.140, 1.260, 0.365), (x * 0.105, 1.340, 0.420)]
        m.tube(beam, [0.013, 0.012, 0.011, 0.009, 0.003], [horn, horn, horn, mixed(horn, tip, 0.5), tip], STONE, 6)
        for k, reach in ((0, (0.012, 0.055, 0.075)), (1, (0.030, 0.060, 0.075)), (2, (0.055, 0.075, -0.030)), (3, (0.050, 0.065, -0.035))):
            at = Vector(beam[k]) + Vector((x * 0.006, 0.012, 0.0))
            way = Vector((x * reach[0], reach[1], reach[2]))
            m.tube([at, at + way * 0.55 + Vector((0, -0.006, 0)), at + way], [0.008, 0.007, 0.002], [horn, mixed(horn, tip, 0.5), tip], STONE, 5)


def deer(n=1):
    """The first is a stag, the others does, one still in its spots."""
    m = Sculpt(f"deer_{n}")
    mounts._joints(m, DEER, "")
    body = linear((0x8C5D38, 0xA6744A, 0xB4804F)[n - 1])
    dark, pale, back = scaled(body, 0.50), mixed(body, CREAM, 0.62), scaled(body, 0.78)
    m.part = "Body"
    path = [(0, 0.600, -0.385), (0, 0.610, -0.350), (0, 0.605, -0.265), (0, 0.590, -0.140), (0, 0.575, 0.020), (0, 0.575, 0.150), (0, 0.595, 0.250), (0, 0.615, 0.310)]
    m.tube(path, [(0.030, 0.035), (0.078, 0.088), (0.112, 0.122), (0.108, 0.116), (0.116, 0.130), (0.110, 0.138), (0.080, 0.112), (0.036, 0.058)], body, COAT, 14)
    m.tube([(0, 0.710, -0.290), (0, 0.698, -0.140), (0, 0.696, 0.020), (0, 0.708, 0.190)], [(0.022, 0.010), (0.034, 0.014), (0.034, 0.014), (0.026, 0.012)], back, COAT, 7)
    m.tube([(0, 0.500, -0.215), (0, 0.468, -0.090), (0, 0.452, 0.040), (0, 0.462, 0.150)], [(0.034, 0.016), (0.060, 0.022), (0.066, 0.022), (0.036, 0.016)], pale, COAT, 9)
    m.ball((0, 0.600, -0.362), (0.062, 0.076, 0.036), CREAM, COAT, 9, 5)
    if n > 1:
        for x in (-1, 1):
            for k in range(11 if n == 3 else 7):
                z, lift = -0.27 + k * (0.045 if n == 3 else 0.070), 0.035 * math.sin(k * 2.3)
                a = 0.62 + lift * 6
                m.ball((x * 0.114 * math.sin(a), 0.588 + 0.124 * math.cos(a), z), (0.008, 0.008, 0.010), CREAM, COAT, 5, 3)
    m.part = "Neck"
    ruff = 1.28 if n == 1 else 1.0
    m.tube(
        [(0, 0.575, 0.205), (0, 0.655, 0.275), (0, 0.760, 0.335), (0, 0.860, 0.372), (0, 0.925, 0.385)],
        [(0.078, 0.112), (0.064 * ruff, 0.092 * ruff), (0.047 * ruff, 0.064 * ruff), (0.038, 0.050), (0.032, 0.040)],
        [body, mixed(body, dark, 0.35) if n == 1 else body, body, body, body], COAT, 11,
    )
    m.tube([(0, 0.610, 0.335), (0, 0.720, 0.390), (0, 0.835, 0.415)], [(0.030, 0.014), (0.026, 0.014), (0.016, 0.010)], pale, COAT, 7)
    m.part = "Head"
    m.tube(
        [(0, 0.948, 0.350), (0, 0.950, 0.395), (0, 0.925, 0.450), (0, 0.888, 0.510), (0, 0.862, 0.550), (0, 0.854, 0.566)],
        [(0.030, 0.032), (0.045, 0.050), (0.041, 0.045), (0.027, 0.030), (0.023, 0.024), (0.012, 0.013)], [body, body, body, mixed(body, pale, 0.4), pale, SOOT], COAT, 10,
    )
    m.ball((0, 0.866, 0.566), (0.015, 0.012, 0.010), SOOT, STONE, 7, 4)
    for x in (-1, 1):
        m.tube([(x * 0.034, 0.968, 0.372), (x * 0.078, 1.000, 0.360), (x * 0.118, 1.022, 0.352)], [(0.012, 0.007), (0.026, 0.009), (0.003, 0.002)], [body, body, dark], COAT, 7, side=(0, 1, 0))
        m.ball((x * 0.040, 0.944, 0.430), (0.008, 0.012, 0.012), SOOT, STONE, 7, 4)
    if n == 1:
        _antlers(m)
    m.part = "Tail"
    m.tube([(0, 0.655, -0.350), (0, 0.620, -0.395), (0, 0.560, -0.410)], [(0.020, 0.014), (0.024, 0.014), (0.006, 0.005)], [body, dark, dark], COAT, 7)
    _legs(m, DEER, body, dark, 0.060, 0.019)
    return m


def boar(n=1):
    m = Sculpt(f"boar_{n}")
    mounts._joints(m, BOAR, "")
    body = linear((0x4C3D33, 0x5E4A3A)[n - 1])
    dark, pale = scaled(body, 0.55), mixed(body, linear(0x9A8468), 0.45)
    m.part = "Body"
    path = [(0, 0.395, -0.400), (0, 0.400, -0.365), (0, 0.395, -0.260), (0, 0.395, -0.110), (0, 0.410, 0.050), (0, 0.425, 0.180), (0, 0.415, 0.280), (0, 0.405, 0.330)]
    m.tube(path, [(0.040, 0.050), (0.092, 0.105), (0.132, 0.148), (0.142, 0.158), (0.146, 0.176), (0.142, 0.186), (0.108, 0.150), (0.060, 0.085)], [body, body, body, body, body, dark, dark, dark], COAT, 14)
    # The ridge of bristles stands highest over the shoulder.
    ridge = [(-0.270, 0.540, 0.018), (-0.120, 0.556, 0.026), (0.040, 0.592, 0.040), (0.160, 0.618, 0.052), (0.250, 0.570, 0.040)]
    m.tube([(0, y, z) for z, y, _ in ridge], [(0.016, h) for *_, h in ridge], dark, STONE, 6)
    for k in range(22):
        z = -0.25 + k * 0.024
        i = min(len(ridge) - 2, max(j for j in range(len(ridge)) if ridge[j][0] <= z)) if z < ridge[-1][0] else len(ridge) - 2
        t = (z - ridge[i][0]) / (ridge[i + 1][0] - ridge[i][0])
        y, h = (ridge[i][c] + (ridge[i + 1][c] - ridge[i][c]) * t for c in (1, 2))
        lean = 0.012 * math.sin(k * 2.1)
        m.tube([(lean * 0.4, y + h * 0.4, z), (lean, y + h * 1.45, z - 0.030)], [(0.010, 0.016), (0.002, 0.002)], scaled(dark, 0.8 + 0.3 * (k % 3)), STONE, 4)
    m.part = "Neck"
    m.tube([(0, 0.415, 0.170), (0, 0.412, 0.270), (0, 0.395, 0.360)], [(0.128, 0.166), (0.112, 0.140), (0.080, 0.098)], [dark, body, body], COAT, 12)
    m.part = "Head"
    m.tube(
        [(0, 0.415, 0.290), (0, 0.405, 0.360), (0, 0.370, 0.440), (0, 0.325, 0.520), (0, 0.292, 0.585), (0, 0.284, 0.600)],
        [(0.080, 0.092), (0.088, 0.098), (0.066, 0.074), (0.043, 0.048), (0.037, 0.038), (0.030, 0.031)], [body, body, body, mixed(body, pale, 0.5), pale, pale], COAT, 11,
    )
    m.ball((0, 0.284, 0.602), (0.036, 0.034, 0.012), linear(0x8A6458), COAT, 9, 4)
    for x in (-1, 1):
        m.ball((x * 0.013, 0.286, 0.612), (0.007, 0.008, 0.004), SOOT, STONE, 5, 3)
        m.tube([(x * 0.040, 0.292, 0.530), (x * 0.066, 0.300, 0.548), (x * 0.074, 0.340, 0.542)], [0.010, 0.009, 0.002], CREAM, STONE, 6)
        m.tube([(x * 0.052, 0.478, 0.320), (x * 0.082, 0.528, 0.308), (x * 0.096, 0.565, 0.322)], [(0.030, 0.012), (0.026, 0.011), (0.003, 0.002)], [dark, dark, dark], COAT, 7)
        m.ball((x * 0.066, 0.416, 0.418), (0.008, 0.010, 0.010), SOOT, STONE, 6, 4)
        m.tube([(x * 0.074, 0.360, 0.330), (x * 0.070, 0.318, 0.400)], [(0.012, 0.034), (0.004, 0.008)], pale, COAT, 6)
    m.part = "Tail"
    m.tube([(0, 0.450, -0.375), (0, 0.410, -0.420), (0, 0.330, -0.425), (0, 0.285, -0.418)], [0.012, 0.009, 0.012, 0.003], dark, COAT, 6)
    _legs(m, BOAR, body, dark, 0.074, 0.022)
    return m


def fallen(build, name, high):
    """The same beast on its side, legs slack and head thrown back."""
    source = build()
    m = Sculpt(name)
    m.part = m.joint("Body", (0, 0, 0))
    slack = {"Neck": 24, "UpperFL": -28, "UpperFR": -10, "UpperBL": 30, "UpperBR": 12}
    chain = {"Head": "Neck", "LowerFL": "UpperFL", "LowerFR": "UpperFR", "LowerBL": "UpperBL", "LowerBR": "UpperBR"}
    over = Matrix.Rotation(math.radians(84), 3, "Z")
    low = min((over @ p).y for _, points, *_ in source.pieces for p in points)
    for part, points, *rest in source.pieces:
        limb = chain.get(part, part)
        if limb in slack:
            turn, joint = Matrix.Rotation(math.radians(slack[limb]), 3, "X"), source.pivots[limb]
            points = [joint + turn @ (p - joint) for p in points]
        laid = []
        for p in points:
            q = over @ p
            # What lies underneath gives way to the ground.
            q.y = max(q.y - low - 0.05, 0.012) if not part.startswith(("Upper", "Lower")) else max((q.y - low - 0.05) * 0.8, 0.012)
            q.x += high / 2
            laid.append(q)
        m.pieces.append(("Body", laid, *rest))
    return m


WHITE, ASH, INK = linear(0xF1EFE8), linear(0x9BA3A8), linear(0x33363A)


def gull_body():
    m = Sculpt("gull_body")
    m.part = m.joint("gull_body", (0, 0, 0))
    m.tube([(0, 0.004, -0.150), (0, 0.006, -0.110), (0, 0.002, -0.040), (0, 0.004, 0.040), (0, 0.016, 0.100), (0, 0.028, 0.145), (0, 0.026, 0.176), (0, 0.022, 0.186)],
           [(0.018, 0.008), (0.030, 0.022), (0.048, 0.040), (0.050, 0.044), (0.034, 0.034), (0.031, 0.032), (0.020, 0.020), (0.010, 0.010)], WHITE, STONE, 11)
    m.tube([(0, 0.022, 0.180), (0, 0.018, 0.208), (0, 0.008, 0.222)], [(0.009, 0.010), (0.007, 0.008), (0.002, 0.003)], linear(0xE0A02E), STONE, 6)
    m.add([(-0.020, 0.008, -0.115), (0.020, 0.008, -0.115), (0.050, 0.004, -0.215), (0.018, 0.006, -0.228), (-0.018, 0.006, -0.228), (-0.050, 0.004, -0.215)], [(0, 1, 2, 3, 4, 5), (5, 4, 3, 2, 1, 0)], WHITE, STONE)
    for x in (-1, 1):
        m.ball((x * 0.026, 0.036, 0.152), 0.005, INK, STONE, 5, 3)
    return m


def gull_wing(side):
    x = -1 if side == "left" else 1
    m = Sculpt(f"gull_wing_{side}")
    m.part = m.joint(m.name, (0, 0, 0))
    # Along the wing: out, height, leading edge, trailing edge.
    ribs = [(0.030, 0.010, 0.066, -0.070), (0.120, 0.030, 0.082, -0.078), (0.230, 0.044, 0.088, -0.066), (0.340, 0.040, 0.060, -0.070), (0.440, 0.028, 0.010, -0.090), (0.540, 0.012, -0.060, -0.118), (0.600, 0.004, -0.110, -0.128)]
    points, colors, faces = [], [], []
    for lift, across in ((0.007, 1), (-0.004, -1)):
        for k, (out, y, lead, trail) in enumerate(ribs):
            for j in range(5):
                t = j / 4
                camber = lift * math.sin(math.pi * min(1, t * 1.4 + 0.1)) if j < 4 else 0
                points.append((x * out, y + camber + 0.010 * math.sin(math.pi * t) * (1 - k / 7), lead + (trail - lead) * t))
                top = INK if out > 0.40 else (WHITE if j == 4 or j == 0 else ASH)
                colors.append(top if across == 1 else (INK if out > 0.50 else WHITE))
    width = 5
    for sheet in (0, 1):
        base = sheet * len(ribs) * width
        for k in range(len(ribs) - 1):
            for j in range(4):
                quad = (base + k * width + j, base + k * width + j + 1, base + (k + 1) * width + j + 1, base + (k + 1) * width + j)
                faces.append(quad if (x == -1) == (sheet == 0) else quad[::-1])
    m.add(points, faces, colors, STONE)
    return m


def swimmer(name, back, flank, belly, tall, wide, fork, extras):
    """A fish along z, a unit long with its tail: head forward, its spine at
    the origin's height. `fork` is how far the tail is cut in."""
    m = Sculpt(name)
    # Along the fish: where, how tall, how wide.
    spine = [(0.500, 0.012, 0.010), (0.470, 0.40, 0.42), (0.400, 0.72, 0.76), (0.290, 0.95, 0.97), (0.150, 1.0, 1.0), (0.000, 0.88, 0.86), (-0.150, 0.62, 0.58), (-0.270, 0.33, 0.30), (-0.350, 0.15, 0.17), (-0.385, 0.13, 0.10)]
    seg, points, colors, faces = 14, [], [], []
    for n, (z, h, w) in enumerate(spine):
        h, w = (h * tall, w * wide) if n else (h, w)
        for i in range(seg):
            a = math.tau * i / seg
            up = math.sin(a)
            points.append((math.cos(a) * w, up * h * (1.0 if up > 0 else 1.08), z))
            tone = mixed(flank, back, min(1.0, max(0.0, up * 2.2 - 0.25))) if up > 0 else mixed(flank, belly, min(1.0, -up * 1.8))
            colors.append(scaled(tone, 0.94 + 0.10 * m.random.random()))
    for k in range(len(spine) - 1):
        for i in range(seg):
            a, b = k * seg + i, k * seg + (i + 1) % seg
            faces.append((a, b, b + seg, a + seg))
    faces += [tuple(range(seg))[::-1], tuple(range((len(spine) - 1) * seg, len(spine) * seg))]
    m.add(points, faces, colors, STONE)

    def fin(outline, color, thick=0.006, lie=False):
        """A blade standing on the middle line, or lying out to both sides."""
        sides = ((1, 0), (-1, 0)) if lie else ((0, 0),)
        for x, _ in sides:
            place = (lambda u, v, d: (x * u, v[0] + d, v[1])) if lie else (lambda u, v, d: (d, u, v))
            rows = [[place(*(p if lie else (p[0], p[1])), d) for p in outline] for d in (thick, -thick)]
            n = len(outline)
            rim = [(i, i + n, (i + 1) % n + n, (i + 1) % n) for i in range(n)]
            sheets = [tuple(range(n)), tuple(range(2 * n - 1, n - 1, -1)), *rim]
            m.add(rows[0] + rows[1], sheets, color, STONE)
            # Seen from either side, whichever way the outline was drawn.
            m.add(rows[0] + rows[1], [f[::-1] for f in sheets], color, STONE)

    fin([(0.030, -0.370), (tall * 1.55, -0.500), (tall * 1.50, -0.520), (0.0, -0.500 + fork), (-tall * 1.50, -0.520), (-tall * 1.55, -0.500), (-0.030, -0.370)], extras["tail"])
    fin([(tall * 0.92, 0.140), (tall * extras["sail"], 0.060), (tall * (extras["sail"] * 0.62), -0.030), (tall * 0.72, -0.100)], extras["fin"])
    fin([(-tall * 0.80, -0.060), (-tall * 1.50, -0.150), (-tall * 0.55, -0.180)], extras["fin"])
    fin([(wide * 0.80, (-0.020, 0.270)), (wide * extras["reach"], (-0.045, 0.110)), (wide * 0.80, (-0.030, 0.190))], extras["fin"], lie=True)
    for x in (-1, 1):
        m.ball((x * wide * 0.70, tall * 0.20, 0.405), 0.012, INK, STONE, 6, 4)
    if "finlets" in extras:
        for i in range(5):
            z = -0.18 - i * 0.038
            h = tall * (0.56 - i * 0.10)
            for up in (1, -1):
                fin([(up * h, z + 0.012), (up * (h + 0.030), z - 0.016), (up * (h - 0.010), z - 0.014)], extras["finlets"], 0.004)
    if "barbels" in extras:
        for x in (-1, 1):
            m.tube([(x * wide * 0.36, -0.018, 0.470), (x * wide * 1.10, -0.040, 0.420), (x * wide * 1.35, -0.040, 0.330)], [0.006, 0.004, 0.002], extras["fin"], STONE, 4)
    return m


def tunny():
    blue = linear(0x24405F)
    return swimmer("tunny", blue, linear(0x9DB4C2), linear(0xE8EDEB), 0.120, 0.088, 0.105,
                   {"tail": scaled(blue, 0.8), "fin": scaled(blue, 0.85), "sail": 1.75, "reach": 3.0, "finlets": linear(0xD9B23C)})


def carp():
    olive = linear(0x5A5227)
    return swimmer("carp", olive, linear(0xBD9A4B), linear(0xE6D8A8), 0.138, 0.088, 0.060,
                   {"tail": linear(0x94602F), "fin": linear(0x8A5A30), "sail": 1.55, "reach": 2.3, "barbels": True})


def net():
    """A cast net from above: a ring of corks a unit across its half, and what
    of the mesh shows through the water."""
    m = Sculpt("cast_net")
    cork, mesh = linear(0xD9A45A), linear(0xC9BE9C)
    count = 26
    ring = [(math.cos(math.tau * i / count), 0.02, math.sin(math.tau * i / count)) for i in range(count + 1)]
    m.tube(ring, 0.010, mesh, CLOTH, 4, caps=False)
    for x, y, z in ring[:-1]:
        m.ball((x, 0.026, z), (0.042, 0.036, 0.042), cork, TIMBER, 7, 4)
    for turn in range(2):
        for i in range(-4, 5):
            off = i / 5 * 1.12
            if abs(off) >= 0.98:
                continue
            reach = math.sqrt(1 - off * off)
            line = [(off, -0.05 - 0.20 * (1 - (t * 2 - 1) ** 2) * reach, (t * 2 - 1) * reach) for t in (0.0, 0.25, 0.5, 0.75, 1.0)]
            spun = [(x * 0.7071 - z * 0.7071, y, x * 0.7071 + z * 0.7071) if turn else (x * 0.7071 + z * 0.7071, y, -x * 0.7071 + z * 0.7071) for x, y, z in line]
            m.tube(spun, 0.0045, mesh, CLOTH, 3, caps=False)
    return m


WILD = {
    **{f"deer_{n}": ("units", lambda n=n: deer(n)) for n in (1, 2, 3)},
    **{f"boar_{n}": ("units", lambda n=n: boar(n)) for n in (1, 2)},
    "gull_body": ("units", gull_body),
    "gull_wing_left": ("units", lambda: gull_wing("left")),
    "gull_wing_right": ("units", lambda: gull_wing("right")),
    "tunny": ("units", tunny),
    "carp": ("units", carp),
    "cast_net": ("props", net),
    "carcass_deer": ("props", lambda: fallen(lambda: deer(2), "carcass_deer", 0.9)),
    "carcass_boar": ("props", lambda: fallen(lambda: boar(1), "carcass_boar", 0.6)),
}
