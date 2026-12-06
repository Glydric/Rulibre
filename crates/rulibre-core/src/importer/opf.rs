//! Writes a book's `metadata.opf`, the backup copy of its metadata that
//! Calibre keeps next to the book files and that Rulibre's own scanner reads.
//!
//! The layout follows the OPF 2.0 metadata block Calibre writes (so both
//! readers understand it), produced from our own values. Calibre regenerates
//! this file whenever it saves metadata, so being close to its shape is enough;
//! being *valid* is what matters.

use std::fmt::Write as _;

use super::{bookfile::BookMetadata, text};

/// Everything the OPF needs, resolved to database-level values.
pub struct OpfBook<'a> {
    pub id: i64,
    pub title: &'a str,
    pub title_sort: &'a str,
    pub authors: &'a [String],
    pub author_sort: &'a str,
    pub uuid: &'a str,
    pub timestamp: &'a str,
    pub meta: &'a BookMetadata,
    pub language: Option<&'a str>,
}

/// Renders the `metadata.opf` contents for one book.
pub fn render(book: &OpfBook<'_>) -> String {
    let mut out = String::with_capacity(1024);
    out.push_str("<?xml version='1.0' encoding='utf-8'?>\n");
    out.push_str(
        "<package xmlns=\"http://www.idpf.org/2007/opf\" unique-identifier=\"uuid_id\" version=\"2.0\">\n",
    );
    out.push_str(
        "    <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:opf=\"http://www.idpf.org/2007/opf\">\n",
    );

    let _ = writeln!(
        out,
        "        <dc:identifier opf:scheme=\"calibre\" id=\"calibre_id\">{}</dc:identifier>",
        book.id
    );
    let _ = writeln!(
        out,
        "        <dc:identifier opf:scheme=\"uuid\" id=\"uuid_id\">{}</dc:identifier>",
        escape(book.uuid)
    );
    let _ = writeln!(out, "        <dc:title>{}</dc:title>", escape(book.title));
    for (author, sort) in book.authors.iter().zip(sorts(book)) {
        let _ = writeln!(
            out,
            "        <dc:creator opf:file-as=\"{}\" opf:role=\"aut\">{}</dc:creator>",
            escape(&sort),
            escape(author)
        );
    }
    let _ = writeln!(
        out,
        "        <dc:contributor opf:file-as=\"rulibre\" opf:role=\"bkp\">rulibre</dc:contributor>"
    );
    if let Some(pubdate) = &book.meta.pubdate {
        let _ = writeln!(out, "        <dc:date>{}</dc:date>", escape(pubdate));
    }
    if let Some(description) = &book.meta.description {
        let _ = writeln!(
            out,
            "        <dc:description>{}</dc:description>",
            escape(description)
        );
    }
    if let Some(publisher) = &book.meta.publisher {
        let _ = writeln!(
            out,
            "        <dc:publisher>{}</dc:publisher>",
            escape(publisher)
        );
    }
    for (kind, value) in &book.meta.identifiers {
        if kind == "uuid" {
            continue;
        }
        if kind.eq_ignore_ascii_case("isbn") {
            let _ = writeln!(
                out,
                "        <dc:identifier opf:scheme=\"ISBN\">{}</dc:identifier>",
                escape(value)
            );
        } else {
            let _ = writeln!(
                out,
                "        <dc:identifier opf:scheme=\"{}\">{}</dc:identifier>",
                escape(&kind.to_uppercase()),
                escape(value)
            );
        }
    }
    if let Some(language) = book.language {
        let _ = writeln!(
            out,
            "        <dc:language>{}</dc:language>",
            escape(language)
        );
    }
    for tag in &book.meta.tags {
        let _ = writeln!(out, "        <dc:subject>{}</dc:subject>", escape(tag));
    }
    if let Some(series) = &book.meta.series {
        let _ = writeln!(
            out,
            "        <meta name=\"calibre:series\" content=\"{}\"/>",
            escape(series)
        );
        let index = book.meta.series_index.unwrap_or(1.0);
        let _ = writeln!(
            out,
            "        <meta name=\"calibre:series_index\" content=\"{}\"/>",
            format_index(index)
        );
    }
    let _ = writeln!(
        out,
        "        <meta name=\"calibre:timestamp\" content=\"{}\"/>",
        escape(book.timestamp)
    );
    let _ = writeln!(
        out,
        "        <meta name=\"calibre:title_sort\" content=\"{}\"/>",
        escape(book.title_sort)
    );
    if book.author_sort.is_empty() {
        // Nothing to write; Calibre omits the key for a single-word author.
    }

    out.push_str("    </metadata>\n");
    if book.meta.cover.is_some() {
        out.push_str("    <guide>\n");
        out.push_str("        <reference type=\"cover\" title=\"Cover\" href=\"cover.jpg\"/>\n");
        out.push_str("    </guide>\n");
    }
    out.push_str("</package>\n");
    out
}

/// Per-author sort strings, split from the joined `books.author_sort`.
fn sorts<'a>(book: &OpfBook<'a>) -> Vec<String> {
    let parts: Vec<&str> = book.author_sort.split(" & ").collect();
    if parts.len() == book.authors.len() {
        parts.into_iter().map(str::to_string).collect()
    } else {
        book.authors
            .iter()
            .map(|author| text::author_sort(author))
            .collect()
    }
}

/// `2.0` → `2`, `2.5` → `2.5`, matching how Calibre renders series indices.
fn format_index(index: f64) -> String {
    if (index.fract()).abs() < f64::EPSILON {
        format!("{}", index as i64)
    } else {
        format!("{index}")
    }
}

/// Escapes text for an XML attribute or text node.
fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> BookMetadata {
        BookMetadata {
            title: "The Hobbit".into(),
            authors: vec!["J.R.R. Tolkien".into()],
            language: Some("eng".into()),
            publisher: Some("Allen & Unwin".into()),
            pubdate: Some("1937-09-21".into()),
            series: Some("Middle-earth".into()),
            series_index: Some(2.0),
            tags: vec!["Fantasy".into()],
            description: Some("A hobbit goes there.".into()),
            identifiers: vec![("isbn".into(), "9780261102217".into())],
            cover: None,
        }
    }

    #[test]
    fn the_opf_carries_every_field_the_scanner_reads() {
        let authors = vec!["J.R.R. Tolkien".to_string()];
        let book = OpfBook {
            id: 7,
            title: "The Hobbit",
            title_sort: "Hobbit, The",
            authors: &authors,
            author_sort: "Tolkien, J.R.R.",
            uuid: "b38f0e5c-f076-4bb9-8260-79ebda0ae4ee",
            timestamp: "2026-12-06T17:03:38+00:00",
            meta: &meta(),
            language: Some("eng"),
        };
        let opf = render(&book);

        // The values `metadata::parse_opf` looks for.
        assert!(opf.contains("<dc:title>The Hobbit</dc:title>"), "{opf}");
        assert!(opf.contains("opf:role=\"aut\">J.R.R. Tolkien</dc:creator>"));
        assert!(opf.contains("<dc:language>eng</dc:language>"));
        assert!(opf.contains("<dc:publisher>Allen &amp; Unwin</dc:publisher>"));
        assert!(opf.contains("opf:scheme=\"ISBN\">9780261102217"));
        assert!(opf.contains("<dc:subject>Fantasy</dc:subject>"));
        assert!(opf.contains("name=\"calibre:series\" content=\"Middle-earth\""));
        assert!(opf.contains("name=\"calibre:series_index\" content=\"2\""));
        assert!(!opf.contains("<guide>"), "no cover, no guide");
    }

    #[test]
    fn a_cover_adds_the_guide_reference() {
        let mut meta = meta();
        meta.cover = Some(vec![0xFF, 0xD8, 0xFF, 0xD9]);
        let authors = vec!["J.R.R. Tolkien".to_string()];
        let book = OpfBook {
            id: 1,
            title: "T",
            title_sort: "T",
            authors: &authors,
            author_sort: "Tolkien, J.R.R.",
            uuid: "u",
            timestamp: "ts",
            meta: &meta,
            language: None,
        };
        let opf = render(&book);
        assert!(opf.contains("href=\"cover.jpg\""));
    }

    #[test]
    fn text_is_escaped() {
        assert_eq!(escape("A & B <c>"), "A &amp; B &lt;c&gt;");
    }

    #[test]
    fn series_indices_render_like_calibre() {
        assert_eq!(format_index(2.0), "2");
        assert_eq!(format_index(2.5), "2.5");
        assert_eq!(format_index(1.0), "1");
    }

    #[test]
    fn the_result_is_well_formed_xml() {
        let authors = vec!["A".to_string()];
        let book = OpfBook {
            id: 1,
            title: "T & T",
            title_sort: "T & T",
            authors: &authors,
            author_sort: "A",
            uuid: "u",
            timestamp: "ts",
            meta: &meta(),
            language: Some("eng"),
        };
        let opf = render(&book);
        let doc = roxmltree::Document::parse(&opf).expect("valid XML");
        assert!(doc.descendants().any(|n| n.has_tag_name("metadata")));
    }
}
