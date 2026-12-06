use leptos::prelude::*;
use web_sys::{DragEvent, MouseEvent};

use crate::actions;
use crate::components::cover::Cover;
use crate::components::grid_layout::use_grid_layout;
use crate::components::icons;
use crate::components::sidebar::BOOK_DRAG_TYPE;
use crate::state::{AppState, ContextMenuData, SortKey, ViewMode};
use crate::types::Book;

#[component]
pub fn Library() -> impl IntoView {
    let state = expect_context::<AppState>();
    let library = state.library;

    let body = move || {
        if library.loading.get() {
            return loading_state().into_any();
        }
        if library.filtered.with(Vec::is_empty) {
            return empty_state(state).into_any();
        }
        match state.ui.view.get() {
            ViewMode::Grid => view! { <BookGrid /> }.into_any(),
            ViewMode::List => view! { <BookList /> }.into_any(),
        }
    };

    view! {
        <section class="library" class:is-drop-target=move || library.drop_hover.get() aria-label="Books">
            <FilterBar />
            <div class="library__scroll">{body}</div>
        </section>
    }
}

#[component]
fn FilterBar() -> impl IntoView {
    let state = expect_context::<AppState>();
    let library = state.library;
    let summary = move || {
        let shown = library.filtered.with(Vec::len);
        let total = library.books.with(Vec::len);
        match (shown == total, total) {
            (_, 1) => "1 book".to_string(),
            (true, _) => format!("{total} books"),
            (false, _) => format!("{shown} of {total} books"),
        }
    };
    let format_pill = move || {
        let format = library.format_filter.get()?;
        Some(pill(format, move || library.format_filter.set(None)))
    };
    let author_pill = move || {
        let author = library.author_filter.get()?;
        Some(pill(author, move || library.author_filter.set(None)))
    };

    view! {
        <div class="filter-bar">
            <span class="filter-bar__summary">{summary}</span>
            {format_pill}
            {author_pill}
        </div>
    }
}

fn pill(label: String, on_remove: impl Fn() + 'static) -> impl IntoView {
    view! {
        <span class="pill">
            {label.clone()}
            <button class="pill__remove" title=format!("Remove filter: {label}")
                on:click=move |_| on_remove()>
                {icons::close()}
            </button>
        </span>
    }
}

fn loading_state() -> impl IntoView {
    view! {
        <div class="empty">
            <div class="spinner" role="status" aria-label="Loading"></div>
            <p class="empty__title">"Reading your library…"</p>
        </div>
    }
}

fn empty_state(state: AppState) -> impl IntoView {
    let filtered = state.library.has_filters();
    let (title, detail) = if filtered {
        (
            "No matching books",
            "Try another search, or clear the filters.",
        )
    } else {
        (
            "This library is empty",
            "Drop EPUB or PDF files here — Rulibre imports them itself, no Calibre needed.",
        )
    };
    view! {
        <div class="empty">
            <div class="empty__icon">{icons::books()}</div>
            <p class="empty__title">{title}</p>
            <p class="empty__detail">{detail}</p>
            <Show when=move || filtered fallback=|| ()>
                <button class="button" on:click=move |_| state.library.clear_filters()>
                    "Clear filters"
                </button>
            </Show>
        </div>
    }
}

/// Opens the context menu for `book` at the pointer.
fn on_context_menu(state: AppState, book: Book) -> impl Fn(MouseEvent) + 'static {
    move |ev: MouseEvent| {
        ev.prevent_default();
        state.library.select(&book);
        let (x, y) = (ev.client_x(), ev.client_y());
        let menu = ContextMenuData {
            x,
            y,
            book: book.clone(),
        };
        state.ui.context_menu.set(Some(menu));
    }
}

/// Starts dragging `book` towards the device card in the sidebar.
fn on_drag_start(path: String) -> impl Fn(DragEvent) + 'static {
    move |ev: DragEvent| {
        if let Some(dt) = ev.data_transfer() {
            let _ = dt.set_data(BOOK_DRAG_TYPE, &path);
            dt.set_effect_allowed("copy");
        }
    }
}

fn is_selected(state: AppState, path: String) -> impl Fn() -> bool + Clone + 'static {
    move || {
        state
            .library
            .selected
            .with(|s| s.as_deref() == Some(path.as_str()))
    }
}

fn is_sending(state: AppState, path: String) -> impl Fn() -> bool + Clone + 'static {
    move || {
        state
            .device
            .sending
            .with(|s| s.as_deref() == Some(path.as_str()))
    }
}

fn book_key(book: &Book) -> String {
    format!("{}\u{0}{}", book.path, book.formats)
}

#[component]
fn BookGrid() -> impl IntoView {
    let state = expect_context::<AppState>();
    let grid = NodeRef::new();
    let layout = use_grid_layout(grid);
    view! {
        <div class="book-grid" role="listbox" aria-label="Books" node_ref=grid style=layout>
            <For each=move || state.library.filtered.get() key=book_key
                children=move |book| book_card(state, book) />
        </div>
    }
}

fn book_card(state: AppState, book: Book) -> impl IntoView {
    let (select, open) = (book.clone(), book.clone());
    let selected = is_selected(state, book.path.clone());
    let formats: Vec<_> = book.format_list().map(format_badge).collect();

    view! {
        <div class="book-card" role="option" draggable="true"
            class:is-selected=selected.clone()
            class:is-sending=is_sending(state, book.path.clone())
            aria-selected=move || selected().to_string()
            on:click=move |_| state.library.select(&select)
            on:dblclick=move |_| actions::show_inspector(state, &open)
            on:contextmenu=on_context_menu(state, book.clone())
            on:dragstart=on_drag_start(book.path.clone())>
            <Cover book=book.clone() />
            <div class="book-card__meta">
                <span class="book-card__title" title=book.title.clone()>{book.title.clone()}</span>
                <span class="book-card__author">{book.author.clone()}</span>
                <span class="badge-row">{formats}</span>
            </div>
        </div>
    }
}

fn format_badge(format: &str) -> impl IntoView + use<> {
    view! { <span class="badge">{format.to_string()}</span> }
}

#[component]
fn BookList() -> impl IntoView {
    let state = expect_context::<AppState>();
    view! {
        <table class="book-table">
            <thead>
                <tr>
                    {sort_header(state, "Title", SortKey::Title)}
                    {sort_header(state, "Author", SortKey::Author)}
                    <th class="book-table__formats">"Formats"</th>
                </tr>
            </thead>
            <tbody>
                <For each=move || state.library.filtered.get() key=book_key
                    children=move |book| book_row(state, book) />
            </tbody>
        </table>
    }
}

fn sort_header(state: AppState, label: &'static str, key: SortKey) -> impl IntoView {
    let sort = state.library.sort;
    let aria = move || {
        if sort.get() == key {
            "ascending"
        } else {
            "none"
        }
    };
    view! {
        <th aria-sort=aria>
            <button class="th-button" class:is-active=move || sort.get() == key
                on:click=move |_| sort.set(key)>
                {label}
            </button>
        </th>
    }
}

fn book_row(state: AppState, book: Book) -> impl IntoView {
    let (select, open) = (book.clone(), book.clone());
    let formats: Vec<_> = book.format_list().map(format_badge).collect();

    view! {
        <tr draggable="true"
            class:is-selected=is_selected(state, book.path.clone())
            class:is-sending=is_sending(state, book.path.clone())
            on:click=move |_| state.library.select(&select)
            on:dblclick=move |_| actions::show_inspector(state, &open)
            on:contextmenu=on_context_menu(state, book.clone())
            on:dragstart=on_drag_start(book.path.clone())>
            <td class="book-table__title">
                <Cover book=book.clone() />
                <span>{book.title.clone()}</span>
            </td>
            <td class="book-table__author">{book.author.clone()}</td>
            <td class="book-table__formats"><span class="badge-row">{formats}</span></td>
        </tr>
    }
}
