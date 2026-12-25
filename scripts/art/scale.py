"""Sizes of things, from the tables the game itself reads."""

import tomllib
from pathlib import Path

CRATES = Path(__file__).resolve().parents[2] / "crates"
SIZES = tomllib.loads((CRATES / "sim" / "src" / "scale.toml").read_text())
LIBRARY = tomllib.loads((CRATES / "client" / "src" / "render" / "actors" / "library.toml").read_text())
TILE = SIZES["world"]["tile"]


def drawn(metres):
    """Tiles that something of this real size is drawn at."""
    return metres * 100 / TILE


def touch(name):
    """Tiles of a part that a man uses."""
    return SIZES["touch"][name] / TILE


def height(look):
    return drawn(LIBRARY["structures"][look]["metres"])


def deck(look):
    return drawn(LIBRARY["structures"][look]["deck"])


def front(spec):
    """Tiles along the front of what a library entry stands on."""
    if "ground" in spec:
        return max(1, int(SIZES["ground"][spec["ground"]][0] / TILE + 0.5))
    return drawn(spec["plot"][0])


MAN = drawn(SIZES["man"]["height"] / 100)
SILL, MERLON, MERLON_WIDTH, PITCH = (touch(name) for name in ("sill", "merlon", "merlon_width", "merlon_pitch"))
DOOR, DOOR_WIDTH = touch("door"), touch("door_width")
GATE, GATE_WIDTH, SLIT = touch("gate"), touch("gate_width"), touch("slit")
COURSE, STONE = touch("course"), touch("stone")


def grown(name):
    """How much larger the game draws this building than its file is made."""
    for spec in LIBRARY["structures"].values():
        if name.startswith(spec["file"].split("{")[0] + "_") or name == spec["file"]:
            return front(spec) / spec["authored"] if "authored" in spec else 1.0
    return 1.0


# Sides of the square plots that builders peg out.
PLOTS = sorted({max(1, int(wide / TILE + 0.5)) for wide, deep in SIZES["ground"].values() if wide == deep})
