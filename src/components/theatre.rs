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
//!
//! What's open in it is said by the page's address (`TheatreAddress`), so
//! Back closes it and the address can be shared.

use super::hero::divider_art;
use crate::browser;
use leptos::prelude::*;
use leptos_router::NavigateOptions;
use leptos_router::hooks::{use_navigate, use_query_map};

/// The id of the theatre's heading, which names the dialog.
const TITLE: &str = "theatre-title";

/// Which of a page's things is open in the theatre, kept in the page's
/// address after the `?`: `/live?playlist=…` for a playlist on the Live page.
/// The page makes one, finds its own thing by the ID in `wanted`, and gives
/// this to the `Theatre`. Every kind of thing a page opens there works the
/// same way, with its own word for `key`.
#[derive(Clone, Copy)]
pub struct TheatreAddress {
    /// The ID the address asks for, if it asks for one.
    pub wanted: Memo<Option<String>>,
    /// The page's address with nothing open.
    page: &'static str,
    /// Whether closing is a step back: the visitor opened it on this page, or
    /// the page was put under it when they arrived by its address.
    step_back: StoredValue<bool>,
    /// Whether the page was arrived at with something already in its address.
    arrived_open: StoredValue<bool>,
}

impl TheatreAddress {
    /// For the page at `page`, with `key` naming what's open.
    pub fn new(page: &'static str, key: &'static str) -> Self {
        let query = use_query_map();
        let wanted = Memo::new(move |_| query.read().get(key));
        Self {
            wanted,
            page,
            step_back: StoredValue::new(false),
            arrived_open: StoredValue::new(wanted.with_untracked(Option::is_some)),
        }
    }

    /// The visitor pressed something on this page that opens the theatre.
    pub fn pressed(self) {
        self.step_back.set_value(true);
    }

    /// The theatre has opened. A visitor who arrived by the address of what's
    /// open has no step on this site to go back to. The page is put under
    /// the theatre for them, once, so Back closes it and stays on the page,
    /// as it does for one who opened it here.
    fn opened(self) {
        if self.arrived_open.get_value() {
            self.arrived_open.set_value(false);
            if browser::put_under(self.page) {
                self.step_back.set_value(true);
            }
        }
    }
}

/// The site's divider for a page to draw between the parts of what it puts
/// in the theatre, as the theatre draws one under its name.
#[component]
pub fn TheatreDivider() -> impl IntoView {
    view! {
        <span
            class="divider-line"
            aria-hidden="true"
            inner_html=divider_art("theatre-part-")
        ></span>
    }
}

/// The theatre. It's open while `name` is something, and shut while it's
/// nothing: the page works that out from `address`, which says what the
/// page's address asks for.
///
/// A page has one, drawn once and kept: what's in it changes, and it opens
/// and closes.
#[component]
pub fn Theatre(
    #[prop(into)] name: Signal<Option<String>>,
    address: TheatreAddress,
    children: Children,
) -> impl IntoView {
    let navigate = use_navigate();
    let dialog = NodeRef::<leptos::html::Dialog>::new();
    // Whether it's open, alone, so a change of name doesn't open it again.
    let open = Memo::new(move |_| name.with(Option::is_some));

    Effect::new(move |_| {
        let open = open.get();
        browser::set_root_class("theatre-open", open);
        if open {
            address.opened();
        }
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

    // Once the browser has closed it, by its button or Escape, what was open
    // is taken out of the address. That's a step back where there's one to
    // take, so Back doesn't open it again. Where there isn't, the address is
    // changed where it is. Closed by Back, the address has changed already.
    let closed = move |_| {
        if !open.get_untracked() {
            return;
        }
        if address.step_back.get_value() {
            browser::back();
        } else {
            navigate(
                address.page,
                NavigateOptions {
                    replace: true,
                    scroll: false,
                    ..NavigateOptions::default()
                },
            );
        }
    };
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
            on:close=closed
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
