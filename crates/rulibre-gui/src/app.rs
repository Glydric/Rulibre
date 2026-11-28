use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::KeyboardEvent;

use crate::actions;
use crate::components::context_menu::ContextMenu;
use crate::components::convert::Convert;
use crate::components::inspector::Inspector;
use crate::components::library::Library;
use crate::components::notification::Notification;
use crate::components::settings::Settings;
use crate::components::setup::Setup;
use crate::components::sidebar::Sidebar;
use crate::components::toolbar::Toolbar;
use crate::ipc::{self, DragDropPayload};
use crate::keys::handle_global_keydown;
use crate::state::{AppState, Mode};
use crate::types::DeviceEvent;

#[component]
pub fn App() -> impl IntoView {
    let state = AppState::default();
    provide_context(state);

    actions::bootstrap(state);
    install_global_keydown(state);
    install_device_listener(state);
    install_folder_drop(state);
    install_effects(state);

    let is_setup = move || state.ui.mode.get() == Mode::Setup;

    view! {
        <Show when=is_setup fallback=move || view! {
            <main class="shell">
                <Sidebar />
                <div class="content">
                    <Toolbar />
                    <Library />
                </div>
                <Inspector />
            </main>
            <Convert />
            <Settings />
            <ContextMenu />
        }>
            <Setup />
        </Show>
        <Notification />
    }
}

fn install_effects(state: AppState) {
    // Keep the inspector's metadata in sync with the selection.
    Effect::new(move |_| {
        if !state.ui.inspector_open.get() {
            return;
        }
        if let Some(book) = state.library.selected_book() {
            actions::load_detail(state, book);
        }
    });

    // Filters can hide the selected book; pick a visible one instead.
    Effect::new(move |_| {
        state.library.filtered.track();
        state.library.ensure_selection_visible();
    });

    Effect::new(move |_| {
        let total = state.library.books.with(Vec::len);
        let shown = state.library.filtered.with(Vec::len);
        let title = match (total, shown == total) {
            (0, _) => "Rulibre".to_string(),
            (_, true) => format!("Rulibre — {total} books"),
            (_, false) => format!("Rulibre — {shown} of {total} books"),
        };
        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
            doc.set_title(&title);
        }
    });
}

fn install_global_keydown(state: AppState) {
    let window = web_sys::window().expect("window");
    let closure = wasm_bindgen::closure::Closure::<dyn FnMut(KeyboardEvent)>::new(
        move |ev: KeyboardEvent| handle_global_keydown(state, ev),
    );
    window
        .add_event_listener_with_callback("keydown", closure.as_ref().unchecked_ref())
        .expect("attach keydown");
    closure.forget();
}

fn install_device_listener(state: AppState) {
    ipc::listen_device_events(move |event| match event {
        DeviceEvent::Connected(device) => {
            let name = device.name();
            state.ui.notify(Ok(format!("{name} connected")));
            state.device.connected.set(Some(device));
        }
        DeviceEvent::Disconnected => {
            state.device.connected.set(None);
            state.ui.notify(Ok("E-reader disconnected".into()));
        }
    });
}

/// Folders dropped from Finder/Explorer arrive as native Tauri events, not DOM drops.
/// Both the setup screen and the settings sheet accept a library folder.
fn install_folder_drop(state: AppState) {
    let accepts_folder =
        move || matches!(state.ui.mode.get_untracked(), Mode::Setup | Mode::Settings);
    ipc::listen("tauri://drag-enter", move |p: DragDropPayload| {
        state
            .setup
            .dragging
            .set(accepts_folder() && !p.paths.is_empty());
    });
    ipc::listen("tauri://drag-leave", move |_: Option<()>| {
        state.setup.dragging.set(false);
    });
    ipc::listen("tauri://drag-drop", move |p: DragDropPayload| {
        state.setup.dragging.set(false);
        let Some(path) = p.paths.into_iter().next().filter(|_| accepts_folder()) else {
            return;
        };
        state.setup.input.set(path.clone());
        actions::submit_setup(state, path);
    });
}
