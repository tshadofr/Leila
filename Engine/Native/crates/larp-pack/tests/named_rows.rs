//! Our own programs of the graphics stages behind or in front of a mesh program must not name the rows of their constants: NVIDIA's driver may
//! answer such a row with a stale value (`larp_shader`, `USER_ZERO`; VODKA Continued #754 by dinkaden, GPL-3.0-or-later).
//! (Here and not in `src/ours.rs`: that file's text is in the recipe, a word there has the whole pack made anew.)
use std::path::Path;

/// The reads of a constant buffer's array at a row that is a number alone, but for the host's zero itself (`[4].y`).
fn named(source: &str) -> Vec<String> {
    let code: String = source.lines().map(|l| l.split("//").next().unwrap_or_default().to_owned() + "\n").collect();
    let mut arrays = Vec::new();
    let mut reads = String::new();
    for (n, part) in code.split("cbuffer ").enumerate() {
        let (inside, behind) = if n == 0 { ("", part) } else { part.split_once('}').expect("a buffer ends") };
        arrays.extend(inside.split("uint4 ").skip(1).filter_map(|m| m.split_once('[')).map(|(name, _)| name.trim().to_owned()));
        reads += behind;
    }
    let mut out = Vec::new();
    for name in &arrays {
        let start = format!("{name}[");
        for (at, _) in reads.match_indices(&start) {
            if reads[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let (row, behind) = reads[at + start.len()..].split_once(']').expect("a row ends");
            let zero = row.trim_end_matches('u') == "4" && behind.starts_with(".y;");
            if !zero && row.trim_end_matches('u').parse::<u32>().is_ok() {
                out.push(format!("{name}[{row}]"));
            }
        }
    }
    out
}

#[test]
fn programs_of_mesh_pipelines_leave_the_driver_no_row_it_knows() {
    let shaders = Path::new(&std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR")).join("../../shaders");
    for file in [
        "native-replace/19acd330dacc8f32.pixel.hlsl",
        "native-replace/2af15279e972b948.pixel.hlsl",
        "native-replace/d9fcb8a4425fc59b.pixel.hlsl",
        "native/boned.hlsli",
        "native/plants.hlsli",
    ] {
        let source = std::fs::read_to_string(shaders.join(file)).expect("a source");
        assert_eq!(named(&source), Vec::<String>::new(), "{file}");
    }
}

#[test]
fn a_named_row_is_found() {
    let source = "cbuffer A : register(b0) { uint4 a[5]; };\nuint z = a[4u].y;\nuint x = a[3 + z].x + a[2].x; // a[1]\n";
    assert_eq!(named(source), ["a[2]"]);
}
