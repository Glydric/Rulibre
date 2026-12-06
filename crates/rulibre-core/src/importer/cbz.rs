//! CBZ (comic archive) metadata.
//!
//! A CBZ is a ZIP of page images with, when it is well made, a
//! `ComicInfo.xml` at the top: the schema ComicRack introduced and that
//! ComicTagger, Komga and most scanners now read. Its fields are the plain
//! `<Title>`, `<Series>`, `<Number>`, `<Writer>`, `<Publisher>`, `<Summary>`,
//! `<Year>`, `<LanguageISO>` and `<Genre>`.
//!
//! An archive without `ComicInfo.xml` is normal, not broken: a comic is then
//! identified by its file name, which is what Calibre does too (it reads the
//! ZIP comment, which almost no file has).
//!
//! The first page becomes the cover when the archive carries no cover of its
//! own — a comic without a cover image looks empty in every library view.

use std::path::Path;

use roxmltree::Document;

use super::{bookfile::BookMetadata, text};

/// Page images we are willing to use as a cover, in the order they are tried.
const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp"];

/// Reads a CBZ. Without `ComicInfo.xml` the title comes from the file name,
/// but the first page is still the cover.
pub fn read(path: &Path) -> Option<BookMetadata> {
    let zip = super::bookfile::Zip::open(path).ok()?;
    let info_name = zip
        .names()
        .find(|name| {
            name.rsplit('/')
                .next()
                .is_some_and(|file| file.eq_ignore_ascii_case("ComicInfo.xml"))
        })
        .map(str::to_string);

    let mut meta = info_name
        .as_deref()
        .and_then(|name| zip.read(name))
        .and_then(|bytes| parse(&String::from_utf8_lossy(&bytes)))
        .unwrap_or_default();

    // Pages in reading order; the first one that really is an image is the
    // cover, so a macOS resource fork or a broken page never leaves it empty.
    let mut pages: Vec<&str> = zip
        .names()
        .filter(|name| super::bookfile::is_real_entry(name))
        .filter(|name| {
            let lower = name.to_ascii_lowercase();
            IMAGE_EXTENSIONS
                .iter()
                .any(|ext| lower.ends_with(&format!(".{ext}")))
        })
        .collect();
    pages.sort_by_key(|name| page_number(name));
    meta.cover = pages
        .into_iter()
        .filter_map(|name| zip.read(name))
        .find(|bytes| super::bookfile::is_image(bytes));

    // Whatever was found is kept, even without a title (no `ComicInfo.xml` is
    // the usual case): the caller takes the title from the file name and
    // calls the author Unknown, as for any format we cannot read.
    Some(meta)
}

/// Parses a `ComicInfo.xml` document.
pub fn parse(xml: &str) -> Option<BookMetadata> {
    let doc = Document::parse(xml).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "ComicInfo" {
        return None;
    }

    let field = |name: &str| {
        root.children()
            .find(|node| node.is_element() && node.tag_name().name() == name)
            .and_then(|node| node.text())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };

    let mut meta = BookMetadata {
        title: field("Title").unwrap_or_default(),
        ..BookMetadata::default()
    };

    // `Writer` is the author a reader means; an artist-only credit still names
    // somebody, so it is the fallback.
    let authors = field("Writer")
        .or_else(|| field("Penciller"))
        .or_else(|| field("Artist"));
    if let Some(authors) = authors {
        meta.authors = text::split_authors(&authors);
    }
    meta.publisher = field("Publisher");
    meta.description = field("Summary");
    meta.language = field("LanguageISO").and_then(|lang| text::canonical_language(&lang));
    meta.series = field("Series");
    meta.series_index = field("Number")
        .and_then(|number| text::parse_index(&number))
        .or_else(|| field("Volume").and_then(|volume| text::parse_index(&volume)));
    for genre in field("Genre").unwrap_or_default().split(',') {
        let genre = genre.trim();
        if !genre.is_empty() {
            meta.tags.push(genre.to_string());
        }
    }
    if let Some(year) = field("Year").and_then(|year| year_date(&year)) {
        meta.pubdate = Some(year);
    }

    Some(meta)
}

/// The page number a file name starts with, so `001.jpg` beats `010.jpg` when
/// the first page is picked. Names without a number sort last.
fn page_number(name: &str) -> (u8, u64, String) {
    let file = name.rsplit('/').next().unwrap_or(name);
    let stem = file.split('.').next().unwrap_or(file);
    let digits: String = stem.chars().take_while(char::is_ascii_digit).collect();
    match digits.parse::<u64>() {
        Ok(number) => (0, number, file.to_string()),
        Err(_) => (1, 0, file.to_string()),
    }
}

/// `2019` → `2019-06-02`, the middle of the year Calibre uses when only a year
/// is known.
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
    if !(102..=9999).contains(&year) {
        return None;
    }
    Some(format!("{year}-06-02"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comic_info_fields_are_read() {
        let meta = parse(
            r#"<?xml version="1.0" encoding="utf-8"?>
<ComicInfo>
  <Title>The Long Halloween</Title>
  <Series>Batman</Series>
  <Number>13</Number>
  <Writer>Jeph Loeb</Writer>
  <Publisher>DC Comics</Publisher>
  <Summary>A murder mystery.</Summary>
  <Year>1996</Year>
  <LanguageISO>en</LanguageISO>
  <Genre>Crime, Superhero</Genre>
</ComicInfo>"#,
        )
        .expect("ComicInfo");
        assert_eq!(meta.title, "The Long Halloween");
        assert_eq!(meta.authors, vec!["Jeph Loeb"]);
        assert_eq!(meta.publisher.as_deref(), Some("DC Comics"));
        assert_eq!(meta.description.as_deref(), Some("A murder mystery."));
        assert_eq!(meta.series.as_deref(), Some("Batman"));
        assert_eq!(meta.series_index, Some(13.0));
        assert_eq!(meta.tags, vec!["Crime", "Superhero"]);
        assert_eq!(meta.language.as_deref(), Some("eng"));
        assert_eq!(meta.pubdate.as_deref(), Some("1996-06-02"));
    }

    #[test]
    fn a_half_number_parses_like_every_other_index() {
        let meta = parse(
            r#"<ComicInfo><Title>X</Title><Series>S</Series><Number>2.5</Number></ComicInfo>"#,
        )
        .unwrap();
        assert_eq!(meta.series_index, Some(2.5));
    }

    #[test]
    fn a_document_that_is_not_comic_info_is_ignored() {
        assert!(parse(r#"<Other><Title>X</Title></Other>"#).is_none());
        assert!(parse("not xml").is_none());
    }

    #[test]
    fn the_first_numbered_page_is_the_cover() {
        let mut names = vec!["010.jpg", "002.png", "cover.jpg"];
        names.sort_by_key(|name| page_number(name));
        assert_eq!(names, vec!["002.png", "010.jpg", "cover.jpg"]);
    }
}
