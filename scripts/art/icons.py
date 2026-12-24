"""Pictures for the interface.

    blender -b --factory-startup -noaudio -t 8 -P scripts/art/icons.py -- [--only prefix,prefix] [--portraits] [--missing] [--out DIR]

Without `--portraits`: one 256 px icon beside every figure and prop, framed and
lit like the building icons, cut out on transparency. A walking kind gets one
icon, `units/<kind>.png`, from its first variant.

With it: `portraits/<kind>.png`, 512 px on the realm's cloth, and
`portraits/<kind>_cut.png`, the same without the cloth.
"""

import argparse
import math
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import bpy
import numpy as np
from mathutils import Matrix, Vector

import figures
import studio
from people import roster
from people.body import BRASS, CREAM, DYED, HIDE, STEEL, Person
from people.life import pose
from sculpt import CLOTH, LEATHER, MAIL, METAL, SKIN, TEAM, Sculpt, linear
from sculptures import catalogue

ROOT = Path(__file__).resolve().parents[2]


def frame(camera, room=1.08):
    """Centre an orthographic camera on everything in the scene."""
    points = [obj.matrix_world @ v.co for obj in bpy.data.objects if obj.type == "MESH" for v in obj.data.vertices]
    turn = camera.rotation_euler.to_matrix()
    flat = [turn.transposed() @ p for p in points]
    (x0, x1), (y0, y1) = ((min(p[i] for p in flat), max(p[i] for p in flat)) for i in (0, 1))
    camera.data.type, camera.data.sensor_fit = "ORTHO", "AUTO"
    camera.data.ortho_scale = max(x1 - x0, y1 - y0) * room
    depth = max(p.z for p in flat) + 5
    camera.location = turn @ Vector(((x0 + x1) / 2, (y0 + y1) / 2, depth))


def side_of(name):
    return next((side for side in ("crusader", "ayyubid") if side in name.split("_")), "neutral")


def icon(build, spec, name, path):
    studio.reset((256, 256), 96, transparent=True)
    walks = spec["folder"] == "units"
    figures.show(build(), (0, 0), math.radians(64 if name.startswith(("camel", "ox")) else 18 if walks else 28), studio.srgb(studio.TEAM_COLORS[side_of(name)]), spec.get("tunic", 0.0), mirror=walks)
    bpy.context.view_layer.update()
    frame(studio.camera(Vector((0, 0, 0.5)), 10))
    studio.render(path)


# -- portraits ------------------------------------------------------------

UPRIGHT = {"ArmR": (34, 12), "ForearmR": (58, 0), "WeaponR": (-88, -10), "ArmL": (12, 10), "ForearmL": (54, 0, 20)}
HOLDS = {
    "sword": {"ArmR": (30, 14), "ForearmR": (72, 0), "WeaponR": (-98, 14), "ArmL": (14, 12), "ForearmL": (62, 0, 12)},
    "sabre": {"ArmR": (30, 14), "ForearmR": (72, 0), "WeaponR": (-98, 14), "ArmL": (14, 12), "ForearmL": (62, 0, 12)},
    "bow": {"ArmL": (46, 6), "ForearmL": (28, 0), "WeaponL": (-74, 0), "ArmR": (8, 8), "ForearmR": (40, 0, 20)},
    "horse_bow": {"ArmL": (46, 6), "ForearmL": (28, 0), "WeaponL": (-74, 0), "ArmR": (8, 8), "ForearmR": (40, 0, 20)},
    "crossbow": {"ArmR": (26, 6), "ForearmR": (66, 0, 26), "ArmL": (40, 2), "ForearmL": (52, 0, 30), "WeaponL": (-52, 0)},
    "pot": {"ArmR": (52, 16), "ForearmR": (64, 0), "WeaponR": (-100, 0), "ArmL": (8, 10), "ForearmL": (30, 0)},
    "tool": {"ArmR": (10, 8), "ForearmR": (24, 0), "ArmL": (18, 8), "ForearmL": (62, 0, 40)},
}


def _king(_n):
    """The crusader commander with his helm off, so there is a face to know him by."""
    m = Person("commander_crusader_portrait", 0.99, 4)
    m.hair = linear(0x7A5228)
    roster._knight_dress(m, BRASS)
    m.face(beard=1.0, hair=False)
    m.coif()
    m.crown(1.058, 0.094)
    m.cape(TEAM, trim=CREAM, wide=0.25)
    m.sword(0.62)
    return m


def _sultan(_n):
    m = Person("commander_ayyubid_portrait", 0.99, 2)
    m.hair = linear(0x1F1612)
    m.legs(CREAM, HIDE)
    m.torso(DYED, bulk=1.05)
    m.scales(BRASS, lace=STEEL, bulk=1.07)
    m.sash(CREAM, bulk=1.08)
    m.arms(DYED, cuff=BRASS, bulk=1.12)
    m.face(beard=1.15)
    m.turban(CREAM, 1.16, cone=(BRASS, METAL, 0.12))
    m.plume(1.225, TEAM, 0.16)
    m.cape(linear(0xE0AE3C), trim=TEAM, wide=0.25)
    m.sword(0.62, curved=True)
    return m


FACES = {"commander_crusader": _king, "commander_ayyubid": _sultan}
# Rank and file behind the man in front: (across, back, turn, variant).
RANKS = [(-0.42, 0.42, 6, 2), (0.44, 0.50, -4, 3), (0.02, 0.95, 2, 4), (-0.85, 0.95, 8, 1), (0.90, 1.05, -8, 2)]


def weave(material, surface):
    """What the client's shader draws from the class: threads, rings, grain."""
    nodes, links = material.node_tree.nodes, material.node_tree.links
    shader = nodes["Principled BSDF"]
    place, bump, tint, spread = nodes.new("ShaderNodeTexCoord"), nodes.new("ShaderNodeBump"), nodes.new("ShaderNodeVectorMath"), nodes.new("ShaderNodeMapRange")
    if surface == MAIL:
        pattern, share, deep, dark = nodes.new("ShaderNodeTexVoronoi"), 0.9, 0.0035, 0.45
        pattern.inputs["Scale"].default_value, pattern.inputs["Randomness"].default_value = 95, 0.15
    else:
        pattern = nodes.new("ShaderNodeTexNoise")
        scale, share, deep, dark = {METAL: (30, 0.25, 0.002, 0.88), LEATHER: (120, 0.5, 0.002, 0.78), SKIN: (150, 0.10, 0.001, 0.95)}.get(surface, (190, 0.6, 0.0022, 0.72))
        pattern.inputs["Scale"].default_value, pattern.inputs["Detail"].default_value = scale, 3
        if surface in (CLOTH, 0):
            stretch = nodes.new("ShaderNodeMapping")
            stretch.inputs["Scale"].default_value = (1.0, 1.0, 0.35)
            links.new(place.outputs["Object"], stretch.inputs[0])
            links.new(stretch.outputs[0], pattern.inputs["Vector"])
    if not pattern.inputs["Vector"].links:
        links.new(place.outputs["Object"], pattern.inputs["Vector"])
    bump.inputs["Strength"].default_value, bump.inputs["Distance"].default_value = share, deep
    links.new(pattern.outputs[0], bump.inputs["Height"])
    links.new(bump.outputs[0], shader.inputs["Normal"])
    color = shader.inputs["Base Color"].links[0].from_socket
    tint.operation = "SCALE"
    spread.inputs[1].default_value, spread.inputs[2].default_value = (0.0, 0.6) if surface == MAIL else (0.3, 0.7)
    spread.inputs[3].default_value, spread.inputs[4].default_value = (1.1, dark) if surface == MAIL else (dark, 1.1)
    links.new(pattern.outputs[0], spread.inputs[0])
    links.new(color, tint.inputs[0])
    links.new(spread.outputs[0], tint.inputs["Scale"])
    links.new(tint.outputs[0], shader.inputs["Base Color"])


def light(at, target, energy, color, size):
    data = bpy.data.lights.new("lamp", "AREA")
    data.energy, data.color, data.size = energy, color, size
    lamp = bpy.data.objects.new("lamp", data)
    lamp.location, lamp.rotation_euler = at, (Vector(target) - Vector(at)).to_track_quat("-Z", "Y").to_euler()
    bpy.context.scene.collection.objects.link(lamp)


def cloth(side, size):
    """Hanging in the realm's colour behind the sitter, lit from the upper left."""
    y, x = np.mgrid[1:-1:size * 1j, -1:1:size * 1j]
    base = np.array(studio.srgb(studio.TEAM_COLORS[side]))
    folds = 0.5 + 0.5 * np.sin(x * 9 + 0.9 * np.sin(x * 4.3 + 1) + 0.25 * y)
    glow = np.exp(-((x + 0.25) ** 2 + (y - 0.35) ** 2) * 1.1)
    k = (0.07 + 0.42 * glow) * (0.62 + 0.38 * folds)
    grain = np.random.default_rng(7).normal(1, 0.025, (size, size))
    warm = np.array([1.0, 0.72, 0.36]) * 0.05 * glow[..., None]
    return base * (k * grain)[..., None] + warm


def encoded(rgb):
    rgb = np.clip(rgb, 0, 1)
    return np.where(rgb <= 0.0031308, rgb * 12.92, 1.055 * np.maximum(rgb, 1e-6) ** (1 / 2.4) - 0.055)


def portrait(kind, spec, folder):
    scene = studio.reset((512, 512), 160, transparent=True)
    for obj in list(bpy.data.objects):
        bpy.data.objects.remove(obj)
    scene.world.node_tree.nodes["Background"].inputs[1].default_value = 0.28
    side = side_of(kind)
    team, alone = studio.srgb(studio.TEAM_COLORS[side]), kind.startswith(("commander", "captain", "bearer", "chaplain", "imam"))
    hold = HOLDS.get(spec["motion"], UPRIGHT)
    make = FACES.get(kind, spec["build"])
    Sculpt.coarse = 2.0
    try:
        ranks = [(0, 0, 24, 1)] + ([] if alone else RANKS)
        for x, back, turn, n in ranks:
            person = make(1 + (n - 1) % spec["variants"]).finish()
            pose(person, hold)
            if person.mounted and x:
                x, back = x * 1.7, back * 1.6
            # The client mirrors its people; here they are shown as sculpted, face to the camera at -y.
            figures.show(person, (x, back), math.radians(turn), team, spec["tunic"], mirror=False)
        for made in bpy.data.materials:
            if made.name.startswith("surface"):
                weave(made, int(made.name[7:]))
    finally:
        Sculpt.coarse = 1.0
    unit = person.unit
    lift = 0.64 * unit if person.mounted else 0.0
    head = Vector((0, 0, 0.98 * unit + lift))
    if alone:
        aim, away, wide = head + Vector((0.03, 0, -0.03)), 2.8, 0.80
    else:
        aim, away, wide = head + Vector((0.03, 0, -0.13 if not person.mounted else -0.22)), 3.2, 1.06 if not person.mounted else 1.75
    data = bpy.data.cameras.new("camera")
    data.angle = 2 * math.atan(wide / 2 / away)
    data.dof.use_dof, data.dof.focus_distance, data.dof.aperture_fstop = True, away - 0.08, 0.9 if alone else 0.35
    camera = bpy.data.objects.new("camera", data)
    camera.location = aim + Vector((0.10, -away, 0.16 if alone else 0.34))
    camera.rotation_euler = (aim - camera.location).to_track_quat("-Z", "Y").to_euler()
    scene.collection.objects.link(camera)
    scene.camera = camera
    light(aim + Vector((-1.5, -1.7, 1.5)), aim, 62, (1.0, 0.86, 0.68), 0.7)
    light(aim + Vector((1.7, -1.2, 0.2)), aim, 9, (0.65, 0.78, 1.0), 1.6)
    light(aim + Vector((1.1, 1.5, 1.1)), aim, 55, (1.0, 0.80, 0.55), 0.5)
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / f"{kind}_cut.png"
    studio.render(path)
    image = bpy.data.images.load(str(path))
    pixels = np.empty(512 * 512 * 4, np.float32)
    image.pixels.foreach_get(pixels)
    cut = pixels.reshape(512, 512, 4)
    behind = encoded(cloth(side, 512))[::-1]
    whole = np.ones_like(cut)
    whole[..., :3] = cut[..., :3] * cut[..., 3:] + behind * (1 - cut[..., 3:])
    out = bpy.data.images.new(kind, 512, 512, alpha=False)
    out.pixels.foreach_set(whole.astype(np.float32).ravel())
    out.filepath_raw, out.file_format = str(folder / f"{kind}.png"), "PNG"
    out.save()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--only")
    parser.add_argument("--portraits", action="store_true")
    parser.add_argument("--missing", action="store_true")
    parser.add_argument("--out", type=Path, default=ROOT / "assets" / "models_v2")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else [])
    prefixes = tuple(args.only.split(",")) if args.only else ("",)
    if args.portraits:
        for kind, spec in roster.KINDS.items():
            if kind.startswith(prefixes):
                portrait(kind, spec, args.out.resolve() / "portraits")
                print(f"MADE portrait {kind}")
        return
    for name, build, spec in catalogue():
        if "_lod" in name or not name.startswith(prefixes):
            continue
        if "variants" in spec:
            name, number = name.rsplit("_", 1)
            if number != "1":
                continue
        path = args.out.resolve() / spec["folder"] / f"{name}.png"
        if args.missing and path.exists():
            continue
        icon(build, spec, name, path)
        print(f"MADE icon {name}")


if __name__ == "__main__":
    main()
