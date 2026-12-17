//! The Mirror modifier, applied as Blender applies it.

use crate::dna::View;
use crate::place::Matrix;
use crate::{Mesh, Result};

/// The flags of the modifier, as the files keep them.
const AXES: [i64; 3] = [1 << 3, 1 << 4, 1 << 5];
const NO_MERGE: i64 = 1 << 7;
const BISECT: i64 = 1 << 8 | 1 << 9 | 1 << 10;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mirror {
    pub(crate) axes: [bool; 3],
    /// Under which distance a vertex is merged with its image.
    pub(crate) merge: Option<f64>,
    /// The object whose planes mirror, or 0 for the one that has the modifier.
    pub(crate) about: u64,
}

impl Mirror {
    /// What a modifier says, where it is one that can be applied here: it cuts
    /// nothing away, and mirrors something.
    pub(crate) fn read(modifier: &View) -> Result<Option<Self>> {
        let flags = modifier.int("flag")?;
        let axes = AXES.map(|axis| flags & axis != 0);
        if flags & BISECT != 0 || axes == [false; 3] {
            return Ok(None);
        }
        let merge = (flags & NO_MERGE == 0).then(|| modifier.real("tolerance")).transpose()?;
        Ok(Some(Self { axes, merge, about: modifier.pointer("mirror_ob")? }))
    }

    /// Mirrors a mesh, in the axes of its object; `to` goes from them to those
    /// of the object that mirrors, where it is another.
    pub(crate) fn apply(&self, mesh: &mut Mesh, to: Option<(Matrix, Matrix)>) {
        for axis in (0..3).filter(|&axis| self.axes[axis]) {
            let image = |[x, y, z]: [f64; 3]| {
                let mut point = [x, y, z];
                point = to.as_ref().map_or(point, |(there, _)| there.point(point));
                point[axis] = -point[axis];
                to.as_ref().map_or(point, |(_, back)| back.point(point))
            };
            let count = mesh.positions.len();
            let mut of = Vec::with_capacity(count); // the vertex the image of each is
            for k in 0..count {
                let (own, other) = (mesh.positions[k], image(mesh.positions[k]));
                let square: f64 = (0..3).map(|i| (own[i] - other[i]).powi(2)).sum();
                if self.merge.is_some_and(|merge| square < merge * merge) {
                    mesh.positions[k] = std::array::from_fn(|i| (own[i] + other[i]) / 2.0);
                    of.push(k as u32);
                } else {
                    of.push(mesh.positions.len() as u32);
                    mesh.positions.push(other);
                }
            }
            for k in 0..mesh.faces.len() {
                let face = &mesh.faces[k];
                // A face within the plane is its own image.
                if face.iter().all(|&vertex| of[vertex as usize] == vertex) {
                    continue;
                }
                let image = face.iter().rev().map(|&vertex| of[vertex as usize]).collect();
                mesh.faces.push(image);
            }
        }
    }
}
