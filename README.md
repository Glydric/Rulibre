# Rulibre

I got tired of Calibre's old, complex interface and its heavy storage footprint. All I really needed was a way to browse my library and transfer books to my e-reader, so I built a lightweight, drop-in replacement that works with your existing Calibre library structure. I also added things I found lacking or too complicated to use in Calibre, like instant book search.

![Rulibre screenshot](assets/screenshot.png)

## Install

The easiest way to get Rulibre is from [crates.io](https://crates.io/crates/rulibre):

```
cargo install rulibre
rulibre
```

This installs the **TUI** (terminal) version — a single, dependency-free binary.

The **GUI** (desktop) version is published too:

```
cargo install rulibre-gui
rulibre-gui
```

On Linux it needs the WebKitGTK development packages first (Debian/Ubuntu: `sudo apt install libwebkit2gtk-4.1-dev libxdo-dev libssl-dev librsvg2-dev`). The GUI is not built for Windows yet.

On first run, you'll be prompted for your Calibre library path. The path is saved to your system default config path.

### Uninstall

```
cargo uninstall rulibre rulibre-gui
```

## Features

- Browse all books in your Calibre library sorted by author and title
- Search/filter with `/` across author, title, and format
- Detail panel showing metadata parsed from `metadata.opf` (title, author, publisher, date, language, series, tags, description, identifiers)
- Convert books between formats (`c` key) using [kepubify](https://pgaskin.net/kepubify/) or Calibre's `ebook-convert`
- Send books to a connected e-reader (`t` key) — auto-detects Kobo and Kindle mounts
- Mouse support: click to select books, scroll both panels
- Keyboard focus switching between table and detail panels

## What gets scanned

The scanner walks `{library}/{author}/{title (id)}/` directories and picks up book files by extension (EPUB, KEPUB, CBZ, PDF, etc.).

Excluded from scanning:
- `.caltrash/`, `.calnotes/`, `.DS_Store`, `downloaded/` (Calibre internal)
- `metadata.opf`, `cover.jpg` inside book folders

## Book conversion

Press `c` on a selected book to convert it to another format. Conversion options are shown based on which tools are installed:

- **kepubify** — used for EPUB → KEPUB conversion. Install from [pgaskin.net/kepubify](https://pgaskin.net/kepubify/)
- **ebook-convert** (Calibre) — used for all other conversions (EPUB, PDF, MOBI, AZW3, KEPUB, DOCX, TXT). Included with [Calibre](https://calibre-ebook.com/)

Only formats you don't already have are offered. If neither tool is installed, the convert dialog will let you know.

## Build from source

Rulibre ships two frontends from a single workspace:

- **TUI** — the ratatui terminal interface, published on crates.io
- **GUI** — Tauri 2 + Leptos desktop window, published on crates.io

### TUI

```
cargo install --path crates/rulibre
```

Or run directly from a checkout:

```
cargo run -p rulibre
```

### GUI

The desktop app shows your library as a cover grid or a sortable list, with:

- an always-visible search field (`/` or `⌘F`), plus format and author filters in the sidebar
- a details panel with the cover, metadata, tags and description (`Space` toggles it)
- convert (`C`) and send to e-reader (`T`); you can also drag a book onto the device card
- arrow-key navigation, `G` to switch between grid and list, `Esc` to clear filters or close panels
- light and dark themes that follow the system

Covers come from each book folder's `cover.jpg`. Books without one get a generated cover.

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

Bump `version` in the root `Cargo.toml` (both `workspace.package` and the `rulibre-core` entry in `workspace.dependencies`) and in `crates/rulibre-gui/tauri.conf.json`, commit, then push a matching tag:

```
git tag v0.1.3
git push origin v0.1.3
```

The [Release workflow](.github/workflows/release.yml) builds the TUI and GUI on Linux and macOS (TUI also on Windows), then publishes `rulibre-core`, `rulibre` and `rulibre-gui` to crates.io. It needs a `CARGO_REGISTRY_TOKEN` repository secret.

## Extra tools

A diagnostic binary is included for checking unrecognized metadata tags:

```
cargo run --bin scan_metadata -- /path/to/calibre/library
```
