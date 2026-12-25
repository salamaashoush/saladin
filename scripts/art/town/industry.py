"""Smithy and pitch works."""

import math

from kit import IRON, METAL, TIMBER, WOOD, Kit, linear, scaled

from fort.style import STYLES, cross, roundel

from . import parts as p
from .food import DARK_TILE, REED, handcart


def _posts(kit, points, z):
    for x, y in points:
        kit.beam((x, y, 0), (x, y, z), 0.075, scaled(TIMBER, 0.95))


def _anvil(kit, x, y):
    p.lathe(kit, x, y, 0, [(0.085, 0), (0.08, 0.13)], scaled(TIMBER, 1.3), WOOD, sides=7)
    kit.block((x, y, 0.16), (0.07, 0.09, 0.06), color=IRON, surface=METAL)
    kit.block((x, y, 0.205), (0.21, 0.08, 0.05), color=scaled(IRON, 1.4), surface=METAL, taper=0.004)


def blacksmith(faction, low, large=False):
    """Open forge: hearth under a hood, anvil in front, coal and iron to hand. The large one has an armoury over the shop and a second flue."""
    kit = Kit(f"blacksmith_{'large_' if large else ''}{faction}", STYLES[faction], low, seed=91)
    head = 1.42 if large else 0.88
    crusader = faction == "crusader"
    finish = "stone" if crusader else "plaster"
    walls = p.shell(kit, -0.84, -0.02, -0.02, 0.80, 0, head, finish)
    p.back_windows(kit, walls, 0.42, shutters=False)
    if large:
        kit.string_course(walls[0], 0.90, reach=0.03, height=0.04)
        kit.string_course(walls[1], 0.90, reach=0.03, height=0.04)
        for u in (0.22, 0.60):
            p.window(kit, walls[0], u, 1.10, shutters=crusader)
        p.window(kit, walls[1], 0.41, 1.12, shutters=crusader)
        p.chimney(kit, 0.72, 0.66, 0.80, 1.74, 0.20)
        for u, z in ((0.20, 0.56), (0.62, 0.56)):
            p.shield(kit, walls[1], u, z, 0.15, crusader)
    if crusader:
        p.gable(kit, -0.84, -0.02, -0.02, 0.80, head, 0.46, axis="x", color=DARK_TILE)
        p.window(kit, walls[0], 0.62, 0.40)
    else:
        p.flat_roof(kit, -0.84, -0.02, -0.02, 0.80, head)
        p.window(kit, walls[0], 0.62, 0.40, shutters=False)
        kit.dome(-0.43, 0.39, 0.24, head + 0.02, 0xD9C8A2, ribs=8)
    p.door(kit, walls[0], 0.26, 0.26, 0.50, pointed=not crusader, dark=kit.style["dark"])
    p.shell(kit, 0.0, 0.70, 0.84, 0.80, 0, 0.80, finish)
    _posts(kit, ((0.82, -0.12), (0.06, -0.12)), 0.70)
    kit.beam((0.02, -0.12, 0.70), (0.86, -0.12, 0.70), 0.06)
    if crusader:
        kit.tiles((-0.02, -0.24, 0.66), (0.92, -0.24, 0.66), (-0.02, 0.84, 1.02), (0.92, 0.84, 1.02), DARK_TILE)
    else:
        for i in range(6):
            x = 0.02 + i * 0.165
            kit.beam((x, -0.30, 0.655), (x, 0.80, 0.825), 0.04, scaled(TIMBER, 1.2))
        kit.tiles((-0.02, -0.26, 0.68), (0.92, -0.26, 0.68), (-0.02, 0.84, 0.86), (0.92, 0.84, 0.86), REED, row=0.16, tile=0.05)
    kit.block((0.46, 0.50, 0.17), (0.52, 0.34, 0.34))
    kit.block((0.46, 0.46, 0.355), (0.36, 0.24, 0.04), color=p.GLOW)
    kit.marks["Fire"] = [(0.46, 0.46, 0.40)]
    p.chimney(kit, 0.42 if large else 0.46, 0.66, 0.80, 1.74 if large else 1.42, 0.24)
    _anvil(kit, 0.40, -0.34)
    p.barrel(kit, 0.80, -0.32, r=0.095, h=0.20)
    kit.disc(0.80, -0.32, 0.07, 0.202, color=linear(0x35505A), segments=8)
    p.lathe(kit, -0.62, -0.42, 0, [(0.22, 0), (0.17, 0.09), (0.07, 0.17), (0.02, 0.19)], scaled(linear(0x2B2725), 1.0), sides=9, smooth=False)
    p.logs(kit, -0.30, -0.70, 0.46, 2, 0.045, axis="x")
    for i in range(5):
        kit.block((0.10 + i * 0.075, -0.72, 0.025), (0.05, 0.24, 0.045), color=scaled(linear(0x74706C), 0.9 + 0.05 * i), surface=METAL)
    p.weapon_rack(kit, -0.46, -0.16, 0.42, 5, 0.52)
    front = walls[0]
    p.shield(kit, front, 0.44, 0.70, 0.17, crusader)
    kit.cloth((0.44, -0.155, 0.70), (1, 0, 0), (0, -1, 0), 0.24, 0.30, cross if crusader else roundel, swallow=not crusader)
    return kit


PITCH = linear(0x17130F)


def _cauldron(kit, x, y):
    p.fire(kit, x, y, r=0.13)
    p.lathe(kit, x, y, 0.13, [(0.08, 0), (0.15, 0.06), (0.155, 0.14), (0.17, 0.16), (0.14, 0.16), (0.13, 0.13)], [scaled(IRON, k) for k in (0.7, 0.9, 1, 1.3, 1.0, 1.0)][:5] + [PITCH], METAL, sides=10)
    for a in (0.5, 2.6, 4.7):
        c, s = math.cos(a), math.sin(a)
        kit.beam((x + c * 0.24, y + s * 0.24, 0), (x + c * 0.02, y + s * 0.02, 0.60), 0.028)


def pitch_works(faction, low):
    """Seep pool, two boiling cauldrons and a barrel shed."""
    kit = Kit(f"pitch_works_{faction}", STYLES[faction], low, seed=92)
    crusader = faction == "crusader"
    walls = p.shell(kit, -0.84, 0.30, 0.10, 0.84, 0, 0.66, "stone" if crusader else "plaster")
    if crusader:
        kit.tiles((-0.92, 0.18, 0.60), (0.18, 0.18, 0.60), (-0.92, 0.90, 0.94), (0.18, 0.90, 0.94), 0x6F5B44)
        for x, turn in ((-0.84, 1), (0.10, 0)):
            points = [(x, 0.30, 0.66), (x, 0.84, 0.66), (x, 0.84, 0.91)]
            kit.add(points, [(0, 1, 2) if turn == 0 else (2, 1, 0)], scaled(kit.stone, 0.95))
        kit.add([(0.10, 0.84, 0.66), (-0.84, 0.84, 0.66), (-0.84, 0.84, 0.91), (0.10, 0.84, 0.91)], [(0, 1, 2, 3)], scaled(kit.stone, 0.95))
    else:
        p.flat_roof(kit, -0.84, 0.30, 0.10, 0.84, 0.66, rim=0.08)
    p.door(kit, walls[0], 0.28, 0.28, 0.48, arched=not crusader, pointed=True, color=TIMBER)
    p.awning(kit, walls[0], 0.50, 0.92, 0.58, reach=0.32, drop=0.10, stripes=5)
    for r, z, c in ((0.36, 0.010, scaled(linear(0x4A3C2C), 1)), (0.29, 0.016, PITCH)):
        kit.disc(0.52, 0.48, r, z, color=c, segments=12)
    for i in range(11):
        a = i / 11 * math.tau
        kit.block((0.52 + math.cos(a) * 0.36, 0.48 + math.sin(a) * 0.36, 0.035), (0.13, 0.10, 0.09), yaw=a * 1.3, spread=0.1)
    kit.beam((0.52, 0.10, 0.0), (0.52, 0.10, 0.62), 0.045)
    kit.beam((0.52, -0.18, 0.80), (0.52, 0.42, 0.46), 0.034, scaled(TIMBER, 1.3))
    kit.beam((0.52, 0.41, 0.46), (0.52, 0.41, 0.16), 0.012, p.SACKING)
    p.lathe(kit, 0.52, 0.41, 0.06, [(0.05, 0), (0.06, 0.09), (0.045, 0.09)], scaled(TIMBER, 0.8), WOOD, sides=7)
    _cauldron(kit, -0.42, -0.22)
    _cauldron(kit, 0.16, -0.36)
    for x, y, z in ((-0.86, -0.02, 0), (-0.80, -0.62, 0), (-0.62, -0.68, 0), (-0.71, -0.52, 0), (-0.71, -0.62, 0.21)):
        p.barrel(kit, x, y, z)
    p.logs(kit, 0.70, -0.20, 0.46, 3, 0.042)
    handcart(kit, 0.60, -0.55, "sacks")
    for x, y in ((-0.10, 0.12), (0.0, 0.18)):
        p.jar(kit, x, y, r=0.05, h=0.17, color=linear(0x6B4634))
    kit.flag(0.90, 0.90, 0, height=1.0, width=-0.36, drop=0.20)
    return kit


BUILDERS = {
    f"{piece.__name__}_{faction}": (lambda low=False, piece=piece, faction=faction: piece(faction, low))
    for piece in (blacksmith, pitch_works)
    for faction in STYLES
}
for faction in STYLES:
    BUILDERS[f"blacksmith_large_{faction}"] = lambda low=False, faction=faction: blacksmith(faction, low, large=True)
