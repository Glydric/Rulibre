use leptos::prelude::*;

use crate::ipc;
use crate::types::Book;

/// A book cover: the library's `cover.jpg` over a generated placeholder that
/// shows through while the image loads or when there is none.
#[component]
pub fn Cover(book: Book, #[prop(optional)] large: bool) -> impl IntoView {
    let failed = RwSignal::new(false);
    let src = ipc::cover_url(&book.path);
    let class = if large { "cover cover--large" } else { "cover" };
    let style = format!("--cover-hue: {}", hue(&book.title));

    view! {
        <div class=class style=style aria-hidden="true">
            <div class="cover__placeholder">
                <span class="cover__title">{book.title}</span>
                <span class="cover__author">{book.author}</span>
            </div>
            <img
                class="cover__image"
                class:is-hidden=move || failed.get()
                src=src
                alt=""
                loading="lazy"
                decoding="async"
                draggable="false"
                on:error=move |_| failed.set(true)
            />
        </div>
    }
}

/// Stable hue in 0..360 derived from the title (FNV-1a).
fn hue(title: &str) -> u32 {
    let hash = title.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    hash % 360
}
