"""What people make of the land: hedges, dry-stone walls and terraces.

Straight pieces run along x and are `LENGTH` long, so they chain end to end.
"""

import math

from kit import linear, mixed, scaled
from sculpt import CLOTH, STONE, TIMBER, Sculpt

from .rocks import PALE, SOIL, WARM, block
from .trees import crown

LENGTH = 1.5


def hedge(n, low):
    """1 clipped thorn, 2 overgrown, 3 prickly pear."""
    s = Sculpt("hedge", n)
    detail = 1 if low else 0
    if n == 3:
        green, light = linear(0x56743A), linear(0x9BB35C)
        for i in range(9 if low else 18):
            x = -LENGTH / 2 + LENGTH * (i + 0.5) / (9 if low else 18)
            z, y, a = s.random.uniform(-0.09, 0.09), 0.10, s.random.uniform(0, math.pi)
            for storey in range(3):
                size = 0.125 - storey * 0.022
                x += s.random.uniform(-0.05, 0.05)
                pad = [(math.cos(t) * size * 0.80, math.sin(t) * size) for t in (math.tau * k / 8 for k in range(8))]
                c, sn = math.cos(a), math.sin(a)
                tint = scaled(mixed(green, light, storey / 2), s.random.uniform(0.88, 1.1))
                s.slab(pad, 0.045, lambda u, v, d, x=x, y=y, z=z, c=c, sn=sn: (x + u * c - d * sn, y + v, z - u * sn - d * c), tint, 7, dome=0.012)
                if storey == 2 and not low:
                    s.ball((x, y + size, z), (0.026, 0.036, 0.026), linear(0xC2452F), CLOTH, seg=5, rings=3)
                y, a = y + size * 1.55, a + s.random.uniform(0.5, 1.2)
        return s
    count = 6
    lumps = []
    for i in range(count):
        x = -LENGTH / 2 + LENGTH * (i + 0.5) / count
        high = 0.24 if n == 1 else s.random.uniform(0.22, 0.36)
        lumps.append(((x, high * 0.86, s.random.uniform(-0.03, 0.03)), (0.19, high, 0.17 if n == 1 else 0.20)))
    crown(s, lumps, linear(0x34471F), linear(0x82983E if n == 1 else 0x91A348), detail, leaves=30, leaf=0.10, hang=0.5)
    return s


def _courses(s, x0, x1, z, rows, thick, low, gap=None, batter=0.0):
    for row in range(rows):
        high = 0.115
        x = x0 - (0.0 if row % 2 else 0.06)
        while x < x1 - 0.03:
            wide = s.random.uniform(0.13, 0.24) * (1.5 if low else 1.0)
            wide = min(wide, x1 - x + 0.02)
            if not gap or row < gap(x + wide / 2):
                tint = scaled(mixed(PALE, WARM, s.random.random() * 0.8), s.random.uniform(0.82, 1.1))
                block(s, (x + wide / 2, (row + 0.45) * high, z - batter * row), (wide * 1.02, high * 1.12, thick * s.random.uniform(0.92, 1.1)), turn=s.random.uniform(-0.08, 0.08), cuts=2, rough=0.10, bevel=0.09 if row == rows - 1 and not low else 0, tint=tint, moss=0.35 if row == rows - 1 else 0)
            x += wide


def drywall(n, low):
    """1 and 2 whole, 3 with a tumbled gap."""
    s = Sculpt("drywall", n)
    gap = (lambda x: 4 if abs(x) > 0.45 else (2 if abs(x) > 0.25 else 1)) if n == 3 else None
    _courses(s, -LENGTH / 2, LENGTH / 2, 0, 4, 0.20, low, gap)
    if n == 3:
        for i in range(4 if low else 9):
            size = s.random.uniform(0.09, 0.17)
            block(s, (s.random.uniform(-0.30, 0.30), size * 0.25, s.random.choice((-1, 1)) * s.random.uniform(0.12, 0.30)), (size * 1.3, size * 0.7, size), turn=s.random.uniform(0, 3), cuts=3, bevel=0 if low else 0.08)
    elif not low:
        # Copes set on edge keep the rain out.
        for i in range(12):
            block(s, (-0.69 + i * 0.1255, 0.50, 0), (0.095, 0.13, 0.21), turn=s.random.uniform(-0.1, 0.1), tilt=(0, 0.25), cuts=2, bevel=0.09, tint=scaled(PALE, s.random.uniform(0.85, 1.1)))
    return s


def terrace(n, low):
    """Retaining wall that faces +z with level soil behind it. 3 has steps through it."""
    s = Sculpt("terrace", n)
    rows = 5 if n != 2 else 7
    top = rows * 0.115
    gap = (lambda x: rows if abs(x) > 0.17 else 0) if n == 3 else None
    _courses(s, -LENGTH / 2, LENGTH / 2, 0.40, rows, 0.17, low, gap, batter=0.012)
    s.box((0, top / 2 - 0.13, -0.08), (LENGTH, top + 0.22, 0.86), SOIL, STONE)
    for i in range(3):
        s.box((0, top - 0.008, -0.38 + i * 0.24), (LENGTH, 0.035, 0.10), scaled(SOIL, 0.82), STONE, taper=0.9)
    if n == 3:
        for i in range(5):
            block(s, (0, (i + 0.5) * 0.115, 0.66 - i * 0.075), (0.34, 0.12, 0.20 + i * 0.02), cuts=1, rough=0.05, bevel=0 if low else 0.09, tint=PALE)
    return s


def terrace_corner(low):
    """Outer corner for two terraces that meet: faces +z and +x."""
    s = Sculpt("terrace_corner", 1)
    for row in range(5):
        for i in range(2):
            wide = 0.24 if (row + i) % 2 else 0.18
            block(s, (0.40 - 0.012 * row - (0.0 if i == 0 else 0.17), (row + 0.45) * 0.115, 0.40 - 0.012 * row - (0.17 if i == 0 else 0.0)), (wide, 0.13, wide), cuts=2, rough=0.08, bevel=0 if low else 0.09, tint=mixed(PALE, WARM, s.random.random() * 0.6))
    return s


def fence(n, low):
    """Woven hurdle for sheep and gardens."""
    s = Sculpt("fence", n)
    wood = linear(0x8A6A44)
    for i in range(7):
        x = -LENGTH / 2 + LENGTH * i / 6
        s.tube([(x, -0.05, 0), (x + s.random.uniform(-0.015, 0.015), 0.44, 0)], 0.018, scaled(wood, 0.8), TIMBER, seg=4 if low else 5)
    for row in range(3 if low else 6):
        y = 0.07 + row * (0.115 if low else 0.058)
        path = [(-LENGTH / 2 + LENGTH * k / 12, y, (0.022 if (k // 2 + row) % 2 else -0.022) * (0 if k % 2 else 1)) for k in range(13)]
        s.tube(path, 0.026 if low else 0.020, scaled(wood, s.random.uniform(0.9, 1.35)), TIMBER, seg=4, caps=False)
    return s


def _pair(build, n):
    return lambda detail: build(n, detail > 0)


FIELD = {}
for build, count in ((hedge, 3), (drywall, 3), (terrace, 3), (fence, 1)):
    for n in range(1, count + 1):
        FIELD[f"{build.__name__}_{n}"] = (_pair(build, n), 2)
FIELD["terrace_corner_1"] = (lambda detail: terrace_corner(detail > 0), 2)
