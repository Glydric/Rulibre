//! Keeps overlays mounted while they animate out.
//!
//! `<Show>` unmounts as soon as its condition turns false, which cuts exit
//! animations short. `use_presence` delays the unmount by [`EXIT_MS`] and
//! exposes a `leaving` flag the view turns into an `is-leaving` class.

use leptos::prelude::*;

/// Length of every exit animation; matches the `.is-leaving` rules in `style.css`.
pub const EXIT_MS: u32 = 180;

#[derive(Clone, Copy)]
pub struct Presence {
    /// Whether the content should be in the DOM.
    pub mounted: Signal<bool>,
    /// True while the content is closed but still animating out.
    pub leaving: Signal<bool>,
}

pub fn use_presence(open: impl Fn() -> bool + Send + Sync + 'static) -> Presence {
    let open = Memo::new(move |_| open());
    let lingering = RwSignal::new(false);
    Effect::new(move |was_open: Option<bool>| {
        let is_open = open.get();
        if was_open == Some(true) && !is_open {
            lingering.set(true);
            wasm_bindgen_futures::spawn_local(async move {
                gloo_timers::future::TimeoutFuture::new(EXIT_MS).await;
                lingering.set(false);
            });
        }
        is_open
    });
    Presence {
        mounted: Signal::derive(move || open.get() || lingering.get()),
        leaving: Signal::derive(move || !open.get() && lingering.get()),
    }
}

/// The latest `Some` value of `source`, so content can still render while it leaves.
pub fn latest_some<T>(source: RwSignal<Option<T>>) -> Memo<Option<T>>
where
    T: Clone + PartialEq + Send + Sync + 'static,
{
    Memo::new(move |prev: Option<&Option<T>>| source.get().or_else(|| prev.cloned().flatten()))
}
