"""The scene of the tests, saved in tests/data by the Blender that runs this:

    blender -b --factory-startup --python crates/openclare-blend/tests/make_fixtures.py

Run with a 4.5 and with a 5.x: their files are not made alike. The positions
the test expects are computed by Blender, and written beside.
"""

import shutil
import tempfile
from pathlib import Path

import bpy

DATA = Path(__file__).resolve().parent / "data"
for thing in list(bpy.data.objects):
    bpy.data.objects.remove(thing)

cube = bpy.data.meshes.new("cube")
cube.from_pydata(
    [(x, y, z) for x in (0, 1) for y in (0, 1) for z in (0, 1)], [],
    [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6), (0, 6, 4), (1, 5, 7, 3)],
)
objects = []
for k, mode in enumerate(("XYZ", "XZY", "YXZ", "YZX", "ZXY", "ZYX", "QUATERNION", "AXIS_ANGLE")):
    item = bpy.data.objects.new(f"{mode} é", cube)
    bpy.context.collection.objects.link(item)
    item.rotation_mode = mode
    item.location, item.delta_location = (k, 2, -1), (0.5, 0, 0.25)
    item.scale, item.delta_scale = (1, 2, 0.5 if k % 2 else -0.5), (1, 1, 3)
    if mode == "QUATERNION":
        item.rotation_quaternion, item.delta_rotation_quaternion = (0.5, 0.1, -0.7, 0.2), (0.9, 0.1, 0, 0)
    elif mode == "AXIS_ANGLE":
        item.rotation_axis_angle = (0.8, 1, 2, -1)
    else:
        item.rotation_euler, item.delta_rotation_euler = (0.3, -1.1, 2.2), (0.2, 0.1, 0.5)
    objects.append(item)
bpy.context.view_layer.update()
for child, parent in zip(objects[1:4], objects):
    child.parent = parent
    child.matrix_parent_inverse = parent.matrix_world.inverted()
objects[0].modifiers.new("a", "SUBSURF")
objects[0].modifiers.new("b", "MIRROR")
bpy.context.view_layer.update()

expected = {}
for item in objects:
    expected[item.name] = {
        "modifiers": len(item.modifiers),
        "positions": [list(item.matrix_world @ vertex.co) for vertex in cube.vertices],
    }
version = f"{bpy.app.version[0]}.{bpy.app.version[1]}"
DATA.mkdir(exist_ok=True)
# One text a line: name, modifiers, then the coordinates, for a test without a JSON reader.
lines = [
    "\t".join([name, str(e["modifiers"]), " ".join(repr(round(x, 5)) for p in e["positions"] for x in p)])
    for name, e in expected.items()
]
(DATA / f"scene-{version}.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
# A Blender file says where it was saved, and its screens where they looked: saved
# in a folder that tells nothing, without its screens.
with tempfile.TemporaryDirectory() as folder:
    path = Path(folder) / "scene.blend"
    bpy.data.libraries.write(str(path), set(objects), compress=True)
    shutil.copy(path, DATA / f"scene-{version}.blend")
