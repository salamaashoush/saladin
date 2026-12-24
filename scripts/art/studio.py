"""Preview studio that follows the client: same camera law, sun direction and team colours."""

import math
import time

import bpy
from mathutils import Vector

TEAM_COLORS = {"crusader": 0xB71C1C, "ayyubid": 0x2E7D32, "neutral": 0xB9A98A}
SUN = Vector((-55, -45, 70))


def srgb(hex_color):
    channels = (((hex_color >> shift) & 255) / 255 for shift in (16, 8, 0))
    return tuple(c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in channels)


def use_cycles(samples):
    """GPU when there is one. CPU thread count stays with Blender's -t flag."""
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.samples = samples
    scene.cycles.device = "CPU"
    preferences = bpy.context.preferences.addons["cycles"].preferences
    for backend in ("OPTIX", "CUDA", "HIP", "METAL", "ONEAPI"):
        try:
            preferences.compute_device_type = backend
        except TypeError:
            continue
        preferences.get_devices()
        for device in preferences.devices:
            device.use = device.type == backend
        if any(device.use for device in preferences.devices):
            scene.cycles.device = "GPU"
            break
    return scene


def run_cycles(operator, produced=lambda: True, patience=8, **options):
    """Run a render or bake on a card that other jobs share.

    A starved GPU either raises or reports success and writes nothing, so
    `produced` checks the result. Shortages are brief: wait, retry, and only then
    use the much slower CPU.
    """
    cycles = bpy.context.scene.cycles
    for attempt in range(patience + 1):
        if attempt == patience:
            print("GPU stayed out of memory, continuing on the CPU")
            cycles.device = "CPU"
            bpy.context.preferences.addons["cycles"].preferences.compute_device_type = "NONE"
        try:
            operator(**options)
        except RuntimeError as error:
            if cycles.device == "CPU" or "memory" not in str(error).lower():
                raise
        else:
            if produced():
                return
            if cycles.device == "CPU":
                raise RuntimeError("Cycles produced an empty image")
        time.sleep(4)


def reset(resolution=(1920, 1080), samples=96, transparent=False):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = use_cycles(samples)
    scene.cycles.use_denoising = True
    scene.render.resolution_x, scene.render.resolution_y = resolution
    scene.render.film_transparent = transparent
    scene.view_settings.view_transform = "AgX"
    scene.view_settings.look = "AgX - Medium High Contrast"
    scene.view_settings.exposure = 0.35
    scene.world = bpy.data.worlds.new("sky")
    scene.world.use_nodes = True
    background = scene.world.node_tree.nodes["Background"]
    background.inputs[0].default_value = (0.56, 0.66, 0.80, 1)
    background.inputs[1].default_value = 0.45
    light = bpy.data.lights.new("sun", "SUN")
    light.energy, light.color, light.angle = 3.6, (1, 0.93, 0.82), math.radians(1.2)
    sun = bpy.data.objects.new("sun", light)
    sun.rotation_euler = (-SUN).to_track_quat("-Z", "Y").to_euler()
    scene.collection.objects.link(sun)
    return scene


def ground(color=(0.14, 0.13, 0.055), size=400):
    bpy.ops.mesh.primitive_plane_add(size=size)
    material = bpy.data.materials.new("ground")
    material.use_nodes = True
    nodes, links = material.node_tree.nodes, material.node_tree.links
    position, grain, ramp = (nodes.new(f"ShaderNode{kind}") for kind in ("NewGeometry", "TexNoise", "ValToRGB"))
    grain.inputs["Scale"].default_value, grain.inputs["Detail"].default_value = 0.9, 8
    for element, at, k in zip(ramp.color_ramp.elements, (0.35, 0.68), (0.75, 1.2)):
        element.position, element.color = at, (*[c * k for c in color], 1)
    links.new(position.outputs["Position"], grain.inputs["Vector"])
    links.new(grain.outputs[0], ramp.inputs[0])
    links.new(ramp.outputs[0], nodes["Principled BSDF"].inputs["Base Color"])
    nodes["Principled BSDF"].inputs["Roughness"].default_value = 0.95
    bpy.context.object.data.materials.append(material)


def _cull_backfaces(material):
    """The client culls backfaces, so a face wound the wrong way must show as a hole here too."""
    nodes, links = material.node_tree.nodes, material.node_tree.links
    output = next(n for n in nodes if n.type == "OUTPUT_MATERIAL")
    surface = output.inputs[0].links[0].from_socket
    side, clear, mix = (nodes.new(f"ShaderNode{kind}") for kind in ("NewGeometry", "BsdfTransparent", "MixShader"))
    # Camera rays only: a shadow ray leaving through an open base would otherwise escape.
    ray, hidden = nodes.new("ShaderNodeLightPath"), nodes.new("ShaderNodeMath")
    hidden.operation = "MULTIPLY"
    links.new(side.outputs["Backfacing"], hidden.inputs[0])
    links.new(ray.outputs["Is Camera Ray"], hidden.inputs[1])
    links.new(hidden.outputs[0], mix.inputs[0])
    links.new(surface, mix.inputs[1])
    links.new(clear.outputs[0], mix.inputs[2])
    links.new(mix.outputs[0], output.inputs[0])


def vertex_color_material(team, layer="Color"):
    """Untextured look: vertex colour with a noise tint and bump, white becoming the team colour."""
    material = bpy.data.materials.new("vertex_color")
    material.use_nodes = True
    nodes, links = material.node_tree.nodes, material.node_tree.links
    shader = nodes["Principled BSDF"]

    def node(kind, **inputs):
        made = nodes.new(f"ShaderNode{kind}")
        for key, value in inputs.items():
            made.inputs[key].default_value = value
        return made

    color = node("VertexColor")
    color.layer_name = layer
    split, low, white, mix = node("SeparateColor"), node("Math"), node("Math"), node("Mix")
    low.operation, white.operation, mix.data_type = "MINIMUM", "GREATER_THAN", "RGBA"
    white.inputs[1].default_value = 0.995
    mix.inputs[7].default_value = (*srgb(team), 1)
    links.new(color.outputs[0], split.inputs[0])
    links.new(split.outputs[0], low.inputs[0])
    links.new(split.outputs[2], low.inputs[1])
    links.new(low.outputs[0], white.inputs[0])
    links.new(white.outputs[0], mix.inputs[0])
    links.new(color.outputs[0], mix.inputs[6])
    position, broad, spread, tint = node("NewGeometry"), node("TexNoise", Scale=3.4), node("MapRange"), node("VectorMath")
    spread.inputs[3].default_value, spread.inputs[4].default_value = 0.90, 1.08
    tint.operation = "SCALE"
    links.new(position.outputs["Position"], broad.inputs["Vector"])
    links.new(broad.outputs[0], spread.inputs[0])
    links.new(mix.outputs[2], tint.inputs[0])
    links.new(spread.outputs[0], tint.inputs["Scale"])
    links.new(tint.outputs[0], shader.inputs["Base Color"])
    grain, bump = node("TexNoise", Scale=19), node("Bump", Distance=0.012, Strength=0.35)
    links.new(position.outputs["Position"], grain.inputs["Vector"])
    links.new(grain.outputs[0], bump.inputs["Height"])
    links.new(bump.outputs[0], shader.inputs["Normal"])
    shader.inputs["Roughness"].default_value = 0.88
    shader.inputs["Specular IOR Level"].default_value = 0.3
    return material


def textured_material(stem, team):
    """Baked look: base colour tinted by its alpha mask, tangent normal, roughness and metallic from ORM."""
    material = bpy.data.materials.new(stem.name)
    material.use_nodes = True
    nodes, links = material.node_tree.nodes, material.node_tree.links
    shader = nodes["Principled BSDF"]

    def texture(suffix, colorspace):
        made = nodes.new("ShaderNodeTexImage")
        made.image = bpy.data.images.load(str(stem) + suffix, check_existing=True)
        made.image.alpha_mode = "CHANNEL_PACKED"
        made.image.colorspace_settings.name = colorspace
        return made

    color, orm, normal = texture("_basecolor_team.png", "sRGB"), texture("_orm.png", "Non-Color"), texture("_normal.png", "Non-Color")
    tint, split, decode = nodes.new("ShaderNodeMix"), nodes.new("ShaderNodeSeparateColor"), nodes.new("ShaderNodeNormalMap")
    tint.data_type, tint.blend_type = "RGBA", "MULTIPLY"
    tint.inputs[7].default_value = (*srgb(team), 1)
    links.new(color.outputs[1], tint.inputs[0])
    links.new(color.outputs[0], tint.inputs[6])
    links.new(tint.outputs[2], shader.inputs["Base Color"])
    links.new(orm.outputs[0], split.inputs[0])
    links.new(split.outputs[1], shader.inputs["Roughness"])
    links.new(split.outputs[2], shader.inputs["Metallic"])
    links.new(normal.outputs[0], decode.inputs[1])
    links.new(decode.outputs[0], shader.inputs["Normal"])
    shader.inputs["Specular IOR Level"].default_value = 0.3
    _cull_backfaces(material)
    return material


def load(path, at=(0, 0), yaw=0.0, team=0x9C958A, stem=None):
    """Import a GLB. `stem` names the baked texture set; without it the vertex-colour look is used."""
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=str(path))
    imported = [o for o in bpy.data.objects if o not in before]
    material = textured_material(stem, team) if stem else vertex_color_material(team)
    root = bpy.data.objects.new("root", None)
    bpy.context.scene.collection.objects.link(root)
    for obj in imported:
        if obj.type == "MESH":
            if obj.data.color_attributes:
                obj.data.color_attributes[0].name = "Color"
            obj.data.materials.clear()
            obj.data.materials.append(material)
            for key in obj.data.shape_keys.key_blocks if obj.data.shape_keys else ():
                key.value = 0
        if obj.parent is None:
            obj.parent = root
    root.location, root.rotation_euler = (at[0], at[1], 0), (0, 0, yaw)
    return root


def camera(center, view_size, yaw=0.0):
    """`rig_offset` from the client's camera.rs, converted to Z up."""
    t = max(0, min(1, (view_size - 10) / 75))
    pitch, fov = math.radians(48 + t * 12), math.radians(40)
    distance, angle = view_size / math.tan(fov / 2), math.pi / 4 + yaw
    flat = distance * math.cos(pitch)
    data = bpy.data.cameras.new("camera")
    data.sensor_fit, data.angle_y, data.clip_end = "VERTICAL", fov, 2000
    obj = bpy.data.objects.new("camera", data)
    obj.location = Vector(center) + Vector((flat * math.cos(angle), -flat * math.sin(angle), distance * math.sin(pitch)))
    obj.rotation_euler = (Vector(center) - obj.location).to_track_quat("-Z", "Y").to_euler()
    bpy.context.scene.collection.objects.link(obj)
    bpy.context.scene.camera = obj
    return obj


def screen_axes(yaw=0.0):
    """Ground directions that read as right and up on screen."""
    angle = math.pi / 4 - yaw
    right = Vector((math.cos(angle), math.sin(angle), 0))
    return right, Vector((-right.y, right.x, 0))


def label(text, at, size=0.3, yaw=0.0):
    curve = bpy.data.curves.new("label", "FONT")
    curve.body, curve.size, curve.align_x = text, size, "CENTER"
    obj = bpy.data.objects.new("label", curve)
    obj.location, obj.rotation_euler = (at[0], at[1], 0.02), (0, 0, math.pi / 4 - yaw)
    material = bpy.data.materials.new("label")
    material.use_nodes = True
    material.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.9, 0.9, 0.85, 1)
    curve.materials.append(material)
    bpy.context.scene.collection.objects.link(obj)


def render(path):
    bpy.context.scene.render.filepath = str(path)
    run_cycles(bpy.ops.render.render, write_still=True)
