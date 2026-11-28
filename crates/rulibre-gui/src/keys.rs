use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, KeyboardEvent};

use crate::actions;
use crate::state::{AppState, Mode, ViewMode};

/// True when the event comes from a text field, where keys are typing.
fn target_is_input(ev: &KeyboardEvent) -> bool {
    ev.target()
        .and_then(|t| t.dyn_into::<HtmlElement>().ok())
        .is_some_and(|el| matches!(el.tag_name().as_str(), "INPUT" | "TEXTAREA" | "SELECT"))
}

/// Enter/Space on a focused button should press the button, not the shortcut.
fn presses_button(ev: &KeyboardEvent) -> bool {
    let activation = matches!(ev.key().as_str(), "Enter" | " ");
    let on_button = ev
        .target()
        .and_then(|t| t.dyn_into::<HtmlElement>().ok())
        .is_some_and(|el| el.tag_name() == "BUTTON");
    activation && on_button
}

fn is_find_shortcut(ev: &KeyboardEvent) -> bool {
    (ev.meta_key() || ev.ctrl_key()) && ev.key().eq_ignore_ascii_case("f")
}

fn is_settings_shortcut(ev: &KeyboardEvent) -> bool {
    (ev.meta_key() || ev.ctrl_key()) && ev.key() == ","
}

/// ⌘, opens settings from the library and closes it again when it is open.
fn toggle_settings(state: AppState, mode: Mode) {
    match mode {
        Mode::Library => actions::open_settings(state),
        Mode::Settings => actions::close_settings(state),
        Mode::Setup | Mode::Convert => {}
    }
}

pub fn handle_global_keydown(state: AppState, ev: KeyboardEvent) {
    let mode = state.ui.mode.get_untracked();
    if is_settings_shortcut(&ev) {
        ev.prevent_default();
        toggle_settings(state, mode);
        return;
    }
    if mode == Mode::Library && is_find_shortcut(&ev) {
        ev.prevent_default();
        actions::focus_search();
        return;
    }
    if ev.meta_key() || ev.ctrl_key() || ev.alt_key() {
        return;
    }
    match mode {
        Mode::Setup => {}
        Mode::Settings if ev.key() == "Escape" => actions::close_settings(state),
        Mode::Settings => {}
        Mode::Convert if presses_button(&ev) => {}
        Mode::Convert => convert_keys(state, &ev),
        Mode::Library if target_is_input(&ev) || presses_button(&ev) => {}
        Mode::Library => library_keys(state, &ev),
    }
}

fn library_keys(state: AppState, ev: &KeyboardEvent) {
    let key = ev.key();
    if let Some(delta) = navigation_delta(state, &key) {
        ev.prevent_default();
        if state.library.move_selection(delta) {
            actions::reveal_selection();
        }
        return;
    }
    let handled = book_command(state, &key) || view_command(state, &key);
    if handled {
        ev.prevent_default();
    }
}

/// How far an arrow (or w/s) key moves the selection in the current view.
fn navigation_delta(state: AppState, key: &str) -> Option<isize> {
    let grid = state.ui.view.get_untracked() == ViewMode::Grid;
    let row = if grid {
        actions::grid_columns() as isize
    } else {
        1
    };
    match key {
        "ArrowDown" | "s" => Some(row),
        "ArrowUp" | "w" => Some(-row),
        "ArrowRight" if grid => Some(1),
        "ArrowLeft" if grid => Some(-1),
        "Home" => Some(isize::MIN),
        "End" => Some(isize::MAX),
        _ => None,
    }
}

/// Keys acting on the selected book. Returns whether the key was handled.
fn book_command(state: AppState, key: &str) -> bool {
    let Some(book) = state.library.selected_book() else {
        return false;
    };
    match key {
        "Enter" | " " => actions::toggle_inspector(state),
        "c" => actions::open_convert(state, book),
        "t" => actions::send_to_device(state, book),
        _ => return false,
    }
    true
}

fn view_command(state: AppState, key: &str) -> bool {
    match key {
        "/" => actions::focus_search(),
        "g" => state.ui.view.update(|v| *v = v.toggled()),
        "Escape" => escape(state),
        _ => return false,
    }
    true
}

/// Esc peels back one layer: context menu, then filters, then the inspector.
fn escape(state: AppState) {
    if state.ui.context_menu.get_untracked().is_some() {
        state.ui.context_menu.set(None);
    } else if state.library.has_filters() {
        state.library.clear_filters();
    } else {
        state.ui.inspector_open.set(false);
    }
}

fn convert_keys(state: AppState, ev: &KeyboardEvent) {
    match ev.key().as_str() {
        "Escape" => actions::close_convert(state),
        "ArrowDown" | "ArrowRight" | "s" => state.convert.step(1),
        "ArrowUp" | "ArrowLeft" | "w" => state.convert.step(-1),
        "Enter" => actions::run_convert(state),
        _ => return,
    }
    ev.prevent_default();
}
