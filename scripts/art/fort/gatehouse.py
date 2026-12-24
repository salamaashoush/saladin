"""One-tile gatehouse.

The passage must clear a ram 0.96 wide and a mounted lance, so the masonry
piers overlap the neighbouring wall arms slightly, as the piers of the previous
model did. Leaves are separate parts named GateLeafL and GateLeafR, pivoted on
their hinges: +90 degrees about the vertical opens L and -90 opens R, inward.
"""

from kit import IRON, METAL, TIMBER, WOOD, Arch, Kit, Plane, linear, scaled

from .parts import hatch
from .style import STYLES, cross, edges, loop_corners, roundel

HALF, DEPTH = 0.65, 0.40
CLEAR, INNER = 0.52, 0.575
CROWN, CEILING, TOP = 2.02, 2.06, 2.60
HINGE_X, HINGE_Y, LEAF_TOP = 0.557, -0.22, 2.03


def gatehouse(faction, low=False):
    kit = Kit(f"gatehouse_{faction}", STYLES[faction], low, seed=31)
    dark = kit.style["dark"]
    leaves(kit, HINGE_Y)
    for a, b in edges(loop_corners(0, 0, HALF, DEPTH)):
        wall = Plane(a, b, 0, TOP)
        if a[1] == b[1]:
            arch = Arch(HALF, CLEAR * 2, 0, CROWN, pointed=faction == "ayyubid")
            kit.masonry(wall, course=0.13 if dark else 0.15, brick=0.24, arch=arch, dark=dark)
            kit.arch_ring(wall, arch, width=0.085, proud=0.028, dark=dark, count=8)
            for u in (0.30, 1.0):
                kit.loop(wall, u, 2.34, width=0.05, tall=0.22)
        else:
            kit.masonry(wall, brick=0.26, relief=0.013 if dark else 0.010)
            kit.loop(wall, wall.length / 2, 2.34)
        kit.parapet(a, b, TOP, reach=0.045, corbels=7 if a[1] == b[1] else 5, corbel_height=0.16, pitch=0.25 if a[1] == b[1] else 0.22)
    passage(kit, DEPTH, CEILING)
    if kit.state != "frame":
        kit.floor(-HALF, -DEPTH, HALF, DEPTH, TOP + 0.012)
    _crown(kit, faction)
    kit.launch += [(-0.45, -DEPTH, TOP + 0.2), (0.45, -DEPTH, TOP + 0.2), (-0.45, DEPTH, TOP + 0.2), (0.45, DEPTH, TOP + 0.2)]
    return kit


def passage(kit, depth, ceiling):
    """Lining behind the front and rear arches, wide enough to swallow an open leaf."""
    if kit.crown:
        for a, b in (((-INNER, depth - 0.04), (-INNER, 0.04 - depth)), ((INNER, 0.04 - depth), (INNER, depth - 0.04))):
            kit.masonry(Plane(a, b, 0, ceiling, mitre=0), course=0.16, brick=0.26, shade=0.8)
        return
    shade = scaled(kit.stone, 0.72)
    y0, y1 = -depth + 0.10, depth - 0.10
    for x, order in ((-INNER, (0, 1, 2, 3)), (INNER, (3, 2, 1, 0))):
        kit.add([(x, y0, 0), (x, y1, 0), (x, y1, ceiling), (x, y0, ceiling)], [order[::-1]], shade)
    kit.add([(-INNER, y0, ceiling), (INNER, y0, ceiling), (INNER, y1, ceiling), (-INNER, y1, ceiling)], [(3, 2, 1, 0)], scaled(kit.mortar, 0.6))


def leaves(kit, hinge_y):
    if kit.state:
        return
    kit.pivots = {"GateLeafL": (-HINGE_X, hinge_y, 0.0), "GateLeafR": (HINGE_X, hinge_y, 0.0)}
    count = 8
    for part, side in (("GateLeafL", -1), ("GateLeafR", 1)):
        kit.part = part
        width = HINGE_X - 0.006
        if kit.low:
            kit.block((side * (0.006 + width / 2), hinge_y, LEAF_TOP / 2 + 0.01), (width, 0.034, LEAF_TOP - 0.02), color=TIMBER, surface=WOOD)
        else:
            for i in range(count):
                x = side * (0.006 + (i + 0.5) * width / count)
                kit.block((x, hinge_y, LEAF_TOP / 2 + 0.01), (width / count - 0.004, 0.034, LEAF_TOP - 0.02), color=scaled(linear(0x7A5836), 1), surface=WOOD, spread=0.14, chamfer=0.006)
            for y in (hinge_y - 0.019, hinge_y + 0.019):
                for z in (0.28, 0.80, 1.32):
                    kit.block((side * (0.02 + width / 2), y, z), (width - 0.05, 0.010, 0.045), color=IRON, surface=METAL)
                    for i in range(5):
                        kit.block((side * (0.07 + i * 0.11), y, z), (0.022, 0.018, 0.022), color=scaled(IRON, 1.5), surface=METAL)
        kit.part = "Body"


def _crown(kit, faction):
    if faction == "crusader":
        shield, width, drop = cross, 0.26, 0.43
    else:
        shield, width, drop = roundel, 0.28, 0.43
    for y, out in ((-DEPTH, -1), (DEPTH, 1)):
        kit.cloth((0, y, 2.54), (-out, 0, 0), (0, out, 0), width, drop, shield, swallow=faction == "ayyubid")
    for x in (-0.48, 0.36):
        kit.flag(x - 0.06, 0.0, TOP + 0.01, height=0.62, width=0.30, drop=0.18)
    hatch(kit, 0, 0.12, TOP + 0.012)


BUILDERS = {f"gatehouse_{faction}": (lambda low=False, faction=faction: gatehouse(faction, low)) for faction in ("crusader", "ayyubid")}
