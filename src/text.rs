//! The texts of Blender's Text Editor. A `Text` holds a chain of `TextLine`,
//! each with the address of its line, ended by a zero.

use std::collections::HashSet;

use crate::file::File;
use crate::{Error, Result};

/// The flag of a text whose lines are not written in the file.
const EXTERNAL: i64 = 1 << 3;

/// A text of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Text {
    pub name: String,
    /// The outside file it is linked to, as the file says it (`//` begins a
    /// path from the folder of the `.blend`). The file may still keep a copy of
    /// its content ([`Blend::content`](crate::Blend::content)).
    pub path: Option<String>,
    /// The address of its block.
    at: u64,
}

/// The texts of a file, by name. A block that does not say it is a text is left
/// out.
pub(crate) fn list(file: &File) -> Vec<Text> {
    let mut seen = HashSet::new();
    let mut texts: Vec<Text> = file
        .blocks_of(b"TX\0\0")
        .into_iter()
        // Blocks of one address would be read as one, over and over.
        .filter(|&at| seen.insert(at))
        .filter_map(|at| {
            let data = file.id(at, "Text").ok()?;
            let name = data.view("id").and_then(|id| id.text("name")).ok()?;
            // Blender writes the path under its old name, `name`.
            let path = ["name", "filepath"].into_iter().find(|field| data.has(field));
            let path = path
                .and_then(|field| data.pointer(field).ok())
                .filter(|&address| address != 0)
                .and_then(|address| data.text_at(address).ok())
                .filter(|path| !path.is_empty());
            // Its first two letters say its kind.
            Some(Text { name: name.get(2..).unwrap_or_default().to_string(), path, at })
        })
        .collect();
    texts.sort_by(|a, b| a.name.cmp(&b.name));
    texts
}

/// The content of a text, or `None` when the file does not keep it.
pub(crate) fn content(file: &File, text: &Text) -> Result<Option<String>> {
    let data = file.id(text.at, "Text")?;
    if data.has("flags") && data.int("flags")? & EXTERNAL != 0 {
        return Ok(None);
    }
    let mut next = data.view("lines")?.pointer("first")?;
    let (mut content, mut seen) = (Vec::new(), HashSet::new());
    while next != 0 {
        if !seen.insert(next) {
            return Err(Error::new("a text whose lines go round in a ring"));
        }
        let line = data.follow(next, "TextLine")?;
        if seen.len() > 1 {
            content.push(b'\n');
        }
        let at = line.pointer("line")?;
        if at != 0 {
            content.extend_from_slice(data.bytes_at(at)?);
        }
        // Each line of a file of Blender has its own bytes: lines that share
        // theirs could make far more than the file holds.
        if content.len() > file.size() {
            return Err(Error::new("a text longer than the file"));
        }
        next = line.pointer("next")?;
    }
    Ok(Some(String::from_utf8(content).unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())))
}

#[cfg(test)]
mod tests {
    use crate::{Blend, Writer};

    /// The bytes of a written file of one text, and the place of each block of
    /// data: the lines first, then their strings.
    fn written(content: &str) -> (Vec<u8>, Vec<(usize, u64)>) {
        let mut file = Writer::new();
        file.text("a", content);
        let bytes = file.to_bytes().unwrap();
        let mut blocks = Vec::new();
        let mut at = 12;
        while &bytes[at..at + 4] != b"ENDB" {
            let length = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
            if &bytes[at..at + 4] == b"DATA" {
                blocks.push((at + 24, u64::from_le_bytes(bytes[at + 8..at + 16].try_into().unwrap())));
            }
            at += 24 + length;
        }
        (bytes, blocks)
    }

    fn content_of(bytes: Vec<u8>) -> crate::Result<Option<String>> {
        let blend = Blend::open(bytes).unwrap();
        blend.content(&blend.texts()[0])
    }

    #[test]
    fn lines_that_go_round_in_a_ring_are_told() {
        let (mut bytes, blocks) = written("one\ntwo\nthree");
        // The next of the last line: the first one again.
        let (last, first) = (blocks[2].0, blocks[0].1);
        bytes[last..last + 8].copy_from_slice(&first.to_le_bytes());
        assert!(content_of(bytes).unwrap_err().to_string().contains("ring"));
    }

    #[test]
    fn lines_that_share_a_string_cannot_outgrow_the_file() {
        let long = "x".repeat(10_000);
        let (mut bytes, blocks) = written(&(long + &"\n".repeat(100)));
        let lines = blocks.len() / 2;
        let long_string = blocks[lines].1;
        for &(line, _) in &blocks[..lines] {
            // `line`, after `next` and `prev`.
            bytes[line + 16..line + 24].copy_from_slice(&long_string.to_le_bytes());
        }
        assert!(content_of(bytes).unwrap_err().to_string().contains("longer than the file"));
    }

    #[test]
    fn a_missing_line_is_told() {
        let (mut bytes, blocks) = written("one\ntwo");
        let first = blocks[0].0;
        bytes[first..first + 8].copy_from_slice(&12345u64.to_le_bytes());
        assert!(content_of(bytes).is_err());
    }

    #[test]
    fn a_text_kept_outside_has_no_content() {
        let (mut bytes, _) = written("one");
        // TXT_ISDIRTY | TXT_ISMEM | TXT_TABSTOSPACES, as written, to TXT_ISEXT.
        let flags = (1i32 | 1 << 2 | 1 << 10).to_le_bytes();
        let at = bytes.windows(4).position(|four| four == flags).unwrap();
        bytes[at..at + 4].copy_from_slice(&(1i32 << 3).to_le_bytes());
        assert_eq!(content_of(bytes).unwrap(), None);
    }
}
