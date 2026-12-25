#!/usr/bin/env python3
"""Stands every unit, building, prop and effect in front of a camera, close.

    python3 scripts/gallery.py --out ~/shots                       # everything
    python3 scripts/gallery.py --out ~/shots --only units,ships    # some rooms
    python3 scripts/gallery.py --out ~/shots --name knight,keep    # some things

One picture a subject and pose, and one sheet for every room. No window is
opened and nothing is heard. Sheets need ImageMagick.
"""

from __future__ import annotations

import argparse
import json
import math
import pathlib
import subprocess
import sys
import time
import tomllib

from playtest import ROOT, Client, Refused

LIBRARY = tomllib.loads((ROOT / "crates/client/src/render/actors/library.toml").read_text())
SIDES = ("crusader", "ayyubid")
FOOT = ["settler", "levy", "sergeant", "spear_guard", "archer", "crossbowman", "naffatun", "priest", "captain", "bearer"]
HORSE = ["commander", "knight", "turcopole", "turkmen", "mamluk"]
ENGINES = ["ram", "mangonel", "trebuchet", "cart"]
BEASTS = ["camel", "ox", "deer", "boar", "gull"]
SHIPS = {"skiff": 2.4, "barge": 3.4, "galley": 4.8, "fire_galley": 4.6, "round_ship": 5.2}
GOODS = ["wood", "stone", "iron", "gold", "grain", "flour", "food", "arms", "pitch"]
WORK = ["build", "hammer", "chop", "dig", "reap"]
WALLS = {"palisade", "wall", "high_wall", "city_wall"}
# A run of wall along x: neighbours to the east and west.
ALONG = 1 << 2 | 1 << 6


def sides(look: str) -> list[str]:
    spec = LIBRARY["figures"][look]
    files = " ".join(spec["files"])
    return [s for s in SIDES if s in files] or list(SIDES if "{" in files else SIDES[:1])


def turned(look: str, side: str, far: float, gap: float, up: float, high: float) -> dict:
    """Four of them, seen from the front, the side, behind and askew."""
    at = [(n - 1.5) * gap for n in range(4)]
    face = [0.0, math.pi / 2, math.pi, math.pi / 4]
    return {
        "figures": [{"look": look, "side": side, "at": [x, 0], "facing": f, "which": n} for n, (x, f) in enumerate(zip(at, face))],
        "eye": {"far": far, "up": up, "at": [0, high, 0]},
    }


def doing(look: str, side: str, far: float, gap: float, high: float, acts: list[dict]) -> dict:
    n = len(acts)
    figures = [{"look": look, "side": side, "at": [(i - (n - 1) / 2) * gap, 0], "facing": 0.6, "which": i, **a} for i, a in enumerate(acts)]
    return {"figures": figures, "eye": {"far": far, "up": 14, "at": [0, high, 0]}}


def moving(look: str, side: str, far: float, high: float, pace: float, **more) -> dict:
    """Crosses the picture, and the camera with it."""
    return {
        "figures": [{"look": look, "side": side, "at": [0, 0], "facing": math.pi / 2, "pace": pace, **more}],
        "eye": {"far": far, "up": 10, "round": 12, "at": [0, high, 0]},
    }


Shot = tuple[str, dict, float]


def figures(looks: list[str], far: float, gap: float, high: float, pace: float, run: float, acts: list[dict]) -> list[Shot]:
    out: list[Shot] = []
    for look in looks:
        for side in sides(look):
            name = f"{look}-{side}"
            out.append((f"{name}-turned", turned(look, side, far, gap, 14, high), 0.3))
            if acts:
                out.append((f"{name}-doing", doing(look, side, far * 1.1, gap, high, acts), 1.2))
            out.append((f"{name}-walk", moving(look, side, far * 0.72, high * 1.15, pace), 1.1))
            out.append((f"{name}-run", moving(look, side, far * 0.72, high * 1.15, run, activity="charge"), 1.1))
    return out


def units() -> list[Shot]:
    acts = [{"activity": "idle"}, {"activity": "fight", "beat": 1.6}, {"activity": "brace"}, {"activity": "stagger"}, {"dies": 0.75}]
    return figures(FOOT, 3.0, 0.62, 0.38, 0.8, 2.2, acts)


def faces() -> list[Shot]:
    out: list[Shot] = []
    for look in FOOT + HORSE:
        for side in sides(look):
            high, gap = (1.18, 0.75) if look in HORSE else (0.70, 0.4)
            show = {
                "figures": [{"look": look, "side": side, "at": [(n - 1) * gap, 0], "facing": 0.35 * (1 - n), "which": n} for n in range(3)],
                "eye": {"far": 2.3 if look in HORSE else 1.35, "up": 8, "at": [0, high, 0]},
            }
            out.append((f"{look}-{side}-face", show, 0.3))
    return out


def horse() -> list[Shot]:
    acts = [{"activity": "idle"}, {"activity": "fight", "beat": 1.6}, {"activity": "charge"}, {"dies": 0.75}]
    return figures(HORSE, 4.8, 1.15, 0.6, 1.2, 3.4, acts)


def labour() -> list[Shot]:
    out: list[Shot] = []
    for side in SIDES:
        for woman in (0, 4):
            acts = [{"activity": a, "beat": 1.4, "which": woman + n} for n, a in enumerate(WORK)]
            out.append((f"settler-{side}-work-{woman // 4}", doing("settler", side, 3.3, 0.62, 0.38, acts), 1.3))
        loads = [{"load": g, "which": n} for n, g in enumerate(GOODS)]
        out.append((f"settler-{side}-loads", doing("settler", side, 5.0, 0.55, 0.4, loads), 0.4))
        out.append((f"settler-{side}-carries", moving("settler", side, 1.9, 0.4, 0.7, load="grain"), 1.0))
        out.append((f"settler-{side}-flees", moving("settler", side, 1.9, 0.4, 2.4, activity="rout"), 1.0))
    return out


def engines() -> list[Shot]:
    out: list[Shot] = []
    for look in ENGINES + BEASTS:
        far, gap, high = {"trebuchet": (11, 2.6, 1.2), "gull": (2.2, 0.55, 0.2), "cart": (6, 1.4, 0.4)}.get(look, (6, 1.5, 0.5))
        for side in sides(look):
            out.append((f"{look}-{side}-turned", turned(look, side, far, gap, 18, high), 0.3))
            if look in ("ram", "mangonel", "trebuchet"):
                for n, share in enumerate((0.05, 0.3, 0.6, 0.9)):
                    show = {
                        "figures": [{"look": look, "side": side, "facing": 1.2, "activity": "fight", "beat": 4.0}],
                        "eye": {"far": far * 0.6, "up": 14, "at": [0, high, 0]},
                    }
                    out.append((f"{look}-{side}-works-{n}", show, 4 * share))
            else:
                out.append((f"{look}-{side}-walk", moving(look, side, far * 0.6, high, 0.8), 1.1))
    return out


def ships() -> list[Shot]:
    out: list[Shot] = []
    for look, long in SHIPS.items():
        for side in sides(look):
            for name, round_, up in (("bow", 25, 14), ("beam", 90, 12), ("stern", 205, 18), ("above", 60, 55)):
                show = {"figures": [{"look": look, "side": side}], "afloat": True, "eye": {"far": long * 1.5, "up": up, "round": round_, "at": [0, 0.5, 0]}}
                out.append((f"{look}-{side}-{name}", show, 0.6))
            show = moving(look, side, long * 1.6, 0.5, 2.0)
            show["afloat"] = True
            out.append((f"{look}-{side}-rows", show, 1.6))
    return out


def two_sided(file: str) -> bool:
    return "{" in file or (ROOT / f"assets/models_v2/packed/meshes/{file}_ayyubid.glb").is_file()


def building(look: str, side: str, **more) -> dict:
    spec = LIBRARY["structures"][look]
    size, high = max(spec["size"], spec.get("depth", 0)), spec["height"]
    one = {"look": look, "side": side}
    works = [one]
    if look in WALLS:
        works = [{**one, "at": [x, 0], "links": ALONG} for x in range(-2, 3)]
        size = 4
    works = [{**w, **more} for w in works]
    return {"structures": works, "eye": {"far": max(size, high) * 1.75 + 1.2, "up": 20, "round": 28, "at": [0, high * 0.42, 0]}}


def buildings() -> list[Shot]:
    out: list[Shot] = []
    for look, spec in LIBRARY["structures"].items():
        both = SIDES if two_sided(spec["file"]) else SIDES[:1]
        for side in both:
            out.append((f"{look}-{side}-front", building(look, side, busy=True), 0.5))
            back = building(look, side)
            back["eye"] |= {"round": 208, "up": 30}
            out.append((f"{look}-{side}-back", back, 0.4))
            near = building(look, side, busy=True)
            near["eye"] |= {"far": near["eye"]["far"] * 0.5, "up": 9, "round": -14}
            out.append((f"{look}-{side}-near", near, 0.4))
    return out


def states() -> list[Shot]:
    out: list[Shot] = []
    for look in LIBRARY["structures"]:
        if look.startswith(("village", "city", "great_work_", "waterhole", "spring", "khan", "post", "sanctuary")):
            continue
        for name, more, wait in (
            ("rising", {"stage": "rising", "done": 0.45}, 0.4),
            ("hurt", {"health": 0.35}, 0.6),
            ("burning", {"health": 0.5, "fire": 1.0}, 2.0),
            ("rubble", {"stage": "rubble"}, 0.4),
        ):
            out.append((f"{look}-{name}", building(look, "ayyubid", **more), wait))
    row = [{"look": "high_wall", "at": [x, 0], "links": (1 << 2 if x < 2 and x != 0 else 0) | (1 << 6 if x > -2 and x != 1 else 0)} for x in (-2, -1, 1, 2)]
    row[1] |= {"links": 1 << 6, "torn": 1 << 2}
    row[2] |= {"links": 1 << 2, "torn": 1 << 6}
    show = building("high_wall", "ayyubid")
    show["structures"] = [*row, {"look": "high_wall", "at": [0, 0], "stage": "rubble"}]
    out.append(("high_wall-breached", show, 0.4))
    out.append(("gatehouse-open", building("gatehouse", "crusader", open=True), 1.5))
    return out


def model(name: str) -> pathlib.Path:
    """The file of a prop: what has a place in the library is older art unless it says otherwise."""
    old = name in LIBRARY["props"] and not LIBRARY["props"][name].get("sculpted")
    return ROOT / "assets" / ("models" if old else "models_v2") / "props" / f"{name}.glb"


def tall(name: str) -> float:
    """Height and breadth of a prop, whichever is more, read from its file."""
    raw = model(name).read_bytes()
    words = json.loads(raw[20 : 20 + int.from_bytes(raw[12:16], "little")])
    most = 0.0
    for node in (n for n in words["nodes"] if "mesh" in n):
        for part in words["meshes"][node["mesh"]]["primitives"]:
            box = words["accessors"][part["attributes"]["POSITION"]]
            spans = (h - l for l, h in zip(box["min"], box["max"]))
            most = max(most, *(span * k for span, k in zip(spans, node.get("scale", [1, 1, 1]))))
    return most


PLANTS = {
    "Oak": 2.6, "Plane": 3.0, "Cedar": 3.0, "Pine": 3.0, "Cypress": 2.8, "Olive": 2.2, "DatePalm": 2.8, "Acacia": 2.2,
    "Sapling": 1.0, "KermesOak": 0.9, "Sage": 0.9, "Broom": 0.9, "Oleander": 1.0, "Reeds": 0.9, "Hedge": 1.2, "PricklyPear": 1.0,
}


def plants() -> list[Shot]:
    out: list[Shot] = []
    for kind, size in PLANTS.items():
        row = [{"look": kind, "at": [(i - 1) * size, 0], "turn": i * 2.0} for i in range(3)]
        out.append((kind, {"plants": row, "eye": {"far": size * 3.0, "up": 16, "at": [0, size * 0.42, 0]}}, 0.4))
    return out


def props() -> list[Shot]:
    names = {f.stem for f in (ROOT / "assets/models_v2/props").glob("*.glb") if "_lod" not in f.stem and not f.stem.startswith("tree_")}
    names |= {name for name in LIBRARY["props"] if not name.startswith("tree_")}
    ordered = sorted(names, key=lambda name: (round(math.log2(tall(name)) * 1.2), name))
    out: list[Shot] = []
    for n in range(0, len(ordered), 4):
        few = ordered[n : n + 4]
        size = max(map(tall, few))
        things = [{"look": name, "at": [(i - (len(few) - 1) / 2) * size * 1.15, 0], "turn": 0.4} for i, name in enumerate(few)]
        # Bare earth to stand on: small things would be lost in the grass.
        eye = {"far": max(size * 5.6, 0.9), "up": 20, "at": [0, size * 0.4, 0]}
        out.append((f"{n // 4:02}-" + "+".join(few), {"props": things, "bare": True, "eye": eye}, 0.3))
    return out


def effects() -> list[Shot]:
    out: list[Shot] = []
    for look in ("dust", "sparks", "splash", "chips", "debris", "fire", "smoke", "blood"):
        for name, force in (("small", 1), ("great", 8)):
            for n, wait in enumerate((0.2, 0.5)):
                show = {"bursts": [{"look": look, "at": [0, 0.4, 0], "force": force, "every": 60}], "eye": {"far": 1.8 if force == 1 else 5, "up": 14}}
                show["afloat"] = look == "splash"
                out.append((f"{look}-{name}-{n}", show, wait))
    for look in ("arrow", "bolt", "stone", "fire_pot"):
        show = {"shots": [{"look": look, "from": [-3, 1, 0], "to": [0.4, 0.0, 0], "seconds": 1.0, "every": 60}], "eye": {"far": 2.6, "up": 14, "at": [-0.2, 0.5, 0]}}
        out.append((f"{look}-flies", show, 0.7))
        out.append((f"{look}-lands", show, 1.1))
    return out


ROOMS = {f.__name__: f for f in (units, faces, horse, labour, engines, ships, buildings, states, props, plants, effects)}


def sheet(pictures: list[pathlib.Path], out: pathlib.Path) -> None:
    args = [a for p in pictures for a in ("-label", p.stem, str(p))]
    subprocess.run(["magick", "montage", *args, "-tile", "4x", "-geometry", "480x300+3+3", "-background", "#222", "-fill", "white", "-pointsize", "15", str(out)], check=True)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", type=pathlib.Path, required=True)
    parser.add_argument("--only", default=",".join(ROOMS), help=f"comma list of {', '.join(ROOMS)}")
    parser.add_argument("--name", default="", help="comma list; only pictures whose name has one of these")
    parser.add_argument("--binary", type=pathlib.Path, default=ROOT / "target/debug/saladin-client")
    parser.add_argument("--port", type=int, default=7792)
    parser.add_argument("--size", default="1120x700")
    parser.add_argument("--light", default="day", help="dawn, day, golden, dusk or night")
    args = parser.parse_args()
    out = args.out.expanduser().resolve()
    wanted = [n for n in args.name.split(",") if n]

    env = {"SALADIN_AUTO": "1", "SALADIN_SHOW": "gallery", "SALADIN_FIXED_DT": "0.05", "SALADIN_THEATRE": "3", "SALADIN_LIGHT": args.light}
    game = Client(out / ".client", args.binary, args.port, args.size, **env)
    wrong = 0
    try:
        game.until("a match on the screen", lambda: game.query("client")["ready"], 180)
        for room in args.only.split(","):
            taken = []
            (out / room).mkdir(parents=True, exist_ok=True)
            for name, show, wait in ROOMS[room]():
                if wanted and not any(w in name for w in wanted):
                    continue
                picture = out / room / f"{name}.png"
                try:
                    game.query("stand", show=show, after=wait, screenshot=str(picture))
                    taken.append(picture)
                except Refused as why:
                    print(f"  {name}: {why}")
                    wrong += 1
            for n in range(0, len(taken), 16):
                sheet(taken[n : n + 16], out / f"{room}-{n // 16:02}.png")
            print(f"{room}: {len(taken)} pictures in {out / room}", flush=True)
    finally:
        game.close()
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
