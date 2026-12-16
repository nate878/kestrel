//! The CLI's output style (`crates/cli/README.md`).

/// An address in full, in groups of four characters (the design's address rule).
pub fn group(address: &str) -> String {
    address
        .as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}
