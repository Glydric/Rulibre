use leptos::prelude::*;

use crate::state::AppState;

/// Toast in the bottom-left corner: green for success, red for errors.
#[component]
pub fn Notification() -> impl IntoView {
    let state = expect_context::<AppState>();

    view! {
        <div class="toast-region" aria-live="polite">
            {move || state.ui.notice.get().map(|notice| {
                let (class, text) = match notice.result {
                    Ok(msg) => ("toast toast--ok", msg),
                    Err(msg) => ("toast toast--error", msg),
                };
                view! { <div class=class role="status">{text}</div> }
            })}
        </div>
    }
}
