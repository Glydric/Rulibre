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
