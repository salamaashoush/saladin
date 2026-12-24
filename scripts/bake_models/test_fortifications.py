import sys
import unittest
from pathlib import Path

sys.path.insert(0,str(Path(__file__).parent))
from mathutils import Vector
import common
from fortifications import Fortress,keep,gatehouse


class FortificationGeometry(unittest.TestCase):
    def test_two_storeys_have_real_open_loopholes(self):
        common.reset_scene()
        model=Fortress('Salama_wall','ayyubid')
        model.wall((-.5,0),(.5,0),2,holes=[(.5,.03,.5,.3,None),(.5,.03,1.2,.3,None)])
        obj=model.finish()
        for height in (.6,1.3):
            self.assertFalse(obj.ray_cast(Vector((0,-2,height)),Vector((0,1,0)))[0])
            self.assertTrue(obj.ray_cast(Vector((.08,-2,height)),Vector((0,1,0)))[0])
        self.assertTrue(obj.ray_cast(Vector((0,-2,1.0)),Vector((0,1,0)))[0])

    def test_arch_entrance_has_depth_and_open_intrados(self):
        common.reset_scene()
        model=Fortress('Salama_gate','crusader')
        model.wall((-.7,0),(.7,0),1.3,depth=.25,holes=[(.7,.46,.04,.9,'round')])
        obj=model.finish()
        self.assertFalse(obj.ray_cast(Vector((0,-2,.75)),Vector((0,1,0)))[0])
        self.assertTrue(obj.ray_cast(Vector((.3,-2,.75)),Vector((0,1,0)))[0])
        self.assertTrue(obj.ray_cast(Vector((0,-2,1.05)),Vector((0,1,0)))[0])

    def test_open_gate_clears_the_actual_ram_without_scaling_the_actor(self):
        import bpy
        from mathutils.bvhtree import BVHTree
        from units import ram
        for faction in ('ayyubid','crusader'):
            common.reset_scene();gate=gatehouse(faction)
            gate.data.shape_keys.key_blocks['Swing90'].value=1
            bpy.context.view_layer.update()
            evaluated=gate.evaluated_get(bpy.context.evaluated_depsgraph_get())
            mesh=evaluated.to_mesh()
            tree=BVHTree.FromPolygons([v.co for v in mesh.vertices],[list(p.vertices) for p in mesh.polygons])
            crossed=0
            for obj,_ in ram():
                for vertex in obj.data.vertices:
                    point=obj.matrix_world@vertex.co
                    if point.z<.03:continue
                    hit=tree.ray_cast(Vector((point.x,-3,point.z)),Vector((0,1,0)),6)[0]
                    self.assertIsNone(hit,f'{faction} gate obstructs the ram at {point}')
                    crossed+=1
            self.assertGreater(crossed,1000)
            evaluated.to_mesh_clear()

    def test_keeps_fit_the_occupied_footprint_and_leave_the_court_open(self):
        for faction in ('ayyubid','crusader'):
            common.reset_scene();obj=keep(faction);mesh=obj.data
            for vertex in mesh.vertices:
                self.assertLessEqual(abs(vertex.co.x),1.5)
                self.assertLessEqual(abs(vertex.co.y),1.5)
                self.assertGreaterEqual(vertex.co.z,-.001)
            hit,point,_,_=obj.ray_cast(Vector((0,0,5)),Vector((0,0,-1)))
            self.assertTrue(hit)
            self.assertLess(point.z,.20,'the courtyard is roofed over')
            if faction=='ayyubid':
                hit,point,_,_=obj.ray_cast(Vector((-1.04,-3,1.98*.47+.13)),Vector((0,1,0)))
                self.assertTrue(not hit or point.y>-1.29,'a curtain wall filled the tower firing slit')
            else:
                hit,point,_,_=obj.ray_cast(Vector((-1.01,-3,1.79*.48+.14)),Vector((0,1,0)))
                self.assertTrue(not hit or point.y>-1.30,'a curtain wall filled the round tower firing slit')
            mesh.calc_loop_triangles()
            self.assertLessEqual(len(mesh.loop_triangles),30000)
            self.assertGreaterEqual(len([child for child in obj.children if child.name.startswith('LaunchSite')]),8)


if __name__=='__main__':
    suite=unittest.defaultTestLoader.loadTestsFromTestCase(FortificationGeometry)
    result=unittest.TextTestRunner(verbosity=2).run(suite)
    if not result.wasSuccessful():raise SystemExit(1)
