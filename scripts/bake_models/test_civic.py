import sys
import unittest
from pathlib import Path

sys.path.insert(0,str(Path(__file__).parent))
from mathutils import Vector
from mathutils.bvhtree import BVHTree
import common
import civic
from props import _crop


class CivicGeometry(unittest.TestCase):
    def test_every_civic_building_fits_its_real_footprint(self):
        for faction in ('ayyubid','crusader'):
            for builder in (civic.house,civic.granary,civic.storehouse,civic.market,civic.farm):
                common.reset_scene();obj=builder(faction)
                for vertex in obj.data.vertices:
                    self.assertLessEqual(abs(vertex.co.x),1,obj.name)
                    self.assertLessEqual(abs(vertex.co.y),1,obj.name)
                    self.assertGreaterEqual(vertex.co.z,-.001,obj.name)
                obj.data.calc_loop_triangles()
                self.assertLessEqual(len(obj.data.loop_triangles),12000,obj.name)

    def test_house_door_is_recessed_and_front_approach_is_clear(self):
        for faction in ('ayyubid','crusader'):
            common.reset_scene();obj=civic.house(faction)
            x=-.24 if faction=='ayyubid' else 0
            for dx in (-.10,0,.10):
                hit,point,_,_=obj.ray_cast(Vector((x+dx,-2,.35)),Vector((0,1,0)))
                self.assertTrue(hit)
                self.assertGreater(point.y,-.435,'front approach or recessed door is obstructed')
                self.assertLess(point.y,-.33,'the timber door is absent')

    def test_markets_and_freight_sheds_have_open_working_aisles(self):
        for faction in ('ayyubid','crusader'):
            for builder in (civic.market,civic.storehouse):
                common.reset_scene();obj=builder(faction)
                for x in (-.16,.16):
                    hit,point,_,_=obj.ray_cast(Vector((x,-2,.3)),Vector((0,1,0)))
                    self.assertTrue(not hit or point.y>.65,obj.name)

    def test_house_masonry_aperture_clears_a_worker_head_and_shoulders(self):
        from fortifications import Fortress
        for faction in ('ayyubid','crusader'):
            common.reset_scene();f=Fortress('Salama_aperture',faction)
            civic._room(f,0,0,1.5,1.3,1.03)
            obj=f.finish()
            for x,z in ((-.13,.48),(.13,.48),(-.075,.72),(.075,.72),(0,.77)):
                hit,point,_,_=obj.ray_cast(Vector((x,-2,z)),Vector((0,1,0)))
                self.assertTrue(not hit or point.y>0,'lintel or jamb intersects the worker envelope')

    def test_cloth_and_roof_sheets_survive_conversion_with_front_faces_on_both_sides(self):
        from fortifications import Fortress
        for surface in ('awning','gable'):
            common.reset_scene();f=Fortress('Salama_surface','ayyubid')
            if surface=='awning':civic._awning(f,-.8,.8,-.8,.8,.9,1.1)
            else:civic._gable(f,0,0,1.6,1.6,1,.3)
            obj=f.finish()
            for x in (-.6,-.2,.2,.6):
                for y in (-.6,.6):
                    hit,point,normal,_=obj.ray_cast(Vector((x,y,3)),Vector((0,0,-1)))
                    self.assertTrue(hit)
                    self.assertGreater(normal.z,.7,'backface culling hides this roof from the game camera')
                    hit,point,normal,_=obj.ray_cast(Vector((x,y,.65)),Vector((0,0,1)))
                    self.assertTrue(hit)
                    self.assertLess(normal.z,-.7,'the underside must also have its own outward normal')

    def test_each_live_crop_stage_is_above_the_field_and_clear_of_facilities(self):
        for faction in ('ayyubid','crusader'):
            common.reset_scene();farm=civic.farm(faction)
            tree=BVHTree.FromPolygons([v.co for v in farm.data.vertices],[list(p.vertices) for p in farm.data.polygons])
            for stage in range(5):
                crop=_crop('Salama_crop_'+str(stage),stage)
                for vertex in crop.data.vertices:
                    if vertex.co.z<.052:continue
                    hit=tree.ray_cast(Vector((vertex.co.x,vertex.co.y,2)),Vector((0,0,-1)),2)[0]
                    self.assertTrue(hit is None or hit.z<.04,f'{faction} facility covers crop stage {stage} at {vertex.co}')


if __name__=='__main__':
    result=unittest.TextTestRunner(verbosity=2).run(unittest.defaultTestLoader.loadTestsFromTestCase(CivicGeometry))
    if not result.wasSuccessful():raise SystemExit(1)
