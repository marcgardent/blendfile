"""Checks, in Blender, the file `examples/write.rs` makes:

    cargo run --example write -- /tmp/written.blend
    blender -b --factory-startup /tmp/written.blend --python tests/check_written.py

Prints "written: ok" and quits with 0, or tells what is wrong and quits with 1.
Run with every Blender the files are meant for (4.5, 5.x).
"""

import sys

import bpy
import bmesh
from mathutils import Matrix

failures = []


def expect(what, found, wanted):
    if found != wanted:
        failures.append(f"{what}: {found!r}, not {wanted!r}")


def near(a, b, tolerance=1e-5):
    return all(abs(x - y) < tolerance for x, y in zip(a, b))


# The file has no scene: its objects are linked to the one Blender makes, as
# File › Append would do.
for ob in bpy.data.objects:
    bpy.context.scene.collection.objects.link(ob)
bpy.context.view_layer.update()

expect("objects", sorted(o.name for o in bpy.data.objects), ["empty", "placed é", "placed é.001", "plain"])
for ob in bpy.data.objects:
    expect(f"{ob.name} kind", ob.type, "MESH")
    expect(f"{ob.name} mesh name", ob.data.name, ob.name)
    expect(f"{ob.name} mesh unchanged by validate", ob.data.copy().validate(), False)

plain = bpy.data.objects["plain"]
me = plain.data
expect("plain counts", (len(me.vertices), len(me.edges), len(me.polygons), len(me.loops)), (8, 12, 6, 24))
expect("plain flat", [p.use_smooth for p in me.polygons], [False] * 6)
expect("plain at the origin", plain.matrix_world, Matrix.Identity(4))
bm = bmesh.new()
bm.from_mesh(me)
expect("plain volume", round(bm.calc_volume(signed=True), 6), 1.0)
expect("plain manifold", all(e.is_manifold for e in bm.edges), True)
bm.free()

placed = bpy.data.objects["placed é"]
me = placed.data
wanted = Matrix(((0, -2, 0, 1), (2, 0, 0, 2), (0, 0, 2, 3), (0, 0, 0, 1)))
if not all(near(a, b) for a, b in zip(placed.matrix_world, wanted)):
    failures.append(f"placed matrix: {placed.matrix_world}")
expect("placed rotation mode", placed.rotation_mode, "XYZ")
expect("placed smooth", [p.use_smooth for p in me.polygons], [True] * 6)


def edge(a, b):
    return next(e for e in me.edges if set(e.vertices) == {a, b})


sharp = {tuple(sorted(e.vertices)) for e in me.edges if e.use_edge_sharp}
expect("placed sharp edges", sharp, {(0, 1), (2, 3)})
crease = me.attributes["crease_edge"].data
expect("placed creases", (round(crease[edge(4, 5).index].value, 6), round(crease[edge(5, 7).index].value, 6), crease[edge(0, 1).index].value), (1.0, 0.5, 0.0))
mods = placed.modifiers
expect("placed modifiers", [(m.type, m.name) for m in mods], [("MIRROR", "Mirror"), ("SUBSURF", "Subdivision")])
mirror, subsurf = mods
expect("mirror axes", tuple(mirror.use_axis), (True, False, True))
expect("mirror merge", (mirror.use_mirror_merge, round(mirror.merge_threshold, 6)), (True, 0.01))
expect("mirror shown", (mirror.show_viewport, mirror.show_render, mirror.show_in_editmode), (True, True, True))
expect("subsurf", (subsurf.subdivision_type, subsurf.levels, subsurf.render_levels, subsurf.use_limit_surface, subsurf.use_creases, subsurf.quality), ("CATMULL_CLARK", 2, 3, False, True, 3))
expect("active modifier", mods.active.name if mods.active else None, "Subdivision")
# Evaluated as the same cube made in Blender, with the same modifiers.
twin = bpy.data.objects.new("twin", placed.data.copy())
bpy.context.scene.collection.objects.link(twin)
made = twin.modifiers.new("Mirror", "MIRROR")
made.use_axis = (True, False, True)
made.use_mirror_merge, made.merge_threshold = True, 0.01
made = twin.modifiers.new("Subdivision", "SUBSURF")
made.levels, made.render_levels, made.use_limit_surface = 2, 3, False
depsgraph = bpy.context.evaluated_depsgraph_get()
counts = [len(ob.evaluated_get(depsgraph).data.polygons) for ob in (placed, twin)]
expect("placed evaluated faces, and Blender's", counts[0], counts[1])
expect("placed modified", counts[0] > 6 * 16, True)
bpy.data.objects.remove(twin)

mirrored = bpy.data.objects["placed é.001"]
expect("mirrored scale", tuple(round(s, 6) for s in mirrored.scale), (-1.0, -1.0, -1.0))
if not near(mirrored.matrix_world.col[0], (-1, 0, 0, 0)) or mirrored.matrix_world.determinant() > 0:
    failures.append(f"mirrored matrix: {mirrored.matrix_world}")

empty = bpy.data.objects["empty"].data
expect("empty counts", (len(empty.vertices), len(empty.polygons)), (0, 0))

TEXTS = {
    "empty": "",
    "lines": "a\nb\n",
    "blank lines": "\n\nx\n\n",
    "é 漢": "é ü 漢 🎉\n\tindented",
    "windows": "a\r\nb",
    "long": "x" * 100_000 + "\nend",
}


def texts():
    return {text.name: text.as_string() for text in bpy.data.texts}


expect("texts", texts(), TEXTS)
for text in bpy.data.texts:
    expect(f"{text.name} text", (text.filepath, text.is_in_memory, text.use_fake_user), ("", True, True))
# Appended to another file, as File › Append does.
path = bpy.data.filepath
bpy.ops.wm.read_factory_settings(use_empty=True)
with bpy.data.libraries.load(path) as (data_from, data_to):
    data_to.texts = data_from.texts
expect("appended texts", texts(), TEXTS)
# Edited as in the Text Editor.
text = bpy.data.texts["lines"]
text.cursor_set(0)
text.write("first\n")
expect("edited text", text.as_string(), "first\n" + TEXTS["lines"])
bpy.ops.wm.open_mainfile(filepath=path)
for ob in bpy.data.objects:
    bpy.context.scene.collection.objects.link(ob)

# Saved again by Blender, it reads the same.
bpy.ops.wm.save_as_mainfile(filepath=bpy.app.tempdir + "resaved.blend")
bpy.ops.wm.open_mainfile(filepath=bpy.app.tempdir + "resaved.blend")
expect("resaved objects", len(bpy.data.objects), 4)
expect("resaved texts", texts(), TEXTS)

print(f"Blender {bpy.app.version_string}")
if failures:
    print("written: wrong\n  " + "\n  ".join(failures))
    sys.exit(1)
print("written: ok")
