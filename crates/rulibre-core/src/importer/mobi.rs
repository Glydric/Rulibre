//! MOBI, AZW and AZW3 metadata.
//!
//! The format is a Palm database: a 78-byte header, a table of 8-byte record
//! entries, and then the records themselves. Record 0 is the interesting one —
//! a 16-byte `PalmDOC` header, the MOBI header behind it, and, when the header
//! says so, an `EXTH` block of `(id, size, data)` records that carries the
//! metadata Amazon's format has no other place for.
//!
//! The field numbers here are the format, documented on MobileRead and
//! implemented by every reader: `EXTH` ids 100 (author), 101 (publisher), 103
//! (description), 104 (ISBN), 105 (subject), 106 (publication date), 108
//! (contributor), 109 (rights), 112 (source), 113 (ASIN), 201/202 (cover and
//! thumbnail record), 503 (updated title) and 524 (language). The MOBI header
//! itself supplies the title (`full_name_offset`/`full_name_length`) and the
//! text encoding, and `first_image_index`/`image_base` turn the cover record
//! number from EXTH into a real record.
//!
//! An AZW3 (KF8) file is the same container. A "joint" AZW3 has a MOBI 6 part
//! followed by a `BOUNDARY` record and a second, KF8 header; the first header
//! and its EXTH carry the metadata, so reading it is enough — the KF8 part
//! describes the same book.
//!
//! DRM does not stop any of this: the header and the EXTH block are never
//! encrypted, only the text records are. The metadata is read and the book is
//! imported as it is, exactly like Calibre does.

use std::path::Path;

use super::{bookfile::BookMetadata, charset, text};

/// The Palm database header, up to and including the record table.
const PDB_HEADER_LEN: usize = 78;
const PDB_RECORD_ENTRY_LEN: usize = 8;

/// Where the MOBI header starts inside record 0 (after the `PalmDOC` header).
const MOBI_HEADER_OFFSET: usize = 16;

/// Field offsets inside the MOBI header.
const MOBI_TEXT_ENCODING: usize = 12;
const MOBI_FULL_NAME_OFFSET: usize = 68;
const MOBI_FULL_NAME_LENGTH: usize = 72;
const MOBI_EXTH_FLAGS: usize = 112;
/// Record number of the first image. EXTH's cover offset counts from here, so
/// the field is both the image base and the first image index.
const MOBI_FIRST_IMAGE_INDEX: usize = 92;

/// The `EXTH` flag in the MOBI header's flags field.
const EXTH_FLAG: u32 = 0x40;

/// EXTH record ids we use.
const EXTH_AUTHOR: u32 = 100;
const EXTH_PUBLISHER: u32 = 101;
const EXTH_DESCRIPTION: u32 = 103;
const EXTH_ISBN: u32 = 104;
const EXTH_SUBJECT: u32 = 105;
const EXTH_PUBLISHING_DATE: u32 = 106;
const EXTH_CONTRIBUTOR: u32 = 108;
const EXTH_RIGHTS: u32 = 109;
const EXTH_SOURCE: u32 = 112;
const EXTH_ASIN: u32 = 113;
const EXTH_COVER_OFFSET: u32 = 201;
const EXTH_THUMBNAIL_OFFSET: u32 = 202;
const EXTH_UPDATED_TITLE: u32 = 503;
const EXTH_LANGUAGE: u32 = 524;

/// The record number an EXTH cover field must not be.
const NO_RECORD: u32 = 0xFFFF_FFFF;

/// Reads a MOBI/AZW/AZW3 file. `None` when the container is not a Palm database
/// with a MOBI header we understand.
pub fn read(path: &Path) -> Option<BookMetadata> {
    let data = std::fs::read(path).ok()?;
    let records = PalmRecords::parse(&data)?;
    let record0 = records.record(0)?;

    let header = MobiHeader::parse(record0)?;
    let encoding = header.encoding();
    let mut meta = BookMetadata {
        title: header.title(encoding),
        ..BookMetadata::default()
    };

    let mut cover_offset = None;
    let mut thumbnail_offset = None;

    if let Some(exth) = header.exth() {
        for field in exth.fields() {
            match field.id {
                EXTH_AUTHOR => {
                    let author = field.text(encoding);
                    for author in split_mobi_authors(&author) {
                        if !meta.authors.contains(&author) {
                            meta.authors.push(author);
                        }
                    }
                }
                EXTH_PUBLISHER => meta.publisher = non_empty(field.text(encoding)),
                EXTH_DESCRIPTION => {
                    let description = text::strip_html(&field.text(encoding));
                    if !description.is_empty() {
                        meta.description = Some(description);
                    }
                }
                EXTH_ISBN => {
                    let isbn = text::clean_isbn(&field.text(encoding));
                    if !isbn.is_empty() {
                        meta.identifiers.push(("isbn".to_string(), isbn));
                    }
                }
                EXTH_SUBJECT => {
                    // One record per subject, and several subjects may share
                    // one record separated by semicolons.
                    for tag in field.text(encoding).split(';') {
                        let tag = tag.trim();
                        if !tag.is_empty() && !meta.tags.iter().any(|t| t == tag) {
                            meta.tags.push(tag.to_string());
                        }
                    }
                }
                EXTH_PUBLISHING_DATE => {
                    if meta.pubdate.is_none() {
                        meta.pubdate = text::iso_date(&field.text(encoding));
                    }
                }
                EXTH_SOURCE => {
                    // Some Amazon samples carry the ISBN here; Calibre's own
                    // books put their uuid in `calibre:<uuid>`.
                    let source = field.text(encoding);
                    let lower = source.to_ascii_lowercase();
                    if let Some(isbn) = lower.strip_prefix("urn:isbn:") {
                        if !meta.identifiers.iter().any(|(kind, _)| kind == "isbn") {
                            let isbn = text::clean_isbn(isbn);
                            if !isbn.is_empty() {
                                meta.identifiers.push(("isbn".to_string(), isbn));
                            }
                        }
                    } else if let Some(uuid) = source.get("calibre:".len()..)
                        && lower.starts_with("calibre:")
                        && text::looks_like_uuid(uuid)
                    {
                        meta.identifiers
                            .push(("uuid".to_string(), uuid.to_string()));
                    }
                }
                EXTH_ASIN => {
                    let asin = field.text(charset::Encoding::Utf8).trim().to_string();
                    if !asin.is_empty() {
                        meta.identifiers.push(("mobi-asin".to_string(), asin));
                    }
                }
                EXTH_COVER_OFFSET => {
                    cover_offset = field.u32().filter(|index| *index != NO_RECORD);
                }
                EXTH_THUMBNAIL_OFFSET => {
                    thumbnail_offset = field.u32().filter(|index| *index != NO_RECORD);
                }
                EXTH_UPDATED_TITLE => {
                    // Amazon treats this as the definitive title: the one in
                    // the MOBI header loses non-ASCII characters when a book
                    // goes through Amazon's mail service.
                    let title = field.text(encoding);
                    if !title.trim().is_empty() {
                        meta.title = title.trim().to_string();
                    }
                }
                EXTH_LANGUAGE => {
                    meta.language = text::canonical_language(&field.text(encoding));
                }
                EXTH_CONTRIBUTOR | EXTH_RIGHTS => {}
                _ => {}
            }
        }
    }

    // The cover is a real record, addressed through `image_base`: EXTH holds a
    // *relative* index into the image records. `image_base` is `0xFFFFFFFF` in
    // a file with no images at all, which must not wrap into a record number.
    meta.cover = cover_offset
        .and_then(|index| image_record(&records, &header, index))
        .or_else(|| {
            thumbnail_offset
                .filter(|index| *index > 0)
                .and_then(|index| image_record(&records, &header, index))
        })
        .filter(|bytes| super::bookfile::is_image(bytes))
        .map(<[u8]>::to_vec);

    Some(meta)
}

/// The image record EXTH points at, when the file has one there.
fn image_record<'a>(
    records: &PalmRecords<'a>,
    header: &MobiHeader<'_>,
    index: u32,
) -> Option<&'a [u8]> {
    let base = header.image_base();
    if base == NO_RECORD {
        return None;
    }
    records.record(base.checked_add(index)?)
}

/// The Palm database record table.
struct PalmRecords<'a> {
    data: &'a [u8],
    offsets: Vec<usize>,
}

impl<'a> PalmRecords<'a> {
    fn parse(data: &'a [u8]) -> Option<Self> {
        if data.len() < PDB_HEADER_LEN {
            return None;
        }
        // The type and creator are `BOOKMOBI` for every book file, but a
        // `TEXTREAD`-typed file is a plain text Palm doc and has no MOBI
        // header — its metadata is not what we can read.
        let kind = data.get(60..68)?;
        if kind != b"BOOKMOBI" {
            return None;
        }
        let count = u16::from_be_bytes([data[76], data[77]]) as usize;
        // A record table that does not fit in the file means a truncated or
        // corrupt container; nothing below would be trustworthy.
        let table_end = PDB_HEADER_LEN.checked_add(count.checked_mul(PDB_RECORD_ENTRY_LEN)?)?;
        if count == 0 || table_end > data.len() {
            return None;
        }
        let mut offsets = Vec::with_capacity(count);
        for i in 0..count {
            let at = PDB_HEADER_LEN + i * PDB_RECORD_ENTRY_LEN;
            let offset = be_u32(data, at)? as usize;
            if offset >= data.len() {
                return None;
            }
            offsets.push(offset);
        }
        Some(Self { data, offsets })
    }

    /// Record `number`, from its offset up to the next record's offset.
    fn record(&self, number: u32) -> Option<&'a [u8]> {
        let number = usize::try_from(number).ok()?;
        let start = *self.offsets.get(number)?;
        let end = self
            .offsets
            .get(number + 1)
            .copied()
            .unwrap_or(self.data.len());
        if end <= start {
            return None;
        }
        self.data.get(start..end)
    }
}

/// The MOBI header at the front of record 0.
struct MobiHeader<'a> {
    /// The whole of record 0: the MOBI header's own fields are addressed from
    /// its start, but the title string's offset counts from record 0.
    record0: &'a [u8],
    /// The MOBI header itself, which begins after the `PalmDOC` header.
    raw: &'a [u8],
    mobi_length: usize,
}

impl<'a> MobiHeader<'a> {
    fn parse(record0: &'a [u8]) -> Option<Self> {
        // `PalmDOC` (or, in the oldest files, something else) then the MOBI
        // header; a record 0 shorter than both cannot hold metadata.
        if record0.len() < MOBI_HEADER_OFFSET + 24 {
            return None;
        }
        // Record 0 starts with the `PalmDOC` compression header, then the MOBI
        // header; a record without the MOBI signature is a plain Palm doc.
        let mobi = record0.get(MOBI_HEADER_OFFSET..)?;
        if mobi.get(..4) != Some(b"MOBI") {
            return None;
        }
        let mobi_length = be_u32(mobi, 4)? as usize;
        // The length covers the MOBI header only; a bogus one (a Palm doc with
        // random bytes where the header would be) is rejected here rather than
        // used as a slice bound.
        if !(24..=1024).contains(&mobi_length) || mobi.len() < mobi_length {
            return None;
        }
        Some(Self {
            record0,
            raw: mobi,
            mobi_length,
        })
    }

    fn text_encoding(&self) -> u32 {
        be_u32(self.raw, MOBI_TEXT_ENCODING).unwrap_or(1252)
    }

    fn encoding(&self) -> charset::Encoding {
        match self.text_encoding() {
            65001 => charset::Encoding::Utf8,
            _ => charset::Encoding::Cp1252,
        }
    }

    /// The book title from the MOBI header, in the header's encoding.
    ///
    /// `full_name_offset` is an offset into record 0, not into the header.
    fn title(&self, encoding: charset::Encoding) -> String {
        let Some(offset) = be_u32(self.raw, MOBI_FULL_NAME_OFFSET).map(|v| v as usize) else {
            return String::new();
        };
        let Some(length) = be_u32(self.raw, MOBI_FULL_NAME_LENGTH).map(|v| v as usize) else {
            return String::new();
        };
        let end = offset.checked_add(length).unwrap_or(usize::MAX);
        let Some(bytes) = self.record0.get(offset..end) else {
            return String::new();
        };
        encoding.decode(bytes).trim().to_string()
    }

    /// The first image record, which the EXTH cover index is relative to.
    fn first_image_index(&self) -> u32 {
        be_u32(self.raw, MOBI_FIRST_IMAGE_INDEX).unwrap_or(NO_RECORD)
    }

    /// The record number the EXTH cover index is added to.
    fn image_base(&self) -> u32 {
        self.first_image_index()
    }

    /// The `EXTH` block, when the header flags say there is one.
    ///
    /// The block sits right after the MOBI header, inside record 0.
    fn exth(&self) -> Option<Exth<'a>> {
        let flags = be_u32(self.raw, MOBI_EXTH_FLAGS)?;
        if flags & EXTH_FLAG == 0 {
            return None;
        }
        let start = MOBI_HEADER_OFFSET + self.mobi_length;
        Exth::parse(self.record0.get(start..)?)
    }
}

/// The `EXTH` block: a signature, a length, and `(id, size, data)` records.
struct Exth<'a> {
    raw: &'a [u8],
}

struct ExthField<'a> {
    id: u32,
    data: &'a [u8],
}

impl<'a> Exth<'a> {
    fn parse(raw: &'a [u8]) -> Option<Self> {
        if raw.get(..4) != Some(b"EXTH") {
            return None;
        }
        // The declared length is advisory (it is sometimes short); the record
        // count is what bounds the walk, and every step is checked against the
        // slice we actually have.
        if raw.len() < 12 {
            return None;
        }
        Some(Self { raw })
    }

    fn count(&self) -> usize {
        be_u32(self.raw, 8).unwrap_or(0) as usize
    }

    fn fields(&self) -> ExthFields<'a> {
        ExthFields {
            raw: self.raw,
            position: 12,
            left: self.count(),
        }
    }
}

struct ExthFields<'a> {
    raw: &'a [u8],
    position: usize,
    left: usize,
}

impl<'a> Iterator for ExthFields<'a> {
    type Item = ExthField<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        while self.left > 0 {
            self.left -= 1;
            let header = self.raw.get(self.position..self.position + 8)?;
            let id = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
            let size = u32::from_be_bytes([header[4], header[5], header[6], header[7]]) as usize;
            // A record shorter than its own header would loop forever.
            if size < 8 {
                return None;
            }
            let data_start = self.position + 8;
            let data_end = self.position.checked_add(size)?;
            let data = self.raw.get(data_start..data_end)?;
            self.position = data_end;
            return Some(ExthField { id, data });
        }
        None
    }
}

impl ExthField<'_> {
    fn text(&self, encoding: charset::Encoding) -> String {
        encoding.decode(self.data).trim().to_string()
    }

    fn u32(&self) -> Option<u32> {
        be_u32(self.data, 0)
    }
}

/// MOBI author strings are sometimes `Last, First`, which Amazon writes and
/// Calibre turns back into `First Last`.
fn split_mobi_authors(value: &str) -> Vec<String> {
    let value = value.trim();
    if value.is_empty() {
        return Vec::new();
    }
    // Only the `Last, First` shape is a single name; a value with several
    // names in it is split the usual way.
    let comma = value.split_once(", ");
    if let Some((last, first)) = comma
        && !first.contains(',')
        && !value.contains('&')
        && !value.contains(';')
    {
        let (last, first) = (last.trim(), first.trim());
        if !last.is_empty() && !first.is_empty() {
            return vec![format!("{first} {last}")];
        }
    }
    text::split_authors(value)
}

fn non_empty(value: String) -> Option<String> {
    if value.is_empty() { None } else { Some(value) }
}

fn be_u32(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at + 4)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}
