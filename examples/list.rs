//! What a Blender file holds: `cargo run -p openclare-blend --example list -- file.blend…`

fn main() {
    for path in std::env::args().skip(1) {
        let read = std::fs::read(&path).map_err(|e| e.to_string());
        match read.and_then(|bytes| openclare_blend::Blend::open(bytes).map_err(|e| e.to_string())) {
            Err(error) => println!("{path}\t! {error}"),
            Ok(blend) => {
                for object in blend.objects() {
                    match blend.mesh(object) {
                        Err(error) => println!("{path}\t{}\t! {error}", object.name),
                        Ok(mesh) => {
                            let sum = |axis: usize| mesh.positions.iter().map(|p| p[axis]).sum::<f64>();
                            println!(
                                "{path}\t{}\t{} {} {} {}\t{:.4} {:.4} {:.4}",
                                object.name,
                                mesh.positions.len(),
                                mesh.faces.len(),
                                mesh.faces.iter().map(Vec::len).sum::<usize>(),
                                object.modifiers,
                                sum(0),
                                sum(1),
                                sum(2)
                            );
                        }
                    }
                }
                println!("{path}\tlinked {}", blend.linked());
            }
        }
    }
}
