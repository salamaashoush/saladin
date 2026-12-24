import math

from mathutils import Matrix, Vector

from common import Builder, launch_sites


def _shade(color, value):
    return sum(min(255,max(0,round(((color >> bit) & 255)*value))) << bit for bit in (16,8,0))


class Fortress:
    def __init__(self, name, faction):
        self.b=Builder(name)
        self.faction=faction
        self.stone=0xADA28D if faction=='ayyubid' else 0xA2A194
        self.mortar=0x787363 if faction=='ayyubid' else 0x74756C
        self.coping=_shade(self.stone,1.045)
        self.blocks={}
        self.launch=[]

    def mesh(self,color,vertices,faces):
        stored,polygons=self.blocks.setdefault(color,([],[]))
        offset=len(stored);stored.extend(vertices)
        polygons.extend(tuple(offset+i for i in face) for face in faces)

    def stone_face(self, a, z, bottom, top, outward, salt=0):
        a,z,outward=Vector(a),Vector(z),Vector(outward)
        length=(z-a).length
        if length<.025 or top-bottom<.025:return
        along=(z-a).normalized()
        edge=.004
        corners=[a+Vector((0,0,bottom)),z+Vector((0,0,bottom)),z+Vector((0,0,top)),a+Vector((0,0,top))]
        inner=[corners[0]+along*edge+Vector((0,0,edge)),corners[1]-along*edge+Vector((0,0,edge)),
            corners[2]-along*edge-Vector((0,0,edge)),corners[3]+along*edge-Vector((0,0,edge))]
        vertices=[tuple(p+outward*.002) for p in corners]+[tuple(p+outward*.006) for p in inner]
        grain=.988+((salt*37+round(a.x*241)+round(a.y*193))%5)*.004
        damp=.035*math.exp(-bottom/.38)
        streak=.018*max(0,math.sin(a.x*2.6+a.y*.7)+math.sin(a.y*2.2-a.x*.45)*.35)
        variation=grain*(1-damp-streak)
        self.mesh(_shade(self.stone,variation),vertices,[(4,5,6,7),(0,1,5,4),(1,2,6,5),(2,3,7,6),(3,0,4,7)])

    def box(self,size,location,color=None,angle=0,bevel=.002):
        obj=self.b.box(self.stone if color is None else color,size,location,rot=(0,0,angle),bevel=bevel)
        if bevel>0:obj.modifiers['bevel'].segments=1
        return obj

    @staticmethod
    def arch_height(hole, x):
        centre,width,bottom,height,shape=hole
        if shape is None:return bottom+height
        t=min(1,abs((x-centre)/(width*.5)))
        rise=width*(.68 if shape=='pointed' else .5)
        curve=math.sqrt(max(0,4-(t+1)**2))/math.sqrt(3) if shape=='pointed' else math.sqrt(max(0,1-t*t))
        return bottom+height-rise+rise*curve

    def wall(self,start,end,top,depth=.18,base=.035,holes=(),inside=True,course=.125):
        a,z=Vector((*start,0)),Vector((*end,0));along=(z-a).normalized();length=(z-a).length
        outward=Vector((along.y,-along.x,0));angle=math.atan2(along.y,along.x)
        def point(x,y,h):return tuple(a+along*x+outward*(-y)+Vector((0,0,h)))
        def piece(lo,hi,low_left,low_right,high_left=top,high_right=top):
            if hi-lo<1e-5:return
            vertices=[point(x,y,h) for y in (-depth*.5,depth*.5)
                for x,h in ((lo,low_left),(hi,low_right),(hi,high_right),(lo,high_left))]
            self.mesh(self.stone,vertices,[(0,1,2,3),(7,6,5,4),(0,4,5,1),(1,5,6,2),(2,6,7,3),(3,7,4,0)])
        cuts={0,length}
        for hole in holes:
            centre,width,_,_,shape=hole
            steps=12 if shape else 1
            cuts.update(centre-width*.5+width*i/steps for i in range(steps+1))
        cuts=sorted(cuts)
        for lo,hi in zip(cuts,cuts[1:]):
            middle=(lo+hi)*.5;lower_left=lower_right=base
            for hole in sorted((hole for hole in holes if abs(middle-hole[0])<hole[1]*.5),key=lambda hole:hole[2]):
                floor=hole[2]
                if floor>max(lower_left,lower_right):piece(lo,hi,lower_left,lower_right,floor,floor)
                lower_left=self.arch_height(hole,lo);lower_right=self.arch_height(hole,hi)
            if top>max(lower_left,lower_right):piece(lo,hi,lower_left,lower_right)
        for hole in holes:
            centre,width,bottom,height,shape=hole;lo,hi=centre-width*.5,centre+width*.5
            if width<=.15:
                for side in (-1,1):
                    self.box((.033,depth+.005,height+.028),point(centre+side*(width*.5+.017),0,bottom+height*.5),
                        _shade(self.stone,1.015),angle,.001)
            if width>.15:
                spring=bottom+height-width*(.68 if shape=='pointed' else .5) if shape else bottom+height
                for side in (-1,1):
                    count=max(1,round((spring-bottom)/course))
                    for i in range(count):
                        h=(spring-bottom)/count
                        self.box((.059,depth+.018,h-.004),point(centre+side*(width*.5+.030),0,bottom+(i+.5)*h),
                            _shade(self.stone,.97+(i%3)*.025),angle,0)
                if shape:
                    for i in range(12):
                        x0=lo+width*i/12;x1=lo+width*(i+1)/12
                        p0=Vector((x0,self.arch_height(hole,x0)));p1=Vector((x1,self.arch_height(hole,x1)))
                        normal=Vector((-(p1.y-p0.y),p1.x-p0.x)).normalized()*.065
                        v=[point(p.x,-depth*.5-.012,p.y) for p in (p0,p1,p1+normal,p0+normal)]
                        v += [point(p.x,depth*.5+.004,p.y) for p in (p0,p1,p1+normal,p0+normal)]
                        self.mesh(_shade(self.stone,.96+i%4*.018),v,[(0,1,2,3),(7,6,5,4),(0,4,5,1),(1,5,6,2),(2,6,7,3),(3,7,4,0)])
        if depth>=.18:
            ends={0,length}
            for centre,width,bottom,_,_ in holes:
                if bottom<.28:ends.update((centre-width*.5,centre+width*.5))
            ends=sorted(ends)
            for lo,hi in zip(ends,ends[1:]):
                if any(abs((lo+hi)*.5-centre)<width*.5 and bottom<.28 for centre,width,bottom,_,_ in holes):continue
                vertices=[point(x,y,h) for h,thick in ((base,depth+.046),(.27,depth))
                    for x,y in ((lo,-thick*.5),(hi,-thick*.5),(hi,thick*.5),(lo,thick*.5))]
                self.mesh(_shade(self.stone,.95),vertices,[(0,3,2,1),(4,5,6,7),(0,1,5,4),(1,2,6,5),(2,3,7,6),(3,0,4,7)])
        rows=max(1,round((top-base)/course));step=(top-base)/rows
        for face in (-1,1) if inside else (-1,):
            normal=outward*(-face)
            for row in range(rows):
                bottom=base+row*step+.003;upper=base+(row+1)*step-.003
                if depth>=.18 and upper<.27:continue
                brick=.225;offset=.112 if row%2 else 0
                for col in range(math.ceil((length+offset)/brick)):
                    lo=max(.003,col*brick-offset+.004);hi=min(length-.003,(col+1)*brick-offset-.004)
                    if hi<=lo:continue
                    if any(hi>cx-w*.5-.065 and lo<cx+w*.5+.065 and upper>floor-.012
                        and bottom<self.arch_height(hole,max(cx-w*.5,min(cx+w*.5,(lo+hi)*.5)))+.065
                        for hole in holes for cx,w,floor,_,shape in (hole,) if shape):continue
                    rectangles=[(lo,hi,bottom,upper)]
                    for centre,width,floor,height,shape in holes:
                        if shape:continue
                        cut_left=centre-width*.5-.035;cut_right=centre+width*.5+.035
                        cut_low=floor-.014;cut_high=floor+height+.014
                        clipped=[]
                        for left,right,low,high in rectangles:
                            if left>=cut_right or right<=cut_left or low>=cut_high or high<=cut_low:
                                clipped.append((left,right,low,high));continue
                            if left<cut_left:clipped.append((left,cut_left,low,high))
                            if right>cut_right:clipped.append((cut_right,right,low,high))
                            mid_left=max(left,cut_left);mid_right=min(right,cut_right)
                            if low<cut_low:clipped.append((mid_left,mid_right,low,cut_low))
                            if high>cut_high:clipped.append((mid_left,mid_right,cut_high,high))
                        rectangles=clipped
                    for left,right,low,high in rectangles:
                        p0=Vector(point(left,face*depth*.5,0));p1=Vector(point(right,face*depth*.5,0))
                        if face==1:p0,p1=p1,p0
                        self.stone_face(p0,p1,low,high,normal,col+row*17)

    def parapet(self,start,end,floor,depth=.085,merlon=.18,spacing=.235):
        a,z=Vector((*start,0)),Vector((*end,0));length=(z-a).length;along=(z-a).normalized()
        angle=math.atan2(along.y,along.x)
        self.box((length,depth,.145),tuple((a+z)*.5+Vector((0,0,floor+.0725))),self.stone,angle,.002)
        count=max(2,round(length/spacing))
        for i in range(count):
            p=a+along*((i+.5)*length/count)
            width=min(.135,length/count*.58)
            self.box((width,depth+.01,merlon),tuple(p+Vector((0,0,floor+.145+merlon*.5))),
                _shade(self.stone,.98+(i%3)*.014),angle,.002)
            self.box((width+.009,depth+.018,.025),tuple(p+Vector((0,0,floor+.145+merlon+.008))),self.coping,angle,0)

    def terrace(self,cx,cy,width,depth,height,open_side=None):
        self.box((width,depth,.045),(cx,cy,height-.022),0x8C826D)
        corners=[(cx-width*.5,cy-depth*.5),(cx+width*.5,cy-depth*.5),(cx+width*.5,cy+depth*.5),(cx-width*.5,cy+depth*.5)]
        for i,(a,z) in enumerate(zip(corners,corners[1:]+corners[:1])):
            if i!=open_side:self.parapet(a,z,height)

    def square_tower(self,cx,cy,width,depth,height,door=False):
        corners=[(cx-width*.5,cy-depth*.5),(cx+width*.5,cy-depth*.5),(cx+width*.5,cy+depth*.5),(cx-width*.5,cy+depth*.5)]
        for i,(a,z) in enumerate(zip(corners,corners[1:]+corners[:1])):
            span=math.dist(a,z)
            holes=[(span*.5,.028,height*.47,.29,None)]
            if height>2.2:holes.append((span*.5,.028,height*.74,.27,None))
            if door and i==2:holes=[(span*.5,.27,.04,.74,'pointed')]
            self.wall(a,z,height,depth=.105,holes=holes,inside=False)
        self.terrace(cx,cy,width+.015,depth+.015,height)
        self.launch.extend([(cx-width*.5,cy,height*.47+.16),(cx+width*.5,cy,height*.47+.16),
            (cx,cy-depth*.5,height*.47+.16),(cx,cy+depth*.5,height*.47+.16)])

    def round_tower(self,cx,cy,radius,height):
        self.b.cyl(self.mortar,radius+.04,.27,(cx,cy,.135),seg=48,r_top=radius,bevel=0)
        angles={i*math.tau/48 for i in range(48)}
        for i in range(4):
            a=i*math.pi/2
            angles.update(((a-.045)%math.tau,(a+.045)%math.tau))
        angles=sorted(angles);levels=[.265,height*.48,height*.48+.28,height-.015]
        vertices=[];faces=[];smooth=[]
        n=len(angles)
        for radius_here in (radius,radius-.09):
            for level in levels:
                vertices.extend((cx+math.cos(a)*radius_here,cy+math.sin(a)*radius_here,level) for a in angles)
        for layer in range(2):
            for row in range(len(levels)-1):
                for i,a in enumerate(angles):
                    j=(i+1)%n;middle=(a+((angles[j]-a)%math.tau)*.5)%math.tau
                    opening=abs((middle+math.pi/4)%(math.pi/2)-math.pi/4)<.04499 and row==1
                    offset=layer*n*len(levels);quad=(offset+row*n+i,offset+row*n+j,offset+(row+1)*n+j,offset+(row+1)*n+i)
                    if not opening:
                        faces.append(quad if layer==0 else tuple(reversed(quad)));smooth.append(len(faces)-1)
                    elif layer==0:
                        inner=n*len(levels)
                        for left,right in zip(quad,quad[1:]+quad[:1]):
                            base=len(vertices);vertices.extend((vertices[left],vertices[right],vertices[right+inner],vertices[left+inner]))
                            faces.append((base,base+1,base+2,base+3))
        obj=self.b.mesh(self.stone,vertices,faces)
        for i in smooth:obj.data.polygons[i].use_smooth=True
        rows=max(1,round((height-.27)/.125))
        for row in range(rows):
            lower=.27+(height-.27)*row/rows+.003;upper=.27+(height-.27)*(row+1)/rows-.003
            segments=round(math.tau*radius/.2)
            for col in range(segments):
                a=(col+(row%2)*.5)*math.tau/segments+.01;z=a+math.tau/segments-.02
                mid=(a+z)*.5
                if abs((mid+math.pi/4)%(math.pi/2)-math.pi/4)<.18 and lower<height*.48+.30 and upper>height*.48-.02:continue
                vertices=[(cx+math.cos(t)*(radius+.005),cy+math.sin(t)*(radius+.005),h)
                    for h in (lower,upper) for t in [a+(z-a)*i/3 for i in range(4)]]
                self.mesh(_shade(self.stone,(.99+(col*7+row*3)%4*.004)*(1-.03*math.exp(-lower/.38)-.014*max(0,math.sin(mid*3+.4)))),vertices,
                    [(i,i+1,i+5,i+4) for i in range(3)])
        self.b.cyl(0x8C826D,radius-.055,.035,(cx,cy,height-.025),seg=48,bevel=0)
        self.b.lathe(self.stone,[(radius-.075,height-.025),(radius+.012,height-.025),
            (radius+.012,height+.145),(radius-.075,height+.145)],(cx,cy,0),seg=48,closed=True,sharp_rings=(0,1,2,3))
        for i in range(10):
            a=i*math.tau/10;half=.16/radius*.5
            v=[(cx+math.cos(t)*r,cy+math.sin(t)*r,z) for z in (height+.14,height+.34)
                for r,t in ((radius-.075,a-half),(radius+.015,a-half),(radius+.015,a+half),(radius-.075,a+half))]
            self.mesh(_shade(self.stone,.98+i%3*.015),v,[(0,3,2,1),(4,5,6,7),(0,1,5,4),(1,2,6,5),(2,3,7,6),(3,0,4,7)])
        self.launch.extend([(cx+math.cos(i*math.pi/2)*radius,cy+math.sin(i*math.pi/2)*radius,height*.48+.15) for i in range(4)])

    def stair(self,start,end,width,rise,base=.035):
        a,z=Vector((*start,0)),Vector((*end,0));length=(z-a).length;along=(z-a).normalized();angle=math.atan2(along.y,along.x)
        count=max(3,round(rise/.075))
        for i in range(count):
            h=rise*(i+1)/count;point=a+along*((i+.5)*length/count)+Vector((0,0,base+h*.5))
            self.box((length/count+.003,width,h),tuple(point),_shade(self.stone,.96+i%4*.012),angle,.001)

    def banner(self,x,y,z,height=.5):
        self.b.cyl(0x5A3A22,.012,height,(x,y,z+height*.5),seg=10,bevel=0)
        vertices=[]
        for i in range(7):
            t=i/6;vertices.extend(((x+t*.28,y+math.sin(t*math.tau)*.02,z+height-.04-t*.016),
                (x+t*.28,y+math.sin(t*math.tau)*.02,z+height-.2+t*.025)))
        faces=[(i*2,i*2+1,i*2+3,i*2+2) for i in range(6)];n=len(vertices)
        self.b.mesh(0xFFFFFF,vertices+vertices,faces+[tuple(n+j for j in reversed(face)) for face in faces])

    def door(self,x,y,bottom,width,height,angle=0):
        for side in (-1,1):
            for i in range(4):
                px=side*(width*.5-(i+.5)*width/8)
                self.b.box(0x5A3A22,(width/8-.004,.032,height),(x+px,y+.025,bottom+height*.5),rot=(0,0,angle),bevel=.002)
            for z in (.18,.56):self.b.box(0x4A4D52,(width*.43,.037,.018),(x+side*width*.25,y+.004,bottom+z*height),bevel=0)

    def finish(self):
        for color,(vertices,faces) in self.blocks.items():self.b.mesh(color,vertices,faces)
        model=self.b.join(subdivide=0)
        launch_sites(model,self.launch)
        return model


def keep(faction):
    f=Fortress('keep_'+faction,faction)
    f.box((2.94,2.94,.045),(0,0,.0225),f.mortar,.0,0)
    for row in range(1,10):
        for col in range(1,9):
            x=-1.35+(col+.5)*.27;y=-1.35+(row+.5)*.245
            f.box((.261,.236,.018),(x,y,.051),_shade(f.stone,.78+(row*7+col*3)%7*.013),bevel=0)
    if faction=='ayyubid':
        f.wall((-.71,-1.34),(.62,-1.34),1.30,depth=.2,holes=[(.44,.44,.045,.87,'pointed')])
        f.wall((1.32,-.64),(1.32,.67),1.36,depth=.18,holes=[(.40,.029,.91,.30,None),(.95,.029,.91,.30,None)])
        f.wall((.70,1.32),(-1.32,1.32),1.63,depth=.18)
        f.wall((-1.32,1.32),(-1.32,-.63),1.36,depth=.18)
        f.square_tower(-1.04,-1.015,.65,.77,1.98)
        f.square_tower(.97,-1.02,.69,.76,2.20)
        f.square_tower(1.025,1.01,.64,.69,2.36)
        f.wall((-.57,-.87),(.51,-.87),1.31,depth=.12,holes=[(.79,.35,.045,.83,'pointed')])
        f.box((1.12,.35,.055),(-.02,-1.08,1.33),0x8C826D)
        f.door(-.27,-1.245,.045,.42,.75)
        f.wall((-.93,.75),(.64,.75),1.24,depth=.14,holes=[(.30,.30,.08,.77,'pointed'),(.81,.30,.08,.77,'pointed'),(1.31,.30,.08,.77,'pointed')])
        f.box((1.72,.51,.06),(-.15,1.025,1.27),0xA79A7C)
        f.parapet((-.98,.72),(.69,.72),1.30,merlon=.12)
        f.wall((-.78,-.47),(-.78,.68),1.13,depth=.13,holes=[(.33,.30,.07,.76,'pointed'),(.85,.30,.07,.76,'pointed')])
        f.box((.48,1.3,.055),(-1.035,.12,1.16),0xA79A7C)
        f.parapet((-1.30,-.64),(-1.30,.70),1.36)
        f.parapet((1.32,-.61),(1.32,.63),1.36)
        f.parapet((.64,1.32),(-1.30,1.32),1.63)
        f.stair((.67,-.63),(.67,.62),.28,1.43)
        f.banner(.94,-1.02,2.54,.47)
        f.banner(1.025,1.01,2.69,.45)
    else:
        f.wall((-.72,-1.25),(.72,-1.25),1.22,depth=.22,holes=[(.72,.47,.05,.84,'round')])
        f.wall((1.30,-.75),(1.30,1.30),1.45,depth=.20,holes=[(1.05,.029,.86,.29,None)])
        f.wall((1.30,1.30),(-1.30,1.30),1.54,depth=.20)
        f.wall((-1.30,1.30),(-1.30,-.75),1.49,depth=.20,holes=[(1.04,.029,.91,.29,None)])
        f.round_tower(-1.01,-1.02,.405,1.79)
        f.round_tower(1.00,-1.02,.414,1.97)
        f.square_tower(-.66,.96,1.11,.77,2.48,door=True)
        f.wall((.01,.67),(1.21,.67),1.19,depth=.14,holes=[(.30,.30,.07,.78,'round'),(.89,.30,.07,.78,'round')])
        f.box((1.23,.58,.04),(.615,.98,1.20),0x77705E)
        f.b.prism(0x696252,1.30,.64,.28,(.615,.97,1.21),bevel=.004)
        f.parapet((-.57,-1.25),(.55,-1.25),1.22)
        f.parapet((1.30,-.59),(1.30,1.24),1.45)
        f.parapet((-1.30,1.25),(-1.30,-.60),1.49)
        f.parapet((1.20,1.30),(-.04,1.30),1.54)
        for x in (-.19,-.095,0,.095,.19):f.b.box(0x514333,(.015,.024,.59),(x,-1.265,.69),bevel=0)
        for z in (.51,.76,.94):f.b.box(0x514333,(.42,.024,.017),(0,-1.268,z),bevel=0)
        f.door(0,-1.15,.045,.44,.75)
        f.stair((-.87,-.60),(-.87,.54),.28,1.37)
        f.banner(-.74,1.02,2.81,.49)
        f.banner(.98,-1.02,2.30,.40)
    f.b.lathe(0x8D8471,[(.115,.06),(.125,.06),(.125,.19),(.095,.20),(.095,.09)],(.13,.25,0),seg=24,closed=True,sharp_rings=(0,1,2,3,4))
    f.b.cyl(0x393F38,.092,.01,(.13,.25,.09),seg=24,bevel=0)
    return f.finish()


def tower(faction,tall=False):
    f=Fortress(('watchtower_' if tall else 'tower_')+faction,faction)
    height=2.76 if tall else 2.05
    if faction=='ayyubid':
        f.square_tower(0,0,.77,.76,height,door=True)
        f.box((.88,.86,.20),(0,0,.10),_shade(f.stone,.94),bevel=.003)
        f.banner(.13,.08,height+.34,.44)
    else:
        f.round_tower(0,0,.424,height)
        f.banner(.06,.04,height+.34,.44)
    return f.finish()


def wall(faction):
    f=Fortress('wall_'+faction,faction)
    f.box((.46,.46,.20),(0,0,.10),_shade(f.stone,.96),bevel=.004)
    f.wall((-.20,-.20),(.20,-.20),1.13,depth=.13,inside=False)
    f.wall((.20,-.20),(.20,.20),1.13,depth=.13,inside=False)
    f.wall((.20,.20),(-.20,.20),1.13,depth=.13,inside=False)
    f.wall((-.20,.20),(-.20,-.20),1.13,depth=.13,inside=False)
    f.box((.44,.44,.04),(0,0,1.15),f.coping,bevel=.002)
    return f.finish()


def wall_arm(faction):
    f=Fortress('wall_arm_'+faction,faction)
    f.wall((-.015,0),(.515,0),.84,depth=.27)
    f.parapet((-.005,0),(.505,0),.845,depth=.28,merlon=.17,spacing=.30)
    return f.finish()


def gatehouse(faction):
    f=Fortress('gatehouse_'+faction,faction)
    f.wall((-.65,0),(.65,0),2.12,depth=.47,base=.015,holes=[(.65,1.04,.015,1.88,'pointed' if faction=='ayyubid' else 'round')],course=.12)
    for x in (-.584,.584):
        f.box((.122,.62,.18),(x,0,.09),_shade(f.stone,.94),bevel=.003)
    f.box((1.29,.58,.055),(0,0,2.14),0x8C826D,bevel=.003)
    f.parapet((-.62,-.25),(.62,-.25),2.17,depth=.095,merlon=.14,spacing=.25)
    f.parapet((.62,.25),(-.62,.25),2.17,depth=.095,merlon=.14,spacing=.25)
    for side in (-1,1):
        moving=[]
        for i in range(8):
            x=side*(.015+(i+.5)*.063)
            height=Fortress.arch_height((0,1.04,.015,1.88,'pointed' if faction=='ayyubid' else 'round'),x)-.035
            moving.append(f.b.box(0x806040,(.059,.032,height-.025),(x,.02,(height+.025)*.5),bevel=.001))
        for z in (.25,.71,1.17):moving.append(f.b.box(0x4A4D52,(.486,.043,.019),(side*.268,.017,z),bevel=0))
        moving.append(f.b.torus(0x4A4D52,.026,.006,(side*.075,-.006,.72),seg=12,rot=(math.pi/2,0,0)))
        for obj in moving:obj.vertex_groups.new(name='GateLeft' if side<0 else 'GateRight').add(list(range(len(obj.data.vertices))),1,'REPLACE')
        for z in (.25,1.17):f.b.cyl(0x4A4D52,.022,.12,(side*.55,.025,z),seg=10,bevel=0)
    f.banner(.38,.02,2.46,.35)
    f.launch=[(-.55,0,2.30),(.55,0,2.30)]
    obj=f.finish();obj.shape_key_add(name='Basis')
    groups={obj.vertex_groups['GateLeft'].index:-1,obj.vertex_groups['GateRight'].index:1}
    for name,angle in (('Swing90',math.pi/2),('Swing180',math.pi)):
        key=obj.shape_key_add(name=name)
        for vertex in obj.data.vertices:
            for group in vertex.groups:
                side=groups.get(group.group)
                if side is not None:
                    pivot=Vector((side*.55,.02,0))
                    key.data[vertex.index].co=pivot+Matrix.Rotation(-side*angle,3,'Z')@(vertex.co-pivot)
    return obj
