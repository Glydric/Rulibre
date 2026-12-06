# Rulibre (TUI)

A lightweight, keyboard-driven terminal replacement for Calibre: browse your existing Calibre library and send books to your e-reader without opening Calibre.

![Rulibre TUI screenshot](https://raw.githubusercontent.com/Glydric/Rulibre/main/assets/screenshot.png)

## Install

```
cargo install rulibre
rulibre
```

On first run you'll be asked for your Calibre library path; it's saved to your system config directory.

## Features

- Browse all books sorted by author and title
- Search/filter with `/` across author, title, and format
- Detail panel with metadata from `metadata.opf` (title, author, publisher, date, language, series, tags, description, identifiers)
- Convert books between formats (`c`) using [kepubify](https://pgaskin.net/kepubify/) or Calibre's `ebook-convert`
- Send books to a connected e-reader (`t`) — auto-detects Kobo and Kindle mounts
- Import books into the library (`i`): Rulibre copies the file in and writes `metadata.db`, `cover.jpg` and `metadata.opf` itself, so **Calibre is not needed**. Metadata is read from the file for EPUB, PDF, MOBI/AZW/AZW3, FB2 (including `.fb2.zip`) and CBZ
- Create a new library in an empty folder (`ctrl-n` on the setup screen), so Rulibre works with no Calibre at all
- Mouse support: click to select books, scroll both panels

Prefer a desktop window with a cover grid? See [`rulibre-gui`](https://crates.io/crates/rulibre-gui).

More details in the [project README](https://github.com/Glydric/Rulibre#readme).
