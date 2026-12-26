"""Bake kit assets to game files.

    blender -b --factory-startup -noaudio -t 8 -P scripts/art/bake.py -- [--only a,b] [--out dir]

Each asset becomes, in <out>/buildings:
    <name>.glb, <name>_lod1.glb, <name>_lod2.glb   triangulated, with tangents
    <name>_basecolor_team.png                      sRGB, alpha = team mask
    <name>_normal.png, <name>_orm.png              linear
    <name>.png                                     256 px icon
All three detail levels share one texture set.
"""

import argparse
import math
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

import measure
import studio
from assets import ASSETS
from kit import CLOTH, METAL, WOOD

ROOT = Path(__file__).resolve().parents[2]
RESOLUTION = {name: 2048 for name in ("keep", "keep_low", "keep_high", "great_tower", "sanctuary", "cathedral", "madrasa")}
SMALL = ("wall", "wall_arm", "wall_top", "wall_rise", "wall_side_low", "wall_side_high", "wall_end_low", "wall_end_high", "wall_broken_low", "wall_broken_high", "wall_side_low_b", "wall_side_low_c", "wall_side_high_b", "wall_side_high_c", "wall_corner_low", "wall_corner_high", "wall_inner_low", "wall_inner_high", "wall_side_low_damaged", "wall_side_high_damaged", "wall_top_damaged", "stair_low", "stair_high", "breach", "palisade", "palisade_arm", "stakes", "postern", "gallery", "spoil")
SUPERSAMPLE = 2
# Pieces this plain have nothing left to collapse.
FLAT = 12
# A coarser mesh of fewer triangles than this saves the card nothing and costs a
# wall its battlements, so the finer one serves in its place.
LEAST = 350
CAGE, REACH = 0.045, 0.13
ROUGHNESS = {WOOD: 0.80, METAL: 0.42, CLOTH: 0.92}


def kind(name):
    return name.rsplit("_", 1)[0]


def atlas_size(kind):
    if kind.endswith(("_frame", "_burnt")):
        return 1024 if kind.startswith(("keep", "great_tower")) else 512
    return 512 if kind in SMALL or kind in ("plot_1", "plot_2") else RESOLUTION.get(kind, 1024)


def select(*objects):
    bpy.ops.object.select_all(action="DESELECT")
    for obj in objects:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = objects[0]


def triangles(obj):
    obj.data.calc_loop_triangles()
    return len(obj.data.loop_triangles)


def drop_unseen(obj):
    """Remove body faces no camera above the horizon can see: buried, interior, undersides."""
    tree = BVHTree.FromObject(obj, bpy.context.evaluated_depsgraph_get())
    directions = []
    for i in range(200):
        z, a = 0.10 + 0.90 * (i + 0.5) / 200, i * 2.39996
        r = math.sqrt(1 - z * z)
        directions.append(Vector((r * math.cos(a), r * math.sin(a), z)))
    mesh = bmesh.new()
    mesh.from_mesh(obj.data)
    part = mesh.faces.layers.int["part"]
    doomed = []
    for face in mesh.faces:
        if face[part]:
            continue
        centre, corners = face.calc_center_median(), [v.co for v in face.verts]
        points = [centre] + [c.lerp(centre, 0.12) for c in corners]
        if face.calc_area() > 0.03:
            rim = [a.lerp(b, k / 8) for a, b in zip(corners, corners[1:] + corners[:1]) for k in range(8)]
            points += [centre.lerp(p, w) for p in rim for w in (0.3, 0.5, 0.7, 0.85, 0.97)]
        facing = [d for d in directions if d.dot(face.normal) > 0.02]
        if not any(tree.ray_cast(p + face.normal * 0.004, d)[0] is None for p in points for d in facing):
            doomed.append(face)
    bmesh.ops.delete(mesh, geom=doomed, context="FACES")
    bmesh.ops.triangulate(mesh, faces=mesh.faces)
    mesh.to_mesh(obj.data)
    mesh.free()


def unwrap(obj, resolution):
    for layer in list(obj.data.uv_layers):
        obj.data.uv_layers.remove(layer)
    obj.data.uv_layers.new(name="UVMap")
    select(obj)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=math.radians(50), island_margin=0, area_weight=0.3)
    bpy.ops.uv.average_islands_scale()
    bpy.ops.uv.pack_islands(margin_method="FRACTION", margin=2.0 / resolution, rotate=True, rotate_method="ANY", shape_method="CONCAVE")
    bpy.ops.object.mode_set(mode="OBJECT")


def source_material(detailed):
    """Material on the detailed mesh; returns a switch that selects what the emission carries."""
    material = bpy.data.materials.new("source")
    material.use_nodes = True
    tree = material.node_tree
    nodes, links = tree.nodes, tree.links
    shader, output = nodes["Principled BSDF"], nodes["Material Output"]

    def node(name, *inputs, operation=None):
        made = nodes.new(f"ShaderNode{name}")
        if operation:
            made.operation = operation
        for i, value in enumerate(inputs):
            if isinstance(value, (int, float)):
                made.inputs[i].default_value = value
            elif value is not None:
                links.new(value, made.inputs[i])
        return made.outputs[0]

    position = nodes.new("ShaderNodeNewGeometry").outputs["Position"]

    def grain(scale):
        made = nodes.new("ShaderNodeTexNoise")
        made.inputs["Scale"].default_value, made.inputs["Detail"].default_value = scale, 4
        links.new(position, made.inputs["Vector"])
        return made.outputs[0]

    def spread(value, low, high):
        return node("MapRange", value, 0.3, 0.7, low, high)

    color = nodes.new("ShaderNodeVertexColor")
    color.layer_name = "Col"
    surface = nodes.new("ShaderNodeAttribute")
    surface.attribute_name = "surface"
    weather = node("Math", spread(grain(6), 0.91, 1.08), spread(grain(34), 0.93, 1.06), operation="MULTIPLY")
    worn = nodes.new("ShaderNodeVectorMath")
    worn.operation = "SCALE"
    links.new(color.outputs[0], worn.inputs[0])
    links.new(weather, worn.inputs["Scale"])
    pits = node("Math", node("Math", grain(26), 0.7, operation="MULTIPLY"), node("Math", grain(70), 0.3, operation="MULTIPLY"), operation="ADD")
    bump = nodes.new("ShaderNodeBump")
    bump.inputs["Distance"].default_value, bump.inputs["Strength"].default_value = 0.010, 0.5
    links.new(pits, bump.inputs["Height"])
    links.new(bump.outputs[0], shader.inputs["Normal"])
    emission = nodes.new("ShaderNodeEmission")
    channels = {"color": worn.outputs[0], "class": node("Math", surface.outputs["Fac"], 1.0, operation="ADD"), "paint": color.outputs[0]}
    detailed.data.materials.append(material)

    def carry(channel):
        for link in list(emission.inputs[0].links):
            links.remove(link)
        if channel == "solid":
            emission.inputs[0].default_value = (1, 1, 1, 1)
        elif channel in channels:
            links.new(channels[channel], emission.inputs[0])
        links.new(shader.outputs[0] if channel == "lit" else emission.outputs[0], output.inputs[0])

    return carry


class Baker:
    def __init__(self, detailed, game, resolution):
        self.detailed, self.game, self.size = detailed, game, resolution * SUPERSAMPLE
        self.carry = source_material(detailed)
        material = bpy.data.materials.new("target")
        material.use_nodes = True
        self.slot = material.node_tree.nodes.new("ShaderNodeTexImage")
        material.node_tree.nodes.active = self.slot
        game.data.materials.append(material)

    def run(self, channel, bake_type="EMIT", samples=4):
        image = bpy.data.images.new(channel, self.size, self.size, alpha=True, float_buffer=True)
        image.colorspace_settings.name = "Non-Color"
        self.slot.image = image
        self.carry(channel)
        bpy.context.scene.cycles.samples = samples
        select(self.game, self.detailed)
        pixels = np.zeros(self.size * self.size * 4, np.float32)

        def written():
            image.pixels.foreach_get(pixels)
            return pixels.reshape(-1, 4)[:, :3].any()

        studio.run_cycles(bpy.ops.object.bake, written, type=bake_type, use_selected_to_active=True, cage_extrusion=CAGE, max_ray_distance=REACH, margin=0)
        bpy.data.images.remove(image)
        return pixels.reshape(self.size, self.size, 4)[..., :3]


def shrink(image, weight):
    """Box filter by SUPERSAMPLE, counting only covered texels."""
    k = SUPERSAMPLE
    h = image.shape[0] // k

    def total(a):
        return a.reshape(h, k, h, k, -1).sum((1, 3))

    mass = total(weight[..., None])
    return total(image * weight[..., None]) / np.maximum(mass, 1e-6), mass[..., 0] / (k * k)


def flood(image, known):
    """Fill uncovered texels from covered neighbours, so ray misses and mip levels never go black."""
    image, known = image.copy(), known.copy()
    levels = [(image, known)]
    while levels[-1][0].shape[0] > 1:
        a, w = levels[-1]
        h = a.shape[0] // 2
        mass = w.reshape(h, 2, h, 2).sum((1, 3))
        mean = (a * w[..., None]).reshape(h, 2, h, 2, -1).sum((1, 3)) / np.maximum(mass, 1e-6)[..., None]
        levels.append((mean, np.minimum(mass, 1.0)))
    for (fine, w), (coarse, _) in zip(levels[-2::-1], levels[:0:-1]):
        up = coarse.repeat(2, 0).repeat(2, 1)
        fine[:] = fine * w[..., None] + up * (1 - w[..., None])
        w[:] = 1
    return image


def bake_textures(detailed, game, resolution):
    baker = Baker(detailed, game, resolution)
    hit = baker.run("solid")[..., 0] > 0.5
    if hit.mean() < 0.2:
        raise RuntimeError(f"{game.name}: only {hit.mean():.0%} of texels hit the detailed mesh")
    color, surface, paint = baker.run("color"), baker.run("class")[..., 0] - 1, baker.run("paint")
    normal = baker.run("lit", "NORMAL", 4)
    occlusion = baker.run("lit", "AO", 96)[..., :1]
    # Texels sealed inside another solid see nothing; the seam around them would print black.
    hit &= occlusion[..., 0] > 0.04
    team = ((paint.min(-1) > 0.992) & (np.abs(surface - CLOTH) < 0.3)).astype(np.float32)[..., None]
    rough = np.full(surface.shape, 0.90, np.float32)
    for material, value in ROUGHNESS.items():
        rough[np.abs(surface - material) < 0.3] = value
    metal = (np.abs(surface - METAL) < 0.3) * 0.85
    # Material AO only dims ambient light, so part of it is painted into the colour to survive in sun.
    painted = 0.66 + 0.34 * occlusion
    warm = np.array([1.0, 0.985, 0.955], np.float32) * (1 - occlusion) + occlusion
    base = np.where(team > 0, 0.92 * painted, np.clip(color * painted * warm, 0, 1))
    stack = np.concatenate([base, team, occlusion, rough[..., None], metal[..., None], normal], -1)
    small, cover = shrink(stack, hit.astype(np.float32))
    small = flood(small, (cover > 0).astype(np.float32))
    direction = small[..., 7:10] * 2 - 1
    direction /= np.maximum(np.linalg.norm(direction, axis=-1, keepdims=True), 1e-6)
    return small[..., :4], small[..., 4:7], direction * 0.5 + 0.5


def save(path, pixels, encode_srgb=False):
    size = pixels.shape[0]
    full = np.ones((size, size, 4), np.float32)
    full[..., : pixels.shape[2]] = pixels
    if encode_srgb:
        rgb = full[..., :3]
        full[..., :3] = np.where(rgb <= 0.0031308, rgb * 12.92, 1.055 * np.maximum(rgb, 1e-6) ** (1 / 2.4) - 0.055)
    image = bpy.data.images.new(path.stem, size, size, alpha=pixels.shape[2] == 4)
    image.alpha_mode = "CHANNEL_PACKED"
    image.pixels.foreach_set(np.clip(full, 0, 1).ravel())
    image.filepath_raw, image.file_format = str(path), "PNG"
    image.save()
    bpy.data.images.remove(image)


def reduced(game, level):
    """Coarser mesh on the same UVs: drop tagged trim, then collapse what is left."""
    copy = game.copy()
    copy.data = game.data.copy()
    bpy.context.scene.collection.objects.link(copy)
    mesh = bmesh.new()
    mesh.from_mesh(copy.data)
    detail = mesh.faces.layers.int["detail"]
    keep_below = 2 if level == 1 else 1
    bmesh.ops.delete(mesh, geom=[f for f in mesh.faces if f[detail] >= keep_below], context="FACES")
    if level == 2:
        bmesh.ops.remove_doubles(mesh, verts=mesh.verts, dist=1e-5)
    mesh.to_mesh(copy.data)
    mesh.free()
    target = triangles(game) * (0.45 if level == 1 else 0.18)
    if triangles(copy) > max(target, FLAT):
        modifier = copy.modifiers.new("collapse", "DECIMATE")
        modifier.ratio = target / triangles(copy)
        modifier.use_collapse_triangulate = True
        modifier.delimit = {"UV"}
        select(copy)
        bpy.ops.object.modifier_apply(modifier=modifier.name)
    return copy


def export(obj, path, name, kit):
    """Body node named after the asset; moving parts as child nodes with pivots."""
    copy = obj.copy()
    copy.data = obj.data.copy()
    bpy.context.scene.collection.objects.link(copy)
    names, nodes = [name, *kit.pivots], []
    for index, part_name in enumerate(names):
        mesh = bmesh.new()
        mesh.from_mesh(copy.data)
        layer = mesh.faces.layers.int["part"]
        bmesh.ops.delete(mesh, geom=[f for f in mesh.faces if f[layer] != index], context="FACES")
        pivot = Vector(kit.pivots.get(part_name, (0, 0, 0)))
        bmesh.ops.transform(mesh, matrix=Matrix.Translation(-pivot), verts=mesh.verts)
        data = bpy.data.meshes.new(part_name)
        mesh.to_mesh(data)
        mesh.free()
        while data.color_attributes:
            data.color_attributes.remove(data.color_attributes[0])
        node = bpy.data.objects.new(part_name, data)
        node.location = pivot
        node.parent = nodes[0] if nodes else None
        bpy.context.scene.collection.objects.link(node)
        nodes.append(node)
    for mark, points in {"LaunchSite": kit.launch, **kit.marks}.items():
        for index, point in enumerate(points):
            site = bpy.data.objects.new(f"{mark}{index}", None)
            site.parent, site.location = nodes[0], point
            bpy.context.scene.collection.objects.link(site)
            nodes.append(site)
    select(*nodes)
    bpy.ops.export_scene.gltf(filepath=str(path), export_format="GLB", use_selection=True, export_yup=True, export_tangents=True, export_materials="NONE", export_attributes=False)
    for node in nodes:
        bpy.data.objects.remove(node, do_unlink=True)
    bpy.data.objects.remove(copy, do_unlink=True)


def icon(name, folder):
    studio.reset((256, 256), 128, transparent=True)
    faction = name.rsplit("_", 1)[1]
    studio.load(folder / f"{name}.glb", team=studio.TEAM_COLORS[faction], stem=folder / name)
    bpy.context.view_layer.update()
    points = [obj.matrix_world @ v.co for obj in bpy.data.objects if obj.type == "MESH" for v in obj.data.vertices]
    centre = (Vector(map(min, zip(*points))) + Vector(map(max, zip(*points)))) / 2
    camera = studio.camera(centre, 10)
    camera.data.type = "ORTHO"
    camera.data.sensor_fit = "AUTO"
    view = (Matrix.Translation(camera.location) @ camera.rotation_euler.to_matrix().to_4x4()).inverted()
    flat = [view @ p for p in points]
    xs, ys = [p.x for p in flat], [p.y for p in flat]
    camera.data.ortho_scale = max(max(xs) - min(xs), max(ys) - min(ys)) * 1.08
    shift = Vector(((max(xs) + min(xs)) / 2, (max(ys) + min(ys)) / 2, 0))
    camera.location += camera.rotation_euler.to_matrix() @ shift
    studio.render(folder / f"{name}.png")


def bake(name, folder, draft=False):
    started, resolution = time.time(), atlas_size(kind(name)) // (2 if draft else 1)
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = studio.use_cycles(16)
    scene.cycles.use_denoising = False
    scene.world = bpy.data.worlds.new("bake")
    scene.world.light_settings.distance = 0.9
    detailed, coarse = ASSETS[name](False), ASSETS[name](True)
    high, game = detailed.build(), coarse.build()
    drop_unseen(game)
    unwrap(game, resolution)
    bpy.ops.mesh.primitive_plane_add(size=8, location=(0, 0, -0.03))
    color, orm, normal = bake_textures(high, game, resolution)
    save(folder / f"{name}_basecolor_team.png", color, True)
    save(folder / f"{name}_orm.png", orm)
    save(folder / f"{name}_normal.png", normal)
    source, counts = triangles(high), []
    high.name, game.name = "source", "game"
    mesh = game
    for level in (0, 1, 2):
        coarser = reduced(game, level) if level else game
        mesh = coarser if triangles(coarser) >= LEAST else mesh
        counts.append(triangles(mesh))
        suffix = f"_lod{level}" if level else ""
        export(mesh, folder / f"{name}{suffix}.glb", name, coarse)
    icon(name, folder)
    print(f"BAKED {name}: source {source}, LODs {counts}, {resolution}px, {time.time() - started:.1f}s")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--only", default=",".join(ASSETS))
    parser.add_argument("--out", type=Path, default=ROOT / "assets" / "models_v2")
    parser.add_argument("--draft", action="store_true", help="half resolution, for iterating")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else [])
    folder = args.out.resolve() / "buildings"
    folder.mkdir(parents=True, exist_ok=True)
    if not measure.main():
        raise SystemExit(1)
    for name in args.only.split(","):
        bake(name, folder, args.draft)


if __name__ == "__main__":
    main()
