//! `cover://` URI scheme: serves a book's `cover.jpg` to the webview.
//!
//! The frontend builds URLs with `convertFileSrc(bookDir, "cover")`, so the
//! request path is the percent-encoded book directory. Only `cover.jpg` files
//! that resolve inside the configured Calibre library are served.

use std::{
    borrow::Cow,
    fs,
    path::{Path, PathBuf},
};

use rulibre_core::config::Config;
use tauri::http::{Request, Response, StatusCode, header};

pub const SCHEME: &str = "cover";
const COVER_FILE: &str = "cover.jpg";

pub fn handle(request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let response = match read_cover(request.uri().path()) {
        Ok(bytes) => Response::builder()
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::CACHE_CONTROL, "max-age=3600")
            .body(Cow::Owned(bytes)),
        Err(status) => Response::builder()
            .status(status)
            .body(Cow::Borrowed(&[][..])),
    };
    response.unwrap_or_default()
}

fn read_cover(uri_path: &str) -> Result<Vec<u8>, StatusCode> {
    let decoded =
        percent_decode(uri_path.trim_start_matches('/')).ok_or(StatusCode::BAD_REQUEST)?;
    let library = Config::load().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let cover = resolve_cover(Path::new(&library.library_path), Path::new(&decoded))?;
    fs::read(cover).map_err(|_| StatusCode::NOT_FOUND)
}

/// Canonicalizes `{book_dir}/cover.jpg` and accepts it only when it is a
/// `cover.jpg` inside `library` (symlinks are resolved before the check).
fn resolve_cover(library: &Path, book_dir: &Path) -> Result<PathBuf, StatusCode> {
    let root = fs::canonicalize(library).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let cover = fs::canonicalize(book_dir.join(COVER_FILE)).map_err(|_| StatusCode::NOT_FOUND)?;
    let is_cover = cover.file_name() == Some(COVER_FILE.as_ref());
    if is_cover && cover.starts_with(&root) {
        Ok(cover)
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = input.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_encoded_paths() {
        assert_eq!(
            percent_decode("%2FUsers%2Fme%2FCalibre%20Library%2F%C3%89mile").as_deref(),
            Some("/Users/me/Calibre Library/Émile")
        );
        assert_eq!(percent_decode("bad%2"), None);
        assert_eq!(percent_decode("bad%zz"), None);
    }

    #[test]
    fn serves_only_covers_inside_library() {
        let base = std::env::temp_dir().join(format!("rulibre-cover-test-{}", std::process::id()));
        let library = base.join("library");
        let book = library.join("Author").join("Book (1)");
        let outside = base.join("outside");
        fs::create_dir_all(&book).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(book.join(COVER_FILE), b"jpg").unwrap();
        fs::write(outside.join(COVER_FILE), b"jpg").unwrap();

        assert!(resolve_cover(&library, &book).is_ok());
        assert_eq!(
            resolve_cover(&library, &outside),
            Err(StatusCode::FORBIDDEN)
        );
        assert_eq!(
            resolve_cover(&library, &book.join("../../../outside")),
            Err(StatusCode::FORBIDDEN)
        );
        assert_eq!(
            resolve_cover(&library, &library.join("Author")),
            Err(StatusCode::NOT_FOUND)
        );
        fs::remove_dir_all(&base).unwrap();
    }
}
