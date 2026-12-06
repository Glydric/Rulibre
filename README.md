<img src="assets/icon.svg" alt="" width="96" align="right" />

# Rulibre

I got tired of Calibre's old, complex interface and its heavy storage footprint. All I really needed was a way to browse my library and transfer books to my e-reader, so I built a lightweight, drop-in replacement that works with your existing Calibre library structure. I also added things I found lacking or too complicated to use in Calibre, like instant book search.

Rulibre comes in two flavours that share the same library code:

- **[TUI](#tui)** (`rulibre`) — a fast, keyboard-driven terminal app
- **[GUI](#gui)** (`rulibre-gui`) — a desktop app with a cover grid, built with Tauri and Leptos

![Rulibre TUI screenshot](assets/screenshot.png)

## Install

Prebuilt GUI installers for macOS (`.dmg`), Windows (`.msi`, `.exe`) and Linux (`.deb`, `.rpm`, `.AppImage`) are attached to each [GitHub release](https://github.com/Glydric/Rulibre/releases/latest).

Both versions are also on crates.io:

```
cargo install rulibre       # TUI
cargo install rulibre-gui   # GUI
```

The TUI is a single, dependency-free binary. The GUI needs the WebKitGTK development packages on Linux (Debian/Ubuntu: `sudo apt install libwebkit2gtk-4.1-dev libxdo-dev libssl-dev librsvg2-dev`) when built from source.

On first run, you'll be prompted for your library path: point Rulibre at an existing Calibre library, or at an empty folder to create a new one. The path is saved to your system default config path and shared by both versions.

**Calibre is optional.** Rulibre reads and writes the Calibre library format directly — it imports books, writes `metadata.db`, `cover.jpg` and `metadata.opf`, and can create an empty library from scratch. A library Rulibre writes opens in Calibre without complaints, and Rulibre can import into a library Calibre manages. Calibre is only needed if you want its conversion engine (`ebook-convert`) or its own editor.

### Uninstall

```
cargo uninstall rulibre rulibre-gui
```

## TUI

`rulibre` runs in your terminal: a book table on the left, a detail panel on the right, and every action one key away.

- Browse all books in your Calibre library sorted by author and title
- Search/filter with `/` across author, title, and format
- Detail panel showing metadata parsed from `metadata.opf` (title, author, publisher, date, language, series, tags, description, identifiers)
- Convert books between formats (`c` key) using [kepubify](https://pgaskin.net/kepubify/) or Calibre's `ebook-convert`
- Send books to a connected e-reader (`t` key) — auto-detects Kobo and Kindle mounts
- Import books into the library (`i` key): Rulibre copies the file in and writes `metadata.db` itself, so **Calibre does not have to be installed**
- Create a brand-new library in an empty folder (`ctrl-n` on the setup screen) — no Calibre needed to start from scratch
- Mouse support: click to select books, scroll both panels
- Keyboard focus switching between table and detail panels

## GUI

`rulibre-gui` is a native desktop window that shows your library the way a bookshelf would: covers first, details on demand.

- Library as a cover grid or a sortable list (`G` switches between them)
- An always-visible search field (`/` or `⌘F`), plus format and author filters in the sidebar
- A details panel with the cover, metadata, tags and description (`Space` toggles it)
- Convert (`C`) and send to e-reader (`T`); you can also drag a book onto the device card
- Import books by dropping EPUB/PDF/MOBI files on the library view — Rulibre writes the library itself, so Calibre is optional
- Arrow-key navigation, `Esc` to clear filters or close panels
- Light and dark themes that follow the system

Covers come from each book folder's `cover.jpg`. Books without one get a generated cover.

## What gets scanned

The scanner walks `{library}/{author}/{title (id)}/` directories and picks up book files by extension (EPUB, KEPUB, CBZ, PDF, etc.).

Excluded from scanning:
- `.caltrash/`, `.calnotes/`, `.DS_Store`, `downloaded/` (Calibre internal)
- `metadata.opf`, `cover.jpg` inside book folders

## Importing books

Rulibre writes the library itself, in the same layout Calibre uses: `{author_sort or author}/{title} ({id})/`, the book file named `Title - Author.ext`, plus `cover.jpg` and `metadata.opf`. One SQLite transaction per book, so a failed import rolls back and leaves nothing behind.

- **Metadata** comes from the file, for every format a reader has one in:

  | Format | Read from |
  |---|---|
  | EPUB / KEPUB | the OPF: title, authors, language, ISBN and other identifiers, series and index, tags, publisher, date, description, cover |
  | PDF | the `Info` dictionary: title, author, subject, keywords, creation date (UTF-16 hex strings included) |
  | MOBI / AZW / AZW3 | the Palm database and MOBI header plus the `EXTH` block: title, authors, publisher, description, ISBN, subjects, publication date, language, ASIN, cover |
  | FB2 / `.fb2.zip` | the `description` block: `title-info` (title, authors, genres, keywords, annotation, language, series, cover) and `publish-info` (publisher, year, ISBN). `windows-1251` and UTF-8 are both decoded |
  | CBZ | `ComicInfo.xml` (title, series and number, writer, publisher, summary, year, language, genres); the first page becomes the cover |

  Anything unreadable falls back to the file name as the title and `Unknown` as the author, the same way Calibre does. DRM in a MOBI/AZW3 file does not stop metadata being read — the header is never encrypted, only the text is — but the book itself is copied as it is.
- **Duplicates**: a book with the same title and authors is recognised. A format it does not have yet is added to that record; the same format twice is reported as already present and nothing is written.
- **Safety**: a library written by a newer Calibre (a higher schema version) is refused rather than half-understood, and an existing `metadata.db` is never overwritten.
- **Calibre open at the same time** is fine: the write takes `BEGIN IMMEDIATE` with Calibre's 10-second busy timeout, so it waits for Calibre's lock instead of breaking it.

The library format is a fact of the ecosystem, not creative work — the schema, the SQL functions the triggers call and the path rules are reimplemented here from the specification. No Calibre (GPLv3) code is part of Rulibre, which stays MIT.

## Book conversion

Select a book and press `c` (TUI) or `C` (GUI) to convert it to another format. Conversion options are shown based on which tools are installed:

- **kepubify** — used for EPUB → KEPUB conversion. Install from [pgaskin.net/kepubify](https://pgaskin.net/kepubify/)
- **ebook-convert** (Calibre) — used for all other conversions (EPUB, PDF, MOBI, AZW3, KEPUB, DOCX, TXT). Included with [Calibre](https://calibre-ebook.com/)

Only formats you don't already have are offered. If neither tool is installed, the convert dialog will let you know.

## Build from source

The workspace has three crates:

- `crates/rulibre-core` — library scanning, metadata, conversion and device transfer
- `crates/rulibre` — the ratatui TUI
- `crates/rulibre-gui` — the Tauri 2 + Leptos GUI

### TUI

```
cargo install --path crates/rulibre
```

Or run directly from a checkout:

```
cargo run -p rulibre
```

### GUI

Prerequisites:

```
rustup target add wasm32-unknown-unknown
cargo install --locked trunk
cargo install --locked tauri-cli --version "^2"
```

Development build:

```
cd crates/rulibre-gui
cargo tauri dev
```

Release build:

```
cd crates/rulibre-gui
cargo tauri build
```

## Releasing

Two GitHub workflows handle this:

- **[CI](.github/workflows/ci.yml)** runs on every pull request into `dev` or `main`. It checks that all versions match, runs `cargo fmt --check`, type-checks the TUI and GUI (native and wasm) and runs the tests. It doesn't produce release builds and never publishes.
- **[Release](.github/workflows/release.yml)** runs when a pull request is merged into `main`. If `v<version>` doesn't exist yet, it publishes `rulibre-core`, `rulibre` and `rulibre-gui` to crates.io, then creates the `v<version>` tag and GitHub release.

To release, bump `version` in the root `Cargo.toml` (both `workspace.package` and the `rulibre-core` entry in `workspace.dependencies`) and in `crates/rulibre-gui/tauri.conf.json`, and merge that into `main`. Merging without a version bump only builds. Publishing needs a `CARGO_REGISTRY_TOKEN` repository secret.

## Extra tools

A diagnostic binary is included for checking unrecognized metadata tags:

```
cargo run --bin scan_metadata -- /path/to/calibre/library
```
