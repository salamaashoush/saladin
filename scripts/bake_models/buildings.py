"""Building builders, one per (kind, faction). Same world-scale footprints as
render/models/buildings.rs (1 tile = 1 unit; Blender Z-up, front authored at
-Y -> game +Z after export).

Faction variants share footprints while differing in massing, roofs and materials.
"""

import math

from common import (
    PLASTER,
    SLIT_DARK,
    STONE,
    STONE_DARK,
    TEAM_CLOTH,
    THATCH,
    TIMBER,
    TIMBER_DARK,
    Builder,
    launch_sites,
)

AY = "ayyubid"
CR = "crusader"

# per-faction masonry palettes
WALL_A = 0xC4AD80  # warm sandstone
WALL_A_DK = 0xA08A60
WALL_C = 0x968F84  # cool field stone
WALL_C_DK = 0x756E63
ROOF_C = 0x5A4A38  # crusader timber/slate roof
DOME_A = 0xD8C590


def _stone(f):
    return (WALL_A, WALL_A_DK) if f == AY else (WALL_C, WALL_C_DK)


def _finial(b, f, x, y, z):
    """Crescent on a short post (Ayyubid) / cross (Crusader)."""
    if f == AY:
        b.cyl(0xD6B24A, 0.02, 0.18, (x, y, z + 0.09), seg=5, bevel=0.0)
        b.torus(0xD6B24A, 0.07, 0.018, (x, y, z + 0.26), seg=10, rot=(math.pi / 2, 0, 0))
    else:
        b.box(0xD6B24A, (0.04, 0.04, 0.3), (x, y, z + 0.15), bevel=0.0)
        b.box(0xD6B24A, (0.16, 0.04, 0.04), (x, y, z + 0.22), bevel=0.0)


def keep(f):
    from fortifications import keep as fortress_keep
    return fortress_keep(f)


def house(f):
    from civic import house as civic_house
    return civic_house(f)


def granary(f):
    from civic import granary as civic_granary
    return civic_granary(f)


def barracks(f):
    b = Builder(f"barracks_{f}")
    if f == CR:
        wall = 0xB89A6A
        b.box(wall, (2.0, 2.0, 1.2), (0, 0, 0.6), bevel=0.03)
        for sx in (-1, 1):
            for sy in (-1, 1):
                b.box(TIMBER_DARK, (0.16, 0.16, 1.25), (sx * 0.94, sy * 0.94, 0.62), bevel=0.0)
        for sy in (-1, 1):
            b.box(TIMBER_DARK, (2.0, 0.1, 0.12), (0, sy * 0.97, 0.78), bevel=0.0)
            for sx in (-1, 1):
                b.box(TIMBER_DARK, (0.8, 0.08, 0.1), (sx * 0.45, sy * 0.99, 0.45), rot=(0, sx * 0.5, 0), bevel=0.0)
        b.prism(THATCH, 2.3, 2.4, 0.78, (0, 0, 1.18), bevel=0.04)
        b.box(TIMBER_DARK, (2.36, 0.2, 0.14), (0, 0, 1.98), bevel=0.0)
        b.arch_door(0, -1.0, 0.0, w=0.6, h=0.85, yaw=0.0, frame=TIMBER_DARK, depth=0.14)
        b.box(TIMBER_DARK, (0.7, 0.08, 0.5), (0.65, -1.04, 0.55), bevel=0.0)
        for i, x in enumerate((0.5, 0.66, 0.82)):
            b.cyl(TIMBER, 0.022, 0.95, (x, -1.08, 0.48), seg=5, rot=(0.12, (i - 1) * 0.15, 0), bevel=0.0)
        b.cyl(0x8A4A2A, 0.16, 0.05, (-0.6, -1.02, 0.7), seg=10, rot=(math.pi / 2, 0, 0), bevel=0.0)
        b.pennant(0, 0, 2.0, h=0.85)
    else:
        # plastered drill hall: flat roof, corner dome, shaded awning
        stone, stone_dk = _stone(AY)
        b.box(stone, (2.0, 2.0, 1.15), (0, 0, 0.575), bevel=0.03)
        b.box(stone_dk, (2.08, 2.08, 0.12), (0, 0, 1.2), bevel=0.02)
        for w, d, x, y in ((2.08, 0.1, 0, 1.0), (2.08, 0.1, 0, -1.0), (0.1, 2.08, 1.0, 0), (0.1, 2.08, -1.0, 0)):
            b.box(stone_dk, (w, d, 0.18), (x, y, 1.35), bevel=0.0)
        b.sphere(DOME_A, 0.42, (0.6, 0.6, 1.26), seg=32, hemi=True)
        _finial(b, AY, 0.6, 0.6, 1.66)
        # striped awning over the door on timber poles
        b.box(TEAM_CLOTH, (1.0, 0.55, 0.05), (-0.3, -1.18, 0.95), rot=(0.18, 0, 0), bevel=0.0)
        for sx in (-0.75, 0.15):
            b.cyl(TIMBER_DARK, 0.035, 0.9, (sx, -1.4, 0.45), seg=5, bevel=0.0)
        b.arch_door(-0.3, -1.0, 0.0, w=0.6, h=0.8, yaw=0.0, frame=stone_dk, depth=0.14)
        # weapon rack + shields on the wall
        b.box(TIMBER_DARK, (0.6, 0.08, 0.5), (0.7, -1.04, 0.5), bevel=0.0)
        for i, x in enumerate((0.55, 0.7, 0.85)):
            b.cyl(TIMBER, 0.022, 0.9, (x, -1.08, 0.45), seg=5, rot=(0.12, (i - 1) * 0.15, 0), bevel=0.0)
        b.cyl(0xD6B24A, 0.15, 0.04, (-0.85, -1.02, 0.75), seg=10, rot=(math.pi / 2, 0, 0), bevel=0.0)
    return b.join(subdivide=1)


def tower(f):
    from fortifications import tower as fortress_tower
    return fortress_tower(f)


def watchtower(f):
    from fortifications import tower as fortress_tower
    return fortress_tower(f,True)


def wall(f):
    from fortifications import wall as fortress_wall
    return fortress_wall(f)


def wall_arm(f):
    from fortifications import wall_arm as fortress_wall_arm
    return fortress_wall_arm(f)


def gatehouse(f):
    from fortifications import gatehouse as fortress_gatehouse
    return fortress_gatehouse(f)


def stable(f):
    b = Builder(f"stable_{f}")
    wall = 0x9A7A4A if f == CR else WALL_A
    roof = 0x6B4A2B if f == CR else WALL_A_DK
    b.box(wall, (2.0, 0.18, 0.95), (0, 0.78, 0.55), bevel=0.02)
    for x in (-1.0, 0.0, 1.0):
        b.box(wall, (0.16, 1.4, 0.85), (x, 0.1, 0.5), bevel=0.02)
    b.box(roof, (2.2, 1.9, 0.12), (0, 0.05, 1.22), rot=(-0.22, 0, 0), bevel=0.03)
    b.box(TIMBER_DARK, (2.24, 0.14, 0.12), (0, 0.95, 1.42), bevel=0.0)
    b.box(0xC9A64A, (0.55, 0.4, 0.36), (-0.7, -0.62, 0.18), bevel=0.03)
    b.cone(0xC9A64A, 0.32, 0.34, (0.85, -0.55, 0.17), seg=7)
    b.box(TIMBER_DARK, (0.6, 0.24, 0.18), (0.0, -0.55, 0.09), bevel=0.0)
    b.box(0x5B4632, (0.3, 0.72, 0.34), (0.5, 0.1, 0.62), bevel=0.04)
    b.box(0x5B4632, (0.16, 0.18, 0.32), (0.5, -0.3, 0.85), rot=(0.35, 0, 0), bevel=0.02)
    b.box(0x5B4632, (0.15, 0.3, 0.16), (0.5, -0.46, 1.0), bevel=0.02)
    for z in (0.32, 0.52):
        b.box(TIMBER_DARK, (1.9, 0.06, 0.06), (0, -0.9, z), bevel=0.0)
    for x in (-0.92, 0.0, 0.92):
        b.box(TIMBER_DARK, (0.08, 0.08, 0.6), (x, -0.9, 0.3), bevel=0.0)
    b.pennant(0.92, 0.7, 1.5, h=0.7)
    return b.join(subdivide=1)


def blacksmith(f):
    b = Builder(f"blacksmith_{f}")
    stone, stone_dk = _stone(f)
    b.box(stone, (1.9, 1.9, 1.05), (0, 0, 0.525), bevel=0.03)
    for sx in (-1, 1):
        for sy in (-1, 1):
            b.box(stone_dk, (0.2, 0.2, 1.08), (sx * 0.85, sy * 0.85, 0.54), bevel=0.0)
    if f == AY:
        b.box(stone_dk, (2.0, 2.0, 0.12), (0, 0, 1.14), bevel=0.02)
        b.sphere(DOME_A, 0.5, (-0.4, 0.3, 1.18), seg=40, hemi=True)
    else:
        b.prism(0x3A3A3A, 2.1, 2.1, 0.62, (0, 0, 1.04), bevel=0.03)
    b.box(stone_dk, (0.4, 0.4, 1.3), (0.62, 0.55, 1.6), bevel=0.02)
    b.box(stone_dk, (0.52, 0.52, 0.14), (0.62, 0.55, 2.3), bevel=0.0)
    b.box(0xD9531E, (0.26, 0.26, 0.1), (0.62, 0.55, 2.38), bevel=0.0)
    b.box(0xD9531E, (0.5, 0.2, 0.42), (-0.3, -0.97, 0.42), bevel=0.0)
    b.cyl(TIMBER_DARK, 0.17, 0.34, (0.55, -0.9, 0.17), seg=8, r_top=0.15, bevel=0.0)
    b.box(0x3C3C40, (0.34, 0.18, 0.13), (0.55, -0.9, 0.4), bevel=0.02)
    b.cone(0x3C3C40, 0.07, 0.2, (0.78, -0.9, 0.42), seg=5, rot=(0, math.pi / 2, 0))
    b.cyl(0x4A4A50, 0.16, 0.3, (0.1, -0.95, 0.15), seg=9, bevel=0.0)
    b.pennant(-0.78, 0.55, 1.45, h=0.7)
    return b.join(subdivide=1)


def market(f):
    from civic import market as civic_market
    return civic_market(f)


def fishing_hut(f):
    b = Builder(f"fishing_hut_{f}")
    wood = 0x9A7A52 if f == CR else 0xAE8C5E
    roof = 0x6A4A2A if f == CR else WALL_A_DK
    for sx in (-0.32, 0.32):
        for sy in (-0.32, 0.32):
            b.cyl(TIMBER_DARK, 0.055, 0.6, (sx, sy, 0.3), seg=6, bevel=0.0)
    b.box(wood, (1.05, 1.05, 0.08), (0, 0, 0.62), bevel=0.02)
    b.box(wood, (0.85, 0.85, 0.55), (0, 0.05, 0.95), bevel=0.03)
    b.box(roof, (1.05, 1.1, 0.1), (0, 0.05, 1.3), rot=(0.26, 0, 0), bevel=0.03)
    b.box(wood, (0.5, 1.1, 0.07), (0, -0.95, 0.52), bevel=0.02)
    for dy in (-0.7, -1.25):
        b.cyl(TIMBER_DARK, 0.045, 0.52, (0.18, dy, 0.26), seg=6, bevel=0.0)
    b.cyl(wood, 0.035, 1.1, (0.72, 0.1, 0.95), seg=6, bevel=0.0)
    b.box(0xB8B8A0, (0.02, 0.6, 0.55), (0.78, -0.1, 0.85), rot=(0, 0, -0.4), bevel=0.0)
    b.box(TIMBER_DARK, (0.04, 0.5, 0.04), (-0.5, -0.3, 1.3), rot=(0, 0, 0.3), bevel=0.0)
    for i in range(3):
        b.box(0xA8B8C0, (0.05, 0.08, 0.16), (-0.5, -0.42 + i * 0.16, 1.18), bevel=0.0)
    b.sphere(0x6A4A2A, 0.08, (-0.3, 0.3, 0.72), seg=8)
    b.cyl(0xC9A64A, 0.12, 0.16, (0.25, 0.35, 0.74), seg=8, r_top=0.15, bevel=0.0)
    b.pennant(-0.45, 0.35, 1.4, h=0.65)
    return b.join(subdivide=1)


def siege_workshop(f):
    b = Builder(f"siege_workshop_{f}")
    wood = 0x7A5A32
    wood_light = 0xA07C46
    for sx in (-0.92, 0.92):
        for sy in (-0.7, 0.7):
            b.box(wood, (0.16, 0.16, 1.3), (sx, sy, 0.65), bevel=0.0)
    b.box(wood, (2.0, 0.16, 1.1), (0, 0.78, 0.6), bevel=0.02)
    b.box(wood_light, (2.0, 0.1, 0.1), (0, 0.72, 0.9), rot=(0, 0.18, 0), bevel=0.0)
    roof = TIMBER_DARK if f == CR else WALL_A_DK
    b.prism(roof, 2.2, 1.9, 0.55, (0, 0.05, 1.32), bevel=0.03)
    for i in range(3):
        b.cyl(wood_light, 0.07, 1.0, (-0.7, -0.35 + (i % 2) * 0.07, 0.12 + i * 0.14), seg=7, rot=(0, math.pi / 2, 0), bevel=0.0)
    b.box(wood_light, (0.08, 0.5, 0.08), (0.1, -0.2, 0.3), rot=(0.5, 0, 0), bevel=0.0)
    b.box(wood, (0.9, 0.5, 0.16), (0.15, -0.78, 0.34), bevel=0.02)
    for wy in (-0.55, -1.0):
        b.cyl(0x8A8A8A, 0.22, 0.1, (0.15, wy, 0.22), seg=10, rot=(0, math.pi / 2, 0), bevel=0.0)
    b.box(wood_light, (0.08, 0.08, 0.8), (0.15, -0.78, 0.72), rot=(-0.7, 0, 0), bevel=0.0)
    b.box(0x8A8A8A, (0.16, 0.16, 0.1), (0.15, -0.45, 1.0), bevel=0.0)
    b.pennant(-0.92, 0.7, 1.6, h=0.7)
    return b.join(subdivide=1)


def farm(f):
    from civic import farm as civic_farm
    return civic_farm(f)


def storehouse(f):
    from civic import storehouse as civic_storehouse
    return civic_storehouse(f)


def mosque(f):
    b = Builder(f"mosque_{f}")
    stone, dark = _stone(f)
    b.masonry(dark, (2, 1.95, 0.16), (0, 0, 0.08), course=0.16)
    b.masonry(stone, (1.65, 1.55, 1.05), (-0.08, 0.08, 0.685), course=0.21)
    b.arch_door(-0.08, -0.76, 0.16, w=0.52, h=0.82, frame=dark)
    if f == AY:
        b.box(dark, (1.82, 1.7, 0.12), (-0.08, 0.08, 1.25), bevel=0.012)
        b.sphere(DOME_A, 0.59, (-0.08, 0.08, 1.31), seg=48, hemi=True, scale=(1, 1, 0.8))
        b.masonry(stone, (0.32, 0.32, 1.65), (0.78, 0.72, 0.985), course=0.22)
        b.box(dark, (0.48, 0.48, 0.08), (0.78, 0.72, 1.82), bevel=0.01)
        b.sphere(DOME_A, 0.21, (0.78, 0.72, 1.87), seg=24, hemi=True)
    else:
        b.tiled_roof(ROOF_C, 1.88, 1.82, 0.52, (-0.08, 0.08, 1.22))
        b.masonry(stone, (0.4, 0.42, 1.6), (0.65, 0.6, 0.96), course=0.22)
        b.arch_door(0.65, 0.37, 1.27, w=0.2, h=0.37, frame=dark, depth=0.06)
        b.prism(ROOF_C, 0.55, 0.55, 0.24, (0.65, 0.6, 1.77), bevel=0.01)
        _finial(b, CR, 0.65, 0.6, 2.01)
    b.pennant(-0.78, -0.65, 1.18, h=0.48)
    return b.join(subdivide=0)


def harbour(f):
    b = Builder(f"harbour_{f}")
    stone, dark = _stone(f)
    b.masonry(dark, (2.0, 1.8, 0.3), (0, 0.05, 0.15), course=0.15)
    for i in range(13):
        b.box(TIMBER if i % 3 else TIMBER_DARK, (1.94, 0.13, 0.065), (0, -0.76 + i * 0.13, 0.34), bevel=0.004)
    for x in (-0.85, 0.85):
        for y in (-0.7, 0.75):
            b.cyl(TIMBER_DARK, 0.065, 0.67, (x, y, 0.335), seg=8, bevel=0.01)
            b.torus(0xA28B60, 0.07, 0.018, (x, y, 0.53), seg=10)
    b.masonry(stone, (0.85, 0.8, 0.73), (-0.38, 0.42, 0.72), course=0.18)
    b.tiled_roof(ROOF_C if f == CR else 0xA57855, 1.02, 1.0, 0.3, (-0.38, 0.42, 1.1))
    b.arch_door(-0.38, -0.02, 0.37, w=0.38, h=0.6, frame=dark, depth=0.1)
    b.beam(TIMBER_DARK, (0.52, 0.48, 0.37), (0.52, 0.48, 1.48), 0.09)
    b.beam(TIMBER_DARK, (0.52, 0.48, 1.38), (0.52, -0.72, 1.38), 0.08)
    b.beam(TIMBER, (0.52, 0.48, 0.8), (0.52, -0.35, 1.36), 0.055)
    b.beam(0x9C8B69, (0.52, -0.63, 1.38), (0.52, -0.63, 0.66), 0.012)
    b.box(TIMBER, (0.3, 0.3, 0.28), (0.52, -0.63, 0.52), bevel=0.008)
    b.pennant(-0.7, 0.65, 1.28, h=0.5)
    return b.join(subdivide=0)


def scaffold():
    b = Builder("scaffold")
    for x in (-0.5, 0.5):
        for y in (-0.5, 0.5):
            b.beam(TIMBER_DARK, (x, y, 0), (x, y, 1), 0.035)
        for z in (0.38, 0.8):
            b.beam(TIMBER, (x, -0.53, z), (x, 0.53, z), 0.035)
        b.beam(TIMBER, (x, -0.5, 0.08), (x, 0.5, 0.78), 0.025)
    for y in (-0.5, 0.5):
        for z in (0.38, 0.8):
            b.box(TIMBER, (1.1, 0.13, 0.025), (0, y, z), bevel=0)
    for x in (-0.12, 0.12):
        b.beam(TIMBER_DARK, (x, -0.66, 0), (x, -0.51, 0.85), 0.025)
    for i in range(7):
        b.beam(TIMBER, (-0.13, -0.66 + i * 0.022, i * 0.12), (0.13, -0.66 + i * 0.022, i * 0.12), 0.02)
    return b.join(subdivide=0)


def _variants(fn):
    return {f"{fn.__name__}_{f}": (lambda f=f, fn=fn: fn(f)) for f in (AY, CR)}


BUILDERS = {"scaffold": scaffold}
for _fn in (keep, barracks, tower, wall, wall_arm, gatehouse, house, stable, blacksmith, market, granary, fishing_hut, siege_workshop, watchtower, farm, storehouse, mosque, harbour):
    BUILDERS.update(_variants(_fn))
