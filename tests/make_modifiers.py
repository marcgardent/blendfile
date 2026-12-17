"""The scene of the test of the modifiers read as they are (Blend::source),
saved in tests/data by the Blender that runs this:

    blender -b --factory-startup --python crates/blendfile/tests/make_modifiers.py
"""

from pathlib import Path

import bpy

DATA = Path(__file__).resolve().parent / "data"
for thing in list(bpy.data.objects):
    bpy.data.objects.remove(thing)

mesh = bpy.data.meshes.new("box")
mesh.from_pydata(
    [(x, y, z) for x in (0, 1) for y in (0, 1) for z in (0, 1)], [],
    [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)],
)
item = bpy.data.objects.new("stack", mesh)
bpy.context.collection.objects.link(item)
item.location = (1, 2, 3)
mirror = item.modifiers.new("Mirror", "MIRROR")
mirror.use_axis = (True, False, True)
mirror.merge_threshold = 0.01
subsurf = item.modifiers.new("Subdivision", "SUBSURF")
subsurf.levels, subsurf.render_levels, subsurf.use_limit_surface = 2, 3, False
hidden = item.modifiers.new("Bevel", "BEVEL")
hidden.show_viewport = False
simple = item.modifiers.new("Simple", "SUBSURF")
simple.subdivision_type = "SIMPLE"
item.modifiers.new("Bevel", "BEVEL")
bpy.ops.wm.save_as_mainfile(filepath=str(DATA / "modifiers.blend"), compress=True)
