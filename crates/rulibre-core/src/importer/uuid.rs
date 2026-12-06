//! UUID generation for `books.uuid` and `library_id`.
//!
//! `getrandom` is used directly rather than the `uuid` crate: the only thing
//! needed is a version-4 UUID string, and pulling in a crate for that would be
//! more code than the forty lines below.

use getrandom::fill;

/// A random version-4 UUID in its canonical lower-case form.
pub fn random() -> String {
    let mut bytes = [0u8; 16];
    // A failing OS random source is not recoverable here; a predictable UUID
    // would be worse than a panic, but in practice this cannot fail on any
    // platform Rulibre runs on.
    if fill(&mut bytes).is_err() {
        panic!("the OS random number generator is unavailable");
    }
    format_uuid(&bytes)
}

/// Formats 16 bytes as a version-4 UUID (sets the version and variant bits).
fn format_uuid(bytes: &[u8; 16]) -> String {
    let mut b = *bytes;
    b[6] = (b[6] & 0x0f) | 0x40; // version 4
    b[8] = (b[8] & 0x3f) | 0x80; // RFC 4122 variant
    let hex: String = b.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::importer::text;

    #[test]
    fn uuids_have_the_right_shape_and_version() {
        let uuid = random();
        assert_eq!(uuid.len(), 36);
        assert!(text::looks_like_uuid(&uuid), "{uuid}");
        assert_eq!(&uuid[14..15], "4", "version nibble");
        assert!(matches!(&uuid[19..20], "8" | "9" | "a" | "b"), "variant");
    }

    #[test]
    fn uuids_are_unique() {
        assert_ne!(random(), random());
    }

    #[test]
    fn formatting_sets_version_and_variant() {
        let formatted = format_uuid(&[0u8; 16]);
        assert_eq!(formatted, "00000000-0000-4000-8000-000000000000");
    }
}
