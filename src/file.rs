//! The file: decompressed, cut into its blocks, its DNA read.

use std::collections::HashMap;
use std::io::Read;

use flate2::read::MultiGzDecoder;
use ruzstd::decoding::StreamingDecoder;
use ruzstd::decoding::errors::{FrameDecoderError, ReadFrameHeaderError};

use crate::dna::{Dna, View};
use crate::{Error, Result};

/// A file that would be larger, once decompressed, is refused.
const LARGEST: usize = 1 << 30;

pub(crate) struct File {
    bytes: Vec<u8>,
    dna: Dna,
    blocks: Vec<Block>,
    /// The blocks of data of each ID, by address: an address is that of one
    /// block only within its ID.
    owned: HashMap<(usize, u64), usize>,
    /// The blocks of the IDs (objects, meshes), by address.
    ids: HashMap<u64, usize>,
}

struct Block {
    code: [u8; 4],
    structure: usize,
    address: u64,
    from: usize,
    to: usize,
}

impl File {
    pub(crate) fn open(bytes: Vec<u8>) -> Result<Self> {
        let bytes = decompressed(bytes)?;
        let head = bytes.get(..12).filter(|head| head.starts_with(b"BLENDER"));
        let head = head.ok_or_else(|| Error::new("not a Blender file"))?;
        // Up to 4.x "BLENDER-v405", from 5.0 "BLENDER17-01v0500".
        let (pointer, order, mut at, long) = match head[7] {
            b'_' => (4, head[8], 12, false),
            b'-' => (8, head[8], 12, false),
            b'1' if &head[7..12] == b"17-01" => (8, *bytes.get(12).unwrap_or(&0), 17, true),
            _ => return Err(Error::new("a Blender file of a format that is not known")),
        };
        if order != b'v' {
            return Err(Error::new("a Blender file of a big-endian machine"));
        }
        let cut = || Error::new("the file is cut short");
        let mut blocks = Vec::new();
        let mut dna = None;
        loop {
            let int = |k: usize| bytes.get(at + k..at + k + 4).map(|b| i32::from_le_bytes(b.try_into().unwrap()));
            let long_int = |k: usize| bytes.get(at + k..at + k + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()));
            let code: [u8; 4] = bytes.get(at..at + 4).ok_or_else(cut)?.try_into().unwrap();
            if &code == b"ENDB" {
                break;
            }
            let (size, length, address, structure) = match (long, pointer) {
                (true, _) => (32, long_int(16).and_then(|n| usize::try_from(n).ok()), long_int(8), int(4)),
                (false, 8) => (24, int(4).and_then(|n| usize::try_from(n).ok()), long_int(8), int(16)),
                _ => (20, int(4).and_then(|n| usize::try_from(n).ok()), int(8).map(|n| n as u32 as u64), int(12)),
            };
            let (length, address) = (length.ok_or_else(cut)?, address.ok_or_else(cut)?);
            let structure = usize::try_from(structure.ok_or_else(cut)?).map_err(|_| cut())?;
            let from = at + size;
            let to = from.checked_add(length).filter(|&to| to <= bytes.len()).ok_or_else(cut)?;
            if &code == b"DNA1" {
                dna = Some(Dna::read(&bytes[from..to], pointer)?);
            }
            blocks.push(Block { code, structure, address, from, to });
            at = to;
        }
        let dna = dna.ok_or_else(|| Error::new("the file does not say how it is laid out"))?;
        let mut ids = HashMap::new();
        let mut owned = HashMap::new();
        let mut owner = usize::MAX;
        for (k, block) in blocks.iter().enumerate() {
            if &block.code == b"DATA" {
                owned.entry((owner, block.address)).or_insert(k);
            } else {
                owner = k;
                // A block "ID" stands for one of another file.
                if &block.code != b"ID\0\0" {
                    ids.entry(block.address).or_insert(k);
                }
            }
        }
        Ok(Self { bytes, dna, blocks, owned, ids })
    }

    /// The addresses of the blocks of a kind.
    pub(crate) fn blocks_of(&self, code: &[u8; 4]) -> Vec<u64> {
        self.blocks.iter().filter(|block| &block.code == code).map(|block| block.address).collect()
    }

    /// The ID at an address, if it is of that structure.
    pub(crate) fn id(&self, address: u64, name: &str) -> Result<View<'_>> {
        let missing = || Error::new(format!("a {name} is missing from the file"));
        let &k = self.ids.get(&address).ok_or_else(missing)?;
        let block = &self.blocks[k];
        let structure = self.dna.structure_of(block.structure, name).ok_or_else(missing)?;
        View::new(self, k, structure, &self.bytes[block.from..block.to])
    }

    /// The block of data at `address` among those of an ID: its bytes from
    /// there on, and its structure. The address is that of its beginning.
    pub(crate) fn data(&self, owner: usize, address: u64) -> Result<(&[u8], usize)> {
        let &k = self.owned.get(&(owner, address)).ok_or_else(|| Error::new("data is missing from the file"))?;
        let block = &self.blocks[k];
        Ok((&self.bytes[block.from..block.to], block.structure))
    }

    /// The bytes of the file, once decompressed.
    pub(crate) fn size(&self) -> usize {
        self.bytes.len()
    }

    pub(crate) fn dna(&self) -> &Dna {
        &self.dna
    }
}

fn decompressed(bytes: Vec<u8>) -> Result<Vec<u8>> {
    let failed = |error: &dyn std::fmt::Display| Error::new(format!("the file cannot be decompressed: {error}"));
    let mut out = Vec::new();
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut reader = MultiGzDecoder::new(&bytes[..]).take(LARGEST as u64 + 1);
        reader.read_to_end(&mut out).map_err(|error| failed(&error))?;
    } else if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        // Many frames, one after the other, then a table to be skipped.
        let mut rest = &bytes[..];
        while !rest.is_empty() && out.len() <= LARGEST {
            let mut tail = rest;
            match StreamingDecoder::new(&mut tail) {
                Ok(decoder) => {
                    let room = (LARGEST + 1 - out.len()) as u64;
                    decoder.take(room).read_to_end(&mut out).map_err(|error| failed(&error))?;
                }
                Err(FrameDecoderError::ReadFrameHeaderError(ReadFrameHeaderError::SkipFrame { length, .. })) => {
                    let skipped = 8usize.checked_add(length as usize).and_then(|skipped| rest.get(skipped..));
                    tail = skipped.ok_or_else(|| Error::new("the file is cut short"))?;
                }
                Err(error) => return Err(failed(&error)),
            }
            rest = tail;
        }
    } else {
        out = bytes;
    }
    if out.len() > LARGEST {
        return Err(Error::new("the file is over 1 GiB once decompressed"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use crate::{Blend, Mesh, Writer};

    /// Each object the child of the next, and a stack that calls as many as
    /// there are objects would not fit in.
    #[test]
    fn a_long_chain_of_parents_is_followed_to_its_end() {
        let count = 2_000;
        let mut writer = Writer::new();
        for k in 0..count {
            writer.object(&k.to_string(), Mesh::default());
        }
        let mut blend = Blend::open(writer.to_bytes().unwrap()).unwrap();
        let file = &mut blend.file;
        let objects = file.blocks_of(b"OB\0\0");
        let from: Vec<usize> = objects.iter().map(|at| file.blocks[file.ids[at]].from).collect();
        // Where in an object its parent is kept: what is written there is read
        // back as its parent.
        let kept_at = (0..).step_by(8).find(|&k| {
            let place = from[0] + k..from[0] + k + 8;
            let before = file.bytes[place.clone()].to_vec();
            file.bytes[place.clone()].copy_from_slice(&objects[1].to_le_bytes());
            let found = file.id(objects[0], "Object").unwrap().pointer("parent").unwrap() == objects[1];
            file.bytes[place].copy_from_slice(&before);
            found
        });
        for (from, parent) in from.iter().map(|from| from + kept_at.unwrap()).zip(&objects[1..]) {
            file.bytes[from..from + 8].copy_from_slice(&parent.to_le_bytes());
        }
        let first = blend.objects().iter().find(|object| object.at == objects[0]).unwrap();
        std::thread::scope(|scope| {
            let small = std::thread::Builder::new().stack_size(1 << 17);
            let read = small.spawn_scoped(scope, || blend.source(first)).unwrap();
            assert!(read.join().unwrap().is_ok());
        });
    }
}
