"""Automatic checks on the baked set. Exits non-zero when any asset fails.

    blender -b --factory-startup -noaudio -t 8 --python-exit-code 1 -P scripts/art/check.py [-- --dir assets/models_v2]
"""

import argparse
import json
import math
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import bpy
import numpy as np
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

import scale
from assets import ASSETS
from bake import LEAST, SMALL

ROOT = Path(__file__).resolve().parents[2]
UNITS = ROOT / "assets" / "models_v2" / "units"

# half extent x, half extent y, triangle budget, minimum launch sites
TOWN = (1.0, 1.0, 5500, 0)
PIECE = (0.5, 0.5, 900, 0)
LIMITS = {
    **{kind: (1.54, 1.54, 12000, 8) for kind in ("keep", "keep_low", "keep_high")},
    "noria": (1.3, 1.4, 5500, 0),
    "great_tower": (1.5, 1.5, 8000, 4),
    "tower_large": (1.0, 1.0, 4000, 4),
    "gatehouse_wide": (1.02, 0.52, 5000, 4),
    # Corner posts stand proud of the wall face.
    "wall_inner_low": (0.54, 0.54, 900, 0),
    "wall_inner_high": (0.54, 0.54, 900, 0),
    "wall_corner_low": (0.54, 0.54, 900, 0),
    "wall_corner_high": (0.54, 0.54, 900, 0),
    # Rubble spills into the breach, spouts and piers stand out of the face.
    **{f"wall_broken_{height}": (0.54, 0.74, budget, 0) for height, budget in (("low", 1000), ("high", 1450))},
    **{f"wall_side_{height}_{cut}": (0.5, 0.58, 900, 0) for height in ("low", "high") for cut in "bc"},
    # The jetty reaches one tile out over the water.
    "fishing_hut": (0.5, 1.5, 3500, 0),
}
# Footprints of what stands on the map rather than on a building plot.
LANDMARKS = {
    "city_ground": (6.72, 6.72, 200, 0),
    "sanctuary": (3.0, 3.0, 12000, 0),
    "city_wall": (2.65, 0.55, 2500, 0),
    "city_gate": (2.65, 0.95, 5000, 0),
    "city_tower": (0.85, 0.85, 3000, 0),
    "city_quarter_a": (1.65, 1.65, 6000, 0),
    "city_quarter_b": (1.65, 1.65, 6000, 0),
    "village_a": (2.5, 2.5, 6000, 0),
    "village_b": (2.5, 2.5, 6000, 0),
    "village_c": (2.5, 2.5, 6000, 0),
    "khan": (2.5, 2.5, 9000, 0),
    "well": (1.2, 1.2, 3000, 0),
    "spring": (1.2, 1.2, 3000, 0),
    "post": (1.0, 1.0, 3000, 0),
    "bridge_span": (1.0, 1.4, 2000, 0),
    "bridge_end": (1.0, 1.1, 2000, 0),
    "ruin_temple": (2.0, 2.0, 5000, 0),
    "ruin_aqueduct": (2.5, 1.5, 5000, 0),
    "ruin_fort": (1.5, 1.5, 5000, 0),
    **{f"plot_{size}": (size / 2, size / 2, 4000, 0) for size in scale.PLOTS},
    **{name: (2.55, 2.55, 12000, 0) for name in ("cathedral", "cathedral_stage1", "cathedral_stage2", "madrasa", "madrasa_stage1", "madrasa_stage2")},
}
LIMITS |= LANDMARKS
# A state keeps its building's ground. Torn walls carry more faces than whole ones.
for kind in ("keep", "keep_low", "keep_high", "noria", "great_tower", "tower_large", "gatehouse_wide", "fishing_hut"):
    x, y, budget, _ = LIMITS[kind]
    LIMITS |= {f"{kind}_{state}": (x, y, max(3000, budget), 0) for state in ("frame", "burnt")}
# Turf runs out over the grass beside it.
LIMITS["postern"] = (0.55, 0.55, 900, 0)
LIMITS |= {f"wall_side_{height}_damaged": (0.5, 0.67, 1000, 0) for height in ("low", "high")}
GATES = ("gatehouse_wide",)
TEAM_FREE = SMALL
# Lances reach higher, but the client lowers them at a gate.
RIDER = scale.GATE * 0.8
# Seconds. One building takes under a minute to bake, and a folder a few to copy.
SAME_BAKE = 120
BELOW_GROUND = {"wall_rise": scale.deck("wall") + 0.01, "gallery": 0.12, "bridge_span": 0.65, "bridge_end": 0.65, "harbour": 0.31, "fishing_hut": 0.26, "noria": 0.46, "wall_top_damaged": 0.80}
BELOW_GROUND |= {f"{kind}_{state}": BELOW_GROUND[kind] for kind in ("harbour", "fishing_hut", "noria") for state in ("frame", "burnt")}
LEAVES = {"GateLeafL": 1, "GateLeafR": -1}


def gltf_json(path):
    data = path.read_bytes()
    return json.loads(data[20 : 20 + struct.unpack("<I", data[12:16])[0]])


def load(path):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=str(path))
    bpy.context.view_layer.update()
    return {obj.name: obj for obj in bpy.data.objects}


def world(obj, turn=Matrix()):
    vertices = [obj.matrix_world @ turn @ v.co for v in obj.data.vertices]
    return vertices, [tuple(p.vertices) for p in obj.data.polygons]


def pieces(vertices, faces):
    """Groups of faces joined through coincident vertices."""
    parent = {}

    def find(k):
        while parent.setdefault(k, k) != k:
            parent[k] = parent[parent[k]]
            k = parent[k]
        return k

    keys = [tuple(round(c * 2000) for c in v) for v in vertices]
    for face in faces:
        for i in face[1:]:
            parent[find(keys[i])] = find(keys[face[0]])
    groups = {}
    for face in faces:
        groups.setdefault(find(keys[face[0]]), []).append(face)
    return list(groups.values())


def loose(vertices, faces, reach=0.05):
    """Pieces not chained to the ground through neighbours closer than `reach`."""
    groups = pieces(vertices, faces)
    trees = [BVHTree.FromPolygons(vertices, group) for group in groups]
    samples = []
    for group in groups:
        corners = [vertices[i] for face in group for i in face]
        centres = [sum((vertices[i] for i in face), Vector()) / len(face) for face in group]
        samples.append(corners + centres)
    boxes = [(np.min([list(p) for p in s], 0) - reach, np.max([list(p) for p in s], 0) + reach) for s in samples]
    held = {i for i, s in enumerate(samples) if min(p.z for p in s) < 0.03}
    frontier = list(held)

    def touches(a, b):
        if (boxes[a][0] > boxes[b][1]).any() or (boxes[b][0] > boxes[a][1]).any():
            return False
        near = any(trees[b].find_nearest(p, reach)[0] for p in samples[a]) or any(trees[a].find_nearest(p, reach)[0] for p in samples[b])
        return near or bool(trees[a].overlap(trees[b]))

    while frontier:
        a = frontier.pop()
        for b in range(len(groups)):
            if b not in held and touches(a, b):
                held.add(b)
                frontier.append(b)
    return [samples[i][0] for i in range(len(groups)) if i not in held]


def team_share(path):
    image = bpy.data.images.load(str(path))
    image.alpha_mode = "CHANNEL_PACKED"
    pixels = np.empty(image.size[0] * image.size[1] * 4, np.float32)
    image.pixels.foreach_get(pixels)
    return float((pixels.reshape(-1, 4)[:, 3] > 0.5).mean()), float(pixels.reshape(-1, 4)[:, :3].mean())


def at_size(points, look, own):
    spec = scale.LIBRARY["figures"][look]
    if "long" in spec:
        unit = scale.drawn(spec["long"]) / (max(p.y for p in points) - min(p.y for p in points))
    else:
        unit = scale.MAN / scale.LIBRARY["filed_man"]
    return [p * unit * own for p in points]


def gate_blockers(objects, faction, kind):
    """Sweep the ram and a mounted knight, each at the size it has in the game, through the open passage."""
    own = 1 / scale.grown(kind)
    trees = {}
    for name, obj in objects.items():
        if obj.type == "MESH":
            turn = Matrix.Rotation(math.radians(90 * LEAVES[name]), 4, "Z") if name in LEAVES else Matrix()
            trees[name] = BVHTree.FromPolygons(*world(obj, turn))
    blockers = []
    for unit in (f"ram_{faction}", "knight_crusader"):
        path = next(iter(sorted(UNITS.glob(f"{unit}*.glb"))), None)
        if path is None:
            blockers.append(f"no model for {unit}")
            continue
        before = set(bpy.data.objects)
        bpy.ops.import_scene.gltf(filepath=str(path))
        bpy.context.view_layer.update()
        points = [p for obj in set(bpy.data.objects) - before if obj.type == "MESH" for p in world(obj)[0]]
        points = at_size(points, unit.split("_")[0], own)
        for name, tree in trees.items():
            hits = [p for p in points if 0.03 < p.z < RIDER * own and tree.ray_cast(Vector((p.x, -3, p.z)), Vector((0, 1, 0)), 6)[0]]
            if hits:
                blockers.append(f"{unit} hits {name} at {len(hits)} points, x {min(p.x for p in hits):.2f}..{max(p.x for p in hits):.2f}, z up to {max(p.z for p in hits):.2f}")
    return blockers


def check(name, folder):
    kind, faction = name.rsplit("_", 1)
    half_x, half_y, budget, sites = LIMITS.get(kind, PIECE if kind in SMALL else TOWN)
    problems, counts = [], []
    for level in (0, 1, 2):
        path = folder / (f"{name}_lod{level}.glb" if level else f"{name}.glb")
        document = gltf_json(path)
        primitives = [p for mesh in document["meshes"] for p in mesh["primitives"]]
        counts.append(sum(document["accessors"][p["indices"]]["count"] // 3 for p in primitives))
        for semantic in ("NORMAL", "TANGENT", "TEXCOORD_0"):
            if any(semantic not in p["attributes"] for p in primitives):
                problems.append(f"LOD{level} lacks {semantic}")
        if len(primitives) != (3 if kind in GATES else 2 if kind == "noria" or kind.startswith("mill") else 1):
            problems.append(f"LOD{level} has {len(primitives)} primitives")
    if counts[0] > budget:
        problems.append(f"{counts[0]} triangles over budget {budget}")
    if counts[1] > max(LEAST / 0.45, counts[0] * 0.5) or counts[2] > max(LEAST / 0.18, counts[0] * 0.22):
        problems.append(f"weak LOD reduction {counts}")

    objects = load(folder / f"{name}.glb")
    vertices, faces = [], []
    for obj in objects.values():
        if obj.type == "MESH":
            v, f = world(obj)
            faces += [tuple(i + len(vertices) for i in face) for face in f]
            vertices += v
    low = [min(v[i] for v in vertices) for i in range(3)]
    high = [max(v[i] for v in vertices) for i in range(3)]
    over = max(-low[0] - half_x, high[0] - half_x, -low[1] - half_y, high[1] - half_y)
    if over > 0.012:
        problems.append(f"footprint exceeded by {over:.3f}: x {low[0]:.3f}..{high[0]:.3f}, y {low[1]:.3f}..{high[1]:.3f}")
    if low[2] < -BELOW_GROUND.get(kind, 0.08) or low[2] > 0.02:
        problems.append(f"base at z {low[2]:.3f}")
    # Joints buried in thicker walls are cut away by the bake, which leaves wider gaps between what is seen.
    adrift = loose(vertices, faces, 0.12 if kind in LANDMARKS else 0.05)
    if adrift:
        problems.append(f"{len(adrift)} loose pieces, e.g. " + ", ".join(f"({p.x:.2f}, {p.y:.2f}, {p.z:.2f})" for p in adrift[:4]))
    found = [n for n in objects if n.startswith("LaunchSite")]
    if len(found) < sites:
        problems.append(f"{len(found)} launch sites, need {sites}")

    # A mesh laid over the textures of an older bake wears them in the wrong places.
    made = [(folder / f"{name}{part}").stat().st_mtime for part in (".glb", "_basecolor_team.png", "_normal.png", "_orm.png")]
    if max(made) - min(made) > SAME_BAKE:
        problems.append("its mesh and its textures are not of one bake")
    share, brightness = team_share(folder / f"{name}_basecolor_team.png")
    if faction == "neutral":
        # A site's banner takes its holder's colour; one without a banner is fine too.
        pass
    elif kind in TEAM_FREE or kind.endswith(("_frame", "_burnt")):
        if share:
            problems.append(f"team mask {share:.2%} on a piece without cloth")
    elif share < (0.001 if "_stage" in kind else 0.004):
        problems.append(f"team mask only {share:.2%}")
    if brightness < 0.1:
        problems.append("base colour is black")
    for suffix in ("_orm.png", "_normal.png", ".png"):
        if not (folder / f"{name}{suffix}").exists():
            problems.append(f"missing {name}{suffix}")

    if kind.startswith("mill") and "Rotor" not in objects:
        problems.append("no node Rotor")
    if kind in ("wall_arm", "palisade_arm"):
        if abs(high[0] - 0.5) > 0.004 or abs(low[0]) > 0.02:
            problems.append(f"arm spans x {low[0]:.3f}..{high[0]:.3f}, not 0..0.5")
        if abs(low[1] + high[1]) > 0.02:
            problems.append("arm is not symmetric about X")
    if kind in GATES:
        missing = [leaf for leaf in LEAVES if leaf not in objects]
        problems += [f"no node {leaf}" for leaf in missing]
        if not missing:
            for leaf in LEAVES:
                x = abs(objects[leaf].matrix_world.translation.x)
                if x < scale.GATE_WIDTH / 2 / scale.grown(kind) * 0.9:
                    problems.append(f"{leaf} pivot at x {x:.2f} is not on its hinge")
            problems += gate_blockers(objects, faction, kind)
    size = " x ".join(f"{b - a:.2f}" for a, b in zip(low, high))
    print(f"{'FAIL' if problems else 'PASS'} {name}: {size}, triangles {counts}, team {share:.1%}, {len(found)} launch sites")
    for problem in problems:
        print(f"    FAIL {problem}")
    return not problems


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--dir", type=Path, default=ROOT / "assets" / "models_v2")
    parser.add_argument("--only")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else [])
    folder = args.dir / "buildings"
    results = [check(name, folder) for name in (args.only.split(",") if args.only else ASSETS)]
    if not all(results):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
