use crate::api::Shop;
use crate::browser;
use crate::components::{AetherSky, MenuOpen, SiteNav};
use crate::order::Order;
use crate::pages::{
    self, ContactPage, HomePage, LivePage, MessageDraft, ShopPage, TalePage, TalesKept, TalesPage,
};
use crate::tales;
use leptos::prelude::*;
use leptos_router::components::{Redirect, Route, Router, Routes};
use leptos_router::hooks::use_location;
use leptos_router::{NavigateOptions, path};

/// What the page says when the orders service can't send it the shop.
const CANNOT_LOAD: &str = "The shop cannot be loaded right now. Please try again in a few minutes.";

/// `shop`: the shop as the orders service sent it when the site opened, if
/// it could be loaded (see src/main.rs). The orders service has checked it
/// already. Without it there's nothing to show but a note saying so, as
/// nothing about the shop is built into the site.
#[component]
pub fn App(shop: Option<Shop>) -> impl IntoView {
    let Some(shop) = shop else {
        return view! { <CannotLoad /> }.into_any();
    };
    if !shop.shop.demo && !shop.unset.is_empty() {
        leptos::logging::warn!(
            "The live site leaves out what the server's .env doesn't set: {}",
            shop.unset.join(", ")
        );
    }
    // The shop's details never change while the site is open, so they live
    // for the whole visit and every page can borrow them. (When the shop has
    // changed under an order, the page loads again: see the order slip.)
    let shop: &'static Shop = Box::leak(Box::new(shop));
    view! { <Site shop /> }.into_any()
}

/// The whole site while the shop can't be loaded: the orders service is
/// down, or the visitor is offline. Try again loads the page afresh, which
/// asks for the shop again.
#[component]
fn CannotLoad() -> impl IntoView {
    view! {
        <AetherSky />
        <main class="page">
            <section class="window" aria-labelledby="cannot-load-title">
                <header class="window-title">
                    <h1 id="cannot-load-title">"The shop cannot be loaded"</h1>
                </header>
                <div class="window-body">
                    <p class="lede" role="status">
                        {CANNOT_LOAD}
                    </p>
                    <p>
                        <button
                            type="button"
                            class="btn btn-primary"
                            on:click=|_| browser::reload()
                        >
                            "Try again"
                        </button>
                    </p>
                </div>
            </section>
        </main>
    }
}

/// Every page, with the sky behind, and the navigation bar above all but the
/// homepage. Moving between pages doesn't reload the site: the router swaps
/// the page and updates the address, and Back and Forward work as usual.
#[component]
fn Site(shop: &'static Shop) -> impl IntoView {
    // The order lasts the whole visit, whichever page is showing, and so do
    // a message being written on the contact page and the tales' cards.
    let order = Order::new(shop);
    let draft = MessageDraft::new();
    let tales_kept = TalesKept::new();
    // Every page's footer shows the newest tales' pictures from those cards.
    provide_context(tales_kept);
    let menu_open = RwSignal::new(false);
    provide_context(MenuOpen(menu_open));
    // While the menu is open, the page behind it doesn't scroll (see
    // assets/scss/components/_site-nav.scss).
    Effect::new(move |_| browser::set_root_class("menu-open", menu_open.get()));

    view! {
        <Router>
            <AetherSky />
            <NavBar shop />
            <PageChanges shop />
            // While the menu is open, nothing behind it can be reached.
            <div class="site-content" inert=move || menu_open.get()>
                // The addresses here must match those in src/pages/mod.rs.
                <Routes fallback=|| view! { <NotFound /> }>
                    <Route path=path!("/") view=move || view! { <HomePage shop /> } />
                    // The homepage by its file name, as some links and tools
                    // ask for it, goes to the homepage's own address.
                    <Route
                        path=path!("/index.html")
                        view=|| {
                            view! {
                                <Redirect
                                    path=pages::HOME
                                    options=NavigateOptions {
                                        replace: true,
                                        ..NavigateOptions::default()
                                    }
                                />
                            }
                        }
                    />
                    // The shop page shows itself (below), as it stays in the
                    // site once opened: see src/pages/shop.rs.
                    <Route path=path!("/shop") view=|| () />
                    <Route
                        path=path!("/tales")
                        view=move || view! { <TalesPage shop kept=tales_kept /> }
                    />
                    <Route path=path!("/tales/:slug") view=move || view! { <TalePage shop /> } />
                    <Route path=path!("/live") view=move || view! { <LivePage shop /> } />
                    <Route
                        path=path!("/contact")
                        view=move || view! { <ContactPage shop draft /> }
                    />
                </Routes>
                <ShopPage shop order />
            </div>
        </Router>
    }
}

/// The navigation bar, on every page but the homepage.
#[component]
fn NavBar(shop: &'static Shop) -> impl IntoView {
    let location = use_location();
    let on_home = move || location.pathname.with(|path| path == pages::HOME);
    view! {
        <Show when=move || !on_home()>
            <SiteNav shop />
        </Show>
    }
}

/// Keeps the browser tab's title and the page's canonical address in step
/// with the page showing. (Each tale's page sets its own, once the tale has
/// come: see src/pages/tales.rs.) After a move to another page, it also
/// closes the menu and moves keyboard focus: back on the homepage to Order
/// Now (the hero shows finished, as its opening only plays when the site is
/// opened there), and elsewhere to the top, as opening a page does.
#[component]
fn PageChanges(shop: &'static Shop) -> impl IntoView {
    let location = use_location();
    let MenuOpen(menu_open) = expect_context::<MenuOpen>();
    Effect::new(move |before: Option<String>| {
        let path = pages::page_address(&location.pathname.get()).to_string();
        if menu_open.get_untracked() {
            menu_open.set(false);
        }
        if tales::slug_at(&path).is_none() {
            browser::set_title(&pages::title(&path, &shop.shop.name));
            // Search engines learn each page's own address from this.
            let canonical = pages::name(&path).and_then(|_| shop.site.url(&path));
            browser::set_canonical(canonical.as_deref());
        }
        if before.is_some_and(|before| before != path) {
            let home = path == pages::HOME;
            // Once the new page is on screen.
            request_animation_frame(move || {
                if home {
                    browser::focus_first(".hero-cta");
                } else {
                    browser::focus_quietly("top");
                }
            });
        }
        path
    });
}

/// Only seen while working on the site (trunk serve), at an address with no
/// page: on the server, nginx answers those itself.
#[component]
fn NotFound() -> impl IntoView {
    view! {
        <main class="page">
            <section class="window">
                <header class="window-title">
                    <h1>"Page not found"</h1>
                </header>
                <div class="window-body">
                    <p class="lede">"There is no page at this address."</p>
                    <p>
                        <a href=pages::HOME>"Go to the homepage"</a>
                    </p>
                </div>
            </section>
        </main>
    }
}

#[cfg(test)]
mod tests {
    use super::CANNOT_LOAD;

    #[test]
    fn its_words_are_plain_english() {
        assert!(!CANNOT_LOAD.contains("n't"), "{CANNOT_LOAD}");
    }
}
