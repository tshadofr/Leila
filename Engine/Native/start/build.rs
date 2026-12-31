//! Takes the list of the engine's pipelines in.

use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    bundle_native();
}
/// `LEILA_NATIVE_LIST=<file>`: a list of the engine's pipelines goes into the program deflated, with its BLAKE3 (`src/native/parts.rs`).
/// From Darner's `build.rs` (GPL-3.0-or-later).
fn bundle_native() {
    println!("cargo:rerun-if-env-changed=LEILA_NATIVE_LIST");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let named = |variable: &str| std::env::var_os(variable).filter(|v| !v.is_empty()).map(PathBuf::from);
    let part = |file: &Path, name: &str| {
        use std::io::Write;
        println!("cargo:rerun-if-changed={}", file.display());
        let bytes = std::fs::read(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        if name == "render.pipelines" {
            assert!(bytes.starts_with(b"VICPSOS1"), "{} is no list of pipelines", file.display());
        }
        let mut packed = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        packed.write_all(&bytes).expect("deflate");
        let to = out.join(format!("{name}.z"));
        std::fs::write(&to, packed.finish().expect("deflate")).unwrap_or_else(|e| panic!("{}: {e}", to.display()));
        format!("Part {{ name: {name:?}, hash: \"{}\", packed: include_bytes!({to:?}) }}", blake3::hash(&bytes))
    };
    let one = |variable: &str, name: &str| named(variable).map_or("None".to_owned(), |file| format!("Some({})", part(&file, name)));
    let given = one("LEILA_NATIVE_LIST", "render.pipelines");
    let text = format!("pub(super) static GIVEN: Option<Part> = {given};\n");
    std::fs::write(out.join("bundled_native.rs"), text).expect("writing bundled_native.rs");
}
