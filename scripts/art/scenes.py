"""Assembled scenes that place pieces the way the game does."""

import math

HEIGHT = {"low": 1.05, "high": 1.70}
TURNS = ((0, -1), (1, 0), (0, 1), (-1, 0))


def thick_wall(tiles, height, faction, origin, place, joins=()):
    """Dress a set of (x, y) wall tiles with the tile kit. `joins` are tiles of other castle pieces."""
    solid = tiles | set(joins)
    for x, y in tiles:
        at = (origin.x + x, origin.y + y)
        place(f"wall_top_{faction}", at, z=HEIGHT[height])
        for turn, (dx, dy) in enumerate(TURNS):
            yaw = turn * math.pi / 2
            nx, ny = TURNS[(turn + 1) % 4]
            here, after = (x + dx, y + dy) in solid, (x + nx, y + ny) in solid
            if (x + dx, y + dy) in joins:
                place(f"wall_end_{height}_{faction}", at, yaw)
            if not here:
                place(f"wall_side_{height}_{faction}", at, yaw)
            if not here and not after:
                place(f"wall_corner_{height}_{faction}", at, yaw)
            if here and after and (x + dx + nx, y + dy + ny) not in solid:
                place(f"wall_inner_{faction}", at, yaw, z=HEIGHT[height])


def castle(faction, origin, place, unit):
    line = {(x, 0) for x in (-3, -2, 1, 2, 3, 4)} | {(5, y) for y in range(0, 5)} | {(4, 1), (4, 2), (4, 3), (4, 4)}
    thick_wall(line, "high", faction, origin, place, joins={(-1, 0), (0, 0), (5, -1), (6, 0)})
    thick_wall({(-6, 0), (-7, 0)}, "low", faction, origin, place)
    place(f"gatehouse_wide_{faction}", (origin.x - 0.5, origin.y))
    place(f"tower_large_{faction}", (origin.x + 5.5, origin.y - 0.5))
    place(f"breach_{faction}", (origin.x - 4, origin.y))
    place(f"breach_{faction}", (origin.x - 5, origin.y), 1.2)
    place(f"stair_high_{faction}", (origin.x - 2, origin.y + 1), math.pi)
    place(f"stakes_{faction}", (origin.x - 5, origin.y - 1.6))
    place(f"stakes_{faction}", (origin.x - 4, origin.y - 1.6))
    place(f"keep_{faction}", (origin.x + 0.5, origin.y + 4.0))
    for i, (x, y) in enumerate(((2.6, 0.0), (3.6, 0.1), (4.5, 1.2), (4.6, 2.4))):
        unit(f"crossbowman_{faction}" if faction == "crusader" else f"archer_{faction}", (origin.x + x, origin.y + y), 0, HEIGHT["high"])
    unit(f"knight_{faction}", (origin.x - 0.5, origin.y - 1.6))
    unit(f"spearman_{faction}", (origin.x + 0.3, origin.y - 1.8))


def town(faction, origin, place, unit):
    spots = {
        "mill": (-4.4, 3.2), "bakery": (-1.8, 3.2), "mosque": (0.8, 3.4), "house": (3.4, 3.2),
        "market": (-3.2, 0.2), "granary": (-0.6, 0.2), "blacksmith": (2.0, 0.2), "stable": (4.6, 0.2),
        "farm": (-4.4, -2.8), "barracks": (-1.8, -2.8), "siege_workshop": (0.8, -2.8), "storehouse": (3.4, -2.8),
    }
    for kind, (x, y) in spots.items():
        place(f"{kind}_{faction}", (origin.x + x, origin.y + y))
    for i, x in enumerate((-2.2, 0.3, 1.1, 3.0)):
        unit(f"spearman_{faction}", (origin.x + x, origin.y - 1.3 + 0.2 * (i % 2)))
    unit(f"knight_{faction}", (origin.x + 5.4, origin.y - 1.4))


SCENES = {"castle": castle, "town": town}
