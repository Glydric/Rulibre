use leptos::prelude::*;

use crate::components::presence::{latest_some, use_presence};
use crate::state::AppState;

/// Toast in the bottom-left corner: green for success, red for errors.
#[component]
pub fn Notification() -> impl IntoView {
    let state = expect_context::<AppState>();
    let notice = state.ui.notice;
    let shown = latest_some(notice);
    let presence = use_presence(move || notice.with(Option::is_some));

    view! {
        <div class="toast-region" aria-live="polite">
            {move || shown.get().filter(|_| presence.mounted.get()).map(|notice| {
                let (class, text) = match notice.result {
                    Ok(msg) => ("toast toast--ok", msg),
                    Err(msg) => ("toast toast--error", msg),
                };
                view! {
                    <div class=class class:is-leaving=presence.leaving role="status">{text}</div>
                }
            })}
        </div>
    }
}
