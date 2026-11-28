//! Cover grid sizing that ignores the details panel.
//!
//! Columns and card width are computed for the width the library has with
//! the details panel open. Opening or closing the panel then changes only the
//! spacing between covers (`justify-content: space-between`), never the rows,
//! columns or card size. Only a window resize relayouts the grid.

use leptos::html::Div;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement};

use crate::state::AppState;

#[derive(Clone, Copy, Debug, PartialEq)]
struct GridLayout {
    columns: u32,
    card_width: f64,
}

impl GridLayout {
    fn style(self) -> String {
        format!(
            "--grid-cols:{};--card-w:{:.2}px",
            self.columns, self.card_width
        )
    }
}

/// Inline style fixing the grid's columns; `None` until the grid is measured.
pub fn use_grid_layout(grid: NodeRef<Div>) -> Signal<Option<String>> {
    let layout = RwSignal::new(None::<GridLayout>);
    let update = move || {
        if let Some(el) = grid.get_untracked() {
            layout.set(measure(&el));
        }
    };
    // The node exists before it is laid out; measure on the next frame.
    Effect::new(move |_| {
        if grid.get().is_some() {
            request_animation_frame(update);
        }
    });
    // Resizing a side panel changes the library's width just like a window resize.
    let ui = expect_context::<AppState>().ui;
    Effect::new(move |_| {
        ui.sidebar_width.track();
        ui.inspector_width.track();
        request_animation_frame(update);
    });
    let listener = window_event_listener(leptos::ev::resize, move |_| update());
    on_cleanup(move || listener.remove());
    Signal::derive(move || layout.get().map(GridLayout::style))
}

fn measure(grid: &Element) -> Option<GridLayout> {
    let style = web_sys::window()?.get_computed_style(grid).ok()??;
    let px = |name: &str| -> Option<f64> {
        let value = style.get_property_value(name).ok()?;
        value.trim().trim_end_matches("px").parse().ok()
    };
    let (card_min, gap, pad) = (px("--card-min")?, px("--grid-gap-x")?, px("--grid-pad-x")?);
    let width = layout_width(grid)? - 2.0 * pad;
    let columns = ((width + gap) / (card_min + gap)).floor().max(1.0);
    let card_width = ((width - (columns - 1.0) * gap) / columns).max(0.0);
    Some(GridLayout {
        columns: columns as u32,
        card_width,
    })
}

/// Width of the grid's scroll area with the details panel fully open.
///
/// The library and the panel's column always add up to the same width, so
/// this holds mid-animation too. When the panel floats (narrow windows) its
/// column is as wide as the panel itself and the difference is zero.
fn layout_width(grid: &Element) -> Option<f64> {
    let scroll = grid.parent_element()?;
    let doc = grid.owner_document()?;
    let column = doc.query_selector(".inspector").ok()??;
    let panel = doc
        .query_selector(".inspector__panel")
        .ok()??
        .dyn_into::<HtmlElement>()
        .ok()?;
    let width = scroll.client_width() + column.client_width() - panel.offset_width();
    Some(f64::from(width))
}
