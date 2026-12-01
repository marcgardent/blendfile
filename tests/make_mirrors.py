"""The scene of the tests of the Mirror modifier, saved in tests/data by the
Blender that runs this:

    blender -b --factory-startup --python crates/openclare-blend/tests/make_mirrors.py

What the test expects is what Blender makes of the modifiers, written beside.
"""

import shutil
import tempfile
from pathlib import Path

import bpy

DATA = Path(__file__).resolve().parent / "data"
for thing in list(bpy.data.objects):
    bpy.data.objects.remove(thing)

# Half a box, open on the plane x = 0, beside which two of its corners are.
half = bpy.data.meshes.new("half")
half.from_pydata(
    [(0, 0, 0), (0.0004, 1, 0), (0, 1, 1), (-0.0004, 0, 1), (1, 0, 0), (1, 1, 0), (1, 1, 1), (1, 0, 1)], [],
    [(4, 5, 6, 7), (0, 1, 5, 4), (2, 3, 7, 6), (1, 2, 6, 5), (3, 0, 4, 7)],
)
# A corner of a box, closed: its faces in the planes are their own images.
full = bpy.data.meshes.new("full")
full.from_pydata(
    [(x, y, z) for x in (0, 1) for y in (0, 1) for z in (0, 1)], [],
    [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)],
)
objects = {}


def make(name, mesh):
    item = objects[name] = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(item)
    item.location, item.rotation_euler, item.scale = (1, 2, 3), (0.3, 0.2, 0.1), (1, 2, 1)
    return item


def mirror(item, axes=(True, False, False), **settings):
    modifier = item.modifiers.new("Mirror", "MIRROR")
    modifier.use_axis = axes
    for key, value in settings.items():
        setattr(modifier, key, value)
    return modifier


mirror(make("x", half))
mirror(make("not merged", half), use_mirror_merge=False)
mirror(make("merged wide", half), merge_threshold=0.5)
mirror(make("all axes", full), (True, True, True))
mirror(make("y and z", half), (False, True, True))
about = bpy.data.objects.new("about", None)
bpy.context.collection.objects.link(about)
about.location, about.rotation_euler, about.scale = (0.2, -0.4, 1.0), (0.5, -0.2, 0.9), (2, 1, 0.5)
mirror(make("about another", half), (True, True, False), mirror_object=about)
twice = make("twice", full)
mirror(twice)
mirror(twice, (False, False, True), mirror_object=about)
hidden = make("hidden first", half)
hidden.modifiers.new("Subdivision", "SUBSURF").show_viewport = False
mirror(hidden)
# What is not applied, and what comes after it.
mirror(make("bisected", full), use_bisect_axis=(True, False, False))
after = make("after another", half)
after.modifiers.new("Subdivision", "SUBSURF")
mirror(after)
then = make("then another", half)
mirror(then)
then.modifiers.new("Subdivision", "SUBSURF")
bpy.context.view_layer.update()

left = {"bisected": 1, "after another": 2, "then another": 1}
lines = []
for name, item in objects.items():
    # What is left is hidden, to have what the others make.
    if name in ("bisected", "after another"):
        modifiers = list(item.modifiers)
    elif name == "then another":
        modifiers = [item.modifiers[1]]
    else:
        modifiers = []
    for modifier in modifiers:
        modifier.show_viewport = False
    evaluated = item.evaluated_get(bpy.context.evaluated_depsgraph_get())
    mesh = evaluated.to_mesh()
    faces = ["/".join(" ".join(repr(round(x, 4)) for x in item.matrix_world @ mesh.vertices[v].co) for v in p.vertices) for p in mesh.polygons]
    lines.append("\t".join([name, str(left.get(name, 0)), str(len(mesh.vertices)), "|".join(faces)]))
    evaluated.to_mesh_clear()
    for modifier in modifiers:
        modifier.show_viewport = True
(DATA / "mirrors.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
# See make_fixtures.py.
with tempfile.TemporaryDirectory() as folder:
    path = Path(folder) / "scene.blend"
    bpy.data.libraries.write(str(path), {*objects.values(), about}, compress=True)
    shutil.copy(path, DATA / "mirrors.blend")
