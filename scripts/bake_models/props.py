"""Resource-node + prop builders. Proportions match render/models/props.rs
(animals ~0.7 long facing -Y -> game +Z, trees ~1.6-2.4 tall, rocks ~0.9 wide).
"""

import math
import random

from common import Builder, rgba
from mathutils import Matrix, Vector

TRUNK = 0x6B4A2B
TRUNK_DARK = 0x553A20


# ── trees ────────────────────────────────────────────────────────────────────


def _leaves(b, rng, center, spread, color, count=90, size=0.075):
    groups = {}
    for _ in range(count):
        angle = rng.random() * math.tau
        radius = math.sqrt(rng.random())
        x = center[0] + math.cos(angle) * radius * spread[0]
        y = center[1] + math.sin(angle) * radius * spread[1]
        z = center[2] + (rng.random() * 2 - 1) * spread[2] * math.sqrt(1 - radius * radius)
        yaw = rng.random() * math.tau
        length = size * (0.7 + rng.random() * 0.8)
        c, d = math.cos(yaw)*length, math.sin(yaw)*length
        shade = color + rng.choice((0, 0x090B06, 0x141907))
        verts, faces = groups.setdefault(shade, ([], []))
        n = len(verts)
        leaf = [(x-c,y-d,z), (x+d*.5,y-c*.5,z+.015), (x+c,y+d,z+.025), (x-d*.5,y+c*.5,z+.015), (x,y,z+.04)]
        verts.extend(leaf + leaf)
        for i in range(4):
            tri = (n+i, n+(i+1)%4, n+4)
            faces.append(tri)
            faces.append(tuple(v+5 for v in reversed(tri)))
    for shade, (verts, faces) in groups.items():
        b.mesh(shade, verts, faces)


def _foliage(b, color, r, loc, scale=None, noise=0.25):
    scale = scale or (1, 1, 1)
    rng = random.Random(color + sum(int(v*1000)*(i+1) for i,v in enumerate(loc)))
    _leaves(b, rng, loc, tuple(r*v for v in scale), color,
            count=max(18, round(180*r*r)), size=max(.045, r*(.3+noise*.15)))


def _tree_limb(groups, path, radius, rng, pale=False, sides=8, taper=.2):
    rings = []
    sides = max(sides,16) if radius > .07 else sides
    phase = rng.random()*math.tau
    color = 0x726E59 if pale else 0x66533E
    for i, point in enumerate(path):
        tangent = (path[min(i+1,len(path)-1)]-path[max(0,i-1)]).normalized()
        axis = tangent.cross(Vector((0,1,0))).normalized()
        if axis.length_squared < .001:
            axis = Vector((1,0,0))
        other = tangent.cross(axis).normalized()
        t = i/(len(path)-1)
        r = radius*((1-t)+t*taper)
        ring = []
        for j in range(sides):
            a = math.tau*j/sides
            flute = 1+.13*math.sin(a*3+phase+t*.6)
            ring.append(point+(axis*math.cos(a)+other*math.sin(a))*r*flute)
        rings.append(ring)
    _face(groups,_shade(color,.8),list(reversed(rings[0])))
    for i in range(len(rings)-1):
        for j in range(sides):
            k = (j+1)%sides
            shade = _shade(color,.95+.10*((j*3+i)%7)/6)
            _face(groups,shade,[rings[i][j],rings[i][k],rings[i+1][k],rings[i+1][j]])
    _face(groups,color,rings[-1])


def _tree_leaf(groups, point, forward, length, width, color, rng):
    forward = forward.normalized()
    side = forward.cross(Vector((0,0,1))).normalized()
    if side.length_squared < .001:
        side = Vector((1,0,0))
    side = Matrix.Rotation(rng.uniform(-.65,.65),3,forward) @ side
    normal = side.cross(forward).normalized()
    mid = point+forward*length*.48
    if width > length*.25:
        vertices = [point, point+forward*length*.35+side*width,
                    point+forward*length*.72+side*width*.7, point+forward*length,
                    point+forward*length*.72-side*width*.7,
                    point+forward*length*.35-side*width]
    else:
        vertices = [point, mid+side*width, point+forward*length,mid-side*width]
    crest = mid+normal*width*.23
    for a in range(len(vertices)):
        face = [vertices[a],vertices[(a+1)%len(vertices)],crest]
        _face(groups,color,face)
        _face(groups,_shade(color,1.08),list(reversed(face)))


def _broadleaf(name, seed, height, olive=False):
    rng = random.Random(seed)
    b, groups = Builder(name), {}
    crown = height*.77
    lean = Vector((rng.uniform(-.1,.1),rng.uniform(-.1,.1),0))
    trunk = _plant_curve((0,0,-.025),lean+Vector((0,0,crown)),(.075,-.035,0),steps=7)
    radius = .13 if olive else height*.054
    _tree_limb(groups,trunk,radius,rng,pale=olive,sides=10,taper=.11)
    for i in range(5):
        angle = i*math.tau/5+rng.uniform(-.25,.25)
        root = Vector((math.cos(angle),math.sin(angle),0))*radius*2.6
        _tree_limb(groups,_plant_curve((0,0,.19),root,(0,0,-.045),steps=3),
                   radius*.38,rng,pale=olive,sides=6,taper=.12)
    for i in range(9):
        angle = i*2.399+rng.uniform(-.3,.3)
        direction = Vector((math.cos(angle),math.sin(angle),0))
        level = .33+.051*i
        start = Vector((lean.x*level,lean.y*level,height*level))
        reach = height*(.32 if olive else .29)*(1-.035*i)*rng.uniform(.86,1.13)
        tip = start+direction*reach+Vector((0,0,height*rng.uniform(.16,.24)))
        path = _plant_curve(start,tip,direction*.035+Vector((0,0,.10)),steps=4)
        _tree_limb(groups,path,radius*(.43-.018*i),rng,pale=olive,sides=7,taper=.17)
        for twig in range(5):
            t = .32+twig*.135
            origin = path[min(3,int(t*4))].lerp(path[min(4,int(t*4)+1)],t*4%1)
            angle2 = angle+(-1 if twig%2 else 1)*rng.uniform(.48,1.0)
            out = Vector((math.cos(angle2),math.sin(angle2),rng.uniform(.3,.6)))
            shoot = _plant_curve(origin,origin+out*rng.uniform(.22,.36),
                                 (0,0,.035),steps=3)
            _tree_limb(groups,shoot,radius*.105,rng,pale=olive,sides=5,taper=.13)
            for leaf in range(28 if not olive else 32):
                phase = rng.random()*math.tau
                reach = math.sqrt(rng.random())*(.18 if olive else .22)
                stem = shoot[-1]+Vector((math.cos(phase)*reach,math.sin(phase)*reach,
                                        rng.uniform(-.13,.13)*math.sqrt(1-(reach/.23)**2)))
                leaf_a = phase+rng.uniform(-.5,.5)
                vector = Vector((math.cos(leaf_a),math.sin(leaf_a),rng.uniform(-.3,.5)))
                length = rng.uniform(.08,.12) if olive else rng.uniform(.10,.145)
                width = length*(.15 if olive else .34)
                green = rng.choice([0x647052,0x707D5A,0x788260]) if olive else rng.choice([0x405B36,0x506B3E,0x5B7445])
                _tree_leaf(groups,stem,vector,length,width,green,rng)
    return _plant_finish(b,groups)


def tree_broadleaf():
    return _broadleaf('tree_broadleaf',17,2.15)


def tree_broadleaf_tall():
    return _broadleaf('tree_broadleaf_tall',23,2.9)


def tree_olive():
    return _broadleaf('tree_olive',41,1.65,olive=True)


def tree_conifer():
    b,groups,rng = Builder('tree_conifer'),{},random.Random(31)
    _tree_limb(groups,_plant_curve((0,0,-.02),(.035,-.02,2.65),(.025,0,0),steps=8),
               .105,rng,sides=9,taper=.08)
    for layer in range(6):
        z = .55+layer*.32
        reach = .68*(1-layer*.115)
        for arm in range(4):
            angle = arm*math.tau/4+layer*.71+rng.uniform(-.15,.15)
            direction = Vector((math.cos(angle),math.sin(angle),0))
            side = Vector((-direction.y,direction.x,0))
            path = _plant_curve((0,0,z+.035),direction*reach+Vector((0,0,z)),
                                (0,0,-.065),steps=4)
            _tree_limb(groups,path,.022*(1-layer*.06),rng,sides=5,taper=.15)
            for twig in range(1,4):
                origin = path[twig]
                for sign in [-1,1]:
                    end = origin+side*sign*.18*(1-twig*.13)+direction*.07+Vector((0,0,.018))
                    twig_path = _plant_curve(origin,end,(0,0,.02),steps=2)
                    _tree_limb(groups,twig_path,.0045,rng,sides=4,taper=.15)
                    for tuft in range(4):
                        center = twig_path[0].lerp(twig_path[-1],.18+tuft*.22)
                        for turn in [-1,0,1]:
                            vector = direction*.65+side*(sign*.3+turn*.4)+Vector((0,0,.10))
                            _tree_leaf(groups,center,vector,.085,.022,
                                       0x3C5949 if (twig+tuft)%2 else 0x506953,rng)
    return _plant_finish(b,groups)


def tree_palm():
    b,groups,rng = Builder('tree_palm'),{},random.Random(73)
    trunk = _plant_curve((0,0,-.02),(.13,-.025,2.4),(.045,.018,0),steps=16)
    _tree_limb(groups,trunk,.105,rng,sides=10,taper=.65)
    for i,point in enumerate(trunk[1:-1]):
        b.torus(0x8F7959,.098-i*.0019,.007,tuple(point),seg=10)
    crown=trunk[-1]
    for i in range(11):
        angle=i*2.399
        direction=Vector((math.cos(angle),math.sin(angle),0))
        side=Vector((-direction.y,direction.x,0))
        end=crown+direction*rng.uniform(.78,1.02)+Vector((0,0,-rng.uniform(.24,.46)))
        spine=_plant_curve(crown,end,(0,0,.24),steps=12)
        _tree_limb(groups,spine,.014,rng,sides=5,taper=.1)
        for j in range(1,11):
            reach=.29*math.sin(j/12*math.pi)**.7
            for sign in [-1,1]:
                start=spine[j]
                tip=start+side*(sign*reach)+direction*.12+Vector((0,0,-.09))
                _plant_leaf(groups,0x546B3D if i%2 else 0x657847,
                            _plant_curve(start,tip,(0,0,.022),steps=3),.028,folded=False)
    for i in range(3):
        angle=i*math.tau/3
        b.sphere(0x806548,.045,(crown.x+math.cos(angle)*.08,crown.y+math.sin(angle)*.08,crown.z-.11),seg=8)
    return _plant_finish(b,groups)


# ── rocks (AoE4-style low rubble fields; angular slabs, dark crevices) ──────

STONE_LIGHT = 0xB6AF9D
STONE_CREV = 0x8E8879
GOLD_ROCK = 0x938978
GOLD_ROCK_CREV = 0x6D665B
GOLD_VEIN = 0xD6B24A


def _shade(color, factor):
    return sum(min(255, round(((color >> bit) & 255) * factor)) << bit for bit in (16, 8, 0))


def _face(groups, color, vertices, detail=0):
    if detail:
        for corner in range(1, len(vertices)-1):
            a, b, c = vertices[0], vertices[corner], vertices[corner+1]
            normal = (b-a).cross(c-a).normalized()
            def sample(i, j):
                u, v = i/detail, j/detail
                point = a*(1-u-v)+b*u+c*v
                grain = math.sin(point.x*127+point.y*83+point.z*191)
                return point + normal * (min(u, v, 1-u-v)*.004*grain)
            for i in range(detail):
                for j in range(detail-i):
                    triangles = [(sample(i,j), sample(i+1,j), sample(i,j+1))]
                    if i+j < detail-1:
                        triangles.append((sample(i+1,j), sample(i+1,j+1), sample(i,j+1)))
                    for tri in triangles:
                        _face(groups, color, tri)
        return
    verts, faces = groups.setdefault(color, ([], []))
    offset = len(verts)
    verts.extend(tuple(v) for v in vertices)
    faces.append(tuple(range(offset, offset + len(vertices))))


def _ribbon(b, sample, width, color, start=0.05, end=0.95, segments=8, reverse=False):
    vertices = []
    for i in range(segments + 1):
        t = start + (end - start) * i / segments
        local = width * (.7 + .3*math.sin(t*23+1.3))
        vertices.extend((tuple(sample(t, -local)), tuple(sample(t, local))))
    faces = [(2*i, 2*i+2, 2*i+3, 2*i+1) for i in range(segments)]
    b.mesh(color, vertices, [tuple(reversed(face)) for face in faces] if reverse else faces)


def _fracture(b, rng, color, crev, pos, size, yaw, layers=3, mineral=False):
    outline = [(-.48, -.33), (-.21, -.5), (.35, -.44), (.5, -.12),
               (.39, .41), (.03, .5), (-.44, .34)]
    c, s = math.cos(yaw), math.sin(yaw)
    polygon = []
    for x, y in outline:
        x = (x + rng.uniform(-.085, .085)) * size[0]
        y = (y + rng.uniform(-.085, .085)) * size[1]
        polygon.append((c*x-s*y, s*x+c*y))
    roof = [size[2] * (1 + .4*x/size[0] - .24*y/size[1] + rng.uniform(-.13, .09))
            for x, y in polygon]
    tapers = [rng.uniform(.69, .96) for _ in polygon]
    rings = []
    sections = [(0, 1)]
    for layer in range(1, layers):
        level = layer / layers + rng.uniform(-.1, .1)
        sections.extend(((level-.01, 1), (level, .99), (level+.01, 1)))
    sections.append((1, 1))
    for t, radius in sections:
        rings.append([Vector((pos[0]+x*radius*(1-t+t*taper)+t*.045,
                              pos[1]+y*radius*(1-t+t*taper), pos[2]+height*t-.025))
                      for (x, y), height, taper in zip(polygon, roof, tapers)])
    groups = {}
    count = len(polygon)
    _face(groups, crev, list(reversed(rings[0])))
    for row in range(len(rings)-1):
        seam = sections[row+1][0] - sections[row][0] < .025
        for edge in range(count):
            nxt = (edge+1) % count
            shade = _shade(color, .87) if seam else _shade(color, .9 + (edge*3+row//3)%7*.025)
            _face(groups, shade, [rings[row][edge], rings[row][nxt],
                                  rings[row+1][nxt], rings[row+1][edge]],
                  detail=3 if layers > 1 and not seam else 0)
    top = sum(rings[-1], Vector()) / count
    top.z += size[2] * .08
    triangles = []
    for edge in range(count):
        tri = [top, rings[-1][edge], rings[-1][(edge+1)%count]]
        triangles.append(tri)
        _face(groups, _shade(color, .97 + edge%4*.025), tri, detail=3 if layers > 1 else 0)
    for shade, (verts, faces) in groups.items():
        b.mesh(shade, verts, faces)
    if not mineral:
        return
    for edge in [1, 3, 5]:
        a, d, e = triangles[edge]
        normal = (d-a).cross(e-a).normalized()
        phase = rng.random() * math.tau
        def cap(t, width, a=a, d=d, e=e, normal=normal, phase=phase):
            u = .13 + .67*t
            v = .11 + .045*math.sin(t*7+phase) + width
            return a*(1-u-v) + d*u + e*v + normal*.0018
        _ribbon(b, cap, .04, 0xA68B65)
        _ribbon(b, lambda t, w: cap(t, w)+normal*.0006, .018, 0xC7BDA5)
        for start in [.18, .62]:
            _ribbon(b, lambda t, w: cap(t, w)+normal*.0012, .009, GOLD_VEIN,
                    start, start+.07, segments=2)
    edge = 1
    def side(t, width, lift=.0025):
        z = t * (len(rings)-1)
        row = min(int(z), len(rings)-2)
        f = z-row
        u = .45 + .13*math.sin(t*5) + width
        a = rings[row][edge].lerp(rings[row][edge+1], u)
        d = rings[row+1][edge].lerp(rings[row+1][edge+1], u)
        normal = (rings[row][edge+1]-rings[row][edge]).cross(d-a).normalized()
        return a.lerp(d, f) + normal*lift
    _ribbon(b, side, .05, 0xA68B65, segments=len(rings)*3, reverse=True)
    _ribbon(b, lambda t, w: side(t, w, .0032), .025, 0xC7BDA5,
            segments=len(rings)*3, reverse=True)
    _ribbon(b, lambda t, w: side(t, w, .004), .01, GOLD_VEIN,
            .45, .55, segments=3, reverse=True)


def _slab_field(name, seed, color, crev, big=3, mid=3, chips=6, span=0.55, mineral=False):
    b = Builder(name)
    rng = random.Random(seed)
    yaw = rng.uniform(-.35, .35)
    positions = [(-.1, .10), (.28, -.22), (-.29, -.29)]
    sizes = [(.94, .84, .43), (.64, .55, .28), (.49, .43, .21)]
    for i in range(big):
        x, y = positions[i]
        _fracture(b, rng, color, crev, (x, y, .02),
                  sizes[i], yaw+rng.uniform(-.3, .3),
                  mineral=mineral)
    for i in range(mid+chips):
        a = i*2.399+rng.uniform(-.2, .2)
        radius = span * (.78+rng.random()*.54)
        size = rng.uniform(.13, .22) if i < mid else rng.uniform(.07, .12)
        _fracture(b, rng, _shade(color, .93), crev,
                  (math.cos(a)*radius, math.sin(a)*radius, .014),
                  (size*1.2, size, size*.42), yaw+rng.uniform(-.8, .8), layers=1)
    return b, rng


def _finish_rock(b):
    obj = b.join(subdivide=0)
    colors = obj.data.color_attributes["Col"]
    for vertex, color in zip(obj.data.vertices, colors.data):
        x, y, z = vertex.co
        broad = math.sin(x*19+y*13+z*23) * math.sin(x*11-y*17+z*7)
        fine = math.sin(x*71+y*53+z*97) * math.sin(x*43-y*61+z*31)
        factor = 1 + .045*broad + .018*fine
        r, g, blue, alpha = color.color
        color.color = (r*factor, g*factor, blue*factor, alpha)
    return obj


def stone_a():
    b, _ = _slab_field("stone_a", 11, STONE_LIGHT, STONE_CREV)
    return _finish_rock(b)


def stone_b():
    b, _ = _slab_field("stone_b", 23, STONE_LIGHT, STONE_CREV, big=2, mid=4)
    return _finish_rock(b)


def stone_c():
    b, _ = _slab_field("stone_c", 37, 0xAAA797, STONE_CREV, big=3, mid=2, chips=8)
    return _finish_rock(b)


def _gold_mine(name, seed):
    b, _ = _slab_field(name, seed, GOLD_ROCK, GOLD_ROCK_CREV, big=3, mid=3, chips=5,
                       span=0.5, mineral=True)
    return _finish_rock(b)


def gold_a():
    return _gold_mine("gold_a", 41)


def gold_b():
    return _gold_mine("gold_b", 53)


# ── food animals (face -Y -> game +Z; sim anchor at origin) ─────────────────

HIDE_DEER = 0x8A6A42
HIDE_DEER_DK = 0x6E5232
BELLY = 0xA8895E
HIDE_BOAR = 0x4F3A28
HIDE_BOAR_DK = 0x3A2B1D


def _animal_bone(b, color, start, end, radius, tip=None):
    a, z = Vector(start), Vector(end)
    obj = b.cyl(color,radius,(z-a).length,tuple((a+z)*.5),seg=10,
                r_top=radius*.65 if tip is None else tip,bevel=0)
    obj.rotation_euler=(z-a).to_track_quat('Z','Y').to_euler()
    return obj


def _animal_loft(b, color, sections, underside=None):
    vertices, faces = [], []
    count = 18
    for y,z,rx,rz in sections:
        for i in range(count):
            a=i*math.tau/count
            vertices.append((math.cos(a)*rx,y,z+math.sin(a)*rz))
    faces.append(tuple(range(count)))
    for row in range(len(sections)-1):
        for i in range(count):
            j=(i+1)%count
            faces.append((row*count+i,(row+1)*count+i,(row+1)*count+j,row*count+j))
    faces.append(tuple(reversed([(len(sections)-1)*count+i for i in range(count)])))
    obj=b.mesh(color,vertices,[tuple(reversed(face)) for face in faces])
    if underside is not None:
        from common import rgba
        light=rgba(underside)
        base=rgba(color)
        attr=obj.data.color_attributes['Col']
        for i,value in enumerate(attr.data):
            t=max(0,-math.sin((i%count)*math.tau/count))**3*.85
            value.color=tuple(base[k]*(1-t)+light[k]*t for k in range(4))
    return obj


def _animal_finish(b):
    for obj in b.parts:
        if not obj.name.startswith('Cube'):
            for face in obj.data.polygons:
                face.use_smooth=True
    return b.join(subdivide=0)


def _animal_rig(boar):
    hide, dark = (0x665C50,0x443C34) if boar else (0x9D7951,0x76553B)
    parts=[]
    b=Builder('Body')
    sections = [(.39,.34,.055,.07),(.29,.35,.14,.14),(.12,.37,.19,.17),
                (-.1,.39,.21,.2),(-.25,.39,.18,.21),(-.32,.38,.11,.12)] if boar else [
                (.38,.51,.065,.1),(.28,.5,.145,.16),(.09,.48,.155,.16),
                (-.08,.49,.14,.19),(-.23,.52,.155,.20),(-.3,.53,.085,.12)]
    _animal_loft(b,hide,sections,0x887B68 if boar else 0xC4B398)
    if boar:
        for i in range(16):
            y=-.24+i*.034
            z=.6-abs(y+.1)*.22
            b.mesh(dark,[(-.021,y,z),(.021,y,z),(0,y+.03,z+.065),
                         (-.021,y,z),(.021,y,z),(0,y+.03,z+.065)],[(0,1,2),(5,4,3)])
    parts.append((_animal_finish(b),(0,0,0)))
    neck=(0,-.27,.4 if boar else .54)
    head=(0,-.4,.37) if boar else (0,-.38,.87)
    b=Builder('Neck')
    _animal_bone(b,hide,neck,head,.105 if boar else .066,.085 if boar else .043)
    b.sphere(hide,.09 if boar else .065,neck,seg=14,scale=(1,1,1.1))
    parts.append((_animal_finish(b),neck))
    b=Builder('Head')
    if boar:
        _animal_loft(b,hide,[(-.35,.385,.102,.115),(-.44,.36,.092,.1),
                            (-.55,.29,.059,.061),(-.625,.27,.047,.036)],0x8D7565)
        b.sphere(0x9C7D6B,.049,(0,-.629,.273),seg=14,scale=(1,.2,.74))
        for side in (-1,1):
            b.sphere(0x2F2B27,.008,(side*.02,-.64,.279),seg=8,scale=(1,.45,.8))
            _animal_bone(b,0xC4B998,(side*.062,-.54,.25),(side*.082,-.576,.278),.014,.008)
            _animal_bone(b,0xD6CAB0,(side*.082,-.576,.278),(side*.079,-.585,.306),.008,.0015)
    else:
        _animal_loft(b,hide,[(-.345,.89,.041,.055),(-.42,.89,.055,.069),
                            (-.49,.852,.036,.04),(-.57,.825,.025,.025)],0xC4B398)
        b.sphere(0x39342A,.027,(0,-.576,.826),seg=12,scale=(1,.52,.75))
        for side in (-1,1):
            antler=[(side*.03,-.37,.93),(side*.07,-.34,1.035),
                    (side*.12,-.30,1.13),(side*.16,-.29,1.19)]
            for i in range(len(antler)-1):
                _animal_bone(b,0xB4A589,antler[i],antler[i+1],.015-i*.004,.011-i*.004)
            _animal_bone(b,0xC2B495,antler[1],(side*.055,-.42,1.10),.011,.002)
            _animal_bone(b,0xC2B495,antler[2],(side*.11,-.36,1.20),.007,.0015)
    for side in (-1,1):
        z=.449 if boar else .921
        y=-.376 if boar else -.396
        ear=[(side*.042,y,z),(side*.105,y+.015,z+.055),(side*.077,y-.026,z+.11),
             (side*.036,y-.02,z+.016)]
        b.mesh(hide,ear+ear,[(0,1,2,3),(7,6,5,4)])
        inner=[tuple(Vector(ear[0]).lerp(Vector(p),.8)+Vector((0,-.002,0))) for p in ear]
        b.mesh(0x97715A if boar else 0xBDA78B,inner,[(0,1,2,3)])
        b.sphere(0x24251E,.009 if boar else .008,(side*(.088 if boar else .047),
                    -.452 if boar else -.443,.405 if boar else .895),seg=10,scale=(.48,.9,.78))
    parts.append((_animal_finish(b),head))
    for name,side,front in [('FL',-1,True),('FR',1,True),('BL',-1,False),('BR',1,False)]:
        if boar:
            hip=(side*.14,-.21 if front else .27,.35 if front else .32)
            knee=(side*.145,-.24 if front else .19,.165)
            foot=(side*.15,-.23 if front else .29,.027)
        else:
            hip=(side*.112,-.215 if front else .255,.515)
            knee=(side*.115,-.165 if front else .17,.285)
            foot=(side*.12,-.23 if front else .29,.029)
        b=Builder('Upper'+name)
        _animal_bone(b,hide,hip,knee,.046 if boar else .032,.025 if boar else .019)
        b.sphere(hide,.054 if boar else .042,hip,seg=12,scale=(1,1,1.15))
        parts.append((_animal_finish(b),hip))
        b=Builder('Lower'+name)
        _animal_bone(b,dark,knee,foot,.025 if boar else .019,.017 if boar else .012)
        b.sphere(dark,.026 if boar else .022,knee,seg=10,scale=(1,.85,1))
        for toe in (-1,1):
            b.box(0x36332C,(.024,.047,.035),(foot[0]+toe*.013,foot[1]-.008,.025),bevel=.005)
        parts.append((_animal_finish(b),knee))
    b=Builder('Tail')
    tail=(0,.35,.36 if boar else .56)
    if boar:
        curve=[tail,(.01,.43,.38),(.024,.48,.40),(-.002,.49,.385),(-.005,.475,.375)]
        for a,z in zip(curve,curve[1:]):
            _animal_bone(b,dark,a,z,.008,.005)
    else:
        b.sphere(0xC8BDA4,.043,(0,.398,.558),seg=12,scale=(.7,1.45,.8))
        b.sphere(hide,.03,(0,.397,.573),seg=12,scale=(.8,1.4,.6))
    parts.append((_animal_finish(b),tail))
    return parts


def animal_deer():
    return _animal_rig(False)


def animal_boar():
    return _animal_rig(True)


def _animal_static(name, boar=False, pose='stand'):
    parts=_animal_rig(boar)
    pivots={obj.name.split('.')[0]:Vector(pivot) for obj,pivot in parts}
    about=lambda pivot,angle,axis: Matrix.Translation(pivot) @ Matrix.Rotation(angle,4,axis) @ Matrix.Translation(-pivot)
    if pose == 'graze':
        neck=about(pivots['Neck'],.38 if boar else 1.9,'X')
        head=about(pivots['Head'],.55 if boar else -.12,'X')
        for obj,_ in parts:
            group=obj.name.split('.')[0]
            if group == 'Neck':obj.matrix_world=neck
            if group == 'Head':obj.matrix_world=neck @ head
    elif pose == 'carcass':
        roll=Matrix.Rotation(1.48,4,'Y')
        for obj,pivot in parts:
            group=obj.name.split('.')[0]
            bend=Matrix.Identity(4)
            if group.startswith('Upper') or group.startswith('Lower'):
                leg=group[-2:]
                upper=about(pivots['Upper'+leg],.45 if leg[0]=='F' else -.7,'X')
                bend=upper
                if group.startswith('Lower'):
                    bend=upper @ about(Vector(pivot),.7 if leg[0]=='F' else -.65,'X')
            obj.matrix_world=roll @ bend
    b=Builder(name)
    b.parts=[obj for obj,_ in parts]
    obj=b.join(subdivide=0)
    if pose == 'carcass':
        low=min(v.co.z for v in obj.data.vertices)
        for vertex in obj.data.vertices:vertex.co.z+=.018-low
    return obj


def food_deer():
    return _animal_static('food_deer')


def food_deer_grazing():
    return _animal_static('food_deer_grazing',pose='graze')


def food_deer_carcass():
    return _animal_static('food_deer_carcass',pose='carcass')


def food_boar():
    return _animal_static('food_boar',boar=True)


def food_boar_carcass():
    return _animal_static('food_boar_carcass',boar=True,pose='carcass')


def food_berry():
    b = Builder("food_berry")
    _foliage(b, 0x3E6B2E, 0.42, (0, 0, 0.3), scale=(1.15, 1.05, 0.7), noise=0.35)
    _foliage(b, 0x355927, 0.3, (0.3, 0.2, 0.22), scale=(1, 1, 0.65), noise=0.35)
    for i in range(9):
        a = i * 2.39996  # golden angle scatter
        r = 0.18 + (i % 3) * 0.12
        b.sphere(0xB0303A, 0.045, (math.cos(a) * r, math.sin(a) * r * 0.8, 0.5 + (i % 2) * 0.08), seg=6)
    return b.join(subdivide=0)


def _school(name, deep):
    b=Builder(name); fish=[]
    count=9 if deep else 5
    for i in range(count):
        angle=i*2.39996;radius=(.25+.075*i) if deep else (.14+.078*i)
        center=Vector((math.cos(angle)*radius,math.sin(angle)*radius,.048))
        yaw=.7+angle*.27;scale=(1.05+i%3*.12) if deep else (.85+i%3*.12)
        rotate=Matrix.Rotation(yaw,3,'Z')
        group=f'Fish{i}';before=len(b.parts)
        points=[];segments=12
        rings=[(-.19,.01,.018),(-.145,.042,.047),(-.055,.048,.055),(.045,.038,.044),(.14,.018,.022),(.19,.009,.012)]
        for y,rx,rz in rings:
            for j in range(segments):
                theta=j*math.tau/segments
                points.append(tuple(center+rotate@Vector((math.cos(theta)*rx,y,math.sin(theta)*rz))*scale))
        faces=[tuple(reversed(range(segments)))]
        for row in range(len(rings)-1):
            for j in range(segments):faces.append((row*segments+j,row*segments+(j+1)%segments,(row+1)*segments+(j+1)%segments,(row+1)*segments+j))
        faces.append(tuple((len(rings)-1)*segments+j for j in range(segments)))
        obj=b.mesh(0xAAB4A7,points,faces)
        for face in obj.data.polygons:face.use_smooth=True
        colors=obj.data.color_attributes['Col'].data
        for vertex in obj.data.vertices:
            local=rotate.transposed()@(vertex.co-center)/scale
            color=0x3D5859 if local.z>.018 else 0xBAC1B1 if local.z>-.012 else 0xCFCEC0
            colors[vertex.index].color=rgba(color)
        def fin(color, vertices):
            verts=[tuple(center+rotate@Vector(v)*scale) for v in vertices]
            n=len(verts);b.mesh(color,verts+verts,[tuple(range(n)),tuple(reversed(range(n,n*2)))])
        fin(0x637C76,[(0,-.025,.046),(0,.04,.085),(0,.105,.065),(0,.095,.029)])
        fin(0x667E77,[(0,.165,0),(0,.245,.072),(0,.224,.014),(0,.245,-.06),(0,.169,-.01)])
        for side in (-1,1):
            fin(0x839890,[(side*.036,-.072,.0),(side*.11,-.008,-.012),(side*.024,.008,-.025)])
            b.sphere(0x232F2D,.0065*scale,center+rotate@Vector((side*.03,-.135,.018))*scale,seg=8)
        for obj in b.parts[before:]:
            obj.vertex_groups.new(name=group).add(list(range(len(obj.data.vertices))),1,'REPLACE')
        fish.append((group,center,rotate,scale))
        for side in (-1,1):
            path=[center+rotate@Vector((side*(.03+.07*t),.10+.28*t,.001-center.z)) for t in (0,.33,.66,1)]
            for j in range(3):
                a,z=path[j],path[j+1];delta=z-a
                obj=b.cyl(0x7E9C96,.006-j*.001,delta.length,(a+z)*.5,seg=5,bevel=0)
                obj.rotation_euler=delta.to_track_quat('Z','Y').to_euler()
    obj=b.join(subdivide=0);obj.shape_key_add(name='Basis')
    tagged={g.index:g.name for g in obj.vertex_groups};data={name:(center,rot,scale) for name,center,rot,scale in fish}
    for name,side in (('Left',-1),('Right',1)):
        key=obj.shape_key_add(name=name)
        for vertex in obj.data.vertices:
            for group in vertex.groups:
                center,rotation,scale=data[tagged[group.group]]
                local=rotation.transposed()@(vertex.co-center)/scale
                bend=max(0,(local.y+.05)/.3)
                local.x+=side*.045*bend*bend
                key.data[vertex.index].co=center+rotation@local*scale
    return obj


def fish_school():
    return _school('fish_school',False)


# ── cosmetic terrain decorations (vegetation.rs prop_meshes order) ──────────


def prop_shrub():
    b = Builder("prop_shrub")
    _foliage(b, 0x6E7D3A, 0.3, (0, 0, 0.2), scale=(1, 1, 0.8), noise=0.4)
    _foliage(b, 0x5C6A30, 0.19, (0.24, 0.1, 0.12), scale=(1, 1, 0.85), noise=0.4)
    _foliage(b, 0x5C6A30, 0.14, (-0.2, -0.12, 0.1), scale=(1, 1, 0.8), noise=0.4)
    return b.join(subdivide=0)


def _plant_curve(start, end, bend, steps=4):
    a, z, bow = Vector(start), Vector(end), Vector(bend)
    return [a.lerp(z, i/steps)+bow*(4*i/steps*(1-i/steps)) for i in range(steps+1)]


def _plant_leaf(groups, color, path, width, folded=True):
    tangent = path[-1]-path[0]
    across = Vector((-tangent.y,tangent.x,0)).normalized()
    if across.length_squared == 0:
        across = Vector((1,0,0))
    normal = tangent.cross(across).normalized()
    edges = []
    for i, point in enumerate(path):
        t = i/(len(path)-1)
        half = width*(.18+.82*math.sin(math.pi*t)**.7)*(1-t*.99)
        edges.append((point-across*half, point+normal*half*.18, point+across*half))
    for i in range(len(edges)-1):
        shade = _shade(color,.88+i/(len(edges)-1)*.15)
        pairs = [(0,1),(1,2)] if folded else [(0,2)]
        for lo,hi in pairs:
            face = [edges[i][lo],edges[i+1][lo],edges[i+1][hi],edges[i][hi]]
            _face(groups,shade,face)
            _face(groups,_shade(shade,.92),list(reversed(face)))


def _plant_stem(groups, color, path, radius, sides=5, tip_scale=.55):
    rings = []
    for i, point in enumerate(path):
        tangent = path[min(i+1,len(path)-1)]-path[max(0,i-1)]
        tangent.normalize()
        axis = tangent.cross(Vector((0,1,0))).normalized()
        if axis.length_squared == 0:
            axis = Vector((1,0,0))
        other = tangent.cross(axis).normalized()
        r = radius*(1-(1-tip_scale)*i/(len(path)-1))
        rings.append([point+r*(axis*math.cos(j*math.tau/sides)+other*math.sin(j*math.tau/sides))
                      for j in range(sides)])
    _face(groups,color,list(reversed(rings[0])))
    for i in range(len(rings)-1):
        for j in range(sides):
            k = (j+1)%sides
            _face(groups,color,[rings[i][j],rings[i][k],rings[i+1][k],rings[i+1][j]])
    _face(groups,color,rings[-1])


def _plant_finish(b, groups):
    for color,(vertices,faces) in groups.items():
        b.mesh(color,vertices,faces)
    return b.join(subdivide=0)


def prop_dune_grass():
    b, groups, rng = Builder('prop_dune_grass'), {}, random.Random(119)
    for i in range(25):
        angle = i*2.399
        start = (math.cos(angle)*.045,math.sin(angle)*.045,.006)
        end = (math.cos(angle)*rng.uniform(.07,.18)+.025,
               math.sin(angle)*rng.uniform(.07,.18),rng.uniform(.36,.61))
        path = _plant_curve(start,end,(.018,0,.06),steps=3)
        _plant_leaf(groups,0xA79B6C if i%3 else 0x8B9161,path,.014 if i%2 else .019)
    return _plant_finish(b,groups)


def prop_rock():
    b = Builder("prop_rock")
    rng = random.Random(7)
    b.rock(0x8C8880, 0.24, (0, 0, 0.06), rng, squash=0.5, dark=0x4E4B45)
    b.rock(0x807C74, 0.11, (0.24, 0.13, 0.03), rng, squash=0.55, dark=0x4E4B45)
    return b.join(subdivide=0)


def prop_boulder():
    b = Builder("prop_boulder")
    rng = random.Random(19)
    b.rock(0x9A968C, 0.42, (0, 0, 0.16), rng, squash=0.62, dark=0x55514A)
    b.rock(0x8C887F, 0.2, (0.4, 0.1, 0.06), rng, squash=0.5, dark=0x55514A)
    b.rock(0x9A968C, 0.1, (-0.32, -0.22, 0.03), rng, squash=0.6, dark=0x55514A)
    return b.join(subdivide=0)


def prop_reeds():
    b, groups, rng = Builder('prop_reeds'), {}, random.Random(127)
    for i in range(6):
        h = rng.uniform(.77,1.1)
        x,y = (i-2.5)*.065,(i%2)*.045
        path = _plant_curve((x,y,0),(x+.026,y+.012,h),(.015,-.008,0),steps=5)
        _plant_stem(groups,0x78855B,path,.009)
        for j in range(1,4):
            base = path[j]
            sign = -1 if (i+j)%2 else 1
            end = base+Vector((sign*.07,.12*sign,.05))
            _plant_leaf(groups,0x5E7851,_plant_curve(base,end,(0,0,.07),steps=5),.013)
            b.cyl(0x98A276,.01,.011,tuple(base),seg=6,bevel=0)
        b.sphere(0x71604A,.017,tuple(path[-1]+Vector((0,0,.035))),seg=8,scale=(1,1,4.3))
    return _plant_finish(b,groups)


def prop_palm():
    b, groups, rng = Builder('prop_palm'), {}, random.Random(131)
    trunk = _plant_curve((0,0,0),(.035,.014,1.56),(.035,0,0),steps=12)
    _plant_stem(groups,0x80634A,trunk,.073,sides=8)
    for i, point in enumerate(trunk[1:-1]):
        b.torus(0x947659,.066-i*.002,.006,tuple(point),seg=8)
    crown = trunk[-1]
    for i in range(8):
        a = i*math.tau/8+rng.uniform(-.15,.15)
        forward = Vector((math.cos(a),math.sin(a),0))
        side = Vector((-forward.y,forward.x,0))
        end = crown+forward*rng.uniform(.67,.79)+Vector((0,0,-rng.uniform(.17,.3)))
        spine = _plant_curve(crown,end,(0,0,.17),steps=9)
        _plant_stem(groups,0x788157,spine,.008,sides=4)
        for j in range(1,8):
            t = j/9
            reach = .2*math.sin(t*math.pi)**.65
            for sign in (-1,1):
                start = spine[j]
                tip = start+side*(sign*reach)+forward*.07+Vector((0,0,-.065))
                _plant_leaf(groups,0x506B46 if i%2 else 0x637B50,
                            _plant_curve(start,tip,(0,0,.025),steps=4),.038,folded=False)
    return _plant_finish(b,groups)


def prop_pine():
    b, groups, rng = Builder('prop_pine'), {}, random.Random(137)
    _plant_stem(groups,TRUNK_DARK,_plant_curve((0,0,0),(.012,0,1.48),(.018,0,0),steps=6),
                .052,sides=7,tip_scale=.12)
    for tier in range(4):
        z, reach = .43+tier*.25,.33-tier*.062
        for arm in range(4):
            a = arm*math.tau/4+tier*.9
            forward = Vector((math.cos(a),math.sin(a),0))
            side = Vector((-forward.y,forward.x,0))
            path = _plant_curve((0,0,z),forward*reach+Vector((0,0,z+.045)),(0,0,-.026),steps=3)
            _plant_stem(groups,TRUNK_DARK,path,.012,sides=4)
            for twig in range(1,4):
                for sign in (-1,1):
                    tip = path[twig]+side*(sign*.065*(1-twig*.14))+Vector((0,0,.023))
                    _plant_stem(groups,0x647258,[path[twig],tip],.004,sides=3)
                    for needle in range(16):
                        start = path[twig].lerp(tip,needle/16)
                        a = needle*2.399
                        direction = Vector((math.cos(a),math.sin(a),.2+rng.random()*.5))
                        end = start+direction*rng.uniform(.035,.068)
                        across = direction.cross(Vector((0,0,1))).normalized()*.0035
                        face = [start-across,start+across,end]
                        color = 0x405E49 if (twig+needle)%2 else 0x597651
                        _face(groups,color,face)
                        _face(groups,_shade(color,.9),list(reversed(face)))
    for row in range(3):
        for i in range(16):
            a=i*2.399+row
            start=Vector((.012,0,1.28+row*.057+i*.002))
            end=start+Vector((math.cos(a)*(.055-row*.01),math.sin(a)*(.055-row*.01),.055))
            across=Vector((-math.sin(a)*.0035,math.cos(a)*.0035,0))
            face=[start-across,start+across,end]
            _face(groups,0x597651,face)
            _face(groups,0x405E49,list(reversed(face)))
    return _plant_finish(b,groups)


def prop_flowers():
    b = Builder("prop_flowers")
    heads = (0xE8E2D2, 0xC24A3A, 0xD9A83A, 0xE8E2D2, 0xB46AC0)
    for i, (dx, dy) in enumerate(((0, 0), (0.16, 0.08), (-0.14, 0.12), (0.05, -0.16), (-0.1, -0.1))):
        h = 0.16 + (i % 3) * 0.05
        b.cyl(0x5D7A3A, 0.01, h, (dx, dy, h / 2), seg=4, bevel=0.0)
        b.sphere(heads[i % 5], 0.035, (dx, dy, h + 0.02), seg=6)
    return b.join(subdivide=0)


def prop_acacia():
    b = Builder("prop_acacia")
    b.cyl(0x6B5334, 0.12, 1.0, (0, 0, 0.5), seg=6, r_top=0.05, bevel=0.0)
    b.cyl(0x6B5334, 0.06, 0.55, (0.18, 0.02, 0.95), seg=4, r_top=0.035, rot=(0, 0.55, 0), bevel=0.0)
    b.cyl(0x6B5334, 0.06, 0.55, (-0.18, -0.06, 0.93), seg=4, r_top=0.035, rot=(0, -0.55, 0), bevel=0.0)
    b.cyl(0x6B5334, 0.05, 0.45, (0.02, 0.2, 0.98), seg=4, r_top=0.03, rot=(-0.5, 0, 0), bevel=0.0)
    for dx, dy, r, z, sq, c in (
        (0.0, 0.0, 0.5, 1.34, 0.3, 0x6D7A3C),
        (0.38, -0.14, 0.36, 1.22, 0.28, 0x51602C),
        (-0.34, 0.16, 0.33, 1.24, 0.3, 0x51602C),
        (0.1, 0.36, 0.28, 1.3, 0.26, 0x7D8A48),
        (-0.12, -0.34, 0.26, 1.28, 0.28, 0x7D8A48),
    ):
        _foliage(b, c, r, (dx, dy, z), scale=(1, 1, sq), noise=0.3)
    return b.join(subdivide=0)


def prop_olive():
    b = Builder("prop_olive")
    b.cyl(TRUNK, 0.085, 0.34, (0.04, 0, 0.17), seg=5, r_top=0.045, rot=(0, 0.22, 0), bevel=0.0)
    b.cyl(TRUNK_DARK, 0.06, 0.26, (-0.08, -0.03, 0.14), seg=5, r_top=0.035, rot=(0, -0.3, 0), bevel=0.0)
    _foliage(b, 0x6A7B46, 0.28, (0.02, 0, 0.5), scale=(1, 1, 0.68), noise=0.35)
    _foliage(b, 0x55663A, 0.19, (0.21, -0.09, 0.42), scale=(1, 1, 0.62), noise=0.35)
    _foliage(b, 0x77875A, 0.16, (-0.16, 0.1, 0.46), scale=(1, 1, 0.66), noise=0.35)
    return b.join(subdivide=0)


def prop_tussock():
    b, groups, rng = Builder('prop_tussock'), {}, random.Random(139)
    for i in range(30):
        a = i*2.399
        start = (math.cos(a)*.048,math.sin(a)*.048,.004)
        end = (math.cos(a)*rng.uniform(.13,.23),math.sin(a)*rng.uniform(.13,.23),rng.uniform(.25,.48))
        path = _plant_curve(start,end,(.025,.01,.1),steps=3)
        _plant_leaf(groups,0x68774D if i%4 else 0x9C9566,path,rng.uniform(.014,.021))
    return _plant_finish(b,groups)


def prop_fern():
    b, groups, rng = Builder('prop_fern'), {}, random.Random(149)
    for i in range(7):
        a = i*2.399
        forward = Vector((math.cos(a),math.sin(a),0))
        side = Vector((-forward.y,forward.x,0))
        end = forward*rng.uniform(.24,.31)+Vector((0,0,.12+rng.random()*.07))
        spine = _plant_curve((0,0,.025),end,(0,0,.16),steps=8)
        _plant_stem(groups,0x687A44,spine,.004,sides=3)
        for j in range(1,8):
            size = .092*math.sin(j/8*math.pi)**.7
            for sign in (-1,1):
                start = spine[j]
                tip = start+side*(sign*size)+forward*.03+Vector((0,0,.008))
                _plant_leaf(groups,0x466B43 if i%2 else 0x597C4B,
                            _plant_curve(start,tip,(0,0,.012),steps=4),size*.38,folded=False)
    return _plant_finish(b,groups)


def prop_deadfall():
    b = Builder("prop_deadfall")
    b.cyl(0x5A4530, 0.085, 0.95, (0, 0, 0.15), seg=7, r_top=0.055,
          rot=(math.pi / 2 - 0.18, 0, 0), bevel=0.0)
    b.cyl(0x45341F, 0.15, 0.22, (0.03, -0.44, 0.11), seg=6, r_top=0.11, bevel=0.0)
    b.cyl(0x45341F, 0.032, 0.26, (0.09, 0.12, 0.2), seg=4, r_top=0.02, rot=(0.9, -0.8, 0), bevel=0.0)
    b.blob(0x4C6B31, 0.09, (-0.02, -0.12, 0.2), scale=(1, 1, 0.3), noise=0.35)
    b.blob(0x4C6B31, 0.07, (0.03, 0.2, 0.16), scale=(1, 1, 0.32), noise=0.35)
    return b.join(subdivide=0)


def prop_sapling():
    b = Builder("prop_sapling")
    b.cyl(TRUNK, 0.045, 0.6, (0, 0, 0.3), seg=5, r_top=0.025, bevel=0.0)
    _foliage(b, 0x53853A, 0.19, (0, 0, 0.68), noise=0.35)
    _foliage(b, 0x426C2E, 0.12, (0.15, -0.07, 0.5), noise=0.35)
    _foliage(b, 0x426C2E, 0.1, (-0.13, 0.08, 0.55), noise=0.35)
    return b.join(subdivide=0)


def prop_pebbles():
    b = Builder("prop_pebbles")
    rng = random.Random(41)
    for i, (x, y, r) in enumerate((
        (0.0, 0.0, 0.13), (0.26, -0.12, 0.09), (-0.2, -0.2, 0.08), (0.14, 0.24, 0.07),
        (-0.28, 0.14, 0.06), (0.34, 0.05, 0.05), (-0.06, -0.32, 0.05),
    )):
        c = (0x8B8880, 0x7A7770, 0x969289, 0x6F6C66)[i % 4]
        b.rock(c, r, (x, y, r * 0.28), rng, squash=0.4, dark=0x4E4B45)
    return b.join(subdivide=0)

# ── peasant hand tools (parented onto the right hand, swapped per task) ─────
# Origin = grip point; haft runs up local +Z, business end faces -Y (game +Z,
# the unit's facing) so the swing arc reads correctly.

WOOD_HAFT = 0x6B4A2B
TOOL_STEEL = 0xB8BDC4


def tool_axe():
    b = Builder("tool_axe")
    b.cyl(WOOD_HAFT, 0.014, 0.3, (0, 0, 0.1), seg=5, bevel=0.0)
    b.box(TOOL_STEEL, (0.018, 0.07, 0.06), (0, -0.045, 0.22), bevel=0.004)
    b.box(TOOL_STEEL, (0.02, 0.025, 0.07), (0, -0.085, 0.22), bevel=0.004)
    return b.join(subdivide=0)


def tool_pick():
    b = Builder("tool_pick")
    b.cyl(WOOD_HAFT, 0.015, 0.32, (0, 0, 0.11), seg=5, bevel=0.0)
    # curved double-point head: two tapered spikes
    for sy in (-1, 1):
        b.cone(TOOL_STEEL, 0.022, 0.14, (0, sy * 0.08, 0.245 - abs(sy) * 0.0), seg=5, rot=(sy * 1.35, 0, 0))
    b.box(TOOL_STEEL, (0.024, 0.05, 0.035), (0, 0, 0.245), bevel=0.004)
    return b.join(subdivide=0)


def tool_sickle():
    b = Builder("tool_sickle")
    b.cyl(WOOD_HAFT, 0.013, 0.12, (0, 0, 0.04), seg=5, bevel=0.0)
    # crescent blade: short angled segments sweeping forward
    ang = 0.0
    x, y, z = 0.0, -0.02, 0.11
    for i in range(4):
        seg_l = 0.055
        ang += 0.55
        ny, nz = y - math.cos(ang) * seg_l, z + math.sin(ang) * seg_l * 0.4
        b.box(TOOL_STEEL, (0.012, seg_l * 1.2, 0.018), (x, (y + ny) / 2, (z + nz) / 2), rot=(ang * 0.5, 0, 0), bevel=0.0)
        y, z = ny, nz
    return b.join(subdivide=0)


# ── ruin landmarks (rare explorable set-pieces; render-only) ─────────────────

RUIN_STONE = 0xB9B2A4
RUIN_STONE_DK = 0x6E685C


def ruin_columns():
    """Broken colonnade: column stumps of varied height on a cracked plinth."""
    b = Builder("ruin_columns")
    rng = random.Random(61)
    b.box(RUIN_STONE_DK, (2.4, 1.5, 0.18), (0, 0, 0.09), bevel=0.03)
    b.box(RUIN_STONE, (2.1, 1.2, 0.14), (0, 0, 0.25), bevel=0.02)
    for i, sx in enumerate((-0.85, -0.28, 0.28, 0.85)):
        for sy in (-0.42, 0.42):
            h = (0.5, 1.3, 0.9, 0.35)[(i + (sy > 0)) % 4] + rng.random() * 0.2
            b.cyl(RUIN_STONE, 0.12, h, (sx, sy, 0.32 + h / 2), seg=8, bevel=0.0)
            b.cyl(RUIN_STONE_DK, 0.15, 0.07, (sx, sy, 0.36), seg=8, bevel=0.0)
            if h > 1.0:
                b.cyl(RUIN_STONE_DK, 0.15, 0.08, (sx, sy, 0.32 + h), seg=8, bevel=0.0)
    # one surviving architrave span + a fallen drum
    b.box(RUIN_STONE, (0.75, 0.2, 0.16), (-0.56, -0.42, 1.75), bevel=0.02)
    b.cyl(RUIN_STONE, 0.12, 0.6, (0.5, 0.05, 0.4), seg=8, rot=(0.3, math.pi / 2, 0), bevel=0.0)
    for i in range(5):
        a = rng.random() * 6.2832
        d = 0.9 + rng.random() * 0.6
        b.rock(RUIN_STONE, 0.07 + rng.random() * 0.05, (math.cos(a) * d, math.sin(a) * d, 0.03), rng, squash=0.6, dark=RUIN_STONE_DK)
    return b.join(subdivide=0)


def ruin_arch():
    """Lone standing arch with a collapsed wall stub — desert-monument read."""
    b = Builder("ruin_arch")
    rng = random.Random(67)
    for sx in (-0.5, 0.5):
        b.box(RUIN_STONE, (0.3, 0.28, 1.5), (sx, 0, 0.75), bevel=0.02)
    b.box(RUIN_STONE, (1.4, 0.3, 0.3), (0, 0, 1.62), bevel=0.02)
    b.box(0x2A2620, (0.72, 0.1, 0.95), (0, 0, 0.62), bevel=0.0)
    # collapsed wall running off one side
    b.box(RUIN_STONE, (0.9, 0.24, 0.5), (1.1, 0.02, 0.25), rot=(0, 0, 0.15), bevel=0.02)
    b.box(RUIN_STONE_DK, (0.5, 0.22, 0.3), (1.7, 0.08, 0.15), rot=(0, 0, 0.4), bevel=0.02)
    for i in range(6):
        a = rng.random() * 6.2832
        d = 0.7 + rng.random() * 0.9
        b.rock(RUIN_STONE, 0.06 + rng.random() * 0.06, (math.cos(a) * d, math.sin(a) * d, 0.03), rng, squash=0.6, dark=RUIN_STONE_DK)
    return b.join(subdivide=0)


def ruin_circle():
    """Ancient stone circle half-sunk in the ground."""
    b = Builder("ruin_circle")
    rng = random.Random(71)
    for i in range(7):
        a = i / 7 * 6.2832
        h = 0.5 + rng.random() * 0.5
        lean = (rng.random() - 0.5) * 0.35
        b.box(0x8E887C, (0.22, 0.34, h), (math.cos(a) * 0.95, math.sin(a) * 0.95, h * 0.4), rot=(lean, 0, a), bevel=0.02)
    b.cyl(RUIN_STONE_DK, 0.42, 0.12, (0, 0, 0.06), seg=10, bevel=0.0)
    for i in range(4):
        a = rng.random() * 6.2832
        b.rock(0x8E887C, 0.07, (math.cos(a) * 1.4, math.sin(a) * 1.4, 0.03), rng, squash=0.6, dark=RUIN_STONE_DK)
    return b.join(subdivide=0)


def fish_shoal():
    return _school('fish_shoal',True)


def _crop(name, stage):
    b = Builder(name)
    rng = random.Random(73)
    heights = (.04,.17,.39,.47,.07)
    colors = (0xA19063,0x587447,0x667A40,0xBEA15C,0xA79360)
    for row in range(5):
        for col in range(12):
            x,y = -.78+col*.14+rng.uniform(-.025,.025), -.632+row*.316
            h = heights[stage]*(.8+rng.random()*.3)
            lean = .3 if stage == 4 else rng.uniform(-.07,.07)
            b.beam(colors[stage],(x,y,.062),(x+lean,y,h+.062),.009)
            if stage in (1,2,3):
                verts=[(x,y,.07+h*.35),(x-.075,y+.02,.07+h*.8),(x+.02,y,.07+h*.5),
                       (x,y,.07+h*.6),(x+.09,y-.02,.07+h),(x-.01,y,.07+h*.75)]
                b.mesh(colors[stage],verts+verts,[(0,1,2),(3,4,5),(8,7,6),(11,10,9)])
            if stage == 3:
                for side in (-1,1):
                    for grain in range(3):
                        b.sphere(0xCEB572,.015,(x+lean+side*.012,y,h+.04+grain*.022),seg=6,scale=(1,1,1.5))
    return b.join(subdivide=0)


def gull_body():
    b = Builder('gull_body')
    b.sphere(0xD4D7CF,.1,(0,0,0),seg=14,scale=(.62,1.22,.36))
    b.sphere(0xCDD2CA,.035,(0,-.106,.011),seg=12,scale=(.9,.8,1.1))
    b.sphere(0xE0E0D5,.032,(0,-.141,.027),seg=12,scale=(.92,1,.9))
    for side in (-1,1):
        b.sphere(0x303B38,.004,(side*.026,-.153,.034),seg=6,scale=(.6,1,1))
    b.mesh(0xAD955C,[(-.009,-.167,.034),(.009,-.167,.034),(0,-.213,.024),
        (-.008,-.168,.019),(.008,-.168,.019)],
        [(0,2,1),(0,3,2),(1,2,4),(3,4,2),(0,1,4,3)])
    for i in range(5):
        x = (i-2)*.014
        length = .17+.018*(1-abs(i-2)/2)
        b.mesh(0xBEC6BE,[(x-.01,.084,.004),(x+.01,.084,.004),
            (x+.015,length,-.006),(x-.013,length,-.006)],[(0,1,2,3),(3,2,1,0)])
    for side in (-1,1):
        b.beam(0x8C846A,(side*.018,.055,-.026),(side*.022,.105,-.028),.006)
    obj = b.join(subdivide=0)
    for face in obj.data.polygons:
        if len(face.vertices) == 4:
            face.use_smooth = True
    return obj


def _gull_wing(side):
    b = Builder('gull_wing_left' if side < 0 else 'gull_wing_right')
    groups = {}
    profiles = [(.05,-.044,.053,.021),(.16,-.067,.085,.029),
                (.29,-.044,.144,.022),(.415,.033,.186,.009),(.515,.14,.156,-.004)]
    top, bottom = [], []
    for x, leading, trailing, z in profiles:
        row = [Vector((side*x,leading,z)),Vector((side*x,(leading+trailing)/2,z+.006)),
               Vector((side*x,trailing,z-.002))]
        top.append(row)
        bottom.append([p-Vector((0,0,.006)) for p in row])
    for i in range(len(top)-1):
        for j in range(2):
            face = [top[i][j],top[i+1][j],top[i+1][j+1],top[i][j+1]]
            below = [bottom[i][j+1],bottom[i+1][j+1],bottom[i+1][j],bottom[i][j]]
            if side < 0:
                face.reverse()
                below.reverse()
            _face(groups,0x424D4D if i == 3 else 0xADB8B2,face)
            _face(groups,0x5A6563 if i == 3 else 0xC7CDC4,below)
    for i in range(6):
        start = Vector((side*(.255+i*.027),.115+i*.008,.01))
        end = Vector((side*(.31+i*.031),.178+i*.009,-.003))
        _plant_leaf(groups,0x454F4D,_plant_curve(start,end,(0,0,.003),steps=2),.017,folded=False)
    return _plant_finish(b,groups)


def gull_wing_left():
    return _gull_wing(-1)


def gull_wing_right():
    return _gull_wing(1)


BUILDERS = {
    "animal_deer": animal_deer,
    "animal_boar": animal_boar,
    "gull_body": gull_body,
    "gull_wing_left": gull_wing_left,
    "gull_wing_right": gull_wing_right,
    "fish_shoal": fish_shoal,
    "tool_axe": tool_axe,
    "tool_pick": tool_pick,
    "tool_sickle": tool_sickle,
    "ruin_columns": ruin_columns,
    "ruin_arch": ruin_arch,
    "ruin_circle": ruin_circle,
    "prop_shrub": prop_shrub,
    "prop_dune_grass": prop_dune_grass,
    "prop_rock": prop_rock,
    "prop_boulder": prop_boulder,
    "prop_reeds": prop_reeds,
    "prop_palm": prop_palm,
    "prop_pine": prop_pine,
    "prop_flowers": prop_flowers,
    "prop_acacia": prop_acacia,
    "prop_olive": prop_olive,
    "prop_tussock": prop_tussock,
    "prop_fern": prop_fern,
    "prop_deadfall": prop_deadfall,
    "prop_sapling": prop_sapling,
    "prop_pebbles": prop_pebbles,
    "tree_broadleaf": tree_broadleaf,
    "tree_conifer": tree_conifer,
    "tree_broadleaf_tall": tree_broadleaf_tall,
    "tree_olive": tree_olive,
    "tree_palm": tree_palm,
    "stone_a": stone_a,
    "stone_b": stone_b,
    "stone_c": stone_c,
    "gold_a": gold_a,
    "gold_b": gold_b,
    "food_deer": food_deer,
    "food_boar": food_boar,
    "food_berry": food_berry,
    "food_deer_grazing": food_deer_grazing,
    "food_deer_carcass": food_deer_carcass,
    "food_boar_carcass": food_boar_carcass,
    "fish_school": fish_school,
}

for _stage, _name in enumerate(("crop_stubble", "crop_shoots", "crop_green", "crop_ripe", "crop_lodged")):
    BUILDERS[_name] = lambda name=_name, stage=_stage: _crop(name, stage)
