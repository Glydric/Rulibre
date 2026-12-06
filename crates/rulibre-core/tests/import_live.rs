//! End-to-end import against a real Calibre installation.
//!
//! `calibredb` is not a build dependency, so the test skips (and says so) when
//! Calibre is not on `PATH`. When it is, the whole path is exercised: a real
//! EPUB goes in, Calibre writes `{author}/{title (id)}/` and `metadata.db`, and
//! the scanner — the only reader the apps use — must see the new book.

use std::path::{Path, PathBuf};
use std::process::Command;

use rulibre_core::{importer, scanner};

/// Writes a minimal, valid EPUB with stored (uncompressed) ZIP entries.
///
/// A real EPUB writer would be a dependency; the format only needs a valid
/// central directory, so the bytes are assembled by hand.
fn write_epub(path: &Path, title: &str) {
    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>{title}</dc:title>
    <dc:creator>Rulibre</dc:creator>
    <dc:language>en</dc:language>
    <dc:identifier id="id">urn:uuid:12345678-1234-5678-1234-567812345678</dc:identifier>
  </metadata>
  <manifest><item id="c1" href="c1.xhtml" media-type="application/xhtml+xml"/></manifest>
  <spine><itemref idref="c1"/></spine>
</package>"#
    );
    let entries: [(&str, &[u8]); 3] = [
        ("mimetype", b"application/epub+zip"),
        ("content.opf", opf.as_bytes()),
        (
            "c1.xhtml",
            b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p>hello</p></body></html>",
        ),
    ];
    std::fs::write(path, zip_stored(&entries)).expect("write epub");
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

fn zip_stored(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut directory = Vec::new();

    for (name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;

        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes()); // local header
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra length
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        directory.extend_from_slice(&0x0201_4b50u32.to_le_bytes()); // central header
        directory.extend_from_slice(&20u16.to_le_bytes()); // made by
        directory.extend_from_slice(&20u16.to_le_bytes()); // version needed
        directory.extend_from_slice(&0u16.to_le_bytes()); // flags
        directory.extend_from_slice(&0u16.to_le_bytes()); // stored
        directory.extend_from_slice(&0u16.to_le_bytes()); // mod time
        directory.extend_from_slice(&0u16.to_le_bytes()); // mod date
        directory.extend_from_slice(&crc.to_le_bytes());
        directory.extend_from_slice(&size.to_le_bytes());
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
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes()); // end of directory
    out.extend_from_slice(&0u16.to_le_bytes()); // disk
    out.extend_from_slice(&0u16.to_le_bytes()); // directory disk
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&directory_size.to_le_bytes());
    out.extend_from_slice(&directory_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment length
    out
}

fn empty_library(root: &Path) -> PathBuf {
    let library = root.join("library");
    std::fs::create_dir_all(&library).expect("create library dir");
    let restored = Command::new("calibredb")
        .args(["restore_database", "--really-do-it", "--library-path"])
        .arg(&library)
        .output()
        .expect("run calibredb");
    assert!(
        restored.status.success(),
        "restore_database failed: {}",
        String::from_utf8_lossy(&restored.stderr)
    );
    library
}

#[test]
fn imported_book_is_scannable_and_a_second_import_is_a_duplicate() {
    if !importer::available() {
        eprintln!("skipping: calibredb is not on PATH");
        return;
    }

    let root = std::env::temp_dir().join(format!("rulibre-import-live-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create temp dir");

    let library = empty_library(&root);
    let source = root.join("Smoke Book.epub");
    write_epub(&source, "Smoke Book");

    let imported = importer::import(&library, &source).expect("first import");
    assert!(!imported.duplicate, "{imported:?}");
    assert_eq!(imported.message(), "Imported \"Smoke Book\"");

    let books = scanner::scan_library(&library);
    assert_eq!(books.len(), 1, "{books:?}");
    assert_eq!(books[0].title, "Smoke Book");
    assert_eq!(books[0].formats, "EPUB");

    let again = importer::import(&library, &source).expect("second import");
    assert!(again.duplicate, "{again:?}");
    assert_eq!(again.message(), "\"Smoke Book\" is already in the library");
    assert_eq!(scanner::scan_library(&library).len(), 1, "no copy added");

    std::fs::remove_dir_all(&root).expect("clean temp dir");
}
