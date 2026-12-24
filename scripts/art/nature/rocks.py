"""Rock broken along its beds: cliffs, fallen blocks, scree and river gravel."""

import math

import bmesh
from mathutils import Matrix, Vector, noise
from mathutils.bvhtree import BVHTree
from mathutils.geometry import points_in_planes

from kit import linear, mixed, scaled
from sculpt import STONE, Sculpt

PALE, WARM, DEEP = linear(0xCDBE9F), linear(0xB39468), linear(0x7D6C55)
MOSS, SOIL = linear(0x7C8248), linear(0x86704D)


def block(s, centre, size, turn=0.0, tilt=(0.0, 0.0), cuts=5, rough=0.16, bevel=0.05, tint=None, moss=0.0):
    """Convex block bounded by fracture planes, edges knocked off. `size` is full width, height, depth."""
    roll = s.random.uniform
    planes = []
    for axis in range(3):
        for sign in (-1, 1):
            n = Vector((roll(-rough, rough), roll(-rough, rough), roll(-rough, rough)))
            n[axis] = sign
            planes.append((n.normalized(), roll(0.88, 1.0)))
    for _ in range(cuts):
        n = Vector([s.random.choice((-1, 1)) * roll(0.35, 1.0) for _ in range(3)]).normalized()
        planes.append((n, roll(1.05, 1.28)))
    points, _ = points_in_planes([(*n, -d) for n, d in planes])
    bm = bmesh.new()
    for p in points:
        bm.verts.new(p)
    hull = bmesh.ops.convex_hull(bm, input=bm.verts)
    bmesh.ops.delete(bm, geom=[g for g in {*hull["geom_interior"], *hull["geom_unused"]} if isinstance(g, bmesh.types.BMVert)], context="VERTS")
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=0.06)
    bmesh.ops.dissolve_limit(bm, angle_limit=math.radians(7), verts=bm.verts, edges=bm.edges)
    if bevel:
        bmesh.ops.bevel(bm, geom=list(bm.edges), offset=bevel, segments=1, affect="EDGES", clamp_overlap=True)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.normal_update()
    spin = Matrix.Rotation(turn, 3, "Y") @ Matrix.Rotation(tilt[0], 3, "X") @ Matrix.Rotation(tilt[1], 3, "Z")
    half = Vector(size) / 2
    tone = scaled(tint or mixed(PALE, WARM, roll(0.0, 0.75)), roll(0.86, 1.08))
    out, colors, faces = [], [], []
    for face in bm.faces:
        base = len(out)
        for v in face.verts:
            p = spin @ Vector((v.co.x * half.x, v.co.y * half.y, v.co.z * half.z)) + Vector(centre)
            up = (spin @ v.normal).y
            own = scaled(tone, 0.80 + 0.20 * max(0.0, up) + 0.16 * noise.noise(p * 2.3))
            if moss:
                own = mixed(own, MOSS, max(0.0, min(0.85, (up - 0.35) * 1.4 * moss * (0.7 + noise.noise(p * 3) * 1.2))))
            out.append(p)
            colors.append(own)
        faces.append(tuple(range(base, base + len(face.verts))))
    bm.free()
    s.add(out, faces, colors, STONE)


def mound(s, rx, rz, height, color, seg=14, back=False):
    """Low heap; with `back` its rear half stands full height against a face."""
    rings = [(1.0, 0.0), (0.72, 0.38), (0.40, 0.75), (0.0, 1.0)]
    points, colors, faces = [], [], []
    for k, (r, h) in enumerate(rings[:-1]):
        for i in range(seg):
            a = math.tau * i / seg
            c, sn = math.cos(a), math.sin(a)
            wobble = 1 + 0.22 * noise.noise(Vector((c * 1.7, sn * 1.7, len(s.name) + k)))
            y = h * height
            if back and sn < 0:
                y = height * (h + (1 - h) * min(1.0, -sn * 1.4)) * (1 - 0.5 * abs(c) ** 3)
            points.append((c * rx * r * wobble, y - 0.02, sn * rz * r * (wobble if not back or sn > 0 else 0.6)))
            colors.append(scaled(color, 0.86 + 0.14 * h))
    points.append((0, height, 0))
    colors.append(color)
    for k in range(len(rings) - 2):
        for i in range(seg):
            a, b = k * seg + i, k * seg + (i + 1) % seg
            faces.append((a, a + seg, b + seg, b))
    top = (len(rings) - 2) * seg
    faces += [(top + (i + 1) % seg, top + i, len(points) - 1) for i in range(seg)]
    s.add(points, faces, colors, STONE)


def buttress(n, low):
    """Pillars of sound rock standing out of a cliff, jointed upright and bedded level. Its back (-z) goes into the face."""
    s = Sculpt("cliff_buttress", n)
    tall = (3.0, 2.3, 3.7)[n - 1]
    # x, z, width, depth, share of the height
    pillars = [(0.05, 0.12, 0.95, 1.15, 1.0), (-0.66, -0.10, 0.80, 0.95, 0.80), (0.70, -0.06, 0.74, 0.95, 0.62), (-0.24, 0.52, 0.72, 0.62, 0.50), (0.42, 0.50, 0.60, 0.60, 0.33), (-0.98, 0.18, 0.52, 0.60, 0.30)]
    if n == 2:
        pillars = [(-x, z, w, d, h) for x, z, w, d, h in pillars[:5]]
    for index, (x, z, w, d, share) in enumerate(pillars[: 4 if low else 6]):
        high, y = tall * share * s.random.uniform(0.94, 1.06), -0.30
        turn = x * 0.45 + s.random.uniform(-0.08, 0.08)
        beds = 1 if low else max(1, round(high / 0.85))
        tint = mixed(PALE, WARM, s.random.uniform(0.1, 0.7))
        for bed in range(beds):
            h = (high + 0.30) / beds
            k = 1 - 0.13 * bed / max(1, beds - 1) if beds > 1 else 0.94
            slip = s.random.uniform(-0.035, 0.035) if bed else 0.0
            block(s, (x + slip, y + h / 2, z - 0.10 * bed / beds + slip), (w * k * 1.12, h * 1.09, d * k * 1.08), turn=turn + slip * 2, tilt=(-0.05, 0.0), cuts=3 if low else 4, rough=0.085, bevel=0 if low else 0.05, tint=scaled(tint, s.random.uniform(0.92, 1.06)), moss=0.75 if bed == beds - 1 else 0.3)
            if bed and not low and s.random.random() < 0.6:
                block(s, (x + s.random.uniform(-0.1, 0.1), y + 0.02, z + d * 0.10), (w * 1.22, 0.10, d * 1.02), turn=turn, cuts=2, rough=0.10, bevel=0.10, tint=scaled(tint, 1.05), moss=0.6)
            y += h
    for i in range(0 if low else 8):
        size = s.random.uniform(0.12, 0.36)
        block(s, (s.random.uniform(-1.15, 1.15), size * 0.25, s.random.uniform(0.72, 1.15)), (size * 1.3, size * 0.8, size), turn=s.random.uniform(0, 3), cuts=4, bevel=0.07)
    return s


def ledge(n, low):
    """Shelf of thin beds along a slope or a cliff's lip."""
    s = Sculpt("cliff_ledge", n)
    for bed in range(3):
        count = 2 if low else (4, 3, 2)[bed]
        wide = 2.7 - bed * (0.55 if n != 2 else 0.25)
        shift = (0, 0.18, -0.2)[n - 1] * bed
        x = -wide / 2
        for i in range(count):
            w = wide / count * s.random.uniform(0.8, 1.2)
            deep = (1.15 - bed * 0.27) * s.random.uniform(0.86, 1.1)
            block(s, (x + w / 2 + shift, -0.05 + bed * 0.24, deep / 2 - 0.5), (w * 1.08, 0.30, deep), turn=s.random.uniform(-0.10, 0.10), tilt=(s.random.uniform(-0.03, 0.05), 0), cuts=3, rough=0.10, bevel=0 if low else 0.07, tint=mixed(PALE, WARM, (0.7, 0.2, 0.45)[bed]), moss=0.75)
            x += w
    return s


def fallen(n, low):
    """Blocks that came off a cliff, split where they landed."""
    s = Sculpt("rock_fallen", n)
    big = (1.15, 0.85, 1.5, 0.7)[n - 1]
    bevel = 0 if low else 0.055
    block(s, (0, big * 0.30, 0), (big * 1.2, big * 0.86, big * 0.95), turn=0.4 * n, tilt=(0.22, -0.18), cuts=6, bevel=bevel, moss=0.8)
    if n != 4:
        block(s, (big * 0.80, big * 0.17, big * 0.22), (big * 0.55, big * 0.55, big * 0.62), turn=1.1 * n, tilt=(-0.35, 0.3), cuts=5, bevel=bevel, moss=0.4)
    for i in range(3 if low else 9):
        a, size = s.random.uniform(0, math.tau), big * s.random.uniform(0.10, 0.26)
        r = big * s.random.uniform(0.75, 1.15)
        block(s, (math.cos(a) * r, size * 0.24, math.sin(a) * r * 0.85), (size * 1.3, size * 0.8, size), turn=a * 3, cuts=4, bevel=0 if low else 0.07)
    return s


def talus(n, low):
    """Fan of broken stone against a cliff's foot, high at the back (-z), coarser toward its toe."""
    s = Sculpt("talus", n)
    wide, tall = (1.35, 1.0, 1.7)[n - 1], (0.62, 0.42, 0.75)[n - 1]
    mound(s, wide, 1.15, tall, scaled(mixed(PALE, SOIL, 0.35), 0.92), back=True)
    _, points, faces, *_ = s.pieces[0]
    heap = BVHTree.FromPolygons(points, faces)
    for i in range(24 if low else 84):
        x, t = s.random.uniform(-0.95, 0.95), s.random.random() ** 0.8
        z = -0.35 + t * 1.45 * (1 - 0.35 * x * x)
        size = (0.10 + 0.20 * t * s.random.random() + 0.05 * s.random.random()) * (1.5 if low else 1.0)
        hit = heap.ray_cast(Vector((x * wide, 5, z)), Vector((0, -1, 0)))[0]
        y = hit.y if hit else 0.0
        block(s, (x * wide, y + size * 0.16, z), (size * 1.35, size * 0.75, size), turn=s.random.uniform(0, 3.1), tilt=(0.35 * (1 - t), s.random.uniform(-0.3, 0.3)), cuts=2, bevel=0 if low or size < 0.21 else 0.08, tint=scaled(mixed(PALE, WARM, s.random.random() * 0.8), s.random.uniform(0.85, 1.1)))
    return s


def gravel(n, low):
    """Bar of washed gravel for a river's edge, pointed along the current (x)."""
    s = Sculpt("gravel_bar", n)
    wide, deep = (1.6, 1.1, 2.1)[n - 1], (0.55, 0.45, 0.62)[n - 1]
    mound(s, wide, deep, 0.085, linear(0xBFB08F), seg=18)
    for i in range(14 if low else 70):
        a, r = s.random.uniform(0, math.tau), s.random.random() ** 0.6 * 0.95
        size = s.random.uniform(0.045, 0.13) * (1.5 if low else 1.0)
        tint = scaled(s.random.choice((PALE, WARM, linear(0x9A958A), linear(0xD9CFB8), linear(0x8C7A66))), s.random.uniform(0.85, 1.1))
        x, z = math.cos(a) * r * wide, math.sin(a) * r * deep
        s.ball((x, 0.085 * (1 - r) + size * 0.10, z), (size, size * 0.42, size * 0.72), tint, STONE, seg=5 if low else 6, rings=2, low=-0.2)
    return s


def boulder(n, low):
    s = Sculpt("prop_boulder", n)
    size = (0.85, 1.05, 0.70)[n - 1]
    block(s, (0, size * 0.27, 0), (size * 1.1, size * 0.75, size * 0.9), turn=n, tilt=(0.12, 0.10), cuts=7, bevel=0 if low else 0.07, moss=0.7)
    if n == 2:
        block(s, (-0.55, 0.13, 0.25), (0.45, 0.36, 0.42), turn=0.7, cuts=5, bevel=0 if low else 0.07)
    return s


def rock(n, low):
    s = Sculpt("prop_rock", n)
    for i in range(n if n < 4 else 2):
        size = 0.42 / (1 + i * 0.7)
        a = i * 2.3
        block(s, (math.cos(a) * 0.27 * min(i, 1), size * 0.22, math.sin(a) * 0.27 * min(i, 1)), (size * 1.25, size * 0.7, size), turn=n + i, tilt=(0.1, -0.1), cuts=5, bevel=0 if low else 0.07, moss=0.35)
    return s


def pebbles(n, low):
    s = Sculpt("prop_pebbles", n)
    for i in range(6 if low else 13):
        a, r, size = s.random.uniform(0, math.tau), s.random.random() ** 0.5 * 0.42, s.random.uniform(0.04, 0.10)
        s.ball((math.cos(a) * r, size * 0.15, math.sin(a) * r), (size, size * 0.5, size * 0.75), scaled(mixed(PALE, WARM, s.random.random()), s.random.uniform(0.8, 1.1)), STONE, seg=6, rings=3, low=-0.4)
    return s


def _levels(build, n):
    return lambda detail: build(n, detail > 0)


ROCKS = {}
for build, name, count in ((buttress, "cliff_buttress", 3), (ledge, "cliff_ledge", 3), (fallen, "rock_fallen", 4), (talus, "talus", 3), (gravel, "gravel_bar", 3), (boulder, "prop_boulder", 3), (rock, "prop_rock", 3), (pebbles, "prop_pebbles", 2)):
    for n in range(1, count + 1):
        ROCKS[f"{name}_{n}"] = (_levels(build, n), 2)
