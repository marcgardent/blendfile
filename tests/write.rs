//! Files written, read back: what was given is found again. That Blender
//! reads them as meant is checked in Blender by `check_written.py`.

use blendfile::{Blend, Mesh, Modifier, Writer};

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

fn read(file: &Writer) -> Blend {
    Blend::open(file.to_bytes().unwrap()).unwrap()
}

#[test]
fn meshes_places_and_modifiers_are_read_back() {
    let turned = [[0.0, 2.0, 0.0, 0.0], [-2.0, 0.0, 0.0, 0.0], [0.0, 0.0, 2.0, 0.0], [1.0, 2.0, 3.0, 1.0]];
    let s = 0.5f64.sqrt();
    let mirrored = [[-s, s, 0.0, 0.0], [s, s, 0.0, 0.0], [0.0, 0.0, 3.0, 0.0], [-4.0, 0.5, 0.0, 1.0]];
    let modifiers = vec![
        Modifier::Mirror { axes: [true, false, true], merge: Some(0.01) },
        Modifier::Mirror { axes: [false, true, false], merge: None },
        Modifier::Subdivision { levels: 2, render_levels: 3, use_limit_surface: false },
        Modifier::Subdivision { levels: 1, render_levels: 2, use_limit_surface: true },
    ];
    let mut file = Writer::new();
    file.object("a", cube()).matrix_world(turned);
    let b = file.object("b é", cube()).matrix_world(mirrored);
    for modifier in &modifiers {
        b.modifier(modifier.clone());
    }
    let blend = read(&file);
    assert_eq!(blend.objects().iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), ["a", "b é"]);
    for (object, matrix) in blend.objects().iter().zip([turned, mirrored]) {
        let source = blend.source(object).unwrap();
        assert_eq!(source.mesh, cube(), "{}", object.name);
        for (found, wanted) in source.matrix_world.iter().flatten().zip(matrix.iter().flatten()) {
            assert!((found - wanted).abs() < 1e-6, "{}: {:?}", object.name, source.matrix_world);
        }
    }
    let source = blend.source(&blend.objects()[1]).unwrap();
    assert_eq!(source.modifiers.len(), 4);
    let Modifier::Mirror { axes, merge } = &source.modifiers[0] else { panic!("{:?}", source.modifiers) };
    assert_eq!(*axes, [true, false, true]);
    assert!(merge.is_some_and(|merge| (merge - 0.01).abs() < 1e-6));
    assert_eq!(source.modifiers[1..], modifiers[1..]);
}

#[test]
fn a_large_mesh_is_read_back_as_it_was() {
    // A grid of 300 × 300 quads, and a triangle and a pentagon.
    let n = 301u32;
    let mut mesh = Mesh::default();
    mesh.positions = (0..n * n).map(|k| [(k % n) as f64 * 0.1, (k / n) as f64 * 0.1, ((k * 7) % 13) as f64]).collect();
    for y in 0..n - 1 {
        for x in 0..n - 1 {
            let k = y * n + x;
            mesh.faces.push(vec![k, k + 1, k + n + 1, k + n]);
        }
    }
    mesh.positions.extend([[0.0, 0.0, -1.0], [1.0, 0.0, -1.0], [0.0, 1.0, -1.0], [-1.0, 1.0, -1.0], [-1.0, 0.0, -1.0]]);
    let base = n * n;
    mesh.faces.push(vec![base, base + 1, base + 2]);
    mesh.faces.push(vec![base, base + 1, base + 2, base + 3, base + 4]);
    let mut file = Writer::new();
    file.object("grid", mesh.clone()).smooth(true);
    let blend = read(&file);
    let found = blend.mesh(&blend.objects()[0]).unwrap();
    assert_eq!(found.faces, mesh.faces);
    // Kept as 32-bit floats.
    for (a, b) in found.positions.iter().zip(&mesh.positions) {
        assert_eq!(a.map(|v| v as f32), b.map(|v| v as f32));
    }
}

#[test]
fn names_are_cut_and_made_unique() {
    let mut file = Writer::new();
    let long = "é".repeat(40);
    for name in ["x", "x", "x", &long, &long] {
        file.object(name, cube());
    }
    let names: Vec<&str> = file.objects().iter().map(|o| o.name()).collect();
    assert_eq!(names[..3], ["x", "x.001", "x.002"]);
    assert_eq!(names[3], "é".repeat(31), "63 bytes at most, on a character's boundary");
    assert_eq!(names[4], format!("{}.001", "é".repeat(29)));
    let blend = read(&file);
    let mut read: Vec<&str> = blend.objects().iter().map(|o| o.name.as_str()).collect();
    read.sort();
    let mut wanted = names.clone();
    wanted.sort();
    assert_eq!(read, wanted);
}

#[test]
fn what_cannot_be_written_is_told() {
    let mut broken = Vec::new();
    let face = |faces: Vec<Vec<u32>>| {
        let mut mesh = cube();
        mesh.faces = faces;
        mesh
    };
    broken.push(("vertex", face(vec![vec![0, 1, 8]]), None));
    broken.push(("two corners", face(vec![vec![0, 1]]), None));
    broken.push(("twice", face(vec![vec![0, 1, 2, 1]]), None));
    let mut nan = cube();
    nan.positions[3][1] = f64::NAN;
    broken.push(("finite", nan, None));
    let sheared = [[1.0, 0.0, 0.0, 0.0], [0.5, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    broken.push(("shear", cube(), Some(sheared)));
    let flat = [[1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    broken.push(("flat", cube(), Some(flat)));
    for (what, mesh, matrix) in broken {
        let mut file = Writer::new();
        let object = file.object("x", mesh);
        if let Some(matrix) = matrix {
            object.matrix_world(matrix);
        }
        assert!(file.to_bytes().is_err(), "{what}");
    }
    let mut file = Writer::new();
    file.object("x", cube()).sharp_edges([[0, 7]]);
    assert!(file.to_bytes().is_err(), "an edge no face has");
    let mut file = Writer::new();
    file.object("x", cube()).modifier(Modifier::Other { kind: "Bevel".into() });
    assert!(file.to_bytes().is_err(), "a modifier told by its name only");
}

/// Every byte of a file written changed in turn, a few at a time: the reader
/// never panics on what it wrote either.
#[test]
fn a_written_file_broken_never_panics() {
    let mut file = Writer::new();
    file.object("x", cube()).smooth(true).sharp_edges([[0, 1]]).creases([([4, 5], 1.0)]);
    file.object("y", cube()).modifier(Modifier::Subdivision { levels: 1, render_levels: 1, use_limit_surface: true });
    let bytes = file.to_bytes().unwrap();
    for at in 0..bytes.len() {
        let mut broken = bytes.clone();
        broken[at] ^= 0x5a;
        if let Ok(blend) = Blend::open(broken.clone()) {
            for object in blend.objects() {
                let _ = blend.mesh(object);
                let _ = blend.source(object);
            }
        }
        broken.truncate(at);
        let _ = Blend::open(broken);
    }
}
