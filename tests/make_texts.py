"""The texts of the tests, saved in tests/data by the Blender that runs this:

    blender -b --factory-startup --python tests/make_texts.py

Run with a 4.5 and with a 5.x. What the test expects is in tests/texts.rs.
"""

import shutil
import tempfile
from pathlib import Path

import bpy

DATA = Path(__file__).resolve().parent / "data"
CONTENTS = {
    "empty": "",
    "lines": "a\nb\n",
    "blank lines": "\n\nx\n\n",
    "no newline": "last line without one",
    "é 漢": "é ü 漢 🎉\n\tindented\n",
    "long": "x" * 100_000 + "\nend",
}

texts = []
for name, content in CONTENTS.items():
    text = bpy.data.texts.new(name)
    text.from_string(content)
    assert text.as_string() == content, name
    texts.append(text)
# A text linked to an outside file, which keeps a copy of it.
with tempfile.TemporaryDirectory() as folder:
    outside = Path(folder) / "outside.py"
    outside.write_text("print('outside')\n", encoding="utf-8")
    linked = bpy.data.texts.load(str(outside))
    linked.name = "linked"
    linked.filepath = "//outside.py"
    texts.append(linked)

    version = f"{bpy.app.version[0]}.{bpy.app.version[1]}"
    DATA.mkdir(exist_ok=True)
    # A Blender file says where it was saved: saved in a folder that tells
    # nothing, without its screens.
    path = Path(folder) / "texts.blend"
    bpy.data.libraries.write(str(path), set(texts), path_remap="NONE", compress=True)
    shutil.copy(path, DATA / f"texts-{version}.blend")
