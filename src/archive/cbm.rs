//! File names that round-trip through both Commodore image formats.
pub(super) fn valid_stem(name: &str) -> bool {
    (1..=16).contains(&name.len())
        && name.trim() == name
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b' ' | b'-'))
}
