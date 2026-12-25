"""What makes each faction's stonework its own."""

import math

import scale

STYLES = {
    "crusader": {"stone": 0xAFA591, "mortar": 0x6E6552, "warm": 0xB8A27C, "merlon": "capped", "dark": None},
    "ayyubid": {"stone": 0xBBA47D, "mortar": 0x776446, "warm": 0xC7A874, "merlon": "stepped", "dark": 0x7A5846},
}
TILE = 0x8E4F38
PLASTER = 0xD9C8A2
# The Keep looks down on the highest curtain that can be built round it.
KEEP_WALK = (scale.deck("high_wall") + scale.drawn(1)) / scale.grown("keep_")


def cross(x, y):
    """Latin cross for a banner of roughly 1:2 proportion."""
    return (abs(x) < 0.17 and 0.16 < y < 0.80) or (abs(x) < 0.62 and 0.34 < y < 0.46)


def roundel(x, y):
    """Disc with a pierced centre under a tiraz band."""
    r = math.hypot(x, (y - 0.40) * 3.4)
    return 0.30 < r < 0.62 or 0.07 < y < 0.12


def emblem(faction):
    return cross if faction == "crusader" else roundel


def scatter(kit, half, count, gate=0.0, radius=(0.04, 0.09)):
    """Rubble along a square foot, leaving the gate clear."""
    spots = []
    for _ in range(count):
        side, u, r = kit.placement.randrange(4), kit.placement.uniform(-1, 1) * half, kit.placement.uniform(*radius)
        if side == 0 and abs(u) < gate:
            continue
        spots.append([(u, -half, r), (half, u, r), (u, half, r), (-half, u, r)][side])
    kit.rubble(spots)


def loop_corners(x, y, w, d):
    """Rectangle corners counter-clockwise, so Plane(a, b) faces outward."""
    return [(x - w, y - d), (x + w, y - d), (x + w, y + d), (x - w, y + d)]


def edges(corners):
    return list(zip(corners, corners[1:] + corners[:1]))
