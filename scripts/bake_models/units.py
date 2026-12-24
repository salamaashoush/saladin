"""Unit rig builders, one per (kind, faction). Each unit = named part objects
(Body/LegL/LegR/ArmL/ArmR/WheelFL..) matching the client's RigGroup contract:
verts pivot-relative, glb node translation = joint pivot. Pure-white verts =
team-tintable (the client's bake_team recolors exact white). Units face -Y
(game +Z). The sim unit_def supplies scale h/r; articulated proportions and
part bounds belong to rendering.

Faction kits: Ayyubid = turbans, spiked helms, round shields, robes;
Crusader = nasal/kettle/great helms, kite shields, surcoats. Siege engines
are shared (no faction suffix).
"""

import math

from mathutils import Matrix, Vector

from common import Builder, rgba, launch_points
from props import _animal_loft, _animal_bone

AY = "ayyubid"
CR = "crusader"

TINT = 0xFFFFFF  # team color slot — must stay EXACTLY white
SKIN = 0xD9A878
METAL = 0x9AA0A6
STEEL = 0xC4C9CF
IRON = 0x4A4D52
WOOD = 0x6B4A2B
WOOD_DARK = 0x4A3522
LEATHER = 0x7A5230
ROPE = 0xB9A06A
GOLD = 0xD6B24A
WHITE_CLOTH = 0xF2EFE6
HIDE_BAY = 0x6A4A2A
HIDE_DARK = 0x33251A
STONE = 0x7A7A7A


def _helmet(b, style, hz, r, s=1.0):
    """Headgear vocabulary shared by foot + mounted riders."""
    if style == "turban":
        b.sphere(WHITE_CLOTH, r * 0.38 * s, (0, 0, hz + r * 0.12 * s), seg=8, scale=(1.0, 1.0, 0.72))
        b.box(TINT, (r * 0.78 * s, r * 0.78 * s, r * 0.1 * s), (0, 0, hz + r * 0.06 * s), bevel=0.0)
    elif style == "spike":
        b.cone(METAL, r * 0.36 * s, r * 0.62 * s, (0, 0, hz + r * 0.34 * s), seg=8)
        b.cyl(GOLD, r * 0.37 * s, 0.018, (0, 0, hz + r * 0.1 * s), seg=8, bevel=0.0)
    elif style == "conical":
        b.cone(METAL, r * 0.36 * s, r * 0.55 * s, (0, 0, hz + r * 0.32 * s), seg=8)
        b.box(METAL, (0.02, 0.02, r * 0.34 * s), (0, -r * 0.32 * s, hz - 0.01), bevel=0.0)
    elif style == "kettle":
        b.cyl(METAL, r * 0.48 * s, 0.02, (0, 0, hz + r * 0.1 * s), seg=9, bevel=0.0)
        b.sphere(METAL, r * 0.3 * s, (0, 0, hz + r * 0.16 * s), seg=8, hemi=True)
    elif style == "great":
        b.cyl(STEEL, r * 0.32 * s, r * 0.56 * s, (0, 0, hz + r * 0.06 * s), seg=8, bevel=0.0)
        b.box(IRON, (r * 0.55 * s, 0.012, 0.02), (0, -r * 0.3 * s, hz), bevel=0.0)
    elif style == "hat":
        b.cone(0xC9A64A, r * 0.5 * s, r * 0.28 * s, (0, 0, hz + r * 0.3 * s), seg=8)
    elif style == "hood":
        b.sphere(TINT, r * 0.37 * s, (0, 0, hz + r * 0.06 * s), seg=8, scale=(1.0, 1.05, 0.95))


def _round_shield(b, hand, r, boss=METAL, face=LEATHER):
    b.cyl(face, r * 0.55, 0.035, (hand[0] - 0.03, hand[1], hand[2] + 0.08), seg=10, rot=(0, math.pi / 2, 0), bevel=0.0)
    b.sphere(boss, r * 0.12, (hand[0] - 0.06, hand[1], hand[2] + 0.08), seg=6)


def _kite_shield(b, hand, r, h):
    b.box(TINT, (0.04, r * 0.8, h * 0.36), (hand[0] - 0.05, hand[1], hand[2] - 0.02), rot=(0.08, 0, 0), bevel=0.02)
    b.cone(TINT, r * 0.4, h * 0.14, (hand[0] - 0.05, hand[1], hand[2] - h * 0.25), seg=4, rot=(math.pi, 0, 0))


def _bow(b, hand, R, x_off=-0.02):
    n = 7
    for i in range(n):
        a0 = -1.1 + 2.2 * i / n
        a1 = -1.1 + 2.2 * (i + 1) / n
        z0, y0 = math.cos(a0) * R, math.sin(a0) * R
        z1, y1 = math.cos(a1) * R, math.sin(a1) * R
        b.cyl(
            WOOD_DARK,
            0.012,
            math.dist((y0, z0), (y1, z1)) * 1.15,
            (hand[0] + x_off, hand[1] + (y0 + y1) / 2, hand[2] + (z0 + z1) / 2),
            seg=4,
            rot=(math.atan2(y1 - y0, z1 - z0), 0, 0),
            bevel=0.0,
        )
    b.cyl(ROPE, 0.005, R * 1.78, (hand[0] + x_off, hand[1], hand[2]), seg=3, bevel=0.0)


def _leg(group, h, r, sx, color=LEATHER):
    b = Builder(group)
    hip = h * 0.46
    x = sx * r * 0.32
    b.cyl(color, r * 0.16, hip * 0.82, (x, 0, hip * 0.55), seg=6, r_top=r * 0.13, bevel=0.0)
    b.box(WOOD_DARK, (r * 0.3, r * 0.42, hip * 0.16), (x, -r * 0.06, hip * 0.08), bevel=0.0)
    return b.join(subdivide=0), (x, 0, hip)


def _arm(group, h, r, sx, sleeve):
    b = Builder(group)
    sz = h * 0.92
    x = sx * r * 0.72
    ln = h * 0.34
    b.cyl(sleeve, r * 0.13, ln * 0.55, (x, 0, sz - ln * 0.28), seg=6, r_top=r * 0.11, bevel=0.0)
    b.cyl(SKIN, r * 0.09, ln * 0.45, (x, 0, sz - ln * 0.75), seg=6, bevel=0.0)
    hand = (x, 0, sz - ln)
    return b, hand, (x, 0, sz)


def _torso(b, h, r, tunic, belt=True):
    b.cyl(tunic, r * 0.62, h * 0.34, (0, 0, h * 0.62), seg=8, r_top=r * 0.52, bevel=0.0)
    if belt:
        b.cyl(LEATHER, r * 0.56, h * 0.05, (0, 0, h * 0.47), seg=8, bevel=0.0)
    b.sphere(tunic, r * 0.5, (0, 0, h * 0.8), seg=8, scale=(1.0, 0.9, 0.55))


def _head(b, h, r):
    z = h * 0.88
    b.sphere(SKIN, r * 0.34, (0, 0, z), seg=10)
    return z


# ── infantry ─────────────────────────────────────────────────────────────────


def _worker_loft(b, color, rings, segments=16, folds=0):
    vertices = []
    for z, x, y, rx, ry in rings:
        for i in range(segments):
            a = i*math.tau/segments
            fold = 1 + folds*math.cos(a*6+z*17)
            vertices.append((x+math.cos(a)*rx*fold, y+math.sin(a)*ry*fold, z))
    faces = [tuple(reversed(range(segments)))]
    for row in range(len(rings)-1):
        for i in range(segments):
            nxt = (i+1)%segments
            faces.append((row*segments+i, row*segments+nxt,
                          (row+1)*segments+nxt, (row+1)*segments+i))
    faces.append(tuple((len(rings)-1)*segments+i for i in range(segments)))
    obj = b.mesh(color, vertices, faces)
    for face in obj.data.polygons[1:-1]:
        face.use_smooth = True
    return obj


def _worker_finish(b):
    skin = [rgba(c) for c in (SKIN, 0xBE8868, 0xAF745B)]
    leather = [rgba(c) for c in (LEATHER, 0x594333, 0x44352A, 0x806148, 0x4A392B)]
    for obj in b.parts:
        if obj.name.startswith('Sphere'):
            for face in obj.data.polygons:
                face.use_smooth = True
        color = obj.data.color_attributes['Col'].data[0].color
        same = lambda value: all(abs(color[i]-value[i]) < .00001 for i in range(3))
        surface = 4 if any(same(c) for c in skin) else 5 if any(same(c) for c in leather) else None
        uv = obj.data.uv_layers['Surface']
        if surface is None:
            surface = 3 if uv.data[0].uv.x == 0 else uv.data[0].uv.x
        for loop in uv.data:
            loop.uv = (surface, 0)
    return b.join(subdivide=0)


def peasant(f):
    h, r = .7, .22
    linen = 0xBAAD89 if f == AY else 0xA7ABA0
    light = 0xD8CFB5 if f == AY else 0xC9C8B8
    parts = []
    b = Builder('Body')
    _worker_loft(b, linen, [(.252,0,0,.113,.075), (.282,0,0,.12,.078),
        (.34,0,0,.108,.072), (.395,0,0,.083,.062), (.46,0,0,.094,.067),
        (.535,0,.002,.104,.068), (.584,0,.003,.108,.062), (.614,0,0,.042,.033)],
        segments=20, folds=.07)
    _worker_loft(b, light, [(.252,0,0,.114,.077), (.262,0,0,.116,.078)], segments=20, folds=.07)
    _worker_loft(b, 0x594333, [(.386,0,0,.088,.066), (.402,0,0,.087,.067)], segments=20)
    b.box(GOLD, (.023,.009,.017), (.018,-.068,.395), bevel=.002)
    _worker_loft(b, light, [(.602,0,0,.037,.03), (.618,0,0,.033,.029)], segments=16)
    _worker_loft(b, SKIN, [(.607,0,0,.025,.023), (.643,0,-.002,.023,.022)], segments=12)
    for side in (-1,1):
        b.sphere(linen,.027,(side*.108,0,.584),seg=12,scale=(1,.98,.65))
    apron = 0x806148 if f == CR else 0xA59674
    vertices = []
    for row in range(5):
        z = .39-row*.035
        for col in range(7):
            x = (col-3)*(.018+row*.0018)
            y = -.069-row*.004+math.cos(col*1.6+row*.25)*.004
            vertices.append((x,y,z+(row==4)*math.sin(col*2)*.004))
    faces = [(row*7+col,(row+1)*7+col,(row+1)*7+col+1,row*7+col+1)
             for row in range(4) for col in range(6)]
    b.mesh(apron,vertices,faces)
    b.sphere(LEATHER,.025,(.085,-.025,.37),seg=12,scale=(.75,.66,1.15))
    b.box(0x594333,(.04,.015,.018),(.085,-.035,.389),bevel=.004)
    b.sphere(0xA88A59,.019,(-.078,.049,.376),seg=12,scale=(.8,.8,1.3))
    b.cyl(0x594333,.008,.014,(-.078,.049,.401),seg=8,bevel=0)
    b.sphere(SKIN,.047,(0,-.007,.683),seg=16,scale=(.8,.91,1.13))
    for side in (-1,1):
        b.sphere(0xBE8868,.009,(side*.039,-.002,.682),seg=10,scale=(.65,.8,1.5))
        b.sphere(0xC2B39B,.005,(side*.016,-.045,.696),seg=8,scale=(.9,.35,.4))
        b.sphere(0x44352A,.0028,(side*.016,-.0475,.696),seg=8,scale=(.65,.5,1))
        b.beam(0x4A392B,(side*.006,-.047,.703),(side*.027,-.041,.703),.004)
    b.mesh(0xBE8868,[(-.007,-.045,.7),(.007,-.045,.7),(0,-.06,.68),
        (-.009,-.052,.677),(.009,-.052,.677)],[(0,3,2),(0,2,1),(1,2,4),(3,4,2)])
    beard = 0x4A392B if f == AY else 0x806148
    _worker_loft(b, beard, [(.632,0,-.029,.017,.012),(.646,0,-.032,.031,.019),
        (.665,0,-.033,.03,.013)],segments=14,folds=.08)
    b.sphere(beard,.013,(0,-.052,.665),seg=10,scale=(1.65,.45,.35))
    if f == AY:
        _worker_loft(b, light, [(.711,0,-.002,.043,.043),(.725,0,0,.049,.049),
            (.741,0,.002,.041,.043),(.752,0,.003,.021,.027)],segments=18,folds=.04)
        for z in (.716,.728,.738):
            b.torus(light,.04,.0045,(0,0,z),seg=18,rot=(.10,.1,0))
        b.mesh(light,[(.025,.03,.728),(.047,.025,.718),(.042,.051,.617),(.027,.045,.624)],
            [(0,1,2,3),(3,2,1,0)])
    else:
        _worker_loft(b, 0x807C65, [(.711,0,.006,.04,.043),(.728,0,.009,.044,.045),
            (.742,0,.012,.031,.035),(.747,0,.014,.012,.02)],segments=18,folds=.05)
        b.mesh(light,[(-.029,-.007,.716),(-.034,.034,.707),(-.027,.018,.646),
            (-.018,-.024,.642),(.029,-.007,.716),(.034,.034,.707),(.027,.018,.646),(.018,-.024,.642)],
            [(0,1,2,3),(3,2,1,0),(7,6,5,4),(4,5,6,7)])
    parts.append((_worker_finish(b),(0,0,0)))
    for group, side in [('LegL',-1),('LegR',1)]:
        b = Builder(group)
        x = side*r*.32
        _worker_loft(b, 0x857B63, [(.052,x,0,.025,.028),(.10,x,.006,.034,.031),
            (.176,x,-.005,.032,.03),(.236,x,0,.04,.036),(.329,x,0,.043,.04)],folds=.055)
        _worker_loft(b, 0x594333, [(.008,x,-.021,.034,.059),(.019,x,-.024,.039,.066),
            (.04,x,-.017,.036,.058),(.075,x,.006,.028,.028)],segments=14)
        _worker_loft(b, 0x44352A, [(.005,x,-.023,.036,.06),(.016,x,-.024,.039,.065)],segments=14)
        for z in (.083,.10,.117,.134):
            _worker_loft(b, light, [(z,x,.005,.037,.034),(z+.009,x,.005,.037,.034)],segments=12)
        parts.append((_worker_finish(b),(x,0,h*.46)))
    for group, side in [('ArmR',1),('ArmL',-1)]:
        b = Builder(group)
        x, shoulder = side*r*.62, h*.85
        _worker_loft(b, linen, [(.455,x,-.004,.028,.029),(.484,x,.004,.033,.031),
            (.527,x,.004,.033,.032),(.577,x,0,.032,.031),(.604,x,0,.026,.026),
            (.611,x,0,.01,.013)],folds=.06)
        _worker_loft(b, light, [(.451,x,-.003,.03,.032),(.469,x,-.003,.032,.033)],segments=14,folds=.05)
        _worker_loft(b, TINT, [(.536,x,.004,.036,.035),(.546,x,.004,.036,.035)],segments=16)
        _worker_loft(b, SKIN, [(.342,x,0,.016,.018),(.367,x,.006,.023,.022),
            (.412,x,.008,.026,.024),(.458,x,-.003,.025,.026)],segments=14)
        hand = shoulder-h*.38
        b.sphere(SKIN,.021,(x,0,hand+.005),seg=12,scale=(.75,.76,1.1))
        for finger in range(3):
            b.sphere(0xBE8868,.005,(x+(finger-1)*.008,-.014,hand-.001),seg=8,scale=(.7,.6,1.45))
        b.sphere(SKIN,.008,(x-side*.013,-.001,hand+.011),seg=8,scale=(.75,1,1.3))
        parts.append((_worker_finish(b),(x,0,shoulder)))
    return parts


def _foot_strip(b,color,start,end,width):
    a,z=Vector(start),Vector(end)
    obj=b.box(color,(width,width,(z-a).length),(a+z)*.5,bevel=0)
    obj.rotation_euler=(z-a).to_track_quat('Z','Y').to_euler()
    return obj


def _foot_loft(b, color, h, rings, segments=16, folds=.04):
    return _worker_loft(b, color, [(z*h,x*h,y*h,rx*h,ry*h) for z,x,y,rx,ry in rings], segments, folds)


def _foot_face(b, h, f, beard=True):
    _foot_loft(b, SKIN, h, [(.85,0,0,.032,.029),(.945,0,-.005,.028,.027)],12,0)
    b.sphere(SKIN,h*.059,(0,-h*.009,h*.975),seg=16,scale=(.82,.94,1.12))
    for side in (-1,1):
        b.sphere(0xBE8868,h*.011,(side*h*.047,-h*.002,h*.972),seg=10,scale=(.55,.75,1.35))
        b.sphere(0xD1C4A9,h*.005,(side*h*.019,-h*.058,h*.99),seg=8,scale=(1,.35,.5))
        b.sphere(0x44352A,h*.003,(side*h*.019,-h*.060,h*.99),seg=8,scale=(.65,.55,.8))
        _foot_strip(b,0x4A392B,(side*h*.008,-h*.059,h*.999),(side*h*.03,-h*.051,h*1.001),h*.004)
    b.mesh(0xBE8868,[(x*h,y*h,z*h) for x,y,z in [(-.008,-.056,.995),(.008,-.056,.995),
        (0,-.075,.97),(-.011,-.063,.965),(.011,-.063,.965)]],[(0,3,2),(0,2,1),(1,2,4),(3,4,2)])
    _foot_strip(b,0xAF745B,(-h*.016,-h*.059,h*.951),(h*.016,-h*.059,h*.951),h*.004)
    if beard:
        color=0x4A392B if f==AY else 0x806148
        _foot_loft(b,color,h,[(.91,0,-.034,.025,.014),(.935,0,-.04,.039,.023),
            (.953,0,-.041,.037,.02)],14,.035)
        b.sphere(color,h*.016,(0,-h*.063,h*.955),seg=10,scale=(1.8,.35,.3))


def _foot_cap(b,h,f,style):
    linen=0xD8CFB5 if f==AY else 0xBEB8A4
    if style=='great':
        helm=_foot_loft(b,METAL,h,[(.927,0,0,.065,.078),(.954,0,0,.069,.083),
            (1.024,0,.002,.065,.078),(1.074,0,.003,.054,.063)],12,0)
        for face in helm.data.polygons:face.use_smooth=False
        b.box(IRON,(h*.103,h*.009,h*.009),(0,-h*.082,h*.992),bevel=0)
        b.box(STEEL,(h*.012,h*.013,h*.131),(0,-h*.085,h*.982),bevel=h*.001)
        for side in (-1,1):
            for z in (.943,.959,.975):
                b.sphere(0x302F2B,h*.003,(h*side*.027,-h*.081,h*z),seg=6,scale=(1,.3,1))
    elif style in ('wrap','scholar'):
        _foot_loft(b,linen,h,[(1.013,0,.002,.055,.055),(1.033,0,.005,.062,.061),
            (1.055,0,.007,.05,.052),(1.071,0,.009,.02,.032)],18,.035)
        for z in (1.022,1.037,1.05):
            b.torus(linen,h*.05,h*.005,(0,h*.003,h*z),seg=16,rot=(.08,.12,0))
        b.mesh(linen,[(h*x,h*y,h*z) for x,y,z in [(.029,.037,1.044),(.055,.03,1.033),
            (.053,.048,.875),(.031,.039,.868)]],[(0,1,2,3),(3,2,1,0)])
    elif style=='hood':
        _foot_loft(b,0x776B51,h,[(.88,0,.027,.081,.06),(.94,0,.033,.069,.057),
            (1.008,0,.012,.067,.066),(1.049,0,.017,.048,.047),(1.061,0,.02,.015,.021)],18,.055)
        for side in (-1,1):
            _foot_strip(b,linen,(h*side*.047,-h*.032,h*.942),(h*side*.046,-h*.043,h*1.023),h*.008)
    else:
        _foot_loft(b,IRON,h,[(.922,0,.018,.067,.052),(.974,0,.014,.063,.06),
            (1.02,0,.009,.06,.06)],18,.03)
        _foot_loft(b,METAL,h,[(1.005,0,0,.063,.065),(1.026,0,.002,.063,.065),
            (1.058,0,.004,.048,.05),(1.084,0,.006,.027,.03),
            (1.104,0,.007,.004,.006)],20,0)
        _foot_loft(b,IRON,h,[(1.006,0,0,.065,.067),(1.019,0,0,.065,.067)],20,0)
        if style=='kettle':
            _foot_loft(b,METAL,h,[(1.009,0,0,.105,.109),(1.018,0,0,.102,.106),
                (1.035,0,.002,.061,.064)],20,0)
        else:
            b.box(METAL,(h*.015,h*.013,h*.098),(0,-h*.063,h*.971),bevel=h*.002)
        if f==AY:
            _foot_loft(b,linen,h,[(1.007,0,0,.069,.071),(1.026,0,0,.069,.071)],18,.04)
        for i in range(6):
            a=math.tau*i/6
            b.sphere(STEEL,h*.0035,(math.cos(a)*h*.065,math.sin(a)*h*.067,h*1.014),seg=6)


def _mail_loft(b,h,rings,segments=20):
    # Class 6 is mail; UV0 uses circumference/height in body-height units for filtered rings.
    obj=_worker_loft(b,0x7D8587,rings,segments,.025)
    uv=obj.data.uv_layers['UVMap']
    for face in obj.data.polygons:
        columns=[obj.data.loops[i].vertex_index%segments for i in face.loop_indices]
        seam=0 in columns and segments-1 in columns
        for index in face.loop_indices:
            vertex=obj.data.loops[index].vertex_index
            row,column=divmod(vertex,segments)
            if seam and column==0:column=segments
            ring=rings[row]
            circumference=math.pi*(ring[3]+ring[4])/h
            uv.data[index].uv=(column/segments*circumference,obj.data.vertices[vertex].co.z/h)
    for loop in obj.data.uv_layers['Surface'].data:loop.uv=(6,0)
    return obj


def _foot_mail(b,h,rings):
    return _mail_loft(b,h,[(z*h,x*h,y*h,rx*h,ry*h) for z,x,y,rx,ry in rings])


def _foot_body(h,r,f,kind):
    b=Builder('Body')
    heavy=kind in ('sergeant','knight','mamluk')
    cleric=kind in ('imam','chaplain')
    linen=(0xB7AA86 if f==AY else 0xA6A899)
    light=0xD6CEB5 if f==AY else 0xC6C2B2
    if cleric: linen=0xCEBE99 if kind=='imam' else 0x66594C
    if kind=='naffatun': linen=0x9A8162
    low=.16 if cleric else .38
    _foot_loft(b,linen,h,[(low,0,0,.155,.10),(low+.03,0,0,.16,.105),
        (.48,0,0,.14,.097),(.58,0,0,.112,.075),(.69,0,0,.137,.089),
        (.80,0,.002,.146,.09),(.855,0,.002,.148,.075),(.886,0,0,.049,.038)],20,.065)
    _foot_loft(b,light,h,[(low,0,0,.157,.102),(low+.012,0,0,.159,.104)],20,.065)
    if kind in ('spearman','sergeant','knight','mamluk'):
        _foot_mail(b,h,[(.36,0,0,.165,.11),(.42,0,0,.168,.112),(.48,0,0,.148,.104),(.58,0,0,.12,.083),
            (.70,0,0,.145,.094),(.805,0,0,.154,.098),(.865,0,0,.132,.077)])
    if heavy:
        cloth=0xC4B593 if f==AY else 0xD7CBB2
        for face in (-1,1):
            verts=[]
            for z,rx,ry in [(.35,.122,.118),(.50,.127,.113),(.62,.106,.10),(.76,.132,.113),(.854,.128,.099)]:
                for i in range(7):
                    x=(i-3)*rx/3
                    y=face*(ry+.006*math.cos(i*1.5))
                    verts.append((x*h,y*h,z*h))
            faces=[(row*7+i,row*7+i+1,(row+1)*7+i+1,(row+1)*7+i) for row in range(4) for i in range(6)]
            if face==1:faces=[tuple(reversed(poly)) for poly in faces]
            b.mesh(cloth,verts+verts,faces+[tuple(len(verts)+i for i in reversed(poly)) for poly in faces])
            for side in (-1,1):
                _foot_strip(b,TINT,(side*h*.106,face*h*.106,h*.38),(side*h*.119,face*h*.107,h*.82),h*.014)
        if f==CR:
            b.box(0x734638,(h*.019,h*.009,h*.103),(0,-h*.111,h*.733),bevel=0)
            b.box(0x734638,(h*.069,h*.009,h*.019),(0,-h*.112,h*.754),bevel=0)
    elif not cleric:
        for side in (-1,1):
            _foot_strip(b,TINT,(side*h*.09,-h*.097,h*.68),(side*h*.11,-h*.086,h*.84),h*.015)
    belt_x,belt_y=(.139,.119) if heavy else (.119,.087)
    _foot_loft(b,0x594333,h,[(.568,0,0,belt_x,belt_y),(.588,0,0,belt_x,belt_y+.001)],20,0)
    b.box(GOLD,(h*.026,h*.012,h*.022),(h*.018,-h*(belt_y+.003),h*.578),bevel=h*.002)
    b.sphere(LEATHER,h*.037,(h*.119,h*.014,h*.538),seg=12,scale=(.65,.8,1.2))
    b.box(0x594333,(h*.048,h*.039,h*.015),(h*.118,h*.006,h*.567),bevel=h*.004)
    _foot_loft(b,light,h,[(.865,0,0,.045,.037),(.888,0,0,.045,.037)],16,.025)
    _foot_face(b,h,f,beard=kind not in ('archer','crossbowman'))
    style='conical' if kind in ('spearman','sergeant','knight','mamluk') else 'wrap' if f==AY else 'hood'
    if kind=='crossbowman' and f==CR:style='kettle'
    if heavy and f==CR:style='kettle'
    if kind=='knight' and f==CR:style='great'
    if cleric:style='scholar' if kind=='imam' else 'hood'
    _foot_cap(b,h,f,style)
    if kind in ('archer','crossbowman'):
        _foot_strip(b,0x594333,(-h*.115,-h*.079,h*.83),(h*.1,-h*.085,h*.59),h*.018)
        _foot_loft(b,LEATHER,h,[(.48,.105,.101,.039,.034),(.69,.105,.10,.04,.035),
            (.77,.105,.094,.047,.04)],14,0)
        _foot_loft(b,0x44352A,h,[(.755,.105,.095,.049,.042),(.775,.105,.094,.049,.042)],14,0)
        for i in range(5):
            x=(.08+(i%3)*.022)*h;y=(.09+(i//3)*.022)*h
            b.cyl(WOOD_DARK,h*.003,h*.15,(x,y,h*(.78+i*.007)),seg=5,bevel=0)
            b.mesh(light,[(x,y,h*.80),(x+h*.014,y,h*.85),(x,y,h*.86),
                (x,y,h*.80),(x-h*.014,y,h*.85),(x,y,h*.86)],[(0,1,2),(5,4,3)])
    if cleric:
        for side in (-1,1):
            _foot_strip(b,TINT,(side*h*.04,-h*.058,h*.86),(side*h*.06,-h*.095,h*.44),h*.019)
        if kind=='chaplain':
            _foot_strip(b,ROPE,(-h*.045,-h*.06,h*.87),(0,-h*.098,h*.735),h*.004)
            _foot_strip(b,ROPE,(h*.045,-h*.06,h*.87),(0,-h*.098,h*.735),h*.004)
            b.box(WOOD_DARK,(h*.011,h*.013,h*.068),(0,-h*.103,h*.71),bevel=0)
            b.box(WOOD_DARK,(h*.04,h*.013,h*.011),(0,-h*.104,h*.72),bevel=0)
    if kind=='naffatun':
        _foot_strip(b,0x594333,(-h*.11,-h*.077,h*.86),(h*.10,-h*.092,h*.59),h*.024)
        for x in (-.093,.04):
            _foot_loft(b,0xA07955,h,[(.47,x,.108,.026,.026),(.50,x,.112,.043,.038),
                (.59,x,.112,.043,.038),(.63,x,.112,.018,.018),(.65,x,.112,.017,.017)],14,0)
            b.cyl(0x44352A,h*.018,h*.012,(x*h,h*.112,h*.651),seg=8,bevel=0)
    return _worker_finish(b)


def _foot_leg(group,h,r,side,f,kind):
    b=Builder(group);x=side*r*.32
    cloth=0x827A67 if f==AY else 0x72786B
    _worker_loft(b,cloth,[(h*.048,x,-h*.012,h*.034,h*.039),(h*.13,x,h*.004,h*.042,h*.038),
        (h*.24,x,-h*.01,h*.038,h*.035),(h*.34,x,0,h*.047,h*.041),
        (h*.475,x,0,h*.052,h*.045)],16,.05)
    _worker_loft(b,0x594333,[(h*.006,x,-h*.023,h*.037,h*.073),(h*.021,x,-h*.028,h*.046,h*.077),
        (h*.051,x,-h*.017,h*.041,h*.062),(h*.106,x,h*.007,h*.035,h*.032)],14,0)
    _worker_loft(b,0x44352A,[(h*.002,x,-h*.025,h*.039,h*.074),(h*.015,x,-h*.028,h*.046,h*.076)],14,0)
    for z in (.12,.151):
        _worker_loft(b,0xB2A88E,[(h*z,x,h*.006,h*.043,h*.039),(h*(z+.01),x,h*.006,h*.043,h*.039)],12,0)
    return _worker_finish(b),(x,0,h*.46)


def _foot_arm(group,h,r,side,f,kind):
    upper=Builder(group);lower=Builder('Forearm'+group[-1])
    x=side*r*.62;shoulder=h*.85;elbow=h*.68
    cloth=0xB7AA86 if f==AY else 0xA6A899
    if kind=='imam':cloth=0xCEBE99
    elif kind=='chaplain':cloth=0x66594C
    elif kind=='naffatun':cloth=0x9A8162
    mail=kind in ('spearman','sergeant','knight','mamluk')
    upper_rings=[(h*.672,x,0,h*.037,h*.035),(h*.71,x,h*.006,h*.041,h*.04),
        (h*.79,x,0,h*.04,h*.038),(h*.855,x,0,h*.034,h*.032),(h*.879,x,0,h*.013,h*.017)]
    lower_rings=[(h*.56,x,0,h*.028,h*.03),(h*.62,x,-h*.003,h*.034,h*.033),
        (h*.677,x,0,h*.037,h*.035),(h*.694,x,0,h*.024,h*.024)]
    if mail:
        _mail_loft(upper,h,upper_rings,16);_mail_loft(lower,h,lower_rings,16)
    else:
        _worker_loft(upper,cloth,upper_rings,16,.04)
        _worker_loft(lower,cloth,lower_rings,16,.04)
    _worker_loft(lower,0xC6B99B,[(h*.565,x,0,h*.031,h*.033),(h*.592,x,0,h*.032,h*.034)],14,.035)
    _worker_loft(upper,TINT,[(h*.746,x,0,h*.043,h*.042),(h*.762,x,0,h*.043,h*.042)],16,0)
    hand=(x,0,h*.51)
    _worker_loft(lower,SKIN,[(hand[2],x,0,h*.021,h*.021),(h*.552,x,0,h*.022,h*.023),
        (h*.574,x,0,h*.025,h*.025)],12,0)
    lower.sphere(SKIN,h*.026,(x,0,hand[2]),seg=12,scale=(.72,.75,1.05))
    for finger in range(3):
        lower.sphere(0xBE8868,h*.006,(x+(finger-1)*h*.01,-h*.017,hand[2]-h*.002),seg=8,scale=(.7,.65,1.45))
    lower.sphere(SKIN,h*.009,(x-side*h*.016,-h*.002,hand[2]+h*.012),seg=8,scale=(.7,1,1.3))
    return upper,lower,hand,(x,0,shoulder),(x,0,elbow)


def _foot_shield(b,hand,h,f):
    x,y,z=hand;x-=h*.028;z+=h*.095
    if f==AY:
        outline=[(math.sin(i*math.tau/24)*h*.19,math.cos(i*math.tau/24)*h*.19) for i in range(24)]
    else:
        outline=[(math.sin(-math.pi/2+i*math.pi/12)*h*.165,math.cos(-math.pi/2+i*math.pi/12)*h*.145) for i in range(13)]
        outline += [(h*.07,-h*.23),(0,-h*.3),(-h*.07,-h*.23)]
    # The shield's face is outward (-X), with a curved wooden core and hide rim.
    center=(x-h*.025,y,z)
    vertices=[center]+[(x+h*.008, y+a,z+c) for a,c in outline]
    count=len(vertices)
    back=[(x+h*.025,yy,zz) for _,yy,zz in vertices]
    faces=[(0,i+1,(i+1)%len(outline)+1) for i in range(len(outline))]
    edges=[(i+1,count+i+1,count+(i+1)%len(outline)+1,(i+1)%len(outline)+1) for i in range(len(outline))]
    b.mesh(0xA58C64,vertices+back,faces+[tuple(count+i for i in reversed(face)) for face in faces]+edges)
    for i,(a,c) in enumerate(outline):
        aa,cc=outline[(i+1)%len(outline)]
        _foot_strip(b,0x594333,(x+h*.008,y+a,z+c),(x+h*.008,y+aa,z+cc),h*.012)
    b.sphere(IRON,h*.049,(x-h*.03,y,z),seg=12,scale=(.42,1,1))
    for dy in (-.035,.035):
        _foot_strip(b,TINT,(x-h*.027,y+dy*h,z-h*.125),(x-h*.027,y+dy*h,z+h*.125),h*.017)
    if f==CR:_foot_strip(b,TINT,(x-h*.028,y-h*.105,z+h*.028),(x-h*.028,y+h*.105,z+h*.028),h*.018)
    _foot_strip(b,LEATHER,(x+h*.021,y-h*.065,z),(x+h*.021,y+h*.065,z),h*.023)


def _foot_bow(b,hand,h,f):
    x,y,z=hand
    y+=h*.054
    curve=[(-.34,.018),(-.29,-.02),(-.20,-.062),(-.10,-.075),(0,-.054),
        (.10,-.075),(.20,-.062),(.29,-.02),(.34,.018)] if f==AY else [
        (-.39,.025),(-.29,-.032),(-.14,-.073),(0,-.086),(.14,-.073),(.29,-.032),(.39,.025)]
    for (zz,yy),(za,ya) in zip(curve,curve[1:]):
        _foot_strip(b,WOOD_DARK,(x,y+yy*h,z+zz*h),(x,y+ya*h,z+za*h),h*.014)
        _foot_strip(b,0xB39466,(x-h*.005,y+yy*h-h*.003,z+zz*h),(x-h*.005,y+ya*h-h*.003,z+za*h),h*.006)
    b.box(0x594333,(h*.022,h*.034,h*.069),(x,y-h*.059,z),bevel=h*.004)


def _foot_weapon(b,hand,h,f,kind):
    x,y,z=hand
    if kind=='spearman':
        b.cyl(WOOD,h*.013,h*1.35,(x,y,z+h*.23),seg=10,bevel=0)
        b.cyl(IRON,h*.015,h*.085,(x,y,z+h*.86),seg=10,bevel=0)
        b.mesh(STEEL,[(x-h*.027,y,z+h*.91),(x+h*.027,y,z+h*.91),
            (x,y-h*.009,z+h*.94),(x,y+h*.009,z+h*.94),(x,y,z+h*1.105)],
            [(0,2,4),(2,1,4),(1,3,4),(3,0,4),(0,3,1,2)])
        b.cyl(IRON,h*.014,h*.045,(x,y,z-h*.43),seg=8,bevel=0)
    elif kind=='sergeant':
        b.cyl(0x44352A,h*.013,h*.094,(x,y,z+h*.004),seg=10,bevel=0)
        b.sphere(METAL,h*.021,(x,y,z-h*.05),seg=10,scale=(.8,.65,1))
        b.box(IRON,(h*.15,h*.025,h*.018),(x,y,z+h*.052),bevel=h*.003)
        b.mesh(STEEL,[(x-h*.023,y,z+h*.065),(x,y-h*.007,z+h*.065),
            (x+h*.023,y,z+h*.065),(x,y+h*.007,z+h*.065),
            (x-h*.018,y,z+h*.43),(x,y-h*.005,z+h*.43),(x+h*.018,y,z+h*.43),
            (x,y+h*.005,z+h*.43),(x,y,z+h*.50)],
            [(0,1,5,4),(1,2,6,5),(2,3,7,6),(3,0,4,7),(4,5,8),(5,6,8),(6,7,8),(7,4,8)])
    elif kind in ('imam','chaplain'):
        b.cyl(WOOD_DARK,h*.012,h*.96,(x,y,z+h*.11),seg=10,bevel=0)
        b.cyl(IRON,h*.014,h*.035,(x,y,z-h*.36),seg=8,bevel=0)
        if kind=='chaplain':
            b.box(0xA58C64,(h*.023,h*.023,h*.12),(x,y,z+h*.63),bevel=h*.003)
            b.box(0xA58C64,(h*.1,h*.023,h*.022),(x,y,z+h*.65),bevel=h*.003)
        else:b.sphere(0x594333,h*.026,(x,y,z+h*.6),seg=12,scale=(.8,.8,1.3))
    elif kind=='naffatun':
        _worker_loft(b,0xA07955,[(z-h*.055,x,y,h*.025,h*.027),(z-h*.025,x,y,h*.05,h*.047),
            (z+h*.025,x,y,h*.047,h*.044),(z+h*.066,x,y,h*.018,h*.018)],14,0)
        _foot_strip(b,ROPE,(x,y,z+h*.067),(x+h*.023,y,z+h*.097),h*.007)


def _foot_unit(f,kind,h,r,legs=True):
    parts=[(_foot_body(h,r,f,kind),(0,0,0))]
    if legs:
        for group,side in [('LegL',-1),('LegR',1)]:parts.append(_foot_leg(group,h,r,side,f,kind))
    for group,side in [('ArmL',-1),('ArmR',1)]:
        upper,lower,hand,pivot,elbow=_foot_arm(group,h,r,side,f,kind)
        parts.append((_worker_finish(upper),pivot))
        parts.append((_worker_finish(lower),elbow))
        b=Builder('Weapon'+group[-1])
        if side==1 and kind not in ('archer','crossbowman'):_foot_weapon(b,hand,h,f,kind)
        if side==-1:
            if kind in ('spearman','sergeant','knight','mamluk'):_foot_shield(b,hand,h,f)
            elif kind=='archer':_foot_bow(b,hand,h,f)
            elif kind=='crossbowman':
                x,y,z=hand
                b.box(WOOD,(h*.045,h*.40,h*.041),(x,y-h*.10,z+h*.01),rot=(-.10,0,0),bevel=h*.006)
                curve=[(-.23,-.16),(-.16,-.215),(0,-.25),(.16,-.215),(.23,-.16)]
                for (xx,yy),(xa,ya) in zip(curve,curve[1:]):
                    _foot_strip(b,WOOD_DARK,(x+xx*h,y+yy*h,z+h*.037),(x+xa*h,y+ya*h,z+h*.037),h*.019)
                _foot_strip(b,ROPE,(x-h*.23,y-h*.16,z+h*.038),(x,y-h*.07,z+h*.038),h*.003)
                _foot_strip(b,ROPE,(x+h*.23,y-h*.16,z+h*.038),(x,y-h*.07,z+h*.038),h*.003)
                _foot_strip(b,WOOD_DARK,(x,y-h*.07,z+h*.04),(x,y-h*.31,z+h*.04),h*.006)
                b.box(IRON,(h*.02,h*.055,h*.025),(x,y-h*.07,z+h*.024),bevel=h*.003)
                b.torus(IRON,h*.029,h*.005,(x,y-h*.315,z+h*.012),seg=12,rot=(math.pi/2,0,0))
            elif kind in ('imam','chaplain'):
                x,y,z=hand
                b.box(0x806148,(h*.108,h*.04,h*.148),(x,y-h*.02,z+h*.04),bevel=h*.004)
                b.box(0xD8CFB5,(h*.096,h*.043,h*.126),(x,y-h*.023,z+h*.04),bevel=h*.002)
                for sy in (-1,1):b.box(0x594333,(h*.11,h*.007,h*.15),(x,y-h*.023+sy*h*.025,z+h*.04),bevel=h*.002)
        if b.parts:
            weapon=_worker_finish(b)
            if side==-1 and kind in ('archer','crossbowman'):
                launch_points(weapon,(hand[0],hand[1]-h*(.31 if kind=='crossbowman' else .025),hand[2]+h*.04))
            elif side==1 and kind=='naffatun':launch_points(weapon,hand)
            parts.append((weapon,hand))
        if kind=='archer' and side==-1:
            for name,sign in [('StringTop',1),('StringBottom',-1)]:
                tip=(hand[0],hand[1]+h*(.072 if f==AY else .079),hand[2]+sign*h*(.34 if f==AY else .39))
                string=Builder(name)
                length=h*(.34 if f==AY else .39)
                string.cyl(ROPE,h*.0015,length,(tip[0],tip[1],tip[2]-sign*length*.5),seg=5,bevel=0)
                parts.append((_worker_finish(string),tip))
    return parts


def spearman(f):
    return _foot_unit(f,'spearman',.85,.26)


def archer(f):
    return _foot_unit(f,'archer',.8,.24)


def crossbowman(f):
    return _foot_unit(f,'crossbowman',.82,.25)


def imam(f):
    return _foot_unit(f,'imam',.85,.24)



# ── mounted ──────────────────────────────────────────────────────────────────

def _horse_finish(b):
    for obj in b.parts:
        if not obj.name.startswith('Cube'):
            for face in obj.data.polygons:face.use_smooth=True
        surface=obj.data.uv_layers['Surface']
        if surface.data[0].uv.x in (0,1):
            for loop in surface.data:loop.uv=(5,0)
    return _worker_finish(b)


def _horse_parts(h,f,kind):
    hide=0x70513A if kind=='knight' else 0x493C34 if kind=='mamluk' else 0x8C6950
    dark=0x38312B; parts=[]
    point=lambda x,y,z:(x*h,y*h,z*h)
    b=Builder('Body')
    _animal_loft(b,hide,[(y*h,z*h,rx*h,rz*h) for y,z,rx,rz in [
        (.405,.66,.055,.085),(.315,.655,.135,.16),(.145,.64,.16,.17),
        (-.06,.65,.15,.185),(-.245,.68,.151,.18),(-.34,.69,.085,.123)]],0x937A61)
    for side in (-1,1):
        b.sphere(hide,h*.109,point(side*.11,.29,.63),seg=14,scale=(.57,1.03,1.13))
        b.sphere(hide,h*.102,point(side*.109,-.245,.663),seg=14,scale=(.6,.94,1.2))
    for side in (-1,1):
        verts=[]
        for row in range(5):
            y=-.22+row*.105
            for col in range(5):
                x=side*(.035+col*.042)
                z=.849-(abs(x)/.19)**2*.17+math.sin(row*1.4)*.006
                verts.append(point(x,y,z))
        faces=[(i*5+j,i*5+j+1,(i+1)*5+j+1,(i+1)*5+j) for i in range(4) for j in range(4)]
        b.mesh(0x8F8067,verts+verts,faces+[tuple(len(verts)+i for i in reversed(face)) for face in faces])
        _foot_strip(b,TINT,point(side*.20,-.2,.67),point(side*.20,.2,.67),h*.013)
        _foot_strip(b,0x594333,point(side*.165,-.02,.78),point(side*.14,-.02,.50),h*.017)
        _foot_strip(b,0x594333,point(side*.166,-.03,.82),point(side*.235,-.09,.435),h*.013)
        b.torus(IRON,h*.043,h*.005,point(side*.235,-.09,.422),seg=12,rot=(0,math.pi/2,0))
    b.sphere(0x594333,h*.16,point(0,.018,.855),seg=16,scale=(.92,1.11,.19))
    for y in (-.14,.17):
        verts=[]
        for i in range(9):
            x=(i-4)*.036
            z=.895+(1-(x/.16)**2)*(.044 if y>0 else .031)
            verts.extend([point(x,y-.014,z-.03),point(x,y+.014,z+.012)])
        b.mesh(0x44352A,verts,[(i*2,i*2+1,i*2+3,i*2+2) for i in range(8)])
    if kind=='knight':
        fabric=0xB4A185 if f==AY else 0xD1C6AF
        for side in (-1,1):
            verts=[]
            for row in range(4):
                z=.76-row*.105
                for col in range(7):
                    y=-.23+col*.079
                    x=side*(.168+row*.014+math.sin(col*1.9+row)*.006)
                    verts.append(point(x,y,z+(row==3)*math.cos(col*1.7)*.017))
            faces=[(i*7+j,i*7+j+1,(i+1)*7+j+1,(i+1)*7+j) for i in range(3) for j in range(6)]
            obj=b.mesh(fabric,verts+verts,faces+[tuple(len(verts)+i for i in reversed(face)) for face in faces])
            for loop in obj.data.uv_layers['Surface'].data:loop.uv=(3,0)
            for y in (-.22,.235):
                _foot_strip(b,TINT,point(side*.218,y,.46),point(side*.17,y,.75),h*.016)
    parts.append((_horse_finish(b),(0,0,0)))
    neck=point(0,-.29,.733);head=point(0,-.48,1.052)
    b=Builder('HorseNeck')
    _worker_loft(b,hide,[(h*z,0,h*y,h*rx,h*ry) for z,y,rx,ry in [
        (.675,-.27,.097,.106),(.775,-.32,.105,.115),(.905,-.385,.072,.103),
        (1.004,-.45,.053,.076),(1.067,-.481,.036,.045)]],16,.015)
    for i in range(11):
        z=.77+i*.026;y=-.20-i*.021
        _animal_bone(b,dark,point(.004,y,z),point(.009,y+.035,z-.061),h*.017,h*.004)
    for side in (-1,1):
        rein=[point(side*.041,-.713,.91),point(side*.08,-.49,.83),
            point(side*.10,-.32,.80),point(side*.13,-.11,.92)]
        for start,end in zip(rein,rein[1:]):_foot_strip(b,0x44352A,start,end,h*.007)
    parts.append((_horse_finish(b),neck))
    b=Builder('HorseHead')
    _animal_loft(b,hide,[(y*h,z*h,rx*h,rz*h) for y,z,rx,rz in [
        (-.45,1.06,.042,.081),(-.525,1.04,.061,.085),(-.62,.974,.041,.052),
        (-.713,.929,.038,.037),(-.739,.92,.031,.029)]],0x987F69)
    for side in (-1,1):
        b.sphere(0x201F1D,h*.010,point(side*.059,-.535,1.065),seg=10,scale=(.38,1,.7))
        b.sphere(0x292420,h*.01,point(side*.032,-.72,.933),seg=10,scale=(.3,1.1,.66))
        _worker_loft(b,hide,[(h*1.102,side*h*.032,-h*.455,h*.014,h*.023),
            (h*1.161,side*h*.046,-h*.446,h*.010,h*.019),(h*1.197,side*h*.047,-h*.434,h*.003,h*.007)],10,0)
        _foot_strip(b,0xAF745B,point(side*.037,-.472,1.12),point(side*.045,-.455,1.166),h*.007)
        _foot_strip(b,0x44352A,point(side*.052,-.49,1.088),point(side*.045,-.688,.947),h*.009)
        b.torus(IRON,h*.015,h*.003,point(side*.041,-.713,.91),seg=10,rot=(0,math.pi/2,0))
    _foot_strip(b,0x44352A,point(-.046,-.697,.944),point(.046,-.697,.944),h*.011)
    _foot_strip(b,0x44352A,point(-.054,-.512,1.09),point(.054,-.512,1.09),h*.01)
    _foot_strip(b,dark,point(-.026,-.735,.913),point(.026,-.735,.913),h*.004)
    parts.append((_horse_finish(b),head))
    for suffix,side,front in [('FL',-1,True),('FR',1,True),('BL',-1,False),('BR',1,False)]:
        hip=point(side*.107,-.242 if front else .284,.68 if front else .66)
        knee=point(side*.118,-.245 if front else .37,.355 if front else .295)
        foot=point(side*.122,-.267 if front else .284,.026)
        b=Builder('HorseUpper'+suffix)
        if front:
            _animal_bone(b,hide,hip,knee,h*.052,h*.025)
        else:
            stifle=point(side*.132,.186,.466)
            _animal_bone(b,hide,hip,stifle,h*.065,h*.042)
            _animal_bone(b,hide,stifle,knee,h*.043,h*.023)
        b.sphere(hide,h*.051,hip,seg=12,scale=(.7,.9,1.3))
        parts.append((_horse_finish(b),hip))
        b=Builder('HorseLower'+suffix)
        ankle=point(side*.122,-.242 if front else .305,.105)
        _animal_bone(b,hide,knee,ankle,h*.024,h*.013)
        _animal_bone(b,dark,ankle,foot,h*.016,h*.022)
        b.sphere(hide,h*.028,knee,seg=12,scale=(.82,1,1.08))
        _worker_loft(b,0x302E2A,[(h*.005,foot[0],foot[1]-h*.014,h*.026,h*.039),
            (h*.025,foot[0],foot[1]-h*.012,h*.027,h*.039),
            (h*.052,foot[0],foot[1]-h*.006,h*.021,h*.029)],12,0)
        parts.append((_horse_finish(b),knee))
    b=Builder('HorseTail');tail=point(0,.383,.727)
    curve=[tail,point(0,.48,.66),point(.015,.50,.48),point(.025,.48,.285)]
    for i,(a,z) in enumerate(zip(curve,curve[1:])):
        _animal_bone(b,dark,a,z,h*(.033+i*.002),h*(.035 if i<2 else .012))
    parts.append((_horse_finish(b),tail))
    return parts


def _seated_leg(h,side,f):
    b=Builder('LegL' if side<0 else 'LegR')
    hip=(side*h*.063,0,h*.88)
    knee=(side*h*.215,-h*.133,h*.663)
    ankle=(side*h*.227,-h*.051,h*.458)
    _animal_bone(b,0x827A67,hip,knee,h*.041,h*.032)
    _animal_bone(b,0x827A67,knee,ankle,h*.033,h*.025)
    _worker_loft(b,0x594333,[(h*.413,side*h*.235,-h*.09,h*.033,h*.06),
        (h*.433,side*h*.235,-h*.095,h*.036,h*.063),
        (h*.465,side*h*.227,-h*.057,h*.03,h*.035),
        (h*.52,side*h*.225,-h*.06,h*.027,h*.029)],14,0)
    return _worker_finish(b),hip


def _mounted_asset(f,kind,h,r):
    parts=_horse_parts(h,f,kind)
    human_height=h*.8; human_radius=human_height*.3
    kit='archer' if kind=='horse_archer' else kind
    shift=h*.88-human_height*.46
    for obj,pivot in _foot_unit(f,kit,human_height,human_radius,legs=False):
        obj.data.transform(Matrix.Translation((0,0,shift)))
        for marker in obj.children:marker.location.z+=shift
        pivot=tuple(Vector(pivot)+Vector((0,0,shift)))
        if obj.name.split('.')[0]=='Body':
            obj.name='RiderBody';pivot=(0,0,h*.88)
        parts.append((obj,pivot))
    for side in (-1,1):parts.append(_seated_leg(h,side,f))
    if kind!='horse_archer':
        hand=(human_radius*.62,0,h*.88+human_height*.05)
        b=Builder('WeaponR')
        if kind=='knight':_foot_weapon(b,hand,h*1.24,f,'spearman')
        elif f==CR:_foot_weapon(b,hand,h*.83,f,'sergeant')
        else:
            x,y,z=hand
            b.cyl(0x44352A,h*.012,h*.077,(x,y,z),seg=10,bevel=0)
            b.box(IRON,(h*.098,h*.021,h*.018),(x,y,z+h*.043),bevel=h*.002)
            profile=[(-.019,.046),(.018,.046),(.033,.17),(.065,.31),(.05,.43),
                (.018,.335),(-.006,.20)]
            vertices=[(x+xx*h,y+depth*h,z+zz*h) for depth in (-.007,.007) for xx,zz in profile]
            n=len(profile)
            b.mesh(STEEL,vertices,[tuple(reversed(range(n))),tuple(range(n,n*2))]+
                [(i,(i+1)%n,(i+1)%n+n,i+n) for i in range(n)])
        parts.append((_worker_finish(b),hand))
    return parts


def knight(f):
    return _mounted_asset(f,'knight',1.0,.3)


def horse_archer(f):
    return _mounted_asset(f,'horse_archer',.95,.28)


def mamluk(f):
    return _mounted_asset(f,'mamluk',1.05,.31)



# ── siege (shared between factions) ──────────────────────────────────────────


def _tag(obj, name):
    group=obj.vertex_groups.get(name) or obj.vertex_groups.new(name=name)
    group.add(list(range(len(obj.data.vertices))),1,'REPLACE')
    return obj


def _morphs(obj, poses):
    obj.shape_key_add(name='Basis')
    groups={g.index:g.name for g in obj.vertex_groups}
    for name, transforms in poses:
        key=obj.shape_key_add(name=name)
        for vertex in obj.data.vertices:
            point=vertex.co.copy()
            for group in vertex.groups:
                transform=transforms.get(groups[group.group])
                if transform:point=transform(point)
            key.data[vertex.index].co=point
    return obj


def _woodwork(b):
    palette={4:[SKIN],5:[LEATHER,0x78634C,0x8B775B,0x6E5B46],
        3:[ROPE,WHITE_CLOTH,TINT,0xD5C5A1,0xA99D84,0x847969,0xD3C6AA],
        2:[IRON,0x626260],0:[STONE,0x38352F]}
    for obj in b.parts:
        color=obj.data.color_attributes['Col'].data[0].color
        surface=1
        for tag,colors in palette.items():
            if any(all(abs(color[i]-rgba(value)[i])<1e-5 for i in range(3)) for value in colors):
                surface=tag;break
        for loop in obj.data.uv_layers['Surface'].data:loop.uv=(surface,0)
    return b.join(subdivide=0)


def _wheel(group, x, y, radius):
    b=Builder(group); pos=(x,y,radius)
    profile=[(radius*.77,-.036),(radius,-.036),(radius,.036),(radius*.77,.036)]
    b.lathe(0x776044,profile,pos,seg=32,rot=(0,math.pi/2,0),sharp_rings=(0,1,2,3),closed=True)
    b.lathe(IRON,[(radius*.985,-.039),(radius*1.02,-.039),(radius*1.02,.039),(radius*.985,.039)],
        pos,seg=32,rot=(0,math.pi/2,0),sharp_rings=(0,1,2,3),closed=True)
    b.cyl(WOOD_DARK,radius*.25,.125,pos,seg=16,rot=(0,math.pi/2,0),bevel=.004)
    b.cyl(IRON,radius*.1,.14,pos,seg=12,rot=(0,math.pi/2,0),bevel=0)
    for i in range(10):
        a=i*math.tau/10
        b.beam(0x8C704C,(x,y+math.cos(a)*radius*.19,radius+math.sin(a)*radius*.19),
            (x,y+math.cos(a)*radius*.84,radius+math.sin(a)*radius*.84),.025)
    return _woodwork(b),pos


def _engine_frame(b, width, length, wheel):
    for side in (-1,1):
        b.box(0x775536,(.105,length,.105),(side*width*.38,0,wheel+.055),bevel=.006)
        for y in (-length*.34,length*.34):
            b.cyl(WOOD_DARK,.043,width*1.12,(0,y,wheel),seg=12,rot=(0,math.pi/2,0),bevel=0)
            b.box(IRON,(.118,.085,.018),(side*width*.38,y,wheel+.115),bevel=.003)
    for y in (-length*.4,0,length*.4):
        b.box(0x8B6542,(width*.91,.085,.08),(0,y,wheel+.09),bevel=.006)
    for i in range(7):
        y=(i-3)*length*.115
        b.box(0x896E4A if i%3 else WOOD,(width*.64,length*.108,.025),(0,y,wheel+.143),bevel=.002)


def ram():
    b=Builder('Body'); width,length,wheel=.86,1.23,.185
    _engine_frame(b,width,length,wheel)
    for side in (-1,1):
        for y in (-.43,.43):
            x=side*.32
            b.box(WOOD_DARK,(.073,.08,.61),(x,y,.58),bevel=.005)
            b.beam(0x795737,(x,y,.81),(x,y*.3,.37),.055)
            b.box(IRON,(.084,.045,.11),(x,y,.73),bevel=.002)
        b.box(WOOD,(.075,1.23,.075),(side*.32,0,.885),bevel=.004)
    for y in (-.43,.43):b.box(WOOD_DARK,(.71,.08,.07),(0,y,.91),bevel=.005)
    for row in range(6):
        a0=-1.25+row*2.5/6; a1=-1.25+(row+1)*2.5/6
        x0,z0=math.sin(a0)*.47,.89+math.cos(a0)*.29
        x1,z1=math.sin(a1)*.47,.89+math.cos(a1)*.29
        for strip in range(5):
            ya=-.67+strip*.27;yb=ya+.278
            verts=[(x0,ya,z0),(x1,ya,z1),(x1,yb,z1),(x0,yb,z0)]
            n=len(verts)
            b.mesh((0x78634C,0x8B775B,0x6E5B46)[(strip+row)%3],verts+[(x,y,z-.013) for x,y,z in verts],
                [(0,1,2,3),(7,6,5,4),(0,4,5,1),(1,5,6,2),(2,6,7,3),(3,7,4,0)])
    for y in (-.52,0,.52):
        for row in range(8):
            a0=-1.32+row*2.64/8;a1=a0+2.64/8
            b.beam(0x574636,(math.sin(a0)*.478,y,.9+math.cos(a0)*.29),
                (math.sin(a1)*.478,y,.9+math.cos(a1)*.29),.015)
    parts=[(_woodwork(b),(0,0,0))]
    arm=Builder('ArmR')
    _tag(arm.cyl(0x6B4B2D,.075,1.41,(0,-.015,.59),seg=20,rot=(math.pi/2,0,0),bevel=.005),'Beam')
    for y in (-.67,-.48,.4,.59):
        _tag(arm.cyl(IRON,.081,.045,(0,y,.59),seg=20,rot=(math.pi/2,0,0),bevel=.003),'Beam')
    _tag(arm.box(0x626260,(.165,.12,.14),(0,-.77,.59),bevel=.017),'Beam')
    for y in (-.36,.36):
        for side in (-1,1):
            _tag(arm.beam(ROPE,(side*.042,y,.61),(side*.11,y,.91),.014),'Suspension')
    def pendulum(shift):
        rise=.3-math.sqrt(.3*.3-shift*shift)
        return {'Beam':lambda p:p+Vector((0,shift,rise)),
            'Suspension':lambda p:p+Vector((0,shift,rise))*max(0,min(1,(.91-p.z)/.3))}
    obj=_morphs(_woodwork(arm),[('Drawn',pendulum(.15)),('Strike',pendulum(-.16))])
    parts.append((obj,(0,0,0)))
    for group,sx,sy in (('WheelFL',-1,-1),('WheelFR',1,-1),('WheelBL',-1,1),('WheelBR',1,1)):
        parts.append(_wheel(group,sx*.435,sy*length*.34,wheel))
    return parts


def mangonel():
    b=Builder('Body');width,length,wheel=.69,1.18,.17
    _engine_frame(b,width,length,wheel)
    pivot=(0,.02,.71)
    for side in (-1,1):
        x=side*.25
        for y in (-.4,.35):b.beam(WOOD_DARK,(x,y,.32),(x,.02,.73),.075)
        b.box(0x916E45,(.075,.16,.1),(x,.02,.72),bevel=.008)
        b.cyl(IRON,.064,.023,(x+side*.049,.02,.72),seg=16,rot=(0,math.pi/2,0),bevel=0)
        b.beam(WOOD,(x,-.43,.35),(x,-.22,.91),.06)
    b.box(WOOD_DARK,(.62,.08,.085),(0,-.22,.91),bevel=.004)
    b.cyl(0x4F3C29,.045,.64,pivot,seg=16,rot=(0,math.pi/2,0),bevel=0)
    b.cyl(WOOD,.057,.57,(0,.43,.41),seg=16,rot=(0,math.pi/2,0),bevel=.003)
    for i in range(8):b.torus(ROPE,.059,.008,((i-3.5)*.018,.43,.41),seg=14,rot=(0,math.pi/2,0))
    for side in (-1,1):b.beam(WOOD_DARK,(side*.32,.43,.41),(side*.32,.55,.54),.026)
    parts=[(_woodwork(b),(0,0,0))]
    arm=Builder('ArmR')
    arm.beam(0x8C6943,(0,-.15,.6),(0,.4,1.19),.065)
    for t in (.1,.5):
        p=Vector((0,-.15,.6)).lerp(Vector((0,.4,1.19)),t)
        arm.box(IRON,(.08,.08,.032),p,rot=(-.75,0,0),bevel=.002)
    pouch=Vector((0,.56,1.28))
    for side in (-1,1):arm.beam(ROPE,(side*.028,.4,1.19),(side*.075,.56,1.28),.01)
    arm.sphere(LEATHER,.09,pouch,seg=16,scale=(1,.75,.4))
    rock=_tag(arm.sphere(STONE,.065,pouch+Vector((0,0,.042)),seg=12),'Load')
    obj=_morphs(_woodwork(arm),[('Released',{'Load':lambda p:Vector(pivot)+(p-pouch-Vector((0,0,.042)))*.03})])
    launch_points(obj,pouch+Vector((0,0,.075)))
    parts.append((obj,pivot))
    for group,sx,sy in (('WheelFL',-1,-1),('WheelFR',1,-1),('WheelBL',-1,1),('WheelBR',1,1)):
        parts.append(_wheel(group,sx*.35,sy*length*.34,wheel))
    return parts

def sergeant(f):
    return _foot_unit(f,'sergeant',.88,.27)


def chaplain(f):
    return _foot_unit(f,'chaplain',.85,.24)


def naffatun(f):
    return _foot_unit(f,'naffatun',.82,.25)


def _around(pivot, rotation):
    return Matrix.Translation(pivot) @ rotation.to_4x4() @ Matrix.Translation(-Vector(pivot))


def _segment_pose(start,end,next_start,next_end):
    a,b,c,d=map(Vector,(start,end,next_start,next_end))
    rotation=(b-a).rotation_difference(d-c).to_matrix().to_4x4()
    return Matrix.Translation(c) @ rotation @ Matrix.Translation(-a)


def _rowing_elbow(shoulder, hand, side):
    a,b=Vector(shoulder),Vector(hand);delta=b-a
    upper,lower=.165,.155;distance=min(upper+lower-.001,delta.length)
    forward=delta.normalized(); along=(upper*upper-lower*lower+distance*distance)/(2*distance)
    bend=Vector((side,-.25,-.25));bend=(bend-forward*bend.dot(forward)).normalized()
    return a+forward*along+bend*math.sqrt(max(0,upper*upper-along*along))


def _spar(b,color,start,end,width):
    a,z=Vector(start),Vector(end)
    obj=b.cyl(color,width*.5,(z-a).length,(a+z)*.5,seg=8,bevel=0)
    obj.rotation_euler=(z-a).to_track_quat('Z','Y').to_euler()
    return obj


def _boat(barge):
    b=Builder('Body'); length,width=(2.5,1.15) if barge else (1.7,.66)
    stations=[(-.5,.025),(-.46,.31),(-.37,.69),(-.25,.91),(-.1,1),(.12,1),(.3,.89),(.42,.61),(.49,.18),(.5,.09)]
    def sheer(y):return .22+.18*(abs(y)*2)**2
    def hull(y,spread,level,side):
        t=level/6
        return (side*width*.5*spread*(.21+.79*math.sin(t*math.pi/2)),y*length,-.2+t*(.2+sheer(y)))
    for side in (-1,1):
        for row in range(6):
            verts=[]
            for y,spread in stations:
                for level in (row,row+1):verts.append(hull(y,spread,level,side))
            faces=[(i*2,i*2+1,i*2+3,i*2+2) for i in range(len(stations)-1)]
            if side<0:faces=[tuple(reversed(face)) for face in faces]
            inner=[(x-side*.016,y,z+.004) for x,y,z in verts];n=len(verts)
            obj=b.mesh((0x775537,0x8B6846,0x97734E,0x866442)[row%4],verts+inner,
                faces+[tuple(n+j for j in reversed(face)) for face in faces])
            for face in obj.data.polygons:face.use_smooth=True
        for i in range(len(stations)-1):
            ya,a=stations[i];yb,c=stations[i+1]
            _spar(b,WOOD_DARK,(side*width*.5*a,ya*length,sheer(ya)),(side*width*.5*c,yb*length,sheer(yb)),.034)
        for y,spread in stations[2:-2]:
            for row in range(1,6):
                a=Vector(hull(y,spread,row,side));z=Vector(hull(y,spread,row+1,side))
                a.x-=side*.025;z.x-=side*.025
                _spar(b,0x5B4632,a,z,.026)
        for y in (-.35,.32):
            b.cyl(IRON,.012,.016,(side*width*.47,y*length,sheer(y)+.017),seg=8,bevel=0)
    bottom=[hull(y,spread,0,side) for side in (-1,1) for y,spread in stations]
    count=len(stations)
    b.mesh(WOOD_DARK,bottom,[(i,i+1,count+i+1,count+i) for i in range(count-1)])
    for i in range(21):
        y=(-.47+i*.047)*length
        spread=next(a+(c-a)*(y/length-ya)/(yb-ya) for (ya,a),(yb,c) in zip(stations,stations[1:]) if ya<=y/length<=yb)*.94
        b.box((0x90704C,0x9D7E55,0x826340)[i%3],(width*spread,length*.046,.024),(0,y,.12),bevel=.002)
    for y in (-.5,.5):
        _spar(b,WOOD_DARK,(0,y*length,-.12),(0,y*length,sheer(y)+.025),.04)
    mast_y=-length*.18
    mast_top=1.47 if barge else 1.24
    b.cyl(WOOD_DARK,.025,mast_top-.1,(0,mast_y,(mast_top+.1)/2),seg=16,r_top=.017,bevel=0)
    yard_a=Vector((0,-length*.47,mast_top*.56));yard_b=Vector((0,length*.2,mast_top+.06))
    _spar(b,WOOD,yard_a,yard_b,.026)
    corners=[yard_a+Vector((.008,0,-.03)),yard_b+Vector((.008,0,-.03)),Vector((.02,length*.22,.42))]
    verts=[];index={};steps=10
    for i in range(steps+1):
        for j in range(steps+1-i):
            u,v=i/steps,j/steps;point=corners[0]*(1-u-v)+corners[1]*u+corners[2]*v
            point.x+=.035*27*u*v*(1-u-v)
            index[i,j]=len(verts);verts.append(tuple(point))
    faces=[]
    for i in range(steps):
        for j in range(steps-i):
            faces.append((index[i,j],index[i+1,j],index[i,j+1]))
            if i+j<steps-1:faces.append((index[i+1,j],index[i+1,j+1],index[i,j+1]))
    n=len(verts); sail=_tag(b.mesh(0xD5C5A1,verts+verts,faces+[tuple(n+k for k in reversed(face)) for face in faces]),'Sail')
    for face in sail.data.polygons:face.use_smooth=True
    for a,z in ((corners[0],corners[1]),(corners[1],corners[2]),(corners[2],corners[0])):_spar(b,ROPE,a,z,.006)
    for end in ((-width*.45,.22*length,.24),(width*.45,.22*length,.24),(0,-length*.44,.29)):
        _spar(b,ROPE,(0,mast_y,mast_top*.93),end,.006)
    _spar(b,WOOD_DARK,(width*.39,length*.36,.34),(width*.4,length*.59,-.1),.027)
    b.box(0x7D5C39,(.07,.14,.21),(width*.4,length*.56,-.045),rot=(.25,0,0),bevel=.008)
    b.pennant(0,mast_y,mast_top-.06,h=.21)
    rows=(length*.18,) if not barge else (-length*.02,length*.26)
    oars=[];arms=[]
    for row,y in enumerate(rows):
        seat=.27
        b.box(WOOD,(width*.87,.095,.035),(0,y,seat),bevel=.004)
        b.sphere(0xA99D84,.105,(0,y,seat+.16),seg=14,scale=(.84,.66,1.3))
        b.sphere(SKIN,.045,(0,y-.025,seat+.34),seg=14,scale=(.85,.87,1.14))
        b.sphere(SKIN,.015,(0,y-.067,seat+.335),seg=8,scale=(.48,1,.62))
        b.sphere(0xD3C6AA,.047,(0,y-.018,seat+.373),seg=14,scale=(1,1,.52))
        b.box(TINT,(.17,.028,.02),(0,y-.06,seat+.12),bevel=.002)
        for side in (-1,1):
            b.sphere(0x38352F,.005,(side*.02,y-.061,seat+.35),seg=6)
            _animal_bone(b,0x847969,(side*.043,y,seat+.025),(side*.071,y-.14,seat-.015),.035,.028)
            _animal_bone(b,0x847969,(side*.071,y-.14,seat-.015),(side*.065,y-.13,seat-.115),.027,.019)
            b.sphere(LEATHER,.025,(side*.065,y-.155,seat-.115),seg=10,scale=(.8,1.5,.8))
            pivot=Vector((side*width*.49,y+.025,seat+.08))
            handle=pivot+Vector((-side*.23,0,.10))
            tip=pivot+Vector((side*.62,0,-.14))
            group=f'Oar{row}_{side}'
            _tag(_spar(b,0x926F46,handle,tip,.019),group)
            _tag(b.box(0xA07C46,(.24,.075,.015),tip,rot=(0,side*.24,0),bevel=.006),group)
            b.box(WOOD_DARK,(.036,.041,.063),pivot,bevel=.004)
            oars.append((group,side,pivot,handle))
            shoulder=Vector((side*.081,y,seat+.225));elbow=_rowing_elbow(shoulder,handle,side)
            upper=f'Upper{row}_{side}';lower=f'Lower{row}_{side}'
            before=len(b.parts);_animal_bone(b,0xA99D84,shoulder,elbow,.028,.022)
            for obj in b.parts[before:]:_tag(obj,upper)
            before=len(b.parts);_animal_bone(b,SKIN,elbow,handle,.019,.012)
            b.sphere(SKIN,.018,handle,seg=10,scale=(1,1.1,.7))
            for obj in b.parts[before:]:_tag(obj,lower)
            arms.append((upper,lower,side,shoulder,elbow,handle,group))
    net_origin=Vector((width*.26,-length*.22,.15))
    if not barge:
        for i in range(8):
            a=i*math.pi/7
            for j in range(5):
                p=net_origin+Vector((math.cos(a)*.18,(j-2)*.06,math.sin(a)*.07))
                z=net_origin+Vector((math.cos(a)*.18,(j-1)*.06,math.sin(a)*.07))
                _tag(_spar(b,0x827961,p,z,.006),'Net')
        for j in range(6):
            for i in range(7):
                a=i*math.pi/7;z=(i+1)*math.pi/7
                _tag(_spar(b,0x827961,net_origin+Vector((math.cos(a)*.18,(j-2)*.06,math.sin(a)*.07)),
                    net_origin+Vector((math.cos(z)*.18,(j-2)*.06,math.sin(z)*.07)),.006),'Net')
        b.torus(ROPE,.073,.012,(-width*.2,length*.35,.08),seg=18)
        for y in (.29,.39):b.box(WOOD_DARK,(.17,.09,.12),(-width*.2,y*length,.07),bevel=.006)
    poses=[]
    for name,angle,lift in (('Catch',-.38,0),('Drive',.38,0),('Recovery',.38,.35),('Return',-.38,.35)):
        matrices={group:_around(pivot,Matrix.Rotation(side*angle,3,'Z') @ Matrix.Rotation(-side*lift,3,'Y'))
            for group,side,pivot,handle in oars}
        transforms={group:lambda p,matrix=matrix:matrix@p for group,matrix in matrices.items()}
        for upper,lower,side,shoulder,elbow,hand,group in arms:
            next_hand=matrices[group]@hand;next_elbow=_rowing_elbow(shoulder,next_hand,side)
            for tag,matrix in ((upper,_segment_pose(shoulder,elbow,shoulder,next_elbow)),
                (lower,_segment_pose(elbow,hand,next_elbow,next_hand))):
                transforms[tag]=lambda p,matrix=matrix:matrix@p
        poses.append((name,transforms))
    a,z,c=corners;normal=(z-a).cross(c-a);den=normal.length_squared
    def billow(p):
        q=Vector((0,p.y,p.z));v0=z-a;v1=c-a;v2=q-a
        d00=v0.dot(v0);d01=v0.dot(v1);d11=v1.dot(v1);d20=v2.dot(v0);d21=v2.dot(v1)
        div=d00*d11-d01*d01
        u=(d11*d20-d01*d21)/div;v=(d00*d21-d01*d20)/div
        return p+Vector((.16*max(0,27*u*v*(1-u-v)),0,0))
    poses.append(('SailBillow',{'Sail':billow}))
    poses.append(('FishingCast',{'Net':lambda p:net_origin+Vector(((p.x-net_origin.x)*1.7+.37,
        (p.y-net_origin.y)*1.6,(p.z-net_origin.z)*.5-.1))}))
    return [(_morphs(_woodwork(b),poses),(0,0,0))]

def fishing_skiff():
    return _boat(False)


def barge():
    return _boat(True)


BUILDERS = {"ram": ram, "mangonel": mangonel, "fishing_skiff": fishing_skiff, "barge": barge}
for _fn in (peasant, spearman, archer, knight, horse_archer, mamluk, crossbowman, imam, sergeant, chaplain, naffatun):
    for _f in (AY, CR):
        BUILDERS[f"{_fn.__name__}_{_f}"] = (lambda f=_f, fn=_fn: fn(f))
