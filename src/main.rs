//! Aether & Allure: an FFXIV crafting shop, written in Rust and compiled to
//! WebAssembly with Leptos. Everything it shows about the shop comes from
//! the orders service, which reads it from the shop folder on the server
//! (GET /api/shop). Nothing about the shop is built into the site.

mod app;
mod browser;
mod components;
mod display;
mod order;
mod pages;

// The shop's own code, shared with the services (core/): what the page is
// sent, and the rules for an order, a message, the Tales pages and the Live
// page.
use shop_core::{api, basket, ids, live, message, tales};

use app::App;
use leptos::prelude::*;

/// How long the page waits for the orders service to send the shop.
const SHOP_WAIT_MS: i32 = 10_000;

fn main() {
    console_error_panic_hook::set_once();
    // The shop comes first, so the page never shows one price or contact and
    // then another. If it can't be loaded, the page says so.
    wasm_bindgen_futures::spawn_local(async {
        let shop = load_shop().await;
        leptos::mount::mount_to_body(move || view! { <App shop /> });
    });
}

/// Asks the orders service for the shop. None when it can't be reached, or
/// its answer isn't a shop.
async fn load_shop() -> Option<api::Shop> {
    let (status, text) = browser::get_text(api::ADDRESS, SHOP_WAIT_MS).await?;
    if status != 200 {
        leptos::logging::warn!("{} answered {status}", api::ADDRESS);
        return None;
    }
    match serde_json::from_str(&text) {
        Ok(shop) => Some(shop),
        Err(problem) => {
            leptos::logging::warn!("{} isn't readable ({problem})", api::ADDRESS);
            None
        }
    }
}

/// The sample shop in the repository, exactly as the orders service sends it
/// to the page (core/tests/sample-shop.json), for the tests.
#[cfg(test)]
pub fn sample_shop() -> api::Shop {
    serde_json::from_str(include_str!("../core/tests/sample-shop.json")).unwrap()
}
