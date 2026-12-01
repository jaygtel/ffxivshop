//! Aether & Allure: an FFXIV crafting shop, written in Rust and compiled to
//! WebAssembly with Leptos. Everything it shows comes from shop.toml.

mod app;
mod basket;
mod browser;
mod components;
mod details;
mod message;
mod model;
mod order;
mod pages;
mod prices;
// Tales From Eorzea's addresses, cards and tales, shared with the tales
// service (tales/). Some of it, such as the Tales card, is only the
// service's.
#[allow(dead_code)]
mod tales;
// Fills in shop.toml's ${SHOP_…} values (see src/details.rs). Its .env
// reading is for build.rs and the orders service: the site never reads .env.
#[allow(dead_code)]
mod vars;

use app::App;
use leptos::prelude::*;

fn main() {
    console_error_panic_hook::set_once();
    // The market prices and the shop details come first, side by side, so the
    // page never shows one price or contact and then another. Without the
    // prices, shop.toml's are used; without the details, the ones build.rs
    // found (see src/details.rs).
    wasm_bindgen_futures::spawn_local(async {
        let (prices, details) = browser::both(
            browser::fetch_text(prices::ADDRESS, prices::WAIT_MS),
            browser::fetch_text(details::ADDRESS, prices::WAIT_MS),
        )
        .await;
        let prices = match prices.map(|text| prices::read(&text)) {
            Some(Ok(prices)) => prices,
            Some(Err(problem)) => {
                leptos::logging::warn!(
                    "{} isn't readable ({problem}); using shop.toml's prices",
                    prices::ADDRESS
                );
                None
            }
            None => None,
        };
        let details = match details.map(|text| details::read(&text)) {
            Some(Ok(details)) => details,
            Some(Err(problem)) => {
                leptos::logging::warn!(
                    "{} isn't readable ({problem}); using the details the site was built with",
                    details::ADDRESS
                );
                None
            }
            None => None,
        };
        leptos::mount::mount_to_body(move || view! { <App prices details /> });
    });
}
