//! Importing books into a Calibre library, end to end.
//!
//! These tests use real files (a written-out EPUB, a written-out PDF) and a
//! real `metadata.db`, then read the result back the way the rest of Rulibre
//! does — through `scanner` and `metadata::parse_opf` — so a passing test means
//! the apps see the book, not just that rows exist.

use std::fs;
use std::path::{Path, PathBuf};

use rulibre_core::{
    importer::{self, ImportKind, Library},
    metadata, scanner,
};

mod fixture;

use fixture::{Epub, temp_dir, write_epub, write_pdf};

/// A library created by Rulibre itself.
fn new_library(name: &str) -> (PathBuf, Library) {
    let dir = temp_dir(name);
    let path = dir.join("library");
    let library = Library::create(&path).expect("create library");
    (dir, library)
}

fn hobbit_epub(path: &Path) {
    write_epub(
        path,
        Epub {
            title: "The Hobbit",
            authors: &["J.R.R. Tolkien"],
            language: Some("en"),
            isbn: Some("9780261102217"),
            series: Some(("Middle-earth", 1.0)),
            tags: &["Fantasy"],
            description: Some("A hobbit goes there and back again."),
            publisher: Some("Allen & Unwin"),
            date: Some("1937-09-21"),
            with_cover: true,
        },
    );
}

#[test]
fn an_imported_epub_lands_in_calibres_layout() {
    let (dir, mut library) = new_library("layout");
    let source = dir.join("The Hobbit.epub");
    hobbit_epub(&source);

    let imported = library.import(&source).expect("import");
    assert_eq!(imported.kind, ImportKind::Added);
    assert_eq!(imported.title, "The Hobbit");
    assert_eq!(imported.id, 1);

    // `{author}/{title} ({id})/` with the book, its cover and its OPF.
    let book_dir = library.path().join("J.R.R. Tolkien").join("The Hobbit (1)");
    assert!(book_dir.is_dir(), "{}", book_dir.display());
    let files: Vec<String> = fs::read_dir(&book_dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert!(
        files.contains(&"The Hobbit - J.R.R. Tolkien.epub".to_string()),
        "{files:?}"
    );
    assert!(files.contains(&"cover.jpg".to_string()), "{files:?}");
    assert!(files.contains(&"metadata.opf".to_string()), "{files:?}");

    // The scanner — the only reader the apps use — sees exactly one book.
    let books = scanner::scan_library(library.path());
    assert_eq!(books.len(), 1, "{books:?}");
    assert_eq!(books[0].title, "The Hobbit");
    assert_eq!(books[0].author, "J.R.R. Tolkien");
    assert_eq!(books[0].formats, "EPUB");

    // And the OPF carries what the detail panel shows.
    let meta = metadata::parse_opf(&book_dir).expect("metadata.opf");
    assert_eq!(meta.title, "The Hobbit");
    assert_eq!(meta.authors, vec!["J.R.R. Tolkien"]);
    assert_eq!(meta.publisher, "Allen & Unwin");
    assert_eq!(meta.language, "eng");
    assert_eq!(meta.series, "Middle-earth");
    assert_eq!(meta.series_index, "1");
    assert_eq!(meta.date, "1937-09-21");
    assert_eq!(meta.subjects, vec!["Fantasy"]);
    assert_eq!(
        meta.identifiers,
        vec![("ISBN".to_string(), "9780261102217".to_string())]
    );

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_database_row_matches_calibres_conventions() {
    let (dir, mut library) = new_library("rows");
    let source = dir.join("The Hobbit.epub");
    hobbit_epub(&source);
    library.import(&source).expect("import");

    let conn = rusqlite::Connection::open(library.path().join("metadata.db")).unwrap();
    let (title, sort, author_sort, path, uuid, has_cover): (
        String,
        String,
        String,
        String,
        String,
        i64,
    ) = conn
        .query_row(
            "SELECT title, sort, author_sort, path, uuid, has_cover FROM books WHERE id = 1",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(title, "The Hobbit");
    assert_eq!(sort, "Hobbit, The");
    assert_eq!(author_sort, "Tolkien, J.R.R.");
    assert_eq!(path, "J.R.R. Tolkien/The Hobbit (1)");
    // The EPUB's own UUID is kept, not the one the trigger generated.
    assert_eq!(uuid, "11111111-2222-3333-4444-555555555555");
    assert_eq!(has_cover, 1);

    // `data.name` has no extension, like Calibre writes it.
    let (format, name, size): (String, String, i64) = conn
        .query_row(
            "SELECT format, name, uncompressed_size FROM data",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(format, "EPUB");
    assert_eq!(name, "The Hobbit - J.R.R. Tolkien");
    assert!(size > 0);

    // Every category has its row and its link row.
    let author: String = conn
        .query_row("SELECT name FROM authors", [], |r| r.get(0))
        .unwrap();
    assert_eq!(author, "J.R.R. Tolkien");
    let author_sort: String = conn
        .query_row("SELECT sort FROM authors", [], |r| r.get(0))
        .unwrap();
    assert_eq!(author_sort, "Tolkien, J.R.R.");
    for (table, value) in [
        ("series", "Middle-earth"),
        ("tags", "Fantasy"),
        ("publishers", "Allen & Unwin"),
        ("languages", "eng"),
    ] {
        let found: String = conn
            .query_row(&format!("SELECT name FROM {table}"), [], |r| r.get(0))
            .or_else(|_| {
                conn.query_row(&format!("SELECT lang_code FROM {table}"), [], |r| r.get(0))
            })
            .unwrap_or_else(|e| panic!("{table}: {e}"));
        assert_eq!(found, value, "{table}");
    }
    let comment: String = conn
        .query_row("SELECT text FROM comments", [], |r| r.get(0))
        .unwrap();
    assert_eq!(comment, "A hobbit goes there and back again.");
    let isbn: String = conn
        .query_row("SELECT val FROM identifiers WHERE type = 'isbn'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(isbn, "9780261102217");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_second_import_of_the_same_book_is_a_duplicate() {
    let (dir, mut library) = new_library("duplicate");
    let source = dir.join("The Hobbit.epub");
    hobbit_epub(&source);

    let first = library.import(&source).expect("first import");
    assert_eq!(first.kind, ImportKind::Added);

    let again = library.import(&source).expect("second import");
    assert_eq!(again.kind, ImportKind::Duplicate);
    assert_eq!(again.id, first.id);
    assert_eq!(again.message(), "\"The Hobbit\" is already in the library");

    // No second copy on disk, no second row.
    assert_eq!(scanner::scan_library(library.path()).len(), 1);
    let conn = rusqlite::Connection::open(library.path().join("metadata.db")).unwrap();
    let books: i64 = conn
        .query_row("SELECT COUNT(*) FROM books", [], |r| r.get(0))
        .unwrap();
    let formats: i64 = conn
        .query_row("SELECT COUNT(*) FROM data", [], |r| r.get(0))
        .unwrap();
    assert_eq!((books, formats), (1, 1));

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_different_format_of_a_known_book_joins_its_record() {
    let (dir, mut library) = new_library("automerge");
    let epub = dir.join("The Hobbit.epub");
    hobbit_epub(&epub);
    library.import(&epub).expect("import epub");

    let pdf = dir.join("The Hobbit.pdf");
    write_pdf(&pdf, "The Hobbit", "J.R.R. Tolkien");
    let merged = library.import(&pdf).expect("import pdf");

    assert_eq!(merged.kind, ImportKind::Merged);
    assert_eq!(merged.id, 1, "the same book record");
    assert_eq!(
        scanner::scan_library(library.path())[0].formats,
        "EPUB, PDF"
    );

    // A third file of a format already present changes nothing.
    let again = library.import(&pdf).expect("second pdf");
    assert_eq!(again.kind, ImportKind::Duplicate);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn books_by_different_authors_stay_separate() {
    let (dir, mut library) = new_library("different-authors");
    let first = dir.join("Book.epub");
    write_epub(
        &first,
        Epub {
            title: "Collected Poems",
            authors: &["Author One"],
            ..Epub::default()
        },
    );
    let second = dir.join("Book2.epub");
    write_epub(
        &second,
        Epub {
            title: "Collected Poems",
            authors: &["Author Two"],
            ..Epub::default()
        },
    );

    assert_eq!(library.import(&first).unwrap().kind, ImportKind::Added);
    assert_eq!(library.import(&second).unwrap().kind, ImportKind::Added);
    assert_eq!(scanner::scan_library(library.path()).len(), 2);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_pdf_is_imported_with_its_info_dictionary() {
    let (dir, mut library) = new_library("pdf");
    let source = dir.join("Report.pdf");
    write_pdf(&source, "Quarterly Report", "Jane Doe");

    let imported = library.import(&source).expect("import pdf");
    assert_eq!(imported.kind, ImportKind::Added);
    assert_eq!(imported.title, "Quarterly Report");

    let books = scanner::scan_library(library.path());
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].author, "Jane Doe");
    assert_eq!(books[0].formats, "PDF");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_mobi_is_imported_with_its_exth_metadata() {
    let (dir, mut library) = new_library("mobi");
    let source = dir.join("Some Download.mobi");
    fixture::write_mobi(
        &source,
        fixture::Mobi {
            title: "The Hobbit",
            authors: &["J.R.R. Tolkien"],
            publisher: Some("Allen & Unwin"),
            isbn: Some("9780261102217"),
            subjects: &["Fantasy"],
            language: Some("en"),
            with_cover: true,
            ..fixture::Mobi::default()
        },
    );

    let imported = library.import(&source).expect("import mobi");
    assert_eq!(imported.kind, ImportKind::Added);
    assert_eq!(imported.title, "The Hobbit");

    let books = scanner::scan_library(library.path());
    assert_eq!(books.len(), 1, "{books:?}");
    assert_eq!(books[0].title, "The Hobbit");
    assert_eq!(books[0].author, "J.R.R. Tolkien");
    assert_eq!(books[0].formats, "MOBI");

    // The cover record became `cover.jpg`, as for an EPUB.
    let book_dir = library.path().join("J.R.R. Tolkien").join("The Hobbit (1)");
    assert!(book_dir.join("cover.jpg").is_file(), "{book_dir:?}");
    let opf = metadata::parse_opf(&book_dir).expect("metadata.opf");
    assert_eq!(opf.publisher, "Allen & Unwin");
    assert_eq!(opf.subjects, vec!["Fantasy"]);
    assert_eq!(opf.language, "eng");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_fb2_in_windows_1251_is_imported_with_its_metadata() {
    let (dir, mut library) = new_library("fb2");
    let source = dir.join("download.fb2");
    let authors = [fixture::Fb2Author {
        first: Some("Лев"),
        last: Some("Толстой"),
        ..fixture::Fb2Author::default()
    }];
    fixture::write_fb2(
        &source,
        fixture::Fb2 {
            title: "Война и мир",
            authors: &authors,
            genres: &["classic"],
            lang: Some("ru"),
            sequence: Some(("Война и мир", "1")),
            publisher: Some("АСТ"),
            year: Some("1869"),
            ..fixture::Fb2::default()
        },
        "windows-1251",
    );

    let imported = library.import(&source).expect("import fb2");
    assert_eq!(imported.title, "Война и мир");

    let books = scanner::scan_library(library.path());
    assert_eq!(books.len(), 1, "{books:?}");
    assert_eq!(books[0].author, "Лев Толстой");
    assert_eq!(books[0].formats, "FB2");

    let book_dir = library.path().join("Лев Толстой").join("Война и мир (1)");
    let opf = metadata::parse_opf(&book_dir).expect("metadata.opf");
    assert_eq!(opf.publisher, "АСТ");
    assert_eq!(opf.language, "rus");
    assert_eq!(opf.date, "1869-06-02");
    assert_eq!(opf.series, "Война и мир");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_fb2_zip_is_imported() {
    let (dir, mut library) = new_library("fb2zip");
    let source = dir.join("book.fb2.zip");
    let xml = fixture::fb2_xml(
        &fixture::Fb2 {
            title: "Zipped Book",
            ..fixture::Fb2::default()
        },
        "utf-8",
    );
    fs::write(
        &source,
        fixture::zip_deflated(&[("book.fb2", xml.as_bytes())]),
    )
    .unwrap();

    let imported = library.import(&source).expect("import fb2.zip");
    assert_eq!(imported.title, "Zipped Book");
    // The name reported to the user is the file they dropped, not the
    // temporary file the FB2 was unpacked to.
    assert_eq!(imported.name, "book");

    // The FB2 inside the archive is what lands in the library, not the ZIP:
    // a reader cannot open a ZIP, and this is what Calibre stores too.
    let books = scanner::scan_library(library.path());
    assert_eq!(books.len(), 1, "{books:?}");
    assert_eq!(books[0].formats, "FB2");
    let book_dir = library.path().join("Unknown").join("Zipped Book (1)");
    assert!(
        book_dir.join("Zipped Book - Unknown.fb2").is_file(),
        "{:?}",
        fs::read_dir(&book_dir).map(|d| d.flatten().map(|e| e.file_name()).collect::<Vec<_>>())
    );
    // The unpacked copy is a temporary file and does not outlive the import.
    let leftovers: Vec<String> = fs::read_dir(std::env::temp_dir())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|name| name.starts_with(&format!("rulibre-{}", std::process::id())))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_cbz_is_imported_with_its_comic_info() {
    let (dir, mut library) = new_library("cbz");
    let source = dir.join("comic.cbz");
    let info = fixture::comic_info_xml("The Long Halloween", "Batman", "13", "Jeph Loeb");
    fixture::write_cbz(&source, Some(&info), 3);

    let imported = library.import(&source).expect("import cbz");
    assert_eq!(imported.title, "The Long Halloween");

    let books = scanner::scan_library(library.path());
    assert_eq!(books.len(), 1, "{books:?}");
    assert_eq!(books[0].author, "Jeph Loeb");
    assert_eq!(books[0].formats, "CBZ");

    // The first page is the cover, so the library view has an image to show.
    let book_dir = library
        .path()
        .join("Jeph Loeb")
        .join("The Long Halloween (1)");
    assert!(book_dir.join("cover.jpg").is_file(), "{book_dir:?}");
    let opf = metadata::parse_opf(&book_dir).expect("metadata.opf");
    assert_eq!(opf.series, "Batman");
    assert_eq!(opf.series_index, "13");
    assert_eq!(opf.subjects, vec!["Crime", "Superhero"]);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn unicode_and_spaces_survive_the_round_trip() {
    let (dir, mut library) = new_library("unicode");
    let source = dir.join("Война и мир — Лев Толстой.epub");
    write_epub(
        &source,
        Epub {
            title: "Война и мир",
            authors: &["Лев Толстой"],
            language: Some("ru"),
            ..Epub::default()
        },
    );

    library.import(&source).expect("import");
    let books = scanner::scan_library(library.path());
    assert_eq!(books.len(), 1, "{books:?}");
    assert_eq!(books[0].title, "Война и мир");
    assert_eq!(books[0].author, "Лев Толстой");
    // The Cyrillic title is not transliterated: Calibre keeps it too.
    assert!(
        books[0].path.ends_with("Война и мир (1)"),
        "{:?}",
        books[0].path
    );

    let conn = rusqlite::Connection::open(library.path().join("metadata.db")).unwrap();
    let sort: String = conn
        .query_row("SELECT sort FROM books", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sort, "Война и мир");
    let author_sort: String = conn
        .query_row("SELECT sort FROM authors", [], |r| r.get(0))
        .unwrap();
    assert_eq!(author_sort, "Толстой, Лев");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_title_with_path_separators_is_sanitised() {
    let (dir, mut library) = new_library("sanitise");
    let source = dir.join("book.epub");
    write_epub(
        &source,
        Epub {
            title: "A/B: The Sequel?",
            authors: &["Some/One"],
            ..Epub::default()
        },
    );

    library.import(&source).expect("import");
    let books = scanner::scan_library(library.path());
    assert_eq!(books.len(), 1, "{books:?}");
    assert_eq!(books[0].title, "A_B_ The Sequel_");
    assert_eq!(books[0].author, "Some_One");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_broken_book_is_reported_and_the_rest_of_the_drop_succeeds() {
    let (dir, mut library) = new_library("broken");
    let good = dir.join("Good.epub");
    hobbit_epub(&good);
    let broken = dir.join("Broken.epub");
    fs::write(&broken, b"this is not a zip file").unwrap();
    let cover = dir.join("cover.jpg");
    fs::write(&cover, b"not a book").unwrap();

    let summary = library.import_all(&[
        good.clone(),
        broken.clone(),
        cover.clone(),
        dir.join("missing.epub"),
    ]);

    // A corrupt EPUB is not a failure: it imports with its file name as the
    // title, which is what Calibre does for a book it cannot parse.
    assert_eq!(summary.imported, vec!["Good", "Broken"]);
    assert_eq!(summary.failed.len(), 2, "{:?}", summary.failed);
    assert!(summary.failed[0].starts_with("cover.jpg: Unsupported format"));
    assert!(summary.failed[1].starts_with("missing.epub: Not a file"));
    assert!(!summary.is_clean());

    // Both books are in the library, the refused files left nothing behind.
    let books = scanner::scan_library(library.path());
    assert_eq!(books.len(), 2, "{books:?}");
    assert!(books.iter().any(|b| b.title == "Broken"));

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_unsupported_file_is_refused_before_anything_is_written() {
    let (dir, mut library) = new_library("unsupported");
    let cover = dir.join("cover.jpg");
    fs::write(&cover, b"jpeg").unwrap();

    let err = library.import(&cover).unwrap_err();
    assert!(err.starts_with("Unsupported format"), "{err}");
    assert!(scanner::scan_library(library.path()).is_empty());
    assert!(!library.path().join("Unknown").exists());

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_directory_that_is_not_a_library_is_refused() {
    let dir = temp_dir("not-a-library");
    let err = Library::open(&dir).unwrap_err();
    assert!(err.contains("metadata.db"), "{err}");

    // A file that is not a database is refused as well.
    let bogus = dir.join("bogus");
    fs::create_dir_all(&bogus).unwrap();
    fs::write(bogus.join("metadata.db"), b"not sqlite").unwrap();
    let err = Library::open(&bogus).unwrap_err();
    assert!(err.contains("Calibre"), "{err}");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_older_library_without_last_modified_still_takes_books() {
    // Calibre added `books.last_modified` in schema version 18. A library from
    // before that has everything else we write, so it is imported into rather
    // than refused, and Calibre adds the column itself next time it opens it.
    let (dir, library) = new_library("older");
    let db = library.path().join("metadata.db");
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch("ALTER TABLE books DROP COLUMN last_modified")
        .unwrap();
    conn.pragma_update(None, "user_version", 17i64).unwrap();
    drop(conn);
    drop(library);

    let mut library = Library::open(&dir.join("library")).expect("open an older library");
    let source = dir.join("The Hobbit.epub");
    hobbit_epub(&source);
    let imported = library
        .import(&source)
        .expect("import into an older library");
    assert_eq!(imported.kind, ImportKind::Added);

    let books = scanner::scan_library(library.path());
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].title, "The Hobbit");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_library_from_a_newer_calibre_is_refused() {
    let (dir, library) = new_library("newer");
    let db = library.path().join("metadata.db");
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.pragma_update(None, "user_version", 99i64).unwrap();
    drop(conn);
    drop(library);

    let err = Library::open(&dir.join("library")).unwrap_err();
    assert!(err.contains("newer Calibre"), "{err}");
    assert!(err.contains("99"), "{err}");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn creating_a_library_never_overwrites_an_existing_one() {
    let (dir, library) = new_library("no-clobber");
    let path = library.path().to_path_buf();
    drop(library);

    let err = Library::create(&path).unwrap_err();
    assert!(err.contains("already has a metadata.db"), "{err}");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn creating_a_library_into_a_non_empty_folder_is_refused() {
    let dir = temp_dir("non-empty");
    let target = dir.join("stuff");
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("notes.txt"), b"mine").unwrap();

    assert!(!importer::can_create_library(&target));
    // A dot-file (a `.DS_Store`, a `.gitignore`) does not count as content.
    let clean = dir.join("clean");
    fs::create_dir_all(&clean).unwrap();
    fs::write(clean.join(".DS_Store"), b"x").unwrap();
    assert!(importer::can_create_library(&clean));

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_failed_import_leaves_no_directory_and_no_row() {
    let (dir, mut library) = new_library("rollback");
    let source = dir.join("Broken Book.epub");
    fs::write(&source, b"definitely not an epub").unwrap();

    // The book imports with its file name, so make the *write* fail instead: a
    // library whose `data` table is gone cannot record a format.
    library
        .import(&source)
        .expect("a broken epub still imports");

    // Make the row insert fail while the schema stays valid, which is what a
    // disk error or a lock taken by another writer looks like from here.
    let conn = rusqlite::Connection::open(library.path().join("metadata.db")).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER fail_data BEFORE INSERT ON data \
         BEGIN SELECT RAISE(ABORT, 'simulated write failure'); END;",
    )
    .unwrap();
    drop(conn);

    let second = dir.join("Another Book.epub");
    write_epub(
        &second,
        Epub {
            title: "Another Book",
            authors: &["Someone"],
            ..Epub::default()
        },
    );
    let mut reopened = Library::open(library.path()).expect("reopen");
    let err = reopened.import(&second).unwrap_err();
    assert!(err.contains("Cannot"), "{err}");

    // Nothing of the second book survived: no folder, no books row.
    assert!(
        !library.path().join("Someone").exists(),
        "the author folder should be gone"
    );
    let conn = rusqlite::Connection::open(library.path().join("metadata.db")).unwrap();
    let rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM books", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 1, "only the first book is in the library");
    let titles: String = conn
        .query_row("SELECT title FROM books", [], |r| r.get(0))
        .unwrap();
    assert_eq!(titles, "Broken Book");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_format_that_cannot_be_recorded_leaves_no_orphan_file() {
    let (dir, mut library) = new_library("merge-rollback");
    let epub = dir.join("The Hobbit.epub");
    hobbit_epub(&epub);
    library.import(&epub).expect("import epub");

    // The format row cannot be written, so the copied PDF must not survive.
    let conn = rusqlite::Connection::open(library.path().join("metadata.db")).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER fail_data BEFORE INSERT ON data \
         BEGIN SELECT RAISE(ABORT, 'simulated write failure'); END;",
    )
    .unwrap();
    drop(conn);

    let pdf = dir.join("The Hobbit.pdf");
    write_pdf(&pdf, "The Hobbit", "J.R.R. Tolkien");
    let mut reopened = Library::open(library.path()).expect("reopen");
    let err = reopened.import(&pdf).unwrap_err();
    assert!(err.contains("Cannot"), "{err}");

    let book_dir = library.path().join("J.R.R. Tolkien").join("The Hobbit (1)");
    let files: Vec<String> = fs::read_dir(&book_dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(files.len(), 3, "{files:?}");
    assert!(!files.iter().any(|f| f.ends_with(".pdf")), "{files:?}");
    // The original book is untouched.
    assert_eq!(scanner::scan_library(library.path())[0].formats, "EPUB");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_book_joining_a_series_gets_the_next_index() {
    let (dir, mut library) = new_library("series");
    let first = dir.join("One.epub");
    write_epub(
        &first,
        Epub {
            title: "First",
            authors: &["Same Author"],
            series: Some(("Saga", 1.0)),
            ..Epub::default()
        },
    );
    let second = dir.join("Two.epub");
    write_epub(
        &second,
        Epub {
            title: "Second",
            authors: &["Same Author"],
            series: Some(("Saga", 0.0)),
            ..Epub::default()
        },
    );

    library.import(&first).unwrap();
    library.import(&second).unwrap();

    let conn = rusqlite::Connection::open(library.path().join("metadata.db")).unwrap();
    let index: f64 = conn
        .query_row(
            "SELECT b.series_index FROM books b JOIN books_series_link l ON l.book = b.id \
             WHERE b.title = 'Second'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(index, 2.0);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn importing_into_a_calibre_created_library_works() {
    // A library with Calibre's *own* triggers and views, which call functions a
    // plain SQLite connection does not have. Importing into it is the case that
    // breaks naive implementations, so it is checked without Calibre installed.
    let (dir, library) = new_library("calibre-shaped");
    let db = library.path().join("metadata.db");
    let conn = rusqlite::Connection::open(&db).unwrap();
    // The views and triggers Calibre adds on top of the base schema.
    conn.execute_batch(
        r#"
        CREATE VIEW meta AS
            SELECT id, title,
                   (SELECT sortconcat(bal.id, name) FROM books_authors_link AS bal
                    JOIN authors ON (author = authors.id) WHERE book = books.id) authors,
                   (SELECT name FROM publishers WHERE publishers.id IN
                    (SELECT publisher FROM books_publishers_link WHERE book = books.id)) publisher,
                   timestamp,
                   (SELECT MAX(uncompressed_size) FROM data WHERE book = books.id) size,
                   (SELECT concat(name) FROM tags WHERE tags.id IN
                    (SELECT tag FROM books_tags_link WHERE book = books.id)) tags,
                   (SELECT text FROM comments WHERE book = books.id) comments,
                   (SELECT name FROM series WHERE series.id IN
                    (SELECT series FROM books_series_link WHERE book = books.id)) series,
                   series_index, sort, author_sort,
                   (SELECT concat(format) FROM data WHERE data.book = books.id) formats,
                   path, pubdate, uuid
            FROM books;
        CREATE VIEW tag_browser_tags AS SELECT
            id, name,
            (SELECT COUNT(id) FROM books_tags_link WHERE tag = tags.id) count,
            name AS sort FROM tags;
        "#,
    )
    .unwrap();
    drop(conn);
    drop(library);

    let mut library = Library::open(&dir.join("library")).expect("open a Calibre-shaped library");
    let source = dir.join("The Hobbit.epub");
    hobbit_epub(&source);
    library
        .import(&source)
        .expect("import into a Calibre-shaped library");

    // The views still evaluate with our function implementations.
    let conn = rusqlite::Connection::open(&db).unwrap();
    rulibre_core::importer::sqlfn::register(&conn).unwrap();
    let (authors, formats, tags): (String, String, String) = conn
        .query_row("SELECT authors, formats, tags FROM meta", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap();
    assert_eq!(authors, "J.R.R. Tolkien");
    assert_eq!(formats, "EPUB");
    assert_eq!(tags, "Fantasy");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn summary_text_covers_every_outcome() {
    let summary = importer::ImportSummary {
        imported: vec!["A".into(), "B".into()],
        merged: vec!["C".into()],
        duplicates: vec!["D".into()],
        failed: vec!["cover.jpg: Unsupported format".into()],
    };
    assert_eq!(
        summary.message(),
        "Imported 2 books; added a format to \"C\"; \"D\" already in the library; \
         failed — cover.jpg: Unsupported format"
    );
    assert_eq!(
        importer::ImportSummary::default().message(),
        "No books to import"
    );
}

#[test]
fn an_fb2_zip_that_cannot_be_unpacked_is_refused() {
    let (dir, mut library) = new_library("fb2zip-broken");
    let source = dir.join("Book.fb2.zip");
    // A member without `.fb2`, and not a FictionBook either.
    fs::write(
        &source,
        fixture::zip_deflated(&[("book", b"PK? no, plain text")]),
    )
    .unwrap();

    assert!(library.import(&source).is_err());
    // Nothing is stored: a ZIP under an `.fb2` name opens on no reader.
    assert!(scanner::scan_library(library.path()).is_empty());

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_date_that_starts_with_cyrillic_text_does_not_stop_the_import() {
    let (dir, mut library) = new_library("fb2-date");
    let source = dir.join("Слово.fb2");
    let xml = fixture::fb2_xml(
        &fixture::Fb2 {
            title: "Слово о полку Игореве",
            ..fixture::Fb2::default()
        },
        "utf-8",
    )
    .replacen("</book-title>", "</book-title><date>XX век</date>", 1);
    fs::write(&source, xml).unwrap();

    let imported = library.import(&source).expect("import");
    assert_eq!(imported.title, "Слово о полку Игореве");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_cbz_without_comic_info_still_gets_its_first_page_as_cover() {
    let (dir, mut library) = new_library("cbz-bare");
    let source = dir.join("Some Comic.cbz");
    fixture::write_cbz(&source, None, 3);

    let imported = library.import(&source).expect("import cbz");
    assert_eq!(imported.title, "Some Comic");

    let book_dir = library.path().join("Unknown").join("Some Comic (1)");
    assert!(book_dir.join("cover.jpg").is_file(), "{book_dir:?}");
    let conn = rusqlite::Connection::open(library.path().join("metadata.db")).unwrap();
    let has_cover: bool = conn
        .query_row("SELECT has_cover FROM books WHERE id = 1", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert!(has_cover);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn two_books_never_share_a_uuid() {
    let (dir, mut library) = new_library("uuid");
    // Both files declare the same UUID, as two edits of one exported EPUB do.
    let first = dir.join("The Hobbit.epub");
    hobbit_epub(&first);
    let second = dir.join("The Hobbit, revised.epub");
    write_epub(
        &second,
        Epub {
            title: "The Hobbit, revised",
            authors: &["J.R.R. Tolkien"],
            ..Epub::default()
        },
    );

    let a = library.import(&first).expect("first");
    let b = library.import(&second).expect("second");
    assert_eq!(b.kind, ImportKind::Added);

    let conn = rusqlite::Connection::open(library.path().join("metadata.db")).unwrap();
    let uuid = |id: i64| -> String {
        conn.query_row("SELECT uuid FROM books WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .unwrap()
    };
    // The first book keeps the UUID it declares; the second gets its own.
    assert_eq!(uuid(a.id), "11111111-2222-3333-4444-555555555555");
    assert_ne!(uuid(b.id), uuid(a.id));

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_id_of_a_deleted_book_is_never_handed_out_again() {
    let (dir, mut library) = new_library("ids");
    for title in ["One", "Two"] {
        let source = dir.join(format!("{title}.pdf"));
        write_pdf(&source, title, "Author");
        library.import(&source).expect("import");
    }
    // Delete the newest book the way Calibre does: the row goes, the
    // AUTOINCREMENT sequence remembers id 2.
    {
        let conn = rusqlite::Connection::open(library.path().join("metadata.db")).unwrap();
        conn.execute("DELETE FROM books WHERE id = 2", []).unwrap();
    }

    let source = dir.join("Three.pdf");
    write_pdf(&source, "Three", "Author");
    let imported = library.import(&source).expect("import");
    assert_eq!(imported.id, 3);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_cbz_whose_comic_info_has_no_title_keeps_its_other_fields() {
    let (dir, mut library) = new_library("cbz-partial");
    let source = dir.join("Untitled Comic.cbz");
    let info = "<?xml version=\"1.0\"?><ComicInfo>\
                <Summary>Only a summary.</Summary><LanguageISO>ru</LanguageISO>\
                </ComicInfo>";
    fixture::write_cbz(&source, Some(info), 2);

    let imported = library.import(&source).expect("import cbz");
    assert_eq!(imported.title, "Untitled Comic");

    let book_dir = library.path().join("Unknown").join("Untitled Comic (1)");
    assert!(book_dir.join("cover.jpg").is_file(), "{book_dir:?}");
    let opf = metadata::parse_opf(&book_dir).expect("metadata.opf");
    assert_eq!(opf.description, "Only a summary.");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_koi8r_fb2_is_imported_with_a_readable_title() {
    let (dir, mut library) = new_library("fb2-koi8");
    let source = dir.join("book.fb2");
    // "Война и мир" in KOI8-R, in a document that declares it.
    let title: &[u8] = &[
        0xF7, 0xCF, 0xCA, 0xCE, 0xC1, 0x20, 0xC9, 0x20, 0xCD, 0xC9, 0xD2,
    ];
    let mut xml = b"<?xml version=\"1.0\" encoding=\"koi8-r\"?>\
<FictionBook xmlns=\"http://www.gribuser.ru/xml/fictionbook/2.0\"><description><title-info>\
<book-title>"
        .to_vec();
    xml.extend_from_slice(title);
    xml.extend_from_slice(
        b"</book-title></title-info></description><body><section><p>x</p></section></body></FictionBook>",
    );
    fs::write(&source, xml).unwrap();

    let imported = library.import(&source).expect("import");
    assert_eq!(imported.title, "Война и мир");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_new_format_never_overwrites_a_file_the_library_does_not_know() {
    let (dir, mut library) = new_library("orphan");
    let epub = dir.join("The Hobbit.epub");
    hobbit_epub(&epub);
    library.import(&epub).expect("import epub");

    // A file already sits where the PDF would go, with no `data` row.
    let book_dir = library.path().join("J.R.R. Tolkien").join("The Hobbit (1)");
    let orphan = book_dir.join("The Hobbit - J.R.R. Tolkien.pdf");
    fs::write(&orphan, b"the user's own copy").unwrap();

    let pdf = dir.join("The Hobbit.pdf");
    write_pdf(&pdf, "The Hobbit", "J.R.R. Tolkien");
    assert!(library.import(&pdf).is_err());
    assert_eq!(fs::read(&orphan).unwrap(), b"the user's own copy");
    // The library still knows the book only as an EPUB.
    let conn = rusqlite::Connection::open(library.path().join("metadata.db")).unwrap();
    let formats: i64 = conn
        .query_row("SELECT COUNT(*) FROM data WHERE book = 1", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(formats, 1);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_cbz_zipped_on_macos_still_gets_its_cover() {
    let (dir, mut library) = new_library("cbz-macos");
    let source = dir.join("Finder Comic.cbz");
    // The resource fork sorts before the page it belongs to.
    fs::write(
        &source,
        fixture::zip_stored(&[
            ("__MACOSX/._page_001.jpg", b"\x00\x05\x16\x07 not an image"),
            ("page_001.jpg", fixture::JPEG),
            ("page_002.jpg", fixture::JPEG),
        ]),
    )
    .unwrap();

    library.import(&source).expect("import cbz");
    let book_dir = library.path().join("Unknown").join("Finder Comic (1)");
    assert_eq!(fs::read(book_dir.join("cover.jpg")).unwrap(), fixture::JPEG);

    fs::remove_dir_all(&dir).unwrap();
}

fn zipped_book_xml(title: &str) -> String {
    fixture::fb2_xml(
        &fixture::Fb2 {
            title,
            ..fixture::Fb2::default()
        },
        "utf-8",
    )
}

#[test]
fn an_fb2_zip_whose_book_has_no_extension_is_found_after_a_cover() {
    let (dir, mut library) = new_library("fb2zip-noext");
    let source = dir.join("Book.fb2.zip");
    let xml = zipped_book_xml("Hidden Book");
    fs::write(
        &source,
        fixture::zip_deflated(&[("cover.jpg", fixture::JPEG), ("Book", xml.as_bytes())]),
    )
    .unwrap();

    let imported = library.import(&source).expect("import");
    assert_eq!(imported.title, "Hidden Book");
    let stored = library
        .path()
        .join("Unknown")
        .join("Hidden Book (1)")
        .join("Hidden Book - Unknown.fb2");
    assert_eq!(fs::read_to_string(stored).unwrap(), xml);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_fb2_that_is_really_a_zip_is_stored_unpacked() {
    let (dir, mut library) = new_library("fb2-is-zip");
    let source = dir.join("Mislabelled.fb2");
    let xml = zipped_book_xml("Mislabelled Book");
    fs::write(
        &source,
        fixture::zip_deflated(&[("Mislabelled.fb2", xml.as_bytes())]),
    )
    .unwrap();

    let imported = library.import(&source).expect("import");
    assert_eq!(imported.name, "Mislabelled");
    let stored = library
        .path()
        .join("Unknown")
        .join("Mislabelled Book (1)")
        .join("Mislabelled Book - Unknown.fb2");
    assert_eq!(fs::read_to_string(stored).unwrap(), xml);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_leftover_folder_with_the_new_books_name_is_left_alone() {
    let (dir, mut library) = new_library("leftover");
    // A folder from a restore: the next book would get id 1 and this name.
    let leftover = library.path().join("Author").join("One (1)");
    fs::create_dir_all(&leftover).unwrap();
    fs::write(leftover.join("One - Author.pdf"), b"the user's own copy").unwrap();

    let source = dir.join("One.pdf");
    write_pdf(&source, "One", "Author");
    assert!(library.import(&source).is_err());
    assert_eq!(
        fs::read(leftover.join("One - Author.pdf")).unwrap(),
        b"the user's own copy"
    );

    fs::remove_dir_all(&dir).unwrap();
}
