import json
import math
import struct
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import common


def glb_data(path):
    data=path.read_bytes()
    count=struct.unpack_from('<I',data,12)[0]
    doc=json.loads(data[20:20+count])
    binary=data[28+count:]
    primitive=doc['meshes'][0]['primitives'][0]
    def read(index):
        accessor=doc['accessors'][index]
        view=doc['bufferViews'][accessor['bufferView']]
        width={'VEC2':2,'VEC3':3,'VEC4':4}[accessor['type']]
        offset=view.get('byteOffset',0)+accessor.get('byteOffset',0)
        stride=view.get('byteStride',width*4)
        return [struct.unpack_from('<'+'f'*width,binary,offset+i*stride) for i in range(accessor['count'])]
    return doc,primitive,read


def attributes(path):
    _,primitive,read=glb_data(path)
    return read(primitive['attributes']['POSITION']),read(primitive['attributes']['NORMAL'])


class CurvedSurfaceNormals(unittest.TestCase):
    def export(self,build):
        common.reset_scene()
        builder=common.Builder('Salama_geometry')
        build(builder)
        model=builder.join(subdivide=0)
        with tempfile.TemporaryDirectory(prefix='saladin-normal-test-') as folder:
            path=Path(folder)/'model.glb'
            common.export_glb(model,path)
            return attributes(path)

    def test_closed_wheel_rim_has_an_open_centre(self):
        from mathutils import Vector
        common.reset_scene()
        b=common.Builder('Salama_rim')
        b.lathe(0x6B4A2B,[(.77,-.04),(1,-.04),(1,.04),(.77,.04)],(0,0,0),closed=True)
        rim=b.join(subdivide=0)
        self.assertFalse(rim.ray_cast(Vector((0,0,2)),Vector((0,0,-1)))[0])
        self.assertTrue(rim.ray_cast(Vector((.9,0,2)),Vector((0,0,-1)))[0])

    def test_rower_joints_reach_the_oar_through_the_whole_stroke(self):
        from mathutils import Matrix,Vector
        from units import _around,_rowing_elbow,_segment_pose
        for width in (.66,1.15):
            for side in (-1,1):
                pivot=Vector((side*width*.49,.025,.35))
                hand=pivot+Vector((-side*.23,0,.1))
                shoulder=Vector((side*.081,0,.495))
                elbow=_rowing_elbow(shoulder,hand,side)
                for angle,lift in ((-.38,0),(.38,0),(.38,.35),(-.38,.35)):
                    matrix=_around(pivot,Matrix.Rotation(side*angle,3,'Z')@Matrix.Rotation(-side*lift,3,'Y'))
                    target=matrix@hand
                    joint=_rowing_elbow(shoulder,target,side)
                    upper=_segment_pose(shoulder,elbow,shoulder,joint)
                    lower=_segment_pose(elbow,hand,joint,target)
                    self.assertLess(((upper@elbow)-(lower@elbow)).length,1e-5)
                    self.assertLess(((lower@hand)-target).length,1e-5)

    def test_dome_normals_remain_continuous_across_faces_and_uv_seams(self):
        positions,normals=self.export(lambda b:b.sphere(0xD8C590,1,(0,0,0),seg=24,hemi=True))
        groups={}
        for point,normal in zip(positions,normals):
            key=tuple(round(value,5) for value in point)
            groups.setdefault(key,[]).append(normal)
            self.assertAlmostEqual(sum(value*value for value in normal),1,places=4)
        shared=0
        for group in groups.values():
            for normal in group[1:]:
                self.assertGreater(sum(a*b for a,b in zip(group[0],normal)),.9999)
                shared+=1
        self.assertGreater(shared,20)

    def test_cylinder_sides_are_round_while_end_caps_stay_flat(self):
        positions,normals=self.export(lambda b:b.cyl(0x9AA0A6,1,2,(0,0,0),seg=24,bevel=0))
        side=cap=0
        for point,normal in zip(positions,normals):
            self.assertAlmostEqual(sum(v*v for v in normal),1,places=4)
            if abs(normal[1])>.9999:
                cap+=1
            else:
                side+=1
                self.assertLess(abs(normal[1]),.0001)
                radial=math.hypot(point[0],point[2])
                self.assertGreater((normal[0]*point[0]+normal[2]*point[2])/radial,.9999)
        self.assertGreater(side,20)
        self.assertGreater(cap,20)

    def test_masonry_box_retains_hard_face_normals(self):
        _,normals=self.export(lambda b:b.box(0xC4AD80,(2,2,2),(0,0,0),bevel=0))
        for normal in normals:self.assertGreater(max(abs(v) for v in normal),.9999)
        self.assertEqual(len({tuple(round(v,5) for v in n) for n in normals}),6)

    def test_lathe_keeps_hub_caps_sharp_and_side_normals_continuous(self):
        positions,normals=self.export(lambda b:b.lathe(0x6B4A2B,[(1,-1),(1,1)],(0,0,0),seg=24))
        for point,normal in zip(positions,normals):
            if abs(normal[1])>.9999:continue
            self.assertLess(abs(normal[1]),.0001)
            self.assertGreater(normal[0]*point[0]+normal[2]*point[2],.9999)

    def test_shape_keys_preserve_rotated_normals_and_rebased_launch_markers(self):
        from mathutils import Matrix,Vector
        common.reset_scene()
        b=common.Builder('Salama_morph')
        b.box(0x6B4A2B,(.2,.3,1.2),(0,0,0),bevel=0)
        obj=b.join(subdivide=0)
        obj.shape_key_add(name='Basis')
        key=obj.shape_key_add(name='Turn')
        rotation=Matrix.Rotation(math.pi/2,4,'Y')
        for vertex in key.data:vertex.co=rotation@vertex.co
        point=Vector((.1,.2,.6));pivot=Vector((.3,.4,.5))
        common.launch_points(obj,point,[rotation@point])
        common.rebase_origin(obj,pivot)
        with tempfile.TemporaryDirectory(prefix='saladin-morph-test-') as folder:
            path=Path(folder)/'model.glb';common.export_glb(obj,path)
            doc,primitive,read=glb_data(path)
            positions=read(primitive['attributes']['POSITION'])
            normals=read(primitive['attributes']['NORMAL'])
            target=primitive['targets'][0]
            delta=read(target['POSITION']);normal_delta=read(target['NORMAL'])
            offset=(pivot.x,pivot.z,-pivot.y)
            for position,change,normal,nchange in zip(positions,delta,normals,normal_delta):
                original=tuple(position[i]+offset[i] for i in range(3))
                expected=(original[1],-original[0],original[2])
                moved=tuple(position[i]+change[i]+offset[i] for i in range(3))
                self.assertLess(sum((moved[i]-expected[i])**2 for i in range(3)),1e-10)
                expected_normal=(normal[1],-normal[0],normal[2])
                self.assertLess(sum((normal[i]+nchange[i]-expected_normal[i])**2 for i in range(3)),1e-10)
            root=next(node for node in doc['nodes'] if 'mesh' in node)
            marker=next(doc['nodes'][i] for i in root['children'] if doc['nodes'][i]['name'].split('.')[0]=='Launch')
            expected=(point.x-pivot.x,point.z-pivot.z,-point.y+pivot.y)
            self.assertLess(sum((marker['translation'][i]-expected[i])**2 for i in range(3)),1e-10)


if __name__=='__main__':
    suite=unittest.defaultTestLoader.loadTestsFromTestCase(CurvedSurfaceNormals)
    result=unittest.TextTestRunner(verbosity=2).run(suite)
    if not result.wasSuccessful():raise SystemExit(1)
