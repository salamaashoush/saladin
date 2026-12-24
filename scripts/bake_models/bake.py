"""Bake procedural GLB assets and inspection sheets with Blender.

    blender --background --factory-startup --python-exit-code 1 \
        --python scripts/bake_models/bake.py -- --set all --blend
"""

import argparse
import importlib
import json
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import bpy
import common

ROOT = Path(__file__).resolve().parents[2]


def inspect_model(name, objects, path):
    vertices = []
    triangles = 0
    for obj in objects:
        mesh = obj.data
        if mesh.validate():
            raise ValueError(f"{name}: invalid generated mesh {obj.name}")
        mesh.calc_loop_triangles()
        triangles += len(mesh.loop_triangles)
        if "Col" not in mesh.color_attributes:
            raise ValueError(f"{name}: missing vertex colors")
        for vertex in mesh.vertices:
            point = obj.matrix_world @ vertex.co
            if not all(math.isfinite(v) for v in point):
                raise ValueError(f"{name}: non-finite vertex")
            vertices.append(tuple(point))
    if not vertices or not triangles:
        raise ValueError(f"{name}: empty model")
    return {
        "name": name,
        "parts": len(objects),
        "vertices": len(vertices),
        "triangles": triangles,
        "bounds": [[min(v[k] for v in vertices) for k in range(3)],
                   [max(v[k] for v in vertices) for k in range(3)]],
        "bytes": path.stat().st_size,
    }


def bake_set(category, args):
    builders = importlib.import_module(category).BUILDERS
    names = args.only.split(",") if args.only else list(builders)
    unknown = set(names) - builders.keys()
    if unknown:
        raise ValueError(f"unknown {category} assets: {', '.join(sorted(unknown))}")
    common.reset_scene()
    world = bpy.data.worlds.new("bake")
    bpy.context.scene.world = world
    world.light_settings.distance = 2.5
    output = args.output / category
    output.mkdir(parents=True, exist_ok=True)
    done, report = [], []
    for name in names:
        model = builders[name]()
        parts = model if isinstance(model, list) else [(model, (0, 0, 0))]
        if not args.no_ao:
            for obj, _ in parts:
                common.bake_ao(obj, protect_white=True)
        objects = []
        for obj, pivot in parts:
            if isinstance(model, list):
                common.rebase_origin(obj, pivot)
            objects.append(obj)
        path = output / f"{name}.glb"
        common.export_glb_parts(objects, path)
        report.append(inspect_model(name, objects, path))
        if args.icons and category != "props":
            common.render_icon(objects, output / f"{name}.png")
        for obj in objects:
            obj.location.x += 1000
        done.append(objects)
        print(f"baked {name}: {report[-1]['triangles']} triangles", flush=True)
    sheet = args.sheet or Path(f"/tmp/saladin-{category}.png")
    if args.set == "all" and args.sheet:
        sheet = sheet.with_stem(f"{sheet.stem}-{category}")
    sheet.parent.mkdir(parents=True, exist_ok=True)
    common.render_sheet(done, sheet, cell=6 if category == "buildings" else 3)
    (output / "catalogue.json").write_text(json.dumps(report, indent=2) + "\n")
    if args.blend:
        bpy.ops.wm.save_as_mainfile(filepath=str(output / "catalogue.blend"))
    print(f"{category}: {len(report)} assets, {sum(r['triangles'] for r in report)} triangles; {sheet}", flush=True)


def main(argv=None):
    if argv is None:
        argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser()
    parser.add_argument("--set", choices=("all", "buildings", "units", "props"), default="buildings")
    parser.add_argument("--only")
    parser.add_argument("--sheet", type=Path)
    parser.add_argument("--output", type=Path, default=ROOT / "assets" / "models")
    parser.add_argument("--no-ao", action="store_true")
    parser.add_argument("--blend", action="store_true")
    parser.add_argument("--icons", action="store_true")
    args = parser.parse_args(argv)
    if args.set == "all" and args.only:
        parser.error("--only requires a single --set")
    for category in ("buildings", "units", "props") if args.set == "all" else (args.set,):
        bake_set(category, args)


if __name__ == "__main__":
    main()
