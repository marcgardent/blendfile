//! One text: its block, its path left empty, then its lines and their strings.

use super::layout::{Blocks, Layout};
use crate::{Error, Result};

/// `ID_FLAG_FAKEUSER`: a text has no user, and Blender drops such a data-block
/// when it saves unless it is kept by a fake one.
const FAKE_USER: i16 = 1 << 9;
/// `TXT_ISDIRTY | TXT_ISMEM | TXT_TABSTOSPACES`, as Blender makes a new text.
const FLAGS: i32 = 1 | 1 << 2 | 1 << 10;

/// A text to be written.
#[derive(Debug, Clone)]
pub struct NewText {
    name: String,
    content: String,
}

impl NewText {
    pub(super) fn new(name: String, content: String) -> Self {
        Self { name, content }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn write(&self, layout: &Layout, blocks: &mut Blocks) -> Result<()> {
        if self.name.contains('\0') || self.content.contains('\0') {
            return Err(Error::new("a text with a zero byte, which Blender ends a line with"));
        }
        let lines: Vec<&str> = self.content.split('\n').collect();
        if lines.iter().any(|line| line.len() >= i32::MAX as usize) {
            return Err(Error::new("a line too long for a Blender file"));
        }
        let at = blocks.address();
        let line_at: Vec<u64> = lines.iter().map(|_| blocks.address()).collect();
        let string_at: Vec<u64> = lines.iter().map(|_| blocks.address()).collect();
        let (first, last) = (line_at[0], line_at[line_at.len() - 1]);
        let mut record = layout.record("Text");
        record.text("id.name", &format!("TX{}", self.name)).short("id.flag", FAKE_USER).int("id.us", 1);
        record.int("flags", FLAGS).pointer("lines.first", first).pointer("lines.last", last);
        // The cursor and the end of the selection, at the start of the first line.
        record.pointer("curl", first).pointer("sell", first);
        blocks.record(b"TX\0\0", at, record);
        for (k, line) in lines.iter().enumerate() {
            let mut record = layout.record("TextLine");
            record.pointer("next", line_at.get(k + 1).copied().unwrap_or(0));
            record.pointer("prev", if k == 0 { 0 } else { line_at[k - 1] });
            record.pointer("line", string_at[k]).int("len", line.len() as i32);
            blocks.record(b"DATA", line_at[k], record);
        }
        for (line, at) in lines.iter().zip(string_at) {
            blocks.raw(at, [line.as_bytes(), &[0]].concat());
        }
        Ok(())
    }
}
