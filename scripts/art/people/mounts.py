"""Horses, camels, mules and oxen on the client's four-legged joints."""

import math

from mathutils import Vector

from sculpt import CLOTH, LEATHER, METAL, SKIN, STONE, TEAM, TIMBER, linear, mixed, scaled

from .body import BRASS, CREAM, DARK_HIDE, DARK_STEEL, HIDE, LINEN, SOOT

COATS = {
    "bay": (0x6E4630, 0x1D1310, 0x2A1A12), "chestnut": (0x875436, 0x6F432B, 0x54301F), "grey": (0xB9B4AA, 0x8B8780, 0x6C6862),
    "black": (0x35291F, 0x15100E, 0x1A1310), "dun": (0xB08A55, 0x3A281A, 0x4A3421), "white": (0xD9D2C4, 0xB7AFA0, 0x9A9184),
}
HORSE = {
    "Neck": (0, 0.916, 0.3625), "Head": (0, 1.315, 0.60), "Tail": (0, 0.909, -0.479),
    "UpperF": (0.134, 0.85, 0.3025), "LowerF": (0.1475, 0.444, 0.306), "UpperB": (0.134, 0.825, -0.355), "LowerB": (0.1475, 0.369, -0.4625),
}
COAT = LEATHER


def _joints(figure, table, prefix):
    for name in ("Neck", "Head", "Tail"):
        figure.joint(prefix + name, table[name])
    for end in "FB":
        for joint in ("Upper", "Lower"):
            x, y, z = table[joint + end]
            figure.joint(f"{prefix}{joint}{end}L", (-x, y, z))
            figure.joint(f"{prefix}{joint}{end}R", (x, y, z))


def horse(figure, coat="bay", armour=None, blanket=None, prefix="Horse", trim=None, saddle=True, housing=None):
    """`armour` drapes a full caparison, `blanket` only a saddlecloth, and a
    `housing` covers the back down to the knee and leaves the horse to be seen."""
    body, points, mane = (linear(c) for c in COATS[coat])
    _joints(figure, HORSE, prefix)
    f = figure
    f.part = "Body"
    belly = scaled(body, 0.82)
    f.tube([(0, 0.830, -0.590), (0, 0.845, -0.545), (0, 0.855, -0.43), (0, 0.832, -0.24), (0, 0.815, 0.0), (0, 0.835, 0.22), (0, 0.850, 0.38), (0, 0.860, 0.455)],
           [(0.05, 0.06), (0.125, 0.130), (0.178, 0.175), (0.176, 0.170), (0.182, 0.180), (0.170, 0.182), (0.130, 0.150), (0.060, 0.080)], [body, body, body, belly, belly, body, body, body], COAT, 14)
    if saddle:
        f.tube([(0, 0.992, -0.19), (0, 1.010, -0.10), (0, 1.000, 0.05), (0, 1.030, 0.135)], [(0.115, 0.030), (0.135, 0.040), (0.120, 0.036), (0.070, 0.030)], HIDE, LEATHER, 10)
        f.box((0, 1.075, -0.185), (0.200, 0.150, 0.030), HIDE, LEATHER, taper=0.8)
        f.box((0, 1.085, 0.150), (0.115, 0.115, 0.030), HIDE, LEATHER, taper=0.6)

    f.part = prefix + "Neck"
    f.tube([(0, 0.850, 0.300), (0, 0.960, 0.400), (0, 1.110, 0.500), (0, 1.240, 0.570), (0, 1.325, 0.605)], [(0.115, 0.165), (0.098, 0.142), (0.072, 0.112), (0.060, 0.090), (0.052, 0.070)], body, COAT, 11)
    if not armour:
        f.tube([(0, 1.000, 0.265), (0, 1.135, 0.375), (0, 1.275, 0.475), (0, 1.385, 0.560)], [(0.020, 0.030), (0.026, 0.050), (0.026, 0.052), (0.018, 0.034)], mane, STONE, 6)
    snug = 0.024 if armour else 0.004
    for x in (-1, 1):
        f.tube([(x * (0.056 + snug), 1.205, 0.590), (x * (0.071 + snug), 1.120, 0.480), (x * (0.096 + snug), 0.990, 0.345), (x * 0.060, 1.015, 0.170)], [(0.004, 0.010)] * 4, DARK_HIDE, LEATHER, 4)
    f.part = prefix + "Head"
    f.tube([(0, 1.355, 0.565), (0, 1.345, 0.640), (0, 1.268, 0.720), (0, 1.180, 0.795), (0, 1.128, 0.835), (0, 1.108, 0.850)], [(0.048, 0.052), (0.064, 0.078), (0.056, 0.066), (0.041, 0.047), (0.045, 0.046), (0.026, 0.028)],
           [body, body, body, mixed(body, points, 0.35), mixed(body, points, 0.75), points], COAT, 10)
    for x in (-1, 1):
        ears, tint, kind = 1.0, body, COAT
        f.tube([(x * 0.034, 1.375, 0.585), (x * 0.044, 1.375 + 0.062 * ears, 0.580), (x * 0.050, 1.375 + 0.115 * ears, 0.590)], [(0.020 * ears, 0.014 * ears), (0.022 * ears, 0.013 * ears), (0.003, 0.003)], tint, kind, 6)
        f.ball((x * 0.056, 1.315, 0.665), (0.010, 0.014, 0.014), SOOT, STONE, 6, 4)
        f.tube([(x * 0.054, 1.372, 0.600), (x * 0.058, 1.268, 0.722), (x * 0.050, 1.172, 0.790)], [(0.004, 0.012)] * 3, DARK_HIDE, LEATHER, 4, side=(1, 0, 0))
    f.tube([(-0.052, 1.195, 0.795), (0, 1.228, 0.830), (0.052, 1.195, 0.795)], 0.009, DARK_HIDE, LEATHER, 5, side=(0, 1, 0))
    f.part = prefix + "Tail"
    f.tube([(0, 0.930, -0.520), (0, 0.895, -0.640), (0, 0.735, -0.690), (0, 0.560, -0.690), (0, 0.430, -0.670)], [(0.026, 0.030), (0.036, 0.042), (0.048, 0.054), (0.044, 0.048), (0.010, 0.014)], mane, STONE, 7)
    for side, x in (("L", -1), ("R", 1)):
        f.part = f"{prefix}UpperF{side}"
        f.tube([(x * 0.120, 0.905, 0.300), (x * 0.136, 0.740, 0.300), (x * 0.146, 0.560, 0.304), (x * 0.1475, 0.430, 0.306)], [(0.058, 0.082), (0.056, 0.074), (0.040, 0.046), (0.036, 0.040)], [body, body, body, mixed(body, points, 0.4)], COAT, 8)
        f.part = f"{prefix}LowerF{side}"
        f.tube([(x * 0.1475, 0.465, 0.308), (x * 0.1475, 0.400, 0.306), (x * 0.1475, 0.250, 0.306), (x * 0.1475, 0.130, 0.310), (x * 0.1475, 0.070, 0.325)], [0.038, 0.034, 0.024, 0.027, 0.032], [mixed(body, points, 0.4), points, points, points, points], COAT, 7)
        f.loft([(0.0, 0.043, 0.050), (0.060, 0.033, 0.036)], SOOT, STONE, 8, at=(x * 0.1475, 0.338))
        f.part = f"{prefix}UpperB{side}"
        f.tube([(x * 0.118, 0.900, -0.400), (x * 0.138, 0.720, -0.375), (x * 0.146, 0.545, -0.405), (x * 0.1475, 0.400, -0.455), (x * 0.1475, 0.355, -0.465)], [(0.066, 0.118), (0.068, 0.112), (0.048, 0.066), (0.034, 0.042), (0.031, 0.036)], [body, body, body, mixed(body, points, 0.3), mixed(body, points, 0.5)], COAT, 8)
        f.part = f"{prefix}LowerB{side}"
        f.tube([(x * 0.1475, 0.390, -0.468), (x * 0.1475, 0.330, -0.462), (x * 0.1475, 0.200, -0.435), (x * 0.1475, 0.115, -0.420), (x * 0.1475, 0.065, -0.405)], [0.034, 0.032, 0.025, 0.028, 0.033], [mixed(body, points, 0.5), points, points, points, points], COAT, 7)
        f.loft([(0.0, 0.044, 0.051), (0.060, 0.034, 0.037)], SOOT, STONE, 8, at=(x * 0.1475, -0.388))
    if armour:
        caparison(f, armour, prefix, trim)
    elif blanket:
        drape(f, blanket, -0.36, 0.17, 0.60, trim)
    elif housing:
        drape(f, _folds, -0.52, 0.20, 0.47, trim, flare=0.03, dags=5)
        breastplate(f, prefix, trim)


def _folds(u, v):
    """Cloth in the colour of its lord: dark in the folds and towards the hem."""
    return scaled(TEAM, 0.44 * (1 - v ** 2 * (0.16 + 0.34 * (0.5 - 0.5 * math.cos(u * 26)))))


def breastplate(f, prefix, trim):
    """A strap with tassels across the chest, and steel along the brow."""
    f.part = "Body"
    strap = [(-0.205, 0.900, 0.10), (-0.188, 0.830, 0.33), (-0.115, 0.790, 0.462), (0, 0.775, 0.500), (0.115, 0.790, 0.462), (0.188, 0.830, 0.33), (0.205, 0.900, 0.10)]
    f.tube(strap, [(0.030, 0.010)] * 7, DARK_HIDE, LEATHER, 6, side=(0, 1, 0))
    for x, y, z in strap[1:-1]:
        f.ball((x * 1.04, y, z * 1.02), (0.018, 0.018, 0.014), trim, METAL, 7, 4)
        f.tube([(x * 1.05, y - 0.020, z * 1.02), (x * 1.08, y - 0.120, z * 1.03)], [0.010, 0.024], scaled(TEAM, 0.40), CLOTH, 6)
    brow(f, prefix, trim)


def brow(f, prefix, trim):
    f.part = prefix + "Head"
    f.tube([(0, 1.412, 0.640), (0, 1.352, 0.732), (0, 1.262, 0.800), (0, 1.196, 0.840)], [(0.030, 0.012), (0.046, 0.014), (0.036, 0.012), (0.018, 0.010)], linear(0xA8ADB2), METAL, 8, side=(1, 0, 0))
    f.ball((0, 1.362, 0.742), (0.017, 0.017, 0.012), trim, METAL, 7, 4)


def _shell(z):
    """Half width and centre height of the barrel, with room for cloth."""
    t = max(-1.0, min(1.0, z / 0.60))
    return 0.214 - 0.05 * abs(t) ** 6, 0.840, 0.212 - 0.04 * abs(t) ** 6


def drape(f, color, back, front, hem, trim=None, flare=0.02, dags=0):
    f.part = "Body"

    def cloth(u, v, side):
        z = front + (back - front) * u if side > 0 else back + (front - back) * u
        wide, mid, high = _shell(z)
        a = math.pi / 2 * min(1, v * 1.9)
        top = Vector((0, mid + high * math.cos(a), z)) + Vector((side * wide * math.sin(a), 0, 0))
        if v * 1.9 > 1:
            t = (v * 1.9 - 1) / 0.9
            edge = hem + (0.045 * abs(math.sin(u * math.pi * dags)) if dags else 0)
            top = Vector((side * (wide + flare * t + 0.013 * math.sin(z * 26) * t), mid + (edge - mid) * t, z))
        return top

    for side in (1, -1):
        cut = 0.89 if trim else 1.0
        f.sheet(lambda u, v: cloth(u, v * cut, side), 20 if dags else 12, 8, color, CLOTH, back=scaled(LINEN, 0.5))
        if trim:
            f.sheet(lambda u, v: cloth(u, cut + (1 - cut) * v, side), 20 if dags else 12, 1, trim, STONE, back=scaled(LINEN, 0.5))


def caparison(f, color, prefix, trim):
    """One cloth all round, dagged at the hem."""
    f.part = "Body"
    columns, dags = 48, 16
    rows = [(1.058, 0.035, 0.380), (1.048, 0.105, 0.470), (1.005, 0.170, 0.530), (0.930, 0.206, 0.556), (0.840, 0.218, 0.565), (0.700, 0.228, 0.578), (0.560, 0.241, 0.594), (0.455, 0.251, 0.606), (0.410, 0.256, 0.612)]

    def cloth(k, inward=0.0):
        y, wide, long = rows[k]
        hang = max(0.0, (0.84 - y) / 0.44)
        out = []
        for i in range(columns):
            angle = 2 * math.pi * i / columns
            c, s = math.cos(angle), math.sin(angle)
            r = (abs(c) ** 2.5 + abs(s) ** 2.5) ** (-1 / 2.5) * (1 + 0.035 * hang * math.cos(angle * 11 + 1.0))
            dag = 0.042 * abs(math.sin(i / columns * math.pi * dags)) if k >= len(rows) - 2 else 0.0
            out.append((c * r * (wide - inward), y + dag, s * r * (long - inward) - 0.070))
        return out

    def folds(k):
        hang = max(0.0, (0.90 - rows[k][0]) / 0.49)
        valley = [0.5 - 0.5 * math.cos(2 * math.pi * i / columns * 11 + 1.0) for i in range(columns)]
        return [scaled(color, 0.44 * (1 - hang * (0.10 + 0.40 * deep))) for deep in valley]

    def band(first, last, tint, surface):
        rings = [cloth(k) for k in range(first, last + 1)]
        tint = tint or [c for k in range(first, last + 1) for c in folds(k)]
        faces = [(k * columns + i, k * columns + (i + 1) % columns, (k + 1) * columns + (i + 1) % columns, (k + 1) * columns + i) for k in range(last - first) for i in range(columns)]
        f.add([p for ring in rings for p in ring], faces, tint, surface)

    last = len(rows) - 1
    # Two bands of the lining's colour, one along the hem and one above it.
    band(0, 5, None, CLOTH)
    band(5, 6, trim or color, STONE if trim else CLOTH)
    band(6, last - 1, None, CLOTH)
    band(last - 1, last, trim or color, STONE if trim else CLOTH)
    crown = cloth(0)
    f.add([*crown, (0, 1.060, -0.070)], [(columns, (i + 1) % columns, i) for i in range(columns)], color, CLOTH)
    lining = [p for k in range(4, last + 1) for p in cloth(k, 0.010)]
    f.add(lining, [(k * columns + i, (k + 1) * columns + i, (k + 1) * columns + (i + 1) % columns, k * columns + (i + 1) % columns) for k in range(last - 4) for i in range(columns)], scaled(LINEN, 0.5), STONE)
    f.part = prefix + "Neck"
    f.tube([(0, 0.870, 0.285), (0, 0.975, 0.385), (0, 1.115, 0.485), (0, 1.245, 0.558), (0, 1.345, 0.592)], [(0.150, 0.200), (0.128, 0.172), (0.094, 0.140), (0.080, 0.116), (0.070, 0.092)], color, CLOTH, 12)
    f.part = prefix + "Neck"
    f.tube([(0, 1.330, 0.590), (0, 1.352, 0.594)], [(0.074, 0.096), (0.072, 0.094)], trim or color, STONE if trim else CLOTH, 12)
    brow(f, prefix, trim or DARK_STEEL)


CAMEL = {
    "Neck": (0, 1.06, 0.42), "Head": (0, 1.60, 0.86), "Tail": (0, 1.08, -0.55),
    "UpperF": (0.135, 0.98, 0.33), "LowerF": (0.140, 0.52, 0.33), "UpperB": (0.135, 0.98, -0.38), "LowerB": (0.140, 0.50, -0.47),
}


def camel(f, load=None, coat=0xB98D57, cloth=None):
    """One-humped, long-necked, a third taller than a horse: a caravan reads from the far side of a valley."""
    body = linear(coat)
    dark, pale, wool = scaled(body, 0.58), mixed(body, CREAM, 0.28), scaled(body, 0.74)
    _joints(f, CAMEL, "")
    f.part = "Body"
    # Deep in the chest and drawn up at the flank.
    f.tube(
        [(0, 0.98, -0.640), (0, 1.00, -0.600), (0, 1.02, -0.500), (0, 1.04, -0.360), (0, 1.03, -0.180), (0, 1.00, 0.020), (0, 0.98, 0.200), (0, 0.99, 0.360), (0, 1.01, 0.470), (0, 1.02, 0.550)],
        [(0.040, 0.050), (0.100, 0.110), (0.148, 0.160), (0.166, 0.176), (0.178, 0.186), (0.190, 0.214), (0.184, 0.226), (0.160, 0.204), (0.122, 0.166), (0.050, 0.080)],
        body, COAT, 16,
    )
    hump = [(1.150, 0.150, 0.330, 0), (1.220, 0.132, 0.262, 0), (1.300, 0.108, 0.196, 0.4), (1.370, 0.078, 0.134, 1), (1.420, 0.046, 0.076, 1), (1.438, 0.016, 0.026, 1)]
    f.loft([(y, rx, rz, 0, 0, mixed(body, wool, w)) for y, rx, rz, w in hump], body, COAT, 14, at=(0, -0.095))
    f.ball((0, 0.768, 0.300), (0.070, 0.030, 0.085), dark, COAT, 9, 4)
    f.part = "Neck"
    # It leaves the chest low, dips, and only then rises.
    f.tube(
        [(0, 1.030, 0.400), (0, 0.990, 0.505), (0, 1.000, 0.640), (0, 1.080, 0.755), (0, 1.210, 0.822), (0, 1.360, 0.850), (0, 1.500, 0.862), (0, 1.630, 0.868)],
        [(0.055, 0.085), (0.094, 0.142), (0.078, 0.120), (0.066, 0.100), (0.058, 0.084), (0.052, 0.072), (0.048, 0.064), (0.044, 0.056)],
        body, COAT, 13,
    )
    f.tube([(0, 0.845, 0.480), (0, 0.880, 0.660), (0, 1.000, 0.820), (0, 1.190, 0.898), (0, 1.380, 0.916)], [(0.028, 0.026), (0.036, 0.032), (0.036, 0.030), (0.028, 0.022), (0.010, 0.008)], wool, COAT, 8)
    f.part = "Head"
    f.tube(
        [(0, 1.655, 0.800), (0, 1.672, 0.840), (0, 1.676, 0.905), (0, 1.650, 0.985), (0, 1.618, 1.060), (0, 1.596, 1.115), (0, 1.586, 1.150), (0, 1.582, 1.166)],
        [(0.030, 0.034), (0.052, 0.058), (0.062, 0.066), (0.050, 0.054), (0.041, 0.044), (0.044, 0.045), (0.038, 0.037), (0.018, 0.020)],
        [body, body, body, body, mixed(body, pale, 0.6), pale, pale, dark], COAT, 12,
    )
    f.tube([(0, 1.630, 0.900), (0, 1.606, 0.980), (0, 1.580, 1.060), (0, 1.566, 1.128)], [(0.040, 0.036), (0.038, 0.030), (0.032, 0.022), (0.022, 0.012)], pale, COAT, 8)
    f.ball((0, 1.728, 0.858), (0.036, 0.026, 0.046), wool, COAT, 8, 4)
    for x in (-1, 1):
        f.tube([(x * 0.042, 1.712, 0.836), (x * 0.066, 1.748, 0.822), (x * 0.074, 1.774, 0.824)], [(0.015, 0.009), (0.016, 0.008), (0.003, 0.002)], [body, body, dark], COAT, 7)
        f.ball((x * 0.053, 1.690, 0.935), (0.012, 0.013, 0.017), SOOT, STONE, 7, 4)
        f.tube([(x * 0.050, 1.707, 0.912), (x * 0.063, 1.706, 0.936), (x * 0.052, 1.699, 0.960)], [0.008, 0.009, 0.006], body, COAT, 6)
        f.ball((x * 0.020, 1.606, 1.158), (0.006, 0.010, 0.006), SOOT, STONE, 5, 3)
    f.tube([(-0.046, 1.600, 1.075), (-0.030, 1.655, 1.085), (0.030, 1.655, 1.085), (0.046, 1.600, 1.075)], 0.008, TEAM, CLOTH, 5, side=(0, 0, 1))
    f.tube([(-0.048, 1.610, 1.075), (-0.060, 1.660, 0.980), (-0.056, 1.700, 0.870)], 0.007, TEAM, CLOTH, 5)
    f.tube([(0.048, 1.610, 1.075), (0.060, 1.660, 0.980), (0.056, 1.700, 0.870)], 0.007, TEAM, CLOTH, 5)
    f.part = "Tail"
    f.tube([(0, 1.060, -0.600), (0, 0.960, -0.655), (0, 0.800, -0.668), (0, 0.690, -0.664), (0, 0.620, -0.660)], [0.022, 0.017, 0.013, 0.024, 0.005], [body, body, dark, dark, dark], COAT, 7)
    for side, x in (("L", -1), ("R", 1)):
        for end in "FB":
            back = end == "B"
            zk, zf = (-0.470, -0.425) if back else (0.330, 0.340)
            f.part = f"Upper{end}{side}"
            if back:
                f.tube([(x * 0.085, 1.090, -0.420), (x * 0.122, 0.960, -0.400), (x * 0.132, 0.800, -0.405), (x * 0.139, 0.640, -0.440), (x * 0.140, 0.480, zk)], [(0.050, 0.110), (0.074, 0.142), (0.070, 0.112), (0.046, 0.062), (0.036, 0.044)], body, COAT, 12)
            else:
                f.tube([(x * 0.095, 1.060, 0.315), (x * 0.125, 0.930, 0.325), (x * 0.135, 0.780, 0.330), (x * 0.140, 0.640, 0.330), (x * 0.140, 0.500, zk)], [(0.050, 0.098), (0.066, 0.104), (0.056, 0.074), (0.042, 0.050), (0.040, 0.044)], body, COAT, 12)
            f.part = f"Lower{end}{side}"
            knob = 0.044 if back else 0.050
            f.tube(
                [(x * 0.140, 0.555, zk), (x * 0.140, 0.505, zk + 0.004), (x * 0.140, 0.440, zk + 0.002), (x * 0.140, 0.280, (zk + zf) / 2), (x * 0.140, 0.130, zf - 0.004), (x * 0.140, 0.075, zf), (x * 0.140, 0.040, zf + 0.010)],
                [knob * 0.80, knob, knob * 0.74, 0.027, 0.028, 0.036, 0.044], [body, mixed(body, dark, 0.45), body, body, body, body, dark], COAT, 10,
            )
            for toe in (-1, 1):
                f.ball((x * 0.140 + toe * 0.024, 0.024, zf + 0.026), (0.034, 0.028, 0.066), dark, COAT, 8, 4, low=-0.85)
    f.part = "Body"
    stripe = cloth or TEAM
    f.tube([(0, 1.115, -0.400), (0, 1.128, -0.100), (0, 1.095, 0.170)], [(0.196, 0.130), (0.212, 0.150), (0.206, 0.138)], stripe, CLOTH, 14, caps=False)
    if load:
        LOADS[load](f)


def _packs(f, make):
    for x in (-1, 1):
        make(x * 0.300)
    f.tube([(-0.30, 1.30, -0.09), (0, 1.47, -0.09), (0.30, 1.30, -0.09)], [(0.016, 0.03)] * 3, DARK_HIDE, LEATHER, 5, side=(0, 0, 1))


def _bales(f):
    def bale(x):
        f.box((x, 1.06, -0.09), (0.215, 0.38, 0.52), linear(0xB08F5C), CLOTH, taper=0.92)
        for z in (-0.25, 0.07):
            f.box((x, 1.06, z), (0.228, 0.392, 0.026), DARK_HIDE, LEATHER, taper=0.92)
        f.box((x, 1.262, -0.09), (0.19, 0.03, 0.46), linear(0x9C3B2E), CLOTH)

    _packs(f, bale)
    f.tube([(-0.15, 1.50, -0.09), (0.15, 1.50, -0.09)], 0.072, linear(0x2F6B73), CLOTH, 9, side=(0, 0, 1))


def _jars(f):
    def jars(x):
        for z in (-0.24, 0.06):
            f.loft([(0.84, 0.035, 0.035), (0.92, 0.100, 0.100), (1.06, 0.122, 0.122), (1.18, 0.085, 0.085), (1.24, 0.045, 0.045), (1.27, 0.056, 0.056)], linear(0xA9562F), STONE, 10, at=(x, z))
        f.box((x, 0.985, -0.09), (0.235, 0.05, 0.60), ASHEN, TIMBER)
        f.box((x, 1.150, -0.09), (0.235, 0.04, 0.60), ASHEN, TIMBER)

    _packs(f, jars)


def _chests(f):
    def chest(x):
        f.box((x, 1.02, -0.09), (0.215, 0.27, 0.44), linear(0x7A4B28), TIMBER)
        f.tube([(x, 1.165, -0.31), (x, 1.165, 0.13)], [(0.105, 0.070)] * 2, linear(0x8A5930), TIMBER, 10)
        for z in (-0.25, 0.07):
            f.box((x, 1.05, z), (0.232, 0.36, 0.030), BRASS, METAL)

    _packs(f, chest)
    f.ball((0, 1.49, -0.09), (0.15, 0.075, 0.13), linear(0xC7A24B), CLOTH, 10, 4)


ASHEN = linear(0x8B6A41)
LOADS = {"bales": _bales, "jars": _jars, "chests": _chests}
