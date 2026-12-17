# blendfile

Reads and writes Blender files (`.blend`) without Blender, in Rust: the mesh
objects, where they stand in the scene, and their modifiers.

```rust
let blend = blendfile::Blend::open(std::fs::read("scene.blend")?)?;
for object in blend.objects() {
    let mesh = blend.mesh(object)?; // in the scene, its leading Mirror modifiers applied
    println!("{}: {} vertices, {} faces", object.name, mesh.positions.len(), mesh.faces.len());
}
```

## Use

It is not on crates.io: take it from this repository, at a tag `blendfile-v<version>`.

```toml
[dependencies]
blendfile = { git = "https://github.com/marcgardent/openclare", tag = "blendfile-v0.1.0" }
```

Cargo fetches the repository and builds this crate alone. `rev = "<commit>"` in place
of `tag` pins a commit. `cargo doc -p blendfile --open` shows its documentation.

## What it reads

| | |
| --- | --- |
| Files | 32- and 64-bit headers, the 5.0 header; uncompressed, gzip (up to 2.93), Zstandard in several frames (since 3.0). Checked on files of Blender 4.0 to 5.3; the older layouts are read by the code but no test file covers them yet |
| Meshes | the four ways Blender has kept them: `MFace` (before 2.63), `MVert`/`MLoop`/`MPoly`, the named layers of `CustomData`, the attributes of 5.0 |
| Scene | each mesh object's transform under its parents: every rotation order, quaternion, axis-angle |
| Modifiers | `Blend::mesh` applies the Mirror modifiers that open the stack, as Blender does; `Blend::source` gives the mesh as modelled and the stack unapplied: Mirror and Subdivision Surface with their settings, the others by the name of their kind |
| Not read | what Blender computes (other modifiers, shape keys, constraints, animation, geometry nodes), linked libraries, curves and texts |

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
| Also | the object's place (a rotation, a scale, a translation), faces smooth or flat, Sharp edges, edge creases, Mirror and Subdivision Surface modifiers |
| No scene | Blender opens the file on an empty scene, as it does the files of `bpy.data.libraries.write`: the objects are taken by File › Append or `bpy.data.libraries.load` |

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
[LICENSE-APACHE](LICENSE-APACHE). The rest of openclare is under the GPL-3.0-or-later.
