"""Height-blended scene under the day key, with the keep and a few units standing on it.
blender -b -P preview.py -- <outdir> <keep.glb> <models dir> [close|game|borders ...]"""
import json, math, os, sys
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
import bpy
import numpy as np
from mathutils import Vector
import tile as K
from sheet import load as load_layer

OUT, KEEP, MODELS = sys.argv[sys.argv.index('--') + 1:][:3]
SHOTS = sys.argv[sys.argv.index('--') + 4:] or ['close', 'game', 'borders']
DEPTH = .12
R, U = np.array([1, 1]) / math.sqrt(2), np.array([-1, 1]) / math.sqrt(2)
ELEV = math.radians(36)
# The sun starts to the left and slightly behind the default view.
TO_SUN = -.80 * R - .60 * U
SUN = Vector((*(TO_SUN * math.cos(ELEV)), math.sin(ELEV)))
TEAM = (.45, .03, .03)
META = json.load(open(f'{HERE}/layers/layers.json'))


def inside(d, width=1.4):
    """Weight ramp across a border at signed distance d (positive inside)."""
    return np.clip(.5 + d / width, 0, 1)


def weights(x, y):
    """Painted world: a keep on turf, road to the gate, field, beach to the left, scree, rock and snow to the right."""
    wx = x + .35 * (K.fbm(x, y, 9, 201, 2))
    wy = y + .35 * (K.fbm(x, y, 9, 202, 2))
    a, b = wx * R[0] + wy * R[1], wx * U[0] + wy * U[1]
    big = lambda c, s: K.perlin(wx / 6, wy / 6, c, s)
    w = {'lush_turf': np.ones_like(x)}
    over = lambda name, m: [w.__setitem__(k, w[k] * (1 - m)) for k in w] and w.__setitem__(name, w.get(name, 0) + m)
    over('dry_turf', inside(1.6 * big(9, 203) - .35 + .10 * (a - 2), .9))
    over('forest_floor', inside(3.0 - np.hypot(a + 5.5, b - 7.5) + 1.2 * big(12, 204)))
    over('gravel_scree', inside(a - 7.6 + 1.8 * big(8, 205)))
    over('broken_rock', inside(a - 9.6 + 1.6 * big(8, 206)))
    over('bedrock_strata', inside(a - 13.4 + 1.4 * big(8, 207)))
    over('wind_snow', inside(.8 * a + b - 13.5 + 2.2 * big(9, 208)))
    over('packed_soil', inside(-a - 7.6 + 1.5 * big(8, 209)))
    over('rippled_sand', inside(-a - 9.8 + 1.5 * big(8, 210)))
    over('cracked_mud', inside(2.6 - np.hypot(a + 9.0, b + 5.0) + .9 * big(12, 211)))
    field = np.minimum(np.minimum(x + 7.8, -3.2 - x), np.minimum(y - 1.0, 5.6 - y))
    over('ploughed_soil', inside(field, .7))
    road = 1.15 - np.abs(x - .55 * np.sin(y * .45)) + np.where(y > -1.6, -9, 0)
    over('packed_soil', inside(np.maximum(road, 3.1 - np.maximum(np.abs(x), np.abs(y))), 1.0))
    over('cobbled_path', inside(np.minimum(1.35 - np.abs(x), np.minimum(y + 5.6, -1.4 - y)), .8))
    return w


def compose(cx, cy, size, ppu):
    n = int(size * ppu)
    a = (np.arange(n) + .5) / ppu - size / 2
    x, y = np.meshgrid(a + cx, a[::-1] + cy)
    w = weights(x, y)
    names = list(w)
    W = np.stack([w[k] for k in names])
    third = np.sort(W, 0)[-3]
    W = np.where(W >= third, W, 0)
    k = K.RES // int(K.T * ppu)
    r = K.RES // k
    ix, iy = np.floor(x * ppu).astype(int) % r, (r - 1 - np.floor(y * ppu).astype(int)) % r
    lay = []
    for q in names:
        A, B = load_layer(q, META[q]['index'])
        lay.append([z.reshape(r, k, r, k, -1).mean((1, 3)) for z in (A, B)])
    H = np.stack([np.where(W[i] > 0, lay[i][0][iy, ix, 3] + W[i], 0) for i in range(len(names))])
    B_ = np.clip(H - (H.max(0) - DEPTH), 0, None) * (W > 0)
    B_ /= B_.sum(0)
    alb, nra, hgt = np.zeros((n, n, 3)), np.zeros((n, n, 4)), np.zeros((n, n))
    for i, q in enumerate(names):
        g = B_[i][..., None]
        alb += lay[i][0][iy, ix, :3] * g
        nra += lay[i][1][iy, ix] * g
        hgt += lay[i][0][iy, ix, 3] * META[q]['height_span'] * B_[i]
    macro = 1 + .08 * (K.perlin(x / 6, y / 6, 5, 220) + .6 * K.perlin(x / 6, y / 6, 2, 221))
    alb *= macro[..., None]
    s = .10
    d = np.round(TO_SUN * s * ppu).astype(int)
    rise = np.roll(hgt, (d[1], -d[0]), (0, 1)) - hgt - s * math.tan(ELEV) * .35
    micro = 1 - .5 * np.clip(rise / .08, 0, 1)
    return alb, nra, micro


def image(name, a):
    h, w = a.shape[:2]
    p = np.ones((h, w, 4), 'f4')
    p[..., :3] = a if a.ndim == 3 else a[..., None]
    im = bpy.data.images.new(name, w, h, alpha=False, float_buffer=True)
    im.colorspace_settings.name = 'Non-Color'
    im.pixels.foreach_set(p[::-1].ravel())
    im.pack()
    return im


def setup(res):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    s = bpy.context.scene
    K.gpu(s)
    s.cycles.samples = 64
    s.cycles.use_denoising = False
    s.cycles.max_bounces = 3
    s.render.resolution_x, s.render.resolution_y = res
    w = bpy.data.worlds.new('w')
    s.world = w
    w.use_nodes = True
    w.node_tree.nodes['Background'].inputs[0].default_value = (.46, .62, .92, 1)
    l = bpy.data.lights.new('sun', 'SUN')
    l.color = (1, .82, .58)
    l.angle = math.radians(.6)
    o = bpy.data.objects.new('sun', l)
    o.rotation_euler = (-SUN).to_track_quat('-Z', 'Y').to_euler()
    s.collection.objects.link(o)
    return s, l, w.node_tree.nodes['Background'].inputs[1]


def ground(cx, cy, size, ppu):
    alb, nra, micro = compose(cx, cy, size, ppu)
    bpy.ops.mesh.primitive_plane_add(size=size, location=(cx, cy, 0))
    ob = bpy.context.object
    m = bpy.data.materials.new('ground')
    m.use_nodes = True
    N, L = m.node_tree.nodes, m.node_tree.links
    b = N['Principled BSDF']
    b.inputs['Specular IOR Level'].default_value = .3

    def tex(name, a):
        t = N.new('ShaderNodeTexImage')
        t.image = image(name, a)
        return t
    key = image('key', alb * micro[..., None])
    fill = image('fill', alb * nra[..., 3:4])
    col = N.new('ShaderNodeTexImage')
    L.new(col.outputs[0], b.inputs['Base Color'])
    nm = N.new('ShaderNodeNormalMap')
    L.new(tex('n', np.dstack([nra[..., :2], np.sqrt(np.clip(1 - ((nra[..., :2] * 2 - 1) ** 2).sum(-1), 0, 1)) * .5 + .5])).outputs[0], nm.inputs['Color'])
    L.new(nm.outputs[0], b.inputs['Normal'])
    L.new(tex('r', nra[..., 2]).outputs[0], b.inputs['Roughness'])
    ob.data.materials.append(m)
    return col, key, fill


def vertex_paint():
    """COLOR_0 with exact white standing for the team colour, as the client bakes it."""
    m = bpy.data.materials.new('vc')
    m.use_nodes = True
    N, L = m.node_tree.nodes, m.node_tree.links
    v, sep, lo, gt, mx = (N.new(f'ShaderNode{k}') for k in ('VertexColor', 'SeparateColor', 'Math', 'Math', 'Mix'))
    v.layer_name = 'Color'
    lo.operation, gt.operation, mx.data_type = 'MINIMUM', 'GREATER_THAN', 'RGBA'
    gt.inputs[1].default_value = .995
    L.new(v.outputs[0], sep.inputs[0])
    L.new(sep.outputs[0], lo.inputs[0])
    L.new(sep.outputs[2], lo.inputs[1])
    L.new(lo.outputs[0], gt.inputs[0])
    L.new(gt.outputs[0], mx.inputs[0])
    L.new(v.outputs[0], mx.inputs[6])
    mx.inputs[7].default_value = (*TEAM, 1)
    b = N['Principled BSDF']
    L.new(mx.outputs[2], b.inputs['Base Color'])
    b.inputs['Roughness'].default_value = .88
    b.inputs['Specular IOR Level'].default_value = .3
    return m


def place(path, x, y, yaw=0, paint=None):
    had = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=path)
    new = [o for o in bpy.data.objects if o not in had]
    root = bpy.data.objects.new('root', None)
    bpy.context.scene.collection.objects.link(root)
    for o in new:
        if o.parent is None:
            o.parent = root
        if o.type != 'MESH':
            continue
        if paint:
            if o.data.color_attributes:
                o.data.color_attributes[0].name = 'Color'
            o.data.materials.clear()
            o.data.materials.append(paint)
            continue
        n = o.data.materials[0].node_tree
        b = next(k for k in n.nodes if k.type == 'BSDF_PRINCIPLED')
        t = next(k for k in n.nodes if k.type == 'TEX_IMAGE' and 'basecolor' in k.image.name)
        t.image.alpha_mode = 'CHANNEL_PACKED'
        for l in list(b.inputs['Alpha'].links):
            n.links.remove(l)
        b.inputs['Alpha'].default_value = 1
        mx = n.nodes.new('ShaderNodeMix')
        mx.data_type, mx.blend_type = 'RGBA', 'MULTIPLY'
        n.links.new(t.outputs[1], mx.inputs[0])
        n.links.new(t.outputs[0], mx.inputs[6])
        mx.inputs[7].default_value = (*TEAM, 1)
        n.links.new(mx.outputs[2], b.inputs['Base Color'])
    root.location, root.rotation_euler = (x, y, 0), (0, 0, yaw)


def camera(at, view):
    """Same law as rig_offset in the client camera, y-up to z-up."""
    t = max(0, min(1, (view - 10) / 75))
    pitch, fov = math.radians(48 + t * 12), math.radians(40)
    d = view / math.tan(fov / 2)
    h = d * math.cos(pitch)
    c = bpy.data.cameras.new('c')
    c.sensor_fit, c.angle_y, c.clip_end = 'VERTICAL', fov, 2000
    o = bpy.data.objects.new('c', c)
    bpy.context.scene.collection.objects.link(o)
    o.location = Vector((*at, .4)) + Vector((h * R[0], -h * R[1], d * math.sin(pitch)))
    o.rotation_euler = (Vector((*at, .4)) - o.location).to_track_quat('-Z', 'Y').to_euler()
    bpy.context.scene.camera = o


def shoot(name, at, view, size, ppu, res=(2560, 1440), props=True, centre=None):
    s, sun, sky = setup(res)
    col, key, fill = ground(*(centre or at), size, ppu)
    paint = vertex_paint()
    if props:
        place(KEEP, 0, 0)
        for u, x, y, r in (('spearman', 1.7, -3.7, .3), ('spearman', 2.3, -3.4, .3), ('spearman', 2.0, -4.3, .3), ('knight', -1.9, -4.4, 2.6),
                           ('spearman', -10.6, -2.2, 1.2), ('spearman', 6.6, 5.6, 1), ('knight', 9.2, 5.0, 4), ('spearman', 11.5, 9.0, 4)):
            f = f'{MODELS}/units/{u}_crusader.glb'
            place(f, x, y, r, paint)
        for f, x, y in (('tree_broadleaf_tall', -9.3, 1.7), ('tree_broadleaf', -8.3, 3.2), ('tree_olive', 4.6, -3.0)):
            if os.path.exists(f'{MODELS}/props/{f}.glb'):
                place(f'{MODELS}/props/{f}.glb', x, y, 0, paint)
    camera(at, view)
    s.render.image_settings.file_format = 'OPEN_EXR'
    s.render.image_settings.color_depth = '32'
    s.view_settings.view_transform = 'Raw'
    total = 0
    # Occlusion belongs to sky light and the crevice tap to sun light, so each light is rendered with its own albedo.
    for tex, a, b in ((key, 4.6, 0), (fill, 0, .36)):
        col.image, sun.energy, sky.default_value = tex, a, b
        s.render.filepath = f'{OUT}/_tmp.exr'
        bpy.ops.render.render(write_still=True)
        total = total + K.pixels(s.render.filepath)[..., :3]
    im = image('sum', total)
    im.colorspace_settings.name = 'Linear Rec.709'
    s.view_settings.view_transform = 'AgX'
    s.view_settings.look = 'AgX - Medium High Contrast'
    s.view_settings.exposure = -.10
    s.render.image_settings.file_format = 'PNG'
    s.render.image_settings.color_depth = '8'
    im.save_render(f'{OUT}/{name}.png', scene=s)
    os.remove(f'{OUT}/_tmp.exr')
    print('wrote', name)


if 'close' in SHOTS:
    shoot('scene_close', (.2, -1.6), 4.2, 24, 128)
if 'game' in SHOTS:
    shoot('scene_game18', (0, 0), 18, 96, 64)
if 'borders' in SHOTS:
    shoot('scene_borders', (6.6, 6.0), 6.5, 32, 128, props=True)
