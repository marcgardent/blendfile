//! The layout of the structures, as the file tells it, and what is read by it.

use std::collections::HashMap;

use crate::file::File;
use crate::{Error, Result};

pub(crate) struct Dna {
    structures: Vec<Structure>,
    by_name: HashMap<String, usize>,
    pointer: usize,
}

struct Structure {
    name: String,
    size: usize,
    fields: HashMap<String, Field>,
}

struct Field {
    kind: String,
    from: usize,
    size: usize,
}

/// A cursor that checks.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let to = self.at.checked_add(count);
        let taken = to.and_then(|to| self.bytes.get(self.at..to));
        self.at += count;
        taken.ok_or_else(broken)
    }

    fn int(&mut self) -> Result<usize> {
        let value = i32::from_le_bytes(self.take(4)?.try_into().unwrap());
        usize::try_from(value).map_err(|_| broken())
    }

    fn short(&mut self) -> Result<usize> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()).into())
    }

    /// The next part, which begins with its four letters on a multiple of four.
    fn part(&mut self, letters: &[u8; 4]) -> Result<()> {
        self.at = self.at.next_multiple_of(4);
        if self.take(4)? == letters { Ok(()) } else { Err(broken()) }
    }

    fn texts(&mut self) -> Result<Vec<&'a str>> {
        let count = self.int()?;
        let mut texts = Vec::new();
        for _ in 0..count {
            let rest = self.bytes.get(self.at..).ok_or_else(broken)?;
            let length = rest.iter().position(|&byte| byte == 0).ok_or_else(broken)?;
            texts.push(std::str::from_utf8(&rest[..length]).map_err(|_| broken())?);
            self.at += length + 1;
        }
        Ok(texts)
    }
}

fn broken() -> Error {
    Error::new("the layout the file tells is broken")
}

impl Dna {
    pub(crate) fn read(bytes: &[u8], pointer: usize) -> Result<Self> {
        let mut reader = Reader { bytes, at: 0 };
        reader.part(b"SDNA")?;
        reader.part(b"NAME")?;
        let names = reader.texts()?;
        reader.part(b"TYPE")?;
        let types = reader.texts()?;
        reader.part(b"TLEN")?;
        let sizes = types.iter().map(|_| reader.short()).collect::<Result<Vec<_>>>()?;
        reader.part(b"STRC")?;
        let count = reader.int()?;
        let mut structures = Vec::new();
        let mut by_name = HashMap::new();
        for k in 0..count {
            let kind = reader.short()?;
            let mut fields = HashMap::new();
            let mut from = 0;
            for _ in 0..reader.short()? {
                let (kind, name) = (reader.short()?, reader.short()?);
                let (kind, size_of) = (*types.get(kind).ok_or_else(broken)?, sizes[kind]);
                let name = *names.get(name).ok_or_else(broken)?;
                let one = if name.starts_with('*') || name.starts_with("(*") { pointer } else { size_of };
                // "co[3]": a name, and how many of it.
                let mut parts = name.split('[');
                let plain =
                    parts.next().unwrap_or_default().trim_start_matches(['*', '(']).trim_end_matches([')', '(']);
                let mut size = one;
                for part in parts {
                    let times: usize = part.trim_end_matches(']').parse().map_err(|_| broken())?;
                    size = size.checked_mul(times).ok_or_else(broken)?;
                }
                fields.insert(plain.to_string(), Field { kind: kind.to_string(), from, size });
                from = from.checked_add(size).ok_or_else(broken)?;
            }
            let name = types.get(kind).ok_or_else(broken)?.to_string();
            by_name.insert(name.clone(), k);
            structures.push(Structure { name, size: sizes[kind], fields });
        }
        Ok(Self { structures, by_name, pointer })
    }

    /// The structure of that index, if it has that name.
    pub(crate) fn structure_of(&self, index: usize, name: &str) -> Option<usize> {
        self.structures.get(index).filter(|structure| structure.name == name).map(|_| index)
    }
}

/// One structure, read by the names of its fields.
#[derive(Clone, Copy)]
pub(crate) struct View<'a> {
    file: &'a File,
    /// The block of the ID it belongs to, whose addresses it holds.
    owner: usize,
    structure: &'a Structure,
    bytes: &'a [u8],
}

impl<'a> View<'a> {
    pub(crate) fn new(file: &'a File, owner: usize, structure: usize, bytes: &'a [u8]) -> Result<Self> {
        let structure = file.dna().structures.get(structure).ok_or_else(broken)?;
        let bytes = bytes.get(..structure.size).ok_or_else(|| Error::new(format!("a {} cut short", structure.name)))?;
        Ok(Self { file, owner, structure, bytes })
    }

    /// The name of the structure.
    pub(crate) fn kind(&self) -> &'a str {
        &self.structure.name
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.structure.fields.contains_key(name)
    }

    fn field(&self, name: &str) -> Result<(&'a Field, &'a [u8])> {
        let missing = || Error::new(format!("a {} has no {name}", self.structure.name));
        let field = self.structure.fields.get(name).ok_or_else(missing)?;
        Ok((field, self.bytes.get(field.from..field.from + field.size).ok_or_else(missing)?))
    }

    pub(crate) fn int(&self, name: &str) -> Result<i64> {
        let (field, bytes) = self.field(name)?;
        Ok(match (field.kind.as_str(), bytes) {
            ("char" | "int8_t", &[a, ..]) => (a as i8).into(),
            ("uchar" | "uint8_t", &[a, ..]) => a.into(),
            ("short", &[a, b, ..]) => i16::from_le_bytes([a, b]).into(),
            ("ushort", &[a, b, ..]) => u16::from_le_bytes([a, b]).into(),
            ("int", &[a, b, c, d, ..]) => i32::from_le_bytes([a, b, c, d]).into(),
            _ => return Err(Error::new(format!("the {name} of a {} is not a whole number", self.structure.name))),
        })
    }

    fn real_numbers(&self, name: &str) -> Result<Vec<f64>> {
        let (field, bytes) = self.field(name)?;
        if field.kind != "float" {
            return Err(Error::new(format!("the {name} of a {} is not a number", self.structure.name)));
        }
        Ok(bytes.as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b).into()).collect())
    }

    fn reals<const N: usize>(&self, name: &str) -> Result<[f64; N]> {
        let numbers = self.real_numbers(name)?;
        numbers.try_into().map_err(|_| Error::new(format!("the {name} of a {} is not of {N}", self.structure.name)))
    }

    pub(crate) fn real(&self, name: &str) -> Result<f64> {
        Ok(self.reals::<1>(name)?[0])
    }

    pub(crate) fn vector(&self, name: &str) -> Result<[f64; 3]> {
        self.reals(name)
    }

    pub(crate) fn quaternion(&self, name: &str) -> Result<[f64; 4]> {
        self.reals(name)
    }

    /// A matrix as Blender keeps it: its columns, one after the other.
    pub(crate) fn matrix(&self, name: &str) -> Result<[[f64; 4]; 4]> {
        let numbers: [f64; 16] = self.reals(name)?;
        Ok(std::array::from_fn(|column| std::array::from_fn(|row| numbers[4 * column + row])))
    }

    pub(crate) fn text(&self, name: &str) -> Result<String> {
        Ok(text(self.field(name)?.1))
    }

    fn address(&self, bytes: &[u8]) -> Result<u64> {
        match (self.file.dna().pointer, bytes) {
            (8, &[a, b, c, d, e, f, g, h, ..]) => Ok(u64::from_le_bytes([a, b, c, d, e, f, g, h])),
            (4, &[a, b, c, d, ..]) => Ok(u32::from_le_bytes([a, b, c, d]).into()),
            _ => Err(broken()),
        }
    }

    pub(crate) fn pointer(&self, name: &str) -> Result<u64> {
        self.address(self.field(name)?.1)
    }

    /// The address it begins with.
    pub(crate) fn first_pointer(&self) -> Result<u64> {
        self.address(self.bytes)
    }

    /// A structure within this one.
    pub(crate) fn view(&self, name: &str) -> Result<View<'a>> {
        let (field, bytes) = self.field(name)?;
        View::new(self.file, self.owner, self.named(&field.kind)?, bytes)
    }

    fn named(&self, name: &str) -> Result<usize> {
        let missing = || Error::new(format!("the file does not say what a {name} is"));
        self.file.dna().by_name.get(name).copied().ok_or_else(missing)
    }

    /// The structure at an address, taken for one of that name.
    pub(crate) fn follow(&self, address: u64, name: &str) -> Result<View<'a>> {
        View::new(self.file, self.owner, self.named(name)?, self.file.data(self.owner, address)?.0)
    }

    /// The structure at an address, whatever it is.
    pub(crate) fn follow_any(&self, address: u64) -> Result<View<'a>> {
        let (bytes, structure) = self.file.data(self.owner, address)?;
        View::new(self.file, self.owner, structure, bytes)
    }

    /// `count` structures of that name at an address, end to end.
    pub(crate) fn array(
        &self,
        address: u64,
        name: &str,
        count: usize,
    ) -> Result<impl Iterator<Item = Result<View<'a>>> + use<'a>> {
        let structure = self.named(name)?;
        let size = self.file.dna().structures[structure].size;
        let bytes = self.numbers(address, count, size)?;
        let (file, owner) = (self.file, self.owner);
        Ok(bytes.chunks_exact(size).map(move |bytes| View::new(file, owner, structure, bytes)))
    }

    /// The bytes of `count` elements of `size` bytes at an address.
    fn numbers(&self, address: u64, count: usize, size: usize) -> Result<&'a [u8]> {
        let short = || Error::new("a mesh has less data than it says");
        let bytes = self.file.data(self.owner, address)?.0;
        if size == 0 {
            return Err(broken());
        }
        count.checked_mul(size).and_then(|length| bytes.get(..length)).ok_or_else(short)
    }

    /// `count` positions at an address.
    pub(crate) fn floats(&self, address: u64, count: usize) -> Result<Vec<[f64; 3]>> {
        let bytes = self.numbers(address, count, 12)?;
        let one = |b: &[u8]| f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        Ok(bytes.as_chunks::<12>().0.iter().map(|b| [one(b), one(&b[4..]), one(&b[8..])]).collect())
    }

    /// `count` indices at an address.
    pub(crate) fn ints(&self, address: u64, count: usize) -> Result<Vec<u32>> {
        let bytes = self.numbers(address, count, 4)?;
        Ok(bytes.as_chunks::<4>().0.iter().map(|&b| u32::from_le_bytes(b)).collect())
    }

    /// The text at an address.
    pub(crate) fn text_at(&self, address: u64) -> Result<String> {
        Ok(text(self.bytes_at(address)?))
    }

    /// The bytes of the text at an address, without its zero.
    pub(crate) fn bytes_at(&self, address: u64) -> Result<&'a [u8]> {
        Ok(until_zero(self.file.data(self.owner, address)?.0))
    }
}

/// A text, up to its zero.
fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(until_zero(bytes)).into_owned()
}

fn until_zero(bytes: &[u8]) -> &[u8] {
    let length = bytes.iter().position(|&byte| byte == 0).unwrap_or(bytes.len());
    &bytes[..length]
}
