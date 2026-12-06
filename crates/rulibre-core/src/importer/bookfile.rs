//! Reads book metadata straight from the file, the way Calibre does when it
//! adds a book: EPUB via `META-INF/container.xml` → OPF, PDF via the
//! `Info` dictionary, MOBI/AZW/AZW3 via the Palm database and `EXTH` header,
//! FB2 via its `description` block, CBZ via `ComicInfo.xml`.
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
        Self {
            title: book_name(path),
            authors: vec!["Unknown".to_string()],
            ..Self::default()
        }
    }
}

/// Reads metadata for `path`, falling back to the file name when parsing fails.
pub fn read(path: &Path) -> BookMetadata {
    read_named(path, path)
}

/// [`read`] for a file that stands in for another, such as the FB2 unpacked
/// from an `.fb2.zip`: the metadata comes from `path`, and a title the book
/// lacks from the name of `named`, the file the user chose.
pub fn read_named(path: &Path, named: &Path) -> BookMetadata {
    let parsed = match extension(path).as_deref() {
        Some("epub") => read_epub(path),
        Some("pdf") => read_pdf(path),
        Some("mobi" | "azw" | "azw3" | "prc" | "pdb") => super::mobi::read(path),
        Some("fb2" | "fbz") => super::fb2::read(path),
        // `.fb2.zip` is an FB2 in an archive; the extension is `zip`.
        Some("zip") if is_fb2_zip(path) => super::fb2::read(path),
        Some("cbz") => super::cbz::read(path),
        _ => None,
    };
    let mut meta = parsed.unwrap_or_else(|| BookMetadata::from_file_name(named));
    if meta.title.trim().is_empty() {
        meta.title = BookMetadata::from_file_name(named).title;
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

/// True for `Book.fb2.zip`, the archive an FB2 is often distributed in.
fn is_fb2_zip(path: &Path) -> bool {
    path.file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .is_some_and(|name| name.ends_with(".fb2.zip"))
}

/// Writes the FB2 inside an `.fb2.zip` to a temporary file and returns its path.
///
/// The library stores books by format, and a reader cannot open a ZIP: the FB2
/// is what goes into `{author}/{title}/`, which is what Calibre does with the
/// same file. The caller owns the path and removes it after the import.
///
/// An archive we cannot unpack is an error, never a fallback: storing the ZIP
/// itself under an `.fb2` name would give a book no reader opens.
pub fn unpack_fb2_zip(path: &Path) -> Result<std::path::PathBuf, String> {
    let bytes = fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let zip = Zip::from_bytes(bytes).map_err(|e| format!("Cannot open the archive: {e}"))?;
    let name = zip.fb2_member().ok_or("The archive holds no FB2 book")?;
    let data = zip
        .read_book(&name)
        .ok_or_else(|| format!("Cannot unpack {name} from the archive"))?;
    if !looks_like_fb2(&data) {
        return Err(format!("{name} in the archive is not an FB2 book"));
    }

    // A random name, created only if nothing is there yet: never written
    // through a file or link that someone else put in the temp directory.
    let out = std::env::temp_dir().join(format!(
        "rulibre-{}-{}.fb2",
        std::process::id(),
        super::uuid::random()
    ));
    let unpack_err = |e: std::io::Error| format!("Cannot unpack the archive: {e}");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&out)
        .map_err(unpack_err)?;
    if let Err(e) = std::io::Write::write_all(&mut file, &data) {
        drop(file);
        let _ = fs::remove_file(&out);
        return Err(unpack_err(e));
    }
    Ok(out)
}

/// True when `data` is a FictionBook document. Its root element follows the
/// XML declaration and perhaps a comment or DOCTYPE, so the first 64 KiB are
/// searched, in the single-byte form and in both UTF-16 forms, with or
/// without a namespace prefix (`<fb:FictionBook>`).
fn looks_like_fb2(data: &[u8]) -> bool {
    let head = &data[..data.len().min(64 * 1024)];
    let contains = |needle: &[u8]| head.windows(needle.len()).any(|w| w == needle);
    let utf16 = |text: &[u8], little: bool| -> Vec<u8> {
        text.iter()
            .flat_map(|&b| if little { [b, 0] } else { [0, b] })
            .collect()
    };
    [b"<FictionBook".as_slice(), b":FictionBook".as_slice()]
        .into_iter()
        .any(|root| contains(root) || contains(&utf16(root, true)) || contains(&utf16(root, false)))
}

/// The display name of a file: its stem, without the `.fb2` of `.fb2.zip`.
pub fn book_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if is_fb2_zip(path) {
        let len = stem.len();
        if len > 4 && stem.is_char_boundary(len - 4) && stem[len - 4..].eq_ignore_ascii_case(".fb2")
        {
            return stem[..len - 4].to_string();
        }
    }
    stem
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

/// True when `bytes` starts with a signature of an image format a library can
/// show as a cover.
pub(super) fn is_image(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xD8]) // JPEG
        || bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"GIF8")
        || bytes.starts_with(b"RIFF") // WebP, checked below
            && bytes.get(8..12) == Some(b"WEBP")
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
    // Every `dc:creator`, with its role, for the author rule below.
    let mut creators: Vec<(String, Vec<String>)> = Vec::new();
    let refined_roles = refined_roles(metadata);

    for child in metadata.children().filter(|n| n.is_element()) {
        let ns = child.tag_name().namespace().unwrap_or_default();
        let local = child.tag_name().name();
        let value = child.text().unwrap_or_default().trim();

        match (ns, local) {
            (DC_NS, "title") if meta.title.is_empty() => meta.title = value.to_string(),
            (DC_NS, "creator") if !value.is_empty() => {
                // EPUB 2 puts the role on the element, EPUB 3 in a
                // `<meta refines="#id" property="role">`.
                // A blank role is no role, which makes an author.
                let roles: Vec<String> = match child
                    .attribute((OPF_NS, "role"))
                    .or_else(|| child.attribute("role"))
                    .filter(|role| !role.trim().is_empty())
                {
                    Some(role) => vec![role.to_string()],
                    None => child
                        .attribute("id")
                        .and_then(|id| refined_roles.get(id).cloned())
                        .unwrap_or_default(),
                };
                creators.push((value.to_string(), roles));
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

    // Authors are the creators with role `aut` or no role, as in Calibre: an
    // editor, illustrator or translator is not an author. A book that credits
    // nobody as author keeps every creator rather than none.
    let is_author = |roles: &Vec<String>| {
        roles.is_empty()
            || roles
                .iter()
                .any(|role| role.trim().eq_ignore_ascii_case("aut"))
    };
    meta.authors = if creators.iter().any(|(_, role)| is_author(role)) {
        creators
            .into_iter()
            .filter(|(_, role)| is_author(role))
            .map(|(name, _)| name)
            .collect()
    } else {
        creators.into_iter().map(|(name, _)| name).collect()
    };

    // Calibre stores the book UUID as an identifier; keep it only when it looks
    // like one, so a malformed file cannot put junk into `books.uuid`.
    if let Some(uuid) = uuid
        && text::looks_like_uuid(&uuid)
    {
        meta.identifiers
            .push(("uuid".to_string(), uuid.to_ascii_lowercase()));
    }

    Some(meta)
}

/// EPUB 3 roles: `<meta refines="#creator-id" property="role">edt</meta>`,
/// keyed by the id without its `#`. One creator may carry several roles.
fn refined_roles(metadata: roxmltree::Node) -> std::collections::HashMap<String, Vec<String>> {
    let mut roles: std::collections::HashMap<String, Vec<String>> = Default::default();
    for node in metadata
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "meta")
        .filter(|n| n.attribute("property") == Some("role"))
    {
        let Some(id) = node.attribute("refines").and_then(|r| r.strip_prefix('#')) else {
            continue;
        };
        let role = node.text().unwrap_or_default().trim();
        if !role.is_empty() {
            roles
                .entry(id.to_string())
                .or_default()
                .push(role.to_string());
        }
    }
    roles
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
///
/// The same reader serves `.fb2.zip` and CBZ, which are the same container.
pub(super) struct Zip {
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
    pub(super) fn open(path: &Path) -> Result<Self, String> {
        let data = fs::read(path).map_err(|e| e.to_string())?;
        Self::from_bytes(data)
    }

    /// The same archive from bytes already in memory (an FB2 we have read for
    /// its encoding, say).
    pub(super) fn from_bytes(data: Vec<u8>) -> Result<Self, String> {
        let entries = Self::read_central_directory(&data)?;
        Ok(Self { data, entries })
    }

    /// The names of every entry, in the order the central directory lists them.
    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|entry| entry.name.as_str())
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

    /// An entry of up to [`MAX_ENTRY_BYTES`]: a cover, an OPF, a container.
    /// `None` for anything larger rather than a silently cut copy.
    pub(super) fn read(&self, name: &str) -> Option<Vec<u8>> {
        self.read_limited(name, MAX_ENTRY_BYTES)
    }

    /// An entry that is the book itself (the FB2 in `.fb2.zip`), which may be
    /// far larger than any cover: an illustrated FB2 carries its images inline.
    pub(super) fn read_book(&self, name: &str) -> Option<Vec<u8>> {
        self.read_limited(name, MAX_BOOK_BYTES)
    }

    /// The member of an `.fb2.zip` that is the book: the first `.fb2` entry,
    /// or the first entry when none is named so (some sites drop the suffix).
    ///
    /// Directories and the resource forks macOS adds to an archive
    /// (`__MACOSX/._Book.fb2`) are never the book.
    ///
    /// Without an `.fb2` name, the first entry whose content is a FictionBook
    /// wins, so a `cover.jpg` listed before the book is not taken for it.
    pub(super) fn fb2_member(&self) -> Option<String> {
        let candidates = || self.names().filter(|name| is_real_entry(name));
        candidates()
            .find(|name| name.to_ascii_lowercase().ends_with(".fb2"))
            .or_else(|| {
                candidates().find(|name| {
                    self.read_book(name)
                        .is_some_and(|data| looks_like_fb2(&data))
                })
            })
            .map(str::to_string)
    }

    fn read_limited(&self, name: &str, limit: usize) -> Option<Vec<u8>> {
        let entry = self
            .entries
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))?;
        self.entry_bytes(entry, limit)
    }

    fn entry_bytes(&self, entry: &ZipEntry, limit: usize) -> Option<Vec<u8>> {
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
            0 if raw.len() <= limit => Some(raw.to_vec()),
            8 => {
                // Never trust the declared size: inflate at most one byte past
                // the limit, and refuse the entry if that byte exists. A cut
                // copy must never pass for the whole entry.
                // The declared size is a hint, not a promise: a few bytes of
                // archive must not reserve a gigabyte.
                const MAX_RESERVE: usize = 16 * 1024 * 1024;
                let mut out =
                    Vec::with_capacity(entry.uncompressed_size.min(limit).min(MAX_RESERVE));
                let decoder = DeflateDecoder::new(raw);
                decoder.take(limit as u64 + 1).read_to_end(&mut out).ok()?;
                (out.len() <= limit).then_some(out)
            }
            _ => None,
        }
    }
}

/// False for what an archive carries besides its content: directories and
/// the resource forks macOS adds (`__MACOSX/…`, `._page.jpg`).
pub(super) fn is_real_entry(name: &str) -> bool {
    let file = name.rsplit('/').next().unwrap_or(name);
    !name.ends_with('/') && !name.starts_with("__MACOSX/") && !file.starts_with("._")
}

/// Largest single entry we are willing to inflate (covers, OPF, container).
const MAX_ENTRY_BYTES: usize = 32 * 1024 * 1024;

/// Largest book we are willing to inflate from an archive. Generous on
/// purpose: it only guards against a ZIP bomb, not against a big book.
const MAX_BOOK_BYTES: usize = 1024 * 1024 * 1024;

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

    // MOBI {{{}}

    #[test]
    fn a_mobi_title_author_and_cover_are_read() {
        let dir = testbook::temp_dir("mobi-meta");
        let path = dir.join("book.mobi");
        testbook::write_mobi(
            &path,
            testbook::Mobi {
                title: "The Hobbit",
                authors: &["J.R.R. Tolkien"],
                publisher: Some("Allen & Unwin"),
                isbn: Some("978-0-261-10221-7"),
                subjects: &["Fantasy", "Classic"],
                language: Some("en"),
                description: Some("A hobbit goes there."),
                pubdate: Some("1937-09-21"),
                with_cover: true,
                ..testbook::Mobi::default()
            },
        );

        let meta = read(&path);
        assert_eq!(meta.title, "The Hobbit");
        assert_eq!(meta.authors, vec!["J.R.R. Tolkien"]);
        assert_eq!(meta.publisher.as_deref(), Some("Allen & Unwin"));
        assert_eq!(meta.language.as_deref(), Some("eng"));
        assert_eq!(meta.pubdate.as_deref(), Some("1937-09-21"));
        assert_eq!(meta.description.as_deref(), Some("A hobbit goes there."));
        assert_eq!(meta.tags, vec!["Fantasy", "Classic"]);
        assert!(
            meta.identifiers
                .contains(&("isbn".into(), "9780261102217".into())),
            "{:?}",
            meta.identifiers
        );
        let cover = meta.cover.expect("cover image");
        assert!(is_image(&cover), "the cover record is a JPEG");

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_azw3_with_a_kf8_boundary_is_read() {
        // A joint AZW3 has a MOBI 6 header, a `BOUNDARY` record and a second
        // (KF8) header. The first header carries the metadata, so the file
        // must import with its title, not fall back to the file name.
        let dir = testbook::temp_dir("azw3-meta");
        let path = dir.join("book.azw3");
        testbook::write_mobi(
            &path,
            testbook::Mobi {
                title: "Words of Radiance",
                authors: &["Brandon Sanderson"],
                language: Some("en"),
                kf8_boundary: true,
                ..testbook::Mobi::default()
            },
        );

        let meta = read(&path);
        assert_eq!(meta.title, "Words of Radiance");
        assert_eq!(meta.authors, vec!["Brandon Sanderson"]);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_drm_mobi_still_gives_up_its_metadata() {
        // EXTH 406/407 mean the text is encrypted; the header and the EXTH
        // block never are, which is why Calibre reads them too.
        let dir = testbook::temp_dir("mobi-drm");
        let path = dir.join("book.azw");
        testbook::write_mobi(
            &path,
            testbook::Mobi {
                title: "Bought Somewhere",
                authors: &["A Writer"],
                drm: true,
                ..testbook::Mobi::default()
            },
        );

        let meta = read(&path);
        assert_eq!(meta.title, "Bought Somewhere");
        assert_eq!(meta.authors, vec!["A Writer"]);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_truncated_mobi_falls_back_to_the_file_name() {
        let dir = testbook::temp_dir("mobi-truncated");
        let path = dir.join("Half a Book.mobi");
        let bytes = testbook::mobi_bytes(&testbook::Mobi {
            title: "Half a Book",
            authors: &["Somebody"],
            ..testbook::Mobi::default()
        });
        // Cut inside record 0: the header cannot be trusted any more.
        fs::write(&path, &bytes[..bytes.len() / 4]).unwrap();

        let meta = read(&path);
        assert_eq!(meta.title, "Half a Book");
        assert_eq!(meta.authors, vec!["Unknown"]);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_that_is_not_a_palm_database_is_not_a_mobi() {
        let dir = testbook::temp_dir("mobi-garbage");
        let path = dir.join("random.mobi");
        fs::write(&path, vec![0xABu8; 4096]).unwrap();

        let meta = read(&path);
        assert_eq!(meta.title, "random");
        assert_eq!(meta.authors, vec!["Unknown"]);

        fs::remove_dir_all(&dir).unwrap();
    }

    // FB2 {{{}}

    fn tolkien() -> [testbook::Fb2Author<'static>; 1] {
        [testbook::Fb2Author {
            first: Some("John Ronald Reuel"),
            last: Some("Tolkien"),
            ..testbook::Fb2Author::default()
        }]
    }

    #[test]
    fn an_fb2_is_read_in_utf8() {
        let dir = testbook::temp_dir("fb2-utf8");
        let path = dir.join("book.fb2");
        let authors = tolkien();
        testbook::write_fb2(
            &path,
            testbook::Fb2 {
                title: "The Hobbit",
                authors: &authors,
                genres: &["fantasy", "classic"],
                keywords: Some("hobbit, dragon"),
                annotation: Some("<p>A hobbit goes <emphasis>there</emphasis>.</p>"),
                lang: Some("en"),
                sequence: Some(("Middle-earth", "2")),
                publisher: Some("Allen & Unwin"),
                year: Some("1937"),
                isbn: Some("978-0-261-10221-7"),
                with_cover: true,
            },
            "utf-8",
        );

        let meta = read(&path);
        assert_eq!(meta.title, "The Hobbit");
        assert_eq!(meta.authors, vec!["John Ronald Reuel Tolkien"]);
        assert_eq!(meta.language.as_deref(), Some("eng"));
        assert_eq!(meta.publisher.as_deref(), Some("Allen & Unwin"));
        assert_eq!(meta.series.as_deref(), Some("Middle-earth"));
        assert_eq!(meta.series_index, Some(2.0));
        assert_eq!(meta.description.as_deref(), Some("A hobbit goes there."));
        assert_eq!(meta.tags, vec!["fantasy", "classic", "hobbit", "dragon"]);
        assert_eq!(meta.pubdate.as_deref(), Some("1937-06-02"));
        assert!(
            meta.identifiers
                .contains(&("isbn".into(), "9780261102217".into()))
        );
        let cover = meta.cover.expect("cover image");
        assert!(is_image(&cover));

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_windows_1251_fb2_is_decoded() {
        // The encoding a Russian FB2 in the wild almost always uses.
        let dir = testbook::temp_dir("fb2-cp1251");
        let path = dir.join("book.fb2");
        let authors = [testbook::Fb2Author {
            first: Some("Лев"),
            last: Some("Толстой"),
            ..testbook::Fb2Author::default()
        }];
        testbook::write_fb2(
            &path,
            testbook::Fb2 {
                title: "Война и мир",
                authors: &authors,
                lang: Some("ru"),
                ..testbook::Fb2::default()
            },
            "windows-1251",
        );

        let meta = read(&path);
        assert_eq!(meta.title, "Война и мир");
        assert_eq!(meta.authors, vec!["Лев Толстой"]);
        assert_eq!(meta.language.as_deref(), Some("rus"));

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn fb2_authors_handle_several_names_and_nicknames() {
        let dir = testbook::temp_dir("fb2-authors");
        let path = dir.join("book.fb2");
        let authors = [
            testbook::Fb2Author {
                first: Some("Jane"),
                last: Some("Doe"),
                ..testbook::Fb2Author::default()
            },
            testbook::Fb2Author {
                nickname: Some("Strannik"),
                ..testbook::Fb2Author::default()
            },
        ];
        testbook::write_fb2(
            &path,
            testbook::Fb2 {
                title: "Two Authors",
                authors: &authors,
                ..testbook::Fb2::default()
            },
            "utf-8",
        );

        let meta = read(&path);
        assert_eq!(meta.authors, vec!["Jane Doe", "Strannik"]);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_half_index_in_an_fb2_sequence_is_kept() {
        let dir = testbook::temp_dir("fb2-half");
        let path = dir.join("book.fb2");
        testbook::write_fb2(
            &path,
            testbook::Fb2 {
                title: "A Novella",
                sequence: Some(("Saga", "2.5")),
                ..testbook::Fb2::default()
            },
            "utf-8",
        );

        let meta = read(&path);
        assert_eq!(meta.series.as_deref(), Some("Saga"));
        assert_eq!(meta.series_index, Some(2.5));

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_fb2_inside_a_zip_is_read() {
        let dir = testbook::temp_dir("fb2-zip");
        let path = dir.join("book.fb2.zip");
        let xml = testbook::fb2_xml(
            &testbook::Fb2 {
                title: "Zipped",
                ..testbook::Fb2::default()
            },
            "utf-8",
        );
        fs::write(
            &path,
            testbook::zip_deflated(&[("book.fb2", xml.as_bytes())]),
        )
        .unwrap();

        let meta = read(&path);
        assert_eq!(meta.title, "Zipped");

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_fb2_without_a_description_falls_back_to_the_file_name() {
        let dir = testbook::temp_dir("fb2-bare");
        let path = dir.join("Nameless.fb2");
        fs::write(
            &path,
            br#"<?xml version="1.0" encoding="utf-8"?><FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0"><body><section><p>x</p></section></body></FictionBook>"#,
        )
        .unwrap();

        let meta = read(&path);
        assert_eq!(meta.title, "Nameless");
        assert_eq!(meta.authors, vec!["Unknown"]);

        fs::remove_dir_all(&dir).unwrap();
    }

    // CBZ {{{}}

    #[test]
    fn a_cbz_comic_info_is_read() {
        let dir = testbook::temp_dir("cbz-info");
        let path = dir.join("comic.cbz");
        let info = testbook::comic_info_xml("The Long Halloween", "Batman", "13", "Jeph Loeb");
        testbook::write_cbz(&path, Some(&info), 3);

        let meta = read(&path);
        assert_eq!(meta.title, "The Long Halloween");
        assert_eq!(meta.authors, vec!["Jeph Loeb"]);
        assert_eq!(meta.series.as_deref(), Some("Batman"));
        assert_eq!(meta.series_index, Some(13.0));
        assert_eq!(meta.publisher.as_deref(), Some("DC Comics"));
        assert_eq!(meta.language.as_deref(), Some("eng"));
        assert_eq!(meta.tags, vec!["Crime", "Superhero"]);
        // The first page is the cover when the archive has no cover of its own.
        assert!(is_image(&meta.cover.expect("cover")));

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_cbz_without_comic_info_uses_the_file_name() {
        let dir = testbook::temp_dir("cbz-plain");
        let path = dir.join("Some Comic.cbz");
        testbook::write_cbz(&path, None, 2);

        let meta = read(&path);
        assert_eq!(meta.title, "Some Comic");
        assert_eq!(meta.authors, vec!["Unknown"]);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_cbz_that_is_not_a_zip_falls_back() {
        let dir = testbook::temp_dir("cbz-broken");
        let path = dir.join("Broken.cbz");
        fs::write(&path, b"not a zip at all").unwrap();

        let meta = read(&path);
        assert_eq!(meta.title, "Broken");

        fs::remove_dir_all(&dir).unwrap();
    }

    fn opf_with(metadata: &str) -> String {
        format!(
            r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:title>The Lord of the Rings</dc:title>
    {metadata}
  </metadata>
</package>"#
        )
    }

    #[test]
    fn epub2_editors_and_illustrators_are_not_authors() {
        let opf = opf_with(
            r#"<dc:creator opf:role="aut">J.R.R. Tolkien</dc:creator>
               <dc:creator opf:role="ill">Alan Lee</dc:creator>
               <dc:creator opf:role="edt">Christopher Tolkien</dc:creator>
               <dc:creator>Somebody Without A Role</dc:creator>"#,
        );
        let meta = parse_opf(&opf).unwrap();
        assert_eq!(
            meta.authors,
            vec!["J.R.R. Tolkien", "Somebody Without A Role"]
        );
    }

    #[test]
    fn epub3_refined_roles_are_honoured() {
        let opf = opf_with(
            r##"<dc:creator id="c1">J.R.R. Tolkien</dc:creator>
                <meta refines="#c1" property="role" scheme="marc:relators">aut</meta>
                <dc:creator id="c2">Alan Lee</dc:creator>
                <meta refines="#c2" property="role" scheme="marc:relators">ill</meta>"##,
        );
        let meta = parse_opf(&opf).unwrap();
        assert_eq!(meta.authors, vec!["J.R.R. Tolkien"]);
    }

    #[test]
    fn a_blank_role_counts_as_no_role() {
        let opf = opf_with(
            r#"<dc:creator opf:role="aut">A</dc:creator>
               <dc:creator opf:role=" ">B</dc:creator>"#,
        );
        let meta = parse_opf(&opf).unwrap();
        assert_eq!(meta.authors, vec!["A", "B"]);
    }

    #[test]
    fn a_book_without_any_author_role_keeps_its_creators() {
        let opf = opf_with(r#"<dc:creator opf:role="edt">Christopher Tolkien</dc:creator>"#);
        let meta = parse_opf(&opf).unwrap();
        assert_eq!(meta.authors, vec!["Christopher Tolkien"]);
    }

    #[test]
    fn an_entry_over_the_limit_is_refused_not_cut() {
        // One repeated byte deflates to almost nothing: the archive stays small.
        let big = vec![b'a'; MAX_ENTRY_BYTES + 10];
        let zip = Zip::from_bytes(testbook::zip_deflated(&[("big.fb2", &big)])).unwrap();
        assert!(zip.read("big.fb2").is_none(), "a cut copy must not pass");
        assert_eq!(zip.read_book("big.fb2").map(|b| b.len()), Some(big.len()));
    }

    #[test]
    fn an_fb2_zip_that_holds_no_fb2_is_not_unpacked() {
        let dir = testbook::temp_dir("unpack-not-fb2");
        let path = dir.join("Book.fb2.zip");
        fs::write(&path, testbook::zip_deflated(&[("readme", b"Not a book.")])).unwrap();
        assert!(unpack_fb2_zip(&path).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_name_of_an_fb2_zip_drops_both_extensions() {
        assert_eq!(
            book_name(Path::new("/x/War and Peace.fb2.zip")),
            "War and Peace"
        );
        assert_eq!(
            book_name(Path::new("/x/War and Peace.FB2.ZIP")),
            "War and Peace"
        );
        assert_eq!(book_name(Path::new("/x/Book.epub")), "Book");
        assert_eq!(book_name(Path::new("/x/Архив.zip")), "Архив");
    }

    #[test]
    fn a_creator_with_several_refined_roles_is_an_author_if_one_is_aut() {
        let opf = opf_with(
            r##"<dc:creator id="c1">Tove Jansson</dc:creator>
                <meta refines="#c1" property="role">aut</meta>
                <meta refines="#c1" property="role">ill</meta>
                <dc:creator id="c2">Thomas Warburton</dc:creator>
                <meta refines="#c2" property="role">trl</meta>"##,
        );
        let meta = parse_opf(&opf).unwrap();
        assert_eq!(meta.authors, vec!["Tove Jansson"]);
    }

    #[test]
    fn a_declared_uuid_is_stored_in_lower_case() {
        let opf = opf_with(
            r#"<dc:identifier>urn:uuid:ABCDEF01-2222-3333-4444-555555555555</dc:identifier>"#,
        );
        let meta = parse_opf(&opf).unwrap();
        assert!(meta.identifiers.contains(&(
            "uuid".to_string(),
            "abcdef01-2222-3333-4444-555555555555".to_string()
        )));
    }

    #[test]
    fn fb2_documents_are_recognised_in_every_shape() {
        assert!(looks_like_fb2(b"<?xml version=\"1.0\"?><FictionBook>"));
        // A long comment before the root.
        let mut long = b"<?xml version=\"1.0\"?><!--".to_vec();
        long.extend(std::iter::repeat_n(b'x', 10_000));
        long.extend(b"--><FictionBook>");
        assert!(looks_like_fb2(&long));
        // UTF-16 LE and BE, with their byte-order marks.
        let le: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("<FictionBook>".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let be: Vec<u8> = [0xFE, 0xFF]
            .into_iter()
            .chain("<FictionBook>".encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        assert!(looks_like_fb2(&le));
        assert!(looks_like_fb2(&be));
        // A namespace prefix on the root, which `fb2::parse` reads fine.
        assert!(looks_like_fb2(
            b"<?xml version=\"1.0\"?><fb:FictionBook xmlns:fb=\"http://www.gribuser.ru/xml/fictionbook/2.0\">"
        ));
        assert!(!looks_like_fb2(b"Not a book."));
    }

    #[test]
    fn macos_resource_forks_are_not_taken_for_the_book() {
        let zip = Zip::from_bytes(testbook::zip_stored(&[
            ("__MACOSX/", b""),
            ("__MACOSX/._Book.fb2", b"\x00\x05\x16\x07"),
            ("._Book.fb2", b"\x00\x05\x16\x07"),
            ("Book.fb2", b"<FictionBook/>"),
        ]))
        .unwrap();
        assert_eq!(zip.fb2_member().as_deref(), Some("Book.fb2"));
    }
}
