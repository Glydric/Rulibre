use leptos::ev::SubmitEvent;
use leptos::prelude::*;

use crate::actions;
use crate::components::presence::use_presence;
use crate::components::setup::PathField;
use crate::state::{AppState, Mode};

/// App-wide settings sheet, opened with ⌘, (Ctrl , elsewhere) or the sidebar footer.
#[component]
pub fn Settings() -> impl IntoView {
    let state = expect_context::<AppState>();
    let presence = use_presence(move || state.ui.mode.get() == Mode::Settings);
    let on_submit = move |ev: SubmitEvent| {
        ev.prevent_default();
        actions::submit_setup(state, state.setup.input.get_untracked());
    };

    view! {
        <Show when=move || presence.mounted.get() fallback=|| ()>
            <div class="scrim" class:is-leaving=presence.leaving
                on:click=move |_| actions::close_settings(state)>
                <form class="sheet settings" role="dialog" aria-modal="true"
                    aria-labelledby="settings-title"
                    class:is-dragging=move || state.setup.dragging.get()
                    on:click=|ev| ev.stop_propagation()
                    on:submit=on_submit>
                    <h2 id="settings-title" class="sheet__title settings__title">"Settings"</h2>
                    <LibrarySettings />
                    <footer class="sheet__footer">
                        <button class="button" type="button"
                            on:click=move |_| actions::close_settings(state)>"Done"</button>
                    </footer>
                </form>
            </div>
        </Show>
    }
}

#[component]
fn LibrarySettings() -> impl IntoView {
    let state = expect_context::<AppState>();
    let setup = state.setup;
    let unchanged = move || {
        let input = setup.input.get();
        let input = input.trim();
        input.is_empty() || state.library.path.get().as_deref() == Some(input)
    };

    view! {
        <section class="settings__section">
            <h3 class="settings__heading">"Library"</h3>
            <p class="settings__hint">
                "The folder that contains "<code>"metadata.db"</code>
                ". Type its path or drop the folder onto this window. "
                "Rulibre writes to it directly, so Calibre is not required."
            </p>
            <PathField label="Library folder" />
            <div class="settings__actions">
                <button class="button button--primary" type="submit"
                    disabled=move || setup.busy.get() || unchanged()>
                    {move || if setup.busy.get() { "Opening…" } else { "Open library" }}
                </button>
            </div>
        </section>
    }
}
