//! The theatre: a whole-screen place where something plays, such as a
//! playlist on the Live page. It has the name of what's playing at its top,
//! with a close button, then the site's divider, then whatever the page puts
//! in it.
//!
//! It's a dialog, opened as the browser's own modal, so the browser draws it
//! above everything, keeps what's behind it out of reach, closes it on
//! Escape and puts keyboard focus back where it was. While it's open the
//! page behind doesn't scroll. Its styles are in
//! assets/scss/components/_theatre.scss.

use super::hero::divider_art;
use crate::browser;
use leptos::prelude::*;

/// The id of the theatre's heading, which names the dialog.
const TITLE: &str = "theatre-title";

/// The theatre. It's open while `name` is something, and shut while it's
/// nothing. `on_close` is called once the browser has closed it, however
/// that happened: its button, Escape, or `name` becoming nothing.
///
/// A page has one, drawn once and kept: what's in it changes, and it opens
/// and closes.
#[component]
pub fn Theatre(
    #[prop(into)] name: Signal<Option<String>>,
    #[prop(into)] on_close: Callback<()>,
    children: Children,
) -> impl IntoView {
    let dialog = NodeRef::<leptos::html::Dialog>::new();
    // Whether it's open, alone, so a change of name doesn't open it again.
    let open = Memo::new(move |_| name.with(Option::is_some));

    Effect::new(move |_| {
        let open = open.get();
        browser::set_root_class("theatre-open", open);
        let Some(dialog) = dialog.get() else {
            return;
        };
        if open && !dialog.open() {
            let _ = dialog.show_modal();
        } else if !open && dialog.open() {
            dialog.close();
        }
    });
    on_cleanup(|| browser::set_root_class("theatre-open", false));

    let close = move |_| {
        if let Some(dialog) = dialog.get_untracked() {
            dialog.close();
        }
    };
    view! {
        <dialog
            class="theatre"
            node_ref=dialog
            aria-labelledby=TITLE
            on:close=move |_| on_close.run(())
        >
            <div class="window theatre-panel">
                <header class="theatre-head">
                    <h2 id=TITLE class="theatre-name">
                        {move || name.get()}
                    </h2>
                    <button
                        type="button"
                        class="btn btn-round theatre-close"
                        aria-label="Close"
                        on:click=close
                    >
                        <span class="theatre-cross" aria-hidden="true"></span>
                    </button>
                </header>
                <span
                    class="divider-line"
                    aria-hidden="true"
                    inner_html=divider_art("theatre-")
                ></span>
                {children()}
            </div>
        </dialog>
    }
}
