//! Inline SVG icons (stroke-based, 16px grid, inherit `currentColor`).

use leptos::prelude::*;

fn icon(path: &'static str) -> impl IntoView {
    view! {
        <svg class="icon" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"
            fill="none" stroke="currentColor" stroke-width="1.5"
            stroke-linecap="round" stroke-linejoin="round">
            <path d=path />
        </svg>
    }
}

pub fn search() -> impl IntoView {
    icon("M7 12.5a5.5 5.5 0 1 0 0-11 5.5 5.5 0 0 0 0 11ZM11 11l3.5 3.5")
}

pub fn close() -> impl IntoView {
    icon("M4 4l8 8M12 4l-8 8")
}

pub fn grid() -> impl IntoView {
    icon("M2.5 2.5h4v4h-4zM9.5 2.5h4v4h-4zM2.5 9.5h4v4h-4zM9.5 9.5h4v4h-4z")
}

pub fn list() -> impl IntoView {
    icon("M5.5 4h8M5.5 8h8M5.5 12h8M2.5 4h.01M2.5 8h.01M2.5 12h.01")
}

pub fn sidebar_right() -> impl IntoView {
    icon("M2.5 3h11v10h-11zM10 3v10")
}

pub fn books() -> impl IntoView {
    icon("M3 2.5h3v11H3zM6 2.5h3v11H6zM9.5 3.2l2.8-.7 2.2 10.6-2.8.7z")
}

pub fn convert() -> impl IntoView {
    icon("M2.5 5.5h10l-2.5-2.5M13.5 10.5h-10l2.5 2.5")
}

pub fn send() -> impl IntoView {
    icon("M8 2.5v8M4.5 7 8 10.5 11.5 7M3 13.5h10")
}

pub fn reader() -> impl IntoView {
    icon(
        "M4 1.5h8a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-11a1 1 0 0 1 1-1ZM5.5 4.5h5M5.5 7h5M5.5 9.5h3M7 12.5h2",
    )
}

pub fn folder() -> impl IntoView {
    icon("M1.5 4a1 1 0 0 1 1-1h3.5l1.5 1.5h6a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1z")
}

pub fn info() -> impl IntoView {
    icon("M8 14.5a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13ZM8 7.5v3.5M8 5h.01")
}

pub fn settings() -> impl IntoView {
    icon(
        "M8 10.25a2.25 2.25 0 1 0 0-4.5 2.25 2.25 0 0 0 0 4.5ZM8 1.5v1.75M8 12.75v1.75M1.5 8h1.75M12.75 8h1.75M3.4 3.4l1.25 1.25M11.35 11.35l1.25 1.25M3.4 12.6l1.25-1.25M11.35 4.65l1.25-1.25",
    )
}
