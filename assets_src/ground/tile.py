"""Periodic modelling kit: everything is built on an 8x8 torus, then photographed straight down in Cycles."""
import bpy, bmesh, math, os, struct, subprocess, zlib
import numpy as np
from mathutils import Vector

T = 8.0
RES = 1024
PAD = 0.9
TMP = os.environ.get('GROUND_TMP', '/tmp')


def sow(rng, spacing):
    """Jittered periodic lattice, for leaves too many to throw one dart at a time."""
    n = round(T / spacing)
    i, j = np.meshgrid(np.arange(n), np.arange(n))
    p = np.stack([i.ravel() + .5 * (j.ravel() % 2), j.ravel()], 1) + rng.uniform(-.45, .45, (n * n, 2))
    return (p * T / n) % T


def lin(h):
    c = np.array([(h >> s & 255) / 255 for s in (16, 8, 0)])
    return np.where(c <= .04045, c / 12.92, ((c + .055) / 1.055) ** 2.4)


def srgb(x):
    x = np.clip(x, 0, 1)
    return np.where(x <= .0031308, x * 12.92, 1.055 * x ** (1 / 2.4) - .055)


def mix(a, b, t):
    t = np.asarray(t)[..., None] if np.ndim(t) else t
    return a + (b - a) * t


def step(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def perlin(x, y, cells, seed, ycells=None):
    ny = ycells or cells
    g = np.random.default_rng(seed).uniform(0, math.tau, (ny, cells))
    u, v = np.asarray(x) / T * cells, np.asarray(y) / T * ny
    i, j = np.floor(u).astype(int), np.floor(v).astype(int)
    fu, fv = u - i, v - j
    su, sv = (t * t * t * (t * (t * 6 - 15) + 10) for t in (fu, fv))

    def corner(a, b):
        q = g[(j + b) % ny, (i + a) % cells]
        return np.cos(q) * (fu - a) + np.sin(q) * (fv - b)
    p = corner(0, 0) * (1 - su) + corner(1, 0) * su
    q = corner(0, 1) * (1 - su) + corner(1, 1) * su
    return 1.5 * (p * (1 - sv) + q * sv)


def fbm(x, y, cells, seed, octaves=3, ycells=None):
    return sum(perlin(x, y, cells << o, seed + o * 17, (ycells or cells) << o) * .5 ** o for o in range(octaves))


def lattice(n=RES):
    a = np.arange(n) * T / n
    return np.meshgrid(a, a)


def sample(field, x, y):
    n = field.shape[0]
    u, v = np.asarray(x) / T * n, np.asarray(y) / T * n
    i, j = np.floor(u).astype(int), np.floor(v).astype(int)
    a, b = u - i, v - j
    f = lambda p, q: field[q % n, p % n]
    return (f(i, j) * (1 - a) + f(i + 1, j) * a) * (1 - b) + (f(i, j + 1) * (1 - a) + f(i + 1, j + 1) * a) * b


def blur(f, sigma):
    """Gaussian on the torus, sigma in world units."""
    n = f.shape[0]
    k = np.fft.fftfreq(n, T / n) * math.tau
    g = np.exp(-.5 * (sigma * k) ** 2)
    return np.fft.ifft2(np.fft.fft2(f) * g[:, None] * g[None]).real


def carve(h, sigma=.05, worn=.10, dirt=.30, gain=22):
    """The building kit's painted bevel, for sculpted surfaces: pale where edges stand proud, dark where dirt gathers."""
    k = np.clip((h - blur(h, sigma)) * gain, -1, 1)
    return 1 + np.where(k > 0, worn * k, dirt * k)


def wrap(d):
    return d - T * np.round(d / T)


def stones(P, x, y, squash=1.0, weight=None, soft=0.0):
    """Voronoi stones: owner, distance in to the joint, offset from the owner's centre.
    `soft` rounds corners by blending the nearest joints."""
    w = np.zeros(len(P)) if weight is None else weight
    best, own = np.full(x.shape, 1e9), np.zeros(x.shape, int)
    for i, p in enumerate(P):
        d = (wrap(x - p[0]) / squash) ** 2 + wrap(y - p[1]) ** 2 - w[i]
        m = d < best
        best[m], own[m] = d[m], i
    ox, oy = wrap(x - P[own, 0]), wrap(y - P[own, 1])
    edge = np.full(x.shape, 1e9) if not soft else np.zeros(x.shape)
    for i, p in enumerate(P):
        ux, uy = wrap(p[0] - P[own, 0]) / squash, wrap(p[1] - P[own, 1])
        L = np.hypot(ux, uy)
        me = L < 1e-9
        L = np.where(me, 1, L)
        d = (L * L - w[i] + w[own]) / (2 * L) - (ox / squash * ux + oy * uy) / L
        d[me] = 1e9
        if soft:
            edge += np.exp(-np.clip(d, -1, 50 * soft) / soft)
        else:
            edge = np.minimum(edge, d)
    if soft:
        edge = -soft * np.log(np.maximum(edge, 1e-12))
    return own, edge, ox, oy


def facets(rng, x, y, count, tilt, jump, squash=1.0, step_=.45):
    """Chiselled surface: tilted planes meeting in crisp arrises, with part of each mismatch left as a small ledge."""
    P = rng.uniform(0, T, (count, 2))
    size = T / math.sqrt(count)
    g = rng.normal(0, tilt, (count, 2))
    z = rng.uniform(-.5, .5, count) * jump
    k = (jump + tilt * size) / size ** 2
    top, own = np.full(x.shape, -1e9), np.zeros(x.shape, int)
    for i, p in enumerate(P):
        dx, dy = wrap(x - p[0]), wrap(y - p[1])
        q = z[i] + g[i, 0] * dx + g[i, 1] * dy - k * ((dx / squash) ** 2 + dy ** 2)
        m = q > top
        top[m], own[m] = q[m], i
    dx, dy = wrap(x - P[own, 0]), wrap(y - P[own, 1])
    return top + step_ * k * ((dx / squash) ** 2 + dy ** 2), own


def scatter(rng, radius, tries, limit=99999, start=None):
    """Dart throwing on the torus. `radius(x, y, rng)` returns radii; large darts should be tried first."""
    P = np.zeros((limit + 1, 3))
    n = 0
    if start is not None:
        n = len(start)
        P[:n] = start
    x, y = rng.uniform(0, T, (2, tries))
    r = radius(x, y, rng)
    for k in np.argsort(-r, kind='stable'):
        if r[k] <= 0:
            break
        d = np.abs(P[:n, :2] - (x[k], y[k]))
        d = np.minimum(d, T - d)
        if n and np.any((d ** 2).sum(1) < (P[:n, 2] + r[k]) ** 2):
            continue
        P[n] = x[k], y[k], r[k]
        n += 1
        if n >= limit:
            break
    return P[:n]


def cells(points, relax=0, squash=1.0):
    """Voronoi polygons on the torus. `squash` stretches cells along x."""
    P = np.array(points, float)
    S = np.array([1 / squash, 1.0])
    off = np.array([(a, b) for a in (-1, 0, 1) for b in (-1, 0, 1)]) * T
    for it in range(relax + 1):
        Q = (P[None] + off[:, None]).reshape(-1, 2) * S
        polys = []
        for p in P * S:
            d = ((Q - p) ** 2).sum(1)
            poly = [np.array(c, float) + p for c in ((-4, -4), (4, -4), (4, 4), (-4, 4))]
            for k in np.argsort(d)[1:28]:
                n = Q[k] - p
                m = (Q[k] + p) @ n / 2
                out = []
                for a, b in zip(poly, poly[1:] + poly[:1]):
                    da, db = a @ n - m, b @ n - m
                    if da <= 0:
                        out.append(a)
                    if da * db < 0:
                        out.append(a + (b - a) * (da / (da - db)))
                poly = out
            polys.append(np.array(poly) / S)
        if it < relax:
            P = np.array([centroid(q) for q in polys])
    return polys


def centroid(q):
    r = np.roll(q, -1, 0)
    w = q[:, 0] * r[:, 1] - r[:, 0] * q[:, 1]
    return ((q + r) * w[:, None]).sum(0) / (3 * w.sum())


class Proto:
    """Triangle soup in local space. `shade` is the painted value per vertex, `soft` a rounder normal to lean on."""
    def __init__(s, V, F, shade, smooth=False, soft=None, lean=0.0):
        s.V, s.F, s.shade, s.smooth = np.asarray(V, float), np.asarray(F, int), np.asarray(shade, float), smooth
        s.soft = np.tile((0., 0., 1.), (len(s.V), 1)) if soft is None else np.asarray(soft, float)
        s.lean = np.full(len(s.V), lean) if np.ndim(lean) == 0 else lean


def from_bmesh(bm, arris=1.10, side=.80, bevels=()):
    """Same paint rule as the building kit: pale worn arrises, darker flanks."""
    bm.normal_update()
    mark = {f for f in bevels if f.is_valid}
    V, F, C = [], [], []
    for f in bm.faces:
        s = side + (1 - side) * max(0, f.normal.z) ** .8
        if f in mark and f.normal.z > .12:
            s = arris
        o = len(V)
        V += [v.co[:] for v in f.verts]
        C += [s] * len(f.verts)
        F += [(o, o + i, o + i + 1) for i in range(1, len(f.verts) - 1)]
    bm.free()
    return Proto(V, F, C)


def cut(bm, p, n):
    g = bm.verts[:] + bm.edges[:] + bm.faces[:]
    r = bmesh.ops.bisect_plane(bm, geom=g, plane_co=p, plane_no=n, clear_outer=True, dist=1e-5)
    e = [x for x in r['geom_cut'] if isinstance(x, bmesh.types.BMEdge)]
    if e:
        bmesh.ops.holes_fill(bm, edges=e, sides=0)


def bevel(bm, w, segments=1):
    bmesh.ops.dissolve_limit(bm, angle_limit=.03, verts=bm.verts[:], edges=bm.edges[:])
    return bmesh.ops.bevel(bm, geom=bm.edges[:], offset=w, segments=segments, profile=.5, affect='EDGES', clamp_overlap=True)['faces']


def rock(rng, cuts=9, flat=.6, width=.07, segments=1):
    """Unit-radius boulder: a box struck by random planes, then bevelled."""
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=2)
    for v in bm.verts:
        v.co = Vector((v.co.x * rng.uniform(.8, 1), v.co.y * rng.uniform(.65, .9), v.co.z * flat))
    for i in range(cuts):
        a = math.tau * (i + rng.uniform(-.35, .35)) / cuts
        z = rng.uniform(.05, 1.0)
        n = Vector((math.cos(a), math.sin(a), z)).normalized()
        cut(bm, n * rng.uniform(.60, .82) * (1 - .32 * n.z), n)
    return from_bmesh(bm, bevels=bevel(bm, width, segments))


class Tile:
    def __init__(s):
        s.parts = []

    def put(s, V, F, col, rough, smooth, soft, lean):
        s.parts.append((V.astype('f4'), F.astype('i4'), np.clip(col, 0, 1).astype('f4'), rough.astype('f4'), smooth, soft.astype('f4'), lean.astype('f4')))

    def ground(s, height, color, rough):
        """`height` is a RES x RES periodic field; indices wrap so the padding is the same surface."""
        n = height.shape[0]
        p = int(PAD / T * n)
        a = np.arange(-p, n + p + 1)
        I, J = np.meshgrid(a, a)
        m = len(a)
        V = np.stack([I * T / n, J * T / n, height[J % n, I % n]], -1).reshape(-1, 3)
        k = np.arange(m * m).reshape(m, m)
        q = np.stack([k[:-1, :-1], k[:-1, 1:], k[1:, 1:], k[1:, :-1]], -1).reshape(-1, 4)
        F = np.concatenate([q[:, [0, 1, 2]], q[:, [0, 2, 3]]])
        c = np.broadcast_to(color, (n, n, 3))[J % n, I % n].reshape(-1, 3)
        r = np.broadcast_to(rough, (n, n))[J % n, I % n].reshape(-1)
        s.put(V, F, c, r, True, np.tile((0, 0, 1.), (len(V), 1)), np.zeros(len(V)))

    def many(s, protos, idx, pos, yaw, scale, color, rough, tilt=None):
        """Instances, repeated across every edge they or their occlusion can reach."""
        idx, pos, yaw, scale, color, rough = (np.asarray(a) for a in (idx, pos, yaw, scale, color, rough))
        tilt = np.zeros((len(idx), 2)) if tilt is None else tilt
        for p, P in enumerate(protos):
            for i in np.flatnonzero(idx == p):
                cy, sy = math.cos(yaw[i]), math.sin(yaw[i])
                R = np.array([[cy, -sy, 0], [sy, cy, 0], [0, 0, 1]])
                tx, ty = tilt[i]
                R = np.array([[1, 0, tx], [0, 1, ty], [-tx, -ty, 1]]) @ R
                V = (P.V * scale[i]) @ R.T + pos[i]
                N = (P.soft / scale[i]) @ R.T
                N /= np.linalg.norm(N, axis=1)[:, None]
                c = color[i] * P.shade[:, None]
                r = np.full(len(V), rough[i])
                lo, hi = V[:, :2].min(0), V[:, :2].max(0)
                for a in (-1, 0, 1):
                    for b in (-1, 0, 1):
                        o = np.array([a * T, b * T])
                        if np.all(hi + o > -PAD) and np.all(lo + o < T + PAD):
                            s.put(V + np.array([*o, 0]), P.F, c, r, P.smooth, N, P.lean)

    def thatch(s, rng, h, form, P, length, width, color, wind=(0, 0), stray=.35, rise=.30, rough=.84):
        """Broad leaves combed down the slopes of `form`, each borrowing that form's normal, so a mound of
        grass takes the light as one carved mass instead of as a thousand needles."""
        n = len(P)
        x, y = P[:, 0], P[:, 1]
        e = .06
        gx = (sample(form, x + e, y) - sample(form, x - e, y)) / (2 * e)
        gy = (sample(form, x, y + e) - sample(form, x, y - e)) / (2 * e)
        a = np.arctan2(-gy + wind[1], -gx + wind[0]) + rng.normal(0, stray, n)
        d = np.stack([np.cos(a), np.sin(a)], 1)
        q = np.stack([-d[:, 1], d[:, 0]], 1)
        up = np.stack([-gx * .7, -gy * .7, np.ones(n)], 1)
        up /= np.linalg.norm(up, axis=1)[:, None]
        bow = rng.uniform(-.25, .25, n)
        V, C, N = [], [], []
        for u, w in ((0, .65), (.35, 1.), (.72, .74), (1., .04)):
            c = np.stack([x, y], 1) + (d * u + q * (bow * u * u)[:, None]) * length[:, None]
            z = sample(h, c[:, 0], c[:, 1]) + length * rise * (1.55 * u - 1.25 * u * u) + .004
            for side in (-1, 0, 1):
                V.append(np.column_stack([c + q * (side * w * width / 2)[:, None], z + abs(side) * w * width * .22]))
                C.append(color * ((.80 + .30 * u) * (1.03 if side == 0 else .985)))
                k = up + np.column_stack([q * side * .28 + d * (.5 - u) * -.16, np.zeros(n)])
                N.append(k / np.linalg.norm(k, axis=1)[:, None])
        V, C, N = (np.stack(k, 1) for k in (V, C, N))
        F = np.array([f for r in range(3) for c in range(2) for o in [r * 3 + c] for f in ((o, o + 1, o + 4), (o, o + 4, o + 3))])
        for i in (-1, 0, 1):
            for j in (-1, 0, 1):
                W = V + np.array([i * T, j * T, 0])
                on = np.all((W[:, :, :2] > -PAD) & (W[:, :, :2] < T + PAD), axis=(1, 2))
                m = int(on.sum())
                if m:
                    s.put(W[on].reshape(-1, 3), (F[None] + np.arange(m)[:, None, None] * 12).reshape(-1, 3), C[on].reshape(-1, 3),
                          np.full(m * 12, rough), True, N[on].reshape(-1, 3), np.full(m * 12, .88))

    def mesh(s):
        off = np.cumsum([0] + [len(p[0]) for p in s.parts])
        V = np.concatenate([p[0] for p in s.parts])
        F = np.concatenate([p[1] + o for p, o in zip(s.parts, off)])
        me = bpy.data.meshes.new('tile')
        me.vertices.add(len(V))
        me.vertices.foreach_set('co', V.ravel())
        me.loops.add(len(F) * 3)
        me.loops.foreach_set('vertex_index', F.ravel())
        me.polygons.add(len(F))
        me.polygons.foreach_set('loop_start', np.arange(len(F), dtype='i4') * 3)
        me.update(calc_edges=True)
        me.polygons.foreach_set('use_smooth', np.concatenate([np.full(len(p[1]), p[4]) for p in s.parts]))
        for name, kind, i in (('alb', 'FLOAT_VECTOR', 2), ('rgh', 'FLOAT', 3), ('sft', 'FLOAT_VECTOR', 5), ('lea', 'FLOAT', 6)):
            a = me.attributes.new(name, kind, 'POINT')
            a.data.foreach_set('vector' if 'VECTOR' in kind else 'value', np.concatenate([p[i] for p in s.parts]).ravel())
        return me


def gpu(scene):
    p = bpy.context.preferences.addons['cycles'].preferences
    scene.render.engine = 'CYCLES'
    scene.render.threads_mode = 'FIXED'
    scene.render.threads = 8
    scene.cycles.device = 'CPU'
    try:
        free = int(subprocess.run(['nvidia-smi', '--query-gpu=memory.free', '--format=csv,noheader,nounits'], capture_output=True, text=True).stdout.split()[0])
    except (OSError, IndexError):
        return
    # A card that fills up mid-render aborts the bake, so leave it alone unless there is clear headroom.
    if free < 6000:
        return
    p.compute_device_type = 'OPTIX'
    p.get_devices()
    for d in p.devices:
        d.use = d.type == 'OPTIX'
    if any(d.use for d in p.devices):
        scene.cycles.device = 'GPU'


def pixels(path):
    im = bpy.data.images.load(path)
    im.colorspace_settings.name = 'Non-Color'
    a = np.empty(im.size[0] * im.size[1] * 4, 'f4')
    im.pixels.foreach_get(a)
    a = a.reshape(im.size[1], im.size[0], 4)[::-1]
    bpy.data.images.remove(im)
    return a


def bake(tile, samples=256, reach=.45):
    """Returns albedo (linear), unit normal (x right, y up the image), height in world units, roughness, occlusion."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    sc = bpy.context.scene
    gpu(sc)
    sc.cycles.samples = samples
    sc.cycles.use_adaptive_sampling = False
    sc.cycles.use_denoising = False
    sc.render.use_persistent_data = True
    sc.render.resolution_x = sc.render.resolution_y = RES
    sc.view_settings.view_transform = 'Raw'
    sc.render.image_settings.file_format = 'OPEN_EXR'
    sc.render.image_settings.color_depth = '32'
    sc.world = bpy.data.worlds.new('w')
    ob = bpy.data.objects.new('tile', tile.mesh())
    sc.collection.objects.link(ob)
    cam = bpy.data.cameras.new('c')
    cam.type = 'ORTHO'
    cam.ortho_scale = T
    co = bpy.data.objects.new('c', cam)
    co.location = (T / 2, T / 2, 20)
    sc.collection.objects.link(co)
    sc.camera = co
    m = bpy.data.materials.new('m')
    m.use_nodes = True
    ob.data.materials.append(m)
    N, L = m.node_tree.nodes, m.node_tree.links
    N.clear()
    em, out = N.new('ShaderNodeEmission'), N.new('ShaderNodeOutputMaterial')
    L.new(em.outputs[0], out.inputs[0])

    def attr(name, o):
        a = N.new('ShaderNodeAttribute')
        a.attribute_name = name
        return a.outputs[o]
    geo = N.new('ShaderNodeNewGeometry')
    nm = N.new('ShaderNodeMix')
    nm.data_type = 'VECTOR'
    nv = [i for i in nm.inputs if i.identifier in ('A_Vector', 'B_Vector')]
    L.new(attr('lea', 'Fac'), nm.inputs[0])
    L.new(geo.outputs['Normal'], nv[0])
    L.new(attr('sft', 'Vector'), nv[1])
    ao = N.new('ShaderNodeAmbientOcclusion')
    ao.inputs['Distance'].default_value = reach
    ao.samples = 1
    pos = N.new('ShaderNodeSeparateXYZ')
    L.new(geo.outputs['Position'], pos.inputs[0])
    pack = N.new('ShaderNodeCombineXYZ')
    L.new(pos.outputs[2], pack.inputs[0])
    L.new(attr('rgh', 'Fac'), pack.inputs[1])
    L.new(ao.outputs['AO'], pack.inputs[2])
    got = []
    for i, src in enumerate((attr('alb', 'Vector'), next(o for o in nm.outputs if o.type == 'VECTOR'), pack.outputs[0])):
        L.new(src, em.inputs[0])
        sc.cycles.samples = samples if i == 2 else max(32, samples // 3)
        sc.render.filepath = f'{TMP}/bake_{os.getpid()}_{i}.exr'
        bpy.ops.render.render(write_still=True)
        got.append(pixels(sc.render.filepath)[..., :3].astype(float))
        os.remove(sc.render.filepath)
    nrm = got[1] / np.linalg.norm(got[1], axis=2, keepdims=True)
    return got[0], nrm, got[2][..., 0], got[2][..., 1], got[2][..., 2]


def write_png(path, a, srgb_tag=False):
    """Written by hand because Blender premultiplies colour by alpha, which would destroy albedo where height is low."""
    a = np.asarray(a)
    h, w, c = a.shape
    raw = np.empty((h, w * c + 1), 'u1')
    raw[:, 0] = 2
    flat = a.reshape(h, w * c).astype('i2')
    raw[:, 1:] = np.diff(flat, axis=0, prepend=np.zeros((1, w * c), 'i2')) & 255
    ck = lambda t, d: struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d))
    with open(path, 'wb') as f:
        f.write(b'\x89PNG\r\n\x1a\n' + ck(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, {3: 2, 4: 6}[c], 0, 0, 0)))
        f.write((ck(b'sRGB', b'\0') if srgb_tag else b'') + ck(b'IDAT', zlib.compress(raw.tobytes(), 9)) + ck(b'IEND', b''))


def read_png(path):
    """Inverse of write_png only: 8 bit, up filter."""
    b = open(path, 'rb').read()
    w, h, _, t = struct.unpack('>IIBB', b[16:26])
    c = {2: 3, 6: 4}[t]
    d, i = b'', 8
    while i < len(b):
        n = struct.unpack('>I', b[i:i + 4])[0]
        if b[i + 4:i + 8] == b'IDAT':
            d += b[i + 8:i + 8 + n]
        i += n + 12
    raw = np.frombuffer(zlib.decompress(d), 'u1').reshape(h, w * c + 1)
    return (np.cumsum(raw[:, 1:].astype('i8'), 0) & 255).astype('u1').reshape(h, w, c)
