# Rulibre (GUI)

A lightweight desktop replacement for Calibre: browse your existing Calibre library as a cover grid and send books to your e-reader. Built with Tauri 2 and Leptos.

## Install

Download the installer for your system from the [latest GitHub release](https://github.com/Glydric/Rulibre/releases/latest): `.dmg` for macOS, `.msi` or `.exe` for Windows, `.deb`, `.rpm` or `.AppImage` for Linux. Open the installer and install it like any other app. The macOS build isn't notarized: if macOS refuses to open it, go to **System Settings → Privacy & Security** and click **Open Anyway**.

Or install the binary from crates.io and launch it from a terminal (this doesn't create an app bundle or a menu entry):

```
cargo install rulibre-gui
rulibre-gui
```

- **macOS:** no extra dependencies.
- **Linux:** install the WebKitGTK development packages first (Debian/Ubuntu: `sudo apt install libwebkit2gtk-4.1-dev libxdo-dev libssl-dev librsvg2-dev`).
- **Windows:** needs the WebView2 runtime, which ships with Windows 10 and 11.

On first run you'll be asked for your library path — an existing Calibre library, or an empty folder to create a new one; it's saved to your system config directory and shared with the [`rulibre`](https://crates.io/crates/rulibre) TUI. Calibre itself is optional: Rulibre imports books and writes `metadata.db` on its own, and a library it creates opens in Calibre without complaints.

## Features

- Library as a cover grid or a sortable list (`G` switches between them)
- An always-visible search field (`/` or `⌘F`), plus format and author filters in the sidebar
- A details panel with the cover, metadata, tags and description (`Space` toggles it)
- Convert (`C`) with [kepubify](https://pgaskin.net/kepubify/) or Calibre's `ebook-convert`
- Send to a connected Kobo or Kindle (`T`), or drag a book onto the device card
- Import books into the library: drop EPUB, PDF, MOBI/AZW3, FB2 or CBZ files anywhere on the library view. Rulibre writes the library itself — the `{author}/{title (id)}/` folder, `metadata.db`, `cover.jpg` and `metadata.opf` — so **Calibre is not needed**. Metadata (title, authors, series, tags, publisher, date, language, cover) is read from the file for each of those formats
- Create a new, empty library from the setup screen ("Create library"), so Rulibre can be used with no Calibre installation at all
- Arrow-key navigation, `Esc` to clear filters or close panels
- Light and dark themes that follow the system

Covers come from each book folder's `cover.jpg`; books without one get a generated cover.

More details in the [project README](https://github.com/Glydric/Rulibre#readme).
