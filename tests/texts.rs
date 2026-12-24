//! Texts: those of `make_texts.py`, as two Blenders saved them; those written,
//! read back; and files broken in many ways.

use std::path::Path;

use blendfile::{Blend, Mesh, Writer};

fn contents() -> Vec<(&'static str, String)> {
    vec![
        ("empty", String::new()),
        ("lines", "a\nb\n".into()),
        ("blank lines", "\n\nx\n\n".into()),
        ("no newline", "last line without one".into()),
        ("é 漢", "é ü 漢 🎉\n\tindented\n".into()),
        ("long", "x".repeat(100_000) + "\nend"),
    ]
}

/// The name, path and content of each text.
fn read(blend: &Blend) -> Vec<(String, Option<String>, String)> {
    blend
        .texts()
        .iter()
        .map(|text| (text.name.clone(), text.path.clone(), blend.content(text).unwrap().unwrap()))
        .collect()
}

#[test]
fn the_texts_of_blender_are_read() {
    let mut wanted: Vec<(String, Option<String>, String)> =
        contents().into_iter().map(|(name, content)| (name.to_string(), None, content)).collect();
    wanted.push(("linked".into(), Some("//outside.py".into()), "print('outside')\n".into()));
    wanted.sort();
    for version in ["4.5", "5.2"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/data/texts-{version}.blend"));
        let blend = Blend::open(std::fs::read(path).unwrap()).unwrap();
        assert_eq!(read(&blend), wanted, "{version}");
        assert!(blend.objects().is_empty());
    }
}

#[test]
fn texts_alone_are_read_back_as_given() {
    let mut given = contents();
    // What Blender's own loading of a file would strip is kept as given.
    given.push(("windows", "a\r\nb\r\n\u{1}".into()));
    let mut file = Writer::new();
    for (name, content) in &given {
        file.text(name, content.as_str());
    }
    let blend = Blend::open(file.to_bytes().unwrap()).unwrap();
    let mut wanted: Vec<_> = given.into_iter().map(|(name, content)| (name.to_string(), None, content)).collect();
    wanted.sort();
    assert_eq!(read(&blend), wanted);
    assert!(blend.objects().is_empty());
}

#[test]
fn texts_beside_objects_have_their_own_names() {
    let mut file = Writer::new();
    file.object("x", Mesh::default());
    file.text("x", "one");
    file.text("x", "two");
    assert_eq!(file.texts().iter().map(|text| text.name()).collect::<Vec<_>>(), ["x", "x.001"]);
    let blend = Blend::open(file.to_bytes().unwrap()).unwrap();
    assert_eq!(blend.objects().len(), 1);
    assert_eq!(read(&blend), [("x".into(), None, "one".into()), ("x.001".into(), None, "two".into())]);
}

#[test]
fn a_zero_byte_cannot_be_written() {
    for (name, content) in [("a\0", ""), ("a", "b\0c")] {
        let mut file = Writer::new();
        file.text(name, content);
        assert!(file.to_bytes().is_err(), "{name:?} {content:?}");
    }
}

/// Every byte of a file with texts changed in turn, and the file cut there.
#[test]
fn a_broken_text_never_panics() {
    let mut file = Writer::new();
    file.text("a", "one\ntwo\nthree");
    file.text("b", "");
    let bytes = file.to_bytes().unwrap();
    for at in 0..bytes.len() {
        for change in [0x01, 0x10, 0x5a, 0xff] {
            let mut broken = bytes.clone();
            broken[at] ^= change;
            if let Ok(blend) = Blend::open(broken.clone()) {
                for text in blend.texts() {
                    let _ = blend.content(text);
                }
            }
            broken.truncate(at);
            let _ = Blend::open(broken);
        }
    }
}
