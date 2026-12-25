"""What every gateway has: the lining of its passage and its two leaves.

Leaves are separate parts named GateLeafL and GateLeafR, pivoted on their
hinges: +90 degrees about the vertical opens L and -90 opens R, inward.
"""

from kit import IRON, METAL, TIMBER, WOOD, Plane, linear, scaled


def passage(kit, depth, half, ceiling):
    """Lining behind the front and rear arches, wide enough to swallow an open leaf."""
    if kit.crown:
        for a, b in (((-half, depth - 0.04), (-half, 0.04 - depth)), ((half, 0.04 - depth), (half, depth - 0.04))):
            kit.masonry(Plane(a, b, 0, ceiling, mitre=0), course=0.16, brick=0.26, shade=0.8)
        return
    shade = scaled(kit.stone, 0.72)
    y0, y1 = -depth + 0.10, depth - 0.10
    for x, order in ((-half, (0, 1, 2, 3)), (half, (3, 2, 1, 0))):
        kit.add([(x, y0, 0), (x, y1, 0), (x, y1, ceiling), (x, y0, ceiling)], [order[::-1]], shade)
    kit.add([(-half, y0, ceiling), (half, y0, ceiling), (half, y1, ceiling), (-half, y1, ceiling)], [(3, 2, 1, 0)], scaled(kit.mortar, 0.6))


def leaves(kit, hinge_y, half, clear):
    if kit.state:
        return
    hinge = half * 0.94
    kit.pivots = {"GateLeafL": (-hinge, hinge_y, 0.0), "GateLeafR": (hinge, hinge_y, 0.0)}
    count = 8
    for part, side in (("GateLeafL", -1), ("GateLeafR", 1)):
        kit.part = part
        width = hinge - 0.006
        if kit.low:
            kit.block((side * (0.006 + width / 2), hinge_y, clear / 2 + 0.01), (width, 0.034, clear - 0.02), color=TIMBER, surface=WOOD)
        else:
            for i in range(count):
                x = side * (0.006 + (i + 0.5) * width / count)
                kit.block((x, hinge_y, clear / 2 + 0.01), (width / count - 0.004, 0.034, clear - 0.02), color=scaled(linear(0x7A5836), 1), surface=WOOD, spread=0.14, chamfer=0.006)
            for y in (hinge_y - 0.019, hinge_y + 0.019):
                for z in (clear * 0.14, clear * 0.40, clear * 0.66):
                    kit.block((side * (0.02 + width / 2), y, z), (width - 0.05, 0.010, 0.045), color=IRON, surface=METAL)
                    for i in range(5):
                        kit.block((side * (i + 0.6) / 5 * width, y, z), (0.022, 0.018, 0.022), color=scaled(IRON, 1.5), surface=METAL)
        kit.part = "Body"
