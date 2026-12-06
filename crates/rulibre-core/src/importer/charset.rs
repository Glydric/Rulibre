//! The single-byte code pages book files use.
//!
//! MOBI declares `cp1252` or UTF-8 in its header and writes every EXTH string
//! in it; FB2 is usually `windows-1251` and says so in its XML declaration.
//! `encoding_rs` would do both, but it is a large dependency for two tables of
//! 128 entries that are fixed by their standards — and a Russian library is the
//! case Rulibre exists for, so getting `windows-1251` right is not optional.

/// The encodings we can decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    /// `windows-1251`, the usual encoding of a Russian FB2.
    Cp1251,
    /// `windows-1252`, which MOBI calls code page 1252.
    Cp1252,
}

impl Encoding {
    /// Decodes `bytes`, replacing anything invalid rather than failing.
    pub fn decode(self, bytes: &[u8]) -> String {
        match self {
            Encoding::Utf8 => String::from_utf8_lossy(bytes).to_string(),
            Encoding::Cp1251 => decode_table(bytes, cp1251_char),
            Encoding::Cp1252 => decode_table(bytes, cp1252_char),
        }
    }
}

fn decode_table(bytes: &[u8], map: fn(u8) -> Option<char>) -> String {
    let mut out = String::with_capacity(bytes.len());
    for byte in bytes {
        match map(*byte) {
            Some(c) => out.push(c),
            // A byte the code page leaves undefined: keep the byte's value so
            // the text stays aligned instead of growing a replacement character.
            None => out.push(char::from(*byte)),
        }
    }
    out
}

/// `windows-1252`: ASCII, the Latin-1 letters, and punctuation in `0x80..=0x9F`.
fn cp1252_char(byte: u8) -> Option<char> {
    let c = match byte {
        0x80 => '\u{20AC}',
        0x82 => '\u{201A}',
        0x83 => '\u{0192}',
        0x84 => '\u{201E}',
        0x85 => '\u{2026}',
        0x86 => '\u{2020}',
        0x87 => '\u{2021}',
        0x88 => '\u{02C6}',
        0x89 => '\u{2030}',
        0x8A => '\u{0160}',
        0x8B => '\u{2039}',
        0x8C => '\u{0152}',
        0x8E => '\u{017D}',
        0x91 => '\u{2018}',
        0x92 => '\u{2019}',
        0x93 => '\u{201C}',
        0x94 => '\u{201D}',
        0x95 => '\u{2022}',
        0x96 => '\u{2013}',
        0x97 => '\u{2014}',
        0x98 => '\u{02DC}',
        0x99 => '\u{2122}',
        0x9A => '\u{0161}',
        0x9B => '\u{203A}',
        0x9C => '\u{0153}',
        0x9E => '\u{017E}',
        0x9F => '\u{0178}',
        // Latin-1 for everything else, which is what the code page is.
        other => char::from(other),
    };
    Some(c)
}

/// `windows-1251`: ASCII, Cyrillic in `0xC0..=0xFF`, and the rest of the
/// Cyrillic block plus punctuation in the upper half.
fn cp1251_char(byte: u8) -> Option<char> {
    let c = match byte {
        0xC0..=0xFF => char::from_u32(0x0410 + u32::from(byte - 0xC0))?,
        0x80 => '\u{0402}',
        0x81 => '\u{0403}',
        0x82 => '\u{201A}',
        0x83 => '\u{0453}',
        0x84 => '\u{201E}',
        0x85 => '\u{2026}',
        0x86 => '\u{2020}',
        0x87 => '\u{2021}',
        0x88 => '\u{20AC}',
        0x89 => '\u{2030}',
        0x8A => '\u{0409}',
        0x8B => '\u{2039}',
        0x8C => '\u{040A}',
        0x8D => '\u{040C}',
        0x8E => '\u{040B}',
        0x8F => '\u{040F}',
        0x90 => '\u{0452}',
        0x91 => '\u{2018}',
        0x92 => '\u{2019}',
        0x93 => '\u{201C}',
        0x94 => '\u{201D}',
        0x95 => '\u{2022}',
        0x96 => '\u{2013}',
        0x97 => '\u{2014}',
        0x99 => '\u{2122}',
        0x9A => '\u{0459}',
        0x9B => '\u{203A}',
        0x9C => '\u{045A}',
        0x9D => '\u{045C}',
        0x9E => '\u{045B}',
        0x9F => '\u{045F}',
        0xA0 => '\u{00A0}',
        0xA1 => '\u{040E}',
        0xA2 => '\u{045E}',
        0xA3 => '\u{0408}',
        0xA4 => '\u{00A4}',
        0xA5 => '\u{0490}',
        0xA6 => '\u{00A6}',
        0xA7 => '\u{00A7}',
        0xA8 => '\u{0401}',
        0xA9 => '\u{00A9}',
        0xAA => '\u{0404}',
        0xAB => '\u{00AB}',
        0xAC => '\u{00AC}',
        0xAD => '\u{00AD}',
        0xAE => '\u{00AE}',
        0xAF => '\u{0407}',
        0xB0 => '\u{00B0}',
        0xB1 => '\u{00B1}',
        0xB2 => '\u{0406}',
        0xB3 => '\u{0456}',
        0xB4 => '\u{0491}',
        0xB5 => '\u{00B5}',
        0xB6 => '\u{00B6}',
        0xB7 => '\u{00B7}',
        0xB8 => '\u{0451}',
        0xB9 => '\u{2116}',
        0xBA => '\u{0454}',
        0xBB => '\u{00BB}',
        0xBC => '\u{0458}',
        0xBD => '\u{0405}',
        0xBE => '\u{0455}',
        0xBF => '\u{0457}',
        other => char::from(other),
    };
    Some(c)
}

/// The encoding an XML document declares in its declaration.
///
/// The declaration itself is ASCII in every encoding we handle, so it can be
/// read before the document is decoded. Without a usable declaration the bytes
/// are tried as UTF-8 and fall back to `windows-1251`, which is what an
/// undeclared FB2 in the wild almost always is.
pub fn xml_encoding(bytes: &[u8]) -> Encoding {
    let head = &bytes[..bytes.len().min(256)];
    let head = String::from_utf8_lossy(head).to_ascii_lowercase();
    if let Some(declared) = declared_encoding(&head) {
        return match declared.as_str() {
            "utf-8" | "utf8" | "us-ascii" | "ascii" => Encoding::Utf8,
            "windows-1251" | "cp1251" | "win-1251" => Encoding::Cp1251,
            "windows-1252" | "cp1252" => Encoding::Cp1252,
            // An encoding we have no table for: guess from the bytes instead.
            _ => guess(bytes),
        };
    }
    guess(bytes)
}

fn declared_encoding(head: &str) -> Option<String> {
    let start = head.find("encoding")? + "encoding".len();
    let rest = head[start..].trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let value = &rest[1..];
    let end = value.find(quote)?;
    Some(value[..end].trim().to_string())
}

fn guess(bytes: &[u8]) -> Encoding {
    if std::str::from_utf8(bytes).is_ok() {
        Encoding::Utf8
    } else {
        Encoding::Cp1251
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cp1251_decodes_russian_text() {
        // "Война и мир" in windows-1251.
        let bytes = [
            0xC2, 0xEE, 0xE9, 0xED, 0xE0, 0x20, 0xE8, 0x20, 0xEC, 0xE8, 0xF0,
        ];
        assert_eq!(Encoding::Cp1251.decode(&bytes), "Война и мир");
        // Ё and ё live outside the contiguous block.
        assert_eq!(Encoding::Cp1251.decode(&[0xA8, 0xB8]), "Ёё");
        // A number sign, which Russian typography uses constantly.
        assert_eq!(Encoding::Cp1251.decode(&[0xB9]), "№");
    }

    #[test]
    fn cp1252_keeps_latin1_and_maps_the_punctuation_block() {
        assert_eq!(Encoding::Cp1252.decode(b"Gr\xfc\xdfe"), "Grüße");
        assert_eq!(Encoding::Cp1252.decode(&[0x93, 0x94]), "“”");
        assert_eq!(Encoding::Cp1252.decode(&[0x97]), "—");
    }

    #[test]
    fn utf8_round_trips() {
        assert_eq!(Encoding::Utf8.decode("Война".as_bytes()), "Война");
        // Invalid bytes become replacement characters, never a panic.
        assert!(Encoding::Utf8.decode(&[0xFF, 0xFE]).contains('\u{FFFD}'));
    }

    #[test]
    fn the_xml_declaration_names_the_encoding() {
        let utf8 = br#"<?xml version="1.0" encoding="utf-8"?><FictionBook/>"#;
        assert_eq!(xml_encoding(utf8), Encoding::Utf8);
        let cp = br#"<?xml version="1.0" encoding="windows-1251"?><FictionBook/>"#;
        assert_eq!(xml_encoding(cp), Encoding::Cp1251);
        let single = b"<?xml version='1.0' encoding='cp1252'?><x/>";
        assert_eq!(xml_encoding(single), Encoding::Cp1252);
        let upper = br#"<?xml version="1.0" encoding="UTF-8"?><x/>"#;
        assert_eq!(xml_encoding(upper), Encoding::Utf8);
    }

    #[test]
    fn without_a_declaration_the_bytes_decide() {
        assert_eq!(xml_encoding("<FictionBook/>".as_bytes()), Encoding::Utf8);
        assert_eq!(xml_encoding(&[0xC2, 0xEE, 0xE9]), Encoding::Cp1251);
        // An encoding we have no table for falls back to the bytes.
        let odd = br#"<?xml version="1.0" encoding="koi8-r"?><x/>"#;
        assert_eq!(xml_encoding(odd), Encoding::Utf8);
    }
}
