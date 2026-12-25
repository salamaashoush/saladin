"""What fills the ground between buildings: beasts of the yard, washing, stalls,
wells, rugs and the people about them.

People here are still figures, several to a mesh, made from the same settlers
that walk. Everything stands at y 0 and faces +z.
"""

import math

from mathutils import Matrix, Vector

from sculpt import CLOTH, LEATHER, METAL, SKIN, STONE, TEAM, TIMBER, Sculpt, linear, mixed, scaled

from . import mounts, works
from .body import BRASS, CREAM, DARK_HIDE, DYED, HIDE, LINEN, PLAIN, SOOT
from .roster import DYES, WOOLS, settler
from .works import CUT, IRON, OAK, PINE, ROPE, TARRED, beam, log, sack, spin, wheel

CLAY, GLAZE = linear(0xB06A41), linear(0x2F8F92)
PALE_STONE = linear(0xC4B797)
STRAW = linear(0xCBA557)
SIDES = ("crusader", "ayyubid")


# -- still people ---------------------------------------------------------


def pose(m, turns):
    """Turn limbs about their joints: {part: (forward, outward[, inward])} in degrees; the last swings a raised limb across the body. What a hand holds goes with it,
    and "WeaponR" or "WeaponL" first turns that about the palm."""
    for side, out in (("L", -1), ("R", 1)):
        for upper, lower in (("Weapon", None), ("Arm", "Forearm"), ("Leg", None)):
            for name, moved in ((lower, (lower, "Weapon" if lower else None)), (upper, (upper, lower, "Weapon" if lower else None))):
                if not name or name + side not in turns:
                    continue
                forward, outward, inward = (*turns[name + side], 0)[:3]
                turn = Matrix.Rotation(-math.radians(inward) * out, 3, "Y") @ Matrix.Rotation(math.radians(outward) * out, 3, "Z") @ Matrix.Rotation(-math.radians(forward), 3, "X")
                joint = m.pivots[name + side]
                for i, (part, points, *rest) in enumerate(m.pieces):
                    if part in [each + side for each in moved if each]:
                        m.pieces[i] = (part, [joint + turn @ (p - joint) for p in points], *rest)
    return m


def bend(m, degrees, hip=0.47, soft=0.10):
    """Bow everything over the hip forward."""
    for i, (part, points, *rest) in enumerate(m.pieces):
        if part.startswith("Leg"):
            continue
        out = []
        for p in points:
            t = 1.0 if not part == "Body" else max(0.0, min(1.0, (p.y - hip) / soft))
            turn = Matrix.Rotation(math.radians(degrees) * t, 3, "X")
            joint = Vector((0, hip, 0))
            out.append(joint + turn @ (p - joint))
        m.pieces[i] = (part, out, *rest)
    return m


def sit(m, crossed=True, drop=0.36):
    """On the ground, legs crossed or folded under, the skirt spread about them."""
    kept = []
    for part, points, *rest in m.pieces:
        if part.startswith("Leg"):
            continue
        moved = []
        for p in points:
            q = p.copy()
            if part == "Body" and q.y < 0.46:
                t = (0.46 - q.y) / 0.46
                q.x, q.z = q.x * (1 + 0.55 * t), q.z * (1 + 0.55 * t) + 0.06 * t
                q.y = 0.46 - 0.085 * min(1.0, t * 1.6)
            q.y -= drop
            moved.append(q)
        kept.append((part, moved, *rest))
    m.pieces = kept
    m.part, robe = "Body", scaled(LINEN, 0.75)
    for x in (-1, 1):
        if crossed:
            m.tube([(x * 0.08, 0.09, 0.02), (x * 0.23, 0.085, 0.15), (x * 0.17, 0.05, 0.22), (-x * 0.06, 0.045, 0.235)], [0.062, 0.058, 0.046, 0.036], robe, PLAIN, 7)
            m.ball((-x * 0.10, 0.040, 0.235), (0.055, 0.032, 0.034), HIDE, LEATHER, 7, 3)
        else:
            m.tube([(x * 0.085, 0.10, -0.02), (x * 0.095, 0.075, 0.24)], [0.070, 0.052], robe, PLAIN, 7)
            m.tube([(x * 0.095, 0.045, 0.24), (x * 0.09, 0.040, -0.12)], [0.044, 0.036], robe, PLAIN, 7)
            m.ball((x * 0.09, 0.042, -0.17), (0.036, 0.030, 0.062), HIDE, LEATHER, 7, 3)
    m.pivots = {name: at - Vector((0, drop, 0)) for name, at in m.pivots.items()}
    return m


def take(m, person, at=(0, 0), turn=0.0, size=1.0, n=0):
    """Stand a finished figure in a group. Walkers' dyeable cloth gets a wool of its own."""
    spun = Matrix.Rotation(math.radians(turn), 3, "Y") * (person.unit * size)
    wool = (WOOLS + DYES)[(n * 5 + len(person.name)) % len(WOOLS + DYES)]
    for _, points, faces, colors, surface in person.pieces:
        colors = [tuple(wool) if c == DYED else c for c in colors]
        if surface == CLOTH and TEAM not in colors:
            surface = PLAIN
        m.pieces.append(("Body", [spun @ p + Vector((at[0], 0, at[1])) for p in points], faces, colors, surface))
    return m


def _standing(side, sex, n, manner):
    m = settler(side, sex, n)
    if manner == "talk":
        pose(m, {"ArmR": (38, 10), "ForearmR": (62, 0), "ArmL": (4, 5), "ForearmL": (12, 0)})
    elif manner == "point":
        pose(m, {"ArmR": (74, 16), "ForearmR": (10, 0), "ArmL": (0, 6)})
    elif manner == "folded":
        pose(m, {"ArmR": (22, 6), "ForearmR": (66, 0, 58), "ArmL": (22, 6), "ForearmL": (70, 0, 58)})
    elif manner == "carry":
        # Load rests on the head, one hand steadying it.
        pose(m, {"ArmR": (164, 10), "ForearmR": (14, 0), "ArmL": (2, 8)})
        m.part = "Body"
        if n % 2:
            m.loft([(1.12, 0.07, 0.07), (1.17, 0.115, 0.115), (1.25, 0.12, 0.12), (1.33, 0.07, 0.07), (1.38, 0.055, 0.055), (1.41, 0.07, 0.07)], CLAY, STONE, 11)
        else:
            m.loft([(1.12, 0.10, 0.10), (1.22, 0.165, 0.165)], linear(0xA9834A), TIMBER, 11, caps=(True, False))
            for i in range(9):
                a = i * 2.4
                m.ball((math.cos(a) * 0.09 * (i > 0), 1.235, math.sin(a) * 0.09 * (i > 0)), 0.045, (linear(0xC8552B), linear(0xD8A13A), linear(0x7D9440))[i % 3], STONE, 6, 3)
    elif manner == "basket":
        pose(m, {"ArmL": (24, 14), "ForearmL": (56, 0), "ArmR": (2, 6), "ForearmR": (10, 0)})
        m.part = "Body"
        m.loft([(0.50, 0.060, 0.075), (0.60, 0.085, 0.110)], linear(0xA9834A), TIMBER, 10, at=(-0.25, 0.20))
        m.ball((-0.25, 0.60, 0.20), (0.070, 0.035, 0.090), linear(0x8FA24B), STONE, 8, 3)
    else:
        pose(m, {"ArmR": (6, 6), "ForearmR": (14, 0), "ArmL": (-4, 7), "ForearmL": (10, 0)})
    return m


def _seated(side, sex, n):
    m = pose(settler(side, sex, n), {"ArmR": (34, 8), "ForearmR": (48, 0), "ArmL": (28, 10), "ForearmL": (40, 0)})
    return sit(m)


def _child(side, n):
    """Small, bareheaded or capped, in a short shirt."""
    m = settler(side, "man" if n % 2 else "woman", n)
    # A child's head is nearly a grown one's.
    for i, (part, points, *rest) in enumerate(m.pieces):
        if part == "Body":
            m.pieces[i] = (part, [Vector((p.x * (1 + 0.30 * min(1, max(0, (p.y - 0.86) * 12))), p.y + max(0, p.y - 0.86) * 0.30, p.z * (1 + 0.30 * min(1, max(0, (p.y - 0.86) * 12))))) for p in points], *rest)
    return pose(m, {"ArmR": (50, 20) if n % 2 else (120, 24), "ForearmR": (30, 0), "ArmL": (-28, 16), "ForearmL": (30, 0), "LegR": (24, 0) if n % 2 else (0, 0), "LegL": (-22, 0) if n % 2 else (0, 0)})


CROWDS = {
    # (who, manner or None for seated, x, z, turn, n)
    "haggle": [("man", "talk", -0.24, 0.05, 80, 1), ("man", "folded", 0.24, 0.0, -85, 2), ("woman", "basket", 0.02, -0.46, 10, 1)],
    "shoppers": [("woman", "basket", -0.38, 0.10, 170, 2), ("woman", "talk", -0.05, -0.06, 215, 3), ("man", "stand", 0.42, 0.22, 160, 3), ("child", None, 0.14, 0.32, 200, 1), ("man", "carry", 0.46, -0.44, 95, 4)],
    "gathering": [("man", "talk", 0.0, -0.40, 0, 4), ("man", "folded", -0.44, -0.10, 60, 1), ("woman", "stand", -0.34, 0.36, 140, 4), ("man", "stand", 0.10, 0.48, 185, 2), ("woman", "basket", 0.48, 0.18, 250, 1), ("child", None, 0.42, -0.26, 300, 2)],
    "porters": [("man", "carry", -0.30, 0.20, 75, 1), ("woman", "carry", 0.22, 0.30, 85, 3), ("man", "carry", 0.10, -0.32, 80, 2)],
    "elders": [("man", "sit", -0.34, 0.0, 85, 1), ("man", "sit", 0.34, 0.04, -88, 3), ("man", "sit", 0.0, -0.38, 0, 2)],
    "children": [("child", None, -0.30, 0.10, 60, 1), ("child", None, 0.22, 0.22, 250, 3), ("child", None, 0.10, -0.30, 330, 2)],
}


# Bystanders are looked at less than soldiers: near, and from afar.
KEPT = (0.55, 0.17)


def crowd(kind, side, detail=0):
    Sculpt.coarse = 0.7
    try:
        m = Sculpt(f"crowd_{kind}_{side}")
        m.share = KEPT[detail]
        for who, manner, x, z, turn, n in CROWDS[kind]:
            if who == "child":
                take(m, _child(side, n), (x, z), turn, 0.66, n)
            elif manner == "sit":
                take(m, _seated(side, who, n), (x, z), turn, n=n)
            else:
                take(m, _standing(side, who, n, manner), (x, z), turn, n=n)
        if kind == "elders":
            under = len(m.pieces)
            _blanket(m, 0.0, -0.06, 0.92, 0.66) if side == "crusader" else _rug(m, 0.0, -0.06, 0.92, 0.66, 0)
            m.spared = range(under, len(m.pieces))
            m.box((0, 0.05, 0.04), (0.26, 0.07, 0.20), OAK, TIMBER)
            for i in range(5):
                m.loft([(0.085, 0.012, 0.012), (0.105, 0.012, 0.012)], CREAM if i % 2 else SOOT, STONE, 6, at=(-0.09 + i * 0.045, 0.02 + 0.05 * (i % 2)))
            m.loft([(0.012, 0.03, 0.03), (0.06, 0.055, 0.055), (0.12, 0.03, 0.03), (0.17, 0.024, 0.024)], BRASS, METAL, 8, at=(0.18, -0.22))
        elif kind == "children":
            m.ball((0.02, 0.05, 0.10), 0.05, HIDE, LEATHER, 8, 5)
        return m
    finally:
        Sculpt.coarse = 1.0


def vendor(side, detail=0):
    Sculpt.coarse = 0.7
    try:
        m = Sculpt(f"vendor_{side}")
        m.share = KEPT[detail]
        man = pose(settler(side, "man", 2 if side == "crusader" else 1), {"ArmR": (62, 24), "ForearmR": (26, 0), "ArmL": (40, 8), "ForearmL": (50, 0)})
        return take(m, man, n=3)
    finally:
        Sculpt.coarse = 1.0


def pilgrim(n, detail=0):
    """Kneeling upright with joined hands, facing +z."""
    Sculpt.coarse = 0.7
    try:
        m = Sculpt(f"pilgrim_{n}_crusader")
        m.share = KEPT[detail]
        who = pose(settler("crusader", "woman" if n == 2 else "man", n), {"ArmR": (28, 0), "ForearmR": (88, 0, 34), "ArmL": (28, 0), "ForearmL": (88, 0, 34)})
        sit(who, crossed=False, drop=0.24)
        for i, (part, points, *rest) in enumerate(who.pieces[-6:]):
            # The thighs stand upright over the knees.
            if i % 3 == 0:
                who.pieces[len(who.pieces) - 6 + i] = (part, [Vector((p.x, 0.05 + p.z * 0.9 + 0.06, (p.y - 0.08) * 0.9)) if p.z > 0.05 else Vector((p.x, 0.05, p.y - 0.08)) for p in points], *rest)
        return take(m, who, n=n)
    finally:
        Sculpt.coarse = 1.0


def worshipper(posture, detail=0):
    """At prayer, facing +z, feet at the rear of a rug."""
    Sculpt.coarse = 0.7
    try:
        m = Sculpt(f"worshipper_{posture}_ayyubid")
        m.share = KEPT[detail]
        man = settler("ayyubid", "man", {"standing": 1, "bowing": 3, "sitting": 4, "prostrate": 1}[posture])
        if posture == "standing":
            pose(man, {"ArmR": (18, 5), "ForearmR": (70, 0, 55), "ArmL": (18, 5), "ForearmL": (64, 0, 55)})
        elif posture == "bowing":
            bend(pose(man, {"ArmR": (58, 2), "ArmL": (58, 2)}), 82)
        elif posture == "sitting":
            sit(pose(man, {"ArmR": (26, 2), "ForearmR": (30, 0), "ArmL": (26, 2), "ForearmL": (30, 0)}), crossed=False)
        else:
            sit(pose(man, {"ArmR": (118, 12), "ForearmR": (44, 0), "ArmL": (118, 12), "ForearmL": (44, 0)}), crossed=False)
            bend(man, 100, hip=0.15, soft=0.12)
        return take(m, man, n=2)
    finally:
        Sculpt.coarse = 1.0


# -- rugs and washing -----------------------------------------------------

RUGS = [(0x8E2F2A, 0x24466B, 0xD9B66A), (0x1F5E5B, 0x8E2F2A, 0xE2CFA0), (0x2D3F6E, 0xB5652B, 0xE8D9B4), (0x6E2338, 0x37603F, 0xD8AE5A)]


def _rug(m, x, z, wide, long, n, niche=False):
    field, border, pale = (linear(c) for c in RUGS[n % 4])
    layers = [(1.0, 1.0, border, 0.010), (0.86, 0.90, pale, 0.0125), (0.80, 0.86, field, 0.015)]
    for w, l, color, y in layers:
        m.box((x, y / 2, z), (wide * w, y, long * l), color, STONE)
    y = 0.0168
    if niche:
        # The arch points the way of prayer.
        w, l = wide * 0.27, long * 0.33
        m.add([(x - w, y, z - l), (x - w, y, z + l * 0.45), (x, y, z + l), (x + w, y, z + l * 0.45), (x + w, y, z - l)], [(0, 1, 2, 3, 4)], border, STONE)
        w, l = w * 0.72, l * 0.80
        m.add([(x - w, y + 0.001, z - l), (x - w, y + 0.001, z + l * 0.42), (x, y + 0.001, z + l * 0.92), (x + w, y + 0.001, z + l * 0.42), (x + w, y + 0.001, z - l)], [(0, 1, 2, 3, 4)], mixed(field, pale, 0.12), STONE)
    else:
        for i in (-1, 0, 1):
            r, c = 0.11 * min(wide, long), z + i * long * 0.26
            m.add([(x - r * 1.5, y, c), (x, y, c + r), (x + r * 1.5, y, c), (x, y, c - r)], [(0, 1, 2, 3)], pale if i else border, STONE)
    for end in (-1, 1):
        for i in range(9):
            fx = x + (i - 4) / 4.5 * wide * 0.49
            m.box((fx, 0.004, z + end * (long / 2 + 0.022)), (wide * 0.035, 0.006, 0.044), CREAM, STONE)


def _blanket(m, x, z, wide, long):
    wool = linear(0x9A8764)
    m.box((x, 0.006, z), (wide, 0.012, long), wool, STONE)
    for side in (-1, 1):
        for at, color in ((0.40, linear(0x6B4A34)), (0.33, linear(0x4E5F66))):
            m.box((x + side * wide * at, 0.0125, z), (wide * 0.045, 0.004, long * 0.998), color, STONE)


def prayer_rug(n):
    m = Sculpt(f"prayer_rug_{n}")
    _rug(m, 0, 0, 0.44, 0.74, n - 1, niche=True)
    return m


def _washing(m, x, y, wide, long, color, kind, sway):
    def shirt(u, v):
        half = wide / 2 * (1.0 if v > 0.34 else 1.75)
        return (x + (u - 0.5) * 2 * half, y - v * long, 0.012 + sway * v * v + 0.018 * math.sin(u * 7 + x * 9) * v)

    def cloth(u, v):
        return (x + (u - 0.5) * wide, y - v * long - 0.012 * math.sin(u * 3.1), 0.012 + sway * v * v + 0.022 * math.sin(u * 9 + x * 9) * v)

    m.sheet(shirt if kind == "shirt" else cloth, 5, 6, color, CLOTH if color == TEAM else STONE, back=scaled(color, 0.86) if color != TEAM else TEAM)
    for side in (-0.38, 0.38):
        m.box((x + side * wide, y + 0.006, 0.008), (0.012, 0.036, 0.030), PINE, TIMBER)


def laundry(n):
    """A line of washing: 1 and 2 on their own poles, 3 to string between two walls 2.4 apart."""
    m = Sculpt(f"laundry_{n}")
    half, top = (0.80, 0.95, 1.20)[n - 1], (1.02, 1.08, 1.45)[n - 1]
    if n < 3:
        for x in (-half, half):
            m.tube([(x, 0, 0), (x * 0.99, top + 0.05, 0)], [0.026, 0.020], OAK, TIMBER, 6)
            m.tube([(x * 1.06, 0.01, 0.20), (x, top * 0.62, 0)], 0.014, OAK, TIMBER, 5)
            m.box((x, top, 0), (0.05, 0.03, 0.20), OAK, TIMBER)
    sag = lambda x: top - 0.07 * (1 - (x / half) ** 2)
    m.tube([(half * t, sag(half * t), 0) for t in (-1, -0.6, -0.2, 0.2, 0.6, 1)], 0.007, ROPE, STONE, 4)
    colors = [CREAM, TEAM, linear(0x5C7F9E), linear(0xC58B3C), CREAM, linear(0x9E4A3A), linear(0x7B9A6B)]
    x, i = -half * 0.80, n
    while x < half * 0.86:
        kind = ("sheet", "shirt", "sheet")[i % 3]
        wide = 0.30 if kind == "sheet" else 0.17
        gap = wide / 2 + (0.05 if kind == "sheet" else 0.10)
        x += gap
        if x + wide * 0.5 < half * 0.94:
            _washing(m, x, sag(x) - 0.004, wide, (0.46, 0.38, 0.55)[i % 3], colors[i % 7], kind, 0.10 + 0.03 * (i % 2))
        x += gap
        i += 1
    if n < 3:
        works._basket(m, CREAM, lambda k: None)
        m.pieces = [(p, [q + Vector((half * 0.55, 0, 0.32)) if index >= len(m.pieces) - 3 else q for q in pts], *rest) for index, (p, pts, *rest) in enumerate(m.pieces)]
    return m


# -- trade ----------------------------------------------------------------


def _bowl(m, x, y, z, heap, r=0.085, clay=CLAY):
    m.loft([(y, r * 0.55, r * 0.55), (y + 0.05, r, r)], clay, STONE, 9, at=(x, z), caps=(True, False))
    m.ball((x, y + 0.042, z), (r * 0.94, r * 0.72, r * 0.94), heap, STONE, 8, 3, low=0.0)


def _wares(m, good, y, z0):
    r = m.random
    if good == "fruit":
        tints = [linear(c) for c in (0xC8552B, 0xD8A13A, 0x7D9440, 0x7A2F45, 0xB7331F, 0xC9B04A)]
        for i in range(6):
            x, z = -0.38 + (i % 3) * 0.38, z0 - 0.10 + (i // 3) * 0.24
            m.box((x, y + 0.045, z), (0.33, 0.09, 0.21), PINE, TIMBER)
            for k in range(12):
                m.ball((x - 0.12 + (k % 4) * 0.08, y + 0.100 + 0.02 * r.random(), z - 0.065 + (k // 4) * 0.065), 0.040, scaled(tints[i], r.uniform(0.85, 1.1)), STONE, 5, 3)
    elif good == "bread":
        for i in range(22):
            x, z = -0.44 + (i % 8) * 0.125, z0 - 0.13 + (i // 8) * 0.14
            m.ball((x, y + 0.030, z), (0.062, 0.036, 0.055), mixed(linear(0xC48C48), linear(0x8A5527), r.random()), STONE, 7, 3)
        sack(m, (0.62, 0.0, z0 + 0.06), LINEN, 1.3)
        sack(m, (0.60, 0.0, z0 - 0.22), CREAM, 1.2)
    elif good == "cloth":
        tints = DYES + [linear(0x5C7F9E), CREAM, linear(0xC58B3C), TEAM]
        for row, count in enumerate((7, 6)):
            for i in range(count):
                x = (i - (count - 1) / 2) * 0.135
                m.tube([(x, y + 0.055 + row * 0.095, z0 - 0.19), (x, y + 0.055 + row * 0.095, z0 + 0.19)], 0.058, tints[(i * 3 + row) % len(tints)], STONE, 8)
        for i, x in enumerate((-0.36, 0.0, 0.36)):
            tint = tints[(i * 2 + 1) % (len(tints) - 1)]
            m.sheet(lambda u, v, x=x: (x + (u - 0.5) * 0.25, y + 0.01 - v * 0.34, z0 + 0.262 + 0.015 * math.sin(u * 8)), 4, 2, tint, STONE, back=scaled(tint, 0.8))
    elif good == "pottery":
        for i in range(9):
            x, z, k = -0.44 + (i % 5) * 0.22, z0 - 0.10 + (i // 5) * 0.21, r.uniform(0.85, 1.2)
            tint = (CLAY, GLAZE, linear(0xD9CBA8))[i % 3]
            m.loft([(y, 0.045 * k, 0.045 * k), (y + 0.07 * k, 0.082 * k, 0.082 * k), (y + 0.15 * k, 0.045 * k, 0.045 * k), (y + 0.19 * k, 0.035 * k, 0.035 * k), (y + 0.21 * k, 0.050 * k, 0.050 * k)], tint, STONE, 9, at=(x, z))
        for x, z, k in ((0.66, z0 + 0.10, 1.9), (-0.68, z0 + 0.02, 1.6), (0.64, z0 - 0.26, 1.5)):
            m.loft([(0, 0.05 * k, 0.05 * k), (0.09 * k, 0.095 * k, 0.095 * k), (0.19 * k, 0.05 * k, 0.05 * k), (0.23 * k, 0.040 * k, 0.040 * k), (0.25 * k, 0.055 * k, 0.055 * k)], CLAY, STONE, 10, at=(x, z))
    else:
        tints = [linear(c) for c in (0xC98A1E, 0xA8341C, 0x6E4A24, 0xD9C27A, 0x7E8B3A, 0xB55A1F, 0x3B2A20, 0xCFA08A)]
        for i in range(8):
            _bowl(m, -0.42 + (i % 4) * 0.28, y, z0 - 0.11 + (i // 4) * 0.23, tints[i], 0.105, linear(0xA9834A))
        for i, x in enumerate((-0.66, 0.66)):
            sack(m, (x, 0.0, z0 + 0.05), LINEN, 1.3)
            m.ball((x, 0.19, z0 + 0.05), (0.09, 0.05, 0.10), tints[i], STONE, 8, 3, low=0.0)


def stall(good, side):
    """Counter with a shade over it. Buyers stand at +z, the seller at the back."""
    m = Sculpt(f"stall_{good}_{side}", unit=0.84)
    front, back, counter, dye = 0.34, -0.42, 0.42, linear(AWNINGS[good])
    for x in (-0.60, 0.60):
        for z in (0.02, front):
            m.box((x * 0.92, counter / 2, z), (0.045, counter, 0.045), OAK, TIMBER)
    for i in range(3):
        m.box((0, counter, 0.02 + i * 0.165), (1.22, 0.032, 0.155), scaled(PINE, 0.88 + 0.12 * (i % 2)), TIMBER)
    m.sheet(lambda u, v: (-0.60 + u * 1.20, counter - 0.012 - v * 0.30, front + 0.10 + 0.010 * math.sin(u * 26)), 12, 2, lambda u, v: TEAM if v > 0.4 else CREAM, CLOTH, back=scaled(CREAM, 0.6))
    _wares(m, good, counter + 0.016, 0.19)
    posts = [(x, z) for x in (-0.70, 0.70) for z in (back, front + 0.12)]
    if side == "crusader":
        # Gabled canvas on four poles.
        for x, z in posts:
            m.tube([(x, 0, z), (x, 1.055, z)], [0.024, 0.020], OAK, TIMBER, 6)
        middle = (back + front + 0.12) / 2
        for x in (-0.70, 0.70):
            m.tube([(x, 1.08, middle), (x, 1.40, middle)], 0.018, OAK, TIMBER, 5)
            m.tube([(x, 1.055, back), (x, 1.055, front + 0.12)], 0.016, OAK, TIMBER, 5)
        m.tube([(-0.76, 1.38, middle), (0.76, 1.38, middle)], 0.018, OAK, TIMBER, 5)
        for way in (-1, 1):
            reach = (front + 0.12 - back) / 2 + 0.10
            place = (lambda u, v: (-0.80 + u * 1.60, 1.40 - v * 0.34 - 0.03 * math.sin(v * 3.1), middle + v * reach)) if way > 0 else (lambda u, v: (0.80 - u * 1.60, 1.40 - v * 0.34 - 0.03 * math.sin(v * 3.1), middle - v * reach))
            _striped(m, place, 8, 3, dye)
            hem = (lambda u, v: (-0.80 + u * 1.60, 1.06 - v * 0.09, middle + reach + 0.004)) if way > 0 else (lambda u, v: (0.80 - u * 1.60, 1.06 - v * 0.09, middle - reach - 0.004))
            _striped(m, hem, 8, 1, shift=1)
    else:
        # Flat shade raked toward the buyer, a rug thrown over one end.
        for x, z in posts:
            m.tube([(x, 0, z), (x, 1.32 if z < 0 else 1.10, z)], [0.024, 0.020], OAK, TIMBER, 6)
        for z, y in ((back, 1.31), (front + 0.12, 1.09)):
            m.tube([(-0.78, y, z), (0.78, y, z)], 0.018, OAK, TIMBER, 5)
        _striped(m, lambda u, v: (-0.80 + u * 1.60, 1.345 - v * 0.24 - 0.05 * math.sin(v * 3.1), back - 0.08 + v * 1.12), 8, 4, dye)
        _striped(m, lambda u, v: (-0.80 + u * 1.60, 1.10 - v * (0.13 if int(u * 16) % 2 else 0.08), front + 0.285), 16, 1)
        field, border, pale = (linear(c) for c in RUGS[1])
        m.sheet(lambda u, v: (-0.722, 1.12 - v * 0.62, back + 0.10 + u * 0.44), 5, 6, lambda u, v: border if min(u, 1 - u) < 0.15 or min(v, 1 - v) < 0.10 else field if abs(v - 0.5) > 0.12 else pale, STONE, back=border)
        m.tube([(0.70, 1.02, front + 0.12), (0.70, 0.90, front + 0.12)], 0.004, SOOT, STONE, 4)
        m.loft([(0.78, 0.022, 0.022), (0.84, 0.040, 0.040), (0.90, 0.016, 0.016)], BRASS, METAL, 8, at=(0.70, front + 0.12))
    m.marks["Seller"] = (0.0, 0.0, -0.22)
    return m


AWNINGS = {"fruit": 0x7E8B3A, "bread": 0xC08A35, "cloth": 0x2F5A78, "pottery": 0xA9552F, "spice": 0x7A3040}


def _striped(m, place, stripes, rows, dye=TEAM, shift=0):
    """Awning cloth whose stripes meet on hard edges."""
    for i in range(stripes):
        color = dye if (i + shift) % 2 else CREAM
        a, b = i / stripes, (i + 1) / stripes
        m.sheet(lambda u, v, a=a, b=b: place(a + (b - a) * min(max(u, 1e-4), 1 - 1e-4), v), 1, rows, color, CLOTH if color == TEAM else STONE, back=TEAM if color == TEAM else scaled(color, 0.72))


# -- water, fire and stores -----------------------------------------------


def draw_well(side):
    """Curb with a windlass. `Windlass` turns about x; `Bucket` slides on y, down to -0.6."""
    m = Sculpt(f"draw_well_{side}")
    r, count = 0.36, 11
    for row in range(3):
        for i in range(count):
            a = 2 * math.pi * (i + 0.5 * (row % 2)) / count
            shade = m.random.uniform(0.84, 1.10)
            m.box((math.sin(a) * r, 0.075 + row * 0.145, math.cos(a) * r), (2 * math.pi * r / count * 0.985, 0.138, 0.15), scaled(PALE_STONE, shade), STONE, spin(a, "Y"), taper=0.97)
    m.loft([(0.435, 0.43, 0.43), (0.475, 0.43, 0.43)], scaled(PALE_STONE, 1.08), STONE, 18, caps=(True, False))
    m.loft([(0.475, 0.43, 0.43), (0.476, 0.29, 0.29)], scaled(PALE_STONE, 1.08), STONE, 18, caps=(False, False))
    m.loft([(0.476, 0.29, 0.29), (0.12, 0.28, 0.28)], scaled(PALE_STONE, 0.45), STONE, 18, caps=(False, False))
    m.loft([(0.118, 0.0, 0.0), (0.12, 0.285, 0.285)], linear(0x1B3A40), STONE, 18, caps=(False, True))
    for x in (-0.40, 0.40):
        m.box((x, 0.58, 0), (0.060, 1.16, 0.075), OAK, TIMBER)
    if side == "crusader":
        shingles = linear(0x7B5636)
        for way in (-1, 1):
            for row in range(3):
                y, z = 1.36 - row * 0.085, way * (0.07 + row * 0.115)
                m.box((0, y, z), (1.04, 0.026, 0.150), scaled(shingles, 0.85 + 0.13 * row), TIMBER, spin(way * 0.62, "X"))
        m.tube([(-0.54, 1.41, 0), (0.54, 1.41, 0)], 0.026, OAK, TIMBER, 6)
        for x in (-0.40, 0.40):
            m.add([(x, 1.14, -0.26), (x, 1.14, 0.26), (x, 1.38, 0)], [(0, 1, 2), (2, 1, 0)], PINE, TIMBER)
    else:
        m.box((0, 1.17, 0), (0.98, 0.060, 0.09), OAK, TIMBER)
        for z in (-0.13, 0.13):
            m.box((0, 1.21, z), (0.90, 0.022, 0.20), linear(0x2F7F86), TIMBER, spin(0.35 if z > 0 else -0.35, "X"))
    m.joint("Windlass", (0, 0.92, 0))
    m.part = "Windlass"
    m.tube([(-0.44, 0.92, 0), (0.50, 0.92, 0)], 0.030, PINE, TIMBER, 8, side=(0, 1, 0))
    m.tube([(-0.13, 0.92, 0), (0.13, 0.92, 0)], 0.046, ROPE, STONE, 9, side=(0, 1, 0))
    m.tube([(0.49, 0.92, 0), (0.49, 0.76, 0)], 0.015, IRON, METAL, 5)
    m.tube([(0.48, 0.77, 0), (0.60, 0.77, 0)], 0.017, OAK, TIMBER, 6, side=(0, 1, 0))
    m.joint("Bucket", (0.0, 0.70, 0.045))
    m.part = "Bucket"
    m.tube([(0, 0.92, 0.045), (0, 0.745, 0.045)], 0.008, ROPE, STONE, 4)
    m.tube([(-0.075, 0.655, 0.045), (-0.055, 0.735, 0.045), (0.055, 0.735, 0.045), (0.075, 0.655, 0.045)], 0.007, IRON, METAL, 4, side=(0, 0, 1))
    m.loft([(0.52, 0.062, 0.062), (0.66, 0.082, 0.082)], PINE, TIMBER, 10, at=(0, 0.045), caps=(True, False))
    m.loft([(0.66, 0.082, 0.082), (0.661, 0.070, 0.070), (0.62, 0.068, 0.068)], linear(0x2F5E68), STONE, 10, at=(0, 0.045), caps=(False, True))
    for y in (0.545, 0.625):
        m.loft([(y, 0.070 + (y - 0.52) * 0.14, 0.070 + (y - 0.52) * 0.14), (y + 0.018, 0.072 + (y - 0.52) * 0.14, 0.072 + (y - 0.52) * 0.14)], IRON, METAL, 10, at=(0, 0.045))
    m.part = "Body"
    m.loft([(0, 0.07, 0.07), (0.17, 0.092, 0.092)], PINE, TIMBER, 10, at=(-0.62, 0.18), caps=(True, False))
    m.loft([(0.13, 0.082, 0.082), (0.135, 0.086, 0.086)], linear(0x2F5E68), STONE, 10, at=(-0.62, 0.18))
    return m


def _flag_stones(m, r, count, size=0.075):
    for i in range(count):
        a = 2 * math.pi * i / count
        s = size * m.random.uniform(0.8, 1.2)
        m.ball((math.sin(a) * r, s * 0.35, math.cos(a) * r), (s, s * 0.75, s * 0.9), scaled(linear(0x857A66), m.random.uniform(0.8, 1.15)), STONE, 6, 3)


def campfire():
    m = Sculpt("campfire")
    _flag_stones(m, 0.23, 9)
    m.loft([(0.004, 0.20, 0.20), (0.03, 0.12, 0.12)], SOOT, STONE, 10)
    for i in range(6):
        a = i * 1.05
        m.tube([(math.sin(a) * 0.17, 0.02, math.cos(a) * 0.17), (math.sin(a) * 0.02, 0.13, math.cos(a) * 0.02)], [0.026, 0.020], [scaled(OAK, 0.8), SOOT], TIMBER, 6)
    for i in range(3):
        a = i * 2.094 + 0.4
        m.tube([(math.sin(a) * 0.34, 0, math.cos(a) * 0.34), (-math.sin(a) * 0.03, 0.70, -math.cos(a) * 0.03)], [0.016, 0.013], OAK, TIMBER, 5)
    m.tube([(0, 0.66, 0), (0, 0.40, 0)], 0.007, IRON, METAL, 4)
    m.loft([(0.21, 0.05, 0.05), (0.25, 0.10, 0.10), (0.33, 0.11, 0.11), (0.38, 0.085, 0.085), (0.395, 0.098, 0.098)], IRON, METAL, 10, caps=(True, False))
    m.loft([(0.36, 0.0, 0.0), (0.365, 0.088, 0.088)], linear(0x8A5A2C), STONE, 10, caps=(False, True))
    m.tube([(-0.32, 0.06, 0.34), (0.24, 0.055, 0.44)], 0.058, linear(0x5E4329), TIMBER, 8)
    m.marks["Fire0"], m.marks["Smoke0"] = (0, 0.10, 0), (0, 0.45, 0)
    return m


def bedrolls():
    m = Sculpt("bedrolls")
    for i, (x, z, tint, open_) in enumerate(((-0.36, 0.0, linear(0x7E6A4E), True), (0.06, 0.05, TEAM, True), (0.40, -0.18, linear(0x6B7F8A), False))):
        kind = CLOTH if tint == TEAM else STONE
        if open_:
            m.box((x, 0.012, z), (0.35, 0.024, 0.80), linear(0xB39A62), STONE)
            m.ball((x, 0.052, z - 0.31), (0.125, 0.036, 0.062), CREAM, STONE, 12, 6)

            def over(u, v, lift=0.0, x=x, z=z, i=i):
                side = abs(2 * u - 1)
                crease = 0.007 * math.sin(u * 9 + v * 5 + i * 2) + 0.005 * math.sin(v * 17 - u * 4 + i)
                return (x + (u - 0.5) * 0.39, 0.004 + lift + (0.058 + crease) * (1 - side**5), z - 0.22 + v * (0.62 + 0.015 * math.sin(u * 5 + i)))

            m.sheet(over, 10, 9, tint, kind, back=scaled(tint, 0.7))
            m.sheet(lambda u, v, over=over: over(u, v * 0.17, 0.010), 10, 2, scaled(tint, 1.25) if tint != TEAM else CREAM, STONE)
        else:
            m.tube([(x - 0.17, 0.075, z), (x + 0.17, 0.075, z)], 0.075, tint, kind, 10, side=(0, 1, 0))
            for dx in (-0.09, 0.09):
                m.tube([(x + dx - 0.010, 0.075, z), (x + dx + 0.010, 0.075, z)], 0.080, HIDE, LEATHER, 10, side=(0, 1, 0))
    return m


def jars(n):
    m = Sculpt(f"jars_{n}")
    spots = [((0, 0, 1.3), (0.21, 0.08, 1.0), (-0.04, 0.23, 0.9)), ((-0.12, 0, 1.5), (0.15, -0.06, 1.2), (0.08, 0.20, 0.8), (-0.24, 0.22, 0.75))][n - 1]
    for i, (x, z, k) in enumerate(spots):
        tint = (CLAY, linear(0xC58E5E), GLAZE)[(i + n) % 3 if n == 2 else i % 2]
        m.loft([(0, 0.05 * k, 0.05 * k), (0.12 * k, 0.105 * k, 0.105 * k), (0.22 * k, 0.085 * k, 0.085 * k), (0.28 * k, 0.042 * k, 0.042 * k), (0.33 * k, 0.038 * k, 0.038 * k), (0.35 * k, 0.056 * k, 0.056 * k)], tint, STONE, 11, at=(x, z))
        for way in (-1, 1):
            m.tube([(x + way * 0.040 * k, 0.32 * k, z), (x + way * 0.095 * k, 0.30 * k, z), (x + way * 0.092 * k, 0.21 * k, z)], 0.012 * k, tint, STONE, 5, side=(0, 0, 1))
    return m


def firewood():
    m = Sculpt("firewood")
    for row in range(4):
        for i in range(7 - row % 2):
            m.tube([((i - 3 + 0.5 * (row % 2)) * 0.105, 0.052 + row * 0.092, -0.17), ((i - 3 + 0.5 * (row % 2)) * 0.105, 0.052 + row * 0.092, 0.17)], 0.050 * m.random.uniform(0.85, 1.08), scaled(linear(0x6B4E34), m.random.uniform(0.85, 1.15)), TIMBER, 7, caps=False)
            x, y = (i - 3 + 0.5 * (row % 2)) * 0.105, 0.052 + row * 0.092
            for end in (-1, 1):
                ring = [(x + math.cos(a) * 0.048, y + math.sin(a) * 0.048, end * 0.171) for a in (2 * math.pi * k / 7 for k in range(7))]
                m.add(ring if end > 0 else ring[::-1], [tuple(range(7))], scaled(CUT, m.random.uniform(0.85, 1.1)), TIMBER)
    for x in (-0.42, 0.42):
        m.tube([(x, 0, 0.10), (x, 0.44, 0.10)], 0.020, OAK, TIMBER, 5)
        m.tube([(x, 0, -0.10), (x, 0.44, -0.10)], 0.020, OAK, TIMBER, 5)
    m.tube([(0.66, 0, 0.05), (0.66, 0.22, 0.05)], 0.12, linear(0x6B4E34), TIMBER, 10)
    m.add([(0.66 + math.cos(a) * 0.118, 0.2205, 0.05 - math.sin(a) * 0.118) for a in (2 * math.pi * k / 10 for k in range(10))], [tuple(range(10))], CUT, TIMBER)
    m.tube([(0.64, 0.26, 0.03), (0.56, 0.52, -0.08)], 0.013, PINE, TIMBER, 5)
    m.box((0.655, 0.245, 0.055), (0.030, 0.10, 0.075), linear(0x8A8E93), METAL, spin(0.3, "Z"))
    return m


def coop():
    """Wattle hen house on legs with a ramp."""
    m = Sculpt("coop")
    wattle = linear(0xA98A58)
    for x in (-0.24, 0.24):
        for z in (-0.16, 0.16):
            m.tube([(x, 0, z), (x, 0.50, z)], 0.020, OAK, TIMBER, 5)
    for row in range(5):
        y = 0.20 + row * 0.055
        for z in (-0.17, 0.17):
            m.tube([(-0.26, y, z), (0.26, y, z)], 0.026, scaled(wattle, 0.9 + 0.12 * (row % 2)), TIMBER, 5, side=(0, 1, 0))
        for x in (-0.25, 0.25):
            m.tube([(x, y, -0.17), (x, y, 0.17)], 0.026, scaled(wattle, 0.9 + 0.12 * (row % 2)), TIMBER, 5)
    m.box((0, 0.17, 0), (0.54, 0.024, 0.38), OAK, TIMBER)
    m.box((0.06, 0.30, 0.196), (0.15, 0.20, 0.012), SOOT, STONE)
    for way in (-1, 1):
        for row in range(3):
            m.box((0, 0.63 - row * 0.062, way * (0.045 + row * 0.082)), (0.66, 0.040, 0.125), scaled(STRAW, 0.82 + 0.11 * row), STONE, spin(way * 0.62, "X"))
    m.box((0.06, 0.085, 0.33), (0.13, 0.016, 0.34), PINE, TIMBER, spin(0.53, "X"))
    return m


def trough():
    m = Sculpt("trough")
    for z in (-0.13, 0.13):
        m.box((0, 0.13, z), (0.90, 0.22, 0.045), scaled(PALE_STONE, 0.95), STONE)
    for x in (-0.43, 0.43):
        m.box((x, 0.13, 0), (0.05, 0.22, 0.24), PALE_STONE, STONE)
    m.box((0, 0.17, 0), (0.82, 0.02, 0.23), linear(0x2F5E68), STONE)
    return m


def handcart(n):
    """Barrow left standing on its legs: 1 with greens, 2 with jars, 3 with hay."""
    m = Sculpt(f"handcart_{n}")
    for name, x in (("WheelBL", -1), ("WheelBR", 1)):
        wheel(m, name, (x * 0.29, 0.20, 0.06), 0.20, 0.045, spokes=6)
    m.tube([(-0.32, 0.20, 0.06), (0.32, 0.20, 0.06)], 0.020, TARRED, TIMBER, 6, side=(0, 1, 0))
    for x in (-0.20, 0.20):
        m.tube([(x, 0.29, 0.44), (x, 0.29, -0.30), (x * 1.05, 0.34, -0.78)], [0.022, 0.022, 0.017], OAK, TIMBER, 6)
        m.tube([(x, 0.29, -0.30), (x, 0.0, -0.34)], 0.018, OAK, TIMBER, 5)
    m.box((0, 0.315, 0.05), (0.46, 0.022, 0.74), PINE, TIMBER)
    for x in (-0.235, 0.235):
        m.box((x, 0.385, 0.05), (0.020, 0.12, 0.74), scaled(PINE, 0.86), TIMBER)
    for z in (-0.32, 0.42):
        m.box((0, 0.385, z), (0.47, 0.12, 0.020), scaled(PINE, 0.9), TIMBER)
    if n == 1:
        for i in range(17):
            m.ball((-0.15 + (i % 4) * 0.10, 0.40 + 0.05 * (i > 11), -0.22 + (i // 4) * 0.13), (0.066, 0.055, 0.066), (linear(0x6F8F3C), linear(0x8FA850), linear(0xC2602E))[i % 3], STONE, 7, 4)
    elif n == 2:
        for i in range(6):
            x, z, k = -0.11 + (i % 2) * 0.22, -0.18 + (i // 2) * 0.23, 0.95
            m.loft([(0.33, 0.05, 0.05), (0.43, 0.098, 0.098), (0.55, 0.045, 0.045), (0.60, 0.034, 0.034), (0.62, 0.050, 0.050)], (CLAY, linear(0xC58E5E))[i % 2], STONE, 9, at=(x, z))
    else:
        m.ball((0, 0.42, 0.05), (0.29, 0.23, 0.43), STRAW, STONE, 13, 6, low=-0.2, fold=lambda a, t: 1 + 0.08 * math.sin(a * 5) + 0.05 * math.sin(a * 11))
        m.tube([(0.05, 0.60, 0.10), (0.30, 0.98, 0.0)], 0.011, PINE, TIMBER, 5)
    return m


def cart_resting(side):
    """Ox cart out of work, its shafts on the ground."""
    m = works.cart(side, "grain")
    m.name = f"cart_resting_{side}"
    tilt, axle = Matrix.Rotation(0.42, 3, "X"), Vector((0, 0.30, 0))
    m.pieces = [(part, points if part.startswith("Wheel") else [axle + tilt @ (p - axle) for p in points], *rest) for part, points, *rest in m.pieces]
    low = min(p.y for part, points, *_ in m.pieces if part == "Body" for p in points)
    if low < 0:
        m.pieces = [(part, [Vector((p.x, max(p.y, 0.004), p.z)) for p in points], *rest) for part, points, *rest in m.pieces]
    return m


# -- beasts of the yard ---------------------------------------------------


def chicken(n):
    """1 russet hen, 2 white hen, 3 cock. `Head` pecks, `Leg*` step."""
    m = Sculpt(f"chicken_{n}")
    body = (linear(0x9A5A2C), linear(0xE3DAC4), linear(0x8A3A1C))[n - 1]
    tail = (scaled(body, 0.7), scaled(body, 0.9), linear(0x1F3A35))[n - 1]
    big = 1.18 if n == 3 else 1.0
    k = 0.30 * big
    m.joint("Head", (0, 0.62 * k, 0.24 * k))
    for side, x in (("L", -1), ("R", 1)):
        m.joint("Leg" + side, (x * 0.13 * k, 0.32 * k, 0))
    # Sizes are in body lengths; the bird is a third of a tile long.
    tube = lambda path, radii, color, kind, seg=8, **o: m.tube([(x * k, y * k, z * k) for x, y, z in path], [(r[0] * k, r[1] * k) if isinstance(r, tuple) else r * k for r in radii], color, kind, seg, **o)
    m.part = "Body"
    tube([(0, 0.56, -0.40), (0, 0.50, -0.26), (0, 0.46, 0.0), (0, 0.50, 0.22), (0, 0.60, 0.32)], [(0.05, 0.06), (0.17, 0.17), (0.235, 0.215), (0.18, 0.18), (0.09, 0.09)], body, STONE, 10)
    for i, (up, back) in enumerate(((0.86, -0.50), (0.78, -0.60), (0.66, -0.62)) if n != 3 else ((1.02, -0.44), (1.0, -0.62), (0.84, -0.74), (0.66, -0.72))):
        tube([(0, 0.52, -0.28), (0, (0.52 + up) / 2 + 0.08, (-0.28 + back) / 2 - 0.02), (0, up, back), (0, up - (0.14 if n == 3 else 0.02), back - 0.07)], [(0.05, 0.10), (0.035, 0.10), (0.025, 0.075), (0.008, 0.02)], scaled(tail, 1 + 0.25 * (i % 2)), STONE, 6)
    for x in (-1, 1):
        m.ball((x * 0.205 * k, 0.49 * k, -0.04 * k), (0.055 * k, 0.13 * k, 0.24 * k), scaled(body, 0.82), STONE, 8, 4)
    m.part = "Head"
    neck = linear(0xC98A2E) if n == 3 else body
    tube([(0, 0.54, 0.22), (0, 0.72, 0.30), (0, 0.86, 0.33)], [0.115, 0.075, 0.060], [neck, neck, mixed(neck, body, 0.4)], STONE, 8)
    m.ball((0, 0.90 * k, 0.345 * k), (0.066 * k, 0.074 * k, 0.082 * k), neck, STONE, 8, 5)
    red = linear(0xB3261E)
    crest = 1.7 if n == 3 else 1.0
    m.box((0, (0.97 + 0.02 * crest) * k, 0.35 * k), (0.026 * k, 0.075 * k * crest, 0.13 * k), red, STONE)
    m.box((0, 0.82 * k, 0.405 * k), (0.030 * k, 0.075 * k * crest, 0.035 * k), red, STONE)
    tube([(0, 0.895, 0.41), (0, 0.880, 0.50)], [0.028, 0.004], linear(0xD9A23A), STONE, 5)
    for x in (-1, 1):
        m.ball((x * 0.060 * k, 0.915 * k, 0.375 * k), 0.014 * k, SOOT, STONE, 5, 3)
    for side, x in (("L", -1), ("R", 1)):
        m.part = "Leg" + side
        tube([(x * 0.12, 0.40, 0.0), (x * 0.13, 0.25, -0.02)], [0.075, 0.034], body, STONE, 7)
        tube([(x * 0.13, 0.27, -0.02), (x * 0.13, 0.02, 0.0)], [0.022, 0.020], linear(0xD08F35), STONE, 5)
        for spread in (-0.35, 0.0, 0.35):
            tube([(x * 0.13, 0.018, 0.0), (x * 0.13 + 0.13 * spread, 0.012, 0.11)], [0.018, 0.010], linear(0xD08F35), STONE, 4)
    return m


def chicks():
    m = Sculpt("chicks")
    for i in range(5):
        a, r = i * 1.35, 0.10 + 0.035 * (i % 3)
        x, z, turn = math.sin(a) * r, math.cos(a) * r, i * 1.9
        c, s = math.cos(turn), math.sin(turn)
        m.ball((x, 0.034, z), (0.026, 0.024, 0.028), linear(0xE0BE5A), STONE, 7, 4)
        m.ball((x + s * 0.024, 0.062, z + c * 0.024), 0.017, linear(0xE6C869), STONE, 7, 4)
        m.tube([(x + s * 0.038, 0.060, z + c * 0.038), (x + s * 0.050, 0.057, z + c * 0.050)], [0.005, 0.001], linear(0xC27A2C), STONE, 4)
        for e in (-1, 1):
            m.tube([(x + e * c * 0.010, 0.018, z - e * s * 0.010), (x + e * c * 0.010, 0, z - e * s * 0.010)], 0.003, linear(0xC27A2C), STONE, 4)
    return m


def _beast(m, k, coat, belly, dark, *, tall, long, girth, head, ears, muzzle, tail, legs, eyes=SOOT):
    """Small four-legged animal with the joints the client's herds use. Heights in units of `k`."""
    front, rear, mid = long * 0.42, -long * 0.42, tall * 0.52
    joints = {"Neck": (0, tall * 0.94, front), "Head": (0, tall + head * 0.6, front + head * 0.9), "Tail": (0, tall * 0.98, rear - girth * 0.4)}
    joints |= {"UpperF": (girth * 0.55, tall * 0.78, front * 0.90), "LowerF": (girth * 0.55, mid * 0.80, front * 0.90), "UpperB": (girth * 0.55, tall * 0.80, rear * 0.92), "LowerB": (girth * 0.55, mid * 0.80, rear * 1.02)}
    mounts._joints(m, {name: tuple(v * k for v in at) for name, at in joints.items()}, "")
    at = lambda x, y, z: (x * k, y * k, z * k)
    m.part = "Body"
    m.tube([at(0, tall * 0.92, rear * 1.18), at(0, tall * 0.90, rear * 0.85), at(0, tall * 0.86, 0), at(0, tall * 0.86, front * 0.8), at(0, tall * 0.90, front * 1.12)],
           [(girth * 0.30 * k, girth * 0.32 * k), (girth * 0.82 * k, girth * 0.88 * k), (girth * 0.84 * k, girth * 0.90 * k), (girth * 0.88 * k, girth * 1.02 * k), (girth * 0.42 * k, girth * 0.5 * k)], [coat, coat, mixed(coat, belly, 0.25), coat, coat], LEATHER, 10)
    m.part = "Neck"
    m.tube([at(0, tall * 0.90, front * 0.85), at(0, tall + head * 0.5, front + head * 0.75)], [girth * 0.62 * k, head * 0.52 * k], coat, LEATHER, 8)
    m.part = "Head"
    hy, hz = tall + head * 0.75, front + head * 1.05
    m.ball(at(0, hy, hz), (head * 0.62 * k, head * 0.56 * k, head * 0.66 * k), coat, LEATHER, 9, 6)
    m.tube([at(0, hy - head * 0.12, hz + head * 0.35), at(0, hy - head * 0.20, hz + head * (0.6 + muzzle))], [head * 0.36 * k, head * 0.20 * k], [coat, belly], LEATHER, 7)
    m.ball(at(0, hy - head * 0.14, hz + head * (0.64 + muzzle)), head * 0.10 * k, dark, STONE, 5, 3)
    for x in (-1, 1):
        m.tube([at(x * head * 0.36, hy + head * 0.34, hz - head * 0.05), at(x * head * 0.44, hy + head * (0.34 + ears), hz - head * 0.08)], [(head * 0.20 * k, head * 0.10 * k), (0.004 * k, 0.004 * k)], coat, LEATHER, 5)
        m.ball(at(x * head * 0.34, hy + head * 0.12, hz + head * 0.48), head * 0.10 * k, eyes, STONE, 5, 3)
    m.part = "Tail"
    m.tube([at(*p) for p in tail], [legs * 0.85 * k] * (len(tail) - 1) + [legs * 0.35 * k], [coat] * (len(tail) - 1) + [dark], LEATHER, 6)
    for side, x in (("L", -1), ("R", 1)):
        for end, z, foot in (("F", front * 0.90, front * 0.90), ("B", rear * 0.92, rear * 1.02)):
            m.part = f"Upper{end}{side}"
            m.tube([at(x * girth * 0.50, tall * 0.86, z), at(x * girth * 0.55, mid * 0.74, foot)], [legs * 1.7 * k, legs * k], coat, LEATHER, 7)
            m.part = f"Lower{end}{side}"
            m.tube([at(x * girth * 0.55, mid * 0.86, foot), at(x * girth * 0.55, legs * 0.6, foot + legs * 0.3)], [legs * k, legs * 0.8 * k], [coat, belly], LEATHER, 6)
            m.ball(at(x * girth * 0.55, legs * 0.6, foot + legs * 0.9), (legs * 1.05 * k, legs * 0.6 * k, legs * 1.5 * k), belly, LEATHER, 6, 3)
    m.part = "Body"
    return m


CATS = [(0xB9732F, 0xE8D2B0, 0x7A4418), (0x3A3532, 0xD9D2C6, 0x201C1A), (0xC9BCA4, 0xEDE6D6, 0x7E6F58)]


def cat(n):
    m = Sculpt(f"cat_{n}")
    coat, belly, dark = (linear(c) for c in CATS[n - 1])
    return _beast(m, 1.0, coat, belly, dark, tall=0.155, long=0.29, girth=0.062, head=0.075, ears=0.52, muzzle=0.02, legs=0.017,
                  tail=[(0, 0.150, -0.135), (0, 0.175, -0.190), (0, 0.240, -0.215), (0, 0.300, -0.195)], eyes=linear(0x9BAE3A))


def cat_asleep():
    m = Sculpt("cat_asleep")
    coat, belly, dark = (linear(c) for c in CATS[0])
    ring = [(math.sin(a) * 0.085, 0.050, math.cos(a) * 0.085) for a in (math.radians(d) for d in range(0, 281, 40))]
    m.tube(ring, [0.030, 0.050, 0.060, 0.064, 0.064, 0.060, 0.052, 0.040], coat, LEATHER, 8)
    m.tube([(math.sin(a) * 0.125, 0.022, math.cos(a) * 0.125) for a in (math.radians(d) for d in range(250, 400, 25))], [0.016] * 5 + [0.008], [coat] * 5 + [dark], LEATHER, 6)
    m.ball((0.0, 0.066, 0.080), (0.045, 0.038, 0.044), coat, LEATHER, 9, 5)
    m.ball((-0.036, 0.055, 0.092), 0.018, belly, LEATHER, 6, 4)
    for x in (-0.012, 0.032):
        m.tube([(x, 0.092, 0.070), (x + 0.004, 0.125, 0.066)], [(0.015, 0.008), (0.001, 0.001)], coat, LEATHER, 5)
    return m


def dog(n):
    m = Sculpt(f"dog_{n}")
    coat, belly, dark = [(linear(0xB08A56), linear(0xD8C39A), linear(0x4A3522)), (linear(0x6A5A4C), linear(0xB8A78C), linear(0x2A211C))][n - 1]
    return _beast(m, 1.0, coat, belly, dark, tall=0.32, long=0.50, girth=0.095, head=0.105, ears=0.34, muzzle=0.50, legs=0.024,
                  tail=[(0, 0.32, -0.25), (0, 0.37, -0.34), (0, 0.45, -0.39), (0, 0.51, -0.35)])


LIFE = {}
for side in SIDES:
    for good in ("fruit", "bread", "cloth", "pottery", "spice"):
        LIFE[f"stall_{good}_{side}"] = (lambda detail=0, g=good, s=side: stall(g, s), 1)
    LIFE[f"draw_well_{side}"] = (lambda detail=0, s=side: draw_well(s), 1)
    LIFE[f"cart_resting_{side}"] = (lambda detail=0, s=side: cart_resting(s), 1)
    LIFE[f"vendor_{side}"] = (lambda detail=0, s=side: vendor(s, detail), 2)
    for kind in CROWDS:
        LIFE[f"crowd_{kind}_{side}"] = (lambda detail=0, k=kind, s=side: crowd(k, s, detail), 2)
for posture in ("standing", "bowing", "sitting", "prostrate"):
    LIFE[f"worshipper_{posture}_ayyubid"] = (lambda detail=0, p=posture: worshipper(p, detail), 2)
for n in (1, 2, 3):
    LIFE[f"pilgrim_{n}_crusader"] = (lambda detail=0, n=n: pilgrim(n, detail), 2)
for build, count in ((prayer_rug, 4), (laundry, 3), (jars, 2), (handcart, 3), (chicken, 3), (cat, 3), (dog, 2)):
    LIFE |= {f"{build.__name__}_{n}": (lambda detail=0, b=build, n=n: b(n), 1) for n in range(1, count + 1)}
for build in (campfire, bedrolls, firewood, coop, trough, chicks, cat_asleep):
    LIFE[build.__name__] = (lambda detail=0, b=build: b(), 1)
