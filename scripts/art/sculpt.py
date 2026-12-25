"""Vertex-coloured shapes for people, animals, engines and nature.

Axes are the game's: x to the side, y up, z forward. Every vertex carries a
linear colour and a surface class (TEXCOORD_1.x); the actor shader draws weave,
mail and bark from the class. Exact white is the owner's colour, so shading
never touches it. Files are written straight to GLB, one node per rig part with
its origin on the joint.
"""

import json
import math
import random
import struct

import numpy as np
from mathutils import Vector, noise
from mathutils.bvhtree import BVHTree

from kit import linear, mixed, scaled

STONE, TIMBER, METAL, CLOTH, SKIN, LEATHER, MAIL, LEAF = range(8)
TEAM = (1.0, 1.0, 1.0)
CREASE = math.cos(math.radians(48))


class Sculpt:
    # Share of the usual sides round lofts, tubes and balls get; figures in a crowd need fewer.
    coarse = 1.0
    # Share of its triangles a finished model keeps.
    share = 1.0
    # Which pieces keep all of theirs: a thin flat thing folds up when edges go.
    spared = range(0)

    def __init__(self, name, seed=0, unit=1.0):
        self.name, self.unit = name, unit
        self.random = random.Random(f"{name}{seed}")
        self.pivots, self.marks, self.pieces = {}, {}, []
        self.part = "Body"
        self.joint("Body", (0, 0, 0))

    def joint(self, name, at):
        self.pivots[name] = Vector(at)
        return name

    def add(self, points, faces, color, surface):
        """`color` is one colour or one per point."""
        points = [Vector(p) for p in points]
        colors = [color] * len(points) if isinstance(color[0], float) else list(color)
        self.pieces.append((self.part, points, faces, colors, surface))

    # -- shapes -----------------------------------------------------------

    def loft(self, rings, color, surface, seg=12, power=2.0, fold=None, caps=(True, True), at=(0, 0)):
        """Upright body of (y, rx, rz, cz=0, cx=0, color=None) sections. `fold(angle, t)` scales the radius."""
        seg = max(5, round(seg * self.coarse))
        points, colors, faces = [], [], []
        for k, ring in enumerate(rings):
            y, rx, rz, cz, cx, own = (*ring, *(0, 0, None)[len(ring) - 3 :])
            for i in range(seg):
                angle = 2 * math.pi * (i + 0.5) / seg
                c, s = math.cos(angle), math.sin(angle)
                r = 1 / (abs(c) ** power + abs(s) ** power) ** (1 / power)
                if fold:
                    r *= fold(angle, k / max(1, len(rings) - 1))
                points.append((at[0] + cx + c * r * rx, y, at[1] + cz + s * r * rz))
                colors.append(own or color)
        self._skin(points, colors, faces, len(rings), seg, caps)
        self.add(points, faces, colors, surface)

    def _skin(self, points, colors, faces, rings, seg, caps):
        for k in range(rings - 1):
            for i in range(seg):
                a, b = k * seg + i, k * seg + (i + 1) % seg
                faces.append((a, a + seg, b + seg, b))
        rising = points[-1][1] >= points[0][1] if rings > 1 else True
        if not rising:
            faces[:] = [f[::-1] for f in faces]
        for wanted, ring, up in ((caps[0], 0, not rising), (caps[1], rings - 1, rising)):
            if not wanted:
                continue
            row = [ring * seg + i for i in range(seg)]
            centre = len(points)
            points.append(tuple(sum(points[i][k] for i in row) / seg for k in range(3)))
            colors.append(colors[row[0]])
            for i in range(seg):
                pair = (row[(i + 1) % seg], row[i]) if up else (row[i], row[(i + 1) % seg])
                faces.append((centre, *pair))

    def tube(self, path, radii, color, surface, seg=8, side=(1, 0, 0), caps=True, power=2.0):
        """Tube along a path; a radius is a number or (toward `side`, across it)."""
        seg = max(3, round(seg * self.coarse)) if seg > 4 else seg
        path = [Vector(p) for p in path]
        if not isinstance(radii, (list, tuple)) or (isinstance(radii, tuple) and len(path) != len(radii)):
            radii = [radii] * len(path)
        colors_in = list(color) if not isinstance(color[0], float) else [color] * len(path)
        points, colors, faces = [], [], []
        for k, p in enumerate(path):
            along = (path[min(k + 1, len(path) - 1)] - path[max(k - 1, 0)]).normalized()
            u = Vector(side)
            u = u - along * u.dot(along)
            if u.length < 1e-3:
                u = Vector((0, 0, 1)) - along * along.z
            u.normalize()
            v = along.cross(u)
            ru, rv = radii[k] if isinstance(radii[k], (tuple, list)) else (radii[k], radii[k])
            for i in range(seg):
                angle = 2 * math.pi * (i + 0.5) / seg
                c, s = math.cos(angle), math.sin(angle)
                r = 1 / (abs(c) ** power + abs(s) ** power) ** (1 / power)
                points.append(p + u * (c * r * ru) + v * (s * r * rv))
                colors.append(colors_in[k])
        for k in range(len(path) - 1):
            for i in range(seg):
                a, b = k * seg + i, k * seg + (i + 1) % seg
                faces.append((a, b, b + seg, a + seg))
        if caps:
            for ring, flip in ((0, True), (len(path) - 1, False)):
                row = [ring * seg + i for i in range(seg)]
                points.append(sum((points[i] for i in row), Vector()) / seg)
                colors.append(colors_in[ring])
                for i in range(seg):
                    pair = (row[i], row[(i + 1) % seg])
                    faces.append((len(points) - 1, *(pair[::-1] if flip else pair)))
        self.add(points, faces, colors, surface)

    def ball(self, centre, radii, color, surface, seg=10, rings=6, low=-1.0, high=1.0, fold=None):
        """Ellipsoid, or the slice of one between two heights in -1..1."""
        rings = max(3, round(rings * self.coarse))
        rx, ry, rz = radii if isinstance(radii, (tuple, list)) else (radii,) * 3
        a0, a1 = math.asin(low), math.asin(high)
        rows = []
        for k in range(rings + 1):
            a = a0 + (a1 - a0) * k / rings
            r = max(math.cos(a), 0.04)
            rows.append((centre[1] + math.sin(a) * ry, rx * r, rz * r))
        self.loft(rows, color, surface, seg, fold=fold, at=(centre[0], centre[2]))

    def box(self, centre, size, color, surface, turn=None, taper=1.0):
        points = []
        for y in (-0.5, 0.5):
            k = taper if y > 0 else 1.0
            for x, z in ((-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)):
                p = Vector((x * size[0] * k, y * size[1], z * size[2] * k))
                points.append((turn @ p if turn else p) + Vector(centre))
        self.add(points, [(0, 1, 2, 3), (7, 6, 5, 4), (0, 4, 5, 1), (1, 5, 6, 2), (2, 6, 7, 3), (3, 7, 4, 0)], color, surface)

    def sheet(self, surface_at, columns, rows, color, surface, back=None, gap=0.006):
        """Cloth over (u, v) in 0..1, u to the right and v downward seen from its face. Closed at the back."""
        grid = [[Vector(surface_at(i / columns, j / rows)) for i in range(columns + 1)] for j in range(rows + 1)]
        own = color if callable(color) else lambda u, v: color
        colors = [own(i / columns, j / rows) for j in range(rows + 1) for i in range(columns + 1)]
        flat = [p for row in grid for p in row]
        width = columns + 1
        faces = [(j * width + i, (j + 1) * width + i, (j + 1) * width + i + 1, j * width + i + 1) for j in range(rows) for i in range(columns)]
        self.add(flat, faces, colors, surface)
        normals = [Vector() for _ in flat]
        for f in faces:
            n = (flat[f[1]] - flat[f[0]]).cross(flat[f[2]] - flat[f[0]])
            for i in f:
                normals[i] += n
        behind = [p - n.normalized() * gap for p, n in zip(flat, normals)]
        self.add(behind, [f[::-1] for f in faces], [back or c for c in colors], surface)

    def slab(self, outline, thick, place, color, surface, rim=None, dome=0.0, back=None):
        """Convex plate. `outline` is counter-clockwise seen from its face; `place(a, b, d)` puts (a, b) at depth d."""
        n = len(outline)
        ca, cb = sum(p[0] for p in outline) / n, sum(p[1] for p in outline) / n
        rings = (1.0, 0.86, 0.45) if rim else (1.0, 0.5)

        def ring(k, d):
            return [place(ca + (a - ca) * k, cb + (b - cb) * k, d) for a, b in outline]

        def band(outer, inner, tint, kind):
            self.add(outer + inner, [(i, (i + 1) % n, n + (i + 1) % n, n + i) for i in range(n)], tint, kind)

        lifts = [thick / 2 + dome * (1 - k * k) for k in rings]
        faces = [ring(k, d) for k, d in zip(rings, lifts)]
        if rim:
            band(ring(1.0, lifts[0] + 0.004), ring(rings[1], lifts[1] + 0.004), rim, METAL)
        for a, b in list(zip(faces, faces[1:]))[1 if rim else 0 :]:
            band(a, b, color, surface)
        middle = place(ca, cb, thick / 2 + dome)
        self.add(faces[-1] + [middle], [(i, (i + 1) % n, n) for i in range(n)], color, surface)
        edge, rear = rim or color, ring(1.0, -thick / 2)
        band(rear, faces[0], edge, METAL if rim else surface)
        self.add(rear + [place(ca, cb, -thick / 2 + dome * 0.7)], [((i + 1) % n, i, n) for i in range(n)], back or color, LEATHER if back else surface)

    # -- output -----------------------------------------------------------

    def shade(self, reach=0.16, depth=0.72, alone=(), rays=28):
        """Darken what is hidden. Parts listed in `alone` move too freely to shade anything but themselves."""
        reach *= self.unit
        spots = [d for d in (Vector((random.Random(i).gauss(0, 1), random.Random(i + 99).gauss(0, 1), random.Random(i + 777).gauss(0, 1))).normalized() for i in range(rays))]
        trees = {}

        def tree(names):
            if names not in trees:
                points, faces = [], []
                for part, p, f, *_ in self.pieces:
                    if part in names:
                        faces += [tuple(i + len(points) for i in face) for face in f]
                        points += p
                trees[names] = BVHTree.FromPolygons(points, faces)
            return trees[names]

        held = frozenset(p[0] for p in self.pieces) - frozenset(alone)
        for index, (part, points, faces, colors, surface) in enumerate(self.pieces):
            against = tree(frozenset((part,)) if part in alone else held)
            normals = [Vector() for _ in points]
            for f in faces:
                n = (points[f[1]] - points[f[0]]).cross(points[f[2]] - points[f[0]])
                for i in f:
                    normals[i] += n
            out = []
            for p, n, c in zip(points, normals, colors):
                if min(c) > 0.999 or n.length < 1e-12:
                    out.append(c)
                    continue
                n = n.normalized()
                start, dark = p + n * reach * 0.02, 0.0
                for d in spots:
                    way = (n + d * 0.98).normalized()
                    hit = against.ray_cast(start, way, reach)
                    if hit[0]:
                        dark += 1 - hit[3] / reach
                k = 1 - depth * dark / rays
                out.append(tuple(v * k for v in c))
            self.pieces[index] = (part, points, faces, out, surface)
        return self

    def reduced(self):
        """Collapse edges until `share` of the triangles is left."""
        if self.share >= 1:
            return self
        import bpy

        pieces = []
        for part in dict.fromkeys(piece[0] for piece in self.pieces):
            points, faces, colors, kinds = [], [], [], []
            for n, (own, shape, sides, tints, surface) in enumerate(self.pieces):
                if own == part and n not in self.spared:
                    faces += [tuple(i + len(points) for i in f) for f in sides]
                    kinds += [surface] * len(sides)
                    points += shape
                    colors += tints
            if not faces:
                continue
            mesh = bpy.data.meshes.new("whole")
            mesh.from_pydata(points, [], faces)
            mesh.color_attributes.new("Col", "FLOAT_COLOR", "POINT").data.foreach_set("color", [v for c in colors for v in (*c, 1.0)])
            mesh.attributes.new("kind", "INT", "FACE").data.foreach_set("value", kinds)
            obj = bpy.data.objects.new("whole", mesh)
            bpy.context.scene.collection.objects.link(obj)
            collapse = obj.modifiers.new("collapse", "DECIMATE")
            collapse.ratio, collapse.use_collapse_triangulate = self.share, True
            thin = obj.evaluated_get(bpy.context.evaluated_depsgraph_get()).to_mesh()
            places = [v.co.copy() for v in thin.vertices]
            tints = [tuple(c.color)[:3] for c in thin.color_attributes["Col"].data]
            tints = [TEAM if min(c) > 0.998 else tuple(min(v, 0.99) for v in c) if min(c) > 0.99 else c for c in tints]
            for surface in sorted(set(kinds)):
                chosen = [tuple(p.vertices) for p, k in zip(thin.polygons, thin.attributes["kind"].data) if k.value == surface]
                used = {i: n for n, i in enumerate(dict.fromkeys(i for f in chosen for i in f))}
                if chosen:
                    pieces.append((part, [places[i] for i in used], [tuple(used[i] for i in f) for f in chosen], [tints[i] for i in used], surface))
            bpy.data.objects.remove(obj)
            bpy.data.meshes.remove(mesh)
        self.pieces = pieces + [self.pieces[n] for n in self.spared]
        self.spared = range(0)
        return self

    def triangles(self):
        return sum(len(f) - 2 for _, _, faces, *_ in self.pieces for f in faces)

    def bounds(self):
        points = np.array([p for _, points, *_ in self.pieces for p in points]) * self.unit
        return points.min(0), points.max(0)

    def _mesh(self, part):
        positions, normals, colors, classes, indices = [], [], [], [], []
        origin = self.pivots[part]
        for own, points, faces, tints, surface in self.pieces:
            if own != part:
                continue
            triangles = [(f[0], f[i], f[i + 1]) for f in faces for i in range(1, len(f) - 1)]
            around, flat = {}, []
            for t in triangles:
                n = (points[t[1]] - points[t[0]]).cross(points[t[2]] - points[t[0]])
                flat.append(n)
                for i in t:
                    around.setdefault(tuple(round(v, 5) for v in points[i]), []).append(n)
            seen = {}
            for t, n in zip(triangles, flat):
                if n.length < 1e-12:
                    continue
                facing = n.normalized()
                for i in t:
                    near = [m for m in around[tuple(round(v, 5) for v in points[i])] if m.length > 1e-12 and m.normalized().dot(facing) > CREASE]
                    normal = sum(near, Vector()).normalized()
                    key = (i, *(round(v, 2) for v in normal))
                    if key not in seen:
                        seen[key] = len(positions)
                        positions.append((points[i] - origin) * self.unit)
                        normals.append(normal)
                        colors.append((*tints[i], 1.0))
                        classes.append((float(surface), 0.0))
                    indices.append(seen[key])
        return positions, normals, colors, classes, indices

    def write(self, path):
        document = {"asset": {"version": "2.0", "generator": "saladin art"}, "scene": 0, "scenes": [{"nodes": []}], "nodes": [], "meshes": [], "accessors": [], "bufferViews": [], "materials": [{"name": "actor"}]}
        blob = bytearray()

        def accessor(values, kind, code, target):
            data = np.asarray(values, "<u4" if code == 5125 else "<f4")
            document["bufferViews"].append({"buffer": 0, "byteOffset": len(blob), "byteLength": data.nbytes, "target": target})
            entry = {"bufferView": len(document["bufferViews"]) - 1, "componentType": code, "count": len(data), "type": kind}
            if kind == "VEC3":
                entry |= {"min": data.min(0).tolist(), "max": data.max(0).tolist()}
            document["accessors"].append(entry)
            blob.extend(data.tobytes())
            return len(document["accessors"]) - 1

        for part, pivot in self.pivots.items():
            positions, normals, colors, classes, indices = self._mesh(part)
            if not indices:
                continue
            attributes = {
                "POSITION": accessor(positions, "VEC3", 5126, 34962), "NORMAL": accessor(normals, "VEC3", 5126, 34962),
                "TEXCOORD_0": accessor(np.zeros((len(positions), 2)), "VEC2", 5126, 34962), "TEXCOORD_1": accessor(classes, "VEC2", 5126, 34962),
                "COLOR_0": accessor(colors, "VEC4", 5126, 34962),
            }
            document["meshes"].append({"name": part, "primitives": [{"attributes": attributes, "indices": accessor(indices, "SCALAR", 5125, 34963), "material": 0}]})
            document["nodes"].append({"name": part, "mesh": len(document["meshes"]) - 1, "translation": list(pivot * self.unit)})
        for name, at in self.marks.items():
            document["nodes"].append({"name": name, "translation": list(Vector(at) * self.unit)})
        document["scenes"][0]["nodes"] = list(range(len(document["nodes"])))
        document["buffers"] = [{"byteLength": len(blob)}]
        text = json.dumps(document, separators=(",", ":")).encode()
        text += b" " * (-len(text) % 4)
        path.parent.mkdir(parents=True, exist_ok=True)
        with open(path, "wb") as file:
            file.write(struct.pack("<4sII", b"glTF", 2, 28 + len(text) + len(blob)))
            file.write(struct.pack("<I4s", len(text), b"JSON") + text + struct.pack("<I4s", len(blob), b"BIN\0") + blob)


def shades(*colors):
    return [linear(c) for c in colors]


def wobble(point, scale, seed=0.0):
    return noise.noise(Vector(point) * scale + Vector((seed * 17.3, seed * 5.1, seed * 9.7)))


__all__ = ["CLOTH", "LEAF", "LEATHER", "MAIL", "METAL", "SKIN", "STONE", "Sculpt", "TEAM", "TIMBER", "linear", "mixed", "scaled", "shades", "wobble"]
