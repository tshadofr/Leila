//! The list of the engine's pipelines this program can carry ([`GIVEN`], `LEILA_NATIVE_LIST` for `build.rs`). From Darner's `native/parts.rs`
//! (GPL-3.0-or-later).

use anyhow::{Context, Result, bail};

/// A file this program carries: its name, the BLAKE3 of its bytes, and those, deflated.
pub(super) struct Part {
    name: &'static str,
    hash: &'static str,
    packed: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/bundled_native.rs"));

impl Part {
    pub(super) fn hash(&self) -> &'static str {
        self.hash
    }

    /// The file, unpacked.
    pub(super) fn bytes(&self) -> Result<Vec<u8>> {
        let bytes = inflate(self.packed).with_context(|| format!("unpacking {}", self.name))?;
        if blake3::hash(&bytes).to_hex().as_str() != self.hash {
            bail!("{} is damaged in this leila.exe", self.name);
        }
        Ok(bytes)
    }
}

/// (They are carried deflated.)
fn inflate(packed: &[u8]) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::with_capacity(packed.len() * 3);
    flate2::read::DeflateDecoder::new(packed).read_to_end(&mut out)?;
    Ok(out)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in super::super) fn part(name: &'static str, bytes: &[u8]) -> Part {
        use std::io::Write;
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(bytes).unwrap();
        Part { name, hash: blake3::hash(bytes).to_hex().as_str().to_owned().leak(), packed: z.finish().unwrap().leak() }
    }

    #[test]
    fn what_is_carried_comes_out_whole_or_not_at_all() {
        assert_eq!(part("x", b"one").bytes().unwrap(), b"one");
        assert!(Part { hash: "0", ..part("x", b"one") }.bytes().unwrap_err().to_string().contains("damaged"));
    }
}
