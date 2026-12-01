//! Where an object stands: its location, rotation and scale, as Blender
//! composes them.

use crate::Result;
use crate::dna::View;

/// A matrix by its columns.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Matrix(pub(crate) [[f64; 4]; 4]);

impl Matrix {
    pub(crate) fn times(&self, right: &Self) -> Self {
        Self(std::array::from_fn(|column| {
            std::array::from_fn(|row| (0..4).map(|k| self.0[k][row] * right.0[column][k]).sum())
        }))
    }

    pub(crate) fn point(&self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        let m = &self.0;
        std::array::from_fn(|row| m[0][row] * x + m[1][row] * y + m[2][row] * z + m[3][row])
    }

    /// What undoes it, if anything does.
    pub(crate) fn inverse(&self) -> Option<Self> {
        let [a, b, c, at] = self.0;
        let cross = |u: [f64; 4], v: [f64; 4]| {
            [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
        };
        let rows = [cross(b, c), cross(c, a), cross(a, b)];
        let size: f64 = (0..3).map(|k| a[k] * rows[0][k]).sum();
        if size == 0.0 || !size.is_finite() {
            return None;
        }
        let mut columns = [[0.0; 4]; 4];
        for (row, values) in rows.iter().enumerate() {
            for column in 0..3 {
                columns[column][row] = values[column] / size;
                columns[3][row] -= values[column] / size * at[column];
            }
        }
        columns[3][3] = 1.0;
        Some(Self(columns))
    }

    pub(crate) fn mirrors(&self) -> bool {
        let [a, b, c, _] = self.0;
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])
            < 0.0
    }
}

type Rotation = [[f64; 3]; 3];

fn product(left: &Rotation, right: &Rotation) -> Rotation {
    std::array::from_fn(|column| std::array::from_fn(|row| (0..3).map(|k| left[k][row] * right[column][k]).sum()))
}

/// About the axis `axis` (0, 1, 2: x, y, z).
fn about(axis: usize, angle: f64) -> Rotation {
    let (sin, cos) = angle.sin_cos();
    let (next, last) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut columns = [[0.0; 3]; 3];
    columns[axis][axis] = 1.0;
    columns[next][next] = cos;
    columns[next][last] = sin;
    columns[last][next] = -sin;
    columns[last][last] = cos;
    columns
}

/// Of a quaternion (w, x, y, z), of any length but zero.
fn turn([w, x, y, z]: [f64; 4]) -> Rotation {
    let square = w * w + x * x + y * y + z * z;
    let s = if square > 0.0 { 2.0 / square } else { 0.0 };
    [
        [1.0 - s * (y * y + z * z), s * (x * y + w * z), s * (x * z - w * y)],
        [s * (x * y - w * z), 1.0 - s * (x * x + z * z), s * (y * z + w * x)],
        [s * (x * z + w * y), s * (y * z - w * x), 1.0 - s * (x * x + y * y)],
    ]
}

/// The rotation of an object in its mode; `delta` is "d" for the one that adds
/// to it.
fn rotation(object: &View, delta: &str) -> Result<Rotation> {
    let name = |name: &str| format!("{delta}{name}");
    // XYZ, XZY, YXZ, YZX, ZXY, ZYX: the axis turned about first, first.
    const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
    // Before 2.50 there was one mode, and no quaternion of the object.
    let mode = if object.has("rotmode") { object.int("rotmode")? } else { 1 };
    Ok(match mode {
        0 => turn(object.quaternion(&name("quat"))?),
        -1 => {
            let (axis, angle) = (object.vector(&name("rotAxis"))?, object.real(&name("rotAngle"))?);
            let length = axis.iter().map(|x| x * x).sum::<f64>().sqrt();
            let (sin, cos) = (angle / 2.0).sin_cos();
            let [x, y, z] = axis.map(|x| if length > 0.0 { x / length * sin } else { 0.0 });
            turn([cos, x, y, z])
        }
        mode => {
            let angles = object.vector(&name("rot"))?;
            let [a, b, c] = ORDERS[usize::try_from(mode - 1).ok().filter(|&k| k < 6).unwrap_or(0)];
            let turned = product(&about(b, angles[b]), &about(a, angles[a]));
            product(&about(c, angles[c]), &turned)
        }
    })
}

/// Where an object stands, its parents apart.
pub(crate) fn own(object: &View) -> Result<Matrix> {
    // "size" was renamed "scale" in the code, not in the files.
    let (at, delta_at) = (object.vector("loc")?, object.vector("dloc")?);
    let (size, delta_size) =
        (object.vector("size")?, if object.has("dscale") { object.vector("dscale")? } else { [1.0; 3] });
    let turned = product(&rotation(object, "d")?, &rotation(object, "")?);
    let mut columns = [[0.0; 4]; 4];
    for axis in 0..3 {
        for row in 0..3 {
            columns[axis][row] = turned[axis][row] * size[axis] * delta_size[axis];
        }
        columns[3][axis] = at[axis] + delta_at[axis];
    }
    columns[3][3] = 1.0;
    Ok(Matrix(columns))
}
