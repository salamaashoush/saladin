"""Wall line pieces.

The client puts one `wall` at a tile centre and one `wall_arm` (authored along
+X, from the centre to the tile edge) toward every linked neighbour, turned in
quarter steps. Arms are therefore mirror-symmetric about X, and both pieces
share walk height and parapet lines so any junction closes.
"""


import scale
from kit import Drum, Kit, Plane, mixed, scaled

from .style import STYLES, edges, loop_corners

WALK = scale.deck("wall")
BODY, FOOT = 0.165, 0.235
PIER, PIER_FOOT = 0.215, 0.275
RAIL_DEPTH, RAIL, MERLON = 0.075, scale.SILL, scale.MERLON


def wall(faction, low=False):
    kit = Kit(f"wall_{faction}", STYLES[faction], low, seed=21)
    if faction == "crusader":
        kit.masonry(Drum(0, 0, PIER_FOOT + 0.015, PIER + 0.02, 0, 0.34, segments=14), course=0.17, brick=0.24, relief=0.007, shade=0.94)
        shaft = Drum(0, 0, PIER + 0.015, PIER + 0.010, 0.34, WALK, segments=14)
        kit.masonry(shaft, brick=0.20)
        kit.string_course(shaft, 0.33, reach=0.03, height=0.045)
        kit.disc(0, 0, PIER + 0.012, WALK + 0.004, segments=14)
    else:
        for a, b in edges(loop_corners(0, 0, PIER, PIER)):
            kit.masonry(Plane(a, b, 0, 0.30, PIER - PIER_FOOT, 0), course=0.15, brick=0.26, relief=0.007, shade=0.94)
            face = Plane(a, b, 0.30, WALK)
            kit.masonry(face, course=0.17, brick=0.24, relief=0.013)
            kit.string_course(face, 0.29, count=3, reach=0.03, height=0.045)
        kit.floor(-PIER, -PIER, PIER, PIER, WALK + 0.004)
    offset = BODY - 0.005
    for x, y in loop_corners(0, 0, offset, offset):
        kit.block((x, y, WALK + RAIL / 2), (0.10, 0.10, RAIL))
        kit.merlon((x, y, WALK + RAIL), 0, 0.10, 0.10, MERLON + 0.03)
    return kit


def wall_arm(faction, low=False):
    kit = Kit(f"wall_arm_{faction}", STYLES[faction], low, seed=22)
    deep = 0.013 if faction == "ayyubid" else 0.010
    for a, b in (((0, -BODY), (0.5, -BODY)), ((0.5, BODY), (0, BODY))):
        kit.masonry(Plane(a, b, 0, 0.26, BODY - FOOT, 0, mitre=0), course=0.13, brick=0.27, relief=0.007, shade=0.94)
        face = Plane(a, b, 0.26, WALK, mitre=0)
        kit.masonry(face, course=0.16 if faction == "ayyubid" else 0.145, brick=0.25, relief=deep)
        kit.string_course(face, 0.25, count=2, reach=0.03, height=0.04)
        kit.string_course(face, WALK - 0.045, count=2, reach=0.035, height=0.05)
        y = a[1]
        kit.block((0.25, y, WALK + RAIL / 2), (0.5, RAIL_DEPTH, RAIL))
        kit.merlon((0.36, y, WALK + RAIL), 0, 0.165, RAIL_DEPTH, MERLON)
    kit.floor(0, -BODY, 0.5, BODY, WALK + 0.004, color=scaled(mixed(kit.stone, kit.warm, 0.5), 0.88), tile=0.12)
    return kit


BUILDERS = {
    f"{piece.__name__}_{faction}": (lambda low=False, piece=piece, faction=faction: piece(faction, low))
    for piece in (wall, wall_arm)
    for faction in ("crusader", "ayyubid")
}
