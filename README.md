# blendfile

Reads and writes Blender files (`.blend`) without Blender, in Rust: the mesh
objects, where they stand in the scene, their modifiers, and the texts.

```rust
let blend = blendfile::Blend::open(std::fs::read("scene.blend")?)?;
for object in blend.objects() {
    let mesh = blend.mesh(object)?; // in the scene, its leading Mirror modifiers applied
    println!("{}: {} vertices, {} faces", object.name, mesh.positions.len(), mesh.faces.len());
}
```

The texts of the Text Editor, read and written:

```rust
let mut file = blendfile::Writer::new();
file.text("notes.md", "# Retopo\nHello\n");
let bytes = file.to_bytes()?;

let blend = blendfile::Blend::open(bytes)?;
for text in blend.texts() {
    // `None` when the file keeps only the path of an outside file.
    if let Some(content) = blend.content(text)? {
        println!("{}:\n{content}", text.name);
    }
}
```

## Use

It is not on crates.io: take it from this repository, at a tag `v<version>`.

```toml
[dependencies]
blendfile = { git = "https://github.com/marcgardent/blendfile", tag = "v0.2.0" }
```

`rev = "<commit>"` in place of `tag` pins a commit. `cargo doc --open` shows its documentation.

## What it reads

| | |
| --- | --- |
| Files | 32- and 64-bit headers, the 5.0 header; uncompressed, gzip (up to 2.93), Zstandard in several frames (since 3.0). Checked on files of Blender 4.0 to 5.3; the older layouts are read by the code but no test file covers them yet |
| Meshes | the four ways Blender has kept them: `MFace` (before 2.63), `MVert`/`MLoop`/`MPoly`, the named layers of `CustomData`, the attributes of 5.0 |
| Scene | each mesh object's transform under its parents: every rotation order, quaternion, axis-angle |
| Modifiers | `Blend::mesh` applies the Mirror modifiers that open the stack, as Blender does; `Blend::source` gives the mesh as modelled and the stack unapplied: Mirror and Subdivision Surface with their settings, the others by the name of their kind |
| Texts | name, content, and the path of the outside file a text is linked to (the file usually keeps a copy of its content too); bytes that are not UTF-8 become U+FFFD |
| Not read | what Blender computes (other modifiers, shape keys, constraints, animation, geometry nodes), linked libraries, curves |

## What it writes

```rust
let mut file = blendfile::Writer::new();
file.object("Retopo", mesh)
    .matrix_world(matrix)
    .smooth(true)
    .sharp_edges([[0, 1]])
    .creases([([1, 2], 1.0)])
    .modifier(blendfile::Modifier::Subdivision { levels: 2, render_levels: 2, use_limit_surface: true });
std::fs::write("retopo.blend", file.to_bytes()?)?;
```

| | |
| --- | --- |
| File | the layout of Blender 4.5, uncompressed; read by Blender 4.0 and later. Checked with 4.5, 5.2 and 5.3 (`tests/check_written.py`) |
| Objects | any number, each with its mesh: positions, faces of any number of corners, the edges they make |
| Texts | name and content, given back identical (a zero byte cannot be written); kept in the file, with a fake user so that Blender keeps them |
| Also | the object's place (a rotation, a scale, a translation), faces smooth or flat, Sharp edges, edge creases, Mirror and Subdivision Surface modifiers |
| No scene | Blender opens the file on an empty scene, as it does the files of `bpy.data.libraries.write`: the objects and texts are taken by File › Append or `bpy.data.libraries.load` |

The file's DNA tells only the fields written; Blender gives the others zero, as for
any file older than itself, and the fields that matter are set as Blender sets them
for a new object. What cannot be written (a face with a vertex the mesh has not, a
matrix with shear, a number that is not finite…) is an `Error`.

A Blender file describes its own layout (its "DNA"), so fields are found by name and
one reader takes the files of many versions.

## Untrusted files

The file may be anything. Everything it says is checked, and what does not hold
together is an `Error`, never a panic: a page that reads the files its visitors drop
keeps running. Files over 1 GiB once decompressed are refused. Pure Rust, no
`unsafe`; it builds for `wasm32-unknown-unknown`.

## Where it comes from

It is the Blender file reader of [openclare](https://github.com/marcgardent/openclare),
an open-source retopology tool, whose web page remeshes the `.blend` files of its
visitors in the browser. The tests read files made by Blender (4.5, 5.2, 5.3) and
compare with what Blender says of them.

## Licence

MIT OR Apache-2.0, at your choice: [LICENSE-MIT](LICENSE-MIT),
[LICENSE-APACHE](LICENSE-APACHE).
