"""The owner's sheet: Holy City, villages and landmarks as a player sees them.

    blender -b --factory-startup -noaudio -t 8 -P scripts/art/sheet.py -- [--out DIR] [--only city_18,...]

Writes one 1920x1080 picture per panel and `sheet.png`, all of them on one page.
The number is the client's view size: 18 is where a player works, 45 where he
looks around.
"""

import argparse
import math
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import bpy
import numpy as np
from mathutils import Vector

import figures
import scenes
import studio
from preview import BAKED, MODELS

ROOT = Path(__file__).resolve().parents[2]
SIZE = (1920, 1080)
CORN, GREEN = (0.42, 0.29, 0.085), (0.13, 0.19, 0.045)
KINDS = {"olive": ("tree_olive", 3), "palm": ("tree_palm", 3), "cypress": ("tree_cypress", 3), "broadleaf": ("tree_broadleaf", 3), "cedar": ("tree_cedar", 3), "acacia": ("tree_acacia", 3), "shrub": ("prop_shrub", 4), "rock": ("prop_rock", 3), "boulder": ("prop_boulder", 3)}


class Set:
    """Things on the ground, each mesh built once."""

    def __init__(self):
        self.made, self.taken, self.random = {}, [], random.Random(5)

    def building(self, name, x, y, turn=0.0, clear=2.6):
        faction = name.rsplit("_", 1)[1]
        self.taken.append((x, y, clear))
        if name in self.made:
            for obj in self.made[name]:
                copy = obj.copy()
                copy.parent = None
                spin = bpy.data.objects.new("root", None)
                spin.location, spin.rotation_euler = (x, y, 0), (0, 0, math.radians(turn))
                bpy.context.scene.collection.objects.link(spin)
                bpy.context.scene.collection.objects.link(copy)
                copy.parent = spin
            return
        before = set(bpy.data.objects)
        studio.load(BAKED / f"{name}.glb", (x, y), math.radians(turn), studio.TEAM_COLORS[faction], BAKED / name)
        self.made[name] = [obj for obj in set(bpy.data.objects) - before if obj.type == "MESH"]

    def prop(self, name, x, y, turn=0.0, size=1.0, team="neutral"):
        key = (name, team)
        if key not in self.made:
            build, spec = MODELS[name]
            obj = figures.show(build(), (x, y), 0, studio.srgb(studio.TEAM_COLORS[team]), spec.get("tunic", 0.0), mirror=spec["folder"] == "units")
            self.made[key] = obj
        else:
            obj = self.made[key].copy()
            obj.location = (x, y, 0)
            bpy.context.scene.collection.objects.link(obj)
        obj.rotation_euler, obj.scale = (0, 0, math.radians(turn)), (size,) * 3

    def _flat(self, name, points, faces, z, color, stripes=0.0):
        """Worn or worked earth laid on the ground."""
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata([(x, y, z) for x, y in points], [], faces)
        obj = bpy.data.objects.new(name, mesh)
        bpy.context.scene.collection.objects.link(obj)
        made = bpy.data.materials.new(name)
        made.use_nodes = True
        nodes, links = made.node_tree.nodes, made.node_tree.links
        place, ramp = nodes.new("ShaderNodeNewGeometry"), nodes.new("ShaderNodeValToRGB")
        pattern = nodes.new("ShaderNodeTexWave" if stripes else "ShaderNodeTexNoise")
        pattern.inputs["Scale"].default_value = stripes or 1.6
        pattern.inputs["Distortion"].default_value = 0.6
        for element, at, k in zip(ramp.color_ramp.elements, (0.3, 0.7), (0.72, 1.15)):
            element.position, element.color = at, (*[c * k for c in color], 1)
        links.new(place.outputs["Position"], pattern.inputs["Vector"])
        links.new(pattern.outputs[1 if stripes else 0], ramp.inputs[0])
        links.new(ramp.outputs[0], nodes["Principled BSDF"].inputs["Base Color"])
        nodes["Principled BSDF"].inputs["Roughness"].default_value = 0.95
        mesh.materials.append(made)

    def road(self, a, b, width=0.9):
        """Beaten track with ragged edges and a slow wander."""
        a, b = Vector(a), Vector(b)
        along, count = (b - a).normalized(), max(2, round((b - a).length / 0.35))
        side, phase, points = Vector((-along.y, along.x)), self.random.uniform(0, 6), []
        for i in range(count + 1):
            t = i / count
            middle = a.lerp(b, t) + side * math.sin(t * math.pi) * math.sin(t * 7 + phase) * 0.9
            for way in (-1, 1):
                points.append(tuple(middle + side * way * width / 2 * self.random.uniform(0.75, 1.15)))
            if i % 3 == 0:
                self.taken.append((*middle, width * 0.5))
        self._flat("road", points, [(2 * i, 2 * i + 2, 2 * i + 3, 2 * i + 1) for i in range(count)], 0.006 + 0.001 * self.random.random(), (0.36, 0.28, 0.16))

    def field(self, x, y, wide, long, color):
        self.taken.append((x, y, max(wide, long) * 0.62))
        self._flat("field", [(x - wide / 2, y - long / 2), (x + wide / 2, y - long / 2), (x + wide / 2, y + long / 2), (x - wide / 2, y + long / 2)], [(0, 1, 2, 3)], 0.004, color, stripes=1.1)
        for i in range(round(wide / 1.5)):
            self.prop(f"drywall_{1 + i % 3}", x - wide / 2 + 0.75 + i * 1.5, y - long / 2, 0)
        for i in range(round(long / 1.5)):
            self.prop(f"hedge_{1 + i % 3}", x + wide / 2, y - long / 2 + 0.75 + i * 1.5, 90)

    def free(self, x, y, room=0.6):
        return all(math.hypot(x - a, y - b) > r + room for a, b, r in self.taken)

    def grove(self, kind, x, y, count, spread):
        stem, variants = KINDS[kind]
        for _ in range(count):
            a, r = self.random.uniform(0, math.tau), spread * math.sqrt(self.random.random())
            px, py = x + math.cos(a) * r, y + math.sin(a) * r
            if self.free(px, py):
                self.prop(f"{stem}_{self.random.randint(1, variants)}", px, py, self.random.uniform(0, 360), self.random.uniform(0.85, 1.15))

    def orchard(self, x, y, columns, rows, step=1.5, kind="olive"):
        for i in range(columns):
            for j in range(rows):
                px, py = x + i * step, y + j * step
                if self.free(px, py, 0.3):
                    self.prop(f"{KINDS[kind][0]}_{1 + (i * 2 + j) % 3}", px, py, (i * 77 + j * 131) % 360, self.random.uniform(0.85, 1.0))

    def countryside(self, half, count):
        for _ in range(count):
            x, y = (self.random.uniform(-half, half) for _ in range(2))
            kind = self.random.choices(("shrub", "rock", "olive", "broadleaf", "cypress", "boulder"), (9, 5, 3, 2, 1, 1))[0]
            self.grove(kind, x, y, 3 if kind in ("shrub", "olive", "broadleaf") else 1, 1.6)

    def folk(self, x, y, count, spread, side="neutral"):
        crowd = ["crowd_haggle", "crowd_gathering", "crowd_porters", "crowd_shoppers"]
        for i in range(count):
            a = i * 2.4
            team = "ayyubid" if i % 2 else "crusader"
            self.prop(f"{crowd[i % 4]}_{team}", x + math.cos(a) * spread, y + math.sin(a) * spread, i * 95, team=side)


def holy_city(ground):
    for piece, x, y, turn in scenes.layout():
        ground.building(f"{piece}_neutral", x, y, turn, 0)
    ground.taken.append((0, 0, 7.6))
    for x, y in ((0, -1), (1, 0), (0, 1), (-1, 0)):
        ground.road((x * 6.6, y * 6.6), (x * 46, y * 46), 1.15)
    for i, a in enumerate((-90, -88, 0, 180)):
        ground.folk(math.cos(math.radians(a)) * 8.4 + i * 0.3, math.sin(math.radians(a)) * 8.4 - i * 0.4, 2, 0.7)
    ground.prop("cart_grain_crusader", 1.2, -9.6, 200)
    ground.prop("camel_bales", -1.4, -9.2, 160)
    ground.prop("camel_jars", -2.5, -9.9, 165)
    ground.orchard(-15.5, 4.0, 4, 3)
    ground.orchard(5.5, 11.0, 4, 3)
    ground.grove("cypress", 8.2, -9.6, 7, 1.7)
    ground.grove("palm", -8.6, 9.6, 9, 1.8)


def region(ground):
    holy_city(ground)
    for name, x, y, turn in (("village_a", -21, 9, 20), ("village_b", 20, 14, -30), ("village_c", 18, -13, 10), ("khan", -19, -13, 0), ("well", -11, -14, 0), ("spring", 9, 19, 0), ("post", 3, -17, 0), ("ruin_temple", -7, 18, 15), ("ruin_fort", 29, 1, 0), ("ruin_aqueduct", -29, -2, 80)):
        ground.building(f"{name}_neutral", x, y, turn, 3.2)
    ground.road((0, 11), (-18, 9))
    ground.road((11, 0), (18, 11))
    ground.road((0, -10), (16, -13))
    ground.road((-1, -13), (-16, -13))
    for x, y, wide, long, color in ((-14.5, 14.5, 6, 4.5, CORN), (-22, 3.4, 4.5, 6, GREEN), (18.8, 3.6, 4.5, 4.5, GREEN), (12.8, -5.2, 4.5, 4.5, CORN), (-12.5, -6.8, 6, 4.5, GREEN), (10.5, -18.5, 6, 6, CORN), (-9.5, -19, 6, 4.5, CORN), (25, 7.5, 4.5, 4.5, CORN)):
        ground.field(x, y, wide, long, color)
    ground.orchard(-27, 13, 4, 4)
    ground.orchard(23, -11, 4, 3)
    ground.countryside(44, 300)


def villages(ground):
    for i, name in enumerate(("village_a", "village_b", "village_c")):
        x, y = (i - 1) * 7.6 * 0.707, (i - 1) * 7.6 * 0.707
        ground.building(f"{name}_neutral", x, y, 0, 3.0)
        ground.folk(x + 2.6, y - 2.7, 1, 0.3)
        ground.prop(f"laundry_{1 + i % 2}", x - 1.2, y - 3.2, 10)
        ground.prop(f"chicken_{1 + i}", x + 1.0, y - 3.1, 60)
        ground.prop(("cat_1", "dog_1", "cat_3")[i], x + 3.1, y - 1.2, 200)
        ground.prop(f"handcart_{1 + i}", x + 3.1, y + 0.8, 160)
    ground.road((-16, -10), (-6.5, -9.2))
    ground.road((-6.5, -9.2), (4.5, -3.2))
    ground.road((4.5, -3.2), (12, 0.2))
    ground.road((12, 0.2), (30, -1.5))
    for x, y, wide, long, color in ((-5.5, 4.0, 6, 4.5, CORN), (-12.5, -1.0, 6, 4.5, GREEN), (2.8, 8.6, 6, 4.5, GREEN), (6.5, -9.0, 6, 4.5, CORN), (14, -6.0, 6, 4.5, GREEN), (13, 9, 4.5, 6, CORN)):
        ground.field(x, y, wide, long, color)
    ground.orchard(-2.5, -14.5, 5, 3)
    ground.orchard(-13.5, 5.2, 4, 4)
    ground.orchard(16.5, 1.5, 3, 4)
    ground.grove("cypress", -10.5, -7.4, 6, 1.1)
    ground.countryside(30, 130)


def villages_far(ground):
    for i in range(9):
        a = i * 2.4
        r = 5.2 + 8.2 * math.sqrt(i)
        x, y = (math.cos(a) * r, math.sin(a) * r) if i else (0, 0)
        ground.building(f"village_{'abc'[i % 3]}_neutral", x, y, i * 40, 3.0)
        ground.road((x, y - 2.8), (math.cos(a + 2.4) * (r + 4), math.sin(a + 2.4) * (r + 4)))
        ground.field(x - 6.0, y + 1.0, 4.5, 4.5, CORN if i % 2 else GREEN)
        ground.orchard(x + 3.6, y - 1.5, 3, 3)
        ground.folk(x + 2.2, y - 3.0, 1, 0.3)
    ground.countryside(44, 280)


LANDMARKS = [["khan_neutral", "ruin_temple_neutral", "ruin_aqueduct_neutral", "ruin_fort_neutral"], ["well_neutral", "spring_neutral", "post_neutral", "cathedral_crusader", "madrasa_ayyubid"]]


def landmarks(ground):
    right, up = studio.screen_axes(0.0)
    for row, names in enumerate(LANDMARKS):
        across = -(len(names) - 1) / 2
        for i, name in enumerate(names):
            at = right * (across + i) * (6.6 if row == 0 else 5.6) + up * (4.0 - row * 8.2)
            ground.building(name, at.x, at.y, 0, 3.0)
            foot = at - up * (3.7 if name.startswith(("cath", "madr", "khan")) else 3.0)
            studio.label(name.rsplit("_", 1)[0].replace("_", " "), (foot.x, foot.y), 0.62)
    ground.countryside(32, 110)


def landmarks_far(ground):
    spots = [("cathedral_crusader", -9, 7), ("madrasa_ayyubid", 10, -8), ("khan_neutral", 1, 1), ("well_neutral", -10, -7), ("spring_neutral", 13, 7), ("post_neutral", 3, -14), ("ruin_temple_neutral", -20, 1), ("ruin_aqueduct_neutral", 3, 15), ("ruin_fort_neutral", 21, 0),
             ("cathedral_stage1_crusader", -17, 14), ("cathedral_stage2_crusader", -3, 21), ("madrasa_stage1_ayyubid", 12, -20), ("madrasa_stage2_ayyubid", 22, -13)]
    for name, x, y in spots:
        ground.building(name, x, y, 0, 3.3)
        ground.folk(x + 2.4, y - 3.2, 1, 0.3, name.rsplit("_", 1)[1])
    scenes.bridge("neutral", Vector((-20, -14, 0)), lambda name, at, yaw=0.0, z=0.0: ground.building(name, *at, math.degrees(yaw), 2.2), None)
    ground.countryside(44, 300)


PANELS = {
    "city_18": (region, 18, "Holy City, view 18"), "city_45": (region, 45, "Holy City and its country, view 45"),
    "villages_18": (villages, 18, "Villages, view 18"), "villages_45": (villages_far, 45, "Villages, view 45"),
    "landmarks_18": (landmarks, 18, "Landmarks, view 18"), "landmarks_45": (landmarks_far, 45, "Landmarks, view 45"),
}


def caption(camera, text):
    curve = bpy.data.curves.new("caption", "FONT")
    curve.body, curve.size = text, 0.030
    material = bpy.data.materials.new("caption")
    material.use_nodes = True
    nodes = material.node_tree.nodes
    glow = nodes.new("ShaderNodeEmission")
    glow.inputs[0].default_value, glow.inputs[1].default_value = (0.95, 0.90, 0.78, 1), 1.4
    material.node_tree.links.new(glow.outputs[0], nodes["Material Output"].inputs[0])
    curve.materials.append(material)
    obj = bpy.data.objects.new("caption", curve)
    obj.parent, obj.location = camera, (-0.62, 0.325, -1.0)
    obj.visible_shadow = False
    bpy.context.scene.collection.objects.link(obj)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, default=ROOT / "assets" / "models_v2" / "sheet")
    parser.add_argument("--only", default=",".join(PANELS))
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else [])
    folder = args.out.resolve()
    folder.mkdir(parents=True, exist_ok=True)
    for name in args.only.split(","):
        stage, view, title = PANELS[name]
        studio.reset(SIZE, 128)
        studio.ground((0.20, 0.165, 0.085))
        stage(Set())
        camera = studio.camera(Vector((0, 0, 0.5)), view)
        caption(camera, title)
        studio.render(folder / f"{name}.png")
        print(f"MADE {name}")
    parts = [folder / f"{name}.png" for name in PANELS]
    if not all(part.exists() for part in parts):
        return
    page = np.ones((SIZE[1] * 3, SIZE[0] * 2, 4), np.float32)
    for i, part in enumerate(parts):
        image = bpy.data.images.load(str(part))
        pixels = np.empty(SIZE[0] * SIZE[1] * 4, np.float32)
        image.pixels.foreach_get(pixels)
        row, column = 2 - i // 2, i % 2
        page[row * SIZE[1] : (row + 1) * SIZE[1], column * SIZE[0] : (column + 1) * SIZE[0]] = pixels.reshape(SIZE[1], SIZE[0], 4)
    out = bpy.data.images.new("sheet", SIZE[0] * 2, SIZE[1] * 3, alpha=False)
    out.pixels.foreach_set(page.ravel())
    out.filepath_raw, out.file_format = str(folder / "sheet.png"), "PNG"
    out.save()


if __name__ == "__main__":
    main()
