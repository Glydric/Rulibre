use leptos::ev::KeyboardEvent;
use leptos::prelude::*;

use crate::actions::{self, SEARCH_INPUT_ID};
use crate::components::icons;
use crate::state::{AppState, SortKey, ViewMode};

#[component]
pub fn Toolbar() -> impl IntoView {
    view! {
        <header class="toolbar">
            <SearchField />
            <div class="toolbar__spacer"></div>
            <SortSelect />
            <ViewToggle />
            <InspectorToggle />
        </header>
    }
}

#[component]
fn SearchField() -> impl IntoView {
    let state = expect_context::<AppState>();
    let query = state.library.query;

    let on_key = move |ev: KeyboardEvent| search_key(query, ev);
    let has_query = move || !query.get().is_empty();

    view! {
        <label class="search">
            {icons::search()}
            <input
                id=SEARCH_INPUT_ID
                class="search__input"
                type="text"
                placeholder="Search title, author or format"
                spellcheck="false"
                autocomplete="off"
                prop:value=move || query.get()
                on:input=move |ev| query.set(event_target_value(&ev))
                on:keydown=on_key
            />
            <Show when=has_query fallback=|| view! { <kbd class="search__hint">{find_hint()}</kbd> }>
                <button class="icon-button search__clear" title="Clear search"
                    on:click=move |_| query.set(String::new())>
                    {icons::close()}
                </button>
            </Show>
        </label>
    }
}

/// Esc clears and leaves the field; Enter/↓ leave it so arrows browse results.
fn search_key(query: RwSignal<String>, ev: KeyboardEvent) {
    match ev.key().as_str() {
        "Escape" => query.set(String::new()),
        "Enter" | "ArrowDown" => {}
        _ => return,
    }
    ev.prevent_default();
    actions::blur_active();
}

fn find_hint() -> &'static str {
    let mac = web_sys::window()
        .and_then(|w| w.navigator().platform().ok())
        .is_some_and(|p| p.starts_with("Mac"));
    if mac { "⌘F" } else { "Ctrl F" }
}

#[component]
fn SortSelect() -> impl IntoView {
    let state = expect_context::<AppState>();
    let sort = state.library.sort;
    let on_change = move |ev| {
        let key = match event_target_value(&ev).as_str() {
            "title" => SortKey::Title,
            _ => SortKey::Author,
        };
        sort.set(key);
    };

    view! {
        <label class="sort">
            <span class="sort__label">"Sort by"</span>
            <select class="sort__select" on:change=on_change>
                <option value="author" selected=move || sort.get() == SortKey::Author>"Author"</option>
                <option value="title" selected=move || sort.get() == SortKey::Title>"Title"</option>
            </select>
        </label>
    }
}

#[component]
fn ViewToggle() -> impl IntoView {
    let state = expect_context::<AppState>();
    let view_mode = state.ui.view;
    let pressed = move |mode: ViewMode| move || (view_mode.get() == mode).to_string();

    view! {
        <div class="segmented" role="group" aria-label="Layout">
            <button class="segmented__item" title="Cover grid (G)"
                aria-pressed=pressed(ViewMode::Grid)
                on:click=move |_| view_mode.set(ViewMode::Grid)>
                {icons::grid()}
            </button>
            <button class="segmented__item" title="List (G)"
                aria-pressed=pressed(ViewMode::List)
                on:click=move |_| view_mode.set(ViewMode::List)>
                {icons::list()}
            </button>
        </div>
    }
}

#[component]
fn InspectorToggle() -> impl IntoView {
    let state = expect_context::<AppState>();
    let open = state.ui.inspector_open;

    view! {
        <button class="icon-button toolbar__inspector" title="Toggle details (Space)"
            aria-pressed=move || open.get().to_string()
            on:click=move |_| actions::toggle_inspector(state)>
            {icons::sidebar_right()}
        </button>
    }
}
