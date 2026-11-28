use leptos::prelude::*;

use crate::actions;
use crate::components::cover::Cover;
use crate::components::presence::use_presence;
use crate::state::{AppState, ConvertTarget, Mode};

#[component]
pub fn Convert() -> impl IntoView {
    let state = expect_context::<AppState>();
    let presence = use_presence(move || state.ui.mode.get() == Mode::Convert);

    view! {
        <Show when=move || presence.mounted.get() fallback=|| ()>
            <div class="scrim" class:is-leaving=presence.leaving
                on:click=move |_| actions::close_convert(state)>
                <div class="sheet" role="dialog" aria-modal="true" aria-labelledby="convert-title"
                    on:click=|ev| ev.stop_propagation()>
                    <SheetHeader />
                    <TargetList />
                    <ConvertError />
                    <SheetFooter />
                </div>
            </div>
        </Show>
    }
}

#[component]
fn SheetHeader() -> impl IntoView {
    let state = expect_context::<AppState>();
    move || {
        let book = state.convert.book.get()?;
        Some(view! {
            <header class="sheet__header">
                <Cover book=book.clone() />
                <div>
                    <h2 id="convert-title" class="sheet__title">"Convert “"{book.title.clone()}"”"</h2>
                    <p class="sheet__subtitle">"Available as "{book.formats.clone()}</p>
                </div>
            </header>
        })
    }
}

#[component]
fn TargetList() -> impl IntoView {
    let state = expect_context::<AppState>();
    let convert = state.convert;
    let loading = move || convert.busy.get() && convert.targets.with(Vec::is_empty);
    let items = move || {
        convert
            .targets
            .get()
            .into_iter()
            .enumerate()
            .collect::<Vec<_>>()
    };

    view! {
        <Show when=move || !loading() fallback=|| view! {
            <div class="sheet__loading"><div class="spinner"></div></div>
        }>
            <div class="target-grid" role="radiogroup" aria-label="Target format">
                <For each=items key=|(i, t)| format!("{i}:{}", t.format)
                    children=move |(i, target)| target_option(state, i, target) />
            </div>
        </Show>
    }
}

fn target_option(state: AppState, index: usize, target: ConvertTarget) -> impl IntoView {
    let convert = state.convert;
    let checked = move || convert.selected.get() == index;
    view! {
        <button class="target" role="radio" aria-checked=move || checked().to_string()
            class:is-selected=checked
            disabled=move || convert.busy.get()
            on:click=move |_| convert.selected.set(index)
            on:dblclick=move |_| actions::run_convert(state)>
            <span class="target__format">{target.format}</span>
            <span class="target__tool">"via "{target.tool}</span>
        </button>
    }
}

#[component]
fn ConvertError() -> impl IntoView {
    let state = expect_context::<AppState>();
    move || {
        state
            .convert
            .error
            .get()
            .map(|err| view! { <p class="sheet__error" role="alert">{err}</p> })
    }
}

#[component]
fn SheetFooter() -> impl IntoView {
    let state = expect_context::<AppState>();
    let convert = state.convert;
    let has_targets = move || !convert.targets.with(Vec::is_empty);
    let converting = move || convert.busy.get() && has_targets();
    let label = move || {
        let format = convert
            .targets
            .with(|t| t.get(convert.selected.get()).map(|t| t.format.clone()));
        match (converting(), format) {
            (true, _) => "Converting…".to_string(),
            (false, Some(f)) => format!("Convert to {f}"),
            (false, None) => "Convert".to_string(),
        }
    };

    view! {
        <footer class="sheet__footer">
            <button class="button" disabled=converting
                on:click=move |_| actions::close_convert(state)>
                {move || if has_targets() { "Cancel" } else { "Close" }}
            </button>
            <Show when=has_targets fallback=|| ()>
                <button class="button button--primary" disabled=move || convert.busy.get()
                    on:click=move |_| actions::run_convert(state)>
                    <Show when=converting fallback=|| ()>
                        <span class="spinner spinner--inline"></span>
                    </Show>
                    {label}
                </button>
            </Show>
        </footer>
    }
}
