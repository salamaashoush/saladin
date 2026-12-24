"""Contact sheet of vertex-coloured models, dyed the way the client dyes them.

    blender -b --factory-startup -noaudio -t 8 -P scripts/art/figures.py -- --out FILE --only prefix,prefix [--view 3] [--turn 25] [--columns 8] [--spacing 1.1]
"""

import argparse
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import bpy
from mathutils import Vector

import studio
from sculpt import CLOTH, LEATHER, MAIL, METAL
from sculptures import catalogue

ROUGH = {METAL: (0.42, 0.75), MAIL: (0.55, 0.55), LEATHER: (0.65, 0.0)}


def material(surface):
    name = f"surface{surface}"
    made = bpy.data.materials.get(name)
    if made:
        return made
    made = bpy.data.materials.new(name)
    made.use_nodes = True
    nodes, links = made.node_tree.nodes, made.node_tree.links
    color = nodes.new("ShaderNodeVertexColor")
    color.layer_name = "Col"
    shader = nodes["Principled BSDF"]
    links.new(color.outputs[0], shader.inputs["Base Color"])
    shader.inputs["Roughness"].default_value, shader.inputs["Metallic"].default_value = ROUGH.get(surface, (0.9, 0.0))
    return made


def dyed(color, surface, part, height, team, tunic):
    if min(color) > 0.999:
        return team
    share = 0.0
    if surface == CLOTH and part in ("Body", "RiderBody", "LegL", "LegR") and 0.33 < height < 0.87:
        share = tunic
    elif surface == CLOTH and part in ("ArmL", "ArmR"):
        share = tunic * 0.8
    if not share:
        return color
    light = min(1.0, sum(color) / 3 / 0.40)
    return tuple(c * (1 - share) + t * light * share for c, t in zip(color, team))


def show(figure, at, turn, team, tunic, z=0.0, mirror=True):
    """`mirror` as the client does to everyone who walks or rides, and to nothing else."""
    x, order = (-1, -1) if mirror else (1, 1)
    rider = getattr(figure, "mounted", False)
    points, faces, colors, kinds = [], [], [], []
    for part, own, shapes, tints, surface in figure.pieces:
        base = len(points)
        points += [(x * p[0] * figure.unit, -p[2] * figure.unit, p[1] * figure.unit) for p in own]
        lift = 0.64 if rider else 0.0
        dye = tunic if not (rider and part == "Body") else 0.0
        colors += [dyed(c, surface, part, p[1] - lift, team, dye) for c, p in zip(tints, own)]
        faces += [tuple(base + i for i in f[::order]) for f in shapes]
        kinds += [surface] * len(shapes)
    mesh = bpy.data.meshes.new(figure.name)
    mesh.from_pydata(points, [], faces)
    layer = mesh.color_attributes.new("Col", "FLOAT_COLOR", "POINT")
    for i, c in enumerate(colors):
        layer.data[i].color = (*c, 1)
    used = sorted(set(kinds))
    for kind in used:
        mesh.materials.append(material(kind))
    for polygon, kind in zip(mesh.polygons, kinds):
        polygon.material_index = used.index(kind)
    mesh.shade_smooth()
    mesh.set_sharp_from_angle(angle=math.radians(48))
    obj = bpy.data.objects.new(figure.name, mesh)
    obj.location, obj.rotation_euler = (at[0], at[1], z), (0, 0, turn)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--only", required=True)
    parser.add_argument("--view", type=float, default=3.0)
    parser.add_argument("--turn", type=float, default=0.0)
    parser.add_argument("--columns", type=int, default=8)
    parser.add_argument("--spacing", type=float, default=0.8)
    parser.add_argument("--deep", type=float, default=1.35)
    parser.add_argument("--level", type=int, default=0, help="detail level of the models that have several")
    parser.add_argument("--size", default="1920x1080")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :])
    studio.reset(tuple(int(v) for v in args.size.split("x")), 64)
    studio.ground((0.24, 0.20, 0.12))
    right, up = studio.screen_axes(0.0)
    wanted = []
    for prefix in args.only.split(","):
        suffix = f"_lod{args.level}" if args.level else ""
        wanted += [item for item in catalogue() if item[0].startswith(prefix) and item[0].endswith(suffix) and (suffix or "_lod" not in item[0])]
    rows = math.ceil(len(wanted) / args.columns)
    facing = math.atan2(-up.x * -1, up.y * -1) + math.pi
    for i, (name, build, spec) in enumerate(wanted):
        column, row = i % args.columns, i // args.columns
        width = min(args.columns, len(wanted) - row * args.columns)
        at = right * (column - (width - 1) / 2) * args.spacing - up * (row - (rows - 1) / 2) * args.spacing * args.deep
        team = studio.srgb(studio.TEAM_COLORS["ayyubid" if "ayyubid" in name else "crusader"])
        show(build(), at, facing + math.radians(args.turn), team, spec.get("tunic", 0.0), mirror=spec["folder"] == "units")
    studio.camera(Vector((0, 0, 0.5)), args.view, 0.0)
    studio.render(args.out)


if __name__ == "__main__":
    main()
