"""Engines, boats, carts, tools and the goods people carry."""

import math

from mathutils import Matrix, Vector

from sculpt import CLOTH, LEATHER, METAL, STONE, TEAM, TIMBER, Sculpt, linear, mixed, scaled

from . import mounts
from .body import BRASS, CREAM, DARK_HIDE, DARK_STEEL, HIDE, LINEN, SOOT, STEEL

OAK, PINE, TARRED = linear(0x7A5734), linear(0x9C7447), linear(0x46321F)
CUT = linear(0xC79A62)
ROPE = linear(0xB79A66)
IRON = linear(0x55585C)
FLEECE = linear(0xCDBB97)


def spin(angle, axis="X"):
    return Matrix.Rotation(angle, 3, axis)


def wheel(m, name, at, radius, wide=0.055, spokes=6, solid=False):
    m.joint(name, at)
    m.part = name
    x, y, z = at
    if solid:
        m.tube([(x - wide / 2, y, z), (x + wide / 2, y, z)], radius * 0.94, OAK, TIMBER, 16)
    else:
        for i in range(16):
            a, b = 2 * math.pi * i / 16, 2 * math.pi * (i + 1) / 16
            mid = (a + b) / 2
            m.box((x, y + math.sin(mid) * radius * 0.86, z + math.cos(mid) * radius * 0.86), (wide, radius * 0.17, radius * 0.36), OAK, TIMBER, spin(math.pi / 2 - mid))
        for i in range(spokes):
            a = 2 * math.pi * i / spokes
            m.tube([(x, y, z), (x, y + math.sin(a) * radius * 0.82, z + math.cos(a) * radius * 0.82)], radius * 0.065, PINE, TIMBER, 5)
    m.tube([(x - wide * 0.52, y, z), (x + wide * 0.52, y, z)], radius, IRON, METAL, 16, caps=False)
    m.tube([(x + wide * 0.52, y, z), (x - wide * 0.52, y, z)], radius * 0.92, scaled(IRON, 0.5), METAL, 16, caps=False)
    m.tube([(x - wide * 0.9, y, z), (x + wide * 0.9, y, z)], radius * 0.21, TARRED, TIMBER, 8)
    m.part = "Body"


def beam(m, a, b, thick=0.05, color=OAK, wide=None):
    m.tube([a, b], [(wide or thick, thick)] * 2, color, TIMBER, 4, power=8, side=(1, 0, 0) if abs(Vector(b).x - Vector(a).x) < abs(Vector(b).z - Vector(a).z) + abs(Vector(b).y - Vector(a).y) else (0, 1, 0))


def lash(m, at, radius, wide=0.05, axis=(0, 1, 0)):
    a = Vector(axis).normalized()
    m.tube([Vector(at) - a * wide / 2, Vector(at) + a * wide / 2], radius, ROPE, CLOTH, 8)


def pennant(m, at, long=0.30, tall=0.13):
    x, y, z = at
    m.sheet(lambda u, v: (x + 0.02 * math.sin(u * 5), y - tall * v * (1 - 0.7 * u) - 0.03 * u - tall * 0.35 * u * (1 - v), z - long * u), 5, 2, TEAM, CLOTH)


def ram(faction):
    m = Sculpt(f"ram_{faction}")
    for name, x, z in (("WheelFL", -1, 1), ("WheelFR", 1, 1), ("WheelBL", -1, -1), ("WheelBR", 1, -1)):
        wheel(m, name, (x * 0.435, 0.185, z * 0.418), 0.185, 0.07, solid=True)
    for x in (-0.33, 0.33):
        beam(m, (x, 0.235, -0.66), (x, 0.235, 0.66), 0.045)
    for z in (-0.60, -0.2, 0.2, 0.60):
        beam(m, (-0.36, 0.25, z), (0.36, 0.25, z), 0.035)
    for z in (-0.56, 0.0, 0.56):
        for x in (-0.33, 0.33):
            beam(m, (x, 0.24, z), (x * 0.94, 0.92, z), 0.038)
        beam(m, (-0.40, 0.92, z), (0.40, 0.92, z), 0.034)
        for x in (-1, 1):
            beam(m, (x * 0.42, 0.90, z), (0, 1.255, z), 0.030)
    beam(m, (0, 1.235, -0.70), (0, 1.235, 0.70), 0.038)
    hides = [HIDE, scaled(HIDE, 1.35), mixed(HIDE, FLEECE, 0.30), scaled(HIDE, 0.8)]
    for side in (-1, 1):
        for row in range(3):
            for i in range(5):
                z0, z1 = -0.76 + i * 0.304, -0.76 + (i + 1) * 0.304 + 0.03
                t0, t1 = row / 3, (row + 1) / 3 + 0.05
                skin = m.random.choice(hides)
                kind = LEATHER
                if (faction == "crusader" and i == 2) or (faction == "ayyubid" and row == 2):
                    skin, kind = TEAM, CLOTH
                lift = 0.022 * (2 - row) + m.random.uniform(0, 0.012)

                def panel(u, v, z0=z0, z1=z1, t0=t0, t1=t1, lift=lift):
                    t = t0 + (t1 - t0) * v
                    z = z1 + (z0 - z1) * u if side > 0 else z0 + (z1 - z0) * u
                    ragged = 0.018 * math.sin(z * 31 + side) if v > 0.9 else 0
                    return (side * (0.02 + 0.515 * t), 1.31 + lift - 0.42 * t - 0.10 * t * t - ragged - 0.03 * math.sin(math.pi * ((z + 0.76) / 1.52)) * t, z)

                m.sheet(panel, 3, 2, skin, kind, back=scaled(HIDE, 0.35))
    m.tube([(0, 1.345, -0.78), (0, 1.345, 0.78)], 0.045, DARK_HIDE, LEATHER, 7)
    pennant(m, (0, 1.72, 0.66), 0.34, 0.17)
    m.tube([(0, 1.28, 0.67), (0, 1.76, 0.67)], 0.013, PINE, TIMBER, 5)

    m.joint("ArmR", (0, 0, 0))
    m.part = "ArmR"
    m.tube([(0, 0.545, -0.72), (0, 0.545, -0.1), (0, 0.545, 0.62)], [0.066, 0.074, 0.080], PINE, TIMBER, 10)
    for z in (-0.5, -0.05, 0.40):
        m.tube([(0, 0.545, z - 0.035), (0, 0.545, z + 0.035)], 0.090, IRON, METAL, 10)
    for z in (-0.38, 0.28):
        for x in (-1, 1):
            m.tube([(x * 0.085, 0.545, z), (x * 0.20, 0.91, z)], 0.010, ROPE, CLOTH, 5)
        lash(m, (0, 0.545, z), 0.088, 0.045, (0, 0, 1))
    if faction == "crusader":
        m.tube([(0, 0.545, 0.60), (0, 0.560, 0.72), (0, 0.530, 0.82), (0, 0.505, 0.87)], [0.090, 0.088, 0.064, 0.030], IRON, METAL, 10)
        for x in (-1, 1):
            m.tube([(x * 0.06, 0.61, 0.70), (x * 0.125, 0.665, 0.66), (x * 0.155, 0.62, 0.60), (x * 0.14, 0.565, 0.66), (x * 0.115, 0.575, 0.70)], [0.034, 0.030, 0.024, 0.016, 0.004], BRASS, METAL, 7)
    else:
        m.tube([(0, 0.545, 0.60), (0, 0.545, 0.70), (0, 0.545, 0.86)], [0.092, 0.092, 0.010], IRON, METAL, 8)
        m.tube([(0, 0.545, 0.585), (0, 0.545, 0.625)], 0.105, BRASS, METAL, 10)
    return m


def mangonel(faction):
    m = Sculpt(f"mangonel_{faction}")
    for name, x, z in (("WheelFL", -1, 1), ("WheelFR", 1, 1), ("WheelBL", -1, -1), ("WheelBR", 1, -1)):
        wheel(m, name, (x * 0.35, 0.17, z * 0.401), 0.17, 0.065, solid=True)
    for x in (-0.255, 0.255):
        beam(m, (x, 0.265, -0.62), (x, 0.265, 0.62), 0.050)
        beam(m, (x, 0.30, -0.02), (x * 0.92, 0.80, -0.02), 0.046)
        beam(m, (x, 0.30, 0.42), (x * 0.95, 0.735, 0.03), 0.034)
        beam(m, (x, 0.30, -0.44), (x * 0.95, 0.735, -0.07), 0.034)
        beam(m, (x, 0.30, 0.50), (x * 0.92, 0.985, 0.235), 0.036)
        beam(m, (x * 0.95, 0.80, -0.02), (x * 0.92, 0.965, 0.235), 0.030)
        m.tube([(x * 1.15, 0.71, -0.02), (x * 1.42, 0.71, -0.02)], 0.070, IRON, METAL, 9)
        m.tube([(x * 1.42, 0.62, -0.02), (x * 1.42, 0.80, -0.02)], 0.014, PINE, TIMBER, 5)
    for z in (-0.58, 0.58):
        beam(m, (-0.32, 0.265, z), (0.32, 0.265, z), 0.046)
    for i in range(4):
        beam(m, (-0.17 + i * 0.113, 0.322, -0.24), (-0.17 + i * 0.113, 0.322, 0.54), 0.012, PINE, 0.052)
    m.tube([(-0.29, 0.985, 0.235), (0.29, 0.985, 0.235)], 0.050, OAK, TIMBER, 8, side=(0, 1, 0))
    m.tube([(-0.12, 0.985, 0.235), (0.12, 0.985, 0.235)], 0.084, TEAM, CLOTH, 9, side=(0, 1, 0))
    m.tube([(-0.30, 0.71, -0.02), (0.30, 0.71, -0.02)], 0.052, ROPE, CLOTH, 9, side=(0, 1, 0))
    m.tube([(-0.30, 0.40, -0.52), (0.30, 0.40, -0.52)], 0.050, PINE, TIMBER, 8, side=(0, 1, 0))
    m.tube([(-0.10, 0.40, -0.52), (0.10, 0.40, -0.52)], 0.064, ROPE, CLOTH, 9, side=(0, 1, 0))
    for x in (-1, 1):
        beam(m, (x * 0.255, 0.27, -0.52), (x * 0.255, 0.45, -0.52), 0.030)
        for a in (0.5, 2.07):
            d = Vector((0, math.sin(a), math.cos(a))) * 0.15
            m.tube([Vector((x * 0.325, 0.40, -0.52)) - d, Vector((x * 0.325, 0.40, -0.52)) + d], 0.012, PINE, TIMBER, 5)
    for i, (x, z) in enumerate(((-0.10, 0.36), (0.03, 0.42), (0.10, 0.31), (-0.02, 0.30), (0.02, 0.36))):
        m.ball((x, 0.385 + (0.10 if i == 4 else 0), z), 0.062, linear(0x8E887C), STONE, 8, 5)
    for x in (-0.262, 0.262):
        m.tube([(x * 0.92, 0.96, 0.235), (x * 0.92, 1.42, 0.235)], 0.012, PINE, TIMBER, 5)
        pennant(m, (x * 0.92, 1.40, 0.225), 0.28, 0.14)

    pivot = Vector((0, 0.71, -0.02))
    m.joint("ArmR", pivot)
    m.part = "ArmR"
    along = Vector((0, 0.677, -0.608)).normalized()
    at = lambda t, off=0.0: pivot + along * t + Vector((0, 0.67, 0.74)) * off
    m.tube([at(-0.16), at(0.0), at(0.42), at(0.70)], [(0.040, 0.044), (0.044, 0.050), (0.034, 0.036), (0.030, 0.030)], PINE, TIMBER, 6, power=5)
    for t in (0.10, 0.34, 0.60):
        lash(m, at(t), 0.056 - t * 0.02, 0.05, along)
    m.tube([at(0.68, -0.045), at(0.80, -0.055), at(0.93, -0.035)], [(0.040, 0.018), (0.100, 0.024), (0.055, 0.018)], OAK, TIMBER, 9)
    m.tube([at(0.66, 0.0), at(0.80, -0.022), at(0.95, 0.012)], [(0.020, 0.012), (0.106, 0.014), (0.040, 0.012)], IRON, METAL, 9)
    m.ball(at(0.80, 0.055), 0.080, linear(0x8E887C), STONE, 9, 6)
    m.marks["Launch"] = (0, 0.645, -0.54)
    return m


def trebuchet(faction):
    """Counterweight engine. `ArmR` turns on x at its axle, `Weight` hangs from the short end."""
    m = Sculpt(f"trebuchet_{faction}")
    for x in (-0.42, 0.42):
        beam(m, (x, 0.09, -1.05), (x, 0.09, 0.95), 0.075)
        for z in (-0.72, 0.72):
            beam(m, (x, 0.12, z), (x * 0.80, 1.90, 0.02 if z > 0 else -0.02), 0.058)
        beam(m, (x * 0.92, 0.80, -0.44), (x * 0.92, 0.80, 0.44), 0.040)
        beam(m, (x * 1.9, 0.08, 0.0), (x * 0.86, 1.30, 0.0), 0.042)
        m.tube([(x * 0.70, 1.90, 0), (x * 1.02, 1.90, 0)], 0.085, IRON, METAL, 9, side=(0, 1, 0))
        m.tube([(x * 0.8, 1.92, 0), (x * 0.8, 2.55, 0)], 0.016, PINE, TIMBER, 5)
        pennant(m, (x * 0.8, 2.52, -0.01), 0.42, 0.22)
    for z in (-0.95, -0.35, 0.35, 0.85):
        beam(m, (-0.86 if abs(z) < 0.5 else -0.46, 0.09, z), (0.86 if abs(z) < 0.5 else 0.46, 0.09, z), 0.058)
    m.tube([(-0.46, 0.34, -0.80), (0.46, 0.34, -0.80)], 0.075, PINE, TIMBER, 9, side=(0, 1, 0))
    m.tube([(-0.16, 0.34, -0.80), (0.16, 0.34, -0.80)], 0.100, ROPE, CLOTH, 9, side=(0, 1, 0))
    for i in range(7):
        m.ball((-0.26 + 0.13 * (i % 4) + 0.05 * (i // 4), 0.20 + 0.14 * (i // 4), 0.62 + 0.05 * (i % 2)), 0.085, linear(0x8E887C), STONE, 8, 5)
    axle, way = Vector((0, 1.90, 0)), Vector((0, 0.54, 0.84))
    m.joint("ArmR", axle)
    m.part = "ArmR"
    m.tube([axle + way * t for t in (0.62, 0.0, -0.9, -1.85)], [(0.085, 0.100), (0.080, 0.098), (0.055, 0.070), (0.032, 0.038)], PINE, TIMBER, 6, power=5)
    m.tube([(-0.40, 1.90, 0), (0.40, 1.90, 0)], 0.055, IRON, METAL, 8, side=(0, 1, 0))
    for t in (0.42, -0.35, -0.9, -1.4):
        lash(m, axle + way * t, 0.115 - 0.035 * abs(t), 0.07, way)
    hang = axle + way * 0.56
    m.joint("Weight", hang)
    m.part = "Weight"
    m.tube([hang - Vector((0.24, 0, 0)), hang + Vector((0.24, 0, 0))], 0.035, IRON, METAL, 7, side=(0, 1, 0))
    for x in (-0.21, 0.21):
        beam(m, hang + Vector((x, 0.04, 0)), hang + Vector((x, -0.46, 0)), 0.030)
    c = hang - Vector((0, 0.70, 0))
    m.box(c, (0.46, 0.50, 0.56), OAK, TIMBER, taper=1.12)
    for z in (-0.18, 0.18):
        m.box(c + Vector((0, 0, z)), (0.50, 0.52, 0.045), IRON, METAL, taper=1.12)
    m.box(c + Vector((0, 0.02, 0.0)), (0.475, 0.16, 0.575), TEAM, CLOTH, taper=1.03)
    for i in range(5):
        m.ball(c + Vector((-0.15 + 0.075 * i, 0.26, 0.12 * (-1) ** i)), 0.095, linear(0x8E887C), STONE, 7, 4)
    return m


def hull(m, long, beam_, high, keel, color, trim, stern=0.0, planks=4):
    """Planked shell; `v` runs from the gunwale to the keel."""

    def half(z):
        t = abs(2 * z / long)
        return beam_ * max(0.0, 1 - t ** 2.6) ** 0.62

    def sheer(z):
        t = 2 * z / long
        return high * (1 + 0.55 * max(0, t) ** 3 + (0.42 + stern) * max(0, -t) ** 3)

    def shell(u, v, side, out=0.0):
        z = (0.5 - u) * long * (1 if side > 0 else -1) * 0.999
        w, top, low = half(z), sheer(z), -keel * (1 - abs(2 * z / long) ** 4)
        a = min(v, 0.999) * math.pi / 2
        return (side * (w * math.cos(a) ** 0.72 + out), low + (top - low) * (1 - math.sin(a) ** 1.4), z)

    for side in (1, -1):
        for row in range(planks):
            tone = trim if row == 0 else scaled(color, (1.0, 0.86, 1.05, 0.9)[row % 4])
            m.sheet(lambda u, v: shell(u, (row + v * 1.04) / planks * 0.999, side, 0.008 * (planks - row)), 14, 2, tone, CLOTH if tone == TEAM else TIMBER, back=scaled(color, 0.55), gap=0.030)
        m.tube([Vector(shell(u / 14, 0.0, side)) + Vector((0, 0.012, 0)) for u in range(15)], [(0.030, 0.022)] * 15, TARRED, TIMBER, 5)
    for end in (-1, 1):
        z = end * long / 2
        m.tube([(0, -keel * 0.55, z * 0.93), (0, sheer(z) * 0.4, z * 1.005), (0, sheer(z) + high * 0.16, z * 1.03), (0, sheer(z) + high * 0.62, z * (1.09 if end > 0 else 1.04))], [(0.034, 0.030), (0.036, 0.036), (0.032, 0.036), (0.020, 0.026)], TARRED, TIMBER, 6)
    return half, sheer


def barge(faction):
    m = Sculpt(f"barge_{faction}")
    half, sheer = hull(m, 2.70, 0.74, 0.42, 0.22, OAK, TEAM, 0.15)
    for i in range(9):
        z = -0.96 + i * 0.24
        w = half(z) * 0.90
        m.box((0, 0.10, z), (w * 2, 0.030, 0.225), scaled(PINE, 0.86 + 0.16 * (i % 2)), TIMBER)
    for z in (-0.62, 0.62):
        m.box((0, 0.26, z), (half(z) * 1.86, 0.040, 0.15), OAK, TIMBER)
    m.tube([(0, 0.05, 0.10), (0, 1.95, 0.06)], [0.050, 0.034], PINE, TIMBER, 8)
    if faction == "crusader":
        m.tube([(-0.78, 1.66, 0.10), (0.78, 1.66, 0.10)], [0.026, 0.026], PINE, TIMBER, 6, side=(0, 1, 0))
        belly = lambda u, v: (-0.72 + 1.44 * u, 1.63 - 0.98 * v, 0.13 + 0.26 * math.sin(u * math.pi) * math.sin(v * math.pi * 0.75 + 0.35))
        for i in range(6):
            tint = TEAM if i % 2 == 0 else CREAM
            m.sheet(lambda u, v: belly((i + u) / 6, v), 2, 6, tint, CLOTH if tint == TEAM else STONE)
        for x in (-1, 1):
            m.tube([(x * 0.72, 0.65, 0.30), (x * 0.60, 0.42, -0.55)], 0.007, ROPE, CLOTH, 4)
    else:
        a, b = Vector((0, 1.16, 0.98)), Vector((0, 2.20, -0.62))
        m.tube([a, a.lerp(b, 0.5), b], [0.022, 0.034, 0.018], PINE, TIMBER, 6)
        foot = Vector((0.10, 0.52, -0.92))

        def lateen(u, v):
            edge = a.lerp(b, u)
            low = a.lerp(foot, u)
            p = edge.lerp(low, v)
            return p + Vector((0.24 * math.sin(math.pi * min(1, u * 1.1)) * math.sin(math.pi * v), 0, 0))

        m.sheet(lambda u, v: lateen(u, v * 0.76), 8, 5, TEAM, CLOTH)
        m.sheet(lambda u, v: lateen(u, 0.76 + v * 0.24), 8, 2, CREAM, STONE)
        m.tube([foot, (0.05, 0.50, -1.10)], 0.007, ROPE, CLOTH, 4)
    for x in (-1, 1):
        for z in (-0.35, 0.35):
            m.tube([(x * half(z), sheer(z), z), (0, 1.60, 0.07)], 0.007, ROPE, CLOTH, 4)
        for i in range(4):
            z = -0.55 + i * 0.34
            m.tube([(x * half(z) * 0.8, 0.52, z), (x * (half(z) + 0.42), -0.02, z - 0.16)], 0.014, PINE, TIMBER, 5)
            m.box((x * (half(z) + 0.47), -0.075, z - 0.18), (0.030, 0.16, 0.075), PINE, TIMBER, spin(0.55 * x, "Z"))
        for i in range(5):
            z = -0.70 + i * 0.34
            c = Vector((x * (half(z) + 0.035), sheer(z) + 0.035, z))
            m.tube([c - Vector((0.014 * x, 0, 0)), c + Vector((0.014 * x, 0, 0)), c + Vector((0.030 * x, 0, 0))], [0.115, 0.112, 0.050], TEAM if i % 2 == 0 else CREAM, CLOTH if i % 2 == 0 else STONE, 12)
            m.tube([c + Vector((0.026 * x, 0, 0)), c + Vector((0.052 * x, 0, 0))], [0.036, 0.012], BRASS, METAL, 8)
    m.tube([(0.36, 0.72, -1.15), (0.40, -0.12, -1.34)], [(0.020, 0.020), (0.020, 0.080)], OAK, TIMBER, 6)
    m.tube([(0, 1.93, 0.06), (0, 2.30, 0.06)], 0.010, PINE, TIMBER, 5)
    pennant(m, (0, 2.28, 0.05), 0.42, 0.16)
    return m


# Where an oar of the skiff turns, and how far in and out of the boat it goes.
# `clips.rs` rows with the same numbers.
THOLE, HANDLE, BLADE = (0.375, 0.300, -0.17), (0.085, 0.385), (1.30, -0.055)


def skiff(faction):
    """Clinker boat for one hand, who sits on the middle thwart and looks astern."""
    m = Sculpt(f"skiff_{faction}")
    half, sheer = hull(m, 1.75, 0.40, 0.25, 0.14, PINE, TEAM, 0.1, planks=4)
    for z, high in ((-0.50, 0.165), (0.0, 0.170), (0.46, 0.170)):
        m.box((0, high, z), (half(z) * 1.86, 0.026, 0.12), OAK, TIMBER)
    for i in range(6):
        z = -0.55 + i * 0.22
        m.box((0, 0.02, z), (half(z) * 1.5, 0.020, 0.20), scaled(OAK, 0.8), TIMBER)
    for z in (-0.32, -0.02, 0.28, 0.58):
        for x in (-1, 1):
            w = half(z)
            m.tube([(x * w * 0.97, sheer(z) - 0.01, z), (x * w * 0.88, 0.10, z), (x * w * 0.55, 0.005, z)], 0.014, scaled(OAK, 0.75), TIMBER, 5)
    # A mast with its yard lowered and the sail rolled round it, out of the oars' way.
    m.tube([(0, 0.03, 0.46), (0, 1.02, 0.44)], [0.026, 0.017], PINE, TIMBER, 8)
    roll = [(0.03, 0.34, 0.72), (0.035, 0.44, 0.52), (0.04, 0.56, 0.30), (0.04, 0.70, 0.02)]
    m.tube(roll, [0.018, 0.045, 0.040, 0.014], CREAM if faction == "crusader" else TEAM, STONE if faction == "crusader" else CLOTH, 8)
    m.tube([(0.03, 0.31, 0.80), (0.04, 0.76, -0.08)], [0.011, 0.009], PINE, TIMBER, 5)
    for z, y in ((0.60, 0.40), (0.42, 0.49), (0.20, 0.61)):
        m.tube([(-0.012, y, z), (0.036, y + 0.05, z), (0.084, y, z), (0.036, y - 0.05, z), (-0.012, y, z)], 0.006, ROPE, CLOTH, 4, caps=False)
    m.tube([(0, 0.98, 0.44), (0, 0.30, 0.84)], 0.004, ROPE, CLOTH, 3)
    # A basket of the last catch in the stern, and a heap of net with its corks.
    m.loft([(0.03, 0.10, 0.10), (0.16, 0.13, 0.13), (0.175, 0.135, 0.135)], linear(0xB08A4E), TIMBER, 12, at=(-0.11, -0.56), caps=(True, False))
    for i in range(7):
        t = i * 0.95
        c = Vector((-0.11 + 0.055 * math.cos(t), 0.165 + 0.008 * (i % 3), -0.56 + 0.055 * math.sin(t)))
        m.tube([c - Vector((0.07, 0, 0.02)), c, c + Vector((0.06, 0.015, 0.03)), c + Vector((0.09, 0.02, 0.04))], [(0.004, 0.004), (0.014, 0.024), (0.006, 0.008), (0.003, 0.022)], linear(0x9FB0B8), METAL, 6, side=(0, 1, 0))
    m.ball((0.12, 0.08, -0.58), (0.12, 0.085, 0.13), linear(0x6F7A62), CLOTH, 10, 5, fold=lambda a, t: 1 + 0.09 * math.sin(a * 5))
    for i in range(6):
        a = i * 1.1
        m.ball((0.12 + 0.075 * math.cos(a), 0.145, -0.58 + 0.08 * math.sin(a)), 0.020, linear(0xC58B4A), TIMBER, 6, 3)
    x0, y0, z0 = THOLE
    for x in (-1, 1):
        m.part = "Body"
        for off in (-0.022, 0.022):
            m.tube([(x * x0, y0 - 0.05, z0 + off), (x * x0, y0 + 0.045, z0 + off)], 0.009, TARRED, TIMBER, 5)
        m.part = m.joint("OarR" if x < 0 else "OarL", (x * x0, y0, z0))
        grip, tip = Vector((x * HANDLE[0], HANDLE[1], z0)), Vector((x * BLADE[0], BLADE[1], z0))
        along = tip - grip
        m.tube([grip, grip + along * 0.10, grip + along * 0.13, grip + along * 0.72], [0.012, 0.012, 0.017, 0.012], [LINEN, LINEN, OAK, OAK], TIMBER, 7)
        flat = [(0.70, 0.013), (0.76, 0.040), (0.90, 0.052), (0.985, 0.046), (1.0, 0.020)]
        m.tube([grip + along * t for t, _ in flat], [(w, 0.008) for _, w in flat], [OAK, OAK, scaled(OAK, 0.85), scaled(OAK, 0.8), scaled(OAK, 0.8)], TIMBER, 8, side=(0, 0, 1))
    m.part = "Body"
    return m


def _heap(m, good, y, long, wide):
    """What fills a cart, a stall or a yard."""
    if good == "grain":
        for i in range(8):
            x, z = (-0.5 + (i % 2)) * wide * 0.52, -long * 0.36 + (i % 4) * long * 0.24
            sack(m, (x + m.random.uniform(-0.02, 0.02), y + (0.0 if i < 8 else 0.12), z), FLEECE if i % 3 else LINEN)
        for i in range(3):
            sack(m, (m.random.uniform(-0.05, 0.05), y + 0.135, -long * 0.24 + i * long * 0.24), LINEN)
    elif good == "timber":
        for row, count in enumerate((4, 3, 2)):
            for i in range(count):
                log(m, ((i - (count - 1) / 2) * 0.125, y + 0.055 + row * 0.105, 0.02 * (-1) ** i), long * 1.15, 0.060)
    elif good == "stone":
        for i in range(9):
            size = m.random.uniform(0.13, 0.17)
            m.box((((i % 3) - 1) * wide * 0.30, y + 0.075 + (0.13 if i > 6 else 0), ((i // 3) - 1) * long * 0.30), (size, 0.135, size * 1.2), scaled(linear(0xB9AC91), m.random.uniform(0.85, 1.05)), STONE, spin(m.random.uniform(-0.2, 0.2), "Y"))


def sack(m, at, color=LINEN, size=1.0):
    x, y, z = at
    s = size
    m.loft([(y, 0.060 * s, 0.075 * s), (y + 0.018 * s, 0.092 * s, 0.108 * s), (y + 0.070 * s, 0.100 * s, 0.116 * s), (y + 0.120 * s, 0.070 * s, 0.082 * s), (y + 0.142 * s, 0.026 * s, 0.030 * s), (y + 0.172 * s, 0.045 * s, 0.050 * s)], color, STONE, 10, at=(x, z), fold=lambda a, t: 1 + 0.06 * math.sin(a * 5 + x * 40))
    m.loft([(y + 0.136 * s, 0.032 * s, 0.036 * s), (y + 0.150 * s, 0.032 * s, 0.036 * s)], HIDE, LEATHER, 7, at=(x, z))


def log(m, at, long, radius, bark=linear(0x5E4329)):
    x, y, z = at
    m.tube([(x, y, z - long / 2), (x, y, z + long / 2)], radius, bark, TIMBER, 8, caps=False)
    for end in (-1, 1):
        ring = [(x + math.cos(a) * radius * 0.98, y + math.sin(a) * radius * 0.98, z + end * long / 2) for a in (2 * math.pi * (i + 0.5) / 8 for i in range(8))]
        m.add(ring if end > 0 else ring[::-1], [tuple(range(8))], CUT, TIMBER)


def cart(faction, good):
    """Two-wheeled ox cart; the shafts reach forward to the yoke at z 1.45."""
    m = Sculpt(f"cart_{good}_{faction}")
    for name, x in (("WheelBL", -1), ("WheelBR", 1)):
        wheel(m, name, (x * 0.40, 0.30, 0.0), 0.30, 0.06, spokes=8)
    m.tube([(-0.44, 0.30, 0), (0.44, 0.30, 0)], 0.030, TARRED, TIMBER, 7, side=(0, 1, 0))
    for x in (-0.24, 0.24):
        beam(m, (x, 0.40, -0.62), (x, 0.40, 0.62), 0.032)
        m.tube([(x, 0.40, 0.56), (x * 0.9, 0.50, 1.0), (x * 0.75, 0.72, 1.42)], [0.030, 0.026, 0.022], OAK, TIMBER, 6)
    for i in range(6):
        m.box((0, 0.440, -0.52 + i * 0.208), (0.58, 0.024, 0.196), scaled(PINE, 0.86 + 0.2 * (i % 2)), TIMBER)
    for x in (-1, 1):
        for z in (-0.56, -0.19, 0.19, 0.56):
            beam(m, (x * 0.285, 0.42, z), (x * 0.330, 0.76, z), 0.016)
        for y in (0.56, 0.68):
            m.box((x * (0.285 + (y - 0.42) * 0.13), y, 0), (0.018, 0.070, 1.20), PINE if y < 0.6 else TEAM, TIMBER if y < 0.6 else CLOTH)
    m.box((0, 0.54, -0.60), (0.56, 0.18, 0.020), OAK, TIMBER)
    _heap(m, good, 0.452, 1.08, 0.56)
    return m


def ox(n=1):
    m = Sculpt(f"ox_{n}")
    joints = {"Neck": (0, 0.80, 0.42), "Head": (0, 0.90, 0.68), "Tail": (0, 0.86, -0.56), "UpperF": (0.15, 0.62, 0.32), "LowerF": (0.155, 0.30, 0.32), "UpperB": (0.15, 0.64, -0.40), "LowerB": (0.155, 0.31, -0.46)}
    mounts._joints(m, joints, "")
    body = linear((0x8C6A48, 0x5B4130, 0xC2B398)[n - 1])
    dark, pale, shade = scaled(body, 0.50), mixed(body, CREAM, 0.35), scaled(body, 0.78)
    m.part = "Body"
    m.tube(
        [(0, 0.760, -0.625), (0, 0.765, -0.590), (0, 0.750, -0.490), (0, 0.735, -0.330), (0, 0.705, -0.130), (0, 0.690, 0.070), (0, 0.710, 0.250), (0, 0.740, 0.390), (0, 0.765, 0.500), (0, 0.775, 0.560)],
        [(0.050, 0.060), (0.120, 0.135), (0.178, 0.196), (0.192, 0.212), (0.212, 0.236), (0.218, 0.250), (0.200, 0.246), (0.164, 0.214), (0.110, 0.150), (0.050, 0.070)],
        body, LEATHER, 16,
    )
    # The back runs along a ridge to the hump.
    m.tube([(0, 0.930, -0.500), (0, 0.944, -0.330), (0, 0.936, -0.100), (0, 0.942, 0.110), (0, 0.955, 0.260)], [(0.030, 0.018), (0.050, 0.020), (0.046, 0.018), (0.050, 0.022), (0.056, 0.030)], shade, LEATHER, 8)
    m.loft([(0.900, 0.115, 0.180, 0, 0, body), (0.985, 0.090, 0.142, -0.010, 0, body), (1.045, 0.058, 0.094, -0.022, 0, shade), (1.075, 0.020, 0.034, -0.030, 0, shade)], body, LEATHER, 12, at=(0, 0.295))
    m.part = "Neck"
    m.tube(
        [(0, 0.785, 0.395), (0, 0.800, 0.480), (0, 0.835, 0.580), (0, 0.880, 0.665), (0, 0.905, 0.730)],
        [(0.070, 0.105), (0.118, 0.172), (0.104, 0.148), (0.088, 0.112), (0.070, 0.082)], body, LEATHER, 13,
    )
    m.tube([(0, 0.610, 0.440), (0, 0.610, 0.540), (0, 0.680, 0.650), (0, 0.780, 0.735), (0, 0.840, 0.770)], [(0.012, 0.050), (0.018, 0.070), (0.018, 0.062), (0.016, 0.040), (0.010, 0.016)], shade, LEATHER, 8)
    m.box((0, 1.005, 0.540), (0.46, 0.056, 0.070), OAK, TIMBER)
    for x in (-1, 1):
        m.tube([(x * 0.135, 1.020, 0.540), (x * 0.140, 0.840, 0.545), (x * 0.075, 0.668, 0.560), (0, 0.640, 0.565)], 0.011, ROPE, CLOTH, 6)
        m.box((x * 0.150, 1.045, 0.540), (0.022, 0.050, 0.090), OAK, TIMBER)
    m.part = "Head"
    m.tube(
        [(0, 0.955, 0.665), (0, 0.965, 0.720), (0, 0.930, 0.800), (0, 0.868, 0.880), (0, 0.812, 0.945), (0, 0.776, 0.985), (0, 0.756, 1.008), (0, 0.750, 1.016)],
        [(0.055, 0.055), (0.092, 0.084), (0.090, 0.092), (0.066, 0.074), (0.057, 0.060), (0.064, 0.056), (0.050, 0.040), (0.026, 0.020)],
        [body, body, body, body, mixed(body, pale, 0.6), pale, scaled(pale, 0.45), scaled(pale, 0.35)], LEATHER, 12,
    )
    m.tube([(0, 0.862, 0.780), (0, 0.800, 0.870), (0, 0.752, 0.940), (0, 0.738, 0.970)], [(0.056, 0.040), (0.044, 0.032), (0.042, 0.022), (0.026, 0.012)], pale, LEATHER, 9)
    m.ball((0, 1.010, 0.715), (0.062, 0.026, 0.040), shade, LEATHER, 9, 4)
    for x in (-1, 1):
        horn = [(x * 0.060, 1.005, 0.715), (x * 0.130, 1.020, 0.712), (x * 0.200, 1.045, 0.722), (x * 0.240, 1.110, 0.740), (x * 0.232, 1.190, 0.748)]
        m.tube(horn, [0.030, 0.027, 0.021, 0.014, 0.003], [shade, CREAM, CREAM, mixed(CREAM, SOOT, 0.3), SOOT], STONE, 9)
        m.tube([(x * 0.080, 0.965, 0.705), (x * 0.135, 0.950, 0.690), (x * 0.200, 0.925, 0.682)], [(0.018, 0.012), (0.036, 0.010), (0.006, 0.004)], [body, body, dark], LEATHER, 8, side=(0, 1, 0))
        m.ball((x * 0.083, 0.925, 0.810), (0.012, 0.014, 0.018), SOOT, STONE, 7, 4)
        m.tube([(x * 0.078, 0.948, 0.790), (x * 0.093, 0.946, 0.815), (x * 0.078, 0.932, 0.838)], [0.009, 0.010, 0.006], body, LEATHER, 6)
        m.ball((x * 0.030, 0.775, 1.006), (0.010, 0.012, 0.010), SOOT, STONE, 6, 3)
    m.part = "Tail"
    m.tube([(0, 0.865, -0.590), (0, 0.780, -0.640), (0, 0.560, -0.650), (0, 0.440, -0.646), (0, 0.360, -0.640), (0, 0.300, -0.636)], [0.026, 0.019, 0.014, 0.018, 0.030, 0.006], [body, body, body, dark, dark, dark], LEATHER, 8)
    for side, x in (("L", -1), ("R", 1)):
        m.part = f"UpperF{side}"
        m.tube([(x * 0.105, 0.780, 0.300), (x * 0.146, 0.640, 0.315), (x * 0.152, 0.500, 0.322), (x * 0.155, 0.385, 0.320), (x * 0.155, 0.285, 0.320)], [(0.055, 0.105), (0.072, 0.118), (0.060, 0.082), (0.046, 0.054), (0.044, 0.048)], body, LEATHER, 12)
        m.part = f"UpperB{side}"
        m.tube([(x * 0.090, 0.820, -0.430), (x * 0.138, 0.700, -0.415), (x * 0.148, 0.560, -0.400), (x * 0.154, 0.420, -0.430), (x * 0.155, 0.290, -0.460)], [(0.060, 0.120), (0.080, 0.150), (0.074, 0.120), (0.048, 0.068), (0.040, 0.050)], body, LEATHER, 12)
        for end, y, z, foot in (("F", 0.30, 0.320, 0.332), ("B", 0.31, -0.460, -0.425)):
            m.part = f"Lower{end}{side}"
            m.tube(
                [(x * 0.155, y + 0.035, z), (x * 0.155, y - 0.005, z), (x * 0.155, y - 0.060, z + 0.002), (x * 0.155, 0.150, (z + foot) / 2), (x * 0.155, 0.085, foot), (x * 0.155, 0.045, foot + 0.008)],
                [0.040, 0.048, 0.037, 0.030, 0.038, 0.042], [body, mixed(body, dark, 0.3), body, mixed(body, dark, 0.6), dark, dark], LEATHER, 10,
            )
            for toe in (-1, 1):
                m.loft([(0.0, 0.026, 0.052), (0.052, 0.020, 0.036)], SOOT, STONE, 8, at=(x * 0.155 + toe * 0.024, foot + 0.022))
    return m


def packed_camel(load, n):
    m = Sculpt(f"camel_{load}")
    mounts.camel(m, load, coat=(0xB98D57, 0x9C7146, 0xD0AE7C)[n % 3])
    return m


# Goods rest on a shoulder at the origin, longest side fore and aft.


def _basket(m, heap, fruit):
    m.loft([(0.0, 0.080, 0.080), (0.10, 0.118, 0.118)], linear(0xA9834A), TIMBER, 12, caps=(True, False), fold=lambda a, t: 1 + 0.03 * math.cos(a * 12))
    m.loft([(0.092, 0.126, 0.126), (0.116, 0.126, 0.126)], linear(0x8A6633), TIMBER, 12)
    m.ball((0, 0.108, 0), (0.106, 0.062, 0.106), heap, STONE, 10, 4, low=0.0)
    fruit(m)


def _loaves(m):
    for i in range(9):
        a = i * 2.4
        r = 0.062 if i < 6 else 0.025
        m.ball((math.cos(a) * r, 0.150 + 0.030 * (i >= 6), math.sin(a) * r), (0.046, 0.030, 0.040), mixed(linear(0xC48C48), linear(0x8A5527), m.random.random()), STONE, 8, 4)


def _sheaves(m):
    for i in range(16):
        a = i * 2.4
        r = 0.018 * math.sqrt(i)
        base = Vector((math.cos(a) * r, 0.10, math.sin(a) * r))
        m.tube([base, base + Vector((math.cos(a) * r * 0.8, 0.14, math.sin(a) * r * 0.8)), base + Vector((math.cos(a) * r * 1.3, 0.19, math.sin(a) * r * 1.3))], [0.006, 0.014, 0.003], linear(0xD9AC4B), STONE, 4)


def load(good):
    m = Sculpt(f"load_{good}")
    if good == "grain":
        _basket(m, linear(0xC9983F), _sheaves)
    elif good == "bread":
        _basket(m, linear(0x8A5527), _loaves)
    elif good == "gold":
        _basket(m, linear(0x8A6A3A), lambda m: [m.ball((math.cos(i * 2.4) * 0.06 * (i % 3) / 2, 0.160 + 0.008 * (i % 2), math.sin(i * 2.4) * 0.06 * (i % 3) / 2), 0.028, linear(0xE3B23C), METAL, 6, 3) for i in range(12)])
    elif good in ("flour", "grain_sack"):
        tint = linear(0xE4DAC2) if good == "flour" else linear(0xB99A66)
        m.tube([(0, 0.085, -0.185), (0, 0.080, -0.160), (0, 0.075, -0.05), (0, 0.075, 0.07), (0, 0.082, 0.155), (0, 0.090, 0.185), (0, 0.095, 0.225)], [(0.030, 0.026), (0.090, 0.066), (0.112, 0.080), (0.108, 0.078), (0.066, 0.052), (0.026, 0.024), (0.052, 0.046)], tint, STONE, 11)
        m.tube([(0, 0.089, 0.177), (0, 0.091, 0.195)], 0.034, HIDE, LEATHER, 7)
    elif good == "timber":
        for x, y, r in ((-0.050, 0.045, 0.046), (0.048, 0.046, 0.043), (0.0, 0.122, 0.044)):
            log(m, (x, y, 0.01), 0.72, r)
        for z in (-0.18, 0.20):
            m.tube([(0, 0.075, z - 0.014), (0, 0.075, z + 0.014)], [(0.104, 0.096)] * 2, ROPE, CLOTH, 9)
    elif good == "stone":
        m.box((0, 0.075, 0), (0.17, 0.145, 0.25), linear(0xC2B598), STONE, taper=0.96)
        m.box((0.01, 0.185, -0.03), (0.13, 0.085, 0.15), linear(0xA99C80), STONE, spin(0.3, "Y"), taper=0.9)
    elif good == "iron":
        for i, (x, y) in enumerate(((-0.045, 0.026), (0.045, 0.026), (0.0, 0.074))):
            m.box((x, y, 0), (0.075, 0.046, 0.33), scaled(linear(0x7D8187), 0.9 + 0.1 * i), METAL, taper=0.82)
        for z in (-0.09, 0.09):
            m.tube([(0, 0.045, z - 0.012), (0, 0.045, z + 0.012)], [(0.098, 0.064)] * 2, HIDE, LEATHER, 8)
    elif good == "arms":
        for i in range(5):
            x, y = (i - 2) * 0.026, 0.035 + 0.018 * (i % 2)
            m.tube([(x, y, -0.50), (x * 0.8, y, 0.44)], 0.010, linear(0x8B6A41), TIMBER, 5)
            m.tube([(x * 0.8, y, 0.43), (x * 0.8, y, 0.48), (x * 0.8, y, 0.58)], [(0.010, 0.006), (0.024, 0.007), (0.002, 0.002)], STEEL, METAL, 5)
        for z in (-0.22, 0.18):
            m.tube([(0, 0.044, z - 0.016), (0, 0.044, z + 0.016)], [(0.074, 0.034)] * 2, HIDE, LEATHER, 8)
        m.tube([(0, 0.075, -0.07), (0, 0.092, -0.07), (0, 0.112, -0.07)], [0.125, 0.120, 0.035], TEAM, CLOTH, 13, side=(1, 0, 0))
        m.ball((0, 0.112, -0.07), (0.030, 0.022, 0.030), BRASS, METAL, 8, 3)
    elif good == "pitch":
        m.loft([(0.0, 0.050, 0.050), (0.06, 0.092, 0.092), (0.13, 0.086, 0.086), (0.175, 0.038, 0.038), (0.200, 0.046, 0.046)], linear(0x5B3322), STONE, 11)
        m.loft([(0.198, 0.040, 0.040), (0.206, 0.038, 0.038)], SOOT, STONE, 9)
        m.tube([(0.02, 0.196, 0.036), (0.025, 0.15, 0.070), (0.028, 0.09, 0.094)], [0.010, 0.009, 0.004], SOOT, STONE, 5)
    return m


def tool(name):
    """Held at the palm, haft along +y, edge forward."""
    m = Sculpt(f"tool_{name}")
    haft = {"axe": 0.30, "pick": 0.30, "sickle": 0.05, "hammer": 0.24, "hoe": 0.44, "ladle": 0.30}[name]
    m.tube([(0, -0.07 if name != "hoe" else -0.30, 0), (0, haft, 0)], [0.013, 0.012], PINE, TIMBER, 6)
    if name == "axe":
        m.slab([(0.0, -0.026), (0.095, -0.062), (0.112, 0.0), (0.095, 0.062), (0.0, 0.026)], 0.014, lambda a, b, d: (d, haft - 0.035 + b, a), STEEL, METAL)
        m.box((0, haft - 0.035, -0.008), (0.030, 0.052, 0.050), DARK_STEEL, METAL)
    elif name == "pick":
        m.tube([(0, haft - 0.055, 0.175), (0, haft - 0.010, 0.09), (0, haft, 0), (0, haft - 0.010, -0.09), (0, haft - 0.050, -0.165)], [0.003, 0.014, 0.022, 0.015, 0.006], DARK_STEEL, METAL, 6)
    elif name == "sickle":
        arc = [(0, 0.055 + 0.105 * (1 - math.cos(a)) , 0.105 * math.sin(a) * 1.05) for a in (math.radians(d) for d in range(0, 211, 30))]
        m.tube(arc, [(0.004, 0.010), (0.004, 0.015), (0.004, 0.018), (0.004, 0.018), (0.004, 0.016), (0.004, 0.012), (0.003, 0.007), (0.001, 0.002)], STEEL, METAL, 4)
    elif name == "hammer":
        m.box((0, haft - 0.012, 0.004), (0.052, 0.056, 0.125), DARK_STEEL, METAL)
    elif name == "hoe":
        m.box((0, haft - 0.030, 0.060), (0.105, 0.012, 0.120), DARK_STEEL, METAL, spin(0.55))
    elif name == "ladle":
        m.ball((0, haft + 0.01, 0.030), (0.036, 0.024, 0.036), IRON, METAL, 8, 4, high=0.3)
    return m


GOODS = ("grain", "grain_sack", "flour", "bread", "iron", "arms", "timber", "stone", "gold", "pitch")
TOOLS = ("axe", "pick", "sickle", "hammer", "hoe", "ladle")
WORKS = {}
for side in ("crusader", "ayyubid"):
    for build in (ram, mangonel, trebuchet, barge, skiff):
        WORKS[f"{build.__name__}_{side}"] = ("units", lambda b=build, s=side: b(s))
    for good in ("grain", "timber", "stone"):
        WORKS[f"cart_{good}_{side}"] = ("units", lambda s=side, g=good: cart(s, g))
for n, pack in enumerate(mounts.LOADS):
    WORKS[f"camel_{pack}"] = ("units", lambda n=n, p=pack: packed_camel(p, n))
for n in (1, 2, 3):
    WORKS[f"ox_{n}"] = ("units", lambda n=n: ox(n))
WORKS |= {f"load_{good}": ("props", lambda g=good: load(g)) for good in GOODS}
WORKS |= {f"tool_{name}": ("props", lambda t=name: tool(t)) for name in TOOLS}
