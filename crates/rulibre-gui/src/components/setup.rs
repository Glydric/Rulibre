use leptos::ev::{KeyboardEvent, SubmitEvent};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use crate::actions;
use crate::components::icons;
use crate::ipc;
use crate::state::{AppState, Mode};

#[component]
pub fn Setup() -> impl IntoView {
    let state = expect_context::<AppState>();
    let setup = state.setup;
    let can_cancel = move || state.library.path.get().is_some();

    let on_submit = move |ev: SubmitEvent| {
        ev.prevent_default();
        actions::submit_setup(state, setup.input.get_untracked());
    };
    let on_key = move |ev: KeyboardEvent| {
        if ev.key() == "Escape" && can_cancel() {
            state.ui.mode.set(Mode::Library);
        }
    };

    view! {
        <main class="setup" class:is-dragging=move || setup.dragging.get()>
            <form class="setup__card" on:submit=on_submit on:keydown=on_key>
                <div class="setup__mark">{icons::books()}</div>
                <h1 class="setup__title">"Open your library"</h1>
                <p class="setup__lead">
                    "Point Rulibre at a Calibre library — the folder with "
                    <code>"metadata.db"</code>" — or start a new one in an empty folder. "
                    "Calibre itself is optional: Rulibre imports books on its own."
                </p>
                <div class="dropzone">
                    {icons::folder()}
                    <span>"Drop the library folder here"</span>
                </div>
                <PathField label="Or type its path" autofocus=true />
                <SetupActions />
            </form>
        </main>
    }
}

#[component]
fn SetupActions() -> impl IntoView {
    let state = expect_context::<AppState>();
    let setup = state.setup;
    let can_cancel = move || state.library.path.get().is_some();
    // "Create library" only makes sense for an empty (or missing) folder, so the
    // backend is asked whenever the typed path changes.
    let can_create = RwSignal::new(false);
    Effect::new(move |_| {
        let input = setup.input.get();
        if input.trim().is_empty() {
            can_create.set(false);
            return;
        }
        spawn_local(async move {
            let allowed = ipc::can_create_library(input).await.unwrap_or(false);
            can_create.set(allowed);
        });
    });

    view! {
        <div class="setup__actions">
            <Show when=can_cancel fallback=|| ()>
                <button class="button" type="button"
                    on:click=move |_| state.ui.mode.set(Mode::Library)>"Cancel"</button>
            </Show>
            <button class="button" type="button"
                title="Create an empty library in this folder"
                disabled=move || setup.busy.get() || !can_create.get()
                on:click=move |_| actions::create_library(state, setup.input.get_untracked())>
                "Create library"
            </button>
            <button class="button button--primary" type="submit"
                disabled=move || setup.busy.get() || setup.input.get().trim().is_empty()>
                {move || if setup.busy.get() { "Opening…" } else { "Open library" }}
            </button>
        </div>
    }
}

/// Library path input bound to the setup state, shared by setup and settings.
#[component]
pub fn PathField(label: &'static str, #[prop(optional)] autofocus: bool) -> impl IntoView {
    let state = expect_context::<AppState>();
    let setup = state.setup;

    view! {
        <label class="field">
            <span class="field__label">{label}</span>
            <input class="field__input" type="text" autofocus=autofocus spellcheck="false"
                autocomplete="off" placeholder="~/Calibre Library"
                class:is-invalid=move || setup.error.get().is_some()
                prop:value=move || setup.input.get()
                on:input=move |ev| {
                    setup.input.set(event_target_value(&ev));
                    setup.error.set(None);
                } />
            {move || setup.error.get().map(|err| view! {
                <span class="field__error" role="alert">{err}</span>
            })}
        </label>
    }
}
