//! The Ray Reconstruction model named for Leila, as the renderer takes it.

/// As in larp-gpu's rr::parse_preset. The native setting accepts more letters,
/// so give the number.
pub(super) fn model(text: &str) -> u32 {
    let text = text.trim().to_ascii_lowercase();
    match text.as_bytes() {
        [letter @ (b'a'..=b'g' | b'j'..=b'm')] => u32::from(letter - b'a' + 1),
        _ => text.parse::<u32>().ok().filter(|n| *n <= 15).unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_is_its_number_and_nonsense_the_default() {
        for (text, number) in [(" F ", 6), ("m", 13), ("15", 15), ("+8", 8), ("h", 0), ("16", 0), ("default", 0), ("auto", 0)] {
            assert_eq!(model(text), number, "{text}");
        }
    }
}
