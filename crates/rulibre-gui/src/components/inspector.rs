use leptos::prelude::*;

use crate::actions;
use crate::components::cover::Cover;
use crate::components::icons;
use crate::components::resize_handle::{Edge, ResizeHandle};
use crate::state::{AppState, INSPECTOR_WIDTH};
use crate::types::{Book, Metadata};

#[component]
pub fn Inspector() -> impl IntoView {
    let state = expect_context::<AppState>();
    let open = move || state.ui.inspector_open.get();

    let body = move || match state.library.selected_book() {
        Some(book) => view! { <BookDetail book=book /> }.into_any(),
        None => {
            view! { <p class="inspector__empty">"Select a book to see its details."</p> }.into_any()
        }
    };

    // Always mounted so it can slide both ways; CSS hides it once closed.
    view! {
        <aside class="inspector" class:is-open=open aria-label="Book details"
            aria-hidden=move || (!open()).to_string()>
            <div class="inspector__panel">
                <button class="icon-button inspector__close" title="Close details (Esc)"
                    on:click=move |_| state.ui.inspector_open.set(false)>
                    {icons::close()}
                </button>
                <div class="inspector__scroll">{body}</div>
                <ResizeHandle width=state.ui.inspector_width panel=INSPECTOR_WIDTH edge=Edge::Left />
            </div>
        </aside>
    }
}

#[component]
fn BookDetail(book: Book) -> impl IntoView {
    let state = expect_context::<AppState>();
    let path = book.path.clone();
    let meta = Memo::new(move |_| state.detail.for_book(&path));
    let heading = book.clone();

    view! {
        <div class="inspector__hero">
            <Cover book=book.clone() large=true />
        </div>
        {move || {
            let meta = meta.get();
            view! {
                <header class="inspector__header">
                    <h2 class="inspector__title">{display_title(&heading, meta.as_ref())}</h2>
                    <p class="inspector__author">{display_authors(&heading, meta.as_ref())}</p>
                    {meta.as_ref().and_then(series_line)}
                </header>
            }
        }}
        <BookActions book=book.clone() />
        {move || match meta.get() {
            Some(meta) => sections(&book, meta).into_any(),
            None => view! { <div class="inspector__loading"><div class="spinner"></div></div> }
                .into_any(),
        }}
    }
}

fn display_title(book: &Book, meta: Option<&Metadata>) -> String {
    meta.map(|m| m.title.clone())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| book.title.clone())
}

fn display_authors(book: &Book, meta: Option<&Metadata>) -> String {
    meta.filter(|m| !m.authors.is_empty())
        .map(|m| m.authors.join(", "))
        .unwrap_or_else(|| book.author.clone())
}

fn series_line(meta: &Metadata) -> Option<impl IntoView + use<>> {
    if meta.series.is_empty() {
        return None;
    }
    let text = match meta.series_index.as_str() {
        "" => meta.series.clone(),
        index => format!("{} · Book {}", meta.series, trim_index(index)),
    };
    Some(view! { <p class="inspector__series">{text}</p> })
}

/// Calibre stores series indexes as floats ("2.0"); show "2".
fn trim_index(index: &str) -> &str {
    index.strip_suffix(".0").unwrap_or(index)
}

#[component]
fn BookActions(book: Book) -> impl IntoView {
    let state = expect_context::<AppState>();
    let device = state.device;
    let connected = move || device.connected.get().is_some();
    let sending = move || device.sending.get().is_some();
    let send_label = move || match device.connected.get() {
        Some(dev) if sending() => format!("Sending to {}…", dev.name()),
        Some(dev) => format!("Send to {}", dev.name()),
        None => "Send to e-reader".to_string(),
    };
    let send_title = move || {
        if connected() {
            "Copy to the connected e-reader (T)"
        } else {
            "Connect a Kobo or Kindle to send books"
        }
    };
    let (convert_book, send_book) = (book.clone(), book);

    view! {
        <div class="inspector__actions">
            <button class="button" title="Convert to another format (C)"
                on:click=move |_| actions::open_convert(state, convert_book.clone())>
                {icons::convert()}"Convert…"
            </button>
            <button class="button button--primary" title=send_title
                disabled=move || !connected() || sending()
                on:click=move |_| actions::send_to_device(state, send_book.clone())>
                {icons::send()}{send_label}
            </button>
        </div>
    }
}

fn sections(book: &Book, meta: Metadata) -> impl IntoView + use<> {
    let formats: Vec<_> = book.format_list().map(str::to_string).collect();
    view! {
        <dl class="facts">
            {fact("Formats", formats.join(", "))}
            {fact("Publisher", meta.publisher.clone())}
            {fact("Published", meta.date.clone())}
            {fact("Language", meta.language.to_uppercase())}
            {fact("Rating", meta.rating.clone())}
            {identifiers(&meta)}
        </dl>
        {tags(&meta)}
        {description(&meta)}
        {unrecognized(&meta)}
    }
}

fn fact(label: &'static str, value: String) -> Option<impl IntoView + use<>> {
    (!value.is_empty()).then(|| {
        view! {
            <div class="facts__row">
                <dt>{label}</dt>
                <dd>{value}</dd>
            </div>
        }
    })
}

fn identifiers(meta: &Metadata) -> Vec<impl IntoView + use<>> {
    meta.identifiers
        .iter()
        .map(|(scheme, value)| {
            view! {
                <div class="facts__row">
                    <dt>{scheme.to_uppercase()}</dt>
                    <dd class="facts__mono">{value.clone()}</dd>
                </div>
            }
        })
        .collect()
}

fn tags(meta: &Metadata) -> Option<impl IntoView + use<>> {
    if meta.subjects.is_empty() {
        return None;
    }
    let chips: Vec<_> = meta
        .subjects
        .iter()
        .map(|tag| view! { <span class="tag">{tag.clone()}</span> })
        .collect();
    Some(view! {
        <section class="inspector__section">
            <h3 class="inspector__heading">"Tags"</h3>
            <div class="tag-row">{chips}</div>
        </section>
    })
}

fn description(meta: &Metadata) -> Option<impl IntoView + use<>> {
    if meta.description.is_empty() {
        return None;
    }
    let text = meta.description.clone();
    Some(view! {
        <section class="inspector__section">
            <h3 class="inspector__heading">"Description"</h3>
            <p class="inspector__description">{text}</p>
        </section>
    })
}

/// Debug builds list OPF tags the parser does not know yet.
fn unrecognized(meta: &Metadata) -> Option<impl IntoView + use<>> {
    if !cfg!(debug_assertions) || meta.unrecognized.is_empty() {
        return None;
    }
    let items: Vec<_> = meta
        .unrecognized
        .iter()
        .map(|tag| view! { <li>{tag.clone()}</li> })
        .collect();
    Some(view! {
        <section class="inspector__section">
            <h3 class="inspector__heading">"Unknown metadata"</h3>
            <ul class="inspector__unknown">{items}</ul>
        </section>
    })
}
