//! The scene of `make_fixtures.py`, as two Blenders saved it, against what
//! Blender says of it; then the same files broken in many ways.

use std::path::Path;

use blendfile::Blend;

fn data(name: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)).unwrap()
}

#[test]
fn the_meshes_stand_where_blender_has_them() {
    for version in ["4.5", "5.2"] {
        let blend = Blend::open(data(&format!("scene-{version}.blend"))).unwrap();
        let expected = String::from_utf8(data(&format!("scene-{version}.txt"))).unwrap();
        assert_eq!(blend.objects().len(), expected.lines().count());
        assert_eq!(blend.linked(), 0);
        for line in expected.lines() {
            let [name, modifiers, numbers] = line.split('\t').collect::<Vec<_>>().try_into().unwrap();
            let object = blend.objects().iter().find(|object| object.name == name).unwrap();
            assert_eq!(object.modifiers, modifiers.parse::<usize>().unwrap(), "{version} {name}");
            assert_eq!((object.vertices, object.faces, object.triangles), (8, 7, 12));
            let mesh = blend.mesh(object).unwrap();
            let numbers = numbers.split(' ').map(|number| number.parse::<f64>().unwrap());
            for (found, wanted) in mesh.positions.iter().flatten().zip(numbers) {
                assert!((found - wanted).abs() < 2e-5, "{version} {name}: {found}, not {wanted}");
            }
            // Turned outwards, mirrored or not.
            let volume: f64 = mesh
                .faces
                .iter()
                .flat_map(|face| (2..face.len()).map(move |k| [face[0], face[k - 1], face[k]]))
                .map(|corners| corners.map(|vertex| mesh.positions[vertex as usize]))
                .map(|[a, b, c]| {
                    a[0] * (b[1] * c[2] - b[2] * c[1])
                        + a[1] * (b[2] * c[0] - b[0] * c[2])
                        + a[2] * (b[0] * c[1] - b[1] * c[0])
                })
                .sum();
            assert!(volume > 0.0, "{version} {name}: {volume}");
        }
    }
}

/// Every face Blender makes is found, its corners in the same turn, and no other.
#[test]
fn mirrors_are_applied_as_blender_does() {
    let blend = Blend::open(data("mirrors.blend")).unwrap();
    let expected = String::from_utf8(data("mirrors.txt")).unwrap();
    assert_eq!(blend.objects().len(), expected.lines().count());
    for line in expected.lines() {
        let [name, modifiers, vertices, faces] = line.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let object = blend.objects().iter().find(|object| object.name == name).unwrap();
        assert_eq!(object.modifiers, modifiers.parse::<usize>().unwrap(), "{name}");
        let mesh = blend.mesh(object).unwrap();
        assert_eq!(mesh.positions.len(), vertices.parse::<usize>().unwrap(), "{name}");
        assert_eq!((object.vertices, object.faces), (mesh.positions.len(), mesh.faces.len()), "{name}");
        let mut found: Vec<Vec<[f64; 3]>> = mesh
            .faces
            .iter()
            .map(|face| face.iter().map(|&vertex| mesh.positions[vertex as usize]).collect())
            .collect();
        assert_eq!(found.len(), faces.split('|').count(), "{name}");
        let near = |a: &[f64; 3], b: &[f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 2e-4);
        for wanted in faces.split('|') {
            let wanted: Vec<[f64; 3]> = wanted
                .split('/')
                .map(|corner| {
                    let numbers: Vec<f64> = corner.split(' ').map(|number| number.parse().unwrap()).collect();
                    numbers.try_into().unwrap()
                })
                .collect();
            let n = wanted.len();
            let same = |face: &Vec<[f64; 3]>| {
                face.len() == n && (0..n).any(|turn| (0..n).all(|k| near(&face[(k + turn) % n], &wanted[k])))
            };
            let at = found.iter().position(same);
            found.swap_remove(at.unwrap_or_else(|| panic!("{name}: {wanted:?} is missing")));
        }
    }
}

#[test]
fn what_is_not_a_blender_file_is_told() {
    for bytes in
        [&b""[..], b"v 0 0 0\n", b"BLENDER", b"BLENDER-V279", b"BLENDER-v405", b"\x28\xb5\x2f\xfd", b"\x1f\x8b\x08"]
    {
        assert!(Blend::open(bytes.to_vec()).is_err());
    }
}

/// Files cut short and bytes changed: an error or a mesh, never a panic.
#[test]
fn a_broken_file_never_panics() {
    for name in ["scene-4.5.blend", "scene-5.2.blend", "mirrors.blend"] {
        let mut plain = Vec::new();
        let packed = data(name);
        unpack(&packed, &mut plain);
        assert!(Blend::open(plain.clone()).is_ok());
        let mut seed = 1u64;
        let mut random = |below: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % below
        };
        for round in 0..300 {
            let mut broken = if round % 10 == 9 { packed.clone() } else { plain.clone() };
            if round % 3 == 0 {
                broken.truncate(random(broken.len()));
            }
            for _ in 0..1 << (round % 12) {
                if !broken.is_empty() {
                    let at = random(broken.len());
                    broken[at] = random(256) as u8;
                }
            }
            if let Ok(blend) = Blend::open(broken) {
                for object in blend.objects() {
                    let _ = blend.mesh(object);
                }
            }
        }
    }
}

fn unpack(packed: &[u8], plain: &mut Vec<u8>) {
    use std::io::Read;
    let mut rest = packed;
    while rest.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        ruzstd::decoding::StreamingDecoder::new(&mut rest).unwrap().read_to_end(plain).unwrap();
    }
}

/// An object as Blender keeps it: its own mesh, its place, and the
/// modifiers shown in the viewport, unapplied, in order.
#[test]
fn modifiers_are_read_as_they_are() {
    use blendfile::Modifier;
    let blend = Blend::open(data("modifiers.blend")).unwrap();
    let object = blend.objects().iter().find(|object| object.name == "stack").unwrap();
    let source = blend.source(object).unwrap();
    assert_eq!((source.mesh.positions.len(), source.mesh.faces.len()), (8, 6), "not mirrored");
    assert_eq!(source.matrix_world[3], [1.0, 2.0, 3.0, 1.0]);
    assert_eq!(source.modifiers.len(), 4, "the hidden Bevel left out");
    let Modifier::Mirror { axes, merge } = &source.modifiers[0] else { panic!("{:?}", source.modifiers[0]) };
    assert_eq!(*axes, [true, false, true]);
    assert!(merge.is_some_and(|m| (m - 0.01).abs() < 1e-6), "{merge:?}");
    assert_eq!(source.modifiers[1], Modifier::Subdivision { levels: 2, render_levels: 3, use_limit_surface: false });
    assert_eq!(source.modifiers[2], Modifier::Other { kind: "Subsurf".into() }, "a Simple one");
    assert_eq!(source.modifiers[3], Modifier::Other { kind: "Bevel".into() });
    // A Mirror about another object is told by its name only.
    let mirrors = Blend::open(data("mirrors.blend")).unwrap();
    let about = mirrors.objects().iter().find(|object| object.name == "about another").unwrap();
    assert_eq!(mirrors.source(about).unwrap().modifiers, [Modifier::Other { kind: "Mirror".into() }]);
}
