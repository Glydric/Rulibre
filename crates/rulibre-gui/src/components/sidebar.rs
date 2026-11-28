use leptos::prelude::*;
use web_sys::DragEvent;

use crate::actions;
use crate::components::icons;
use crate::components::resize_handle::{Edge, ResizeHandle};
use crate::state::{AppState, SIDEBAR_WIDTH};

/// MIME type carrying a book path while a cover is dragged onto the device card.
pub const BOOK_DRAG_TYPE: &str = "application/x-rulibre-book";

#[component]
pub fn Sidebar() -> impl IntoView {
    let state = expect_context::<AppState>();
    view! {
        <aside class="sidebar">
            <div class="sidebar__scroll">
                <LibrarySection />
                <AuthorSection />
            </div>
            <DeviceCard />
            <SettingsFooter />
            <ResizeHandle width=state.ui.sidebar_width panel=SIDEBAR_WIDTH edge=Edge::Right />
        </aside>
    }
}

#[component]
fn LibrarySection() -> impl IntoView {
    let state = expect_context::<AppState>();
    let library = state.library;
    let total = move || library.books.with(Vec::len);
    let active = move || !library.has_filters();

    view! {
        <nav class="sidebar__section">
            <h2 class="sidebar__heading">"Library"</h2>
            <button class="nav-item" class:is-active=active
                on:click=move |_| library.clear_filters()>
                {icons::books()}
                <span class="nav-item__label">"All books"</span>
                <span class="nav-item__count">{total}</span>
            </button>
        </nav>
    }
}

#[component]
fn AuthorSection() -> impl IntoView {
    let state = expect_context::<AppState>();
    let library = state.library;
    let filter = RwSignal::new(String::new());
    let authors = Memo::new(move |_| library.facet(|b| vec![b.author.clone()]));
    let shown = move || {
        let q = filter.get().to_lowercase();
        authors.with(|all| {
            all.iter()
                .filter(|(name, _)| name.to_lowercase().contains(&q))
                .cloned()
                .collect::<Vec<_>>()
        })
    };

    view! {
        <section class="sidebar__section sidebar__section--grow">
            <h2 class="sidebar__heading">
                "Authors"
                <span class="sidebar__heading-count">{move || authors.with(Vec::len)}</span>
            </h2>
            <input class="sidebar__filter" type="text" placeholder="Filter authors"
                spellcheck="false" autocomplete="off"
                prop:value=move || filter.get()
                on:input=move |ev| filter.set(event_target_value(&ev)) />
            <ul class="author-list">
                <For each=shown key=|(name, n)| format!("{name}:{n}")
                    children=move |entry| author_item(state, entry) />
            </ul>
        </section>
    }
}

fn author_item(state: AppState, (name, count): (String, usize)) -> impl IntoView {
    let author_filter = state.library.author_filter;
    let value = name.clone();
    let active = Signal::derive(move || author_filter.get().as_deref() == Some(value.as_str()));
    let toggle = name.clone();
    let on_click = move |_| author_filter.set((!active.get_untracked()).then(|| toggle.clone()));
    view! {
        <li>
            <button class="nav-item nav-item--compact" class:is-active=active
                on:click=on_click title=name.clone()>
                <span class="nav-item__label">{name.clone()}</span>
                <span class="nav-item__count">{count}</span>
            </button>
        </li>
    }
}

#[component]
fn DeviceCard() -> impl IntoView {
    let state = expect_context::<AppState>();
    let device = state.device;
    let connected = move || device.connected.get().is_some();

    let on_drag_over = move |ev: DragEvent| {
        if connected() && carries_book(&ev) {
            ev.prevent_default();
            device.drop_hover.set(true);
        }
    };
    let on_drop = move |ev: DragEvent| {
        ev.prevent_default();
        device.drop_hover.set(false);
        let path = ev
            .data_transfer()
            .and_then(|dt| dt.get_data(BOOK_DRAG_TYPE).ok());
        let book = path.and_then(|p| {
            state
                .library
                .books
                .with(|books| books.iter().find(|b| b.path == p).cloned())
        });
        if let Some(book) = book {
            actions::send_to_device(state, book);
        }
    };

    view! {
        <section class="device" class:is-connected=connected
            class:is-drop-target=move || device.drop_hover.get()
            on:dragover=on_drag_over
            on:dragleave=move |_| device.drop_hover.set(false)
            on:drop=on_drop>
            <div class="device__icon">{icons::reader()}</div>
            <DeviceText />
        </section>
    }
}

fn carries_book(ev: &DragEvent) -> bool {
    let types = ev.data_transfer().map(|dt| dt.types());
    types.is_some_and(|t| t.includes(&BOOK_DRAG_TYPE.into(), 0))
}

#[component]
fn DeviceText() -> impl IntoView {
    let state = expect_context::<AppState>();
    let device = state.device;

    move || match device.connected.get() {
        Some(dev) => {
            let status = move || match device.sending.get() {
                Some(_) => "Sending…",
                None => "Drop a book here or press T",
            };
            view! {
                <div class="device__text">
                    <span class="device__name">{dev.name()}" connected"</span>
                    <span class="device__mount" title=dev.mount_point.clone()>{dev.mount_point.clone()}</span>
                    <span class="device__hint">{status}</span>
                </div>
            }
            .into_any()
        }
        None => view! {
            <div class="device__text">
                <span class="device__name">"No e-reader"</span>
                <span class="device__hint">"Connect a Kobo or Kindle over USB"</span>
            </div>
        }
        .into_any(),
    }
}

#[component]
fn SettingsFooter() -> impl IntoView {
    let state = expect_context::<AppState>();
    let shortcut = actions::shortcut_label(",");
    let title = format!("Settings ({shortcut})");

    view! {
        <footer class="sidebar__footer">
            <button class="nav-item nav-item--compact" title=title
                on:click=move |_| actions::open_settings(state)>
                {icons::settings()}
                <span class="nav-item__label">"Settings"</span>
                <kbd class="nav-item__kbd">{shortcut}</kbd>
            </button>
        </footer>
    }
}
