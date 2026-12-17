//! The modifiers of an object as the file keeps them, for a host that
//! evaluates them itself: those shown in the viewport, in order.

use std::collections::HashSet;

use crate::dna::View;
use crate::mirror::Mirror;
use crate::{Result, SHOWN};

/// Catmull-Clark; 1 is Simple.
const CATMULL_CLARK: i64 = 0;
/// `use_limit_surface` is this flag off.
const RECURSIVE: i64 = 1 << 6;

/// A modifier, with the settings of those a host may take.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Modifier {
    /// Mirrored about the object's own planes, nothing cut away.
    Mirror {
        axes: [bool; 3],
        /// Under which distance a vertex is merged with its image.
        merge: Option<f64>,
    },
    /// Subdivision Surface, Catmull-Clark.
    Subdivision { levels: u32, render_levels: u32, use_limit_surface: bool },
    /// Any other, or one of those with settings not told here (a Mirror
    /// about another object, or that bisects; a Simple subdivision): the
    /// name of its kind, as the file says it ("Bevel", "Mirror").
    Other { kind: String },
}

pub(crate) fn read(object: &View) -> Result<Vec<Modifier>> {
    let mut modifiers = Vec::new();
    let mut next = object.view("modifiers")?.pointer("first")?;
    let mut seen = HashSet::new();
    while next != 0 && seen.insert(next) {
        let Ok(element) = object.follow_any(next) else { break };
        next = element.first_pointer()?;
        let head = element.view("modifier").ok();
        if head.and_then(|head| head.int("mode").ok()).is_some_and(|mode| mode & SHOWN == 0) {
            continue;
        }
        modifiers.push(modifier(&element)?);
    }
    Ok(modifiers)
}

fn modifier(element: &View) -> Result<Modifier> {
    let kind = element.kind().trim_end_matches("ModifierData").to_string();
    Ok(match kind.as_str() {
        "Mirror" => match Mirror::read(element)? {
            Some(mirror) if mirror.about == 0 => Modifier::Mirror { axes: mirror.axes, merge: mirror.merge },
            _ => Modifier::Other { kind },
        },
        "Subsurf" if element.int("subdivType")? == CATMULL_CLARK => {
            let count = |name: &str| -> Result<u32> { Ok(element.int(name)?.clamp(0, 11) as u32) };
            Modifier::Subdivision {
                levels: count("levels")?,
                render_levels: count("renderLevels")?,
                use_limit_surface: element.int("flags")? & RECURSIVE == 0,
            }
        }
        _ => Modifier::Other { kind },
    })
}
