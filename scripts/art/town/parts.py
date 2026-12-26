"""Building shells, furniture and goods shared by the town."""

import math

from mathutils import Vector, noise

import scale
from kit import CLOTH, CREAM, IRON, METAL, TEAM, TIMBER, UP, VOID, WOOD, Arch, Plane, circumscribed, linear, mixed, scaled

from fort.style import PLASTER, TILE, edges

MUD = 0xB99C74
STRAW = linear(0xB99A58)
CLAY = linear(0xA8603C)
SACKING = linear(0xA08A62)
GLOW = linear(0xFF9A3C)
TURQUOISE = linear(0x3E8C8A)
WHITEWASH = linear(PLASTER)
CLOTH_PALE = scaled(CREAM, 0.82)
# Goods are given at the size they have beside each other, and drawn to a man's measure.
GOODS = scale.touch("barrel") / 0.21


def rect(x0, y0, x1, y1):
    return [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]


# -- shells ---------------------------------------------------------------


def plaster(kit, wall, color=PLASTER):
    """Hand-smoothed render over a stone footing, stained at the foot and under the eaves."""
    base = linear(color) if isinstance(color, int) else color
    if kit.low:
        kit.add([wall.at(0, wall.z0, 0.009), wall.at(wall.length, wall.z0, 0.009), wall.at(wall.length, wall.z1, 0.009), wall.at(0, wall.z1, 0.009)], [(0, 1, 2, 3)], base)
        return
    nu, nv = max(2, round(wall.length / 0.05)), max(2, round((wall.z1 - wall.z0) / 0.05))
    points, colors = [], []
    for j in range(nv + 1):
        for i in range(nu + 1):
            u, z = i / nu * wall.length, wall.z0 + j / nv * (wall.z1 - wall.z0)
            p = wall.at(u, z)
            rough = noise.noise(p * 5) * 0.006 + noise.noise(p * 14) * 0.003
            points.append(wall.at(u, z, 0.006 + rough))
            streak = noise.noise(Vector((p.x * 7, p.y * 7, p.z * 0.9)))
            shade = 0.97 + 0.10 * noise.noise(p * 2.1) + 0.09 * streak - 0.22 * math.exp(-max(p.z, 0) / 0.10)
            colors.append(scaled(mixed(base, kit.warm, 0.18 + 0.22 * noise.noise(p * 3 + UP * 9)), shade))
    n = nu + 1
    kit.add(points, [(j * n + i, j * n + i + 1, (j + 1) * n + i + 1, (j + 1) * n + i) for j in range(nv) for i in range(nu)], colors, smooth=True)


def shell(kit, x0, y0, x1, y1, z0, z1, finish="stone", color=PLASTER, footing=0.16, **stone):
    """Four walls. Returned in the order front, right, back, left; u runs left to right seen from outside."""
    walls = []
    for a, b in edges(rect(x0, y0, x1, y1)):
        wall = Plane(a, b, z0, z1)
        if finish == "stone":
            kit.masonry(wall, **{"course": 0.13, "brick": 0.23, **stone})
        elif footing:
            kit.masonry(Plane(a, b, z0, z0 + footing), course=footing / 1.0, brick=0.21, relief=0.012, shade=0.92)
            plaster(kit, Plane(a, b, z0 + footing, z1), color)
        else:
            plaster(kit, wall, color)
        walls.append(wall)
    if kit.state:
        kit.litter(x0, y0, x1, y1, z1 - 0.015)
    return walls


def gable(kit, x0, y0, x1, y1, eave, rise, axis="x", over=0.08, color=TILE, finish="stone", ends=(True, True), tile=0.09, row=0.11):
    """Ridge roof over a rectangle with end walls and barge boards."""
    if kit.state:
        kit.litter(x0, y0, x1, y1, eave - 0.012)
    if axis == "x":
        along, across, length, width = Vector((1, 0, 0)), Vector((0, 1, 0)), x1 - x0, y1 - y0
    else:
        along, across, length, width = Vector((0, 1, 0)), Vector((-1, 0, 0)), y1 - y0, x1 - x0
    middle = Vector(((x0 + x1) / 2, (y0 + y1) / 2, 0))
    slope = rise / (width / 2)
    drop, half, reach = UP * (eave - over * slope), length / 2 + over, width / 2 + over
    ridge0, ridge1 = middle - along * half + UP * (eave + rise), middle + along * half + UP * (eave + rise)
    front0, front1 = middle - along * half - across * reach + drop, middle + along * half - across * reach + drop
    back0, back1 = middle - along * half + across * reach + drop, middle + along * half + across * reach + drop
    kit.tiles(front0, front1, ridge0, ridge1, color, tile=tile, row=row)
    kit.tiles(back1, back0, ridge1, ridge0, color, tile=tile, row=row)
    centre = middle + UP * (eave + rise + 0.03)
    yaw = math.atan2(along.y, along.x)
    kit.block(centre, (length + over * 2 + 0.02, 0.07, 0.055), color=scaled(linear(color), 1.15), yaw=yaw, chamfer=0.02)
    for sign, shown in zip((-1, 1), ends):
        if not shown:
            continue
        foot = middle + along * sign * length / 2
        left, right = foot - across * sign * width / 2, foot + across * sign * width / 2
        # Left and right are as seen from outside the end wall.
        kit.add([left + UP * eave, right + UP * eave, foot + UP * (eave + rise)], [(0, 1, 2)], kit.stone if finish == "stone" else WHITEWASH)
        if kit.state:
            # With the roof off it is seen from within as well.
            thick = along * sign * 0.035
            kit.add([right + UP * eave - thick, left + UP * eave - thick, foot + UP * (eave + rise) - thick], [(0, 1, 2)], scaled(kit.stone, 0.8) if finish == "stone" else scaled(WHITEWASH, 0.8))
        if not kit.low:
            rows = max(2, round(rise / 0.12))
            for k in range(rows):
                cut = (k + 0.9) / rows
                a, b = left.lerp(foot, cut), right.lerp(foot, cut)
                wall = Plane(a.xy, b.xy, eave + rise * k / rows, eave + rise * (k + 1) / rows, mitre=0)
                if wall.length > 0.04:
                    kit.masonry(wall, course=rise / rows, brick=0.21, shade=1.0 if finish == "stone" else 1.12)
        verge = middle + along * sign * (length / 2 + over * 0.9)
        for side in (-1, 1):
            kit.beam(verge + across * side * reach + drop - UP * 0.005, verge + UP * (eave + rise - 0.005), 0.045)


def flat_roof(kit, x0, y0, x1, y1, z, rim=0.10, color=PLASTER, beams=True, thick=0.07):
    """Beaten earth roof behind a low parapet with pole ends showing at the front and right."""
    base = linear(color)
    if kit.state == "frame":
        kit.litter(x0, y0, x1, y1, z)
        return
    kit.floor(x0, y0, x1, y1, z + 0.02, color=scaled(mixed(base, kit.warm, 0.35), 0.90), tile=0.5)
    for (ax, ay), (bx, by) in edges(rect(x0, y0, x1, y1)):
        size = (abs(bx - ax) + thick * (ay == by), abs(by - ay) + thick * (ax == bx))
        kit.block(((ax + bx) / 2, (ay + by) / 2, z + rim / 2 - 0.02), (max(size[0], thick), max(size[1], thick), rim + 0.04), color=scaled(base, 1.02), chamfer=0.022)
    if beams:
        poles(kit, x0, y0, x1, y1, z - 0.10)


def poles(kit, x0, y0, x1, y1, z):
    kit.detail += 1
    for a, b, out in (((x0, y0), (x1, y0), (0, -1)), ((x1, y0), (x1, y1), (1, 0))):
        length = abs(b[0] - a[0]) + abs(b[1] - a[1])
        count = max(2, round(length / 0.20))
        for i in range(count):
            t = (i + 0.5) / count
            x, y = a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t
            kit.beam((x - out[0] * 0.02, y - out[1] * 0.02, z), (x + out[0] * 0.10, y + out[1] * 0.10, z), 0.042, scaled(TIMBER, 1.1))
    kit.detail -= 1


def patch(kit, wall, u0, u1, z0, z1, d, color, surface=WOOD):
    kit.add([wall.at(u0, z0, d), wall.at(u1, z0, d), wall.at(u1, z1, d), wall.at(u0, z1, d)], [(0, 1, 2, 3)], color, surface)


def door(kit, wall, u, wide=1.0, tall=1.0, arched=True, pointed=False, color=TIMBER, dark=None, open_=False):
    """Plank door in a dressed frame; the frame is real geometry, the planks are surface.

    It fits a man, whatever the building: `wide` and `tall` count from there."""
    hatch(kit, wall, u, scale.DOOR_WIDTH * wide * kit.man, scale.DOOR * tall * kit.man, arched, pointed, color, dark, open_)


def hatch(kit, wall, u, width, height, arched=True, pointed=False, color=TIMBER, dark=None, open_=False):
    """An opening of a given size, for what no man walks through."""
    z = wall.z0
    if z + height > wall.z1 - 0.03 or not width / 2 <= u <= wall.length - width / 2:
        raise ValueError(f"{kit.name}: an opening {width:.2f} x {height:.2f} at {u:.2f} does not fit a wall {wall.length:.2f} x {wall.z1 - z:.2f}")
    arch = Arch(u, width, z, z + height, pointed) if arched else None
    if not kit.low:
        count = max(3, round(width / 0.06))
        for i in range(count):
            u0, u1 = u - width / 2 + i * width / count, u - width / 2 + (i + 1) * width / count
            top = (min(arch.height(u0), arch.height(u1)) + 0.01) if arch else z + height
            tone = VOID if open_ else scaled(color, kit.random.uniform(0.85, 1.25))
            patch(kit, wall, u0 + 0.002 * (not open_), u1 - 0.002 * (not open_), z, top, 0.018, tone)
        if not open_:
            for k in (0.25, 0.68):
                patch(kit, wall, u - width * 0.46, u + width * 0.46, z + height * k, z + height * k + 0.03, 0.022, IRON, METAL)
    if arch:
        kit.arch_ring(wall, arch, width=0.055, proud=0.034, dark=dark, count=4)
        return
    for side in (-1, 1):
        bar(kit, wall, u + side * (width / 2 + 0.025), z + height / 2, 0.05, height, 0.034)
    bar(kit, wall, u, z + height + 0.03, width + 0.16, 0.07, 0.044)


def bar(kit, wall, u, z, w, h, proud, color=None):
    c = scaled(color or TIMBER, kit.random.uniform(0.95, 1.1))
    quad = [(u - w / 2, z - h / 2), (u + w / 2, z - h / 2), (u + w / 2, z + h / 2), (u - w / 2, z + h / 2)]
    points = [wall.at(p, q, proud) for p, q in quad] + [wall.at(p, q, 0) for p, q in quad]
    kit.add(points, [(0, 1, 2, 3), (1, 0, 4, 5), (2, 1, 5, 6), (3, 2, 6, 7), (0, 3, 7, 4)], c, WOOD)


def window(kit, wall, u, z, width=0.15, height=0.22, shutters=True, color=None):
    if kit.low:
        return
    patch(kit, wall, u - width / 2, u + width / 2, z, z + height, 0.018, VOID)
    patch(kit, wall, u - width / 2 - 0.03, u + width / 2 + 0.03, z - 0.035, z, 0.030, scaled(kit.stone, 1.1), 0)
    patch(kit, wall, u - width / 2 - 0.03, u + width / 2 + 0.03, z + height, z + height + 0.035, 0.030, scaled(TIMBER, 1.05))
    if shutters:
        shade = color or linear(0x57665A)
        for side in (-1, 1):
            c = u + side * (width / 2 + width * 0.27)
            patch(kit, wall, c - width * 0.25, c + width * 0.25, z, z + height, 0.028, scaled(shade, kit.random.uniform(0.9, 1.1)))
    else:
        for k in (-0.17, 0.17):
            patch(kit, wall, u + width * k - 0.007, u + width * k + 0.007, z, z + height, 0.022, scaled(TIMBER, 1.2))


def back_windows(kit, walls, z, width=0.13, height=0.20, shutters=True):
    """Openings on the two sides turned away from the default camera."""
    for wall, spots in ((walls[2], (0.25, 0.72)), (walls[3], (0.5,))):
        for t in spots:
            window(kit, wall, t * wall.length, z, width, height, shutters)


def lattice_bay(kit, wall, u, z, width=0.34, height=0.36, reach=0.13):
    """Mashrabiya: a boxed lattice window on brackets."""
    middle = wall.straight(u, z + height / 2, reach / 2)
    yaw = math.atan2(wall.along.y, wall.along.x)
    kit.block(middle, (width, reach, height), yaw=yaw, color=scaled(linear(0x7A5533), 1.0), surface=WOOD, chamfer=0.006)
    kit.block(middle + UP * (height / 2 + 0.02), (width + 0.06, reach + 0.05, 0.04), yaw=yaw, color=scaled(TIMBER, 0.9), surface=WOOD)
    for side in (-1, 1):
        foot = wall.straight(u + side * width * 0.36, z - 0.12, 0.0)
        kit.beam(foot, wall.straight(u + side * width * 0.36, z, reach * 0.8), 0.03)
    if kit.low:
        return
    face = Plane(wall.straight(u - width / 2, 0, reach).xy, wall.straight(u + width / 2, 0, reach).xy, z, z + height, mitre=0)
    columns, rows = 9, 9
    for i in range(columns):
        for j in range(rows):
            if (i + j) % 2:
                a, b = (i + 0.15) / columns * width, (i + 0.85) / columns * width
                c, d = z + (j + 0.2) / rows * height, z + (j + 0.8) / rows * height
                patch(kit, face, a, b, c, d, 0.003, scaled(VOID, 1.4))


def awning(kit, wall, u0, u1, z, reach=0.36, drop=0.14, posts=True, stripes=7, team=True, ground=0.0):
    """Striped cloth on a frame; team stripes alternate with cream."""
    outer = TEAM if team else scaled(linear(0xB57B3E), 1.0)
    count = stripes if not kit.low else 1
    for i in range(count):
        a, b = u0 + (u1 - u0) * i / count, u0 + (u1 - u0) * (i + 1) / count
        color = outer if i % 2 == 0 else CLOTH_PALE
        top = [wall.straight(a, z, 0.01), wall.straight(b, z, 0.01)]
        sag = [wall.straight(a, z - drop * 0.62, reach * 0.52), wall.straight(b, z - drop * 0.62, reach * 0.52)]
        edge = [wall.straight(a, z - drop, reach), wall.straight(b, z - drop, reach)]
        hem = [wall.straight(a, z - drop - 0.07, reach + 0.004), wall.straight(b, z - drop - 0.07, reach + 0.004)]
        points = top + sag + edge + hem
        kit.add(points, [(2, 3, 1, 0), (4, 5, 3, 2), (6, 7, 5, 4)], color, CLOTH)
        if kit.low:
            under = [p - UP * 0.012 for p in points]
            kit.add(under, [(0, 1, 3, 2), (2, 3, 5, 4), (4, 5, 7, 6)], color, CLOTH)
    if posts:
        for u in (u0 + 0.02, u1 - 0.02):
            foot = wall.straight(u, ground, reach - 0.048)
            kit.beam(foot, Vector((foot.x, foot.y, z - drop - 0.004)), 0.034)


# -- turned shapes ----------------------------------------------------------


def lathe(kit, x, y, z, profile, color, surface=0, sides=10, smooth=True, squash=1.0):
    """Revolve (radius, height) pairs; `color` is one colour or one per ring."""
    n = max(8, sides * 2 // 3) if kit.low else sides * 2
    swell = circumscribed(n) * 1.01 if kit.low else 1.0
    ring_colors = color if isinstance(color, list) else [color] * len(profile)
    points, colors = [], []
    for (r, h), c in zip(profile, ring_colors):
        for i in range(n):
            a = (i + 0.5) / n * math.tau
            points.append((x + math.cos(a) * r * swell, y + math.sin(a) * r * swell * squash, z + h))
            colors.append(c if c == TEAM else scaled(c, 1 + 0.05 * noise.noise(Vector(points[-1]) * 9)))
    faces = [(j * n + i, j * n + (i + 1) % n, (j + 1) * n + (i + 1) % n, (j + 1) * n + i) for j in range(len(profile) - 1) for i in range(n)]
    faces.append(tuple((len(profile) - 1) * n + i for i in range(n)))
    kit.add(points, faces, colors, surface, smooth)


def barrel(kit, x, y, z=0.0, r=0.085, h=0.21):
    r, h = r * GOODS * kit.man, h * GOODS * kit.man
    wood = scaled(linear(0x7B5733), kit.placement.uniform(0.85, 1.15))
    if kit.low:
        lathe(kit, x, y, z, [(r * 0.86, 0), (r, h / 2), (r * 0.86, h)], wood, WOOD)
        return
    lathe(kit, x, y, z, [(r * 0.84, 0), (r * 0.95, h * 0.24), (r * 1.0, h * 0.5), (r * 0.95, h * 0.76), (r * 0.84, h), (r * 0.76, h), (r * 0.76, h - 0.015)], [scaled(wood, k) for k in (0.7, 1, 1, 1, 1.1, 1.1, 0.7)], WOOD)
    for k in (0.22, 0.78):
        lathe(kit, x, y, z + h * k - 0.010, [(r * 0.97, 0), (r * 0.98, 0.02), (r * 0.9, 0.021)], IRON, METAL)


def sack(kit, x, y, z=0.0, r=0.085, color=SACKING, open_=None):
    """Slumped sack with a tied neck, or rolled open to show what it holds."""
    r = r * GOODS * kit.man
    k, turn = kit.placement.uniform(0.85, 1.1), kit.placement.uniform(0.72, 0.86)
    tones = (0.62, 0.95, 1.0, 0.95, 0.55, 1.05)
    profile = [(0.86, 0), (1.08, 0.35), (1.0, 1.1), (0.72, 1.75), (0.22, 2.05), (0.42, 2.45)]
    if open_:
        profile = [(0.86, 0), (1.08, 0.40), (0.98, 1.0), (0.90, 1.22), (0.76, 1.20), (0.25, 1.50)]
    colors = [scaled(color, k * t) for t in tones]
    if open_:
        colors[4:] = [open_, scaled(open_, 1.1)]
    lathe(kit, x, y, z, [(r * a, r * h) for a, h in profile], colors, CLOTH, sides=9, squash=turn)


def flour(kit, x, y, z=0.0, r=0.08, yaw=0.0, open_=False):
    """Pillow of pale sailcloth, tied at the neck and marked with a miller's stripe."""
    r = r * GOODS * kit.man
    pale, stripe = scaled(CREAM, 0.92), linear(0x9C4A34)
    if kit.state:
        return
    lathe(kit, x, y, z, [(r * 0.90, 0), (r * 1.06, r * 0.45), (r * 1.08, r * 1.0)], [scaled(pale, 0.72), pale, pale], CLOTH, sides=9, squash=0.78)
    lathe(kit, x, y, z + r, [(r * 1.085, 0), (r * 1.085, r * 0.22)], stripe, CLOTH, sides=9, squash=0.78)
    if open_:
        lathe(kit, x, y, z + r * 1.22, [(r * 1.08, 0), (r * 1.02, r * 0.5), (r * 1.12, r * 0.62), (r * 0.86, r * 0.60), (r * 0.30, r * 0.84)], [pale, pale, scaled(pale, 1.05), linear(0xF4EEDF), linear(0xFBF7EC)], CLOTH, sides=9, squash=0.78)
        return
    lathe(kit, x, y, z + r * 1.22, [(r * 1.08, 0), (r * 0.80, r * 0.55), (r * 0.26, r * 0.88)], [pale, scaled(pale, 1.02), scaled(pale, 0.7)], CLOTH, sides=9, squash=0.78)
    lathe(kit, x, y, z + r * 2.08, [(r * 0.30, 0), (r * 0.30, r * 0.12)], scaled(TIMBER, 0.8), WOOD, sides=6)
    lathe(kit, x, y, z + r * 2.18, [(r * 0.24, 0), (r * 0.48, r * 0.36)], [scaled(pale, 0.75), scaled(pale, 1.05)], CLOTH, sides=8)


def jar(kit, x, y, z=0.0, r=0.07, h=0.22, color=CLAY):
    r, h = r * GOODS * kit.man, h * GOODS * kit.man
    profile = [(r * 0.5, 0), (r, h * 0.45), (r * 0.85, h * 0.75), (r * 0.42, h * 0.9), (r * 0.55, h)]
    lathe(kit, x, y, z, profile, [scaled(color, k) for k in (0.75, 1, 1.05, 0.95, 1.1)], sides=9)


def crate(kit, x, y, z=0.0, size=0.18, yaw=0.0):
    """A nailed box. Gives back how high its lid is, for what stands on it."""
    size = size * GOODS * kit.man
    c = scaled(linear(0x86623C), kit.placement.uniform(0.85, 1.15))
    kit.block((x, y, z + size / 2), (size, size, size), color=c, yaw=yaw, surface=WOOD, chamfer=0.004)
    if not kit.low:
        for k in (0.12, 0.88):
            kit.block((x, y, z + size * k), (size + 0.016, size + 0.016, 0.028), color=scaled(c, 0.8), yaw=yaw, surface=WOOD, chamfer=0.004)
    return z + size


def basket(kit, x, y, z, color, r=0.075):
    r = r * GOODS * kit.man
    lathe(kit, x, y, z, [(r * 0.75, 0), (r, r * 1.07), (r * 0.92, r * 1.2), (r * 0.5, r * 1.67)], [scaled(STRAW, 0.6), scaled(STRAW, 0.8), color, scaled(color, 1.15)], CLOTH, sides=8)


def logs(kit, x, y, length=0.5, rows=3, r=0.045, axis="y", z=0.0):
    direction = Vector((0, 1, 0)) if axis == "y" else Vector((1, 0, 0))
    side = Vector((1, 0, 0)) if axis == "y" else Vector((0, 1, 0))
    for row in range(rows):
        for i in range(rows - row):
            centre = Vector((x, y, z)) + side * ((i - (rows - row - 1) / 2) * r * 2.05) + UP * (r + row * r * 1.75)
            shift = direction * kit.placement.uniform(-0.03, 0.03)
            log(kit, centre - direction * length / 2 + shift, centre + direction * length / 2 + shift, r)


def log(kit, a, b, r, color=None):
    """Round timber with pale cut ends."""
    a, b = Vector(a), Vector(b)
    turn, sides = (b - a).to_track_quat("Z", "Y"), 6 if kit.low else 12
    bark = scaled(color or linear(0x6B4E34), kit.placement.uniform(0.85, 1.2))
    points = [end + turn @ Vector((math.cos(i / sides * math.tau) * r, math.sin(i / sides * math.tau) * r, 0)) for end in (a, b) for i in range(sides)]
    kit.add(points, [(i, (i + 1) % sides, sides + (i + 1) % sides, sides + i) for i in range(sides)], bark, WOOD, True)
    ends = scaled(linear(0xB98F5C), kit.placement.uniform(0.9, 1.1))
    kit.add(points, [tuple(reversed(range(sides))), tuple(range(sides, 2 * sides))], ends, WOOD)


def haystack(kit, x, y, r=0.24, h=0.40, z=0.0):
    profile = [(r * 0.85, 0), (r, h * 0.28), (r * 0.86, h * 0.6), (r * 0.5, h * 0.87), (r * 0.12, h)]
    lathe(kit, x, y, z, profile, [scaled(STRAW, k) for k in (0.62, 0.9, 1.0, 1.08, 0.9)], CLOTH, sides=12)
    if kit.low:
        return
    for _ in range(round(260 * r)):
        a, t = kit.random.uniform(0, math.tau), kit.random.uniform(0.12, 0.92)
        i = next(i for i in range(len(profile) - 1) if profile[i + 1][1] >= t * h)
        (r0, h0), (r1, h1) = profile[i], profile[i + 1]
        k = r0 + (r1 - r0) * (t * h - h0) / (h1 - h0) + 0.002
        q = Vector((x + math.cos(a) * k, y + math.sin(a) * k, z + t * h))
        down = Vector((math.cos(a) * (r0 - r1), math.sin(a) * (r0 - r1), h0 - h1)).normalized()
        kit.beam(q, q + down * 0.05, 0.007, scaled(STRAW, kit.random.uniform(0.75, 1.2)), CLOTH)


def fence(kit, points, height=None, rails=2, step=0.28):
    height = height or scale.touch("fence") * kit.man
    for a, b in zip(points, points[1:]):
        a, b = Vector((*a, 0)), Vector((*b, 0))
        count = max(1, round((b - a).length / step))
        for i in range(count + 1):
            p = a.lerp(b, i / count)
            kit.beam(p, p + UP * height * kit.placement.uniform(0.95, 1.12), 0.036)
        for k in range(rails):
            z = height * (0.42 + 0.42 * k)
            kit.beam(a + UP * z, b + UP * (z + 0.01), 0.026, scaled(TIMBER, 1.2))


def wheel(kit, centre, normal, r=0.13, width=0.03, spokes=6):
    centre, normal = Vector(centre), Vector(normal).normalized()
    turn, count = normal.to_track_quat("Z", "Y"), 8 if kit.low else 12
    rim = [centre + turn @ Vector((math.cos(i / count * math.tau) * r, math.sin(i / count * math.tau) * r, 0)) for i in range(count)]
    for p, q in zip(rim, rim[1:] + rim[:1]):
        kit.beam(p, q + (q - p).normalized() * width * 0.3, width, scaled(TIMBER, 1.1))
    for i in range(spokes // 2):
        a = i / spokes * math.tau
        arm = turn @ Vector((math.cos(a) * r, math.sin(a) * r, 0))
        kit.beam(centre - arm, centre + arm, width * 0.7, scaled(TIMBER, 1.3))
    kit.beam(centre - normal * width, centre + normal * width, width * 1.8, scaled(TIMBER, 0.8))


def chimney(kit, x, y, z0, z1, size=0.20):
    shell(kit, x - size / 2, y - size / 2, x + size / 2, y + size / 2, z0, z1, brick=0.13, course=0.10)
    kit.block((x, y, z1 + 0.02), (size + 0.06, size + 0.06, 0.05))
    kit.block((x, y, z1 + 0.05), (size * 0.6, size * 0.6, 0.02), color=VOID)
    kit.marks.setdefault("Smoke", []).append((x, y, z1 + 0.08))


def fire(kit, x, y, z=0.0, r=0.11, smoke=True):
    """Ring of stones, embers and crossed wood; `Fire` marks where the client may burn it."""
    kit.disc(x, y, r, z + 0.012, color=scaled(VOID, 1.3), segments=8)
    for i in range(7):
        a = i / 7 * math.tau
        kit.block((x + math.cos(a) * r, y + math.sin(a) * r, z + 0.025), (0.06, 0.045, 0.05), yaw=a, color=linear(0x6E675C))
    kit.block((x, y, z + 0.03), (r * 0.9, r * 0.9, 0.03), color=GLOW)
    for a in (0.4, 1.7, 2.7):
        d = Vector((math.cos(a), math.sin(a), 0)) * r * 0.75
        kit.beam(Vector((x, y, z + 0.03)) - d, Vector((x, y, z + 0.10)) + d * 0.2, 0.028, scaled(TIMBER, 0.45))
    kit.marks.setdefault("Fire", []).append((x, y, z + 0.06))
    if smoke:
        kit.marks.setdefault("Smoke", []).append((x, y, z + 0.25))


def steps(kit, x0, x1, y, count, rise, run, direction=-1):
    """Straight flight rising away from `direction` along Y."""
    for i in range(count):
        depth = run * (count - i)
        kit.block(((x0 + x1) / 2, y + direction * depth / 2, rise * (i + 0.5)), (x1 - x0, depth, rise), chamfer=0.01)


def side_stair(kit, y_wall, x0, x1, z, depth=0.20, count=8):
    """Masonry flight along the front of a wall, from x0 at the ground to x1 at height z."""
    for i in range(count):
        a = x0 + (x1 - x0) * i / count
        kit.block(((a + x1) / 2, y_wall - depth / 2, z * (i + 0.5) / count), (abs(x1 - a), depth, z / count), chamfer=0.01)


def shield(kit, wall, u, z, size=0.13, crossed=True):
    """Small painted shield in team colour."""
    outline = [(-0.5, 0.45), (-0.5, 0), (-0.28, -0.42), (0, -0.62), (0.28, -0.42), (0.5, 0), (0.5, 0.45)]
    d = 0.030
    kit.add([wall.at(u + x * size, z + y * size, d) for x, y in outline], [tuple(range(7))], TEAM, CLOTH)
    if kit.low:
        return
    for w, h in ((0.12, 0.9), (0.7, 0.14)) if crossed else ((0.45, 0.45),):
        patch(kit, wall, u - w * size / 2, u + w * size / 2, z - h * size / 2, z + h * size / 2, d + 0.004, CREAM, CLOTH)


def weapon_rack(kit, x, y, width=0.5, count=6, height=0.62):
    """Spears leaning on a rail."""
    for side in (-1, 1):
        kit.beam((x + side * width / 2, y, 0), (x + side * width / 2, y, height * 0.62), 0.036)
    kit.beam((x - width / 2, y, height * 0.58), (x + width / 2, y, height * 0.58), 0.032)
    for i in range(count):
        px = x - width / 2 + (i + 0.5) * width / count
        kit.beam((px, y - 0.10, 0), (px + 0.01, y + 0.03, height), 0.016, scaled(TIMBER, 1.5))
        kit.beam((px + 0.01, y + 0.03, height), (px + 0.012, y + 0.045, height + 0.07), 0.026, scaled(IRON, 1.9), METAL)
