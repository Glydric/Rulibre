//! Importing books into a Calibre library without Calibre.
//!
//! This is the writer side of the library format: Rulibre puts a book into
//! `{author}/{title (id)}/`, registers it in `metadata.db`, writes `cover.jpg`
//! and `metadata.opf`, and leaves the library valid for Calibre and for our own
//! scanner. No `calibredb`, no `ebook-convert`, no Calibre installation.
//!
//! The rules followed here are Calibre's (they are the on-disk format, not
//! implementation details): directory and file naming, `sort`/`author_sort`
//! strings, `data.name` without the extension, one transaction per book, and
//! the SQL functions the library's triggers call. What Calibre would put in a
//! column we cannot know (a rating, a custom column) is simply left empty.
//!
//! Writing is transactional: files are copied first, then the row is inserted,
//! and any failure rolls the transaction back and removes the directory, so a
//! failed import leaves no trace. `BEGIN IMMEDIATE` plus Calibre's 10-second
//! busy timeout means a library Calibre has open at the same time is respected
//! rather than broken.

pub mod bookfile;
pub mod cbz;
pub mod charset;
pub mod fb2;
pub mod mobi;
pub mod opf;
pub mod schema;
pub mod sqlfn;
pub mod text;
pub mod uuid;

#[cfg(test)]
#[path = "../../tests/fixture/mod.rs"]
mod testbook;

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, OptionalExtension, params};

use bookfile::BookMetadata;

/// Formats Rulibre will copy into a library.
///
/// Metadata is parsed for EPUB, PDF, MOBI/AZW/AZW3, FB2 (and `.fb2.zip`) and
/// CBZ; everything else is imported with its file name as the title, which is
/// exactly what Calibre does for a format it has no metadata reader for.
const IMPORTABLE: &[&str] = &[
    "epub", "pdf", "mobi", "azw", "azw3", "docx", "txt", "cbz", "cbr", "fb2", "fbz", "rtf", "html",
    "htm", "odt", "lit", "pdb", "prc", "snb", "tcr",
];

/// Calibre's `PATH_LIMIT` for a single path component on this platform.
#[cfg(windows)]
const PATH_LIMIT: usize = 40;
#[cfg(not(windows))]
const PATH_LIMIT: usize = 100;

/// Calibre's `pubdate` for "no publication date".
const UNDEFINED_DATE: &str = "0101-01-01 00:00:00+00:00";

/// Calibre waits this long for a lock held by another process.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

const COVER_FILE: &str = "cover.jpg";
const OPF_FILE: &str = "metadata.opf";

/// True when the file name carries a format the importer accepts.
pub fn is_importable(path: &Path) -> bool {
    extension(path).is_some_and(|ext| IMPORTABLE.contains(&ext.as_str()))
}

/// True for `Book.fb2.zip`, which [`extension`] reports as `fb2`.
fn is_fb2_zip(path: &Path) -> bool {
    path.file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .is_some_and(|name| name.ends_with(".fb2.zip"))
}

/// Lower-case extension, with `kepub.epub` treated as `epub`.
fn extension(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    // `Book.fb2.zip` is an FB2 in an archive: it goes into the library as the
    // FB2 it holds, which is the format Calibre stores for such a file.
    if name.ends_with(".fb2.zip") {
        return Some("fb2".to_string());
    }
    let ext = name.rsplit('.').next()?;
    if ext.is_empty() || !name.contains('.') {
        return None;
    }
    Some(ext.to_string())
}

/// What happened to one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportKind {
    /// A new book record was created.
    Added,
    /// The book was already there and the format was added to that record.
    Merged,
    /// The book and this format were both already there; nothing changed.
    Duplicate,
}

/// One file the importer looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedBook {
    /// What the user recognises: the file name without its extension.
    pub name: String,
    /// The title stored in the library.
    pub title: String,
    /// Book id in `metadata.db`.
    pub id: i64,
    pub kind: ImportKind,
}

impl ImportedBook {
    pub fn message(&self) -> String {
        match self.kind {
            ImportKind::Added => format!("Imported \"{}\"", self.name),
            ImportKind::Merged => format!(
                "Added a new format to \"{}\" (already in the library)",
                self.name
            ),
            ImportKind::Duplicate => format!("\"{}\" is already in the library", self.name),
        }
    }
}

/// Result of a batch import; the UI shows every outcome.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportSummary {
    pub imported: Vec<String>,
    pub merged: Vec<String>,
    pub duplicates: Vec<String>,
    pub failed: Vec<String>,
}

impl ImportSummary {
    /// True when nothing failed (duplicates are a normal outcome).
    pub fn is_clean(&self) -> bool {
        self.failed.is_empty()
    }

    /// True when nothing at all was written to the library.
    pub fn is_noop(&self) -> bool {
        self.imported.is_empty() && self.merged.is_empty()
    }

    /// One line for a toast or a TUI notification.
    pub fn message(&self) -> String {
        let mut parts = Vec::new();
        match self.imported.len() {
            0 => {}
            1 => parts.push(format!("Imported \"{}\"", self.imported[0])),
            n => parts.push(format!("Imported {n} books")),
        }
        match self.merged.len() {
            0 => {}
            1 => parts.push(format!("added a format to \"{}\"", self.merged[0])),
            n => parts.push(format!("added a format to {n} books")),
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
        let mut message = parts.join("; ");
        if let Some(first) = message.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        message
    }
}

/// An open library that Rulibre can write into.
pub struct Library {
    path: PathBuf,
    conn: Connection,
    /// Whether `books` has the `last_modified` column.
    ///
    /// Calibre added it in schema version 18; an older library still has
    /// everything else we write, so it is used rather than refused, and the one
    /// column it lacks is simply not written. Calibre adds the column itself the
    /// next time it opens such a library.
    has_last_modified: bool,
}

impl std::fmt::Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Library").field("path", &self.path).finish()
    }
}

impl Library {
    /// Opens `path` for importing, checking that it is a library we understand.
    ///
    /// A library written by a newer Calibre (a higher `user_version`) is
    /// refused rather than guessed at, and a directory that is not a library at
    /// all is refused before anything is written.
    pub fn open(path: &Path) -> Result<Self, String> {
        let db = path.join("metadata.db");
        if !path.is_dir() {
            return Err(format!(
                "Library folder not found: {} (expected a folder with metadata.db)",
                path.display()
            ));
        }
        if !db.is_file() {
            return Err(format!(
                "Not a Calibre library (no metadata.db in {}). Use \"Create library\" to start an empty one.",
                path.display()
            ));
        }

        let conn =
            Connection::open(&db).map_err(|e| format!("Cannot open {}: {e}", db.display()))?;
        conn.busy_timeout(BUSY_TIMEOUT)
            .map_err(|e| format!("Cannot configure {}: {e}", db.display()))?;
        sqlfn::register(&conn).map_err(|e| format!("Cannot prepare {}: {e}", db.display()))?;

        let version = schema::user_version(&conn)
            .map_err(|e| format!("{} is not a Calibre database: {e}", db.display()))?;
        if version == 0 {
            return Err(format!(
                "{} has no Calibre schema (user_version 0)",
                db.display()
            ));
        }
        if version > schema::SCHEMA_VERSION {
            return Err(format!(
                "This library was written by a newer Calibre (schema {version}, Rulibre understands {})",
                schema::SCHEMA_VERSION
            ));
        }
        let missing = schema::missing_tables(&conn)
            .map_err(|e| format!("Cannot read the schema of {}: {e}", db.display()))?;
        if !missing.is_empty() {
            return Err(format!(
                "{} is not a Calibre library: missing table(s) {}",
                db.display(),
                missing.join(", ")
            ));
        }

        let has_last_modified = has_column(&conn, "books", "last_modified")?;
        Ok(Self {
            path: path.to_path_buf(),
            conn,
            has_last_modified,
        })
    }

    /// Creates an empty Calibre library in `path`.
    ///
    /// The directory is created if needed. An existing `metadata.db` is never
    /// overwritten — that would be data loss — so pointing at a library by
    /// mistake is an error, not a wipe.
    pub fn create(path: &Path) -> Result<Self, String> {
        let db = path.join("metadata.db");
        if db.exists() {
            return Err(format!(
                "{} already has a metadata.db — open it instead of creating a new library",
                path.display()
            ));
        }
        fs::create_dir_all(path).map_err(|e| format!("Cannot create {}: {e}", path.display()))?;

        let conn =
            Connection::open(&db).map_err(|e| format!("Cannot create {}: {e}", db.display()))?;
        conn.busy_timeout(BUSY_TIMEOUT)
            .map_err(|e| format!("Cannot configure {}: {e}", db.display()))?;
        sqlfn::register(&conn).map_err(|e| format!("Cannot prepare {}: {e}", db.display()))?;
        conn.execute_batch("BEGIN IMMEDIATE")
            .map_err(|e| format!("Cannot write to {}: {e}", db.display()))?;
        let created = schema::create(&conn)
            .and_then(|()| schema::seed_library_rows(&conn, &uuid::random()))
            .and_then(|()| conn.execute_batch("COMMIT"));
        if let Err(err) = created {
            let _ = conn.execute_batch("ROLLBACK");
            drop(conn);
            // The half-written file is ours and worthless: remove it so a retry
            // starts clean instead of tripping over a broken database.
            let _ = fs::remove_file(&db);
            return Err(format!(
                "Cannot create a library in {}: {err}",
                path.display()
            ));
        }

        Ok(Self {
            path: path.to_path_buf(),
            conn,
            has_last_modified: true,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Imports one file, all or nothing.
    pub fn import(&mut self, file: &Path) -> Result<ImportedBook, String> {
        if !file.is_file() {
            return Err(format!("Not a file: {}", file.display()));
        }
        if !is_importable(file) {
            return Err(format!(
                "Unsupported format: {}",
                file.file_name().unwrap_or_default().to_string_lossy()
            ));
        }

        let format = extension(file)
            .ok_or_else(|| format!("Unsupported format: {}", file.display()))?
            .to_uppercase();
        // The name the user knows the file by, not the temp file an `.fb2.zip`
        // is unpacked to.
        let name = bookfile::book_name(file);
        // An `.fb2.zip` goes into the library as the FB2 inside it, the way
        // Calibre stores one: a ZIP would not open on a reader. One we cannot
        // unpack is refused rather than stored as a ZIP named `.fb2`.
        // A `.fb2` that is a ZIP inside (a common mislabel) is unpacked too.
        let unpacked = if is_fb2_zip(file) || (format == "FB2" && starts_with_zip(file)) {
            Some(TempFile(bookfile::unpack_fb2_zip(file)?))
        } else {
            None
        };
        let source = unpacked.as_ref().map_or(file, |temp| temp.0.as_path());
        // Read from the unpacked FB2 when there is one, so a big book is
        // inflated once, not once for metadata and again for the copy.
        let metadata = bookfile::read_named(source, file);

        // Nothing is written until the whole book fits in a transaction.
        self.conn
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(|e| format!("The library is busy (is Calibre open?): {e}"))?;

        self.finish_import(source, &name, &format, &metadata)
    }

    /// The transactional half of [`Library::import`], from the begin to the
    /// commit.
    fn finish_import(
        &mut self,
        source: &Path,
        name: &str,
        format: &str,
        metadata: &BookMetadata,
    ) -> Result<ImportedBook, String> {
        match self.write_book(source, name, format, metadata) {
            Ok(written) => {
                if let Err(err) = self.conn.execute_batch("COMMIT") {
                    // The files are already on disk; the rows are not. Take the
                    // files back out so the library stays consistent. The book
                    // directory is known here, since the rolled-back row can no
                    // longer be looked up.
                    let _ = self.conn.execute_batch("ROLLBACK");
                    written.undo();
                    return Err(format!("Cannot save to the library: {err}"));
                }
                Ok(written.book)
            }
            Err(err) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(err)
            }
        }
    }

    /// Imports several files, reporting each outcome. One bad file never
    /// aborts the rest of a drop.
    pub fn import_all(&mut self, files: &[PathBuf]) -> ImportSummary {
        let mut summary = ImportSummary::default();
        for file in files {
            match self.import(file) {
                Ok(book) => match book.kind {
                    ImportKind::Added => summary.imported.push(book.name),
                    ImportKind::Merged => summary.merged.push(book.name),
                    ImportKind::Duplicate => summary.duplicates.push(book.name),
                },
                Err(reason) => summary.failed.push(format!(
                    "{}: {reason}",
                    file.file_name().unwrap_or_default().to_string_lossy()
                )),
            }
        }
        summary
    }

    /// The body of an import, inside the transaction.
    fn write_book(
        &self,
        file: &Path,
        name: &str,
        format: &str,
        metadata: &BookMetadata,
    ) -> Result<Written, String> {
        let name = name.to_string();

        // An existing record for the same book: add the format to it, or report
        // it as a duplicate. This is Calibre's automerge, restricted to the
        // unambiguous case (same title and same authors).
        if let Some(existing) = self.find_existing(metadata)? {
            return self.merge_into(existing, file, format, &name);
        }

        let id = self.next_book_id()?;
        let authors = metadata.authors.clone();
        let author_sort = text::authors_sort(&authors);
        let language = metadata.language.clone();
        let title_sort = text::title_sort(&metadata.title, language.as_deref());
        let series_index = self.series_index(metadata)?;
        let dir = self.book_dir(id, &metadata.title, &authors);
        let file_name = self.book_file_name(&metadata.title, &authors, format);

        // `books.uuid` must stay unique: Calibre matches books on devices and
        // in the content server by it. Two editions of one exported EPUB carry
        // the same UUID, so the file's UUID is only kept while no other book
        // has it. Decided before any file is written, so a failed lookup
        // leaves nothing to clean up. Compared in lower case, as Calibre
        // writes UUIDs.
        let declared = metadata
            .identifiers
            .iter()
            .find(|(kind, _)| kind == "uuid")
            .map(|(_, value)| value.to_ascii_lowercase());
        let uuid = match declared {
            Some(declared) if !self.uuid_in_use(&declared, id)? => declared,
            _ => uuid::random(),
        };

        // Files first: a failed copy leaves only an empty-ish directory, which
        // the rollback path removes. The database never references a file that
        // is not there.
        let book_dir = self.path.join(&dir);
        // The folder is ours to remove on a rollback only if this import made
        // it. One already there belongs to no record the library knows (a
        // leftover from a restore or a sync), and may hold the only copy.
        if book_dir.exists() {
            return Err(format!(
                "{dir} is already in the library folder but not in the library"
            ));
        }
        let copy_result = fs::create_dir_all(&book_dir)
            .map_err(|e| format!("Cannot create {}: {e}", book_dir.display()))
            .and_then(|()| {
                fs::copy(
                    file,
                    book_dir.join(format!("{file_name}.{}", format.to_lowercase())),
                )
                .map_err(|e| format!("Cannot copy {}: {e}", file.display()))
            })
            .and_then(|size| {
                if let Some(cover) = &metadata.cover {
                    fs::write(book_dir.join(COVER_FILE), cover)
                        .map_err(|e| format!("Cannot write the cover: {e}"))?;
                }
                Ok(size)
            });
        let size = match copy_result {
            Ok(size) => size,
            Err(err) => {
                remove_book_dir(&book_dir);
                return Err(err);
            }
        };

        let timestamp = now(&self.conn);
        let insert = self.insert_rows(
            id,
            &dir,
            metadata,
            &author_sort,
            &title_sort,
            series_index,
            format,
            &file_name,
            size,
            metadata.cover.is_some(),
        );
        if let Err(err) = insert {
            remove_book_dir(&book_dir);
            return Err(err);
        }

        // `books_insert_trg` fills `sort` and `uuid` with the *trigger's*
        // language rules and a random UUID. Our values are better (the book's
        // own language for sorting, the UUID the EPUB declares), and an UPDATE
        // of these columns does not re-fire the trigger.
        if let Err(err) = self.conn.execute(
            "UPDATE books SET sort = ?1, uuid = ?2 WHERE id = ?3",
            params![title_sort, uuid, id],
        ) {
            remove_book_dir(&book_dir);
            return Err(format!("Cannot finish the book record: {err}"));
        }

        // The OPF is a backup copy; a failure to write it must not fail the
        // import (Calibre regenerates it from the database on demand).
        let opf = opf::render(&opf::OpfBook {
            id,
            title: &metadata.title,
            title_sort: &title_sort,
            authors: &authors,
            author_sort: &author_sort,
            uuid: &uuid,
            timestamp: &timestamp,
            meta: metadata,
            language: language.as_deref(),
        });
        let _ = fs::write(book_dir.join(OPF_FILE), opf);

        Ok(Written {
            book: ImportedBook {
                name,
                title: metadata.title.clone(),
                id,
                kind: ImportKind::Added,
            },
            new_dir: Some(book_dir),
            new_file: None,
        })
    }

    /// Inserts the `books` row and every link row for a new book.
    #[allow(clippy::too_many_arguments)]
    fn insert_rows(
        &self,
        id: i64,
        dir: &str,
        metadata: &BookMetadata,
        author_sort: &str,
        title_sort: &str,
        series_index: f64,
        format: &str,
        file_name: &str,
        size: u64,
        has_cover: bool,
    ) -> Result<(), String> {
        let pubdate = metadata
            .pubdate
            .as_ref()
            .map(|date| format!("{date} 00:00:00+00:00"))
            .unwrap_or_else(|| UNDEFINED_DATE.to_string());
        let timestamp = now(&self.conn);
        let db_err = |e: rusqlite::Error| format!("Cannot write the book record: {e}");

        let mut columns = String::from(
            "id, title, sort, timestamp, pubdate, series_index, author_sort, path, uuid, has_cover",
        );
        let mut placeholders = String::from("?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, '', ?9");
        let mut values: Vec<rusqlite::types::Value> = vec![
            id.into(),
            metadata.title.clone().into(),
            title_sort.to_string().into(),
            timestamp.clone().into(),
            pubdate.into(),
            series_index.into(),
            author_sort.to_string().into(),
            dir.to_string().into(),
            i64::from(has_cover).into(),
        ];
        if self.has_last_modified {
            columns.push_str(", last_modified");
            placeholders.push_str(", ?10");
            values.push(timestamp.into());
        }
        self.conn
            .execute(
                &format!("INSERT INTO books ({columns}) VALUES ({placeholders})"),
                rusqlite::params_from_iter(values),
            )
            .map_err(db_err)?;

        for author in &metadata.authors {
            let author_id =
                self.ensure_item("authors", author, Some(&text::author_sort(author)))?;
            self.conn
                .execute(
                    "INSERT OR IGNORE INTO books_authors_link (book, author) VALUES (?1, ?2)",
                    params![id, author_id],
                )
                .map_err(db_err)?;
        }

        self.conn
            .execute(
                "INSERT INTO data (book, format, uncompressed_size, name) VALUES (?1, ?2, ?3, ?4)",
                params![id, format, size as i64, file_name],
            )
            .map_err(db_err)?;

        if let Some(language) = &metadata.language {
            let language_id = self.ensure_item_with("languages", "lang_code", language, None)?;
            self.conn
                .execute(
                    "INSERT OR IGNORE INTO books_languages_link (book, lang_code, item_order) \
                     VALUES (?1, ?2, 0)",
                    params![id, language_id],
                )
                .map_err(db_err)?;
        }
        if let Some(series) = &metadata.series {
            let sort = text::title_sort(series, metadata.language.as_deref());
            let series_id = self.ensure_item("series", series, Some(&sort))?;
            self.conn
                .execute(
                    "INSERT OR IGNORE INTO books_series_link (book, series) VALUES (?1, ?2)",
                    params![id, series_id],
                )
                .map_err(db_err)?;
        }
        if let Some(publisher) = &metadata.publisher {
            let publisher_id = self.ensure_item("publishers", publisher, None)?;
            self.conn
                .execute(
                    "INSERT OR IGNORE INTO books_publishers_link (book, publisher) VALUES (?1, ?2)",
                    params![id, publisher_id],
                )
                .map_err(db_err)?;
        }
        for tag in &metadata.tags {
            let tag_id = self.ensure_item("tags", tag, None)?;
            self.conn
                .execute(
                    "INSERT OR IGNORE INTO books_tags_link (book, tag) VALUES (?1, ?2)",
                    params![id, tag_id],
                )
                .map_err(db_err)?;
        }
        if let Some(description) = &metadata.description {
            self.conn
                .execute(
                    "INSERT OR REPLACE INTO comments (book, text) VALUES (?1, ?2)",
                    params![id, description],
                )
                .map_err(db_err)?;
        }
        for (kind, value) in &metadata.identifiers {
            if kind == "uuid" {
                continue;
            }
            self.conn
                .execute(
                    "INSERT OR IGNORE INTO identifiers (book, type, val) VALUES (?1, ?2, ?3)",
                    params![id, kind, value],
                )
                .map_err(db_err)?;
        }
        Ok(())
    }

    /// Id of a row in a lookup table, inserting it when it is new.
    ///
    /// `sort` is only written on insert; an existing row keeps the sort string
    /// the user may have set by hand in Calibre.
    fn ensure_item(&self, table: &str, name: &str, sort: Option<&str>) -> Result<i64, String> {
        self.ensure_item_with(table, "name", name, sort)
    }

    /// Like [`Self::ensure_item`] for a lookup table whose value column is not
    /// called `name` (`languages` uses `lang_code`).
    fn ensure_item_with(
        &self,
        table: &str,
        column: &str,
        name: &str,
        sort: Option<&str>,
    ) -> Result<i64, String> {
        let found: Option<i64> = self
            .conn
            .query_row(
                &format!("SELECT id FROM {table} WHERE {column} = ?1"),
                params![name],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Cannot read {table}: {e}"))?;
        if let Some(id) = found {
            return Ok(id);
        }
        let inserted = match sort {
            Some(sort) => self.conn.execute(
                &format!("INSERT INTO {table} ({column}, sort) VALUES (?1, ?2)"),
                params![name, sort],
            ),
            // `languages` has no `sort` column; its value column is `lang_code`.
            None => self.conn.execute(
                &format!("INSERT INTO {table} ({column}) VALUES (?1)"),
                params![name],
            ),
        };
        inserted.map_err(|e| format!("Cannot add {name} to {table}: {e}"))?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The next series number for a book joining an existing series.
    ///
    /// Calibre does the same when a book arrives without a series index: it
    /// appends the book after the last one in that series.
    fn series_index(&self, metadata: &BookMetadata) -> Result<f64, String> {
        if let Some(index) = metadata.series_index.filter(|index| *index > 0.0) {
            return Ok(index);
        }
        let Some(series) = &metadata.series else {
            return Ok(1.0);
        };
        let max: Option<f64> = self
            .conn
            .query_row(
                "SELECT MAX(b.series_index) FROM books b \
                 JOIN books_series_link l ON l.book = b.id \
                 JOIN series s ON s.id = l.series WHERE s.name = ?1",
                params![series],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Cannot read the series: {e}"))?
            .flatten();
        Ok(max.map_or(1.0, |value| value + 1.0))
    }

    /// The next book id, so the directory name can carry it.
    ///
    /// `books.id` is `AUTOINCREMENT`, so Calibre never hands out an id twice:
    /// SQLite remembers the highest id ever used in `sqlite_sequence`, which
    /// stays above `MAX(id)` once the newest book is deleted (Calibre keeps it
    /// in its trash, by id). The id is read before the insert, since the
    /// directory name needs it, so it has to follow the same rule.
    fn next_book_id(&self) -> Result<i64, String> {
        let max: Option<i64> = self
            .conn
            .query_row("SELECT MAX(id) FROM books", [], |row| row.get(0))
            .map_err(|e| format!("Cannot read the library: {e}"))?;
        // No `sqlite_sequence` table, or no row for `books`, means no id has
        // been used yet beyond what `MAX(id)` shows. Any other failure is an
        // error: guessing could hand out an id Calibre still holds.
        let read_err = |e: rusqlite::Error| format!("Cannot read the library: {e}");
        let has_sequence: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master \
                 WHERE type = 'table' AND name = 'sqlite_sequence')",
                [],
                |row| row.get(0),
            )
            .map_err(read_err)?;
        let seq: Option<i64> = if has_sequence {
            self.conn
                .query_row(
                    "SELECT seq FROM sqlite_sequence WHERE name = 'books'",
                    [],
                    |row| row.get(0),
                )
                .optional()
                .map_err(read_err)?
        } else {
            None
        };
        Ok(max.unwrap_or(0).max(seq.unwrap_or(0)) + 1)
    }

    /// True when a book other than `id` already has `uuid`.
    fn uuid_in_use(&self, uuid: &str, id: i64) -> Result<bool, String> {
        self.conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM books WHERE lower(uuid) = ?1 AND id != ?2)",
                params![uuid, id],
                |row| row.get(0),
            )
            .map_err(|e| format!("Cannot read the library: {e}"))
    }

    /// `{author}/{title} ({id})`, with Calibre's sanising and length limits.
    fn book_dir(&self, id: i64, title: &str, authors: &[String]) -> String {
        let suffix = format!(" ({id})");
        let limit = PATH_LIMIT
            .saturating_sub(suffix.len() / 2)
            .saturating_sub(2);
        let author = authors
            .first()
            .map(|a| text::sanitize_component(a, limit))
            .unwrap_or_else(|| "Unknown".to_string());
        let author = text::avoid_reserved_name(author);
        let title = text::sanitize_component(title, limit);
        format!("{author}/{title}{suffix}")
    }

    /// `Title - Author`, the file name Calibre gives a format inside its folder.
    fn book_file_name(&self, title: &str, authors: &[String], format: &str) -> String {
        // Calibre keeps at least 14 characters of extension room.
        let ext_len = (format.len() + 1).max(14);
        let limit = PATH_LIMIT.saturating_sub(ext_len).saturating_sub(2) / 2;
        let author = authors
            .first()
            .map(|a| text::sanitize_component(a, limit))
            .unwrap_or_else(|| "Unknown".to_string());
        let title = text::sanitize_component(title, limit);
        format!("{title} - {author}")
    }

    /// A book record with the same title and the same authors, if there is one.
    fn find_existing(&self, metadata: &BookMetadata) -> Result<Option<ExistingBook>, String> {
        let wanted = text::fuzzy_title(&metadata.title);
        if wanted.is_empty() {
            return Ok(None);
        }
        let mut stmt = self
            .conn
            .prepare("SELECT id, title, path FROM books")
            .map_err(|e| format!("Cannot read the library: {e}"))?;
        let candidates = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| format!("Cannot read the library: {e}"))?;

        let wanted_authors = sorted_authors(&metadata.authors);
        for candidate in candidates {
            let (id, title, path) =
                candidate.map_err(|e| format!("Cannot read the library: {e}"))?;
            if text::fuzzy_title(&title) != wanted {
                continue;
            }
            let existing_authors = self.book_authors(id)?;
            if sorted_authors(&existing_authors) == wanted_authors {
                return Ok(Some(ExistingBook { id, path }));
            }
        }
        Ok(None)
    }

    fn book_authors(&self, book: i64) -> Result<Vec<String>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT a.name FROM authors a JOIN books_authors_link l ON l.author = a.id \
                 WHERE l.book = ?1",
            )
            .map_err(|e| format!("Cannot read the authors: {e}"))?;
        let names = stmt
            .query_map(params![book], |row| row.get::<_, String>(0))
            .map_err(|e| format!("Cannot read the authors: {e}"))?;
        names
            .collect::<rusqlite::Result<Vec<String>>>()
            .map_err(|e| format!("Cannot read the authors: {e}"))
    }

    /// Adds a format to an existing book record, or reports a duplicate.
    fn merge_into(
        &self,
        existing: ExistingBook,
        file: &Path,
        format: &str,
        name: &str,
    ) -> Result<Written, String> {
        let title: String = self
            .conn
            .query_row(
                "SELECT title FROM books WHERE id = ?1",
                params![existing.id],
                |row| row.get(0),
            )
            .map_err(|e| format!("Cannot read the book: {e}"))?;

        let already: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM data WHERE book = ?1 AND format = ?2",
                params![existing.id, format],
                |row| row.get(0),
            )
            .map_err(|e| format!("Cannot read the formats: {e}"))?;
        if already > 0 {
            return Ok(Written {
                book: ImportedBook {
                    name: name.to_string(),
                    title,
                    id: existing.id,
                    kind: ImportKind::Duplicate,
                },
                new_dir: None,
                new_file: None,
            });
        }

        // Keep Calibre's naming: the file is named after the record it lands in,
        // not after the file the user dropped.
        let authors = self.book_authors(existing.id)?;
        let file_name = self.book_file_name(&title, &authors, format);
        let dir = self.path.join(&existing.path);
        let dest = dir.join(format!("{file_name}.{}", format.to_lowercase()));
        fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
        // A file already at that name has no `data` row (the format is new
        // to the record), so the library does not know it, but it is not ours:
        // overwriting it, or removing it on a rollback, could lose the only
        // copy. Refuse instead and let the user look.
        if dest.exists() {
            return Err(format!(
                "{} is already in the book's folder but not in the library",
                dest.file_name().unwrap_or_default().to_string_lossy()
            ));
        }
        let size = match fs::copy(file, &dest) {
            Ok(size) => size,
            Err(e) => {
                // A copy that failed half-way leaves a cut file behind.
                let _ = fs::remove_file(&dest);
                return Err(format!("Cannot copy {}: {e}", file.display()));
            }
        };
        let written = self.conn.execute(
            "INSERT INTO data (book, format, uncompressed_size, name) VALUES (?1, ?2, ?3, ?4)",
            params![existing.id, format, size as i64, file_name],
        );
        if let Err(err) = written {
            let _ = fs::remove_file(&dest);
            return Err(format!("Cannot record the new format: {err}"));
        }
        if self.has_last_modified {
            let _ = self.conn.execute(
                "UPDATE books SET last_modified = ?1 WHERE id = ?2",
                params![now(&self.conn), existing.id],
            );
        }

        Ok(Written {
            book: ImportedBook {
                name: name.to_string(),
                title,
                id: existing.id,
                kind: ImportKind::Merged,
            },
            new_dir: None,
            // The record's own folder is untouched; only the new file is ours.
            new_file: Some(dest),
        })
    }
}

/// True when `table` has a column called `column`.
fn has_column(conn: &Connection, table: &str, column: &str) -> Result<bool, String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|e| format!("Cannot read the {table} schema: {e}"))?;
    let names = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|e| format!("Cannot read the {table} schema: {e}"))?;
    for name in names {
        if name.map_err(|e| format!("Cannot read the {table} schema: {e}"))? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Removes a book directory, and its author directory when that is left empty.
///
/// Used on the failure path only: a half-written book must not leave a folder
/// (or an empty author folder) behind for the next scan to trip over.
fn remove_book_dir(book_dir: &Path) {
    let _ = fs::remove_dir_all(book_dir);
    if let Some(parent) = book_dir.parent()
        && fs::read_dir(parent).is_ok_and(|mut entries| entries.next().is_none())
    {
        let _ = fs::remove_dir(parent);
    }
}

/// True when the file begins with a ZIP local header.
fn starts_with_zip(path: &Path) -> bool {
    let mut head = [0u8; 4];
    fs::File::open(path)
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut head))
        .is_ok()
        && head == *b"PK\x03\x04"
}

/// The FB2 unpacked from an `.fb2.zip`, removed when the import is done with
/// it — on every path, including a library too busy to start the transaction.
struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// A book the importer just wrote, plus the files that are now on disk.
///
/// The files are carried out of the transaction so the caller can undo the copy
/// if the commit itself fails: the rows are gone by then, so the library can no
/// longer tell us what to remove.
struct Written {
    book: ImportedBook,
    /// The whole book folder, for a newly created record.
    new_dir: Option<PathBuf>,
    /// A single format file, for a format added to an existing record.
    new_file: Option<PathBuf>,
}

impl Written {
    /// Removes what this import put on disk, leaving an existing record intact.
    fn undo(&self) {
        if let Some(dir) = &self.new_dir {
            remove_book_dir(dir);
        } else if let Some(file) = &self.new_file {
            let _ = fs::remove_file(file);
        }
    }
}

struct ExistingBook {
    id: i64,
    path: String,
}

/// Authors compared as a case-insensitive set, so "A & B" matches "B & A".
fn sorted_authors(authors: &[String]) -> Vec<String> {
    let mut sorted: Vec<String> = authors
        .iter()
        .map(|a| a.trim().to_lowercase())
        .filter(|a| !a.is_empty())
        .collect();
    sorted.sort();
    sorted.dedup();
    sorted
}

/// The timestamp format Calibre writes: UTC with microseconds.
///
/// Computed by the library connection itself, so no date crate is needed, no
/// second SQLite handle is opened, and the value always matches what a Calibre
/// library contains.
fn now(conn: &Connection) -> String {
    conn.query_row(
        "SELECT strftime('%Y-%m-%d %H:%M:%f', 'now') || '+00:00'",
        [],
        |row| row.get::<_, String>(0),
    )
    .unwrap_or_else(|_| "2000-01-01 00:00:00+00:00".to_string())
}

/// True when `path` is a directory Rulibre can create a library in.
pub fn can_create_library(path: &Path) -> bool {
    if path.join("metadata.db").exists() {
        return false;
    }
    if !path.exists() {
        return true;
    }
    if !path.is_dir() {
        return false;
    }
    // Only an empty folder (or one with nothing but dot-files) is safe to turn
    // into a library: anything else is a folder the user did not mean.
    fs::read_dir(path).is_ok_and(|entries| {
        entries
            .flatten()
            .all(|entry| entry.file_name().to_string_lossy().starts_with('.'))
    })
}
