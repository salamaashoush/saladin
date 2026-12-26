"""Parametric masonry kit.

One builder function describes an asset; `Kit(low=False)` emits the detailed
mesh that is baked from, `Kit(low=True)` the game mesh that is baked onto.
Anything that is only surface (stones, loops, tile courses, heraldry) exists in
the detailed mesh alone. Placement must never depend on `Kit.random`, because
the two passes consume it differently; use `Kit.placement`.

Units are tiles, Z up, front facing -Y.
"""

import math
import random

import bmesh
import bpy
from mathutils import Vector, noise
from mathutils.bvhtree import BVHTree

import scale

STONE, WOOD, METAL, CLOTH = 0, 1, 2, 3
TEAM = (1.0, 1.0, 1.0)
UP = Vector((0, 0, 1))


def linear(hex_color):
    def channel(c):
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    return tuple(channel(((hex_color >> shift) & 255) / 255) for shift in (16, 8, 0))


def scaled(color, k):
    return tuple(min(0.97, c * k) for c in color)


def mixed(a, b, t):
    return tuple(x + (y - x) * t for x, y in zip(a, b))


TIMBER = linear(0x5F4630)
IRON = linear(0x4B4A48)
GOLD = linear(0xC99A3E)
CREAM = linear(0xE6D9B8)
VOID = linear(0x17130F)


class Plane:
    """Straight wall from a to b, outward to the right of a->b.

    `lean0`/`lean1` pull the foot and the head inward, and both ends follow so
    that neighbouring walls stay mitred at any height or relief.
    """

    def __init__(self, a, b, z0, z1, lean0=0.0, lean1=0.0, mitre=1.0):
        self.a, b = Vector((*a, 0)), Vector((*b, 0))
        self.along = (b - self.a).normalized()
        self.out = Vector((self.along.y, -self.along.x, 0))
        self.length, self.z0, self.z1 = (b - self.a).length, z0, z1
        self.lean0, self.lean1, self.mitre = lean0, lean1, mitre
        self.segments = 1

    def at(self, u, z, d=0.0):
        inset = self.lean0 + (self.lean1 - self.lean0) * (z - self.z0) / (self.z1 - self.z0)
        end = (inset - d) * self.mitre
        run = end + u * (self.length - 2 * end) / self.length
        return self.a + self.along * run + self.out * (d - inset) + UP * z

    def straight(self, u, z, d=0.0):
        """Like `at` for an upright wall, but without the end mitre, so a reveal stays square."""
        return self.a + self.along * u + self.out * d + UP * z


class Drum:
    """Round (or conical) wall."""

    def __init__(self, x, y, r0, r1, z0, z1, segments=18):
        self.x, self.y, self.r0, self.r1, self.z0, self.z1 = x, y, r0, r1, z0, z1
        self.length = math.pi * (r0 + r1)
        self.segments = segments

    def angle(self, u):
        return u / self.length * math.tau

    def at(self, u, z, d=0.0):
        a = self.angle(u)
        r = self.r0 + (self.r1 - self.r0) * (z - self.z0) / (self.z1 - self.z0) + d
        return Vector((self.x + math.cos(a) * r, self.y + math.sin(a) * r, z))


def circumscribed(sides):
    """Radius factor that puts a polygon around its circle.

    The game mesh has fewer sides than the detailed one; if it sat inside, the
    strip between them would bake as the dark interior.
    """
    return 1 / math.cos(math.pi / sides)


class Arch:
    """Opening in a Plane, centred at u, from the ground line z0 to its crown z1."""

    def __init__(self, u, width, z0, z1, pointed=True):
        self.u, self.width, self.z0, self.z1 = u, width, z0, z1
        rise = width * (0.72 if pointed else 0.5)
        self.spring = z1 - rise
        self.centre = (rise * rise - width * width / 4) / width
        self.radius = self.centre + width / 2

    def half(self, z):
        if not self.z0 - 1e-6 <= z <= self.z1:
            return 0.0
        if z <= self.spring:
            return self.width / 2
        return max(0.0, math.sqrt(max(0.0, self.radius**2 - (z - self.spring) ** 2)) - self.centre)

    def height(self, u):
        x = abs(u - self.u)
        return self.spring + math.sqrt(max(0.0, self.radius**2 - (x + self.centre) ** 2))

    def curve(self, count):
        """Points of the head from left springing to right springing, with normals."""
        top = math.acos(min(1.0, self.centre / self.radius))
        side = []
        for i in range(count + 1):
            t = top * i / count
            side.append((math.cos(t) * self.radius - self.centre, math.sin(t) * self.radius, math.cos(t), math.sin(t)))
        left = [(self.u - x, self.spring + z, -nx, nz) for x, z, nx, nz in side]
        right = [(self.u + x, self.spring + z, nx, nz) for x, z, nx, nz in reversed(side)]
        return left + right[1:]


CHARRED = linear(0x2A211C)


class Kit:
    """Mesh collector. `state` is None, "frame" (walls up, roof timbers bare) or "burnt".

    `crown(x, y)`, when set, is the height masonry still stands to (or has been
    raised to): walls end in a ragged top with their core showing, floors sink
    behind it, and whatever would rest above is left out.
    """

    state = None
    crown = None

    def __init__(self, name, style, low=False, seed=7):
        self.name, self.style, self.low = name, style, low
        # What a man's measure is multiplied by, in a building the game draws larger than it is made.
        self.man = 1 / scale.grown(name)
        self.stone, self.mortar, self.warm = (linear(style[k]) for k in ("stone", "mortar", "warm"))
        self.random, self.placement = random.Random(seed), random.Random(seed + 1)
        self.vertices, self.faces, self.colors = [], [], []
        self.classes, self.smooth, self.details, self.parts = [], [], [], []
        self.launch, self.marks, self.pivots, self.aside = [], {}, {}, []
        self.wreck = random.Random(seed + 2)
        self.detail, self.part = 0, "Body"
        self.uncut = False

    def height(self, look):
        """Where the top of a thing in the library lies, in the measure this file is made in."""
        return scale.height(look) * self.man

    def deck(self, look):
        return scale.deck(look) * self.man

    # -- raw geometry -----------------------------------------------------

    def add(self, vertices, faces, color, surface=STONE, smooth=False):
        """`color` is one colour or one per vertex."""
        if self.state and surface == CLOTH:
            return
        if self.crown and not self.uncut and self._above(vertices):
            return
        if self.state == "burnt":
            colors = color if isinstance(color[0], (tuple, list)) else [color] * len(vertices)
            color = [self._scorch(p, c, surface) for p, c in zip(vertices, colors)]
        offset = len(self.vertices)
        self.vertices += [tuple(v) for v in vertices]
        self.colors += list(color) if isinstance(color[0], (tuple, list)) else [color] * len(vertices)
        for face in faces:
            self.faces.append(tuple(offset + i for i in face))
            self.classes.append(surface)
            self.smooth.append(smooth)
            self.details.append(self.detail)
            self.parts.append(self.part)

    def settle(self, reach=0.05):
        """Lets fall whatever no longer rests on anything that stands on the ground."""
        corner = {}
        parent = list(range(len(self.faces)))

        def find(i):
            while parent[i] != i:
                parent[i] = parent[parent[i]]
                i = parent[i]
            return i

        for i, face in enumerate(self.faces):
            for v in face:
                key = tuple(round(c * 2000) for c in self.vertices[v])
                parent[find(i)] = find(corner.setdefault(key, i))
        groups = {}
        for i in range(len(self.faces)):
            groups.setdefault(find(i), []).append(i)
        points = {g: [self.vertices[v] for i in faces for v in self.faces[i]] for g, faces in groups.items()}
        trees = {g: BVHTree.FromPolygons(self.vertices, [self.faces[i] for i in faces]) for g, faces in groups.items()}
        boxes = {g: ([min(p[k] for p in at) - reach for k in range(3)], [max(p[k] for p in at) + reach for k in range(3)]) for g, at in points.items()}
        held = {g for g, (low, _) in boxes.items() if low[2] + reach < 0.03}
        waiting, frontier = set(groups) - held, list(held)
        while frontier:
            a = frontier.pop()
            (low, high), tree = boxes[a], trees[a]
            for b in [b for b in waiting if all(low[k] <= boxes[b][1][k] and boxes[b][0][k] <= high[k] for k in range(3))]:
                if any(tree.find_nearest(p, reach)[0] for p in points[b]) or any(trees[b].find_nearest(p, reach)[0] for p in points[a]) or tree.overlap(trees[b]):
                    waiting.discard(b)
                    held.add(b)
                    frontier.append(b)
        stays = [i for i in range(len(self.faces)) if find(i) in held]
        for name in ("faces", "classes", "smooth", "details", "parts"):
            kept = getattr(self, name)
            setattr(self, name, [kept[i] for i in stays])

    def _above(self, vertices, slack=0.06):
        n = len(vertices)
        centre = [sum(v[i] for v in vertices) / n for i in (0, 1)]
        return max(v[2] for v in vertices) > self.crown(*centre) + slack or any(v[2] > self.crown(v[0], v[1]) + 0.3 for v in vertices)

    def _scorch(self, point, color, surface):
        p = Vector(point)
        if surface == WOOD:
            return scaled(mixed(CHARRED, color, 0.10), 0.8 + 0.5 * noise.noise(p * 5))
        soot = max(0.0, min(0.86, (0.42 if self.crown else 0.30) + 0.62 * noise.noise(p * 1.7 + Vector((4, 1, 0))) + (0.12 if self.crown else 0.28) * p.z))
        return mixed(tuple(color[:3]), CHARRED, soot)

    def tone(self, point, spread=0.05):
        """Stone colour at a point: per-stone drift, broad staining, damp foot."""
        p = Vector(point)
        warmth = 0.35 + 0.55 * noise.noise(p * 0.9 + Vector((9, 3, 1))) + self.random.uniform(-0.18, 0.18)
        color = mixed(self.stone, self.warm, max(0, min(1, warmth)))
        color = mixed(color, linear(0x6A5F45), 0.38 * math.exp(-max(0, p.z) / 0.20))
        return scaled(color, 1 + self.random.uniform(-spread, spread) + 0.07 * noise.noise(p * 1.3))

    # -- masonry ----------------------------------------------------------

    def masonry(self, wall, course=0.15, brick=0.28, relief=0.010, spread=0.05, shade=1.0, arch=None, dark=None, runs=False):
        """Coursed stone. `dark` alternates whole courses in that colour (ablaq).
        `runs`: the wall goes on past both ends in a piece like this one, and
        every course has one stone that lies across the join."""
        course, brick = course * self.man, brick * self.man
        if self.crown:
            self._standing(wall, course, brick, relief, spread, shade, arch, dark)
            return
        self._backing(wall, relief, shade, arch)
        if self.low:
            return
        height = wall.z1 - wall.z0
        rows, gap = max(1, round(height / course)), 0.005
        steps = 3 if isinstance(wall, Drum) else 1
        for row in range(rows):
            lo, hi = wall.z0 + row / rows * height + gap, wall.z0 + (row + 1) / rows * height - gap
            x, end = -self.random.uniform(0.1, 0.9) * brick, wall.length
            if runs:
                # Drawn from the course alone, so that both halves agree.
                shared = random.Random(f"{row}/{rows}/{wall.z0:.3f}")
                half = [brick * shared.uniform(0.22, 0.68) for _ in range(2)]
                tint = scaled(mixed(self.stone, self.warm, shared.uniform(0.25, 0.85)), shade * shared.uniform(0.95, 1.05))
                tint = mixed(tint, linear(0x6A5F45), 0.38 * math.exp(-max(0, (lo + hi) / 2) / 0.20))
                across = (tint, relief * shared.uniform(0.55, 1.25))
                self._stone(wall, 0, half[0] - gap, lo, hi, relief, spread, shade, steps, None, (*across, -1))
                self._stone(wall, end - half[1] + gap, end, lo, hi, relief, spread, shade, steps, None, (*across, 1))
                x, end = half[0], end - half[1]
            while x < end:
                width = brick * self.random.uniform(0.72, 1.35)
                # The last one takes up a remainder too short for a stone of its own.
                if runs and end - x - width < 0.45 * brick:
                    width = end - x
                left = max(0, x) + (gap if x > 0 else 0)
                right = min(end, x + width) - (gap if x + width < wall.length else 0)
                x += width
                spans = [(left, right)]
                if arch and arch.half((lo + hi) / 2) > 0:
                    half = arch.half((lo + hi) / 2) + 0.02
                    spans = [(left, min(right, arch.u - half)), (max(left, arch.u + half), right)]
                for u, v in spans:
                    if v - u > 0.025:
                        self._stone(wall, u, v, lo, hi, relief, spread, shade, steps, dark if row % 2 else None)

    def _standing(self, wall, course, brick, relief, spread, shade, arch, dark, thick=0.13):
        """`masonry` cut at the crown, its thickness and core showing along the cut."""
        self.uncut = True
        count = wall.segments if wall.segments > 1 else max(1, round(wall.length / 0.2))
        cuts = [i / count * wall.length for i in range(count + 1)]
        if arch:
            left, right = arch.u - arch.width / 2, arch.u + arch.width / 2
            cuts = sorted([u for u in cuts if min(abs(u - left), abs(u - right)) > 0.03] + [left, right])
        tops = []
        for u0, u1 in zip(cuts, cuts[1:]):
            x, y, _ = wall.at((u0 + u1) / 2, wall.z0)
            tops.append(max(wall.z0, min(wall.z1, self.crown(x, y))))
        d = 0.009 if self.low else 0.0
        if self.low and wall.segments > 1:
            d += max(wall.r0, wall.r1) * (circumscribed(wall.segments) - 1)
        core = scaled(mixed(self.mortar, self.warm, 0.35), 0.92)
        for i, (u0, u1, top) in enumerate(zip(cuts, cuts[1:], tops)):
            inside = arch and left - 1e-6 <= u0 and u1 <= right + 1e-6
            feet = [arch.height(min(max(u, left), right)) for u in (u0, u1)] if inside else [wall.z0] * 2
            if top <= max(feet) + (0.12 if wall.z0 > 0.2 else 0.02):
                continue
            steps = 1 if self.low or wall.segments == 1 else 3
            for j in range(steps):
                a, b = (u0 + (u1 - u0) * k / steps for k in (j, j + 1))
                za, zb = (feet[0] + (feet[1] - feet[0]) * k / steps for k in (j, j + 1))
                self.add([wall.at(a, za, d), wall.at(b, zb, d), wall.at(b, top, d), wall.at(a, top, d)], [(0, 1, 2, 3)], scaled(self.mortar, shade))
            foot = max(wall.z0, top - 0.55)
            self.add([wall.at(u0, top, d), wall.at(u1, top, d), wall.at(u1, top, -thick), wall.at(u0, top, -thick)], [(0, 1, 2, 3)], core)
            self.add([wall.at(u, z, -thick) for u, z in ((u1, foot), (u0, foot), (u0, top), (u1, top))], [(0, 1, 2, 3)], scaled(core, 0.8))
            if not self.low:
                self._lining(wall, u0, u1, foot, top, thick, core)
            for u, side, order in ((u0, i - 1, (0, 1, 2, 3)), (u1, i + 1, (3, 2, 1, 0))):
                beside = tops[side] if 0 <= side < len(tops) else wall.z0
                if beside < top - 0.02:
                    low_end = max(beside, max(feet))
                    self.add([wall.at(u, low_end, -thick), wall.at(u, low_end, d), wall.at(u, top, d), wall.at(u, top, -thick)], [order], scaled(core, 0.88))
            if not self.low and top < wall.z1 - 0.02 and self.state != "frame":
                for _ in range(max(1, round((u1 - u0) / 0.07))):
                    at = wall.at(self.random.uniform(u0, u1), top, -self.random.uniform(0.02, thick - 0.02))
                    size = [self.random.uniform(0.05, 0.10) for _ in range(3)]
                    self.block(at, size, yaw=self.random.uniform(0, 3), color=mixed(core, self.stone, self.random.random()), chamfer=0.012)
        if not self.low:
            rows, gap = max(1, round((wall.z1 - wall.z0) / course)), 0.005
            for row in range(rows):
                lo, hi = (wall.z0 + (row + k) / rows * (wall.z1 - wall.z0) for k in (0, 1))
                for u0, u1, top in zip(cuts, cuts[1:], tops):
                    if (lo + hi) / 2 > top:
                        continue
                    shift = (u1 - u0) * (0.5 if row % 2 else 0.0)
                    pieces = max(1, round((u1 - u0) / brick))
                    ends = [u0, u1] if pieces == 1 and not shift else sorted({u0, u1, *(u0 + (u1 - u0) * (k + (0.5 if shift else 0)) / pieces for k in range(pieces))})
                    for a, b in zip(ends, ends[1:]):
                        half = arch.half((lo + hi) / 2) + 0.02 if arch and arch.half((lo + hi) / 2) > 0 else 0
                        spans = [(a, min(b, arch.u - half)), (max(a, arch.u + half), b)] if half else [(a, b)]
                        for u, v in spans:
                            if v - u > 0.025:
                                self._stone(wall, u + gap / 2, v - gap / 2, lo + gap, min(hi - gap, max(top, lo + 0.04)), relief, spread, shade, 1 if wall.segments == 1 else 3, dark if row % 2 else None)
        self.uncut = False

    def _lining(self, wall, u0, u1, foot, top, thick, core):
        """Coursed inner face, and the row of stones a wall being raised ends in."""
        rows, middle = max(1, round((top - foot) / 0.15)), (u0 + u1) / 2
        for row in range(rows):
            lo, hi = foot + (top - foot) * row / rows + 0.006, foot + (top - foot) * (row + 1) / rows - 0.006
            for a, b in ((u0, u1),) if row % 2 else ((u0, middle), (middle, u1)):
                a, b = a + 0.005, b - 0.005
                self.add([wall.at(b, lo, -thick - 0.006), wall.at(a, lo, -thick - 0.006), wall.at(a, hi, -thick - 0.006), wall.at(b, hi, -thick - 0.006)], [(0, 1, 2, 3)], scaled(mixed(core, self.stone, 0.5), self.random.uniform(0.82, 1.08)))
        if self.state == "frame":
            for a, b, d0, d1 in ((u0, middle, -0.055, 0.0), (middle, u1, -0.055, 0.0), (u0, u1, -thick, -0.065)):
                a, b = a + 0.005, b - 0.005
                self.add([wall.at(a, top + 0.008, d1), wall.at(b, top + 0.008, d1), wall.at(b, top + 0.008, d0), wall.at(a, top + 0.008, d0)], [(0, 1, 2, 3)], scaled(self.tone(wall.at(a, top), 0.08), 1.08))

    def _broken_floor(self, inside, x0, y0, x1, y1, z, color):
        """Floor in cells that sink below the crown where nothing holds them up."""
        self.uncut = True
        nx, ny = max(2, round((x1 - x0) / 0.24)), max(2, round((y1 - y0) / 0.24))
        xs, ys = [x0 + (x1 - x0) * i / nx for i in range(nx + 1)], [y0 + (y1 - y0) * j / ny for j in range(ny + 1)]
        core, heights = scaled(mixed(self.mortar, self.warm, 0.35), 0.82), {}
        # Fill rises level behind walls being raised, and lies in heaps behind fallen ones.
        lowest = min(self.crown(x, y) for x in xs for y in ys if inside(x, y))
        level = self.state == "frame" and lowest - 0.06
        for i in range(nx):
            for j in range(ny):
                x, y = (xs[i] + xs[i + 1]) / 2, (ys[j] + ys[j + 1]) / 2
                if inside(x, y):
                    top = self.crown(x, y)
                    whole = top >= z - 0.02
                    heap = max(0.02, min(top - 0.10, lowest + 0.05 + 0.09 * ((i * 7 + j * 5) % 4)))
                    if level:
                        heights[i, j] = (max(0.02, min(z, level)), level >= z)
                    else:
                        heights[i, j] = (z if whole else heap if z > 1.3 else max(z - 0.05 - 0.06 * ((i * 7 + j * 5) % 3), heap), whole)
        for (i, j), (h, whole) in heights.items():
            shade = self.random.uniform(0.85, 1.08)
            base = scaled(color if whole else core, shade)
            self.add([(xs[i], ys[j], h), (xs[i + 1], ys[j], h), (xs[i + 1], ys[j + 1], h), (xs[i], ys[j + 1], h)], [(0, 1, 2, 3)], base)
            for di, dj, a, b in ((0, -1, (i, j), (i + 1, j)), (1, 0, (i + 1, j), (i + 1, j + 1)), (0, 1, (i + 1, j + 1), (i, j + 1)), (-1, 0, (i, j + 1), (i, j))):
                below = heights.get((i + di, j + dj), (max(0.0, h - 0.35), True))[0]
                if below < h - 0.005:
                    (ax, ay), (bx, by) = (xs[a[0]], ys[a[1]]), (xs[b[0]], ys[b[1]])
                    self.add([(ax, ay, below), (bx, by, below), (bx, by, h), (ax, ay, h)], [(0, 1, 2, 3)], scaled(core, 0.8))
            if not whole and not self.low:
                for _ in range(1 if level else 5):
                    size = [self.random.uniform(0.04, 0.11) for _ in range(3)]
                    at = (self.random.uniform(xs[i], xs[i + 1]), self.random.uniform(ys[j], ys[j + 1]), h)
                    self.block(at, size, yaw=self.random.uniform(0, 3), color=mixed(core, self.stone, self.random.random()), chamfer=0.012)
        self.uncut = False

    def _backing(self, wall, relief, shade, arch):
        d = 0.009 if self.low else 0.0
        if self.low and isinstance(wall, Drum):
            d += max(wall.r0, wall.r1) * (circumscribed(wall.segments) - 1)
        color = scaled(self.mortar, shade)
        if arch:
            left, right = arch.u - arch.width / 2, arch.u + arch.width / 2
            for u0, u1 in ((0, left), (right, wall.length)):
                quad = [wall.at(u0, wall.z0, d), wall.at(u1, wall.z0, d), wall.at(u1, wall.z1, d), wall.at(u0, wall.z1, d)]
                self.add(quad, [(0, 1, 2, 3)], color)
            count = 10
            for i in range(count):
                u0, u1 = (left + arch.width * k / count for k in (i, i + 1))
                quad = [wall.at(u0, arch.height(u0), d), wall.at(u1, arch.height(u1), d), wall.at(u1, wall.z1, d), wall.at(u0, wall.z1, d)]
                self.add(quad, [(0, 1, 2, 3)], color)
            return
        columns = wall.segments if self.low or wall.segments > 1 else 1
        if not self.low:
            columns *= 3 if columns > 1 else 1
        points = [wall.at(i / columns * wall.length, z, d) for z in (wall.z0, wall.z1) for i in range(columns + 1)]
        n = columns + 1
        self.add(points, [(i, i + 1, n + i + 1, n + i) for i in range(columns)], color, smooth=columns > 1)

    def _stone(self, wall, u, v, lo, hi, relief, spread, shade, steps, dark, across=None):
        """`across`: colour, relief and which end of it another piece carries on."""
        proud, edge = relief * self.random.uniform(0.55, 1.25), 0.008
        middle = wall.at((u + v) / 2, (lo + hi) / 2)
        base = scaled(self.tone(middle, spread), shade)
        first, last = u + edge, v - edge
        if across:
            base, proud, side = across
            first, last = (u, last) if side < 0 else (first, v)
        if dark:
            base = scaled(mixed(linear(dark), base, 0.12), self.random.uniform(0.93, 1.07))
        us = [u + (v - u) * i / steps for i in range(steps + 1)]
        inner = [min(max(t, first), last) for t in us]
        points = [wall.at(t, z) for z in (lo, hi) for t in us]
        points += [wall.at(t, z, proud) for z in (lo + edge, hi - edge) for t in inner]
        n = steps + 1
        colors = [scaled(base, k) for k in (0.80, 0.94, 0.98, 1.07) for _ in range(n)]
        faces = [(2 * n + i, 2 * n + i + 1, 3 * n + i + 1, 3 * n + i) for i in range(steps)]
        faces += [(i, i + 1, 2 * n + i + 1, 2 * n + i) for i in range(steps)]
        faces += [(3 * n + i, 3 * n + i + 1, n + i + 1, n + i) for i in range(steps)]
        faces += [(0, 2 * n, 3 * n, n), (steps, n + steps, 3 * n + steps, 2 * n + steps)]
        self.add(points, faces, colors)

    def loop(self, wall, u, z, width=0.035, tall=scale.SLIT):
        """Arrow loop with a dressed sill and lintel."""
        if self.low:
            return
        width, tall = width * self.man, tall * self.man
        w, h = width / 2, tall / 2

        def patch(u0, u1, z0, z1, d, color):
            quad = [wall.at(u0, z0, d), wall.at(u1, z0, d), wall.at(u1, z1, d), wall.at(u0, z1, d)]
            self.add(quad, [(0, 1, 2, 3)], color)

        dressed = scaled(mixed(self.stone, self.warm, 0.3), 0.98)
        patch(u - w - 0.028, u + w + 0.028, z - h - 0.045, z + h + 0.045, 0.0135, dressed)
        patch(u - w, u + w, z - h, z + h, 0.0150, VOID)

    def arch_ring(self, wall, arch, width=0.09, proud=0.03, dark=None, count=6):
        """Voussoirs and jambs around an opening; `dark` alternates them."""
        width, proud = width * self.man, proud * self.man
        curve = arch.curve(count)
        for i, (p, q) in enumerate(zip(curve, curve[1:])):
            color = self._banded(wall.straight(p[0], p[1]), i, dark)
            corners = [(p[0], p[1]), (q[0], q[1]), (q[0] + q[2] * width, q[1] + q[3] * width), (p[0] + p[2] * width, p[1] + p[3] * width)]
            points = [wall.straight(u, z, proud) for u, z in corners] + [wall.straight(u, z, -0.12) for u, z in corners]
            self.add(points, [(0, 1, 2, 3), (1, 0, 4, 5), (3, 2, 6, 7)], color)
        rows = max(2, round((arch.spring - arch.z0) / 0.17))
        step = (arch.spring - arch.z0) / rows
        for side in (-1, 1):
            whole = self.low and not self.crown
            for row in range(1 if whole else rows):
                lo = arch.z0 + row * step
                hi = arch.spring if whole else lo + step - 0.005
                u0 = arch.u + side * arch.width / 2
                u1 = u0 + side * width
                color = self._banded(wall.straight(u0, lo + 0.2), row + 1, dark)
                corners = [(min(u0, u1), lo), (max(u0, u1), lo), (max(u0, u1), hi), (min(u0, u1), hi)]
                points = [wall.straight(u, z, proud) for u, z in corners] + [wall.straight(u, z, -0.12) for u, z in corners]
                self.add(points, [(0, 1, 2, 3), (0, 4, 5, 1), (1, 5, 6, 2), (2, 6, 7, 3), (3, 7, 4, 0)], color)

    def _banded(self, point, index, dark):
        base = self.tone(point, 0.03)
        if index % 2:
            return scaled(base, 1.06)
        return scaled(mixed(linear(dark), base, 0.10), 1.0) if dark else scaled(base, 0.88)

    # -- dressed blocks ---------------------------------------------------

    def block(self, centre, size, color=None, yaw=0.0, chamfer=0.010, surface=STONE, taper=0.0, spread=0.05):
        """Box with a painted lit arris; the game mesh drops the chamfer and the underside."""
        w, d, h = (s / 2 for s in size)
        c, s = math.cos(yaw), math.sin(yaw)
        base = color or self.tone(centre, spread)
        if base != TEAM:
            base = scaled(base, 1 + self.random.uniform(-spread, spread) * (color is not None))
        square = ((-1, -1), (1, -1), (1, 1), (-1, 1))

        def ring(half_w, half_d, z):
            return [(centre[0] + x * half_w * c - y * half_d * s, centre[1] + x * half_w * s + y * half_d * c, centre[2] + z) for x, y in square]

        sides = [(i, (i + 1) % 4, (i + 1) % 4 + 4, i + 4) for i in range(4)]
        if self.low:
            self.add(ring(w, d, -h) + ring(w - taper, d - taper, h), [(4, 5, 6, 7)] + sides, base, surface)
            return
        chamfer = min(chamfer, (w - taper) * 0.4, (d - taper) * 0.4, h * 0.8)
        points = ring(w, d, -h) + ring(w - taper, d - taper, h - chamfer) + ring(w - taper - chamfer, d - taper - chamfer, h)
        faces = [(3, 2, 1, 0), (8, 9, 10, 11)] + sides + [tuple(i + 4 for i in face) for face in sides]
        colors = base if base == TEAM else [scaled(base, k) for k in (0.86, 1.0, 1.10) for _ in square]
        self.add(points, faces, colors, surface)

    def corbel(self, point, out, width, reach, height):
        """Quarter-round bracket whose top is at `point`."""
        out = Vector(out).normalized()
        side, p = Vector((-out.y, out.x, 0)), Vector(point)
        profile = [(-0.02, -height), (reach * 0.35, -height * 0.72), (reach * 0.72, -height * 0.40), (reach, -height * 0.06), (reach, 0), (-0.02, 0)]
        if self.low:
            profile = [profile[i] for i in (0, 2, 4, 5)]
        base, n = self.tone(p), len(profile)
        points = [p + side * (sign * width / 2) + out * x + UP * z for sign in (-1, 1) for x, z in profile]
        colors = [scaled(base, 0.62 + 0.40 * (1 + z / height)) for _ in (0, 1) for x, z in profile]
        faces = [tuple(range(n)), tuple(reversed(range(n, 2 * n)))]
        faces += [(i, i + n, (i + 1) % n + n, (i + 1) % n) for i in range(n - 2)]
        self.add(points, faces, colors)

    def merlon(self, point, yaw, width, depth, height):
        x, y, z = point
        if self.crown and min(self.crown(x + dx, y + dy) for dx in (-0.13, 0, 0.13) for dy in (-0.13, 0, 0.13)) < z:
            return
        if self.style["merlon"] == "stepped":
            self.block((x, y, z + height * 0.31), (width, depth, height * 0.62), yaw=yaw)
            self.block((x, y, z + height * 0.86), (width * 0.52, depth * 0.96, height * 0.52), yaw=yaw)
            return
        self.block((x, y, z + height / 2), (width, depth, height), yaw=yaw)
        cap = scaled(self.tone((x, y, z + 1), 0.03), 1.04)
        detail, self.detail = self.detail, max(self.detail, 1)
        self.block((x, y, z + height + 0.018), (width + 0.026, depth + 0.030, 0.045), yaw=yaw, chamfer=0.022, color=cap)
        self.detail = detail

    def crenellate(self, a, b, z, depth=0.12, base=None, height=None, pitch=None, fill=scale.MERLON_WIDTH / scale.PITCH):
        """Battlements to a man's measure. A closer `pitch` is for ornament that nobody stands behind: the whole shape shrinks with it."""
        pitch, depth = (pitch or scale.PITCH) * self.man, depth * self.man
        base, height = base or scale.SILL * pitch / scale.PITCH, height or scale.MERLON * pitch / scale.PITCH
        a, b = Vector((*a, z)), Vector((*b, z))
        along, length = (b - a).normalized(), (b - a).length
        yaw, count = math.atan2(along.y, along.x), max(2, round(length / pitch))
        if not self.crown:
            self.block((a + b) / 2 + UP * base / 2, (length, depth, base), yaw=yaw)
        for i in range(count):
            if self.crown:
                self.block(a + along * ((i + 0.5) * length / count) + UP * base / 2, (length / count, depth, base), yaw=yaw)
            self.merlon(a + along * ((i + 0.5) * length / count) + UP * base, yaw, length / count * fill, depth, height)

    def parapet(self, a, b, z, reach=0.08, corbels=6, corbel_height=0.20, **rail):
        """Machicolated crown over the wall line a->b."""
        a, b = Vector((*a, 0)), Vector((*b, 0))
        corbels, corbel_height, reach = round(corbels / self.man), corbel_height * self.man, reach * self.man
        along = (b - a).normalized()
        out = Vector((along.y, -along.x, 0))
        self.detail += 1
        for i in range(corbels):
            p = a.lerp(b, (i + 0.5) / corbels) + UP * z
            self.corbel(p, out, 0.07 * self.man, reach + 0.03 * self.man, corbel_height)
        self.detail -= 1
        shift = out * reach
        self.crenellate((a + shift - along * reach).xy, (b + shift + along * reach).xy, z, **rail)

    def ring_parapet(self, x, y, r, z, count=None, corbels=14, reach=0.07, depth=0.12, corbel_height=0.19):
        """`count` merlons, or as many as men can stand behind."""
        corbels, corbel_height, reach = round(corbels / self.man), corbel_height * self.man, reach * self.man
        round_ = math.tau * (r + reach)
        count = count or max(4, round(round_ / scale.PITCH / self.man))
        size = min(self.man, round_ / count / scale.PITCH)
        base, height, depth = scale.SILL * size, scale.MERLON * size, depth * size
        self.detail += 1
        for i in range(corbels):
            a = (i + 0.5) * math.tau / corbels
            direction = Vector((math.cos(a), math.sin(a), 0))
            self.corbel(Vector((x, y, z)) + direction * r, direction, 0.06 * self.man, reach + 0.03 * self.man, corbel_height)
        self.detail -= 1
        rail, pitch = r + reach, math.tau / count
        for i in range(count * 2):
            a = i * pitch / 2
            p = (x + math.cos(a) * rail, y + math.sin(a) * rail)
            self.block((*p, z + base / 2), (2 * math.sin(pitch / 4) * (rail + depth / 2) + 0.004, depth, base), yaw=a + math.pi / 2)
            if i % 2 == 0:
                self.merlon((*p, z + base), a + math.pi / 2, 2 * math.sin(pitch / 4) * rail * 1.12, depth, height)

    def string_course(self, wall, z, count=8, reach=0.045, height=0.055):
        """Projecting lit band; follows both straight and round walls."""
        reach, height = reach * self.man, height * self.man
        self.detail += 1
        pieces = wall.segments if isinstance(wall, Drum) else (1 if self.low and not self.crown else count)
        for i in range(pieces):
            u0, u1 = i / pieces * wall.length, (i + 1) / pieces * wall.length
            quad = [(u0, z), (u1, z), (u1, z + height), (u0, z + height)]
            points = [wall.at(u, h, reach) for u, h in quad] + [wall.at(u, h, -0.02) for u, h in quad]
            color = scaled(self.tone(points[0] + UP, 0.03), 1.04)
            self.add(points, [(0, 1, 2, 3), (3, 2, 6, 7), (4, 5, 1, 0)], color)
        self.detail -= 1

    def quoins(self, corners, z0, z1, long=0.22, short=0.15, step=0.155, proud=0.012):
        """Alternating corner stones for a rectangular tower, given (x, y, sign x, sign y)."""
        long, short, step = long * self.man, short * self.man, step * self.man
        self.detail += 1
        for x, y, sx, sy in corners:
            for i in range(int((z1 - z0) / step)):
                w, d = (long, short) if i % 2 else (short, long)
                centre = (x + sx * (proud - w / 2), y + sy * (proud - d / 2), z0 + (i + 0.5) * step)
                self.block(centre, (w, d, step - 0.008), color=scaled(self.tone((x, y, 1), 0.04), 1.02))
        self.detail -= 1

    # -- floors and roofs -------------------------------------------------

    def floor(self, x0, y0, x1, y1, z, color=None, tile=0.2):
        base = color or scaled(mixed(self.stone, self.warm, 0.5), 0.92)
        if self.crown:
            self._broken_floor(lambda x, y: True, x0 + 0.1, y0 + 0.1, x1 - 0.1, y1 - 0.1, z, base)
            return
        nx, ny = (1, 1) if self.low else (max(1, round((x1 - x0) / tile)), max(1, round((y1 - y0) / tile)))
        for i in range(nx):
            for j in range(ny):
                a, b = x0 + (x1 - x0) * i / nx, x0 + (x1 - x0) * (i + 1) / nx
                c, d = y0 + (y1 - y0) * j / ny, y0 + (y1 - y0) * (j + 1) / ny
                self.add([(a, c, z), (b, c, z), (b, d, z), (a, d, z)], [(0, 1, 2, 3)], scaled(base, self.random.uniform(0.90, 1.07)))

    def disc(self, x, y, r, z, color=None, segments=16):
        base = color or scaled(mixed(self.stone, self.warm, 0.5), 0.90)
        if self.crown:
            self._broken_floor(lambda px, py: math.hypot(px - x, py - y) < r - 0.12, x - r + 0.06, y - r + 0.06, x + r - 0.06, y + r - 0.06, z, base)
            return
        points = [(x + math.cos(i * math.tau / segments) * r, y + math.sin(i * math.tau / segments) * r, z) for i in range(segments)]
        self.add(points, [tuple(range(segments))], base)

    def tiles(self, eave0, eave1, ridge0, ridge1, color, row=0.11, tile=0.09, thick=0.022):
        """One roof slope, eave edge up to ridge edge (which may be a point)."""
        row, tile = row * self.man, tile * self.man
        e0, e1, r0, r1 = map(Vector, (eave0, eave1, ridge0, ridge1))
        if self.crown and self.crown(*((e0 + e1) / 2).xy) < e0.z:
            return
        # A roof this small sits on masonry, not on rafters, and outlives a fire.
        small = max((e1 - e0).length, (r0 - e0).length) < 0.35 or (r0 - e0).length < 0.28
        if self.state and not small and not self._bare_rafters(e0, e1, r0, r1):
            return
        if self.state == "burnt" and not small:
            # What is left of the covering clings to one end of the eaves.
            share, high = self.wreck.uniform(0.25, 0.5), self.wreck.uniform(0.35, 0.65)
            if self.wreck.random() < 0.5:
                e1, r1 = e0.lerp(e1, share), r0.lerp(r1, share)
            else:
                e0, r0 = e1.lerp(e0, share), r1.lerp(r0, share)
            r0, r1 = e0.lerp(r0, high), e1.lerp(r1, high)
        normal = (e1 - e0).cross((r0 + r1) / 2 - e0).normalized()
        upright = normal.z > 0
        normal = normal if upright else -normal
        base = linear(color)
        if self.low:
            lift, point = UP * thick * 1.6, (r1 - r0).length < 1e-5
            points = [e0 + lift, e1 + lift] + ([r0 + lift] if point else [r1 + lift, r0 + lift]) + [e0, e1]
            n = len(points)
            faces = [tuple(range(n - 2)), (n - 2, n - 1, 1, 0)]
            self.add(points, faces if upright else [tuple(reversed(f)) for f in faces], base)
            return
        rows = max(2, round(((r0 + r1) / 2 - (e0 + e1) / 2).length / row))
        for j in range(rows):
            h0, h1 = j / rows, min(1, (j + 1.12) / rows)
            a0, b0, a1, b1 = e0.lerp(r0, h0), e1.lerp(r1, h0), e0.lerp(r0, h1), e1.lerp(r1, h1)
            count, shade = max(1, round((b0 - a0).length / tile)), self.random.uniform(0.93, 1.05)
            for i in range(count):
                p, q = a0.lerp(b0, i / count), a0.lerp(b0, (i + 1) / count)
                s, r = a1.lerp(b1, i / count), a1.lerp(b1, (i + 1) / count)
                c, t = scaled(base, shade * self.random.uniform(0.84, 1.14)), thick * self.random.uniform(0.8, 1.25)
                points = [p + normal * t * 0.6, q + normal * t * 0.6, r + normal * 0.002, s + normal * 0.002,
                          (p + q) / 2 + normal * t * 1.7, (r + s) / 2 + normal * t * 0.9, p, q]
                faces = [(0, 4, 5, 3), (4, 1, 2, 5), (6, 7, 1, 4, 0)]
                if not upright:
                    faces = [tuple(reversed(f)) for f in faces]
                self.add(points, faces, [scaled(c, k) for k in (0.92, 0.92, 0.74, 0.74, 1.18, 0.86, 0.4, 0.4)])

    def _bare_rafters(self, e0, e1, r0, r1):
        """Roof timbers. False when no covering should follow."""
        burnt, fresh = self.state == "burnt", scaled(TIMBER, 1.45)
        count = max(1, round((e1 - e0).length / 0.24))
        for i in range(count + 1):
            foot, head = e0.lerp(e1, i / count), r0.lerp(r1, i / count)
            reach = self.wreck.choice((1.0, 1.0, 0.55, 0.3, 0.0)) if burnt else 1.0
            if reach:
                self.beam(foot, foot.lerp(head, reach), 0.042, fresh)
        if not burnt:
            for t in (0.03, 0.5, 0.97):
                self.beam(e0.lerp(r0, t), e1.lerp(r1, t), 0.034, fresh)
        return burnt and (r1 - r0).length > 0.2 and (e1 - e0).length > 0.4

    def litter(self, x0, y0, x1, y1, z):
        """Closes a building whose roof is off: joists and boards, or fallen charred ones."""
        burnt = self.state == "burnt"
        x0, x1, y0, y1 = min(x0, x1), max(x0, x1), min(y0, y1), max(y0, y1)
        if min(x1 - x0, y1 - y0) < 0.2:
            return
        self.floor(x0, y0, x1, y1, z, color=CHARRED if burnt else scaled(TIMBER, 1.7), tile=0.16)
        count = max(2, round((x1 - x0) / 0.3))
        for i in range(count):
            x = x0 + (x1 - x0) * (i + 0.5) / count
            if burnt:
                lean = self.wreck.uniform(-0.3, 0.3) * (y1 - y0)
                self.beam((max(x0, min(x1, x + lean)), y0 + 0.05, z + self.wreck.uniform(0.0, 0.16)), (x, y1 - 0.05, z + self.wreck.uniform(0.0, 0.10)), 0.045)
            else:
                self.beam((x, y0, z + 0.02), (x, y1, z + 0.02), 0.040, scaled(TIMBER, 1.3))

    def cone_roof(self, x, y, r, z, height, color, sides=12):
        ring = [(x + math.cos(i * math.tau / sides) * r, y + math.sin(i * math.tau / sides) * r, z) for i in range(sides)]
        for i in range(sides):
            self.tiles(ring[i], ring[(i + 1) % sides], (x, y, z + height), (x, y, z + height), color, row=0.095, tile=0.085)

    def dome(self, x, y, r, z, color, ribs=12, rise=1.0, finial=False):
        """Pointed dome with shallow ribs; the gilt finial is for shrines and seats of power."""
        if self.crown and self.crown(x, y) < z:
            return
        profile = [(1.0, 0.0), (1.02, 0.16), (0.97, 0.38), (0.83, 0.62), (0.60, 0.84), (0.30, 1.02), (0.05, 1.16)]
        if self.state == "frame":
            for i in range(10):
                a = i * math.tau / 10
                ribs_at = [(x + math.cos(a) * r * k, y + math.sin(a) * r * k, z + h * r * rise) for k, h in ((0.98, 0.0), (0.92, 0.45), (0.62, 0.82), (0.0, 1.12))]
                for low_end, high_end in zip(ribs_at, ribs_at[1:]):
                    self.beam(low_end, high_end, 0.036, scaled(TIMBER, 1.45))
            return
        if self.state == "burnt":
            profile, finial = profile[:4], False
            self.disc(x, y, r * 0.95, z + 0.30 * r * rise, color=CHARRED, segments=12)
        around = 22 if self.low else ribs * 6
        points, colors = [], []
        base = linear(color)
        for radius, height in profile:
            for i in range(around):
                a = i * math.tau / around
                rib = 0.0 if self.low else 0.040 * abs(math.cos(a * ribs / 2)) ** 3
                k = radius * r * (circumscribed(around) * 1.03 if self.low else 1 + rib)
                points.append((x + math.cos(a) * k, y + math.sin(a) * k, z + height * r * rise))
                colors.append(scaled(base, 0.90 + 0.12 * height + rib * 2.5 + 0.05 * noise.noise(Vector(points[-1]) * 4)))
        faces = [(j * around + i, j * around + (i + 1) % around, (j + 1) * around + (i + 1) % around, (j + 1) * around + i)
                 for j in range(len(profile) - 1) for i in range(around)]
        if self.state != "burnt":
            faces.append(tuple((len(profile) - 1) * around + i for i in range(around)))
        self.add(points, faces, colors, smooth=True)
        if not finial:
            return
        top = z + 1.16 * r * rise
        self.beam((x, y, top - 0.03), (x, y, top + 0.17), 0.026, GOLD, METAL)
        self.block((x, y, top + 0.05), (0.06, 0.06, 0.06), color=GOLD, surface=METAL)

    # -- timber, cloth, rubble --------------------------------------------

    def beam(self, a, b, width, color=TIMBER, surface=WOOD):
        a, b = Vector(a), Vector(b)
        axis, middle = b - a, (a + b) / 2
        turn = axis.to_track_quat("Z", "Y")
        square = ((-1, -1), (1, -1), (1, 1), (-1, 1))
        points = [middle + turn @ Vector((x * width / 2, y * width / 2, h * axis.length / 2)) for h in (-1, 1) for x, y in square]
        c = scaled(color, self.random.uniform(0.88, 1.12))
        faces = [(3, 2, 1, 0), (4, 5, 6, 7)] + [(i, (i + 1) % 4, (i + 1) % 4 + 4, i + 4) for i in range(4)]
        self.add(points, faces, [scaled(c, 0.85)] * 4 + [scaled(c, 1.08)] * 4, surface)

    def boards(self, wall, color=TIMBER, width=0.065):
        """Vertical planking over a wall frame."""
        count = 1 if self.low else max(1, round(wall.length / width))
        for i in range(count):
            u0, u1 = (i + 0.04 * (not self.low)) / count * wall.length, (i + 1 - 0.04 * (not self.low)) / count * wall.length
            quad = [(u0, wall.z0), (u1, wall.z0), (u1, wall.z1), (u0, wall.z1)]
            d = 0.012 if self.low else 0.010 + self.random.uniform(0, 0.006)
            c = scaled(color, self.random.uniform(0.80, 1.22))
            self.add([wall.at(u, z, d) for u, z in quad], [(0, 1, 2, 3)], [scaled(c, k) for k in (0.8, 0.8, 1.1, 1.1)], WOOD)
        if not self.low:
            quad = [(0, wall.z0), (wall.length, wall.z0), (wall.length, wall.z1), (0, wall.z1)]
            self.add([wall.at(u, z) for u, z in quad], [(0, 1, 2, 3)], VOID, WOOD)

    def cloth(self, top, along, out, width, height, emblem=None, swallow=False):
        """Hanging banner in team colour, struck while a building is raised or once it has burnt.  `emblem(x, y)` with x in -1..1, y in 0..1 marks cream areas."""
        if self.state:
            return
        top, along, out = Vector(top), Vector(along).normalized(), Vector(out).normalized()
        nx, ny = (4, 6) if self.low else (84, 140)

        def at(i, j):
            u, v = i / nx - 0.5, j / ny
            drop = v * height * (1 - (0.22 * (1 - abs(u) * 2) if swallow else 0) * v)
            return top + along * u * width + out * (0.036 + 0.014 * math.sin(v * 7 + u * 5) * v) - UP * drop

        for j in range(ny):
            for i in range(nx):
                x, y = 2 * (i + 0.5) / nx - 1, (j + 0.5) / ny
                color = scaled(CREAM, 1.0) if emblem and not self.low and emblem(x, y) else TEAM
                self.add([at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)], [(0, 1, 2, 3)], color, CLOTH, True)
        self.beam(top - along * width * 0.58 + out * 0.012, top + along * width * 0.58 + out * 0.012, 0.030)

    def stand_aside(self, first):
        """What was added since vertex `first` is not part of the building's height."""
        self.aside.append((first, len(self.vertices)))

    def flag(self, x, y, z, height=0.7, width=0.5, drop=0.26):
        if self.state:
            return
        first = len(self.vertices)
        self.beam((x, y, z), (x, y, z + height), 0.028)
        self.block((x, y, z + height + 0.015), (0.05, 0.05, 0.05), color=GOLD, surface=METAL)
        steps, points = (5 if self.low else 16), []
        for i in range(steps + 1):
            t = i / steps
            sway, sag = math.sin(t * 6.5) * 0.05 * t, z + height - 0.03 - 0.05 * t
            points += [(x + t * width, y + sway, sag), (x + t * width, y + sway, sag - drop * (1 - 0.3 * t))]
        faces = [(2 * i, 2 * i + 1, 2 * i + 3, 2 * i + 2) for i in range(steps)]
        if width < 0:
            faces = [face[::-1] for face in faces]
        self.add(points, faces, TEAM, CLOTH, True)
        back = [(px, py + 0.004, pz) for px, py, pz in points]
        self.add(back, [tuple(reversed(face)) for face in faces], TEAM, CLOTH, True)
        self.stand_aside(first)

    def rubble(self, spots, z=0.0, color=0x857A62):
        """Half-buried stones that break a straight ground line: (x, y, radius)."""
        self.detail += 2
        base = scaled(linear(color), 0.95)
        for x, y, r in spots:
            shape = bmesh.new()
            bmesh.ops.create_icosphere(shape, subdivisions=1, radius=r)
            offset = Vector(((x * 13.7 + y * 7.1) % 50, 0, 0))
            points = []
            for v in shape.verts:
                k = 1 + 0.4 * noise.noise(v.co * 1.7 / r + offset)
                points.append((x + v.co.x * k, y + v.co.y * k, z + max(-0.02, v.co.z * k * 0.6)))
            colors = [scaled(base, 0.75 + 0.3 * max(0, (p[2] - z) / (r * 0.6))) for p in points]
            self.add(points, [tuple(v.index for v in f.verts) for f in shape.faces], colors)
            shape.free()
        self.detail -= 2

    # -- output -----------------------------------------------------------

    def build(self):
        mesh = bpy.data.meshes.new(self.name)
        mesh.from_pydata(self.vertices, [], self.faces)
        mesh.polygons.foreach_set("use_smooth", self.smooth)
        color = mesh.color_attributes.new(name="Col", type="FLOAT_COLOR", domain="POINT")
        color.data.foreach_set("color", [c for rgb in self.colors for c in (*rgb, 1.0)])
        for name, values in (("surface", self.classes), ("detail", self.details), ("part", [self.part_index(p) for p in self.parts])):
            mesh.attributes.new(name, "INT", "FACE").data.foreach_set("value", values)
        mesh.update()
        if mesh.validate():
            raise ValueError(f"{self.name}: kit emitted degenerate geometry")
        obj = bpy.data.objects.new(self.name, mesh)
        bpy.context.scene.collection.objects.link(obj)
        return obj

    def part_index(self, part):
        return 0 if part == "Body" else 1 + list(self.pivots).index(part)
