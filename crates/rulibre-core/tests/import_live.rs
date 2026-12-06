//! Cross-checks the library Rulibre writes against a real Calibre installation.
//!
//! Calibre is not a build dependency, so the whole file skips (and says so) when
//! `calibredb` is not on `PATH`. When it is, Calibre is the judge: it has to
//! open our library, list the book with the metadata we stored, and report no
//! problems with the layout. The reverse direction matters too — a library
//! created by Calibre itself must accept a book from Rulibre.
//!
//! Nothing here *uses* Calibre to import: `calibredb add` is only called to
//! build the "library created by Calibre" fixture.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

use rulibre_core::importer::{ImportKind, Library};

mod fixture;

use fixture::{Epub, temp_dir, write_epub};

/// Calibre refuses to run twice at once ("another calibre program is
/// running"), so the tests in this file take turns.
static CALIBRE: Mutex<()> = Mutex::new(());

fn exclusive() -> MutexGuard<'static, ()> {
    CALIBRE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// `calibredb` when Calibre is installed, `None` otherwise.
fn calibredb() -> Option<PathBuf> {
    // A plain `calibredb` on PATH, or the macOS application bundle, which is
    // where Calibre puts its CLI when it is installed from the .dmg.
    if Command::new("calibredb")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return Some(PathBuf::from("calibredb"));
    }
    let bundled = PathBuf::from("/Applications/calibre.app/Contents/MacOS/calibredb");
    if bundled.is_file()
        && Command::new(&bundled)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    {
        return Some(bundled);
    }
    None
}

fn run(calibredb: &Path, args: &[&str]) -> (bool, String, String) {
    let output = Command::new(calibredb)
        .args(args)
        .output()
        .expect("run calibredb");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

fn hobbit(path: &Path) {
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
fn calibre_accepts_a_library_rulibre_created() {
    let _guard = exclusive();
    let Some(calibredb) = calibredb() else {
        eprintln!("skipping: calibredb is not installed");
        return;
    };

    let dir = temp_dir("live-create");
    let path = dir.join("library");
    let mut library = Library::create(&path).expect("create library");
    let source = dir.join("The Hobbit.epub");
    hobbit(&source);
    library.import(&source).expect("import");
    drop(library);

    let library_path = path.to_string_lossy().to_string();

    // Calibre reads the book back with the metadata we stored.
    let (ok, stdout, stderr) = run(
        &calibredb,
        &[
            "list",
            "--for-machine",
            "--fields",
            "title,authors,identifiers,series,series_index,publisher,tags,formats",
            "--library-path",
            &library_path,
        ],
    );
    assert!(ok, "calibredb list failed: {stderr}");
    assert!(stdout.contains("The Hobbit"), "{stdout}");
    assert!(stdout.contains("J.R.R. Tolkien"), "{stdout}");
    assert!(stdout.contains("9780261102217"), "{stdout}");
    assert!(stdout.contains("Middle-earth"), "{stdout}");
    assert!(stdout.contains("Allen & Unwin"), "{stdout}");
    assert!(stdout.contains("Fantasy"), "{stdout}");
    // `--for-machine` reports formats as paths; the file name is Calibre's.
    assert!(
        stdout.contains("The Hobbit - J.R.R. Tolkien.epub"),
        "{stdout}"
    );

    // The book is findable through Calibre's own search, which means its
    // caches and the `meta` view work on our rows.
    let (ok, stdout, stderr) = run(
        &calibredb,
        &["search", "title:hobbit", "--library-path", &library_path],
    );
    assert!(ok, "calibredb search failed: {stderr}");
    assert!(stdout.contains('1'), "{stdout}");

    // Calibre's own consistency check finds nothing to complain about. The
    // report lists a heading per category and then the offending entries; an
    // empty section means the category is clean.
    let (ok, stdout, stderr) = run(
        &calibredb,
        &[
            "check_library",
            "--library-path",
            &library_path,
            "--report",
            "invalid_titles,invalid_authors,missing_formats,extra_formats,malformed_formats,\
             malformed_paths,missing_covers,extra_files",
        ],
    );
    assert!(ok, "calibredb check_library failed: {stderr}");
    assert_no_problems(&stdout);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn rulibre_imports_into_a_library_calibre_created() {
    let _guard = exclusive();
    let Some(calibredb) = calibredb() else {
        eprintln!("skipping: calibredb is not installed");
        return;
    };

    let dir = temp_dir("live-existing");
    let path = dir.join("library");
    std::fs::create_dir_all(&path).unwrap();
    let library_path = path.to_string_lossy().to_string();
    let (ok, _, stderr) = run(
        &calibredb,
        &[
            "restore_database",
            "--really-do-it",
            "--library-path",
            &library_path,
        ],
    );
    assert!(ok, "calibredb restore_database failed: {stderr}");

    // Calibre's own triggers and views are now in place; a writer without the
    // SQL functions Calibre registers cannot even insert a row.
    let mut library = Library::open(&path).expect("open a Calibre library");
    let source = dir.join("The Hobbit.epub");
    hobbit(&source);
    let imported = library.import(&source).expect("import");
    assert_eq!(imported.kind, ImportKind::Added);
    drop(library);

    let (ok, stdout, stderr) = run(
        &calibredb,
        &["list", "--for-machine", "--library-path", &library_path],
    );
    assert!(ok, "calibredb list failed: {stderr}");
    assert!(stdout.contains("The Hobbit"), "{stdout}");

    let (ok, stdout, stderr) = run(
        &calibredb,
        &[
            "check_library",
            "--library-path",
            &library_path,
            "--report",
            "invalid_titles,invalid_authors,missing_formats,malformed_formats,malformed_paths,\
             missing_covers",
        ],
    );
    assert!(ok, "calibredb check_library failed: {stderr}");
    assert_no_problems(&stdout);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn calibre_sees_the_metadata_of_every_format_rulibre_imports() {
    let _guard = exclusive();
    let Some(calibredb) = calibredb() else {
        eprintln!("skipping: calibredb is not installed");
        return;
    };

    let dir = temp_dir("live-formats");
    let path = dir.join("library");
    let mut library = Library::create(&path).expect("create library");

    // One book per format, each with a title and an author that the file
    // carries and its name does not — so a fallback would be visible.
    let mobi = dir.join("download-1.mobi");
    fixture::write_mobi(
        &mobi,
        fixture::Mobi {
            title: "Mobi Title",
            authors: &["Mobi Author"],
            publisher: Some("Mobi Press"),
            subjects: &["Mobi Tag"],
            language: Some("en"),
            with_cover: true,
            ..fixture::Mobi::default()
        },
    );
    let fb2_authors = [fixture::Fb2Author {
        first: Some("Фёдор"),
        last: Some("Достоевский"),
        ..fixture::Fb2Author::default()
    }];
    let fb2 = dir.join("download-2.fb2");
    fixture::write_fb2(
        &fb2,
        fixture::Fb2 {
            title: "ФБ2 Заголовок",
            authors: &fb2_authors,
            genres: &["classic"],
            lang: Some("ru"),
            publisher: Some("ФБ2 Издательство"),
            year: Some("1866"),
            ..fixture::Fb2::default()
        },
        "windows-1251",
    );
    let cbz = dir.join("download-3.cbz");
    let info = fixture::comic_info_xml("Comic Title", "Comic Series", "4", "Comic Writer");
    fixture::write_cbz(&cbz, Some(&info), 2);

    for source in [&mobi, &fb2, &cbz] {
        library.import(source).expect("import");
    }
    drop(library);

    let library_path = path.to_string_lossy().to_string();
    let (ok, stdout, stderr) = run(
        &calibredb,
        &[
            "list",
            "--for-machine",
            "--fields",
            "title,authors,publisher,series,series_index,tags,languages,formats",
            "--library-path",
            &library_path,
        ],
    );
    assert!(ok, "calibredb list failed: {stderr}");

    // Calibre reads back what Rulibre stored: the metadata came from the file,
    // not from the name (`download-1`, `download-2`, `download-3`). The JSON
    // escapes non-ASCII, so the escapes are turned back into text first.
    let listed = unescape_json(&stdout);
    for expected in [
        "Mobi Title",
        "Mobi Author",
        "Mobi Press",
        "Mobi Tag",
        "ФБ2 Заголовок",
        "Фёдор Достоевский",
        "ФБ2 Издательство",
        "Comic Title",
        "Comic Writer",
        "Comic Series",
    ] {
        assert!(
            listed.contains(expected),
            "{expected} missing from {stdout}"
        );
    }

    let (ok, stdout, stderr) = run(
        &calibredb,
        &[
            "check_library",
            "--library-path",
            &library_path,
            "--report",
            "invalid_titles,invalid_authors,missing_formats,malformed_formats,malformed_paths,\
             missing_covers",
        ],
    );
    assert!(ok, "calibredb check_library failed: {stderr}");
    assert_no_problems(&stdout);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// Turns the `\uXXXX` escapes of `--for-machine` JSON back into characters.
///
/// `calibredb list --for-machine` writes ASCII-only JSON, so a Cyrillic title
/// arrives as `\u0424...`; comparing against the text a reader sees needs the
/// escapes decoded.
fn unescape_json(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('u') => {
                let digits: String = chars.by_ref().take(4).collect();
                match u32::from_str_radix(&digits, 16)
                    .ok()
                    .and_then(char::from_u32)
                {
                    Some(decoded) => out.push(decoded),
                    None => out.push_str(&digits),
                }
            }
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// Fails when a `check_library` report section has entries under it.
///
/// The output is a list of headings, each followed by the offending files (or
/// nothing at all), so a section is clean when the next line is a heading or
/// the output ends.
fn assert_no_problems(report: &str) {
    let headings = [
        "Invalid titles",
        "Invalid authors",
        "Missing book formats",
        "Extra book formats",
        "Unknown files in books",
        "Missing cover files",
        "Cover files not in database",
        "Malformed formats",
        "Malformed book paths",
    ];
    let mut current: Option<&str> = None;
    let mut problems: Vec<String> = Vec::new();
    for line in report.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if headings.contains(&trimmed) {
            current = Some(trimmed);
            continue;
        }
        if let Some(heading) = current {
            problems.push(format!("{heading}: {trimmed}"));
        }
    }
    assert!(
        problems.is_empty(),
        "Calibre reports problems: {problems:#?}"
    );
}
