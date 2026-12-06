//! Shared library for Rulibre: reading *and writing* a Calibre library.
//!
//! The crates above this one are the apps; everything they need to understand
//! the library on disk lives here.
//!
//! * [`scanner`] walks `{library}/{author}/{title (id)}/` and lists books.
//! * [`metadata`] parses a book folder's `metadata.opf`.
//! * [`importer`] writes a library: it reads metadata out of an EPUB or PDF,
//!   copies the file into place and updates `metadata.db`, `cover.jpg` and
//!   `metadata.opf`. **Calibre does not have to be installed** — Rulibre
//!   implements the library format itself, from its specification.
//! * [`converter`] and [`device`] shell out to the tools a conversion or a
//!   device transfer needs; those stay optional.
//!
//! The library format is a shared contract (Calibre, Rulibre and anything else
//! that wants to read the same folder), so the table names, the SQL functions
//! the triggers call and the path rules are reproduced faithfully. No Calibre
//! source is part of this crate: Calibre is GPLv3, Rulibre is MIT, and only the
//! format itself is shared.

pub mod config;
pub mod converter;
pub mod device;
pub mod importer;
pub mod metadata;
pub mod scanner;
