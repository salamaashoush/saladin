"""Castle works half raised or thrown down, and the shore, field and camp buildings
in the same two states. `Kit.crown` says how high the masonry stands at each point."""

import math

from mathutils import Vector, noise

from kit import CREAM, TIMBER, WOOD, Kit, linear, scaled

from fort import gatehouse, great, keep_ayyubid, keep_crusader, tiles, towers
from fort.style import STYLES
from town import food, war
from town import parts as p

from .great import crane

INTACT = 9.0
COURSE = 0.15


def _cell(x, y, seed, size=0.26):
    """Steady 0..1 noise over cells, so neighbouring pieces agree where a break runs."""
    point = Vector((round(x / size) * 0.83 + seed * 3.1, round(y / size) * 0.83, seed * 1.7))
    return max(0.0, min(1.0, 0.5 + 0.75 * noise.noise(point)))


def _zone(zones, x, y):
    """(low, high) of the first zone that holds the point: ((x, y, half), low, high)."""
    for spot, low, high in zones:
        if spot is None or max(abs(x - spot[0]), abs(y - spot[1])) <= spot[2]:
            return low, high
    raise ValueError("a crown needs a zone without a spot")


def raised(zones, seed, half):
    """Work rakes back from the far corner, a few courses at a time."""

    def crown(x, y):
        low, high = _zone(zones, x, y)
        t = 0.5 + (y - x) / (4 * half)
        t = max(0.0, min(1.0, t + 0.35 * (_cell(x, y, seed, 0.4) - 0.5)))
        return round((low + (high - low) * t) / (COURSE * 2)) * COURSE * 2

    return crown


def ruined(zones, seed, half):
    """Torn down toward the camera side; the far side may keep its battlements."""

    def crown(x, y):
        low, high = _zone(zones, x, y)
        t = 0.45 + (y - x) / (5 * half) + 0.75 * (_cell(x, y, seed, 0.40) - 0.5)
        # Battlements outlive a fall only where the wall around them does.
        if all(0.55 + (y + dy - x - dx) / (3.2 * half) + 0.5 * (_cell(x + dx, y + dy, seed + 1, 0.6) - 0.5) > 0.95 for dx in (-0.15, 0.15) for dy in (-0.15, 0.15)):
            return INTACT
        return low + (high - low) * max(0.0, round(t * 8) / 8)

    return crown


# Zone standing for "everything else" in the tables below.
WALLS = None
CASTLE = {
    "keep": (lambda side, low: (keep_crusader if side == "crusader" else keep_ayyubid).build(low), (1.5, 1.5)),
    "tower": (lambda side, low: towers.BUILDERS[f"tower_{side}"](low), (0.5, 0.5)),
    "watchtower": (lambda side, low: towers.BUILDERS[f"watchtower_{side}"](low), (0.5, 0.5)),
    "tower_large": (great.tower_large, (1.0, 1.0)),
    "great_tower": (great.great_tower, (1.5, 1.5)),
    "gatehouse": (gatehouse.gatehouse, (0.76, 0.5)),
    "gatehouse_wide": (great.gatehouse_wide, (1.0, 0.5)),
}
RAISED = {
    "keep": {"crusader": [((-0.68, 0.68, 0.62), 1.5, 2.4), ((0, -1.2, 0.5), 1.5, 1.5), (WALLS, 0.6, 1.5)],
             "ayyubid": [((-0.56, 0.56, 0.75), 1.3, 2.1), ((0, -1.2, 0.56), 1.5, 1.5), (WALLS, 0.6, 1.4)]},
    "tower": [(WALLS, 0.9, 1.6)],
    "watchtower": [(WALLS, 1.0, 1.9)],
    "tower_large": [(WALLS, 0.9, 2.1)],
    "great_tower": [(WALLS, 0.9, 2.4)],
    "gatehouse": [(WALLS, 1.1, 1.7)],
    "gatehouse_wide": [(WALLS, 1.0, 2.0)],
}
RUINED = {
    "keep": {"crusader": [((-0.68, 0.68, 0.62), 1.3, 3.05), ((0, -1.2, 0.5), 1.45, 1.9), ((0.98, -0.98, 0.5), 0.5, 1.5), (WALLS, 0.5, 1.95)],
             "ayyubid": [((-0.56, 0.56, 0.75), 1.1, 2.45), ((0, -1.2, 0.56), 1.5, 1.95), ((0.98, -0.98, 0.5), 0.6, 1.9), (WALLS, 0.5, 2.1)]},
    "tower": [(WALLS, 0.6, 2.1)],
    "watchtower": [(WALLS, 0.7, 2.4)],
    "tower_large": [(WALLS, 0.7, 2.6)],
    "great_tower": [(WALLS, 0.8, 3.0)],
    "gatehouse": [((0, 0, 0.45), 2.2, 2.5), (WALLS, 1.3, 2.6)],
    "gatehouse_wide": [((0, 0, 0.45), 2.05, 2.4), (WALLS, 0.9, 2.8)],
}


def _made(build, state, crown, low):
    Kit.state, Kit.crown = state, crown and staticmethod(crown)
    try:
        k = build(low)
    finally:
        Kit.state = Kit.crown = None
    k.launch = []
    return k


def _of(table, kind, side):
    zones = table[kind]
    return zones[side] if isinstance(zones, dict) else zones


def staging(k, x0, y0, x1, y1, top, z0=0.0, sides=((0, 1), (1, 2)), step=0.62, lift=0.52):
    """Poles and planks along the sides a player sees, their outer edge on the rectangle."""
    corners = p.rect(x0 + 0.02, y0 + 0.02, x1 - 0.02, y1 - 0.02)
    for i, j in sides:
        a, b = Vector((*corners[i], 0)), Vector((*corners[j], 0))
        along = (b - a).normalized()
        out = Vector((along.y, -along.x, 0))
        length = (b - a).length
        count = max(1, round(length / step))
        for n in range(count + 1):
            foot = a.lerp(b, n / count)
            k.beam((*foot.xy, z0), (*foot.xy, top + 0.16), 0.032, scaled(TIMBER, 1.35))
        levels = max(1, int((top - z0) / lift))
        for n in range(1, levels + 1):
            z = z0 + (top - z0) * n / levels
            k.beam((*a.xy, z), (*b.xy, z), 0.027, scaled(TIMBER, 1.2))
            centre = (a + b) / 2 - out * 0.055
            k.block((*centre.xy, z + 0.024), (length, 0.11, 0.022) if abs(along.x) > 0.5 else (0.11, length, 0.022), color=scaled(TIMBER, 1.65), surface=WOOD, chamfer=0.003)
            # Putlogs tie the staging into the wall behind it.
            for m in range(count):
                q = a.lerp(b, (m + 0.5) / count)
                k.beam((*q.xy, z), (*(q - out * 0.30).xy, z), 0.026, scaled(TIMBER, 1.1))


def castle_frame(kind, side, low):
    build, (hx, hy) = CASTLE[kind]
    crown = raised(_of(RAISED, kind, side), len(kind) + len(side), max(hx, hy))
    k = _made(lambda deep: build(side, deep), "frame", crown, low)
    high = max(v[2] for v in k.vertices)
    if kind.startswith("gatehouse"):
        _centring(k, 0.52, 1.0 if kind == "gatehouse_wide" else 1.1, 0.30)
        for x in (-hx + 0.02, hx - 0.02):
            for y in (-hy + 0.02, hy - 0.02):
                k.beam((x, y, 0), (x, y, high + 0.12), 0.034, scaled(TIMBER, 1.35))
            for z in (0.8, high):
                k.beam((x, -hy + 0.02, z), (x, hy - 0.02, z), 0.028, scaled(TIMBER, 1.2))
        for y in (-hy + 0.05, hy - 0.05):
            k.block((0, y, high + 0.02), (2 * hx - 0.04, 0.10, 0.024), color=scaled(TIMBER, 1.65), surface=WOOD, chamfer=0.003)
        return k
    staging(k, -hx, -hy, hx, hy, high * (0.62 if hx > 0.6 else 0.86))
    if hx > 0.6:
        crane(k, *((0.35, 0.0) if kind == "keep" else (-hx * 0.05, hx * 0.12)), high + (0.75 if hx > 1.2 else 0.55), 0.62 * hx, yaw=-0.7)
    return k


def _centring(k, half, spring, depth):
    """Timber former the arch will be turned over."""
    rise, n = 0.78, 6
    for y in (-depth, depth):
        ring = [(math.cos(math.pi * i / n) * half * 0.94, spring + math.sin(math.pi * i / n) * rise) for i in range(n + 1)]
        for (x0, z0), (x1, z1) in zip(ring, ring[1:]):
            k.beam((x0, y, z0), (x1, y, z1), 0.05, scaled(TIMBER, 1.5))
        k.beam((-half * 0.94, y, spring), (half * 0.94, y, spring), 0.05, scaled(TIMBER, 1.3))
        k.beam((0, y, spring), (0, y, spring + rise), 0.04, scaled(TIMBER, 1.3))
        for x in (-half * 0.94, half * 0.94):
            k.beam((x, y, 0), (x, y, spring), 0.05, scaled(TIMBER, 1.2))
    for x, z in ring:
        k.beam((x, -depth, z), (x, depth, z), 0.04, scaled(TIMBER, 1.6))


def castle_burnt(kind, side, low):
    build, (hx, hy) = CASTLE[kind]
    crown = ruined(_of(RUINED, kind, side), 2 * len(kind) + len(side), max(hx, hy))
    k = _made(lambda deep: build(side, deep), "burnt", crown, low)
    if not kind.startswith("gatehouse"):
        _spill(k, crown, hx, hy)
    high = max(v[2] for v in k.vertices)
    k.marks = {"Fire": [(-hx * 0.25, hy * 0.2, high * 0.5), (hx * 0.3, hy * 0.1, high * 0.35)][: 2 if hx > 0.6 else 1], "Smoke": [(-hx * 0.2, hy * 0.2, high * 0.75)]}
    return k


def _spill(k, crown, hx, hy):
    """Blocks thrown to the foot of the wall below the worst of the break, and beams across them."""
    big = hx > 0.6
    char = linear(0x2A211C)
    for n in range(26 if big else 12):
        along = k.wreck.uniform(-0.9, 0.9)
        edge = k.wreck.uniform(0.90, 0.95)
        x, y = (along * hx, -edge * hy) if n % 2 else (edge * hx, along * hy)
        size = [k.wreck.uniform(0.07, 0.16 if big else 0.11) * (1 if i < 2 else 0.7) for i in range(3)]
        reach = 0.72 * max(size)
        x, y = max(reach - hx, min(hx - reach, x)), max(reach - hy, min(hy - reach, y))
        k.block((x, y, size[2] * 0.35), size, yaw=k.wreck.uniform(0, 3), spread=0.12, chamfer=0.014)
    for x, y, lean in ((0.55, -0.93, -0.5), (0.93, 0.35, 0.6)):
        foot = (x * hx, y * hy, 0.02)
        head = (x * hx + (lean * 0.5 * hx if abs(y) > 0.9 else -0.10), y * hy + (lean * 0.5 * hy if abs(x) > 0.9 else 0.10), 0.35 * hx + 0.15)
        k.beam(foot, head, 0.05 if big else 0.034, char)


def field_state(build, state, work):
    """States of buildings that stand off centre: `work` is the rectangle, floor and height being built."""

    def made(low):
        k = _made(build, state, None, low)
        if state == "frame":
            x0, y0, x1, y1, z0, top = work
            staging(k, x0, y0, x1, y1, top, z0, step=0.45, lift=0.4)
            return k
        x, y, z = (work[0] + work[2]) / 2, (work[1] + work[3]) / 2, work[4] + (work[5] - work[4]) * 0.8
        k.marks = {"Fire": [(x, y, z)], "Smoke": [(x, y, z + 0.3)]}
        spots = []
        for i in range(8):
            r = k.wreck.uniform(0.03, 0.06)
            spots.append((k.wreck.uniform(work[0] + r, work[2] - r), work[1] - 0.02 + r, r))
        k.rubble(spots, z=work[4], color=0x3A332D)
        return k

    return made


FIELD = {
    "farm": (food, (-0.98, 0.02, 0.18, 0.98, 0.0, 0.62)),
    "fishing_hut": (food, (-0.48, -0.32, 0.46, 0.48, 0.0, 0.62)),
    "harbour": (food, (-0.95, -0.12, 0.40, 0.90, 0.17, 0.95)),
    "orchard": (food, (-0.86, 0.30, -0.12, 0.86, 0.0, 0.60)),
    "noria": (food, (-0.62, -0.94, 0.62, -0.62, 0.0, 1.35)),
    "camp": (war, None),
}


def camp_state(build, state, low):
    k = _made(build, state, None, low)
    if state == "burnt":
        k.marks = {"Fire": [(0.12, 0.44, 0.3)], "Smoke": [(0.12, 0.44, 0.6), (-0.6, -0.34, 0.4)]}
    return k


def wall_gash(x, y, top, wide=0.31, deep=0.62):
    """Height left standing in a wall face with a V torn out of its middle."""
    t = abs(x + 0.03) / wide
    if t >= 1:
        return INTACT
    step = _cell(x, y, 5, 0.14) * 0.12
    return top - deep * (1 - t ** 1.3) - step


def wall_side_damaged(side, height, low):
    top = tiles.HEIGHTS[height]
    k = _made(lambda deep: tiles.wall_side(side, height, deep), None, lambda x, y: wall_gash(x, y, top), low)
    k.name = f"wall_side_{height}_damaged_{side}"
    k.placement.seed(77)
    y = -tiles.FACE + tiles.RAIL_DEPTH / 2 - 0.045
    for x, lean in ((-0.41, 0.0), (0.41, 0.06)):
        k.block((x, y, top + tiles.RAIL / 2), (0.18, tiles.RAIL_DEPTH, tiles.RAIL))
        k.merlon((x + 0.01 * (x < 0), y, top + tiles.RAIL), lean, 0.15, tiles.RAIL_DEPTH, tiles.MERLON * (1 if x < 0 else 0.6))
    for i in range(11):
        size = [k.placement.uniform(0.07, 0.15) for _ in range(3)]
        x = k.placement.uniform(-0.36, 0.36)
        k.block((x, -0.53 - k.placement.uniform(0, 0.05) + 0.08 * abs(x), size[2] * 0.3), size, yaw=k.placement.uniform(-0.6, 0.6), spread=0.1, chamfer=0.014)
    return k


def wall_top_damaged(side, low):
    """Walkway of a tile whose -Y side is a `wall_side_*_damaged`; the core slides out through the gash."""
    k = Kit(f"wall_top_damaged_{side}", STYLES[side], low, seed=44)
    n, half = 7, 0.5
    core = scaled(k.mortar, 0.9)
    pale = scaled(k.warm, 0.85)

    def height(x, y):
        reach = max(0.0, min(1.0, (0.12 - y) / 0.56))
        gone = INTACT - wall_gash(x, y, INTACT, 0.33) if abs(x + 0.03) < 0.33 else 0.0
        return -gone * reach

    xs = [-half + i / n for i in range(n + 1)]
    points = [(x, y, height(x, y)) for y in xs for x in xs]
    for j in range(n):
        for i in range(n):
            quad = [points[j * (n + 1) + i], points[j * (n + 1) + i + 1], points[(j + 1) * (n + 1) + i + 1], points[(j + 1) * (n + 1) + i]]
            if quad[0][1] < -0.44 and min(q[2] for q in quad) < -0.02:
                continue
            fallen = min(q[2] for q in quad) < -0.02
            k.add(quad, [(0, 1, 2, 3)], scaled(core if fallen else pale, k.random.uniform(0.88, 1.08)))
    k.placement.seed(5)
    for i in range(12):
        x, y = k.placement.uniform(-0.28, 0.24), k.placement.uniform(-0.34, 0.02)
        size = [k.placement.uniform(0.06, 0.14) for _ in range(3)]
        k.block((x, y, height(x, y) + size[2] * 0.2), size, yaw=k.placement.uniform(0, 3), spread=0.12, chamfer=0.014)
    return k


BUILDERS = {}
for side in STYLES:
    for kind in CASTLE:
        BUILDERS[f"{kind}_frame_{side}"] = lambda low=False, kind=kind, side=side: castle_frame(kind, side, low)
        BUILDERS[f"{kind}_burnt_{side}"] = lambda low=False, kind=kind, side=side: castle_burnt(kind, side, low)
    for kind, (module, work) in FIELD.items():
        build = module.BUILDERS[f"{kind}_{side}"]
        for state in ("frame", "burnt"):
            if work:
                BUILDERS[f"{kind}_{state}_{side}"] = field_state(build, state, work)
            else:
                BUILDERS[f"{kind}_{state}_{side}"] = lambda low=False, build=build, state=state: camp_state(build, state, low)
    for height in tiles.HEIGHTS:
        BUILDERS[f"wall_side_{height}_damaged_{side}"] = lambda low=False, side=side, height=height: wall_side_damaged(side, height, low)
    BUILDERS[f"wall_top_damaged_{side}"] = lambda low=False, side=side: wall_top_damaged(side, low)
