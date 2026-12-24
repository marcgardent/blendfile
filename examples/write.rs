//! Writes Blender files:
//!
//! - `cargo run --example write -- out.blend`: the objects that
//!   and texts that `tests/check_written.py` checks in Blender;
//! - `cargo run --example write -- in.blend out.blend`: the mesh
//!   objects of a file, each as Blender keeps it (its own mesh, its place, its
//!   Mirror and Subdivision Surface modifiers) and its texts, copied to a new file.

use blendfile::{Blend, Mesh, Modifier, Writer};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut file = Writer::new();
    let out = match args.as_slice() {
        [out] => {
            checked(&mut file);
            out
        }
        [input, out] => {
            let blend = Blend::open(std::fs::read(input)?)?;
            for object in blend.objects() {
                let source = blend.source(object)?;
                let new = file.object(&object.name, source.mesh).matrix_world(source.matrix_world).smooth(true);
                for modifier in source.modifiers {
                    if !matches!(modifier, Modifier::Other { .. }) {
                        new.modifier(modifier);
                    }
                }
            }
            for text in blend.texts() {
                if let Some(content) = blend.content(text)? {
                    file.text(&text.name, content);
                }
            }
            out
        }
        _ => return Err("usage: write [in.blend] out.blend".into()),
    };
    std::fs::write(out, file.to_bytes()?)?;
    for object in file.objects() {
        println!("{out}\t{}", object.name());
    }
    Ok(())
}

/// A cube of 1, its corner at the origin.
fn cube() -> Mesh {
    let mut mesh = Mesh::default();
    mesh.positions = (0..8).map(|k| [(k & 1) as f64, (k >> 1 & 1) as f64, (k >> 2 & 1) as f64]).collect();
    mesh.faces = vec![
        vec![0, 2, 3, 1],
        vec![4, 5, 7, 6],
        vec![0, 1, 5, 4],
        vec![2, 6, 7, 3],
        vec![0, 4, 6, 2],
        vec![1, 3, 7, 5],
    ];
    mesh
}

/// The texts `tests/check_written.py` expects, and a long one.
const TEXTS: [(&str, &str); 5] = [
    ("empty", ""),
    ("lines", "a\nb\n"),
    ("blank lines", "\n\nx\n\n"),
    ("é 漢", "é ü 漢 🎉\n\tindented"),
    ("windows", "a\r\nb"),
];

/// What `tests/check_written.py` expects.
fn checked(file: &mut Writer) {
    file.object("plain", cube());
    // Turned 90° about Z, scaled by 2, moved to (1, 2, 3).
    file.object("placed é", cube())
        .matrix_world([[0.0, 2.0, 0.0, 0.0], [-2.0, 0.0, 0.0, 0.0], [0.0, 0.0, 2.0, 0.0], [1.0, 2.0, 3.0, 1.0]])
        .smooth(true)
        .sharp_edges([[0, 1], [3, 2]])
        .creases([([4, 5], 1.0), ([5, 7], 0.5)])
        .modifier(Modifier::Mirror { axes: [true, false, true], merge: Some(0.01) })
        .modifier(Modifier::Subdivision { levels: 2, render_levels: 3, use_limit_surface: false });
    file.object("placed é", cube()).matrix_world([
        [-1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]);
    file.object("empty", Mesh::default());
    for (name, content) in TEXTS {
        file.text(name, content);
    }
    file.text("long", "x".repeat(100_000) + "\nend");
}
