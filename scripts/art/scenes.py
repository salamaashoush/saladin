"""Assembled scenes that place pieces the way the game does."""

import math

from landmarks.city import layout
from town.life import around

HEIGHT = {"low": 1.05, "high": 1.70}
TURNS = ((0, -1), (1, 0), (0, 1), (-1, 0))


def thick_wall(tiles, height, faction, origin, place, joins=(), fallen=(), hit=()):
    """Dress a set of (x, y) wall tiles with the tile kit.

    `joins` are tiles of other castle pieces. `hit` maps a tile to the one edge
    (turn 0..3) torn open by engines: its walkway turns with that edge.
    """
    solid = tiles | set(joins)
    for x, y in tiles:
        at = (origin.x + x, origin.y + y)
        torn = hit.get((x, y)) if hit else None
        place(f"wall_top_{faction}" if torn is None else f"wall_top_damaged_{faction}", at, (torn or 0) * math.pi / 2, HEIGHT[height])
        for turn, (dx, dy) in enumerate(TURNS):
            yaw = turn * math.pi / 2
            nx, ny = TURNS[(turn + 1) % 4]
            here, after = (x + dx, y + dy) in solid, (x + nx, y + ny) in solid
            if (x + dx, y + dy) in joins:
                place(f"wall_end_{height}_{faction}", at, yaw)
            if (x + dx, y + dy) in fallen:
                place(f"wall_broken_{height}_{faction}", at, yaw)
            elif not here and torn == turn:
                place(f"wall_side_{height}_damaged_{faction}", at, yaw)
            elif not here:
                cut = ("", "_b", "", "_c", "_b")[(x * 7 + y * 3 + turn) % 5]
                place(f"wall_side_{height}{cut}_{faction}", at, yaw)
            if not here and not after:
                place(f"wall_corner_{height}_{faction}", at, yaw)
            if here and after and (x + dx + nx, y + dy + ny) not in solid:
                place(f"wall_inner_{faction}", at, yaw, z=HEIGHT[height])


def castle(faction, origin, place, unit):
    line = {(x, 0) for x in (-3, -2, 1, 2, 3, 4)} | {(5, y) for y in range(0, 5)} | {(4, 1), (4, 2), (4, 3), (4, 4)}
    thick_wall(line, "high", faction, origin, place, joins={(-1, 0), (0, 0), (5, -1), (6, 0)}, fallen={(-4, 0)})
    thick_wall({(-6, 0), (-7, 0)}, "low", faction, origin, place, fallen={(-5, 0)})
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


def siege(faction, origin, place, unit):
    """A front that has taken a beating, and the works going up behind it."""
    line = {(x, 0) for x in (-3, -2, -1, 0, 1, 2)}
    thick_wall(line, "high", faction, origin, place, joins={(-4, 0), (3, 0)}, hit={(-2, 0): 0, (1, 0): 0})
    place(f"tower_large_burnt_{faction}", (origin.x - 4.5, origin.y - 0.5))
    place(f"tower_large_frame_{faction}", (origin.x + 4.0, origin.y - 0.5))
    place(f"gatehouse_burnt_{faction}", (origin.x + 0.4, origin.y - 2.6))
    place(f"tower_burnt_{faction}", (origin.x - 1.6, origin.y - 2.6))
    place(f"watchtower_burnt_{faction}", (origin.x + 2.2, origin.y - 2.6))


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


def holy_city(faction, origin, place, unit):
    for piece, x, y, turn in layout():
        place(f"{piece}_{faction}", (origin.x + x, origin.y + y), math.radians(turn))


def bridge(faction, origin, place, unit):
    for i in (-1, 0, 1):
        place(f"bridge_span_{faction}", (origin.x + 2 * i, origin.y))
    for side in (-1, 1):
        place(f"bridge_end_{faction}", (origin.x + 3.8 * side, origin.y), 0 if side < 0 else math.pi)


def _settled(spots, homes, faction, origin, place, unit):
    for n, (kind, x, y, turn) in enumerate(spots):
        at = (origin.x + x, origin.y + y)
        yaw = math.radians(turn)
        place(f"{kind}_{faction}", at, yaw)
        c, s = math.cos(yaw), math.sin(yaw)
        for piece, px, pz, spin in around(kind, faction, homes, n):
            unit(piece, (at[0] + px * c + pz * s, at[1] + px * s - pz * c), yaw + math.radians(spin))


def start_camp(faction, origin, place, unit):
    _settled([("keep", 0, 0.6, 0), ("house", 4.4, 0.4, 0)], 1, faction, origin, place, unit)


def grown_town(faction, origin, place, unit):
    _settled([
        ("keep", -0.4, 6.0, 0), ("mosque", 5.2, 5.2, 0), ("market", 0.2, 0.6, 0), ("house", -4.6, 5.0, 0), ("bakery", -4.6, 1.2, 0), ("house", 4.8, 1.0, 0),
        ("house", -5.0, -2.8, 0), ("storehouse", -1.2, -4.0, 0), ("granary", 2.2, -4.0, 0), ("house", 5.8, -2.8, 0), ("farm", -8.4, -0.4, 0), ("blacksmith", 8.6, 1.8, 0), ("house", 8.8, 5.6, 0), ("stable", -8.4, 4.0, 0),
    ], 6, faction, origin, place, unit)


SCENES = {"start_camp": start_camp, "grown_town": grown_town, "holy_city": holy_city, "bridge": bridge, "castle": castle, "town": town, "siege": siege}
