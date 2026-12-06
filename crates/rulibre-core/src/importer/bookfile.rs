//! Reads book metadata straight from the file, the way Calibre does when it
//! adds a book: EPUB via `META-INF/container.xml` → OPF, PDF via the
//! `Info` dictionary.
//!
//! Everything here is best effort. A file we cannot parse still gets imported
//! with the file name as its title and `Unknown` as its author, which is what
//! Calibre does too — an unreadable OPF is not a reason to refuse a book.

use std::{fs, io::Read, path::Path};

use flate2::read::DeflateDecoder;

use super::text;

/// Metadata pulled out of a book file, in the shape the library writer needs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BookMetadata {
    pub title: String,
    pub authors: Vec<String>,
    /// ISO-639-2/B code (`eng`, `rus`), as stored in `languages.lang_code`.
    pub language: Option<String>,
    pub publisher: Option<String>,
    /// `YYYY-MM-DD`, as stored in `books.pubdate`.
    pub pubdate: Option<String>,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    pub tags: Vec<String>,
    pub description: Option<String>,
    /// `(type, value)` pairs for the `identifiers` table: `isbn`, `doi`, …
    pub identifiers: Vec<(String, String)>,
    /// JPEG/PNG bytes of the cover, if the book carries one.
    pub cover: Option<Vec<u8>>,
}

impl BookMetadata {
    /// Title and author derived from the file itself: the stem, and `Unknown`.
    pub fn from_file_name(path: &Path) -> Self {
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        Self {
            title,
            authors: vec!["Unknown".to_string()],
            ..Self::default()
        }
    }
}

/// Reads metadata for `path`, falling back to the file name when parsing fails.
pub fn read(path: &Path) -> BookMetadata {
    let parsed = match extension(path).as_deref() {
        Some("epub") => read_epub(path),
        Some("pdf") => read_pdf(path),
        _ => None,
    };
    let mut meta = parsed.unwrap_or_else(|| BookMetadata::from_file_name(path));
    if meta.title.trim().is_empty() {
        meta.title = BookMetadata::from_file_name(path).title;
    }
    if meta.authors.is_empty() {
        meta.authors = vec!["Unknown".to_string()];
    }
    meta
}

/// Lower-case extension, treating `.kepub.epub` as `epub`.
fn extension(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let ext = name.rsplit('.').next()?;
    Some(ext.to_string())
}

// EPUB {{{

/// Minimal ZIP central-directory reader: only what an EPUB needs (stored and
/// deflated entries, no ZIP64, no encryption).
fn read_epub(path: &Path) -> Option<BookMetadata> {
    let zip = Zip::open(path).ok()?;

    let container = zip.read("META-INF/container.xml")?;
    let container = std::str::from_utf8(&container).ok()?;
    let opf_path = container_opf_path(container)?;
    let opf = zip.read(&opf_path)?;
    let opf = std::str::from_utf8(&opf).ok()?;

    let mut meta = parse_opf(opf)?;

    // Cover: the OPF points at a manifest item by id (`<meta name="cover">`),
    // or marks one with `properties="cover-image"` (EPUB 3).
    let opf_dir = opf_path.rsplit_once('/').map_or("", |(dir, _)| dir);
    if let Some((href, _)) = cover_href(opf) {
        let cover_path = join_zip_path(opf_dir, &href);
        meta.cover = zip.read(&cover_path).filter(|bytes| is_image(bytes));
    }
    Some(meta)
}

fn container_opf_path(container: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(container).ok()?;
    doc.descendants()
        .find(|n| n.has_tag_name("rootfile"))
        .and_then(|n| n.attribute("full-path"))
        .map(str::to_string)
}

fn join_zip_path(dir: &str, href: &str) -> String {
    let href = href.trim_start_matches("./");
    if dir.is_empty() {
        href.to_string()
    } else {
        format!("{dir}/{href}")
    }
}

fn is_image(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xD8]) // JPEG
        || bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"GIF8")
}

/// `(href, media_type)` of the cover image declared by the OPF.
fn cover_href(opf: &str) -> Option<(String, String)> {
    let doc = roxmltree::Document::parse(opf).ok()?;
    let manifest = doc.descendants().find(|n| n.has_tag_name("manifest"))?;

    let items: Vec<_> = manifest
        .children()
        .filter(|n| n.has_tag_name("item"))
        .collect();

    // EPUB 3: properties="cover-image".
    if let Some(item) = items.iter().find(|item| {
        item.attribute("properties")
            .is_some_and(|p| p.split_whitespace().any(|v| v == "cover-image"))
    }) && let Some(href) = item.attribute("href")
    {
        return Some((
            href.to_string(),
            item.attribute("media-type").unwrap_or_default().to_string(),
        ));
    }

    // EPUB 2: <meta name="cover" content="item-id">.
    let cover_id = doc
        .descendants()
        .filter(|n| n.has_tag_name("meta"))
        .find(|n| n.attribute("name") == Some("cover"))
        .and_then(|n| n.attribute("content"))?;
    let item = items
        .iter()
        .find(|item| item.attribute("id") == Some(cover_id))?;
    Some((
        item.attribute("href")?.to_string(),
        item.attribute("media-type").unwrap_or_default().to_string(),
    ))
}

const DC_NS: &str = "http://purl.org/dc/elements/1.1/";
const OPF_NS: &str = "http://www.idpf.org/2007/opf";

/// Reads the OPF metadata block into a [`BookMetadata`].
fn parse_opf(opf: &str) -> Option<BookMetadata> {
    let doc = roxmltree::Document::parse(opf).ok()?;
    let metadata = doc.descendants().find(|n| n.has_tag_name("metadata"))?;

    let mut meta = BookMetadata::default();
    let mut uuid: Option<String> = None;

    for child in metadata.children().filter(|n| n.is_element()) {
        let ns = child.tag_name().namespace().unwrap_or_default();
        let local = child.tag_name().name();
        let value = child.text().unwrap_or_default().trim();

        match (ns, local) {
            (DC_NS, "title") if meta.title.is_empty() => meta.title = value.to_string(),
            (DC_NS, "creator") if !value.is_empty() => {
                meta.authors.push(value.to_string());
            }
            (DC_NS, "language") if !value.is_empty() => {
                meta.language = text::canonical_language(value);
            }
            (DC_NS, "publisher") if !value.is_empty() => {
                meta.publisher = Some(value.to_string());
            }
            (DC_NS, "date") if !value.is_empty() => {
                meta.pubdate = text::iso_date(value);
            }
            (DC_NS, "subject") if !value.is_empty() => {
                meta.tags.push(value.to_string());
            }
            (DC_NS, "description") if !value.is_empty() => {
                let text = text::strip_html(value);
                if !text.is_empty() {
                    meta.description = Some(text);
                }
            }
            (DC_NS, "identifier") if !value.is_empty() => {
                let scheme = child
                    .attribute((OPF_NS, "scheme"))
                    .map(|s| s.to_ascii_lowercase());
                match scheme.as_deref() {
                    // Calibre's own book id and the book UUID are not
                    // identifiers the user cares about; the UUID is taken from
                    // the identifier marked as `unique-identifier` below.
                    Some("calibre") => {}
                    Some("uuid") => uuid = Some(value.to_string()),
                    Some("isbn") => meta
                        .identifiers
                        .push(("isbn".to_string(), text::clean_isbn(value))),
                    Some(other) => meta
                        .identifiers
                        .push((other.to_string(), value.to_string())),
                    None => {
                        if let Some(isbn) = value.strip_prefix("urn:isbn:") {
                            meta.identifiers
                                .push(("isbn".to_string(), text::clean_isbn(isbn)));
                        } else if let Some(u) = value.strip_prefix("urn:uuid:") {
                            uuid = Some(u.to_string());
                        }
                    }
                }
            }
            (_, "meta") => match child.attribute("name").unwrap_or_default() {
                "calibre:series" => meta.series = non_empty(child.attribute("content")),
                "calibre:series_index" => {
                    meta.series_index = child.attribute("content").and_then(text::parse_index);
                }
                _ => {}
            },
            _ => {}
        }
    }

    // Calibre stores the book UUID as an identifier; keep it only when it looks
    // like one, so a malformed file cannot put junk into `books.uuid`.
    if let Some(uuid) = uuid
        && text::looks_like_uuid(&uuid)
    {
        meta.identifiers.push(("uuid".to_string(), uuid));
    }

    Some(meta)
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

// }}}

// ZIP {{{

/// A read-only ZIP archive, opened by its central directory.
///
/// `flate2` is the only compression dependency (Rust backend, no C zlib), and
/// the header parsing here is the minimum an EPUB reader needs. ZIP64 archives
/// are not supported: they are far beyond the 4 GiB an EPUB ever reaches.
struct Zip {
    data: Vec<u8>,
    entries: Vec<ZipEntry>,
}

struct ZipEntry {
    name: String,
    method: u16,
    compressed_size: usize,
    uncompressed_size: usize,
    local_header_offset: usize,
}

impl Zip {
    fn open(path: &Path) -> Result<Self, String> {
        let data = fs::read(path).map_err(|e| e.to_string())?;
        let entries = Self::read_central_directory(&data)?;
        Ok(Self { data, entries })
    }

    fn read_central_directory(data: &[u8]) -> Result<Vec<ZipEntry>, String> {
        const EOCD: u32 = 0x0605_4b50;
        const CENTRAL: u32 = 0x0201_4b50;

        // The end-of-central-directory record is the last 22 bytes plus an
        // optional comment of up to 64 KiB.
        let search_from = data.len().saturating_sub(22 + 0xFFFF);
        let eocd = (search_from..data.len().saturating_sub(21))
            .rev()
            .find(|&i| le_u32(data, i) == Some(EOCD))
            .ok_or_else(|| "not a ZIP archive".to_string())?;

        let count = le_u16(data, eocd + 10).ok_or("truncated archive")? as usize;
        let mut offset = le_u32(data, eocd + 16).ok_or("truncated archive")? as usize;

        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            if le_u32(data, offset) != Some(CENTRAL) {
                return Err("corrupt central directory".to_string());
            }
            let method = le_u16(data, offset + 10).ok_or("truncated entry")?;
            let compressed_size = le_u32(data, offset + 20).ok_or("truncated entry")? as usize;
            let uncompressed_size = le_u32(data, offset + 24).ok_or("truncated entry")? as usize;
            let name_len = le_u16(data, offset + 28).ok_or("truncated entry")? as usize;
            let extra_len = le_u16(data, offset + 30).ok_or("truncated entry")? as usize;
            let comment_len = le_u16(data, offset + 32).ok_or("truncated entry")? as usize;
            let local_header_offset = le_u32(data, offset + 42).ok_or("truncated entry")? as usize;

            let name_start = offset + 46;
            let name_bytes = data
                .get(name_start..name_start + name_len)
                .ok_or("truncated entry name")?;
            let name = String::from_utf8_lossy(name_bytes).to_string();

            entries.push(ZipEntry {
                name,
                method,
                compressed_size,
                uncompressed_size,
                local_header_offset,
            });
            offset = name_start + name_len + extra_len + comment_len;
        }
        Ok(entries)
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        let entry = self
            .entries
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))?;
        self.entry_bytes(entry)
    }

    fn entry_bytes(&self, entry: &ZipEntry) -> Option<Vec<u8>> {
        const LOCAL: u32 = 0x0403_4b50;
        let base = entry.local_header_offset;
        if le_u32(&self.data, base) != Some(LOCAL) {
            return None;
        }
        let name_len = le_u16(&self.data, base + 26)? as usize;
        let extra_len = le_u16(&self.data, base + 28)? as usize;
        let start = base + 30 + name_len + extra_len;
        let raw = self.data.get(start..start + entry.compressed_size)?;

        match entry.method {
            0 => Some(raw.to_vec()),
            8 => {
                // Never trust the declared size beyond a sane EPUB budget.
                let mut out = Vec::with_capacity(entry.uncompressed_size);
                let decoder = DeflateDecoder::new(raw);
                decoder
                    .take(MAX_ENTRY_BYTES as u64)
                    .read_to_end(&mut out)
                    .ok()?;
                Some(out)
            }
            _ => None,
        }
    }
}

/// Largest single entry we are willing to inflate (covers, OPF, container).
const MAX_ENTRY_BYTES: usize = 32 * 1024 * 1024;

fn le_u16(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at + 2)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn le_u32(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at + 4)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

// }}}

// PDF {{{

/// Reads `Title`, `Author`, `Subject` and `Keywords` from the PDF `Info`
/// dictionary.
///
/// A PDF's structure is a graph of objects and a real parser is a dependency
/// of its own; the `Info` dictionary, however, is a plain dictionary that any
/// writer leaves in the file. Scanning for it gets title and author for the
/// overwhelming majority of PDFs, and anything missed falls back to the file
/// name — the same outcome Calibre has for a PDF without metadata.
fn read_pdf(path: &Path) -> Option<BookMetadata> {
    let data = fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&data);
    let info = find_info_dict(&text)?;

    let meta = BookMetadata {
        title: info_field(&info, "Title").unwrap_or_default(),
        authors: info_field(&info, "Author")
            .map(|a| text::split_authors(&a))
            .unwrap_or_default(),
        publisher: info_field(&info, "Publisher").filter(|v| !v.is_empty()),
        description: info_field(&info, "Subject").filter(|v| !v.is_empty()),
        tags: info_field(&info, "Keywords")
            .map(|k| {
                k.split([';', ','])
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        pubdate: info_field(&info, "CreationDate").and_then(|d| text::pdf_date(&d)),
        ..BookMetadata::default()
    };
    if meta.title.is_empty() && meta.authors.is_empty() {
        return None;
    }
    Some(meta)
}

/// The `Info` dictionary's body, when the file has one.
fn find_info_dict(text: &str) -> Option<String> {
    // `trailer << /Root 1 0 R /Info 4 0 R >>` in classic PDFs; in a cross
    // reference stream the trailer lives inside an object. Either way the
    // dictionary is reachable from the `/Info` reference, so take the last
    // dictionary that carries a `/Title` or `/Author` key.
    let mut best = None;
    for (start, _) in text.match_indices("<<") {
        let body = &text[start + 2..];
        let Some(end) = body.find(">>") else {
            continue;
        };
        let body = &body[..end];
        if body.contains("/Title") || body.contains("/Author") {
            best = Some(body.to_string());
        }
    }
    best
}

fn info_field(info: &str, key: &str) -> Option<String> {
    let needle = format!("/{key}");
    let start = info.find(&needle)? + needle.len();
    let rest = info[start..].trim_start();
    let raw = if let Some(hex) = rest.strip_prefix('<') {
        decode_pdf_hex(hex)?
    } else {
        let literal = rest.strip_prefix('(')?;
        let end = find_literal_end(literal)?;
        unescape_pdf_string(&literal[..end])
    };
    Some(raw.trim().to_string())
}

/// A PDF hex string: UTF-16BE when it carries a BOM, otherwise plain bytes.
fn decode_pdf_hex(hex: &str) -> Option<String> {
    let end = hex.find('>')?;
    let digits: String = hex[..end]
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect();
    let bytes: Vec<u8> = digits
        .as_bytes()
        .chunks(2)
        .filter_map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect();
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .chunks(2)
            .map(|c| u16::from_be_bytes([c[0], c.get(1).copied().unwrap_or(0)]))
            .collect();
        return Some(String::from_utf16_lossy(&units));
    }
    Some(String::from_utf8_lossy(&bytes).to_string())
}

/// Index of the `)` closing a PDF literal string, honouring escapes and
/// balanced parentheses.
fn find_literal_end(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 1usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'(' => {
                depth += 1;
                i += 1;
            }
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

fn unescape_pdf_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    // A literal string in a PDF is PDFDocEncoded; UTF-8 bytes decode fine and
    // a legacy encoding degrades to replacement characters rather than failing.
    out
}

// }}}

#[cfg(test)]
mod tests {
    use super::super::testbook;
    use super::*;

    #[test]
    fn an_epub_title_and_author_are_read() {
        let dir = testbook::temp_dir("epub-meta");
        let path = dir.join("book.epub");
        testbook::write_epub(
            &path,
            testbook::Epub {
                title: "The Hobbit",
                authors: &["J.R.R. Tolkien"],
                language: Some("en"),
                isbn: Some("9780261102217"),
                series: Some(("Middle-earth", 2.0)),
                tags: &["Fantasy", "Classic"],
                description: Some("<p>A hobbit goes there.</p>"),
                publisher: Some("Allen & Unwin"),
                date: Some("1937-09-21"),
                with_cover: true,
            },
        );

        let meta = read(&path);
        assert_eq!(meta.title, "The Hobbit");
        assert_eq!(meta.authors, vec!["J.R.R. Tolkien"]);
        assert_eq!(meta.language.as_deref(), Some("eng"));
        assert_eq!(meta.series.as_deref(), Some("Middle-earth"));
        assert_eq!(meta.series_index, Some(2.0));
        assert_eq!(meta.tags, vec!["Fantasy", "Classic"]);
        assert_eq!(meta.description.as_deref(), Some("A hobbit goes there."));
        assert_eq!(meta.publisher.as_deref(), Some("Allen & Unwin"));
        assert_eq!(meta.pubdate.as_deref(), Some("1937-09-21"));
        assert!(
            meta.identifiers
                .contains(&("isbn".into(), "9780261102217".into()))
        );
        let cover = meta.cover.expect("cover image");
        assert!(is_image(&cover), "cover should be an image");

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_epub_without_metadata_falls_back_to_the_file_name() {
        let dir = testbook::temp_dir("epub-bare");
        let path = dir.join("Some Book.epub");
        fs::write(&path, b"not a zip").unwrap();

        let meta = read(&path);
        assert_eq!(meta.title, "Some Book");
        assert_eq!(meta.authors, vec!["Unknown"]);
        assert!(meta.cover.is_none());

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_deflated_epub_is_read() {
        // Real EPUBs deflate their entries; only the fixture's stored entries
        // would leave the inflate path untested.
        let dir = testbook::temp_dir("epub-deflated");
        let path = dir.join("book.epub");
        let opf = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Deflated</dc:title>
    <dc:creator>Some Author</dc:creator>
    <dc:language>en</dc:language>
  </metadata>
  <manifest><item id="c1" href="c1.xhtml" media-type="application/xhtml+xml"/></manifest>
  <spine><itemref idref="c1"/></spine>
</package>"#;
        let container = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;
        fs::write(
            &path,
            testbook::zip_deflated(&[
                ("mimetype", b"application/epub+zip"),
                ("META-INF/container.xml", container.as_bytes()),
                ("content.opf", opf.as_bytes()),
                ("c1.xhtml", b"<html><body/></html>"),
            ]),
        )
        .unwrap();

        let meta = read(&path);
        assert_eq!(meta.title, "Deflated");
        assert_eq!(meta.authors, vec!["Some Author"]);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_pdf_info_dictionary_is_read() {
        let dir = testbook::temp_dir("pdf-meta");
        let path = dir.join("report.pdf");
        fs::write(
            &path,
            b"%PDF-1.4\n4 0 obj\n<< /Title (Quarterly Report) /Author (Jane Doe; John Roe) \
              /CreationDate (D:20240131120000Z) >>\nendobj\ntrailer\n<< /Root 1 0 R /Info 4 0 R >>\n%%EOF\n",
        )
        .unwrap();

        let meta = read(&path);
        assert_eq!(meta.title, "Quarterly Report");
        assert_eq!(meta.authors, vec!["Jane Doe", "John Roe"]);
        assert_eq!(meta.pubdate.as_deref(), Some("2024-01-31"));

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_pdf_without_info_uses_the_file_name() {
        let dir = testbook::temp_dir("pdf-bare");
        let path = dir.join("scan.pdf");
        fs::write(&path, b"%PDF-1.4\n%%EOF\n").unwrap();

        let meta = read(&path);
        assert_eq!(meta.title, "scan");

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn hex_encoded_utf16_pdf_strings_decode() {
        let dir = testbook::temp_dir("pdf-utf16");
        let path = dir.join("u.pdf");
        // "Война" as UTF-16BE with a BOM, written as a hex string.
        fs::write(
            &path,
            b"%PDF-1.4\n4 0 obj\n<< /Title <FEFF0412043E0439043D0430> >>\nendobj\n%%EOF\n",
        )
        .unwrap();

        let meta = read(&path);
        assert_eq!(meta.title, "Война");

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn kepub_files_are_read_as_epub() {
        assert_eq!(
            extension(Path::new("/x/Book.kepub.epub")).as_deref(),
            Some("epub")
        );
        assert_eq!(
            extension(Path::new("/x/Book.EPUB")).as_deref(),
            Some("epub")
        );
    }
}
