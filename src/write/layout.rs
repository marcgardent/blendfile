//! The structures written, the DNA that tells them, and the file's blocks.
//!
//! The DNA tells only the fields written, by the names Blender 4.5 gives them
//! in its files. Blender reads its structures by the names of their fields,
//! and gives zero to those a file lacks, as it does with any older file.

use std::collections::HashMap;

/// The sizes of the types that are not structures.
const PRIMITIVES: &[(&str, usize)] =
    &[("char", 1), ("uchar", 1), ("short", 2), ("ushort", 2), ("int", 4), ("float", 4), ("void", 0)];

/// The structures, each with the fields written. The first is that of raw
/// data. Blender refuses a file whose DNA has no `ListBase`, nor `Library`,
/// and one whose structure is not the size of its fields.
const STRUCTURES: &[(&str, &[&str])] = &[
    ("raw_data", &[]),
    ("ListBase", &["void *first", "void *last"]),
    ("ID", &["void *next", "void *prev", "char name[66]", "short flag", "int tag", "int us"]),
    ("Library", &["ID id"]),
    ("vec3f", &["float x", "float y", "float z"]),
    ("vec2i", &["int x", "int y"]),
    ("MIntProperty", &["int i"]),
    (
        "CustomDataLayer",
        &[
            "int type",
            "int offset",
            "int flag",
            "int active",
            "int active_rnd",
            "int active_clone",
            "int active_mask",
            "int uid",
            "char name[68]",
            "void *data",
        ],
    ),
    (
        "CustomData",
        &["CustomDataLayer *layers", "int typemap[53]", "int totlayer", "int maxlayer", "int totsize", "int _pad0"],
    ),
    (
        "Mesh",
        &[
            "ID id",
            "int totvert",
            "int totedge",
            "int totpoly",
            "int totloop",
            "int *poly_offset_indices",
            "CustomData vdata",
            "CustomData edata",
            "CustomData pdata",
            "CustomData ldata",
            "float size[3]",
            "char texflag",
            "char editflag",
            "ushort flag",
            "float remesh_voxel_size",
            "int face_sets_color_default",
        ],
    ),
    (
        "ModifierData",
        &[
            "ModifierData *next",
            "ModifierData *prev",
            "int type",
            "int mode",
            "short flag",
            "short ui_expand_flag",
            "int persistent_uid",
            "char name[64]",
        ],
    ),
    (
        "SubsurfModifierData",
        &[
            "ModifierData modifier",
            "short subdivType",
            "short levels",
            "short renderLevels",
            "short flags",
            "short uv_smooth",
            "short quality",
        ],
    ),
    (
        "MirrorModifierData",
        &[
            "ModifierData modifier",
            "short flag",
            "short _pad1",
            "float tolerance",
            "float bisect_threshold",
            "uchar use_correct_order_on_merge",
            "char _pad2[3]",
            "Object *mirror_ob",
        ],
    ),
    (
        "Object",
        &[
            "ID id",
            "short type",
            "short rotmode",
            "void *data",
            "Object *parent",
            "ListBase modifiers",
            "float loc[3]",
            "float dloc[3]",
            "float size[3]",
            "float dscale[3]",
            "float rot[3]",
            "float drot[3]",
            "float quat[4]",
            "float dquat[4]",
            "float rotAxis[3]",
            "float drotAxis[3]",
            "float rotAngle",
            "float drotAngle",
            "float parentinv[4][4]",
            "float constinv[4][4]",
            "float col[4]",
            "float empty_drawsize",
            "float dupfacesca",
            "short flag",
            "short trackflag",
            "short upflag",
            "char dt",
            "char empty_drawtype",
            "char duplicator_visibility_flag",
            "char _pad3[7]",
        ],
    ),
    ("TextLine", &["TextLine *next", "TextLine *prev", "char *line", "char *format", "int len", "char _pad0[4]"]),
    (
        "Text",
        &[
            "ID id",
            "char _pad1[4]",
            "char *name",
            "int flags",
            "char _pad0[4]",
            "ListBase lines",
            "TextLine *curl",
            "TextLine *sell",
        ],
    ),
    ("FileGlobal", &["char subvstr[4]", "short subversion", "short minversion", "short minsubversion", "short _pad4"]),
];

const POINTER: usize = 8;

struct Field {
    kind: String,
    name: String,
    /// Its name bare, without stars nor brackets.
    plain: String,
    from: usize,
    size: usize,
}

struct Structure {
    name: String,
    size: usize,
    fields: Vec<Field>,
}

pub(super) struct Layout {
    structures: Vec<Structure>,
    index: HashMap<String, usize>,
}

impl Layout {
    pub(super) fn new() -> Self {
        let mut structures: Vec<Structure> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        for &(name, fields) in STRUCTURES {
            let mut from = 0;
            let mut made = Vec::new();
            for field in fields {
                let (kind, full) = field.split_once(' ').expect("a field is a type and a name");
                let mut size = if full.starts_with('*') {
                    POINTER
                } else if let Some(&(_, size)) = PRIMITIVES.iter().find(|(primitive, _)| *primitive == kind) {
                    size
                } else {
                    structures[index[kind]].size
                };
                let mut parts = full.split('[');
                let plain = parts.next().unwrap_or_default().trim_start_matches('*').to_string();
                for part in parts {
                    size *= part.trim_end_matches(']').parse::<usize>().expect("a count");
                }
                made.push(Field { kind: kind.to_string(), name: full.to_string(), plain, from, size });
                from += size;
            }
            index.insert(name.to_string(), structures.len());
            structures.push(Structure { name: name.to_string(), size: from, fields: made });
        }
        Self { structures, index }
    }

    pub(super) fn size(&self, structure: &str) -> usize {
        self.structures[self.index[structure]].size
    }

    pub(super) fn record(&self, name: &str) -> Record<'_> {
        let structure = &self.structures[self.index[name]];
        Record { layout: self, structure, bytes: vec![0; structure.size] }
    }

    /// The block `DNA1`.
    fn dna(&self) -> Vec<u8> {
        let mut types: Vec<&str> = PRIMITIVES.iter().map(|&(name, _)| name).collect();
        let mut names: Vec<&str> = Vec::new();
        let mut members = Vec::new();
        for structure in &self.structures {
            let kind = at(&mut types, &structure.name);
            let fields: Vec<(usize, usize)> = structure
                .fields
                .iter()
                .map(|field| (at(&mut types, &field.kind), at(&mut names, &field.name)))
                .collect();
            members.push((kind, fields));
        }
        let size_of = |name: &str| match PRIMITIVES.iter().find(|(primitive, _)| *primitive == name) {
            Some(&(_, size)) => size,
            // A type only pointed at, which the file does not hold.
            None => self.index.get(name).map_or(0, |&k| self.structures[k].size),
        };
        let mut out = b"SDNA".to_vec();
        let texts = |out: &mut Vec<u8>, part: &[u8; 4], list: &[&str]| {
            out.extend(part);
            out.extend(count(list.len()));
            for text in list {
                out.extend(text.as_bytes());
                out.push(0);
            }
            out.resize(out.len().next_multiple_of(4), 0);
        };
        texts(&mut out, b"NAME", &names);
        texts(&mut out, b"TYPE", &types);
        out.extend(b"TLEN");
        for kind in &types {
            out.extend(short(size_of(kind)));
        }
        out.resize(out.len().next_multiple_of(4), 0);
        out.extend(b"STRC");
        out.extend(count(members.len()));
        for (kind, fields) in members {
            out.extend(short(kind));
            out.extend(short(fields.len()));
            for (kind, name) in fields {
                out.extend(short(kind));
                out.extend(short(name));
            }
        }
        out
    }
}

/// Where a text is in a list, added if it is not.
fn at<'a>(list: &mut Vec<&'a str>, text: &'a str) -> usize {
    list.iter().position(|&known| known == text).unwrap_or_else(|| {
        list.push(text);
        list.len() - 1
    })
}

fn count(value: usize) -> [u8; 4] {
    i32::try_from(value).expect("a count that fits a file").to_le_bytes()
}

fn short(value: usize) -> [u8; 2] {
    i16::try_from(value).expect("a DNA that fits its shorts").to_le_bytes()
}

/// One structure being filled, by the names of its fields; "id.name" reaches
/// into a structure within.
pub(super) struct Record<'a> {
    layout: &'a Layout,
    structure: &'a Structure,
    pub(super) bytes: Vec<u8>,
}

impl Record<'_> {
    fn slot(&mut self, path: &str) -> &mut [u8] {
        let mut structure = self.structure;
        let mut from = 0;
        let mut parts = path.split('.').peekable();
        while let Some(part) = parts.next() {
            let field = structure.fields.iter().find(|field| field.plain == part);
            let field = field.unwrap_or_else(|| panic!("{} has no {part}", structure.name));
            from += field.from;
            if parts.peek().is_none() {
                return &mut self.bytes[from..from + field.size];
            }
            structure = &self.layout.structures[self.layout.index[&field.kind]];
        }
        unreachable!("a path names a field")
    }

    pub(super) fn put(&mut self, path: &str, bytes: &[u8]) -> &mut Self {
        self.slot(path)[..bytes.len()].copy_from_slice(bytes);
        self
    }

    pub(super) fn int(&mut self, path: &str, value: i32) -> &mut Self {
        self.put(path, &value.to_le_bytes())
    }

    pub(super) fn short(&mut self, path: &str, value: i16) -> &mut Self {
        self.put(path, &value.to_le_bytes())
    }

    pub(super) fn byte(&mut self, path: &str, value: u8) -> &mut Self {
        self.put(path, &[value])
    }

    pub(super) fn floats(&mut self, path: &str, values: &[f32]) -> &mut Self {
        let bytes: Vec<u8> = values.iter().flat_map(|value| value.to_le_bytes()).collect();
        self.put(path, &bytes)
    }

    pub(super) fn pointer(&mut self, path: &str, address: u64) -> &mut Self {
        self.put(path, &address.to_le_bytes())
    }

    /// A text, cut to its room on a character's boundary, ended by a zero.
    pub(super) fn text(&mut self, path: &str, text: &str) -> &mut Self {
        let slot = self.slot(path);
        let length = cut(text, slot.len() - 1).len();
        slot[..length].copy_from_slice(&text.as_bytes()[..length]);
        slot[length..].fill(0);
        self
    }
}

/// The longest beginning of a text that holds in `room` bytes.
pub(super) fn cut(text: &str, room: usize) -> &str {
    let mut length = text.len().min(room);
    while !text.is_char_boundary(length) {
        length -= 1;
    }
    &text[..length]
}

struct Block {
    code: [u8; 4],
    structure: usize,
    address: u64,
    count: usize,
    bytes: Vec<u8>,
}

/// The blocks of a file, in order: an ID, then the data it owns.
pub(super) struct Blocks<'a> {
    layout: &'a Layout,
    blocks: Vec<Block>,
    next: u64,
}

impl<'a> Blocks<'a> {
    pub(super) fn new(layout: &'a Layout) -> Self {
        Self { layout, blocks: Vec::new(), next: 0 }
    }

    /// An address no other block has. Blender only matches them.
    pub(super) fn address(&mut self) -> u64 {
        self.next += 16;
        self.next
    }

    /// A block of `count` structures, end to end.
    pub(super) fn push(&mut self, code: &[u8; 4], structure: &str, address: u64, count: usize, bytes: Vec<u8>) {
        let structure = self.layout.index[structure];
        self.blocks.push(Block { code: *code, structure, address, count, bytes });
    }

    pub(super) fn record(&mut self, code: &[u8; 4], address: u64, record: Record) {
        let name = record.structure.name.clone();
        self.push(code, &name, address, 1, record.bytes);
    }

    pub(super) fn raw(&mut self, address: u64, bytes: Vec<u8>) {
        self.push(b"DATA", "raw_data", address, 1, bytes);
    }

    /// The file: its header ("BLENDER", 8-byte pointers, little-endian, the
    /// version), its blocks, the DNA, the end.
    pub(super) fn bytes(self, version: &[u8; 3]) -> Vec<u8> {
        let mut out = b"BLENDER-v".to_vec();
        out.extend(version);
        let block = |out: &mut Vec<u8>, code: &[u8; 4], structure: usize, address: u64, number: usize, bytes: &[u8]| {
            out.extend(code);
            out.extend(count(bytes.len()));
            out.extend(address.to_le_bytes());
            out.extend(count(structure));
            out.extend(count(number));
            out.extend(bytes);
        };
        for b in &self.blocks {
            block(&mut out, &b.code, b.structure, b.address, b.count, &b.bytes);
        }
        let address = self.next + 16;
        block(&mut out, b"DNA1", 0, address, 1, &self.layout.dna());
        block(&mut out, b"ENDB", 0, 0, 0, &[]);
        out
    }
}
