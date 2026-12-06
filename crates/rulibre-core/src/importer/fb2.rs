//! FB2 metadata, including the `.fb2.zip` wrapper.
//!
//! An FB2 file is XML in the FictionBook namespace (2.0 or 2.1) with a
//! `description` block at the top: `title-info` holds what the book is, and
//! `publish-info` what the printed edition was. Covers are not files in the
//! archive — they are `<binary>` elements with base64 text — so the cover comes
//! out of the same document.
//!
//! Encoding is the usual trap: a Russian FB2 is almost always
//! `windows-1251`, declared in the XML declaration. The declaration is ASCII in
//! every encoding, so it is read first and the document decoded with the table
//! it names (see [`super::charset`]).
//!
//! Field rules follow Calibre's behaviour: the author is `First Middle Last`,
//! a nickname is the fallback, `sequence/@number` becomes the series index (so
//! `2.5` is a half-book), and the year of publication is the `publish-info`
//! one — an FB2 carries no day or month.

use std::path::Path;

use roxmltree::{Document, Node};

use super::{bookfile::BookMetadata, charset, text};

/// Namespaces an FB2 document may declare; a file without one is still read.
const FB2_NAMESPACES: &[&str] = &[
    "http://www.gribuser.ru/xml/fictionbook/2.0",
    "http://www.gribuser.ru/xml/fictionbook/2.1",
];

const XLINK_NS: &str = "http://www.w3.org/1999/xlink";

/// Reads an FB2 file, or an `.fb2.zip` holding one.
pub fn read(path: &Path) -> Option<BookMetadata> {
    let raw = std::fs::read(path).ok()?;
    // `.fb2.zip` (and the rare `.fbz`) is an archive, not a document.
    let raw = if raw.starts_with(b"PK\x03\x04") {
        unzip_fb2(path, &raw)?
    } else {
        raw
    };
    let xml = charset::xml_encoding(&raw).decode(&raw);
    parse(&xml)
}

/// The first `.fb2` member of a ZIP, which is the book inside `.fb2.zip`.
fn unzip_fb2(path: &Path, data: &[u8]) -> Option<Vec<u8>> {
    let zip = super::bookfile::Zip::from_bytes(data.to_vec()).ok()?;
    let name = zip
        .names()
        .find(|name| name.to_ascii_lowercase().ends_with(".fb2"))
        .map(str::to_string)
        .or_else(|| zip.names().next().map(str::to_string))
        .or_else(|| {
            // A `.fb2.zip` whose member has no extension still names the file.
            path.file_stem()
                .map(|stem| stem.to_string_lossy().to_string())
        })?;
    zip.read(&name)
}

/// Parses a decoded FB2 document.
pub fn parse(xml: &str) -> Option<BookMetadata> {
    let doc = Document::parse(xml).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "FictionBook" {
        return None;
    }
    let title_info = child(root, "description").and_then(|d| child(d, "title-info"));
    let publish_info = child(root, "description").and_then(|d| child(d, "publish-info"));

    let mut meta = BookMetadata::default();

    if let Some(info) = title_info {
        meta.title = child(info, "book-title")
            .and_then(text_of)
            .unwrap_or_default();
        meta.authors = authors(info);
        meta.language = child(info, "lang")
            .and_then(text_of)
            .and_then(|lang| text::canonical_language(&lang));
        if let Some(annotation) = child(info, "annotation") {
            let description = annotation_text(annotation);
            if !description.is_empty() {
                meta.description = Some(description);
            }
        }
        for genre in children(info, "genre").filter_map(text_of) {
            if !genre.is_empty() && !meta.tags.contains(&genre) {
                meta.tags.push(genre);
            }
        }
        for keyword in children(info, "keywords") {
            for keyword in text_of(keyword).unwrap_or_default().split(',') {
                let keyword = keyword.trim();
                if !keyword.is_empty() && !meta.tags.iter().any(|t| t == keyword) {
                    meta.tags.push(keyword.to_string());
                }
            }
        }
        // `<date value="2004-01-01">2004</date>`: the attribute wins, the text
        // is often just the year.
        if let Some(date) = child(info, "date") {
            meta.pubdate = date
                .attribute("value")
                .and_then(text::iso_date)
                .or_else(|| text_of(date).and_then(|text| text::iso_date(&text)));
        }
        if let Some((series, index)) = sequence(info) {
            meta.series = Some(series);
            meta.series_index = index;
        }
        meta.cover = cover(&doc, info);
    }

    if let Some(info) = publish_info {
        if let Some(publisher) = child(info, "publisher").and_then(text_of) {
            meta.publisher = Some(publisher);
        }
        if let Some(year) = child(info, "year")
            .and_then(text_of)
            .and_then(|y| year_date(&y))
        {
            // The publication year is the better date when both exist: an FB2
            // title-info date is often the writing date.
            meta.pubdate = Some(year);
        }
        if let Some(isbn) = child(info, "isbn").and_then(text_of) {
            // Some files put several ISBNs in one field; the first is the book.
            let isbn = isbn.split(',').next().unwrap_or_default();
            let isbn = text::clean_isbn(isbn);
            if !isbn.is_empty() {
                meta.identifiers.push(("isbn".to_string(), isbn));
            }
        }
        // The publish sequence is a fallback only: the title one describes the
        // book, this one the print run.
        if meta.series.is_none()
            && let Some((series, index)) = sequence(info)
        {
            meta.series = Some(series);
            meta.series_index = index;
        }
    }

    if meta.title.trim().is_empty() {
        return None;
    }
    Some(meta)
}

/// Every `<author>` of a `title-info`, as `First Middle Last` or a nickname.
fn authors(title_info: Node<'_, '_>) -> Vec<String> {
    children(title_info, "author")
        .filter_map(|author| {
            let mut parts: Vec<String> = ["first-name", "middle-name", "last-name"]
                .iter()
                .filter_map(|tag| child(author, tag).and_then(text_of))
                .collect();
            parts.retain(|part| !part.trim().is_empty());
            if parts.is_empty() {
                // A nickname is what a samizdat edition often has instead.
                return child(author, "nickname").and_then(text_of);
            }
            Some(parts.join(" "))
        })
        .filter(|author| !author.is_empty())
        .collect()
}

/// `<sequence name="…" number="2.5"/>` → `("…", Some(2.5))`.
fn sequence(parent: Node<'_, '_>) -> Option<(String, Option<f64>)> {
    let sequence = children(parent, "sequence").next()?;
    let name = sequence.attribute("name")?.trim();
    if name.is_empty() {
        return None;
    }
    let index = sequence.attribute("number").and_then(text::parse_index);
    Some((name.to_string(), index))
}

/// The cover image: `<coverpage><image xlink:href="#id"/></coverpage>` points at
/// `<binary id="id" content-type="image/jpeg">base64</binary>`.
fn cover(doc: &Document<'_>, title_info: Node<'_, '_>) -> Option<Vec<u8>> {
    let image = child(title_info, "coverpage").and_then(|page| child(page, "image"))?;
    let href = image
        .attribute((XLINK_NS, "href"))
        .or_else(|| image.attribute("href"))?;
    let id = href.trim_start_matches('#');
    if id.is_empty() {
        return None;
    }
    let binary = doc
        .descendants()
        .find(|node| node.has_tag_name("binary") && node.attribute("id") == Some(id))?;
    // Only raster images can become a `cover.jpg`; an SVG cover is left out.
    let content_type = binary.attribute("content-type").unwrap_or("image/jpeg");
    if !content_type.starts_with("image/") || content_type.contains("svg") {
        return None;
    }
    let data = base64_decode(binary.text().unwrap_or_default())?;
    super::bookfile::is_image(&data).then_some(data)
}

/// The annotation as plain text: FB2 wraps it in `<p>` and allows `<emphasis>`
/// and friends, which a description should not keep.
fn annotation_text(annotation: Node<'_, '_>) -> String {
    let mut out = String::new();
    collect_text(annotation, &mut out);
    collapse(&out)
}

fn collect_text(node: Node<'_, '_>, out: &mut String) {
    for child in node.children() {
        if child.is_text() {
            out.push_str(child.text().unwrap_or_default());
        } else if child.is_element() {
            // `<p>` boundaries are paragraph breaks, `<empty-line/>` a blank one.
            if child.has_tag_name("p") && !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            if child.has_tag_name("empty-line") {
                out.push('\n');
                continue;
            }
            collect_text(child, out);
        }
    }
}

/// Trims every line and joins them with single newlines.
fn collapse(value: &str) -> String {
    value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// `<year>2004</year>` → `2004-06-02`, the day Calibre uses when only a year is
/// known (the middle of the year, so sorting stays stable).
fn year_date(value: &str) -> Option<String> {
    let digits: String = value
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    if digits.len() != 4 {
        return None;
    }
    let year: u32 = digits.parse().ok()?;
    // Calibre ignores years below 102: they are two-digit years or a date it
    // treats as "undefined".
    if !(102..=9999).contains(&year) {
        return None;
    }
    Some(format!("{year}-06-02"))
}

/// A base64 decoder for the `<binary>` payload.
///
/// Whitespace and line breaks are ignored, as the format allows them inside
/// the element; anything that is not a base64 character ends the payload.
fn base64_decode(value: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(value.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits = 0u32;
    for byte in value.bytes() {
        let digit = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(digit);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

/// A direct child with this local name, in any namespace.
fn child<'a, 'input>(parent: Node<'a, 'input>, name: &'a str) -> Option<Node<'a, 'input>> {
    children(parent, name).next()
}

fn children<'a, 'input>(
    parent: Node<'a, 'input>,
    name: &'a str,
) -> impl Iterator<Item = Node<'a, 'input>> + 'a {
    parent
        .children()
        .filter(move |node| node.is_element() && node.tag_name().name() == name)
}

/// The trimmed text of an element, with its markup flattened.
fn text_of(node: Node<'_, '_>) -> Option<String> {
    let mut out = String::new();
    collect_text(node, &mut out);
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if out.is_empty() { None } else { Some(out) }
}

/// True when the root element declares one of the FictionBook namespaces.
///
/// A file without a namespace is still read: plenty of FB2s in the wild have
/// lost it, and the element names are unambiguous either way.
pub fn is_fb2_namespace(namespace: Option<&str>) -> bool {
    match namespace {
        None => true,
        Some(ns) => FB2_NAMESPACES.contains(&ns),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_ignores_whitespace_and_stops_at_padding() {
        assert_eq!(base64_decode("aGVsbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(base64_decode("aGVs\nbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(base64_decode("  "), None);
        assert_eq!(base64_decode("!!!!"), None);
    }

    #[test]
    fn a_year_becomes_the_middle_of_the_year() {
        assert_eq!(year_date("2004"), Some("2004-06-02".into()));
        assert_eq!(year_date(" 2004 "), Some("2004-06-02".into()));
        assert_eq!(year_date("99"), None);
        assert_eq!(year_date("nonsense"), None);
    }

    #[test]
    fn an_annotation_keeps_its_paragraphs_but_not_its_tags() {
        let doc = Document::parse(
            r#"<annotation><p>First <emphasis>line</emphasis>.</p><empty-line/><p>Second.</p></annotation>"#,
        )
        .unwrap();
        assert_eq!(annotation_text(doc.root_element()), "First line.\nSecond.");
    }

    #[test]
    fn namespaces_are_recognised_but_not_required() {
        assert!(is_fb2_namespace(None));
        assert!(is_fb2_namespace(Some(FB2_NAMESPACES[0])));
        assert!(!is_fb2_namespace(Some("urn:other")));
    }
}
