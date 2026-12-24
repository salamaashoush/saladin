import math

from common import TEAM_CLOTH, TIMBER, TIMBER_DARK
from fortifications import Fortress


LINEN = 0xAC986D
IRON = 0x4A4D52


def _box(f, color, size, location, bevel=.003, rot=None):
    obj=f.b.box(color,size,location,rot=rot,bevel=bevel)
    if bevel:obj.modifiers['bevel'].segments=1
    return obj


def _sheet(f,color,vertices,faces,thickness=.003):
    # Blender conversion collapses coincident reversed faces; separated skins survive game backface culling.
    from mathutils import Vector
    upper=[]
    edges={}
    for face in faces:
        a,b,c=(Vector(vertices[i]) for i in face[:3])
        if (b-a).cross(c-a).z<0:face=tuple(reversed(face))
        upper.append(face)
        for a,b in zip(face,face[1:]+face[:1]):
            key=tuple(sorted((a,b)))
            if key in edges:del edges[key]
            else:edges[key]=(a,b)
    n=len(vertices)
    polygons=upper+[tuple(i+n for i in reversed(face)) for face in upper]
    polygons.extend((b,a,a+n,b+n) for a,b in edges.values())
    f.b.mesh(color,vertices+[(x,y,z-thickness) for x,y,z in vertices],polygons)


def _room(f, cx, cy, width, depth, top, floor=.055, door=.42, vents=False):
    x0,x1=cx-width/2,cx+width/2;y0,y1=cy-depth/2,cy+depth/2
    holes=[(width/2,door,floor,.82,'pointed' if f.faction=='ayyubid' else 'round')] if door else []
    f.wall((x0,y0),(x1,y0),top,.095,floor,holes,course=.13)
    for a,z in (((x1,y0),(x1,y1)),((x1,y1),(x0,y1)),((x0,y1),(x0,y0))):
        span=math.dist(a,z)
        openings=[(span*.5,.075,top-.27,.14,None)] if vents else []
        f.wall(a,z,top,.095,floor,openings,course=.13)
    _box(f,0x8C826D,(width-.1,depth-.1,.035),(cx,cy,floor-.018),0)


def _door(f, x, y, floor, width=.38, height=.74):
    _box(f,TIMBER_DARK,(width,.012,height),(x,y+.015,floor+height/2),0)
    for i in range(6):
        _box(f,TIMBER,(width/6-.003,.025,height),(x-width/2+(i+.5)*width/6,y,floor+height/2))
    for z in (.16,.46):
        _box(f,IRON,(width*.84,.018,.016),(x,y-.018,floor+z),0)
    f.b.torus(IRON,.017,.004,(x+width*.28,y-.033,floor+.32),seg=10,rot=(math.pi/2,0,0))


def _flat_roof(f,cx,cy,width,depth,z):
    _box(f,0xA3977D,(width,depth,.045),(cx,cy,z),.005)
    for x in (cx-width/2+.027,cx+width/2-.027):
        _box(f,f.stone,(.055,depth,.13),(x,cy,z+.075))
    for y in (cy-depth/2+.027,cy+depth/2-.027):
        _box(f,f.stone,(width-.1,.055,.13),(cx,y,z+.075))
    for x in (cx-width*.3,cx+width*.3):
        _box(f,TIMBER_DARK,(.06,.09,.025),(x,cy-depth/2-.018,z+.02),0)


def _gable(f,cx,cy,width,depth,z,rise=.32):
    wood=0x795537
    f.b.mesh(f.stone,[(cx-width/2,cy-depth/2,z),(cx+width/2,cy-depth/2,z),(cx,cy-depth/2,z+rise),
        (cx-width/2,cy+depth/2,z),(cx+width/2,cy+depth/2,z),(cx,cy+depth/2,z+rise)],
        [(0,1,2),(5,4,3)])
    for side in (-1,1):
        _sheet(f,wood,[(cx,cy-depth/2-.025,z+rise),(cx+side*width/2,cy-depth/2-.025,z),
            (cx+side*width/2,cy+depth/2+.025,z),(cx,cy+depth/2+.025,z+rise)],
            [(0,1,2,3)],.018)
        for row in range(5):
            t0=row/5;t1=(row+1)/5
            for col in range(12):
                ya=cy-depth/2+col*depth/12+.002;yb=ya+depth/12-.004
                xa=cx+side*width*.5*t0;xb=cx+side*width*.5*t1
                za=z+rise*(1-t0)+.011;zb=z+rise*(1-t1)+.009
                color=(0x8E7660,0x907A64,0x927C66)[(row+col*3)%3]
                _sheet(f,color,[(xa,ya,za),(xb,ya,zb),(xb,yb,zb),(xa,yb,za)],[(0,1,2,3)])
        f.b.beam(TIMBER_DARK,(cx,cy-depth/2-.027,z+rise),(cx+side*width/2,cy-depth/2-.027,z),.026)
    f.b.cyl(0x947C60,.025,depth+.035,(cx,cy,z+rise+.016),seg=12,rot=(math.pi/2,0,0),bevel=0)


def _vault(f,cx,cy,width,depth,z,rise):
    vertices=[]
    for y in (cy-depth/2,cy+depth/2):
        for i in range(33):
            angle=math.pi*i/32
            vertices.append((cx-math.cos(angle)*width/2,y,z+math.sin(angle)*rise))
    faces=[(i,i+1,i+34,i+33) for i in range(32)]
    obj=f.b.mesh(0xB0A38A,vertices,faces)
    for face in obj.data.polygons:face.use_smooth=True
    f.b.mesh(f.stone,vertices,[(tuple(range(32,-1,-1))),(tuple(range(33,66)))])
    for y in (cy-depth/2-.003,cy+depth/2+.003):
        band=[]
        for i in range(25):
            a=math.pi*i/24
            for outward in (0,.023):
                band.append((cx-math.cos(a)*(width/2+outward),y,z+math.sin(a)*(rise+outward)))
        f.b.mesh(f.coping,band,[(i*2,i*2+1,i*2+3,i*2+2) for i in range(24)])


def _awning(f,x0,x1,y0,y1,front,back,trim=True):
    verts=[]
    for i in range(13):
        u=i/12;x=x0+(x1-x0)*u
        for j in range(7):
            v=j/6;y=y0+(y1-y0)*v
            sag=.055*math.sin(math.pi*u)*math.sin(math.pi*v)
            verts.append((x,y,front*(1-v)+back*v-sag))
    for i in range(12):
        color=TEAM_CLOTH if trim and i in (0,11) else (0xB8B8A0 if i%3==0 else LINEN)
        faces=[]
        for j in range(6):
            a=i*7+j;faces.append((a,a+1,a+8,a+7))
        _sheet(f,color,verts,faces)
    for x in (x0,x1):
        f.b.beam(TIMBER_DARK,(x,y0,.04),(x,y0,front+.035),.038)
        f.b.beam(TIMBER_DARK,(x,y0,front),(x,y1,back),.035)
        f.b.beam(TIMBER,(x,y0,.65*front),(x,y0+(y1-y0)*.23,front+(back-front)*.23),.026)
    f.b.beam(TIMBER_DARK,(x0,y0,front),(x1,y0,front),.03)


def _jar(f,x,y,z,r=.1,h=.25):
    f.b.lathe(0x997451,[(0,0),(r*.66,0),(r*.95,h*.16),(r,h*.45),(r*.83,h*.72),
        (r*.42,h*.87),(r*.45,h),(r*.33,h),(r*.32,h*.87),(r*.7,h*.66),(r*.76,h*.25),(0,h*.13)],
        (x,y,z),seg=16,closed=True)
    for side in (-1,1):
        f.b.torus(0x997451,r*.3,r*.085,(x+side*r*.74,y,z+h*.76),seg=10,rot=(math.pi/2,0,0))


def _sack(f,x,y,z,r=.1,h=.22):
    f.b.lathe(LINEN,[(0,0),(r*.7,.01),(r,h*.25),(r*.95,h*.64),(r*.6,h*.87),
        (r*.35,h*.9),(r*.42,h),(0,h*.95)],(x,y,z),seg=12,closed=True)
    f.b.torus(TIMBER_DARK,r*.35,.004,(x,y,z+h*.89),seg=12)


def _crate(f,x,y,z,w=.3,d=.25,h=.26):
    for row in range(3):
        zz=z+(row+.5)*h/3
        for yy in (y-d/2,y+d/2):_box(f,TIMBER,(w,.018,h/3-.005),(x,yy,zz),.001)
        for xx in (x-w/2,x+w/2):_box(f,0x795537,(.018,d,h/3-.005),(xx,y,zz),.001)
    for xx in (x-w*.42,x+w*.42):
        for yy in (y-d/2-.007,y+d/2+.007):_box(f,TIMBER_DARK,(.025,.026,h),(xx,yy,z+h/2),0)
    _box(f,TIMBER,(w-.02,d-.02,.02),(x,y,z+.01),0)


def _badge(f,x,y,z):
    _box(f,TIMBER_DARK,(.20,.025,.20),(x,y,z),.002)
    f.b.mesh(TEAM_CLOTH,[(x-.07,y-.015,z+.075),(x+.07,y-.015,z+.075),
        (x+.065,y-.02,z-.06),(x,y-.022,z-.09),(x-.065,y-.02,z-.06)],[(0,4,3,2,1)])


def house(faction):
    f=Fortress('house_'+faction,faction)
    if faction=='ayyubid':
        _room(f,-.24,.20,1.22,1.32,1.03,vents=True)
        _door(f,-.24,-.385,.055)
        _flat_roof(f,-.24,.20,1.34,1.44,1.045)
        for i in range(8):
            h=(i+1)*.126
            _box(f,f.stone,(.31,.167,h),(.63,-.64+i*.168,h/2),.003)
        f.b.beam(TIMBER_DARK,(.82,-.72,.4),(.82,.64,1.4),.026)
        for i in (0,2,5,7):
            y=-.64+i*.168
            f.b.beam(TIMBER_DARK,(.82,y,(i+1)*.126),(.82,y,.4+(y+.72)/1.36),.018)
        _awning(f,-.81,.23,-.83,-.44,.88,.98)
        _jar(f,-.55,.6,1.068,.08,.2)
        _badge(f,.17,-.515,.63)
        f.wall((-.86,-.93),(.15,-.93),.19,depth=.07,base=.015,course=.09)
    else:
        _room(f,0,.18,1.56,1.32,1.0,vents=True)
        _door(f,0,-.41,.055)
        _gable(f,0,.18,1.76,1.48,1.015,.40)
        for x in (-.77,.77):
            _box(f,TIMBER_DARK,(.045,.055,.97),(x,-.50,.53),0)
        _awning(f,-.38,.38,-.88,-.5,.87,.96)
        _jar(f,.58,-.71,.025,.1,.28)
        _badge(f,-.51,-.515,.65)
    _box(f,f.coping,(.5,.22,.035),(-.24 if faction=='ayyubid' else 0,-.52,.027),.003)
    return f.finish()


def granary(faction):
    f=Fortress('granary_'+faction,faction)
    _box(f,f.mortar,(1.78,1.23,.18),(0,.26,.09),.007)
    _room(f,0,.26,1.68,1.16,1.24,floor=.20,door=.49,vents=True)
    _door(f,0,-.25,.20,.45,.74)
    if faction=='ayyubid':_vault(f,0,.26,1.83,1.31,1.245,.39)
    else:_gable(f,0,.26,1.84,1.30,1.255,.33)
    _awning(f,-.83,.83,-.89,-.34,.92,1.11)
    for i in range(3):_box(f,f.stone,(.58,.14,(i+1)*.065),(0,-.66+i*.14,(i+1)*.0325),.002)
    for x,y,h in ((-.57,-.60,.29),(-.69,-.77,.21),(.6,-.58,.3),(.43,-.71,.23)):
        _sack(f,x,y,.035,.11,h)
    for side in (-1,1):
        for i in range(4):
            _box(f,TIMBER_DARK,(.022,.13,.13),(side*(.29+i*.105),-.382,1.065),0)
    _badge(f,.56,-.39,.72)
    return f.finish()


def storehouse(faction):
    f=Fortress('storehouse_'+faction,faction)
    _box(f,f.mortar,(1.85,1.86,.04),(0,0,.02),.003)
    f.wall((-.86,-.83),(-.86,.82),1.04,.1,course=.14)
    f.wall((-.86,.82),(.86,.82),1.04,.1,course=.14)
    f.wall((.86,.82),(.86,-.83),1.04,.1,course=.14)
    for x in (-.73,0,.73):
        f.b.beam(TIMBER_DARK,(x,-.74,.04),(x,-.74,1.04),.057)
        for side in (-1,1):f.b.beam(TIMBER,(x,-.74,.78),(x+side*.18,-.74,1.02),.033)
    if faction=='ayyubid':
        _flat_roof(f,0,.10,1.89,1.61,1.06)
    else:_gable(f,0,.1,1.91,1.63,1.055,.30)
    for x in (-.48,.43):
        _crate(f,x,.44,.05,.47,.40,.35)
        _crate(f,x+.04,.44,.40,.35,.32,.27)
    for i in range(5):
        f.b.cyl(TIMBER,.032,.72,(-.49+i*.065,-.27,.082),seg=10,rot=(math.pi/2,0,0),bevel=0)
    _crate(f,.46,-.48,.05,.33,.35,.29)
    _jar(f,.58,.03,.05,.13,.34)
    _badge(f,.01,-.78,.87)
    return f.finish()


def market(faction):
    f=Fortress('market_'+faction,faction)
    for side in (-1,1):
        x=side*.57
        f.wall((x-.29,.84),(x+.29,.84),1.10,.085,base=.03,course=.14)
        if faction=='ayyubid':
            _awning(f,x-.32,x+.32,-.83,.79,.99,1.17)
        else:
            _awning(f,x-.32,x+.32,-.83,.15,.97,1.24)
            _awning(f,x-.32,x+.32,.79,.15,1.06,1.24)
        _crate(f,x,.43,.02,.50,.36,.40)
        _box(f,TIMBER,(.57,.41,.033),(x,.43,.44))
        for j in range(3):
            _box(f,TIMBER_DARK,(.018,.36,.07),(x-.26+j*.26,.43,.49),0)
        for xx in (x-.13,x+.13):
            for yy in (.34,.47):
                f.b.sphere(0x9F8A51 if side<0 else 0x857445,.055,(xx,yy,.49),seg=10,scale=(1,1,.72))
        _sack(f,x,-.64,.015,.12,.26)
        _jar(f,x,-.23,.02,.10,.27)
    f.b.beam(TIMBER_DARK,(-.88,.77,1.18),(.88,.77,1.18),.043)
    _badge(f,0,.735,1.08)
    f.b.beam(IRON,(.53,.40,.49),(.53,.40,.82),.012)
    f.b.beam(IRON,(.35,.40,.80),(.71,.40,.80),.014)
    for x in (.36,.70):
        for dx in (-.035,.035):f.b.beam(LINEN,(x,.40,.79),(x+dx,.40,.67),.004)
        f.b.lathe(0x907C51,[(0,0),(.065,.025),(.068,.032),(0,.01)],(x,.40,.635),seg=12,closed=True)
    return f.finish()


def farm(faction):
    f=Fortress('farm_'+faction,faction)
    earth=0x766B51 if faction=='ayyubid' else 0x6F6950
    for row in range(5):
        y=-.632+row*.316
        f.b.mesh(earth,[(-.9,y-.035,.009),(.9,y-.035,.009),(.9,y,.027),(-.9,y,.027),
            (-.9,y+.035,.009),(.9,y+.035,.009)],[(0,1,2,3),(3,2,5,4)])
    for y in (-.86,-.78):
        _box(f,f.stone if faction=='ayyubid' else TIMBER_DARK,(1.83,.027,.045),(0,y,.023),.002)
    _box(f,0x665F45,(1.82,.05,.009),(0,-.82,.007),0)
    for x in (-.86,.86):
        f.b.beam(TIMBER_DARK,(x,-.86,.015),(x,-.86,.25),.025)
    _box(f,TIMBER,(.15,.035,.10),(-.78,-.82,.095),0)
    f.b.beam(TIMBER_DARK,(-.78,-.82,.09),(-.78,-.82,.29),.012)
    for x in (-.71,-.23):
        f.b.beam(TIMBER_DARK,(x,.82,.015),(x,.82,.47),.027)
    f.b.beam(TIMBER,(-.74,.82,.38),(-.19,.82,.38),.028)
    if faction=='ayyubid':_awning(f,-.78,-.18,.74,.94,.48,.53,trim=False)
    else:
        for i in range(8):
            _box(f,TIMBER,(.074,.22,.018),(-.742+i*.075,.84,.50),.001,rot=(.20,0,0))
    for i in range(3):
        x=-.64+i*.16
        f.b.beam(TIMBER,(x,.87,.035),(x-.035,.835,.36),.012)
        _box(f,IRON,(.07,.025,.015),(x,.87,.045),0)
    _jar(f,-.36,.855,.02,.043,.13)
    for i in range(3):
        _box(f,TIMBER,(.21,.018,.045),(.54,.80+i*.035,.025),.001)
    _badge(f,.78,.86,.16)
    return f.finish()
