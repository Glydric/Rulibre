use std::path::{Path, PathBuf};

use rulibre_core::{
    config, converter,
    device::{Device, DeviceState},
    importer::{self, Library},
    metadata::{self, Metadata},
    scanner::{self, Book},
};
use serde::Serialize;

use super::DeviceWatchState;

#[tauri::command]
pub fn load_config() -> Option<config::Config> {
    config::Config::load()
}

#[tauri::command]
pub fn save_config(library_path: String) -> Result<(), String> {
    config::Config { library_path }.save();
    Ok(())
}

#[tauri::command]
pub fn validate_library(path: String) -> Result<String, String> {
    let sanitized = config::sanitize_path(&path);
    if sanitized.is_empty() {
        return Err("No path provided.".into());
    }
    let p = Path::new(&sanitized);
    if !p.is_dir() {
        return Err(format!("Path does not exist: {sanitized}"));
    }
    if !config::is_calibre_library(p) {
        return Err("Not a valid Calibre library (missing metadata.db).".into());
    }
    Ok(sanitized)
}

#[tauri::command(async)]
pub fn scan_library(path: String) -> Result<Vec<Book>, String> {
    let p = Path::new(&path);
    // `scanner::scan_library` exits the process on an unreadable directory,
    // so a library that moved since it was saved must be caught here.
    if !p.is_dir() {
        return Err(format!("Library not found: {path}"));
    }
    Ok(scanner::scan_library(p))
}

#[tauri::command]
pub fn parse_metadata(book_path: String) -> Option<Metadata> {
    metadata::parse_opf(Path::new(&book_path))
}

#[tauri::command]
pub fn available_backends() -> (bool, bool) {
    converter::available_backends()
}

#[tauri::command]
pub fn target_formats(
    formats: String,
    has_kepubify: bool,
    has_calibre_convert: bool,
) -> Vec<(String, String)> {
    converter::target_formats(&formats, has_kepubify, has_calibre_convert)
}

#[derive(Serialize)]
pub struct ConvertOk {
    pub message: String,
    pub new_formats: String,
}

#[tauri::command(async)]
pub fn convert_book(book_path: String, target: String) -> Result<ConvertOk, String> {
    let book_path = PathBuf::from(book_path);
    let source = converter::find_source_file(&book_path)
        .ok_or_else(|| "No suitable source file found".to_string())?;
    let message = converter::convert(&book_path, &source, &target)?;
    let new_formats = scanner::scan_formats(&book_path);
    Ok(ConvertOk {
        message,
        new_formats,
    })
}

#[tauri::command(async)]
pub fn send_to_device(
    book_path: String,
    author: String,
    state: tauri::State<'_, DeviceWatchState>,
) -> Result<String, String> {
    let device = state.0.lock().unwrap().clone();
    let s = DeviceState { connected: device };
    s.send_book(&PathBuf::from(book_path), &author)
}

#[tauri::command]
pub fn current_device(state: tauri::State<'_, DeviceWatchState>) -> Option<Device> {
    state.0.lock().unwrap().clone()
}

/// Result of a drop of book files onto the library view.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    pub message: String,
    pub ok: bool,
    /// True when the library on disk changed, so the frontend rescans.
    pub changed: bool,
}

/// Imports dropped book files into the library.
///
/// Rulibre writes the library itself, so this works with or without Calibre
/// installed; a library that is open in Calibre at the same time is respected
/// (the write waits for Calibre's lock and gives up after a timeout instead of
/// corrupting anything).
#[tauri::command(async)]
pub fn import_books(library_path: String, paths: Vec<String>) -> ImportOutcome {
    let library_path = PathBuf::from(&library_path);
    if paths.is_empty() {
        return ImportOutcome {
            message: "No books to import".to_string(),
            ok: true,
            changed: false,
        };
    }

    let mut library = match Library::open(&library_path) {
        Ok(library) => library,
        Err(err) => {
            return ImportOutcome {
                message: err,
                ok: false,
                changed: false,
            };
        }
    };

    let files: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let summary = library.import_all(&files);
    ImportOutcome {
        message: summary.message(),
        ok: summary.is_clean(),
        changed: !summary.is_noop(),
    }
}

/// Creates an empty library at `path` so Rulibre can be used with no Calibre.
#[tauri::command(async)]
pub fn create_library(path: String) -> Result<String, String> {
    let sanitized = config::sanitize_path(&path);
    if sanitized.is_empty() {
        return Err("No path provided.".into());
    }
    let target = PathBuf::from(&sanitized);
    if !importer::can_create_library(&target) {
        return Err(format!(
            "{} is not an empty folder (or already holds a library)",
            target.display()
        ));
    }
    Library::create(&target).map_err(|err| err.to_string())?;
    Ok(sanitized)
}

/// Whether `path` can be turned into a new library (an empty or missing folder).
#[tauri::command]
pub fn can_create_library(path: String) -> bool {
    let sanitized = config::sanitize_path(&path);
    if sanitized.is_empty() {
        return false;
    }
    importer::can_create_library(Path::new(&sanitized))
}

/// Prints a frontend console error or warning to the terminal running the app,
/// so WASM panics and JS errors show up in `cargo tauri dev` output.
#[tauri::command]
pub fn frontend_log(level: String, message: String) {
    eprintln!("[frontend {level}] {message}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A temp directory with a freshly created library inside it.
    fn library(name: &str) -> (PathBuf, String) {
        let root = std::env::temp_dir().join(format!(
            "rulibre-gui-commands-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let path = root.join("library");
        let created = create_library(path.to_string_lossy().to_string()).expect("create library");
        (root, created)
    }

    #[test]
    fn dropping_a_book_imports_it_and_asks_for_a_rescan() {
        let (root, library_path) = library("import");
        let book = root.join("Book.epub");
        // A file the importer cannot parse still imports, by its file name.
        fs::write(&book, b"not really an epub").unwrap();

        let outcome = import_books(
            library_path.clone(),
            vec![book.to_string_lossy().to_string()],
        );
        assert!(outcome.ok, "{}", outcome.message);
        assert!(outcome.changed, "the view has to rescan");
        assert_eq!(outcome.message, "Imported \"Book\"");

        let books = scanner::scan_library(Path::new(&library_path));
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].title, "Book");

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn dropping_nothing_reports_nothing_and_does_not_rescan() {
        let (root, library_path) = library("empty-drop");
        let outcome = import_books(library_path, Vec::new());
        assert!(outcome.ok);
        assert!(!outcome.changed);
        assert_eq!(outcome.message, "No books to import");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn dropping_into_a_missing_library_fails_with_a_readable_message() {
        let root = std::env::temp_dir().join(format!(
            "rulibre-gui-commands-missing-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let outcome = import_books(
            root.join("nowhere").to_string_lossy().to_string(),
            vec!["/tmp/x.epub".to_string()],
        );
        assert!(!outcome.ok);
        assert!(!outcome.changed);
        assert!(
            outcome.message.contains("metadata.db"),
            "{}",
            outcome.message
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_new_library_is_created_and_then_opens() {
        let (root, library_path) = library("create");
        assert!(config::is_calibre_library(Path::new(&library_path)));
        // Opening the new library validates it, so the frontend can move on.
        assert_eq!(
            validate_library(library_path.clone()).unwrap(),
            library_path
        );
        // Creating over an existing library is refused, never overwritten.
        let err = create_library(library_path).unwrap_err();
        assert!(err.contains("already"), "{err}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn can_create_library_only_for_an_empty_or_missing_folder() {
        let root = std::env::temp_dir().join(format!(
            "rulibre-gui-commands-can-create-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("empty")).unwrap();
        fs::create_dir_all(root.join("full")).unwrap();
        fs::write(root.join("full/notes.txt"), b"mine").unwrap();

        assert!(can_create_library(
            root.join("empty").to_string_lossy().to_string()
        ));
        assert!(can_create_library(
            root.join("new").to_string_lossy().to_string()
        ));
        assert!(!can_create_library(
            root.join("full").to_string_lossy().to_string()
        ));
        assert!(!can_create_library(String::new()));

        fs::remove_dir_all(&root).unwrap();
    }
}
