use leptos::ev;
use leptos::prelude::*;
use web_sys::MouseEvent;

use crate::state::PanelWidth;

/// Which edge of its panel the handle sits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
}

impl Edge {
    fn class(self) -> &'static str {
        match self {
            Edge::Left => "resize-handle resize-handle--left",
            Edge::Right => "resize-handle resize-handle--right",
        }
    }

    /// Width change for a pointer move of `dx`: a left edge grows as it moves left.
    fn grow(self, dx: f64) -> f64 {
        match self {
            Edge::Left => -dx,
            Edge::Right => dx,
        }
    }
}

#[derive(Clone, Copy)]
struct Drag {
    start_x: f64,
    start_width: f64,
}

/// Vertical drag handle on one edge of a positioned parent panel.
/// Dragging sets `width` within `panel`'s range; double-click restores the default.
#[component]
pub fn ResizeHandle(width: RwSignal<f64>, panel: PanelWidth, edge: Edge) -> impl IntoView {
    let drag = RwSignal::new(None::<Drag>);
    let on_move = window_event_listener(ev::mousemove, move |ev| {
        if let Some(d) = drag.get_untracked() {
            let dx = f64::from(ev.client_x()) - d.start_x;
            width.set(panel.clamp(d.start_width + edge.grow(dx)));
        }
    });
    let on_up = window_event_listener(ev::mouseup, move |_| {
        if drag.get_untracked().is_some() {
            drag.set(None);
        }
    });
    on_cleanup(move || {
        on_move.remove();
        on_up.remove();
    });

    let on_down = move |ev: MouseEvent| {
        if ev.button() != 0 {
            return;
        }
        ev.prevent_default();
        drag.set(Some(Drag {
            start_x: f64::from(ev.client_x()),
            start_width: width.get_untracked(),
        }));
    };
    let dragging = move || drag.get().is_some();

    view! {
        <div class=edge.class() class:is-active=dragging
            role="separator" aria-orientation="vertical"
            aria-valuemin=panel.min aria-valuemax=panel.max
            aria-valuenow=move || width.get().round()
            title="Drag to resize, double-click to reset"
            on:mousedown=on_down
            on:dblclick=move |_| width.set(panel.default) />
        // Keeps the resize cursor and blocks hover/selection while dragging.
        <Show when=dragging>
            <div class="resize-overlay" />
        </Show>
    }
}
