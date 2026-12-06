//! Import books into the Calibre library with `calibredb add`.
//!
//! Calibre stays the only writer of `metadata.db`: the CLI creates the
//! `{author}/{title (id)}/` folder, copies the file in and updates the
//! database and `metadata.opf`, which is exactly the layout `scanner` reads.
//! When `calibredb` is missing the caller gets a clear error instead of a
//! half-written library, and a book Calibre already knows about is reported as
//! a duplicate rather than as a failure (`calibredb add` exits 0 for it).

use std::path::{Path, PathBuf};
use std::process::Command;

/// Formats Calibre accepts, from `converter::EBOOK_CONVERT_TARGETS` plus the
/// container formats `scanner` already picks up. Anything else (a dropped
/// folder, `cover.jpg`, `metadata.opf`) is refused before `calibredb` runs.
const IMPORTABLE: &[&str] = &[
    "epub",
    "kepub.epub",
    "pdf",
    "mobi",
    "azw3",
    "azw",
    "docx",
    "txt",
    "cbz",
    "cbr",
    "fb2",
    "rtf",
    "html",
    "htm",
    "odt",
    "lit",
    "pdb",
    "prc",
    "snb",
    "tcr",
];

/// Whether `calibredb` can be run at all.
pub fn available() -> bool {
    Command::new("calibredb")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// True when the file name carries a format Calibre is expected to ingest.
pub fn is_importable(path: &Path) -> bool {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_lowercase()) else {
        return false;
    };
    IMPORTABLE
        .iter()
        .any(|ext| name.ends_with(&format!(".{ext}")))
}

/// One file that `calibredb add` looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedBook {
    /// File stem, i.e. what the user recognises on disk.
    pub name: String,
    /// Calibre already had this book; nothing was copied.
    pub duplicate: bool,
}

impl ImportedBook {
    pub fn message(&self) -> String {
        if self.duplicate {
            format!("\"{}\" is already in the library", self.name)
        } else {
            format!("Imported \"{}\"", self.name)
        }
    }
}

/// Import one file into the library at `library_path`.
pub fn import(library_path: &Path, file: &Path) -> Result<ImportedBook, String> {
    if !file.is_file() {
        return Err(format!("Not a file: {}", file.display()));
    }
    if !is_importable(file) {
        return Err(format!(
            "Unsupported format: {}",
            file.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    if !super::config::is_calibre_library(library_path) {
        return Err("Not a valid Calibre library (missing metadata.db)".to_string());
    }

    let output = Command::new("calibredb")
        .arg("add")
        .arg("--library-path")
        .arg(library_path)
        .arg(file)
        .output()
        .map_err(|e| format!("Failed to run calibredb (is Calibre installed and on PATH?): {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    if !output.status.success() {
        let detail = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        return Err(format!("calibredb add failed: {detail}"));
    }

    Ok(ImportedBook {
        name: file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string(),
        // A known book is reported on stderr ("not added as they already
        // exist") while the exit code stays 0, so check both streams.
        duplicate: stderr.contains("already exist") || stdout.contains("already exist"),
    })
}

/// Import several files, reporting what succeeded, what was already there and
/// what failed. One bad file never aborts the rest of the drop.
pub fn import_all(library_path: &Path, files: &[PathBuf]) -> ImportSummary {
    let mut summary = ImportSummary::default();

    for file in files {
        match import(library_path, file) {
            Ok(book) if book.duplicate => summary.duplicates.push(book.name),
            Ok(book) => summary.imported.push(book.name),
            Err(reason) => summary.failed.push(format!(
                "{}: {reason}",
                file.file_name().unwrap_or_default().to_string_lossy()
            )),
        }
    }

    summary
}

/// Result of a batch import; the UI shows all three halves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportSummary {
    pub imported: Vec<String>,
    pub duplicates: Vec<String>,
    pub failed: Vec<String>,
}

impl ImportSummary {
    pub fn is_clean(&self) -> bool {
        self.failed.is_empty()
    }

    /// One line for a toast or a TUI notification.
    pub fn message(&self) -> String {
        let mut parts = Vec::new();
        match self.imported.len() {
            0 => {}
            1 => parts.push(format!("Imported \"{}\"", self.imported[0])),
            n => parts.push(format!("Imported {n} books")),
        }
        match self.duplicates.len() {
            0 => {}
            1 => parts.push(format!("\"{}\" already in the library", self.duplicates[0])),
            n => parts.push(format!("{n} books already in the library")),
        }
        if let Some(first) = self.failed.first() {
            parts.push(match self.failed.len() {
                1 => format!("failed — {first}"),
                n => format!("{n} failed — {first}"),
            });
        }
        if parts.is_empty() {
            return "No books to import".to_string();
        }
        // Capitalise the first word so a toast reads as a sentence.
        let mut message = parts.join("; ");
        if let Some(first) = message.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        message
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rulibre-import-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn library_in(dir: &Path) -> PathBuf {
        let library = dir.join("library");
        std::fs::create_dir_all(&library).unwrap();
        std::fs::write(library.join("metadata.db"), b"db").unwrap();
        library
    }

    #[test]
    fn recognises_epub_and_kepub() {
        assert!(is_importable(Path::new("a/b/Book.epub")));
        assert!(is_importable(Path::new("a/b/Book.KEPUB.EPUB")));
        assert!(is_importable(Path::new("a/b/Book.pdf")));
        assert!(!is_importable(Path::new("a/b/cover.jpg")));
        assert!(!is_importable(Path::new("a/b/metadata.opf")));
    }

    #[test]
    fn rejects_unsupported_file_before_touching_the_library() {
        let dir = tempdir("unsupported");
        std::fs::write(dir.join("cover.jpg"), b"jpg").unwrap();
        let library = library_in(&dir);

        let err = import(&library, &dir.join("cover.jpg")).unwrap_err();
        assert!(err.starts_with("Unsupported format"), "{err}");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_a_path_that_is_not_a_calibre_library() {
        let dir = tempdir("not-a-library");
        std::fs::write(dir.join("Book.epub"), b"epub").unwrap();

        let err = import(&dir, &dir.join("Book.epub")).unwrap_err();
        assert!(err.contains("metadata.db"), "{err}");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_file_is_reported_before_calibredb_runs() {
        let dir = tempdir("missing");
        let library = library_in(&dir);

        let err = import(&library, &dir.join("Gone.epub")).unwrap_err();
        assert!(err.starts_with("Not a file"), "{err}");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn summary_speaks_about_every_outcome() {
        let one = ImportSummary {
            imported: vec!["Book".into()],
            ..ImportSummary::default()
        };
        assert_eq!(one.message(), "Imported \"Book\"");
        assert!(one.is_clean());

        let mixed = ImportSummary {
            imported: vec!["A".into(), "B".into()],
            duplicates: vec!["C".into()],
            failed: vec!["cover.jpg: Unsupported format".into()],
        };
        assert_eq!(
            mixed.message(),
            "Imported 2 books; \"C\" already in the library; failed — cover.jpg: Unsupported format"
        );
        assert!(!mixed.is_clean());

        assert_eq!(ImportSummary::default().message(), "No books to import");
    }

    #[test]
    fn duplicate_message_is_distinct_from_import() {
        let dup = ImportedBook {
            name: "Book".into(),
            duplicate: true,
        };
        assert_eq!(dup.message(), "\"Book\" is already in the library");
    }
}
