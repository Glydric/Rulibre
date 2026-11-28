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
            <FormatSelect />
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
            <Show when=has_query fallback=|| view! { <kbd class="search__hint">{actions::shortcut_label("F")}</kbd> }>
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

/// Narrows the library to one format; the empty value means every format.
#[component]
fn FormatSelect() -> impl IntoView {
    let state = expect_context::<AppState>();
    let library = state.library;
    let filter = library.format_filter;
    let formats =
        Memo::new(move |_| library.facet(|b| b.format_list().map(str::to_string).collect()));
    let on_change = move |ev| {
        let value = event_target_value(&ev);
        filter.set((!value.is_empty()).then_some(value));
    };

    view! {
        <label class="sort">
            <span class="sort__label">"Format"</span>
            <select class="sort__select" on:change=on_change
                class:is-active=move || filter.get().is_some()>
                <option value="" selected=move || filter.get().is_none()>"All"</option>
                <For each=move || formats.get() key=|(f, n)| format!("{f}:{n}")
                    children=move |entry| format_option(filter, entry) />
            </select>
        </label>
    }
}

fn format_option(
    filter: RwSignal<Option<String>>,
    (format, count): (String, usize),
) -> impl IntoView {
    let value = format.clone();
    let selected = move || filter.get().as_deref() == Some(value.as_str());
    view! {
        <option value=format.clone() selected=selected>{format!("{format} ({count})")}</option>
    }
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
