"""Buildings being raised and buildings that have burnt, made from the finished builders."""

import math

import scale
from kit import TIMBER, WOOD, Kit, linear, mixed, scaled

from fort.style import STYLES, edges
from town import civic, food, industry, war
from town import parts as p

from .common import FIELD, kit
from .great import crane, scaffold, yard

KINDS = ("house", "granary", "storehouse", "market", "mosque", "mill", "bakery", "blacksmith", "pitch_works", "barracks", "stable", "siege_workshop", "house_tall", "storehouse_large", "blacksmith_large", "barracks_large")
FINISHED = {**civic.BUILDERS, **food.BUILDERS, **industry.BUILDERS, **war.BUILDERS}


def _in_state(build, state, low):
    Kit.state = state
    try:
        return build(low)
    finally:
        Kit.state = None


def frame(build, low):
    """Walls up and roof timbers bare, with staging on the two sides the camera sees."""
    k = _in_state(build, "frame", low)
    top = min(1.5, max(v[2] for v in k.vertices) * 0.72)
    for a, b in (((-0.96, -0.96), (0.96, -0.96)), ((0.96, -0.96), (0.96, 0.96))):
        for i in range(4):
            x, y = a[0] + (b[0] - a[0]) * i / 3, a[1] + (b[1] - a[1]) * i / 3
            k.beam((x, y, 0), (x, y, top + 0.12), 0.036, scaled(TIMBER, 1.35))
        for z in (top * 0.48, top * 0.92):
            k.beam((*a, z), (*b, z), 0.030, scaled(TIMBER, 1.2))
            along = b[0] - a[0] > 0
            centre = ((a[0] + b[0]) / 2 + (0 if along else -0.07), (a[1] + b[1]) / 2 + (0.07 if along else 0), z + 0.026)
            k.block(centre, (1.70, 0.13, 0.024) if along else (0.13, 1.70, 0.024), color=scaled(TIMBER, 1.65), surface=WOOD, chamfer=0.003)
    for i in range(7):
        t = (i + 0.5) / 7
        k.beam((-0.62, -0.97 + 0.16 * t, top * t), (-0.42, -0.97 + 0.16 * t, top * t), 0.024, scaled(TIMBER, 1.5))
    for x in (-0.62, -0.42):
        k.beam((x, -0.98, 0), (x, -0.80, top), 0.028, scaled(TIMBER, 1.3))
    return k


def burnt(build, low):
    k = _in_state(build, "burnt", low)
    tops = [v for v in k.vertices if abs(v[0]) < 0.5 and abs(v[1]) < 0.5]
    height = max(v[2] for v in tops) * 0.6
    k.marks = {"Fire": [(-0.25, 0.1, height), (0.28, 0.25, height * 0.9)], "Smoke": [(-0.2, 0.2, height + 0.3), (0.3, 0.1, height + 0.2)]}
    k.rubble([(k.wreck.uniform(-0.9, 0.9), k.wreck.choice((-0.9, 0.88)), k.wreck.uniform(0.04, 0.09)) for _ in range(12)], color=0x3A332D)
    return k


def plot(size, low):
    """Pegged ground: footing trench, first courses, stone and timber waiting."""
    k = kit(f"plot_{size}", FIELD, low, 240 + size)
    half = size / 2 - 0.10
    earth = linear(0x7C6342)
    k.floor(-half, -half, half, half, 0.02, color=earth, tile=0.3)
    inner = half - 0.16
    for n, (a, b) in enumerate(edges(p.rect(-inner, -inner, inner, inner))):
        count = max(3, round(math.dist(a, b) / 0.24))
        for i in range(count):
            t = (i + 0.5) / count
            x, y = a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t
            wide = math.dist(a, b) / count - 0.012
            k.block((x, y, 0.07), (wide if a[1] == b[1] else 0.19, 0.19 if a[1] == b[1] else wide, 0.13), spread=0.09)
            if (i * 7 + n * 3) % 5 < 3 and size > 1:
                k.block((x, y, 0.19), (wide if a[1] == b[1] else 0.17, 0.17 if a[1] == b[1] else wide, 0.11), spread=0.09)
    for x, y in p.rect(-half, -half, half, half):
        k.beam((x, y, 0), (x, y, 0.42), 0.040, scaled(TIMBER, 1.4))
    for a, b in edges(p.rect(-half, -half, half, half)):
        k.beam((*a, 0.34), (*b, 0.34), 0.012, linear(0xD8C9A0))
    if size > 1:
        reach = inner * 0.45
        from town.civic import _stone_pile

        _stone_pile(k, -reach, 0.0)
        p.logs(k, reach * 0.9, -reach * 0.5, 0.6, 3, 0.042, axis="y")
        p.barrel(k, reach * 0.2, reach)
    if size > 2:
        crane(k, inner * 0.35, inner * 0.35, 1.5, 0.7, yaw=2.6)
        scaffold(k, -inner, -inner, -inner + 0.6, inner, 0.6)
    return k


BUILDERS = {}
for name in KINDS:
    for side in STYLES:
        build = FINISHED[f"{name}_{side}"]
        BUILDERS[f"{name}_frame_{side}"] = lambda low=False, build=build: frame(build, low)
        BUILDERS[f"{name}_burnt_{side}"] = lambda low=False, build=build: burnt(build, low)
for size in scale.PLOTS:
    BUILDERS[f"plot_{size}_neutral"] = lambda low=False, size=size: plot(size, low)
