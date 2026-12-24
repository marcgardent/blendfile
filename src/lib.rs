//! Reads the meshes and texts of a Blender file (`.blend`), without Blender,
//! and writes mesh objects and texts to a new one ([`Writer`]).
//!
//! A Blender file says how its own structures are laid out (its "DNA"), so one
//! reader takes the files of many versions: the fields are found by name. What
//! changed is where a mesh keeps its vertices and faces, in four ways, all
//! read here: the triangles and quads `MFace` (before 2.63), the structures `MVert`, `MLoop` and `MPoly`, the named layers of
//! `CustomData`, and the attributes of 5.0 and later.
//!
//! Read: the mesh objects, each with its place in the scene (its transform and
//! that of its parents), and the Mirror modifiers it begins with. Or, for a
//! host that has modifiers of its own, each object as Blender keeps it
//! ([`Blend::source`]): its mesh as modelled, its place, and its modifiers
//! shown in the viewport, unapplied (Mirror and Subdivision Surface with
//! their settings, the others by name). Not read: what
//! Blender computes (other modifiers, and what comes after them, shape keys,
//! constraints, animation, geometry nodes), and what other files hold
//! (linked libraries). Curves and the like are not meshes.
//!
//! Read too: the texts of the Text Editor ([`Blend::texts`]), each with its
//! name, the outside file it is linked to, if any, and its content
//! ([`Blend::content`]).
//!
//! The file may be anything: whatever it says is checked, and what does not
//! hold together is an error, never a panic.
//!
//! ```no_run
//! let blend = blendfile::Blend::open(std::fs::read("scene.blend")?)?;
//! for object in blend.objects() {
//!     let mesh = blend.mesh(object)?;
//!     println!("{}: {} vertices, {} faces", object.name, mesh.positions.len(), mesh.faces.len());
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Written: texts, by name and content, and mesh objects, each with its place,
//! its faces shaded smooth or flat, its Sharp and creased edges, and Mirror and
//! Subdivision Surface modifiers, in a file of Blender 4.5's layout that Blender reads from 4.0
//! on. The file has no scene: the objects are taken from it by File › Append
//! or `bpy.data.libraries.load`.
//!
//! ```no_run
//! let blend = blendfile::Blend::open(std::fs::read("scene.blend")?)?;
//! let mut file = blendfile::Writer::new();
//! for object in blend.objects() {
//!     file.object(&object.name, blend.mesh(object)?).smooth(true);
//! }
//! std::fs::write("copy.blend", file.to_bytes()?)?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![forbid(unsafe_code)]

mod dna;
mod file;
mod mirror;
mod place;
mod stack;
mod text;
mod write;

use std::collections::{HashMap, HashSet};

use dna::View;
use file::File;
use mirror::Mirror;
use place::Matrix;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);

impl Error {
    fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

pub use stack::Modifier;
pub use text::Text;
pub use write::{NewObject, NewText, Writer};

/// A mesh object as Blender keeps it, nothing applied.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Source {
    /// Where it stands in the scene, under its parents: four columns.
    pub matrix_world: [[f64; 4]; 4],
    /// Its mesh in its own axes, as modelled.
    pub mesh: Mesh,
    /// Its modifiers shown in the viewport, in order.
    pub modifiers: Vec<Modifier>,
}

/// A mesh object of the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    pub name: String,
    pub vertices: usize,
    pub faces: usize,
    /// The triangles its faces make.
    pub triangles: usize,
    /// How many of its modifiers, shown in the viewport, are not applied.
    pub modifiers: usize,
    /// Those applied.
    mirrors: Vec<Mirror>,
    /// The address of the object, and that of its mesh.
    at: u64,
    mesh: u64,
}

/// A mesh, where it stands in the scene.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct Mesh {
    pub positions: Vec<[f64; 3]>,
    pub faces: Vec<Vec<u32>>,
}

/// A Blender file, read.
pub struct Blend {
    file: File,
    objects: Vec<Object>,
    texts: Vec<Text>,
    linked: usize,
}

const MESH_OBJECT: i64 = 1;
/// The vertices, or faces, a mesh may have for a modifier to mirror it.
const LARGEST_MIRRORED: usize = 8_000_000;
/// The flag of a modifier shown in the viewport.
pub(crate) const SHOWN: i64 = 1;
/// The kinds of the layers of `CustomData` that held the mesh up to 3.x.
const CD_MVERT: i64 = 0;
const CD_MPOLY: i64 = 25;
const CD_MLOOP: i64 = 26;

impl Blend {
    /// Reads what objects there are, from a file compressed or not.
    pub fn open(bytes: Vec<u8>) -> Result<Self> {
        let file = File::open(bytes)?;
        let mut objects = Vec::new();
        let mut linked = 0;
        for at in file.blocks_of(b"OB\0\0") {
            let object = file.id(at, "Object")?;
            if object.int("type")? != MESH_OBJECT {
                continue;
            }
            let mesh = object.pointer("data")?;
            // The mesh of a library is in another file.
            let Ok(data) = file.id(mesh, "Mesh") else {
                linked += 1;
                continue;
            };
            let name = object.view("id")?.text("name")?;
            let [vertices, faces, corners] = counts(&data)?;
            let (mirrors, modifiers) = modifiers(&file, &object)?;
            objects.push(Object {
                // Its first two letters say its kind.
                name: name.get(2..).unwrap_or_default().to_string(),
                vertices,
                faces,
                triangles: corners.saturating_sub(faces.saturating_mul(2)),
                modifiers,
                mirrors,
                at,
                mesh,
            });
        }
        objects.sort_by(|a, b| a.name.cmp(&b.name));
        let texts = text::list(&file);
        let mut blend = Self { file, objects, texts, linked };
        // A mirrored mesh is counted as it is given. One that cannot be read is
        // told when it is asked for.
        for k in 0..blend.objects.len() {
            if blend.objects[k].mirrors.is_empty() {
                continue;
            }
            if let Ok(mesh) = blend.own_mesh(&blend.objects[k]) {
                let object = &mut blend.objects[k];
                let corners: usize = mesh.faces.iter().map(Vec::len).sum();
                (object.vertices, object.faces) = (mesh.positions.len(), mesh.faces.len());
                object.triangles = corners.saturating_sub(object.faces.saturating_mul(2));
            }
        }
        Ok(blend)
    }

    /// The mesh objects, by name.
    pub fn objects(&self) -> &[Object] {
        &self.objects
    }

    /// The texts, by name: those of the file itself, not of the libraries it
    /// links.
    pub fn texts(&self) -> &[Text] {
        &self.texts
    }

    /// The content of one of the [`Self::texts`], its lines joined by `\n`; a
    /// text that ends with a newline ends with an empty line. `None` when the
    /// file does not keep it, only the path of the outside file that has it.
    /// Bytes that are not UTF-8 become U+FFFD.
    pub fn content(&self, text: &Text) -> Result<Option<String>> {
        text::content(&self.file, text)
    }

    /// How many mesh objects are left out, their mesh being in another file.
    pub fn linked(&self) -> usize {
        self.linked
    }

    /// The mesh of one of the [`Self::objects`], in the axes of the scene (Z up).
    pub fn mesh(&self, object: &Object) -> Result<Mesh> {
        let place = self.place(object.at)?;
        let mut mesh = self.own_mesh(object)?;
        for position in &mut mesh.positions {
            *position = place.point(*position);
        }
        // A mirrored object shows its faces turned round.
        if place.mirrors() {
            mesh.faces.iter_mut().for_each(|face| face.reverse());
        }
        Ok(mesh)
    }

    /// One of the [`Self::objects`] as Blender keeps it: its own mesh, its
    /// place, its modifiers, none applied.
    pub fn source(&self, object: &Object) -> Result<Source> {
        let mesh = read_mesh(&self.file.id(object.mesh, "Mesh")?)?;
        let place = self.place(object.at)?;
        let modifiers = stack::read(&self.file.id(object.at, "Object")?)?;
        Ok(Source { matrix_world: place.0, mesh, modifiers })
    }

    /// The mesh of an object in its own axes, mirrored.
    fn own_mesh(&self, object: &Object) -> Result<Mesh> {
        let data = self.file.id(object.mesh, "Mesh")?;
        let mut mesh = read_mesh(&data)?;
        // A mirror doubles what it is given, for each axis: what is far too
        // large, as a broken file may say, is not made.
        for mirror in &object.mirrors {
            if mesh.positions.len().max(mesh.faces.len()) > LARGEST_MIRRORED {
                return Err(Error::new("a mesh too large to be mirrored"));
            }
            let mut to = None;
            if mirror.about != 0 {
                let own = self.place(object.at)?;
                let about = self.place(mirror.about)?;
                let flat = || Error::new("an object of no size cannot mirror, nor be mirrored");
                let there = about.inverse().ok_or_else(flat)?.times(&own);
                to = Some((there, there.inverse().ok_or_else(flat)?));
            }
            mirror.apply(&mut mesh, to);
        }
        Ok(mesh)
    }

    /// Where an object stands in the scene, under its parents.
    fn place(&self, at: u64) -> Result<Matrix> {
        let mut object = self.file.id(at, "Object")?;
        let (mut at, mut seen) = (at, HashSet::new());
        // Under each parent, up to the last: the place it gives, then its
        // child's own.
        let mut under = Vec::new();
        let mut place = loop {
            let own = place::own(&object)?;
            let parent = object.pointer("parent")?;
            // A parent of another file is not known; a ring of parents has no
            // end.
            if parent == 0 || !seen.insert(at) {
                break own;
            }
            let Ok(next) = self.file.id(parent, "Object") else { break own };
            under.push((Matrix(object.matrix("parentinv")?), own));
            (object, at) = (next, parent);
        };
        for (from_parent, own) in under.iter().rev() {
            place = place.times(from_parent).times(own);
        }
        Ok(place)
    }
}

/// How many faces `MFace` a mesh of before 2.63 has, which had no others. A
/// later one may keep some beside its polygons, made from them.
fn old_faces(mesh: &View) -> Result<usize> {
    if !mesh.has("totface") || (mesh.has("totpoly") && mesh.int("totpoly")? != 0) || mesh.has("faces_num") {
        return Ok(0);
    }
    usize::try_from(mesh.int("totface")?).map_err(|_| Error::new("a mesh with a negative count"))
}

/// The triangles and quads `MFace` of a mesh. The fourth vertex of a triangle
/// is 0, which is never the fourth of a quad.
fn read_old_faces(mesh: &View, count: usize) -> Result<Vec<Vec<u32>>> {
    mesh.array(mesh.pointer("mface")?, "MFace", count)?
        .map(|face| {
            let face = face?;
            let mut corners = Vec::new();
            for name in ["v1", "v2", "v3", "v4"] {
                corners.push(face.int(name)? as u32);
            }
            if corners[3] == 0 {
                corners.pop();
            }
            Ok(corners)
        })
        .collect()
}

/// The vertices, faces and corners a mesh says it has.
fn counts(mesh: &View) -> Result<[usize; 3]> {
    let old = old_faces(mesh)?;
    if old > 0 {
        let corners = read_old_faces(mesh, old)?.iter().map(Vec::len).sum();
        let vertices = usize::try_from(mesh.int("totvert")?);
        return Ok([vertices.map_err(|_| Error::new("a mesh with a negative count"))?, old, corners]);
    }
    let mut counts = [0; 3];
    for (count, names) in
        counts.iter_mut().zip([["totvert", "verts_num"], ["totpoly", "faces_num"], ["totloop", "corners_num"]])
    {
        let name = if mesh.has(names[0]) { names[0] } else { names[1] };
        // A mesh of before 2.63 without faces.
        if !mesh.has(name) && name != "verts_num" {
            continue;
        }
        *count = usize::try_from(mesh.int(name)?).map_err(|_| Error::new("a mesh with a negative count"))?;
    }
    Ok(counts)
}

/// The modifiers of an object that are applied here, and how many of those
/// shown in the viewport are not. They are applied in order: after one that
/// is not, none is.
fn modifiers(file: &File, object: &View) -> Result<(Vec<Mirror>, usize)> {
    let (mut mirrors, mut left) = (Vec::new(), 0);
    let mut next = object.view("modifiers")?.pointer("first")?;
    let mut seen = HashSet::new();
    while next != 0 && seen.insert(next) {
        let Ok(element) = object.follow_any(next) else { break };
        // Whatever it is, it begins with the address of the next.
        next = element.first_pointer()?;
        // A file may not say what it is: it is then not applied.
        let head = element.view("modifier").ok();
        if head.and_then(|head| head.int("mode").ok()).is_some_and(|mode| mode & SHOWN == 0) {
            continue;
        }
        let mirror = if left == 0 && element.kind() == "MirrorModifierData" { Mirror::read(&element)? } else { None };
        match mirror {
            // The planes of an object of another file are not known.
            Some(mirror) if mirror.about == 0 || file.id(mirror.about, "Object").is_ok() => mirrors.push(mirror),
            _ => left += 1,
        }
    }
    Ok((mirrors, left))
}

fn read_mesh(mesh: &View) -> Result<Mesh> {
    let [vertices, faces, corners] = counts(mesh)?;
    let vertex_layers = layers(mesh, "vdata")?;
    let corner_layers = layers(mesh, "ldata")?;
    let face_layers = layers(mesh, "pdata")?;
    let attributes = attributes(mesh)?;

    let positions = if vertices == 0 {
        Vec::new()
    } else if let Some(&data) = attributes.get("position").or_else(|| vertex_layers.named.get("position")) {
        mesh.floats(data, vertices)?
    } else {
        let data = legacy(mesh, &vertex_layers, CD_MVERT, "mvert")?;
        mesh.array(data, "MVert", vertices)?
            .map(|vertex| vertex.and_then(|vertex| vertex.vector("co")))
            .collect::<Result<_>>()?
    };

    let old = old_faces(mesh)?;
    if old > 0 {
        let faces = read_old_faces(mesh, old)?;
        return checked(positions, faces);
    }
    let corner_vertices: Vec<u32> = if corners == 0 {
        Vec::new()
    } else if let Some(&data) = attributes.get(".corner_vert").or_else(|| corner_layers.named.get(".corner_vert")) {
        mesh.ints(data, corners)?
    } else {
        let data = legacy(mesh, &corner_layers, CD_MLOOP, "mloop")?;
        mesh.array(data, "MLoop", corners)?.map(|corner| Ok(corner?.int("v")? as u32)).collect::<Result<_>>()?
    };
    let offsets = ["poly_offset_indices", "face_offset_indices"].into_iter().find(|name| mesh.has(name));
    let offsets = offsets.map_or(Ok(0), |name| mesh.pointer(name))?;
    let ranges: Vec<(usize, usize)> = if faces == 0 {
        Vec::new()
    } else if offsets != 0 {
        let starts: Vec<u32> = mesh.ints(offsets, faces + 1)?;
        starts.windows(2).map(|pair| (pair[0] as usize, pair[1] as usize)).collect()
    } else {
        let data = legacy(mesh, &face_layers, CD_MPOLY, "mpoly")?;
        mesh.array(data, "MPoly", faces)?
            .map(|face| {
                let face = face?;
                let start = face.int("loopstart")? as u32 as usize;
                Ok((start, start + face.int("totloop")? as u32 as usize))
            })
            .collect::<Result<_>>()?
    };
    let faces = ranges
        .into_iter()
        .map(|(from, to)| {
            corner_vertices.get(from..to).map(<[u32]>::to_vec).ok_or_else(|| Error::new("a face out of the mesh"))
        })
        .collect::<Result<_>>()?;
    checked(positions, faces)
}

fn checked(positions: Vec<[f64; 3]>, faces: Vec<Vec<u32>>) -> Result<Mesh> {
    if faces.iter().flatten().any(|&vertex| vertex as usize >= positions.len()) {
        return Err(Error::new("a face with a vertex the mesh has not"));
    }
    Ok(Mesh { positions, faces })
}

#[derive(Default)]
struct Layers {
    named: HashMap<String, u64>,
    /// The first layer of each kind.
    of_kind: HashMap<i64, u64>,
}

/// The layers of one of the `CustomData` of a mesh.
fn layers(mesh: &View, name: &str) -> Result<Layers> {
    let mut found = Layers::default();
    if !mesh.has(name) {
        return Ok(found);
    }
    let data = mesh.view(name)?;
    let (at, count) = (data.pointer("layers")?, data.int("totlayer")?);
    if at == 0 || count <= 0 {
        return Ok(found);
    }
    for layer in mesh.array(at, "CustomDataLayer", count as usize)? {
        let layer = layer?;
        let address = layer.pointer("data")?;
        if address != 0 {
            found.named.entry(layer.text("name")?).or_insert(address);
            found.of_kind.entry(layer.int("type")?).or_insert(address);
        }
    }
    Ok(found)
}

/// The addresses of the attributes of a mesh of 5.0 or later, by name.
fn attributes(mesh: &View) -> Result<HashMap<String, u64>> {
    let mut found = HashMap::new();
    if !mesh.has("attribute_storage") {
        return Ok(found);
    }
    let storage = mesh.view("attribute_storage")?;
    let (at, count) = (storage.pointer("dna_attributes")?, storage.int("dna_attributes_num")?);
    if at == 0 || count <= 0 {
        return Ok(found);
    }
    for attribute in mesh.array(at, "Attribute", count as usize)? {
        let attribute = attribute?;
        let (name, data) = (attribute.pointer("name")?, attribute.pointer("data")?);
        // 0: an array, 1: one value for all. The latter is no way to keep a mesh.
        if name == 0 || data == 0 || attribute.int("storage_type")? != 0 {
            continue;
        }
        let array = mesh.follow(data, "AttributeArray")?;
        if array.has("is_single") && array.int("is_single")? != 0 {
            continue;
        }
        found.insert(mesh.text_at(name)?, array.pointer("data")?);
    }
    Ok(found)
}

/// Where a mesh of before 3.5 or 3.6 keeps its vertices, corners or faces.
fn legacy(mesh: &View, layers: &Layers, kind: i64, field: &str) -> Result<u64> {
    if let Some(&at) = layers.of_kind.get(&kind) {
        return Ok(at);
    }
    match mesh.has(field).then(|| mesh.pointer(field)).transpose()? {
        Some(at) if at != 0 => Ok(at),
        _ => Err(Error::new("a mesh kept in a way that is not known")),
    }
}
