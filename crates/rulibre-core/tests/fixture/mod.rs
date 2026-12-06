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

/// What [`write_mobi`] puts into the Palm database.
#[derive(Clone, Default)]
pub struct Mobi<'a> {
    pub title: &'a str,
    pub authors: &'a [&'a str],
    pub publisher: Option<&'a str>,
    pub isbn: Option<&'a str>,
    pub subjects: &'a [&'a str],
    pub language: Option<&'a str>,
    pub description: Option<&'a str>,
    pub pubdate: Option<&'a str>,
    pub with_cover: bool,
    /// Adds EXTH 121, the record number of a KF8 header, as an AZW3 has.
    pub kf8_boundary: bool,
    /// Writes the EXTH 406/407 encryption records a DRM file carries.
    pub drm: bool,
}

/// Writes a MOBI file: a Palm database whose record 0 holds a MOBI header with
/// an `EXTH` block, plus (optionally) an image record for the cover.
///
/// The bytes are laid out the way a real writer lays them out, so the reader is
/// exercised on the format and not on a mock: a 78-byte Palm header, one 8-byte
/// record entry per record, `PalmDOC` + MOBI header + EXTH in record 0, a text
/// record, and the cover image in the record the EXTH cover field points at.
pub fn write_mobi(path: &Path, book: Mobi<'_>) {
    std::fs::write(path, mobi_bytes(&book)).unwrap();
}

/// The bytes [`write_mobi`] writes, so a test can truncate them.
pub fn mobi_bytes(book: &Mobi<'_>) -> Vec<u8> {
    // Record 0 is laid out the way a real writer lays it out: the `PalmDOC`
    // header, the MOBI header, the EXTH block, and only then the title string
    // that `full_name_offset` points at.
    const MOBI_HEADER_LEN: usize = 232;
    let title = book.title.as_bytes();

    let mut exth = Vec::new();
    let mut add = |id: u32, data: &[u8]| {
        exth.extend_from_slice(&id.to_be_bytes());
        exth.extend_from_slice(&((data.len() + 8) as u32).to_be_bytes());
        exth.extend_from_slice(data);
    };
    for author in book.authors {
        add(100, author.as_bytes());
    }
    if let Some(publisher) = book.publisher {
        add(101, publisher.as_bytes());
    }
    if let Some(description) = book.description {
        add(103, description.as_bytes());
    }
    if let Some(isbn) = book.isbn {
        add(104, isbn.as_bytes());
    }
    for subject in book.subjects {
        add(105, subject.as_bytes());
    }
    if let Some(pubdate) = book.pubdate {
        add(106, pubdate.as_bytes());
    }
    if book.drm {
        add(406, &[0u8; 4]);
        add(407, &[0u8; 4]);
    }
    if book.with_cover {
        // The cover is the first image record, which is record 2.
        add(201, &0u32.to_be_bytes());
    }
    if book.kf8_boundary {
        add(121, &2u32.to_be_bytes());
    }
    if let Some(language) = book.language {
        add(524, language.as_bytes());
    }

    let mut exth_block = Vec::new();
    exth_block.extend_from_slice(b"EXTH");
    exth_block.extend_from_slice(&((exth.len() + 12) as u32).to_be_bytes());
    exth_block.extend_from_slice(&(count_exth_records(&exth) as u32).to_be_bytes());
    exth_block.extend_from_slice(&exth);

    let mut record0 = vec![0u8; 16];
    record0[..8].copy_from_slice(b"PalmDOC\0");
    record0[8..10].copy_from_slice(&1u16.to_be_bytes()); // compression: none
    record0.extend_from_slice(b"MOBI");
    record0.extend_from_slice(&(MOBI_HEADER_LEN as u32).to_be_bytes()); // header length
    record0.extend_from_slice(&2u32.to_be_bytes()); // MOBI type: book
    record0.extend_from_slice(&65001u32.to_be_bytes()); // text encoding: UTF-8
    record0.extend_from_slice(&0u32.to_be_bytes()); // unique id
    record0.extend_from_slice(&6u32.to_be_bytes()); // file version
    // Pad the fixed part of the header, then the EXTH block and the title.
    record0.resize(16 + MOBI_HEADER_LEN, 0);
    record0.extend_from_slice(&exth_block);
    let title_offset = record0.len();
    record0.extend_from_slice(title);

    // Now that the title sits at a known offset, fill in the header fields the
    // reader looks for: title offset/length, first image index, EXTH flag.
    let header = 16;
    record0[header + 68..header + 72].copy_from_slice(&(title_offset as u32).to_be_bytes());
    record0[header + 72..header + 76].copy_from_slice(&(title.len() as u32).to_be_bytes());
    let first_image = if book.with_cover { 2u32 } else { 0xFFFF_FFFF };
    record0[header + 92..header + 96].copy_from_slice(&first_image.to_be_bytes());
    record0[header + 112..header + 116].copy_from_slice(&0x40u32.to_be_bytes());

    // Record 1 is the (uncompressed, unread) text; record 2 the cover image.
    let text = b"<html><body><p>A hobbit goes there.</p></body></html>".to_vec();
    let mut records = vec![record0, text];
    if book.with_cover {
        records.push(JPEG.to_vec());
    }

    let count = records.len();
    let mut out = vec![0u8; 78];
    out[60..68].copy_from_slice(b"BOOKMOBI");
    out[76..78].copy_from_slice(&(count as u16).to_be_bytes());

    // The record table: one entry per record (offset, one attribute byte and a
    // 3-byte unique id, 8 bytes in all), offsets filled in as we go.
    let table_len = count * 8;
    let mut offset = 78 + table_len + 2; // two padding bytes, as real files have
    for (index, record) in records.iter().enumerate() {
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.push(0); // attributes
        out.extend_from_slice(&(index as u32).to_be_bytes()[1..]);
        offset += record.len();
    }
    out.extend_from_slice(&[0, 0]);
    for record in &records {
        out.extend_from_slice(record);
    }
    out
}

/// How many records the concatenated EXTH payload holds.
fn count_exth_records(exth: &[u8]) -> usize {
    let mut count = 0;
    let mut position = 0;
    while position + 8 <= exth.len() {
        let size = u32::from_be_bytes([
            exth[position + 4],
            exth[position + 5],
            exth[position + 6],
            exth[position + 7],
        ]) as usize;
        if size < 8 || position + size > exth.len() {
            break;
        }
        count += 1;
        position += size;
    }
    count
}

/// What [`write_fb2`] puts into the `description` block.
#[derive(Clone, Default)]
pub struct Fb2<'a> {
    pub title: &'a str,
    pub authors: &'a [Fb2Author<'a>],
    pub genres: &'a [&'a str],
    pub keywords: Option<&'a str>,
    pub annotation: Option<&'a str>,
    pub lang: Option<&'a str>,
    pub sequence: Option<(&'a str, &'a str)>,
    pub publisher: Option<&'a str>,
    pub year: Option<&'a str>,
    pub isbn: Option<&'a str>,
    pub with_cover: bool,
}

/// One `<author>` of an FB2 `title-info`.
#[derive(Clone, Copy, Default)]
pub struct Fb2Author<'a> {
    pub first: Option<&'a str>,
    pub middle: Option<&'a str>,
    pub last: Option<&'a str>,
    pub nickname: Option<&'a str>,
}

/// Writes an FB2 file in `encoding` (`utf-8` or `windows-1251`).
///
/// The document is built as a string and encoded at the end, so a test can ask
/// for the encoding a real Russian FB2 uses and still read the source.
pub fn write_fb2(path: &Path, book: Fb2<'_>, encoding: &str) {
    let xml = fb2_xml(&book, encoding);
    let bytes = match encoding {
        "windows-1251" => encode_cp1251(&xml),
        _ => xml.into_bytes(),
    };
    std::fs::write(path, bytes).unwrap();
}

/// The FB2 document as text, before encoding.
pub fn fb2_xml(book: &Fb2<'_>, encoding: &str) -> String {
    let mut title_info = format!("<book-title>{}</book-title>", esc(book.title));
    for author in book.authors {
        title_info.push_str("<author>");
        for (tag, value) in [
            ("first-name", author.first),
            ("middle-name", author.middle),
            ("last-name", author.last),
            ("nickname", author.nickname),
        ] {
            if let Some(value) = value {
                title_info.push_str(&format!("<{tag}>{}</{tag}>", esc(value)));
            }
        }
        title_info.push_str("</author>");
    }
    for genre in book.genres {
        title_info.push_str(&format!("<genre>{}</genre>", esc(genre)));
    }
    if let Some(annotation) = book.annotation {
        title_info.push_str(&format!("<annotation>{annotation}</annotation>"));
    }
    if let Some(keywords) = book.keywords {
        title_info.push_str(&format!("<keywords>{}</keywords>", esc(keywords)));
    }
    if let Some(lang) = book.lang {
        title_info.push_str(&format!("<lang>{}</lang>", esc(lang)));
    }
    if let Some((series, number)) = book.sequence {
        title_info.push_str(&format!(
            "<sequence name=\"{}\" number=\"{}\"/>",
            esc(series),
            esc(number)
        ));
    }
    if book.with_cover {
        title_info.push_str("<coverpage><image l:href=\"#cover.jpg\"/></coverpage>");
    }

    let mut publish_info = String::new();
    if let Some(publisher) = book.publisher {
        publish_info.push_str(&format!("<publisher>{}</publisher>", esc(publisher)));
    }
    if let Some(year) = book.year {
        publish_info.push_str(&format!("<year>{}</year>", esc(year)));
    }
    if let Some(isbn) = book.isbn {
        publish_info.push_str(&format!("<isbn>{}</isbn>", esc(isbn)));
    }

    let binary = if book.with_cover {
        format!(
            "<binary id=\"cover.jpg\" content-type=\"image/jpeg\">{}</binary>",
            base64(JPEG)
        )
    } else {
        String::new()
    };

    format!(
        "<?xml version=\"1.0\" encoding=\"{encoding}\"?>\n\
         <FictionBook xmlns=\"http://www.gribuser.ru/xml/fictionbook/2.0\" \
         xmlns:l=\"http://www.w3.org/1999/xlink\">\n\
         <description><title-info>{title_info}</title-info>\
         <publish-info>{publish_info}</publish-info></description>\n\
         <body><section><p>A hobbit goes there.</p></section></body>\n\
         {binary}</FictionBook>"
    )
}

/// A `ComicInfo.xml` document for a CBZ.
pub fn comic_info_xml(title: &str, series: &str, number: &str, writer: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ComicInfo>\n\
         <Title>{}</Title><Series>{}</Series><Number>{}</Number>\n\
         <Writer>{}</Writer><Publisher>DC Comics</Publisher>\n\
         <Summary>A murder mystery.</Summary><Year>1996</Year>\n\
         <LanguageISO>en</LanguageISO><Genre>Crime, Superhero</Genre>\n\
         </ComicInfo>",
        esc(title),
        esc(series),
        esc(number),
        esc(writer)
    )
}

/// Writes a CBZ: a ZIP of page images, with `ComicInfo.xml` when given one.
pub fn write_cbz(path: &Path, comic_info: Option<&str>, pages: usize) {
    // The cover is the first page, so a comic without one still has an image
    // record to read; `ComicInfo.xml` is not an image and must not be picked.
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for page in 1..=pages {
        entries.push((format!("{page:03}.jpg"), JPEG.to_vec()));
    }
    if let Some(info) = comic_info {
        entries.push(("ComicInfo.xml".to_string(), info.as_bytes().to_vec()));
    }
    let borrowed: Vec<(&str, &[u8])> = entries
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    std::fs::write(path, zip_stored(&borrowed)).unwrap();
}

/// Base64, so the fixture can write an FB2 `<binary>` element.
fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let value = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(ALPHABET[(value >> 18) as usize & 0x3F] as char);
        out.push(ALPHABET[(value >> 12) as usize & 0x3F] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(value >> 6) as usize & 0x3F] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[value as usize & 0x3F] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Encodes text as `windows-1251`, the encoding of a typical Russian FB2.
fn encode_cp1251(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| match c {
            '\u{0410}'..='\u{042F}' => (c as u32 - 0x0410 + 0xC0) as u8,
            '\u{0430}'..='\u{044F}' => (c as u32 - 0x0430 + 0xE0) as u8,
            'Ё' => 0xA8,
            'ё' => 0xB8,
            '№' => 0xB9,
            _ if (c as u32) < 0x80 => c as u8,
            _ => b'?',
        })
        .collect()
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
