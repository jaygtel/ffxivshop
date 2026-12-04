//! A button in the bottom-right corner of the shop page, and of each tale's
//! page, that goes back to the top. It never shows on the first screen of
//! the page, the height of the window (where the hero used to be, before the
//! shop had a page of its own). After that:
//!
//! - where the margin beside the page content, and beside the footer's
//!   columns, has room for it (wide windows), it shows as soon as the first
//!   screen has scrolled away;
//! - where it doesn't, it would cover the page as it scrolls past, so it waits
//!   until the page is scrolled all the way down, then shows over the footer's
//!   lower band, beside its notices. If the page then grows (another tab of
//!   wares, say), that's no longer the bottom, so it hides again.
//!
//! The stacked layout (narrow screens) hides it altogether: see media.stacked
//! in assets/scss/components/_back-to-top.scss. The homepage doesn't have it.

use super::glyphs::ArrowUpIcon;
use crate::browser;
use leptos::ev;
use leptos::prelude::*;

/// The least space kept between the button and the page content, in pixels.
const CLEARANCE: f64 = 16.0;
/// The footer's right-hand column, which the button also keeps clear of: the
/// footer is as wide as the shop, wider than a tale, so on a tale's page it
/// reaches further across than the tale does.
const FOOTER_COLUMN: &str = ".footer-tales";
/// How close to the very bottom counts as scrolled all the way down, in pixels.
const BOTTOM_SLACK: f64 = 2.0;

/// `content`: the page's content, which the button keeps clear of: the
/// shop's wares and order (.market) unless another is given.
#[component]
pub fn BackToTop(#[prop(default = ".market")] content: &'static str) -> impl IntoView {
    let button = NodeRef::<leptos::html::Button>::new();
    let shown = RwSignal::new(false);

    let update = move || {
        let Some(button) = button.get_untracked() else {
            return;
        };
        // "Past" means none of the first screen is left on screen.
        let past_first_screen = browser::past_first_screen();
        // The button keeps its place while hidden, so its left edge shows how
        // much room the corner has beside the page content and the footer.
        let left = button.get_bounding_client_rect().left() - CLEARANCE;
        let room = browser::rect(content).is_some_and(|content| left >= content.right())
            && browser::rect(FOOTER_COLUMN).is_none_or(|column| left >= column.right());
        let show = past_first_screen && (room || browser::at_bottom(BOTTOM_SLACK));
        if shown.get_untracked() != show {
            shown.set(show);
        }
    };

    let on_scroll = window_event_listener(ev::scroll, move |_| update());
    let on_resize = window_event_listener(ev::resize, move |_| update());
    on_cleanup(move || {
        on_scroll.remove();
        on_resize.remove();
    });
    // The page can also change height without scrolling, when a tab or a
    // search changes the list of wares, say, which moves the bottom. This
    // also checks once the page is first laid out. It's stored with the
    // button, so it keeps watching until the button goes.
    StoredValue::new_local(browser::watch_size("body", update));

    view! {
        <button
            type="button"
            class="to-top"
            class:shown=move || shown.get()
            node_ref=button
            aria-label="Back to top"
            title="Back to top"
            on:click=move |_| {
                browser::scroll_to_top();
                browser::focus_quietly("top");
            }
        >
            <ArrowUpIcon />
        </button>
    }
}
