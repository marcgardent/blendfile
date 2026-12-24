//! Writes mesh objects and texts to a new Blender file.
//!
//! The file is of Blender 4.5's layout, which Blender reads from 4.0 on
//! (checked with 4.5, 5.2 and 5.3). It holds the texts, the objects and their
//! meshes, and no scene: Blender opens it on an empty scene, and the objects are
//! taken from it by File › Append or `bpy.data.libraries.load`, as from the
//! files `bpy.data.libraries.write` makes.

mod layout;
mod text;

use std::collections::{HashMap, HashSet};

use layout::{Blocks, Layout, Record, cut};

use crate::{Error, Mesh, Modifier, Result};

pub use text::NewText;

/// The layout written: 4.5, subversion 92, the last of 4.5 LTS.
const VERSION: &[u8; 3] = b"405";
const SUBVERSION: i16 = 92;
/// The oldest Blender that may read it, as 4.5 says of its own files.
const MIN_VERSION: i16 = 306;
const MIN_SUBVERSION: i16 = 13;

/// The kinds of the layers of `CustomData` written.
const CD_PROP_FLOAT: i32 = 10;
const CD_PROP_INT32: i32 = 11;
const CD_PROP_INT32_2D: i32 = 46;
const CD_PROP_FLOAT3: i32 = 48;
const CD_PROP_BOOL: i32 = 50;
const CD_NUMTYPES: usize = 53;

const MESH_OBJECT: i16 = 1;
const ROT_MODE_XYZ: i16 = 1;
const SUBSURF: i32 = 1;
const MIRROR: i32 = 5;
/// Shown in the viewport, in renders, in Edit Mode.
const SHOWN_EVERYWHERE: i32 = 1 | 2 | 4;
/// `OverrideLibrary_Local`, and `Active` for the last of a stack.
const MODIFIER_LOCAL: i16 = 1;
const MODIFIER_ACTIVE: i16 = 4;
/// `UseCrease | ControlEdges`, and `UseRecursiveSubdivision` where the limit
/// surface is not used.
const SUBSURF_FLAGS: i16 = 1 << 4 | 1 << 2;
const SUBSURF_RECURSIVE: i16 = 1 << 6;
const MIRROR_AXES: [i16; 3] = [1 << 3, 1 << 4, 1 << 5];
const MIRROR_NO_MERGE: i16 = 1 << 7;
/// Blender's room for a name, its two letters of kind left out.
const NAME_ROOM: usize = 63;
/// The largest block a file of this layout holds.
const LARGEST_BLOCK: usize = i32::MAX as usize;
/// How far a matrix may be from a rotation and a scale.
const SHEAR_TOLERANCE: f64 = 1e-5;

/// A new Blender file of mesh objects and texts.
///
/// ```
/// use blendfile::{Mesh, Modifier, Writer};
///
/// let mut mesh = Mesh::default();
/// mesh.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
/// mesh.faces = vec![vec![0, 1, 2, 3]];
/// let mut file = Writer::new();
/// file.object("Retopo", mesh)
///     .smooth(true)
///     .sharp_edges([[0, 1]])
///     .modifier(Modifier::Subdivision { levels: 2, render_levels: 2, use_limit_surface: true });
/// let bytes = file.to_bytes()?;
/// # Ok::<(), blendfile::Error>(())
/// ```
#[derive(Debug, Clone, Default)]
pub struct Writer {
    objects: Vec<NewObject>,
    texts: Vec<NewText>,
}

/// A mesh object to be written, and how.
#[derive(Debug, Clone)]
pub struct NewObject {
    name: String,
    mesh: Mesh,
    matrix_world: [[f64; 4]; 4],
    smooth: bool,
    sharp_edges: Vec<[u32; 2]>,
    creases: Vec<([u32; 2], f64)>,
    modifiers: Vec<Modifier>,
}

const IDENTITY: [[f64; 4]; 4] =
    [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a mesh object, at the origin, its faces flat, no modifier. Its
    /// name is cut to Blender's 63 bytes; one already taken gets a number, as
    /// in Blender ("Retopo.001").
    pub fn object(&mut self, name: &str, mesh: Mesh) -> &mut NewObject {
        let unique = unique(name, self.objects.iter().map(|object| object.name.as_str()));
        self.objects.push(NewObject {
            name: unique,
            mesh,
            matrix_world: IDENTITY,
            smooth: false,
            sharp_edges: Vec::new(),
            creases: Vec::new(),
            modifiers: Vec::new(),
        });
        self.objects.last_mut().expect("just added")
    }

    /// The objects added, in order.
    pub fn objects(&self) -> &[NewObject] {
        &self.objects
    }

    /// Adds a text, of the Text Editor, kept in the file. Its content is read
    /// back as it is given, its lines separated by `\n`. Its name is cut and
    /// made unique among the texts as that of an [object](Self::object).
    ///
    /// ```
    /// let mut file = blendfile::Writer::new();
    /// file.text("notes.md", "# Retopo\nHello\n");
    /// let blend = blendfile::Blend::open(file.to_bytes()?)?;
    /// assert_eq!(blend.content(&blend.texts()[0])?.as_deref(), Some("# Retopo\nHello\n"));
    /// # Ok::<(), blendfile::Error>(())
    /// ```
    pub fn text(&mut self, name: &str, content: impl Into<String>) -> &mut NewText {
        let unique = unique(name, self.texts.iter().map(|text| text.name()));
        self.texts.push(NewText::new(unique, content.into()));
        self.texts.last_mut().expect("just added")
    }

    /// The texts added, in order.
    pub fn texts(&self) -> &[NewText] {
        &self.texts
    }

    /// The file. What cannot be written in it is an error: a face with a
    /// vertex the mesh has not, or of less than three corners, or that meets
    /// a vertex twice; a sharp or creased edge that no face has; a number
    /// that is not finite; a matrix with shear; a modifier [`Modifier::Other`];
    /// a text with a zero byte in its name or content.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let layout = Layout::new();
        let mut blocks = Blocks::new(&layout);
        let mut global = layout.record("FileGlobal");
        global.put("subvstr", format!("{SUBVERSION:4}").as_bytes()).short("subversion", SUBVERSION);
        global.short("minversion", MIN_VERSION).short("minsubversion", MIN_SUBVERSION);
        let at = blocks.address();
        blocks.record(b"GLOB", at, global);
        for text in &self.texts {
            text.write(&layout, &mut blocks)?;
        }
        for object in &self.objects {
            object.write(&layout, &mut blocks)?;
        }
        Ok(blocks.bytes(VERSION))
    }
}

impl NewObject {
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Where it stands in the scene: four columns, a rotation and a scale
    /// (negative or not) then a translation, without shear.
    pub fn matrix_world(&mut self, matrix: [[f64; 4]; 4]) -> &mut Self {
        self.matrix_world = matrix;
        self
    }

    /// Its faces shaded smooth, or flat as Blender makes them.
    pub fn smooth(&mut self, smooth: bool) -> &mut Self {
        self.smooth = smooth;
        self
    }

    /// Edges marked Sharp, by their two vertices in either order.
    pub fn sharp_edges(&mut self, edges: impl IntoIterator<Item = [u32; 2]>) -> &mut Self {
        self.sharp_edges.extend(edges);
        self
    }

    /// The crease of edges, from 0 to 1, by their two vertices.
    pub fn creases(&mut self, edges: impl IntoIterator<Item = ([u32; 2], f64)>) -> &mut Self {
        self.creases.extend(edges);
        self
    }

    /// A modifier, after those added before.
    pub fn modifier(&mut self, modifier: Modifier) -> &mut Self {
        self.modifiers.push(modifier);
        self
    }

    fn write(&self, layout: &Layout, blocks: &mut Blocks) -> Result<()> {
        let topology = Topology::of(&self.mesh)?;
        let (object_at, mesh_at) = (blocks.address(), blocks.address());
        let mut object = layout.record("Object");
        object.text("id.name", &format!("OB{}", self.name)).short("type", MESH_OBJECT).pointer("data", mesh_at);
        let (location, rotation, scale) = decompose(&self.matrix_world)?;
        object.floats("loc", &location).floats("rot", &rotation).floats("size", &scale);
        object.short("rotmode", ROT_MODE_XYZ).floats("dscale", &[1.0; 3]);
        object.floats("quat", &[1.0, 0.0, 0.0, 0.0]).floats("dquat", &[1.0, 0.0, 0.0, 0.0]);
        object.floats("rotAxis", &[0.0, 1.0, 0.0]).floats("drotAxis", &[0.0, 1.0, 0.0]);
        let identity: Vec<f32> = IDENTITY.iter().flatten().map(|&value| value as f32).collect();
        object.floats("parentinv", &identity).floats("constinv", &identity).floats("col", &[1.0; 4]);
        object.floats("empty_drawsize", &[1.0]).floats("dupfacesca", &[1.0]);
        // As Blender makes a new object: simulation cache, +Y track, +Z up,
        // drawn textured, plain axes for an empty, shown when instanced.
        object.short("flag", 1 << 11).short("trackflag", 1).short("upflag", 2);
        object.byte("dt", 5).byte("empty_drawtype", 2).byte("duplicator_visibility_flag", 3);
        let modifiers: Vec<u64> = self.modifiers.iter().map(|_| blocks.address()).collect();
        object.pointer("modifiers.first", modifiers.first().copied().unwrap_or(0));
        object.pointer("modifiers.last", modifiers.last().copied().unwrap_or(0));
        blocks.record(b"OB\0\0", object_at, object);
        self.write_modifiers(layout, blocks, &modifiers)?;
        self.write_mesh(layout, blocks, mesh_at, &topology)
    }

    fn write_modifiers(&self, layout: &Layout, blocks: &mut Blocks, addresses: &[u64]) -> Result<()> {
        for (k, modifier) in self.modifiers.iter().enumerate() {
            let (kind, structure, name) = match modifier {
                Modifier::Subdivision { .. } => (SUBSURF, "SubsurfModifierData", "Subdivision"),
                Modifier::Mirror { .. } => (MIRROR, "MirrorModifierData", "Mirror"),
                Modifier::Other { kind } => {
                    return Err(Error::new(format!("a modifier {kind} cannot be written")));
                }
            };
            let mut record = layout.record(structure);
            let before = if k == 0 { 0 } else { addresses[k - 1] };
            let after = addresses.get(k + 1).copied().unwrap_or(0);
            record.pointer("modifier.prev", before).pointer("modifier.next", after);
            let active = if k + 1 == addresses.len() { MODIFIER_ACTIVE } else { 0 };
            record.int("modifier.type", kind).int("modifier.mode", SHOWN_EVERYWHERE);
            record.short("modifier.flag", MODIFIER_LOCAL | active).short("modifier.ui_expand_flag", 1);
            // Unique within the object, and not 0, which says "none".
            record.int("modifier.persistent_uid", k as i32 + 1);
            let same = self.modifiers[..k].iter().filter(|other| same_kind(other, modifier)).count();
            let name = if same == 0 { name.to_string() } else { format!("{name}.{same:03}") };
            record.text("modifier.name", &name);
            match *modifier {
                Modifier::Subdivision { levels, render_levels, use_limit_surface } => {
                    let level = |levels: u32| levels.min(11) as i16;
                    record.short("levels", level(levels)).short("renderLevels", level(render_levels));
                    let flags = if use_limit_surface { SUBSURF_FLAGS } else { SUBSURF_FLAGS | SUBSURF_RECURSIVE };
                    // UVs smoothed keeping boundaries; quality 3, Blender's own.
                    record.short("flags", flags).short("uv_smooth", 4).short("quality", 3);
                }
                Modifier::Mirror { axes, merge } => {
                    let mut flag = (0..3).filter(|&axis| axes[axis]).fold(0, |flag, axis| flag | MIRROR_AXES[axis]);
                    if merge.is_none() {
                        flag |= MIRROR_NO_MERGE;
                    }
                    let tolerance = finite(merge.unwrap_or(0.001))? as f32;
                    record.short("flag", flag).floats("tolerance", &[tolerance]).floats("bisect_threshold", &[0.001]);
                    record.byte("use_correct_order_on_merge", 1);
                }
                Modifier::Other { .. } => unreachable!("refused above"),
            }
            blocks.record(b"DATA", addresses[k], record);
        }
        Ok(())
    }

    fn write_mesh(&self, layout: &Layout, blocks: &mut Blocks, at: u64, topology: &Topology) -> Result<()> {
        let mesh = &self.mesh;
        let edge = |[a, b]: [u32; 2]| {
            topology
                .edge_of
                .get(&(a.min(b), a.max(b)))
                .copied()
                .ok_or_else(|| Error::new("a sharp or creased edge no face has"))
        };
        let mut sharp = vec![false; topology.edges.len()];
        for &pair in &self.sharp_edges {
            sharp[edge(pair)? as usize] = true;
        }
        let mut crease = vec![0f32; topology.edges.len()];
        for &(pair, value) in &self.creases {
            crease[edge(pair)? as usize] = finite(value)?.clamp(0.0, 1.0) as f32;
        }
        let positions = mesh.positions.iter().flatten().map(|&value| finite(value).map(|value| value as f32));
        let positions: Vec<u8> =
            positions.collect::<Result<Vec<f32>>>()?.iter().flat_map(|v| v.to_le_bytes()).collect();
        let bools = |values: &[bool]| values.iter().map(|&value| u8::from(value)).collect::<Vec<u8>>();

        let mut vertices = vec![Layer::new(CD_PROP_FLOAT3, "position", "vec3f", positions, 12)];
        let mut edges =
            vec![Layer::new(CD_PROP_INT32_2D, ".edge_verts", "vec2i", ints(topology.edges.iter().flatten()), 8)];
        if sharp.contains(&true) {
            edges.push(Layer::new(CD_PROP_BOOL, "sharp_edge", "raw_data", bools(&sharp), 1));
        }
        if crease.iter().any(|&value| value > 0.0) {
            let bytes = crease.iter().flat_map(|value| value.to_le_bytes()).collect();
            edges.push(Layer::new(CD_PROP_FLOAT, "crease_edge", "raw_data", bytes, 4));
        }
        let mut faces = Vec::new();
        if !self.smooth && !mesh.faces.is_empty() {
            faces.push(Layer::new(CD_PROP_BOOL, "sharp_face", "raw_data", vec![1; mesh.faces.len()], 1));
        }
        let mut corners = vec![
            Layer::new(CD_PROP_INT32, ".corner_vert", "MIntProperty", ints(&topology.corner_verts), 4),
            Layer::new(CD_PROP_INT32, ".corner_edge", "MIntProperty", ints(&topology.corner_edges), 4),
        ];
        for layer in [&mut vertices, &mut edges, &mut faces, &mut corners].into_iter().flatten() {
            if layer.bytes.len() > LARGEST_BLOCK {
                return Err(Error::new("a mesh too large for a Blender file of 4.5's layout"));
            }
        }

        let mut record = layout.record("Mesh");
        record.text("id.name", &format!("ME{}", self.name));
        record.int("totvert", count(mesh.positions.len())?).int("totedge", count(topology.edges.len())?);
        record.int("totpoly", count(mesh.faces.len())?).int("totloop", count(topology.corner_verts.len())?);
        // As Blender makes a new mesh: its texture space computed, its
        // vertex groups mirrored, the remesher's settings.
        record.byte("texflag", 1).byte("editflag", 1).put("flag", &(1u16 << 14 | 1 << 8).to_le_bytes());
        record.floats("size", &[1.0; 3]).floats("remesh_voxel_size", &[0.1]).int("face_sets_color_default", 1);
        let offsets = (!mesh.faces.is_empty()).then(|| blocks.address());
        record.pointer("poly_offset_indices", offsets.unwrap_or(0));
        let mut data = Vec::new();
        for (name, layers) in [("vdata", vertices), ("edata", edges), ("pdata", faces), ("ldata", corners)] {
            data.extend(custom_data(layout, blocks, &mut record, name, layers));
        }
        blocks.record(b"ME\0\0", at, record);
        for (structure, at, count, bytes) in data {
            blocks.push(b"DATA", structure, at, count, bytes);
        }
        if let Some(offsets) = offsets {
            blocks.raw(offsets, ints(&topology.offsets));
        }
        Ok(())
    }
}

/// A name cut to Blender's room, numbered if it is taken ("Retopo.001").
fn unique<'a>(name: &str, taken: impl Iterator<Item = &'a str>) -> String {
    let taken: HashSet<&str> = taken.collect();
    let mut unique = cut(name, NAME_ROOM).to_string();
    let mut k = 0;
    while taken.contains(unique.as_str()) {
        k += 1;
        let number = format!(".{k:03}");
        unique = format!("{}{number}", cut(name, NAME_ROOM - number.len()));
    }
    unique
}

fn same_kind(a: &Modifier, b: &Modifier) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

/// One attribute of a mesh: its kind, name, the structure its data is told
/// as, its bytes, and the size of one element.
struct Layer {
    kind: i32,
    name: &'static str,
    structure: &'static str,
    bytes: Vec<u8>,
    size: usize,
}

impl Layer {
    fn new(kind: i32, name: &'static str, structure: &'static str, bytes: Vec<u8>, size: usize) -> Self {
        Self { kind, name, structure, bytes, size }
    }
}

/// Fills one `CustomData` of a mesh; gives the blocks of data to write
/// after the mesh: the layers, then the data of each.
fn custom_data(
    layout: &Layout,
    blocks: &mut Blocks,
    mesh: &mut Record,
    name: &str,
    layers: Vec<Layer>,
) -> Vec<(&'static str, u64, usize, Vec<u8>)> {
    let mut typemap = [-1i32; CD_NUMTYPES];
    let mut records = Vec::new();
    let mut data = Vec::new();
    let mut offset = 0;
    let layers_at = if layers.is_empty() { 0 } else { blocks.address() };
    for (k, layer) in layers.iter().enumerate() {
        let at = blocks.address();
        let first = &mut typemap[layer.kind as usize];
        if *first < 0 {
            *first = k as i32;
        }
        let mut record = layout.record("CustomDataLayer");
        record.int("type", layer.kind).int("offset", offset).text("name", layer.name).pointer("data", at);
        offset += layer.size as i32;
        records.extend(record.bytes);
        // A structure for each element, or raw bytes.
        let count = if layer.structure == "raw_data" { 1 } else { layer.bytes.len() / layer.size };
        data.push((layer.structure, at, count, layer.bytes.clone()));
    }
    let typemap: Vec<u8> = typemap.iter().flat_map(|value| value.to_le_bytes()).collect();
    let count = layers.len() as i32;
    mesh.pointer(&format!("{name}.layers"), layers_at).put(&format!("{name}.typemap"), &typemap);
    mesh.int(&format!("{name}.totlayer"), count).int(&format!("{name}.maxlayer"), count);
    mesh.int(&format!("{name}.totsize"), offset);
    if layers.is_empty() {
        return data;
    }
    debug_assert_eq!(records.len(), layers.len() * layout.size("CustomDataLayer"));
    let mut blocks_of = vec![("CustomDataLayer", layers_at, layers.len(), records)];
    blocks_of.extend(data);
    blocks_of
}

/// The edges of a mesh, in the order its faces meet them, and its corners.
struct Topology {
    edges: Vec<[u32; 2]>,
    edge_of: HashMap<(u32, u32), u32>,
    corner_verts: Vec<u32>,
    corner_edges: Vec<u32>,
    offsets: Vec<u32>,
}

impl Topology {
    fn of(mesh: &Mesh) -> Result<Self> {
        let vertices = mesh.positions.len();
        let mut topology = Self {
            edges: Vec::new(),
            edge_of: HashMap::new(),
            corner_verts: Vec::new(),
            corner_edges: Vec::new(),
            offsets: vec![0],
        };
        for face in &mesh.faces {
            if face.len() < 3 {
                return Err(Error::new("a face of less than three corners"));
            }
            if face.iter().any(|&vertex| vertex as usize >= vertices) {
                return Err(Error::new("a face with a vertex the mesh has not"));
            }
            let mut seen = HashSet::new();
            if !face.iter().all(|vertex| seen.insert(vertex)) {
                return Err(Error::new("a face that meets a vertex twice"));
            }
            for (k, &a) in face.iter().enumerate() {
                let b = face[(k + 1) % face.len()];
                let next = u32::try_from(topology.edges.len()).map_err(|_| too_large())?;
                let edge = *topology.edge_of.entry((a.min(b), a.max(b))).or_insert(next);
                if edge == next {
                    topology.edges.push([a, b]);
                }
                topology.corner_verts.push(a);
                topology.corner_edges.push(edge);
            }
            topology.offsets.push(u32::try_from(topology.corner_verts.len()).map_err(|_| too_large())?);
        }
        Ok(topology)
    }
}

fn too_large() -> Error {
    Error::new("a mesh too large for a Blender file of 4.5's layout")
}

fn count(value: usize) -> Result<i32> {
    i32::try_from(value).map_err(|_| too_large())
}

fn finite(value: f64) -> Result<f64> {
    if value.is_finite() { Ok(value) } else { Err(Error::new("a number that is not finite")) }
}

fn ints<'a>(values: impl IntoIterator<Item = &'a u32>) -> Vec<u8> {
    values.into_iter().flat_map(|value| value.to_le_bytes()).collect()
}

/// A matrix as Blender keeps an object's place: its location, its rotation
/// in Euler angles XYZ, its scale. A mirroring matrix gets a negative scale
/// on all three axes, as Blender gives it.
fn decompose(matrix: &[[f64; 4]; 4]) -> Result<([f32; 3], [f32; 3], [f32; 3])> {
    for value in matrix.iter().flatten() {
        finite(*value)?;
    }
    let column = |k: usize| [matrix[k][0], matrix[k][1], matrix[k][2]];
    let [x, y, z] = [column(0), column(1), column(2)];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross =
        |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let sign = if dot(cross(x, y), z) < 0.0 { -1.0 } else { 1.0 };
    let scale = [x, y, z].map(|axis| sign * dot(axis, axis).sqrt());
    let affine = (0..3).all(|k| matrix[k][3].abs() <= SHEAR_TOLERANCE) && (matrix[3][3] - 1.0).abs() <= SHEAR_TOLERANCE;
    if !affine || scale.iter().any(|&s| s.abs() < f64::MIN_POSITIVE) {
        return Err(Error::new("a matrix that is not a rotation, a scale and a translation"));
    }
    let r = [x, y, z].iter().zip(scale).map(|(axis, s)| axis.map(|value| value / s)).collect::<Vec<_>>();
    if [(0, 1), (0, 2), (1, 2)].iter().any(|&(a, b)| dot(r[a], r[b]).abs() > SHEAR_TOLERANCE) {
        return Err(Error::new("a matrix with shear, which an object cannot have"));
    }
    // R = Rz Ry Rx, by columns, as Blender takes it apart.
    let cy = r[0][0].hypot(r[0][1]);
    let rotation = if cy > 16.0 * f64::from(f32::EPSILON) {
        [r[1][2].atan2(r[2][2]), (-r[0][2]).atan2(cy), r[0][1].atan2(r[0][0])]
    } else {
        [(-r[2][1]).atan2(r[1][1]), (-r[0][2]).atan2(cy), 0.0]
    };
    let narrow = |values: [f64; 3]| values.map(|value| value as f32);
    Ok((narrow([matrix[3][0], matrix[3][1], matrix[3][2]]), narrow(rotation), narrow(scale)))
}
