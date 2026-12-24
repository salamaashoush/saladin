"""Where the life of a settlement gathers.

Every entry hangs off a building, in game axes about its centre with the
building unturned: x right, z toward its front, turn in degrees about +y. A
thing appears once the settlement holds that many homes, so a camp starts with
a fire and bedrolls and ends with a market day. Skip an entry whose ground is
taken. `{side}` is the faction; pieces are files in `props`. `<kind>_<faction>`
goes before `<kind>`, and `<kind>_b`, `<kind>_c` are other ways to dress the same
building, dealt out in turn.
"""

LIFE = {
    "keep": [
        ("campfire", -0.4, 2.45, 0, 0), ("bedrolls", -1.5, 2.55, 20, 0), ("crowd_elders_{side}", 0.75, 2.6, 180, 0), ("firewood", 2.05, 1.4, 90, 0),
        ("jars_2", 2.0, 0.6, 0, 0), ("cart_resting_{side}", 2.3, -0.9, 200, 0), ("dog_1", -0.35, 3.25, 60, 0), ("trough", -2.0, 0.9, 90, 0),
        ("chicken_1", -2.3, 1.7, 40, 0), ("draw_well_{side}", -2.35, -0.4, 90, 3), ("crowd_gathering_{side}", 2.2, 2.6, 215, 6),
    ],
    "house": [
        ("laundry_1", 0.1, 1.45, 8, 1), ("chicken_1", -0.7, 1.35, 70, 1), ("chicken_2", -0.45, 1.6, 200, 2), ("coop", 1.35, 0.3, 90, 2), ("cat_1", 1.2, 1.2, 300, 3),
        ("jars_1", 0.95, 1.15, 0, 2), ("crowd_children_{side}", -0.3, 1.95, 20, 4),
    ],
    "house_b": [
        ("firewood", -1.28, -0.3, 90, 1), ("jars_2", -1.15, 0.75, 0, 1), ("handcart_1", 1.5, 0.5, 200, 2), ("cat_asleep", 0.45, 1.15, 0, 2), ("chicken_3", -0.3, 1.5, 140, 2),
        ("chicken_1", 0.1, 1.7, 260, 3), ("crowd_haggle_{side}", -0.9, 1.7, 20, 5),
    ],
    "house_c": [
        ("laundry_2", 1.45, 0.1, 90, 1), ("trough", -0.3, 1.25, 4, 2), ("chicken_2", 0.5, 1.5, 110, 1), ("chicks", 0.7, 1.65, 0, 2), ("cat_3", -1.2, 1.1, 40, 3), ("jars_1", -1.2, 0.3, 0, 2),
        ("crowd_elders_{side}", -0.1, 2.05, 0, 6),
    ],
    "market": [
        ("stall_fruit_{side}", -1.75, 0.55, 90, 3), ("stall_bread_{side}", -0.95, 1.95, 180, 3), ("stall_cloth_{side}", 0.85, 1.95, 180, 4), ("stall_spice_{side}", 1.75, 0.5, 270, 5),
        ("stall_pottery_{side}", 1.75, -1.1, 270, 6), ("vendor_{side}", -1.95, 0.55, 90, 3), ("vendor_{side}", -0.95, 2.18, 180, 3), ("vendor_{side}", 0.85, 2.18, 180, 4),
        ("crowd_shoppers_{side}", -0.3, 1.28, 0, 3), ("crowd_haggle_{side}", 0.85, 1.3, 30, 5), ("crowd_porters_{side}", -2.6, 1.9, 0, 6), ("handcart_1", 2.5, 1.5, 230, 4), ("handcart_2", -2.75, 0.1, 100, 6),
        ("dog_2", -1.75, 1.45, 120, 5),
    ],
    "mosque_ayyubid": [
        ("prayer_rug_1", -0.55, 1.45, 180, 1), ("prayer_rug_2", 0.0, 1.45, 180, 1), ("prayer_rug_3", 0.55, 1.45, 180, 2), ("prayer_rug_4", 1.1, 1.45, 180, 4),
        ("worshipper_sitting_{side}", -0.55, 1.55, 180, 1), ("worshipper_prostrate_{side}", 0.0, 1.55, 180, 2), ("worshipper_prostrate_{side}", 0.55, 1.55, 180, 3), ("worshipper_standing_{side}", 1.1, 1.6, 180, 5),
        ("jars_1", -1.25, 1.15, 0, 1), ("crowd_elders_{side}", -1.6, 0.4, 90, 6),
    ],
    "mosque_crusader": [
        ("pilgrim_1_{side}", 0.15, 1.5, 180, 1), ("pilgrim_2_{side}", 0.5, 1.65, 175, 2), ("pilgrim_3_{side}", -0.2, 1.7, 188, 3), ("jars_1", -1.25, 1.15, 0, 1),
        ("crowd_gathering_{side}", -1.65, 0.5, 90, 6),
    ],
    "farm": [("handcart_3", 1.45, 0.2, 200, 0), ("chicken_1", 0.4, -0.2, 30, 0), ("chicken_3", 0.75, 0.05, 250, 0), ("chicks", 0.35, 0.1, 0, 2), ("coop", -1.35, 0.6, 270, 1), ("dog_1", 0.9, 1.3, 330, 3)],
    "bakery": [("crowd_haggle_{side}", 0.3, 1.45, 10, 3), ("firewood", 1.3, -0.2, 90, 0), ("cat_2", -0.9, 1.25, 90, 2)],
    "mill": [("handcart_2", 1.5, 0.6, 150, 2), ("cat_3", 0.7, 1.3, 200, 2)],
    "storehouse": [("cart_resting_{side}", 1.75, 0.2, 180, 2), ("cat_1", 0.8, 1.3, 150, 1), ("crowd_porters_{side}", -0.4, 1.6, 0, 4)],
    "granary": [("cat_2", -0.8, 1.3, 220, 1), ("chicken_2", 0.5, 1.4, 130, 2), ("chicks", 0.75, 1.5, 0, 3)],
    "stable": [("trough", 0.0, 1.35, 0, 0), ("handcart_3", 1.5, 0.4, 170, 2), ("dog_2", -1.3, 1.2, 40, 1)],
    "barracks": [("campfire", 0.5, 1.6, 0, 0), ("bedrolls", -0.8, 1.6, 30, 0), ("laundry_2", -1.5, 0.0, 90, 2)],
    "blacksmith": [("firewood", -1.3, 0.2, 90, 0), ("crowd_haggle_{side}", 0.4, 1.5, 0, 4)],
    "camp": [("bedrolls", 0.6, -1.3, 170, 0), ("campfire", -1.3, 0.9, 0, 0), ("laundry_2", 0.2, -1.5, 5, 0), ("crowd_elders_{side}", -1.6, 0.0, 90, 0), ("dog_1", 1.2, 0.8, 230, 0)],
}


def around(kind, side, homes, n=0):
    """(piece, x, z, turn) of what stands by the n-th building of a kind once there are that many homes."""
    ways = [LIFE[key] for key in (f"{kind}_{side}", kind, f"{kind}_b", f"{kind}_c") if key in LIFE]
    return [(piece.format(side=side), x, z, turn) for piece, x, z, turn, least in (ways[n % len(ways)] if ways else ()) if homes >= least]


def document():
    return {kind: [{"piece": piece, "x": x, "z": z, "turn": turn, "homes": homes} for piece, x, z, turn, homes in entries] for kind, entries in LIFE.items()}
