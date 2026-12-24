"""Shared Blender helpers for Saladin model baking.

Run inside `blender --background --factory-startup --python <script>`.
Every asset is authored at world scale (1 tile = 1 unit, Blender Z-up,
front = -Y so the glTF exporter's Y-up flip lands the front on game +Z),
joined to ONE mesh with a `Col` vertex-color attribute (linear floats,
AO multiplied in), and exported as a single-mesh GLB the client parses
straight into a bevy Mesh.
"""

import math

import bpy
from mathutils import Euler, Vector

# Palette mirrored from crates/client/src/render/models/buildings.rs.
STONE = 0x9C958A
STONE_DARK = 0x7D766B
TIMBER = 0x8A6A3A
TIMBER_DARK = 0x5A3A22
PLASTER = 0xCBB487
THATCH = 0x9A7A45
TEAM_CLOTH = 0xFFFFFF  # reserved for the client's team-color replacement
SLIT_DARK = 0x2A2620


def srgb_to_linear(c):
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def rgba(hex_color):
    r = srgb_to_linear(((hex_color >> 16) & 0xFF) / 255.0)
    g = srgb_to_linear(((hex_color >> 8) & 0xFF) / 255.0)
    b = srgb_to_linear((hex_color & 0xFF) / 255.0)
    return (r, g, b, 1.0)


def reset_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)


def _fill_color(obj, hex_color):
    mesh = obj.data
    attr = mesh.color_attributes.new(name="Col", type="FLOAT_COLOR", domain="POINT")
    col = rgba(hex_color)
    for d in attr.data:
        d.color = col
    mesh.color_attributes.active_color_index = mesh.color_attributes.find("Col")
    timber = {TIMBER, TIMBER_DARK, 0x6B4A2B, 0x4A3522, 0x7A5A32, 0xA07C46, 0x9A7A52, 0xAE8C5E, 0x6A4A2A, 0x806040, 0x795537}
    metal = {0x9AA0A6, 0xC4C9CF, 0x4A4D52, 0x3C3C40, 0x8A8A8A, 0xD6B24A}
    cloth = {TEAM_CLOTH, 0xF2EFE6, 0xE7D39A, 0xAC986D, 0xB8B8A0}
    surface = 1 if hex_color in timber else 2 if hex_color in metal else 3 if hex_color in cloth else 0
    if not mesh.uv_layers:
        mesh.uv_layers.new(name="UVMap")
    uv = mesh.uv_layers.get("Surface") or mesh.uv_layers.new(name="Surface")
    for loop in uv.data:
        loop.uv = (surface, 0)


def _place(obj, loc, rot, scale):
    obj.location = loc
    if rot:
        obj.rotation_euler = Euler(rot, "XYZ")
    if scale:
        obj.scale = scale


class Builder:
    """Accumulates colored primitive parts, then joins/bakes/exports."""

    def __init__(self, name):
        self.name = name
        self.parts = []

    def _register(self, color, bevel=0.0):
        obj = bpy.context.object
        if bevel > 0.0:
            mod = obj.modifiers.new("bevel", "BEVEL")
            mod.width = bevel
            mod.segments = 2
            mod.angle_limit = math.radians(40)
        _fill_color(obj, color)
        self.parts.append(obj)
        return obj

    def box(self, color, size, loc, rot=None, bevel=0.02):
        bpy.ops.mesh.primitive_cube_add(size=1.0, location=loc)
        obj = bpy.context.object
        obj.scale = size
        bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
        if rot:
            obj.rotation_euler = Euler(rot, "XYZ")
        return self._register(color, bevel)

    def mesh(self, color, verts, faces, loc=(0, 0, 0), rot=None):
        mesh = bpy.data.meshes.new(self.name)
        mesh.from_pydata(verts, [], faces)
        mesh.update()
        obj = bpy.data.objects.new(self.name, mesh)
        bpy.context.collection.objects.link(obj)
        _place(obj, loc, rot, None)
        bpy.context.view_layer.objects.active = obj
        _fill_color(obj, color)
        self.parts.append(obj)
        return obj

    def beam(self, color, start, end, width=0.06):
        a, b = Vector(start), Vector(end)
        obj = self.box(color, (width, width, (b - a).length), (a + b) * 0.5, bevel=0.005)
        obj.rotation_euler = (b - a).to_track_quat('Z', 'Y').to_euler()
        return obj

    def masonry(self, color, size, loc, course=0.22):
        w, d, h = size
        rows = max(1, round(h / course))
        ch = h / rows
        self.box(color, size, loc, bevel=0.008)
        blocks = {}
        for side, length, depth, yaw in ((0, w, d, 0), (1, d, w, math.pi / 2)):
            count = max(1, round(length / (course * 2.2)))
            bw = length / count
            for row in range(rows):
                shift = 0.5 * bw if row % 2 else 0.0
                for col in range(count + (row % 2)):
                    lo = max(-length / 2, -length / 2 + col * bw - shift)
                    hi = min(length / 2, lo + bw if col else -length / 2 + bw - shift)
                    if hi - lo < 0.025:
                        continue
                    k = 0.89 + ((row * 17 + col * 31 + side * 7) % 13) * 0.012
                    shade = sum(min(255, int(((color >> bit) & 255) * k)) << bit for bit in (16, 8, 0))
                    for sign in (-1, 1):
                        a, b = (lo + hi) / 2, sign * (depth / 2 + 0.005)
                        x, y = (a, b) if side == 0 else (b, a)
                        verts, faces = blocks.setdefault(shade, ([], []))
                        offset = len(verts)
                        zw = loc[2] - h / 2 + (row + 0.5) * ch
                        for dz in (-1, 1):
                            for dx, dy in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
                                vx, vy = dx * (hi - lo - 0.012) / 2, dy * 0.014
                                if side:
                                    vx, vy = -vy, vx
                                verts.append((loc[0] + x + vx, loc[1] + y + vy, zw + dz * (ch - 0.012) / 2))
                        faces.extend(tuple(offset + i for i in face) for face in
                                     ((3, 2, 1, 0), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)))
        for shade, (verts, faces) in blocks.items():
            self.mesh(shade, verts, faces)

    def tiled_roof(self, color, w, d, h, loc):
        self.prism(color, w, d, h, loc, bevel=0.01)
        rows, cols = max(2, round(d / 0.3)), max(3, round(w / 0.24))
        for side in (-1, 1):
            for row in range(rows):
                t = (row + 0.5) / rows
                for col in range(cols):
                    shade = color + (0x030303 if (col + row * 7) % 3 == 0 else 0)
                    x = loc[0] - w / 2 + (col + 0.5) * w / cols
                    y = loc[1] + side * d / 2 * t
                    z = loc[2] + h * (1 - t) + 0.025
                    self.box(shade, (w / cols - 0.012, math.hypot(d / 2, h) / rows + 0.025, 0.035),
                             (x, y, z), rot=(-side * math.atan2(h, d / 2), 0, 0), bevel=0)

    def cyl(self, color, r, h, loc, seg=12, rot=None, r_top=None, bevel=0.02, smooth=True):
        if r_top is None:
            bpy.ops.mesh.primitive_cylinder_add(vertices=seg, radius=r, depth=h, location=loc)
        else:
            bpy.ops.mesh.primitive_cone_add(
                vertices=seg, radius1=r, radius2=r_top, depth=h, location=loc
            )
        obj = bpy.context.object
        if smooth:
            for face in obj.data.polygons:
                face.use_smooth = abs(face.normal.z) < 0.999
            for edge in obj.data.edges:
                a, b = (obj.data.vertices[index].co for index in edge.vertices)
                edge.use_edge_sharp = abs(a.z-b.z) < 1e-6
        if rot:
            obj.rotation_euler = Euler(rot, "XYZ")
        return self._register(color, bevel)

    def cone(self, color, r, h, loc, seg=12, rot=None, bevel=0.0, scale=None):
        bpy.ops.mesh.primitive_cone_add(vertices=seg, radius1=r, radius2=0.0, depth=h, location=loc)
        obj = bpy.context.object
        if rot:
            obj.rotation_euler = Euler(rot, "XYZ")
        if scale:
            obj.scale = scale
        return self._register(color, bevel)

    def sphere(self, color, r, loc, seg=16, scale=None, hemi=False, rot=None, smooth=True):
        bpy.ops.mesh.primitive_uv_sphere_add(segments=seg, ring_count=max(seg // 2, 6), radius=r, location=loc)
        obj = bpy.context.object
        if scale:
            obj.scale = scale
        if rot:
            obj.rotation_euler = Euler(rot, "XYZ")
        if hemi:
            # chop the lower half so domes don't waste verts inside walls
            import bmesh

            bm = bmesh.new()
            bm.from_mesh(obj.data)
            geom = [v for v in bm.verts if v.co.z < -1e-4]
            bmesh.ops.delete(bm, geom=geom, context="VERTS")
            bm.to_mesh(obj.data)
            bm.free()
        for face in obj.data.polygons:
            face.use_smooth = smooth
        return self._register(color, bevel=0.0)

    def lathe(self, color, profile, loc, seg=24, rot=None, sharp_rings=(), closed=False):
        vertices = [(math.cos(i*math.tau/seg)*radius, math.sin(i*math.tau/seg)*radius, z)
                    for radius, z in profile for i in range(seg)]
        faces = [] if closed else [tuple(reversed(range(seg)))]
        for row in range(len(profile) if closed else len(profile)-1):
            for i in range(seg):
                j = (i+1)%seg
                faces.append((row*seg+i, row*seg+j, ((row+1)%len(profile))*seg+j, ((row+1)%len(profile))*seg+i))
        if not closed:faces.append(tuple((len(profile)-1)*seg+i for i in range(seg)))
        obj = self.mesh(color, vertices, faces, loc, rot)
        for face in (obj.data.polygons if closed else obj.data.polygons[1:-1]):face.use_smooth = True
        sharp = {0, len(profile)-1, *sharp_rings}
        for edge in obj.data.edges:
            a,b = (index//seg for index in edge.vertices)
            edge.use_edge_sharp = a == b and a in sharp
        return obj

    def rock(self, color, r, loc, rng, squash=0.5, dark=None, yaw=None):
        """Angular faceted rock chunk: icosphere-1 with per-vertex radial
        jitter (seeded rng → reproducible), squashed low, bottom flattened
        into the ground. Verts color-graded top→crevice for free depth."""
        bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=1, radius=r, location=loc)
        obj = bpy.context.object
        for v in obj.data.vertices:
            v.co.x *= 0.7 + rng.random() * 0.6
            v.co.y *= 0.7 + rng.random() * 0.6
            v.co.z *= squash * (0.65 + rng.random() * 0.5)
            if v.co.z < 0:
                v.co.z *= 0.3
        obj.rotation_euler = Euler((0, 0, (yaw if yaw is not None else rng.random() * 6.2832)), "XYZ")
        # z-graded fill: tops bright, undersides crevice-dark
        mesh = obj.data
        attr = mesh.color_attributes.new(name="Col", type="FLOAT_COLOR", domain="POINT")
        top = rgba(color)
        low = rgba(dark if dark is not None else ((color >> 1) & 0x7F7F7F))
        zmax = max(v.co.z for v in mesh.vertices) or 1.0
        for i, v in enumerate(mesh.vertices):
            t = max(0.0, min(1.0, v.co.z / zmax))
            attr.data[i].color = tuple(low[k] + (top[k] - low[k]) * t for k in range(4))
        mesh.color_attributes.active_color_index = mesh.color_attributes.find("Col")
        self.parts.append(obj)
        return obj

    def blob(self, color, r, loc, scale=None, noise=0.25, subdiv=2):
        """Organic faceted lump: icosphere + clouds-texture displace.
        Deterministic (texture noise is a pure function of coordinates)."""
        bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=subdiv, radius=r, location=loc)
        obj = bpy.context.object
        if scale:
            obj.scale = scale
        if noise > 0.0:
            tex = bpy.data.textures.get("blobnoise")
            if tex is None:
                tex = bpy.data.textures.new("blobnoise", "CLOUDS")
                tex.noise_scale = 0.55
            mod = obj.modifiers.new("disp", "DISPLACE")
            mod.texture = tex
            mod.strength = noise * r
            mod.texture_coords = "GLOBAL"
        return self._register(color, bevel=0.0)

    def prism(self, color, w, d, h, loc, rot=None, bevel=0.02):
        """Gable-roof solid: w along X, d along Y, ridge along X at height h.
        Base rectangle sits at loc z; triangular ends included."""
        x, y, z = w / 2, d / 2, h
        verts = [
            (-x, -y, 0), (x, -y, 0), (x, y, 0), (-x, y, 0),
            (-x, 0, z), (x, 0, z),
        ]
        faces = [
            (0, 1, 2, 3),          # bottom
            (0, 1, 5, 4),          # -Y slope
            (3, 2, 5, 4),          # +Y slope
            (0, 3, 4),             # -X gable
            (1, 2, 5),             # +X gable
        ]
        mesh = bpy.data.meshes.new("prism")
        mesh.from_pydata(verts, [], faces)
        mesh.update()
        obj = bpy.data.objects.new("prism", mesh)
        bpy.context.collection.objects.link(obj)
        _place(obj, loc, rot, None)
        bpy.context.view_layer.objects.active = obj
        if bevel > 0.0:
            mod = obj.modifiers.new("bevel", "BEVEL")
            mod.width = bevel
            mod.segments = 2
            mod.angle_limit = math.radians(40)
        _fill_color(obj, color)
        self.parts.append(obj)
        return obj

    def torus(self, color, major, minor, loc, seg=16, rot=None):
        bpy.ops.mesh.primitive_torus_add(
            major_radius=major, minor_radius=minor, major_segments=seg, minor_segments=6, location=loc
        )
        obj = bpy.context.object
        if rot:
            obj.rotation_euler = Euler(rot, "XYZ")
        return self._register(color, bevel=0.0)

    # ── compound conveniences shared across buildings ──────────────────────

    def merlon_ring(self, color, cx, cy, top_z, radius, count=8, size=(0.18, 0.14, 0.28)):
        for i in range(count):
            a = i / count * math.tau
            self.box(
                color,
                size,
                (cx + math.cos(a) * radius, cy + math.sin(a) * radius, top_z + size[2] / 2),
                rot=(0, 0, a + math.pi / 2),
            )

    def merlon_row(self, color, start, end, top_z, count, size=(0.2, 0.16, 0.26)):
        sx, sy = start
        ex, ey = end
        ang = math.atan2(ey - sy, ex - sx)
        for i in range(count):
            t = i / max(count - 1, 1)
            x = sx + (ex - sx) * t
            y = sy + (ey - sy) * t
            self.box(color, size, (x, y, top_z + size[2] / 2), rot=(0, 0, ang))

    def arrow_slit(self, x, y, z, yaw=0.0):
        self.box(SLIT_DARK, (0.07, 0.06, 0.4), (x, y, z), rot=(0, 0, yaw), bevel=0.0)

    def pennant(self, x, y, z, h=0.9):
        self.cyl(TIMBER_DARK, 0.035, h, (x, y, z + h / 2), seg=6, bevel=0.0)
        self.sphere(0xB79B64, 0.04, (x, y, z + h + 0.03), seg=8)
        verts = []
        for i in range(7):
            t = i / 6
            wave = math.sin(t * math.tau) * 0.045
            verts.extend(((x + t * 0.5, y + wave, z + h - 0.04 - t * 0.025),
                          (x + t * 0.5, y + wave, z + h - 0.28 + (0.07 if i == 6 else 0))))
        faces = [(2*i, 2*i+1, 2*i+3, 2*i+2) for i in range(6)]
        n = len(verts)
        self.mesh(TEAM_CLOTH, verts + verts, faces + [tuple(n + i for i in reversed(f)) for f in faces])

    def arch_door(self, x, y, z_base, w=0.5, h=0.8, yaw=0.0, frame=STONE_DARK, depth=0.14):
        spring = h * 0.72
        curve = [(-w / 2 + w * i / 12, spring + (h - spring) * math.sin(math.pi * i / 12)) for i in range(13)]
        outline = [(-w / 2, 0), (w / 2, 0)] + list(reversed(curve))
        verts = [(a, -depth / 2 - 0.002, z) for a, z in outline]
        self.mesh(SLIT_DARK, verts, [tuple(range(len(verts)))], (x, y, z_base), (0, 0, yaw))
        c, s = math.cos(yaw), math.sin(yaw)
        for sign in (-1, 1):
            for row in range(max(2, round(spring / 0.17))):
                count = max(2, round(spring / 0.17))
                a = sign * (w / 2 + 0.045)
                self.box(frame, (0.09, depth, spring / count - 0.009),
                         (x + c * a, y + s * a, z_base + (row + 0.5) * spring / count),
                         rot=(0, 0, yaw), bevel=0.005)
        for i in range(12):
            a, b = curve[i], curve[i + 1]
            dx, dz = b[0] - a[0], b[1] - a[1]
            ln = math.hypot(dx, dz)
            normal = (-dz / ln * 0.095, dx / ln * 0.095)
            corners = [(a[0], a[1]), (b[0], b[1]), (b[0] + normal[0], b[1] + normal[1]), (a[0] + normal[0], a[1] + normal[1])]
            verts = [(vx, vy, vz) for vy in (-depth / 2 - 0.012, depth / 2) for vx, vz in corners]
            self.mesh(frame, verts, [(0, 1, 2, 3), (7, 6, 5, 4), (0, 4, 5, 1), (1, 5, 6, 2), (2, 6, 7, 3), (3, 7, 4, 0)],
                      (x, y, z_base), (0, 0, yaw))

    # ── finalize ────────────────────────────────────────────────────────────

    def join(self, subdivide=1):
        for o in bpy.context.selected_objects:
            o.select_set(False)
        for o in self.parts:
            o.select_set(True)
        bpy.context.view_layer.objects.active = self.parts[0]
        bpy.ops.object.convert(target="MESH")  # applies bevels
        if len(self.parts) > 1:
            bpy.ops.object.join()
        obj = bpy.context.object
        obj.name = self.name
        # bake the surviving object transform into the verts — the client
        # loader reads raw POSITION data and ignores node transforms
        bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
        if subdivide > 0:
            # densify so vertex-color AO has something to land on
            mod = obj.modifiers.new("sub", "SUBSURF")
            mod.subdivision_type = "SIMPLE"
            mod.levels = subdivide
            bpy.ops.object.convert(target="MESH")
        return obj


def bake_ao(obj, samples=24, floor=0.45, protect_white=False):
    """Cycles AO baked into a temp color attribute, multiplied into Col.

    protect_white: leave pure-white verts untouched — the client's
    `bake_team` recolors exact (1,1,1,1) verts to the owner's color, so AO
    on those would break team tinting.
    """
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = samples
    mesh = obj.data
    ao = mesh.color_attributes.new(name="AO", type="FLOAT_COLOR", domain="POINT")
    mesh.color_attributes.active_color_index = mesh.color_attributes.find("AO")
    for o in bpy.context.selected_objects:
        o.select_set(False)
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj
    bpy.ops.object.bake(type="AO", target="VERTEX_COLORS")
    col = mesh.color_attributes["Col"]
    ao = mesh.color_attributes["AO"]
    for i, d in enumerate(col.data):
        r, g, b, a = d.color
        if protect_white and r == 1.0 and g == 1.0 and b == 1.0:
            continue
        k = floor + (1.0 - floor) * ao.data[i].color[0]
        d.color = (r * k, g * k, b * k, a)
    mesh.color_attributes.active_color_index = mesh.color_attributes.find("AO")
    mesh.color_attributes.remove(mesh.color_attributes["AO"])
    mesh.color_attributes.active_color_index = mesh.color_attributes.find("Col")


def launch_points(obj, position, targets=()):
    for name, point in [('Launch',position)]+[(f'LaunchMorph{i}',point) for i,point in enumerate(targets)]:
        marker=bpy.data.objects.new(name,None)
        bpy.context.collection.objects.link(marker)
        marker.parent=obj
        marker.location=point
        marker.empty_display_type='ARROWS'
        marker.empty_display_size=.06


def launch_sites(obj, positions):
    for i,point in enumerate(positions):
        marker=bpy.data.objects.new(f'LaunchSite{i}',None)
        bpy.context.collection.objects.link(marker)
        marker.parent=obj
        marker.location=point
        marker.empty_display_type='ARROWS'
        marker.empty_display_size=.08


def rebase_origin(obj, pivot):
    """Move the object's origin to `pivot` (world): verts become
    pivot-relative, object location becomes the pivot — exactly the client's
    RigPart contract (child entity at pivot, mesh verts pivot-relative)."""
    px, py, pz = pivot
    for v in obj.data.vertices:
        v.co.x -= px
        v.co.y -= py
        v.co.z -= pz
    if obj.data.shape_keys:
        for key in obj.data.shape_keys.key_blocks:
            for vertex in key.data:
                vertex.co -= Vector(pivot)
    for marker in obj.children:
        marker.location -= Vector(pivot)
    obj.location = (px, py, pz)


def export_glb_parts(objs, path):
    """Multi-node GLB: one node per part object (name + origin preserved)."""
    for o in bpy.context.selected_objects:
        o.select_set(False)
    for o in objs:
        o.select_set(True)
        for marker in o.children:
            if marker.type == 'EMPTY' and marker.name.startswith('Launch'):
                marker.select_set(True)
    bpy.context.view_layer.objects.active = objs[0]
    bpy.ops.export_scene.gltf(
        filepath=str(path),
        export_format="GLB",
        use_selection=True,
        export_materials="NONE",
        export_vertex_color="ACTIVE",
        export_yup=True,
    )


def export_glb(obj, path):
    export_glb_parts([obj], path)


def render_sheet(objs, path, cell=6.0, res=1600, park_x=1000.0):
    """Grid the finished objects and render one iso contact sheet.

    Entries may be lists (multi-part rigs) — those move as one group.
    Every entry is expected to have been parked at +park_x after its bake;
    the shift back is additive so part pivots stay intact."""
    import bpy

    cols = max(1, math.ceil(math.sqrt(len(objs))))
    rows = math.ceil(len(objs) / cols)
    for i, entry in enumerate(objs):
        group = entry if isinstance(entry, list) else [entry]
        dx = (i % cols) * cell - park_x
        dy = -(i // cols) * cell
        for obj in group:
            obj.location.x += dx
            obj.location.y += dy

    cx = (cols - 1) * cell / 2
    cy = -(rows - 1) * cell / 2
    span = max(cols, rows) * cell

    bpy.ops.object.camera_add(
        location=(cx + span, cy - span, span * 0.9),
        rotation=(math.radians(60), 0, math.radians(45)),
    )
    cam = bpy.context.object
    cam.data.type = "ORTHO"
    cam.data.ortho_scale = span * 1.25
    bpy.context.scene.camera = cam
    bpy.ops.object.light_add(type="SUN", rotation=(math.radians(40), math.radians(20), 0))
    bpy.context.object.data.energy = 3.0

    scene = bpy.context.scene
    scene.render.film_transparent = False
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.view_settings.view_transform = "Standard"
    scene.display.shading.light = "FLAT"
    scene.display.shading.color_type = "VERTEX"
    scene.display.shading.show_shadows = True
    scene.display.shading.show_cavity = True
    scene.display.shading.cavity_type = "BOTH"
    scene.render.resolution_x = res
    scene.render.resolution_y = int(res * rows / cols)
    scene.render.filepath = str(path)
    bpy.ops.render.render(write_still=True)


def render_icon(objects, path):
    points = [obj.matrix_world @ v.co for obj in objects for v in obj.data.vertices]
    lo = Vector(tuple(min(p[k] for p in points) for k in range(3)))
    hi = Vector(tuple(max(p[k] for p in points) for k in range(3)))
    center = (lo + hi) / 2
    span = max(hi - lo) * 1.5
    bpy.ops.object.camera_add(location=center + Vector((span, -span, span * 0.9)))
    camera = bpy.context.object
    camera.rotation_euler = (center - camera.location).to_track_quat("-Z", "Y").to_euler()
    camera.data.type = "ORTHO"
    camera.data.ortho_scale = span
    scene = bpy.context.scene
    scene.camera = camera
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.display.shading.light = "STUDIO"
    scene.display.shading.color_type = "VERTEX"
    scene.display.shading.show_cavity = True
    scene.display.shading.cavity_type = "BOTH"
    scene.view_settings.view_transform = "Standard"
    scene.render.film_transparent = True
    scene.render.image_settings.color_mode = "RGBA"
    scene.render.resolution_x = 192
    scene.render.resolution_y = 192
    scene.render.filepath = str(path)
    bpy.ops.render.render(write_still=True)
    bpy.data.objects.remove(camera, do_unlink=True)
