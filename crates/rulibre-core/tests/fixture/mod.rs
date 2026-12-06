//! Fixtures for the importer tests: real book files written byte by byte.
//!
//! The importer must be tested against the actual format, not a mock, so the
//! tests build a valid EPUB (stored ZIP entries, `container.xml`, OPF, an XHTML
//! chapter and an optional JPEG cover) and a small PDF with an `Info`
//! dictionary. Test-only; nothing here ships.

// Each test binary uses a different subset of these helpers.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

/// What [`write_epub`] puts into the package document.
#[derive(Clone, Copy, Default)]
pub struct Epub<'a> {
    pub title: &'a str,
    pub authors: &'a [&'a str],
    pub language: Option<&'a str>,
    pub isbn: Option<&'a str>,
    pub series: Option<(&'a str, f64)>,
    pub tags: &'a [&'a str],
    pub description: Option<&'a str>,
    pub publisher: Option<&'a str>,
    pub date: Option<&'a str>,
    pub with_cover: bool,
}

/// A 1×1 JPEG, good enough for `cover.jpg` and for the image sniffing.
pub const JPEG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x03, 0x02, 0x02, 0x03, 0x02, 0x02, 0x03,
    0x03, 0x03, 0x03, 0x04, 0x03, 0x03, 0x04, 0x05, 0x08, 0x05, 0x05, 0x04, 0x04, 0x05, 0x0A, 0x07,
    0x07, 0x06, 0x08, 0x0C, 0x0A, 0x0C, 0x0C, 0x0B, 0x0A, 0x0B, 0x0B, 0x0D, 0x0E, 0x12, 0x10, 0x0D,
    0x0E, 0x11, 0x0E, 0x0B, 0x0B, 0x10, 0x16, 0x10, 0x11, 0x13, 0x14, 0x15, 0x15, 0x15, 0x0C, 0x0F,
    0x17, 0x18, 0x16, 0x14, 0x18, 0x12, 0x14, 0x15, 0x14, 0xFF, 0xC4, 0x00, 0x1F, 0x00, 0x00, 0x01,
    0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
    0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0xFF, 0xC4, 0x00, 0x14, 0x10, 0x01,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xFF, 0xDA, 0x00, 0x0C, 0x03, 0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3F, 0x00, 0xF8, 0xFF,
    0xD9,
];

/// Creates a fresh temp directory; the caller removes it when done.
pub fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rulibre-importer-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes a valid EPUB to `path`.
pub fn write_epub(path: &Path, book: Epub<'_>) {
    let mut manifest = String::from(
        r#"<item id="chapter" href="chapter.xhtml" media-type="application/xhtml+xml"/>"#,
    );
    if book.with_cover {
        manifest.push_str(
            r#"<item id="cover-image" href="cover.jpg" media-type="image/jpeg" properties="cover-image"/>"#,
        );
    }

    let mut metadata = format!("<dc:title>{}</dc:title>", esc(book.title));
    for author in book.authors {
        metadata.push_str(&format!(
            r#"<dc:creator opf:role="aut">{}</dc:creator>"#,
            esc(author)
        ));
    }
    if let Some(language) = book.language {
        metadata.push_str(&format!("<dc:language>{}</dc:language>", esc(language)));
    }
    if let Some(isbn) = book.isbn {
        metadata.push_str(&format!(
            r#"<dc:identifier opf:scheme="ISBN">{}</dc:identifier>"#,
            esc(isbn)
        ));
    }
    if let Some(publisher) = book.publisher {
        metadata.push_str(&format!("<dc:publisher>{}</dc:publisher>", esc(publisher)));
    }
    if let Some(date) = book.date {
        metadata.push_str(&format!("<dc:date>{}</dc:date>", esc(date)));
    }
    if let Some(description) = book.description {
        // Descriptions carry markup in real books, so it is escaped here the
        // way a writer would; an unescaped `<p>` would not be valid XML.
        metadata.push_str(&format!(
            "<dc:description>{}</dc:description>",
            esc(description)
        ));
    }
    for tag in book.tags {
        metadata.push_str(&format!("<dc:subject>{}</dc:subject>", esc(tag)));
    }
    if let Some((series, index)) = book.series {
        metadata.push_str(&format!(
            r#"<meta name="calibre:series" content="{}"/>"#,
            esc(series)
        ));
        // An index of 0 is how a book "in a series, number unknown" is written.
        if index > 0.0 {
            metadata.push_str(&format!(
                r#"<meta name="calibre:series_index" content="{index}"/>"#
            ));
        }
    }
    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    {metadata}
    <dc:identifier id="uid">urn:uuid:11111111-2222-3333-4444-555555555555</dc:identifier>
  </metadata>
  <manifest>{manifest}</manifest>
  <spine><itemref idref="chapter"/></spine>
</package>"#
    );

    let container = r#"<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#;

    let chapter =
        r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p>Chapter one.</p></body></html>"#;

    let mut entries: Vec<(&str, &[u8])> = vec![
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("OEBPS/content.opf", opf.as_bytes()),
        ("OEBPS/chapter.xhtml", chapter.as_bytes()),
    ];
    if book.with_cover {
        entries.push(("OEBPS/cover.jpg", JPEG));
    }

    std::fs::write(path, zip_stored(&entries)).unwrap();
}

/// Builds a ZIP with stored (uncompressed) entries and a valid central
/// directory, which is all an EPUB reader requires.
pub fn zip_stored(entries: &[(&str, &[u8])]) -> Vec<u8> {
    zip_with_method(entries, 0)
}

/// The same archive, with every entry deflated (method 8).
///
/// Real EPUBs are deflated, and the reader has to inflate them, so the tests
/// cover both. `flate2` is already a dependency of the crate under test.
pub fn zip_deflated(entries: &[(&str, &[u8])]) -> Vec<u8> {
    zip_with_method(entries, 8)
}

fn deflate(data: &[u8]) -> Vec<u8> {
    use flate2::{Compression, write::DeflateEncoder};
    use std::io::Write as _;

    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

fn zip_with_method(entries: &[(&str, &[u8])], method: u16) -> Vec<u8> {
    let mut out = Vec::new();
    let mut directory = Vec::new();

    for (name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        let payload = if method == 8 {
            deflate(data)
        } else {
            data.to_vec()
        };
        let payload_size = payload.len() as u32;

        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&payload_size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra length
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&payload);

        directory.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        directory.extend_from_slice(&20u16.to_le_bytes()); // made by
        directory.extend_from_slice(&20u16.to_le_bytes()); // version needed
        directory.extend_from_slice(&0u16.to_le_bytes()); // flags
        directory.extend_from_slice(&method.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes()); // mod time
        directory.extend_from_slice(&0u16.to_le_bytes()); // mod date
        directory.extend_from_slice(&crc.to_le_bytes());
        directory.extend_from_slice(&payload_size.to_le_bytes());
        directory.extend_from_slice(&size.to_le_bytes());
        directory.extend_from_slice(&(name.len() as u16).to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes()); // extra
        directory.extend_from_slice(&0u16.to_le_bytes()); // comment
        directory.extend_from_slice(&0u16.to_le_bytes()); // disk
        directory.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        directory.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        directory.extend_from_slice(&offset.to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
    }

    let directory_offset = out.len() as u32;
    let directory_size = directory.len() as u32;
    out.extend_from_slice(&directory);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk
    out.extend_from_slice(&0u16.to_le_bytes()); // directory disk
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&directory_size.to_le_bytes());
    out.extend_from_slice(&directory_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment length
    out
}

/// Writes a minimal PDF whose `Info` dictionary carries title and author.
pub fn write_pdf(path: &Path, title: &str, author: &str) {
    let pdf = format!(
        "%PDF-1.4\n\
         1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n\
         2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n\
         3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>\nendobj\n\
         4 0 obj\n<< /Title ({title}) /Author ({author}) >>\nendobj\n\
         trailer\n<< /Root 1 0 R /Info 4 0 R >>\n%%EOF\n"
    );
    std::fs::write(path, pdf).unwrap();
}

/// Escapes a value for the package document.
fn esc(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}
