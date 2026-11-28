use leptos::prelude::*;

use crate::actions;
use crate::components::icons;
use crate::components::presence::{latest_some, use_presence};
use crate::state::AppState;
use crate::types::Book;

#[component]
pub fn ContextMenu() -> impl IntoView {
    let state = expect_context::<AppState>();
    let menu = state.ui.context_menu;
    let shown = latest_some(menu);
    let presence = use_presence(move || menu.with(Option::is_some));
    let close = move || menu.set(None);

    move || {
        let data = shown.get().filter(|_| presence.mounted.get())?;
        let style = format!("left:{}px;top:{}px", data.x, data.y);
        Some(view! {
            <div class="context-overlay" class:is-leaving=presence.leaving
                on:click=move |_| close()
                on:contextmenu=move |ev| { ev.prevent_default(); close(); }></div>
            <div class="context-menu" class:is-leaving=presence.leaving role="menu" style=style>
                {items(state, data.book)}
            </div>
        })
    }
}

fn items(state: AppState, book: Book) -> impl IntoView {
    let connected = move || state.device.connected.get().is_some();
    let run = move |action: fn(AppState, Book), book: Book| {
        move |_| {
            state.ui.context_menu.set(None);
            action(state, book.clone());
        }
    };

    view! {
        <button class="context-menu__item" role="menuitem"
            on:click=run(|s, b| actions::show_inspector(s, &b), book.clone())>
            {icons::info()}"Show details"
        </button>
        <button class="context-menu__item" role="menuitem"
            on:click=run(actions::open_convert, book.clone())>
            {icons::convert()}"Convert…"
        </button>
        <button class="context-menu__item" role="menuitem" disabled=move || !connected()
            on:click=run(actions::send_to_device, book)>
            {icons::send()}"Send to e-reader"
        </button>
    }
}
