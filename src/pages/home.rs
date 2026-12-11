//! The homepage, under the navigation bar: a welcome, with the shop's name
//! and tagline and the way into the shop, then the footer.
//!
//! When someone opens the homepage's own address, the welcome overlay in
//! index.html covers it until they press Enter (see assets/js/intro.js). So
//! the overlay isn't drawn here: it's there before this is.

use crate::api::Shop;
use crate::components::{Footer, name_words};
use crate::pages;
use leptos::prelude::*;

#[component]
pub fn HomePage(shop: &'static Shop) -> impl IntoView {
    let info = &shop.shop;
    view! {
        <div class="page home-page">
            <main class="home">
                <section class="window home-welcome" aria-labelledby="home-title">
                    <div class="window-body">
                        {info
                            .title
                            .clone()
                            .map(|title| view! { <p class="home-overline">{title}</p> })}
                        <h1 id="home-title" class="home-name">
                            {name_words(&info.name)}
                        </h1>
                        {info
                            .tagline
                            .clone()
                            .map(|tagline| view! { <p class="home-lore">{tagline}</p> })} <p>
                            // Whether it says Order Now follows SHOP_STATUS
                            // (see .env.example), as the shop page does.
                            <a class="btn btn-primary home-cta" href=pages::SHOP>
                                {if info.status.takes_orders() {
                                    "Order Now"
                                } else {
                                    "Browse the Shop"
                                }}
                            </a>
                        </p>
                    </div>
                </section>
            </main>
        </div>
        <Footer shop />
    }
}
