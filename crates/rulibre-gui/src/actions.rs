//! User actions shared by key bindings, buttons and menus.

use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlElement, ScrollIntoViewOptions, ScrollLogicalPosition};

use crate::ipc;
use crate::state::{AppState, ConvertTarget, Mode};
use crate::types::Book;

pub const SEARCH_INPUT_ID: &str = "library-search";

/// Loads the saved library on start, or shows setup when there is none.
pub fn bootstrap(state: AppState) {
    spawn_local(async move {
        if let Ok(Some(device)) = ipc::current_device().await {
            state.device.connected.set(Some(device));
        }
        match ipc::load_config().await {
            Ok(Some(config)) => open_library(state, config.library_path).await,
            Ok(None) => state.ui.mode.set(Mode::Setup),
            Err(err) => show_setup_error(state, err),
        }
    });
}

/// Scans `path` and switches to the library view; falls back to setup on failure.
pub async fn open_library(state: AppState, path: String) {
    state.library.loading.set(true);
    state.ui.mode.set(Mode::Library);
    let result = ipc::scan_library(path.clone()).await;
    state.library.loading.set(false);
    match result {
        Ok(books) => state.library.load(path, books),
        Err(err) => show_setup_error(state, err),
    }
}

fn show_setup_error(state: AppState, err: String) {
    state.setup.error.set(Some(err));
    state.ui.mode.set(Mode::Setup);
}

/// Validates, saves and opens the library typed (or dropped) on the setup screen.
pub fn submit_setup(state: AppState, input: String) {
    if state.setup.busy.get_untracked() {
        return;
    }
    state.setup.busy.set(true);
    state.setup.error.set(None);
    spawn_local(async move {
        let saved = match ipc::validate_library(input).await {
            Ok(path) => ipc::save_config(path.clone()).await.map(|()| path),
            Err(err) => Err(err),
        };
        state.setup.busy.set(false);
        match saved {
            Ok(path) => open_library(state, path).await,
            Err(err) => state.setup.error.set(Some(err)),
        }
    });
}

/// Imports book files dropped onto the library view.
///
/// Rulibre writes the library itself, so no Calibre installation is involved.
/// Anything that is not a book (a dropped folder, a cover image) is reported
/// and skipped, so a stray file never fails the whole drop.
pub fn import_dropped(state: AppState, paths: Vec<String>) {
    let Some(library_path) = state.library.path.get_untracked() else {
        state.ui.notify(Err("Open a library first.".to_string()));
        return;
    };
    if paths.is_empty() {
        return;
    }
    spawn_local(async move {
        match ipc::import_books(library_path.clone(), paths).await {
            Ok(outcome) => {
                state.ui.notify(if outcome.ok {
                    Ok(outcome.message)
                } else {
                    Err(outcome.message)
                });
                if outcome.changed {
                    refresh_library(state, library_path).await;
                }
            }
            Err(err) => state.ui.notify(Err(err)),
        }
    });
}

/// Turns the folder typed on the setup screen into a new, empty library.
pub fn create_library(state: AppState, input: String) {
    if state.setup.busy.get_untracked() {
        return;
    }
    state.setup.busy.set(true);
    state.setup.error.set(None);
    spawn_local(async move {
        let created = match ipc::create_library(input).await {
            Ok(path) => ipc::save_config(path.clone()).await.map(|()| path),
            Err(err) => Err(err),
        };
        state.setup.busy.set(false);
        match created {
            Ok(path) => open_library(state, path).await,
            Err(err) => state.setup.error.set(Some(err)),
        }
    });
}

/// Rescans the open library. The selection is tracked by book path, so it
/// survives the refresh without extra work.
async fn refresh_library(state: AppState, path: String) {
    match ipc::scan_library(path).await {
        Ok(books) => state.library.books.set(books),
        Err(err) => state.ui.notify(Err(err)),
    }
}

/// Opens the settings sheet with the library field prefilled with the current path.
pub fn open_settings(state: AppState) {
    let current = state.library.path.get_untracked().unwrap_or_default();
    state.setup.input.set(current);
    state.setup.error.set(None);
    state.ui.context_menu.set(None);
    state.ui.mode.set(Mode::Settings);
}

pub fn close_settings(state: AppState) {
    if state.setup.busy.get_untracked() {
        return;
    }
    state.setup.error.set(None);
    state.ui.mode.set(Mode::Library);
}

/// Loads `metadata.opf` for `book` unless it is already loaded.
pub fn load_detail(state: AppState, book: Book) {
    if state.detail.for_book(&book.path).is_some() {
        return;
    }
    spawn_local(async move {
        let meta = ipc::parse_metadata(book.path.clone()).await;
        let meta = meta.ok().flatten().unwrap_or_default();
        state.detail.loaded.set(Some((book.path, meta)));
    });
}

pub fn toggle_inspector(state: AppState) {
    state.ui.inspector_open.update(|open| *open = !*open);
}

pub fn show_inspector(state: AppState, book: &Book) {
    state.library.select(book);
    state.ui.inspector_open.set(true);
}

pub fn open_convert(state: AppState, book: Book) {
    let convert = state.convert;
    convert.book.set(Some(book.clone()));
    convert.targets.set(Vec::new());
    convert.selected.set(0);
    convert.error.set(None);
    convert.busy.set(true);
    state.ui.mode.set(Mode::Convert);
    spawn_local(async move {
        let result = fetch_targets(&book).await;
        convert.busy.set(false);
        match result {
            Ok(targets) => convert.targets.set(targets),
            Err(err) => convert.error.set(Some(err)),
        }
    });
}

async fn fetch_targets(book: &Book) -> Result<Vec<ConvertTarget>, String> {
    let (kepubify, calibre) = ipc::available_backends().await?;
    if !kepubify && !calibre {
        return Err(
            "No conversion tools found. Install kepubify or Calibre's ebook-convert.".into(),
        );
    }
    let targets = ipc::target_formats(book.formats.clone(), kepubify, calibre).await?;
    if targets.is_empty() {
        return Err("This book is already available in every supported format.".into());
    }
    let targets = targets
        .into_iter()
        .map(|(format, tool)| ConvertTarget { format, tool })
        .collect();
    Ok(targets)
}

pub fn close_convert(state: AppState) {
    if state.convert.busy.get_untracked() {
        return;
    }
    state.ui.mode.set(Mode::Library);
}

pub fn run_convert(state: AppState) {
    let convert = state.convert;
    if convert.busy.get_untracked() {
        return;
    }
    let (Some(book), Some(target)) = (convert.book.get_untracked(), convert.selected_target())
    else {
        return;
    };
    convert.busy.set(true);
    convert.error.set(None);
    spawn_local(async move {
        let result = ipc::convert_book(book.path.clone(), target.format).await;
        convert.busy.set(false);
        match result {
            Ok(ok) => {
                state.library.update_formats(&book.path, ok.new_formats);
                close_convert(state);
                state.ui.notify(Ok(ok.message));
            }
            Err(err) => convert.error.set(Some(err)),
        }
    });
}

pub fn send_to_device(state: AppState, book: Book) {
    let device = state.device;
    if device.connected.get_untracked().is_none() || device.sending.get_untracked().is_some() {
        return;
    }
    device.sending.set(Some(book.path.clone()));
    spawn_local(async move {
        let result = ipc::send_to_device(book.path, book.author).await;
        device.sending.set(None);
        state.ui.notify(result);
    });
}

/// Platform label for a ⌘/Ctrl shortcut, e.g. `⌘F` on macOS, `Ctrl F` elsewhere.
pub fn shortcut_label(key: &str) -> String {
    let mac = web_sys::window()
        .and_then(|w| w.navigator().platform().ok())
        .is_some_and(|p| p.starts_with("Mac"));
    if mac {
        format!("⌘{key}")
    } else {
        format!("Ctrl {key}")
    }
}

pub fn focus_search() {
    if let Some(input) = element_by_id(SEARCH_INPUT_ID) {
        let _ = input.focus();
    }
}

pub fn blur_active() {
    let active = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.active_element())
        .and_then(|el| el.dyn_into::<HtmlElement>().ok());
    if let Some(el) = active {
        let _ = el.blur();
    }
}

/// Scrolls the selected book into view once the DOM reflects the new selection.
pub fn reveal_selection() {
    spawn_local(async {
        gloo_timers::future::TimeoutFuture::new(0).await;
        let selected = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.query_selector(".library .is-selected").ok().flatten());
        if let Some(el) = selected {
            let options = ScrollIntoViewOptions::new();
            options.set_block(ScrollLogicalPosition::Nearest);
            el.scroll_into_view_with_scroll_into_view_options(&options);
        }
    });
}

fn element_by_id(id: &str) -> Option<HtmlElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id(id)?
        .dyn_into::<HtmlElement>()
        .ok()
}

/// Number of columns the cover grid currently renders, read from CSS.
pub fn grid_columns() -> usize {
    let columns = web_sys::window().and_then(|w| {
        let grid = w.document()?.query_selector(".book-grid").ok()??;
        let style = w.get_computed_style(&grid).ok()??;
        style.get_property_value("grid-template-columns").ok()
    });
    columns.map_or(1, |c| c.split_whitespace().count().max(1))
}
