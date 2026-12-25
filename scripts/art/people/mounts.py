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


def horse(figure, coat="bay", armour=None, blanket=None, prefix="Horse", trim=None, saddle=True):
    """`armour` drapes a full caparison, `blanket` only a saddlecloth."""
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
        ears, tint, kind = (1.35, armour, CLOTH) if armour else (1.0, body, COAT)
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
        f.sheet(lambda u, v: cloth(u, v * cut, side), 12, 8, color, CLOTH, back=scaled(LINEN, 0.5))
        if trim:
            f.sheet(lambda u, v: cloth(u, cut + (1 - cut) * v, side), 12, 1, trim, STONE, back=scaled(LINEN, 0.5))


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

    def band(first, last, tint, surface):
        rings = [cloth(k) for k in range(first, last + 1)]
        faces = [(k * columns + i, k * columns + (i + 1) % columns, (k + 1) * columns + (i + 1) % columns, (k + 1) * columns + i) for k in range(last - first) for i in range(columns)]
        f.add([p for ring in rings for p in ring], faces, tint, surface)

    last = len(rows) - 1
    band(0, last - 1 if trim else last, color, CLOTH)
    if trim:
        band(last - 1, last, trim, STONE)
    crown = cloth(0)
    f.add([*crown, (0, 1.060, -0.070)], [(columns, (i + 1) % columns, i) for i in range(columns)], color, CLOTH)
    lining = [p for k in range(4, last + 1) for p in cloth(k, 0.010)]
    f.add(lining, [(k * columns + i, (k + 1) * columns + i, (k + 1) * columns + (i + 1) % columns, k * columns + (i + 1) % columns) for k in range(last - 4) for i in range(columns)], scaled(LINEN, 0.5), STONE)
    f.part = prefix + "Neck"
    f.tube([(0, 0.870, 0.285), (0, 0.975, 0.385), (0, 1.115, 0.485), (0, 1.245, 0.558), (0, 1.345, 0.592)], [(0.150, 0.200), (0.128, 0.172), (0.094, 0.140), (0.080, 0.116), (0.070, 0.092)], color, CLOTH, 12)
    f.part = prefix + "Head"
    f.tube([(0, 1.368, 0.560), (0, 1.352, 0.640), (0, 1.275, 0.716), (0, 1.200, 0.780)], [(0.058, 0.060), (0.075, 0.088), (0.067, 0.078), (0.054, 0.060)], color, CLOTH, 11)
    # A plate laid along the slope of the brow.
    f.tube([(0, 1.402, 0.713), (0, 1.375, 0.740), (0, 1.305, 0.800)], [(0.016, 0.009), (0.028, 0.012), (0.012, 0.008)], trim or DARK_STEEL, STONE if trim else METAL, 6, side=(1, 0, 0))
    for x in (-1, 1):
        f.box((x * 0.073, 1.318, 0.660), (0.012, 0.030, 0.030), SOOT, STONE)


CAMEL = {
    "Neck": (0, 1.06, 0.42), "Head": (0, 1.60, 0.86), "Tail": (0, 1.08, -0.55),
    "UpperF": (0.135, 0.98, 0.33), "LowerF": (0.140, 0.52, 0.33), "UpperB": (0.135, 0.98, -0.38), "LowerB": (0.140, 0.50, -0.47),
}


def camel(f, load=None, coat=0xB98D57, cloth=None):
    """One-humped, long-necked, a third taller than a horse: a caravan reads from the far side of a valley."""
    body = linear(coat)
    dark, pale = scaled(body, 0.62), mixed(body, CREAM, 0.25)
    _joints(f, CAMEL, "")
    f.part = "Body"
    f.tube([(0, 1.02, -0.62), (0, 1.03, -0.54), (0, 1.03, -0.38), (0, 1.02, -0.10), (0, 1.00, 0.18), (0, 1.02, 0.40), (0, 1.05, 0.52)],
           [(0.05, 0.05), (0.13, 0.13), (0.165, 0.175), (0.185, 0.195), (0.182, 0.200), (0.140, 0.165), (0.06, 0.08)], body, COAT, 13)
    f.ball((0, 1.18, -0.08), (0.135, 0.27, 0.27), mixed(body, dark, 0.35), COAT, 11, 6, low=-0.1)
    f.part = "Neck"
    f.tube([(0, 1.06, 0.40), (0, 0.985, 0.56), (0, 1.04, 0.72), (0, 1.25, 0.82), (0, 1.47, 0.86), (0, 1.62, 0.87)], [(0.100, 0.135), (0.088, 0.115), (0.072, 0.092), (0.062, 0.076), (0.056, 0.066), (0.050, 0.055)], body, COAT, 10)
    f.tube([(0, 0.93, 0.62), (0, 1.00, 0.80), (0, 1.22, 0.905)], [(0.018, 0.03), (0.026, 0.04), (0.012, 0.02)], dark, STONE, 6)
    f.part = "Head"
    f.tube([(0, 1.655, 0.815), (0, 1.665, 0.90), (0, 1.625, 1.00), (0, 1.585, 1.095), (0, 1.570, 1.135)], [(0.045, 0.045), (0.062, 0.068), (0.052, 0.054), (0.046, 0.046), (0.026, 0.028)], [body, body, body, pale, pale], COAT, 9)
    for x in (-1, 1):
        f.tube([(x * 0.045, 1.705, 0.845), (x * 0.066, 1.750, 0.835)], [(0.016, 0.012), (0.004, 0.004)], body, COAT, 5)
        f.ball((x * 0.055, 1.665, 0.93), (0.010, 0.013, 0.013), SOOT, STONE, 6, 3)
    f.tube([(-0.05, 1.60, 1.05), (0, 1.64, 1.065), (0.05, 1.60, 1.05)], 0.010, TEAM, CLOTH, 5, side=(0, 1, 0))
    f.part = "Tail"
    f.tube([(0, 1.08, -0.60), (0, 0.95, -0.665), (0, 0.76, -0.67), (0, 0.68, -0.665)], [0.020, 0.016, 0.022, 0.006], dark, COAT, 6)
    for side, x in (("L", -1), ("R", 1)):
        for end, y0, z0, zk, zf in (("F", 0.98, 0.33, 0.33, 0.35), ("B", 0.98, -0.38, -0.47, -0.41)):
            f.part = f"Upper{end}{side}"
            thick = 0.115 if end == "B" else 0.085
            f.tube([(x * 0.115, y0 + 0.05, z0), (x * 0.135, 0.80, (z0 + zk) / 2 + 0.01), (x * 0.140, 0.60, zk + 0.01), (x * 0.140, 0.49, zk)], [(0.062, thick), (0.060, thick * 0.85), (0.040, 0.050), (0.042, 0.046)], body, COAT, 8)
            f.part = f"Lower{end}{side}"
            f.tube([(x * 0.140, 0.54, zk), (x * 0.140, 0.47, zk), (x * 0.140, 0.25, (zk + zf) / 2), (x * 0.140, 0.09, zf - 0.01), (x * 0.140, 0.04, zf)], [0.043, 0.040, 0.027, 0.032, 0.040], body, COAT, 7)
            f.ball((x * 0.140, 0.026, zf + 0.022), (0.056, 0.030, 0.068), dark, COAT, 8, 3, low=-0.8)
    f.part = "Body"
    stripe = cloth or TEAM
    f.tube([(0, 1.13, -0.36), (0, 1.15, -0.10), (0, 1.12, 0.18)], [(0.215, 0.130), (0.218, 0.150), (0.206, 0.130)], stripe, CLOTH, 12, caps=False)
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
