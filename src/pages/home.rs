//! The homepage, under the navigation bar, in sections: the welcome; what the
//! shop crafts; a few wares shown off; how ordering works; Sigrid's own
//! introduction; her livestreams; and a last way into the shop. The footer
//! follows, so nothing it holds (the newest tales, the profiles, the mailing
//! list) is repeated here.
//!
//! When someone opens the homepage's own address, the welcome overlay in
//! index.html covers it until they press Enter (see assets/js/intro.js). So
//! the overlay isn't drawn here: it's there before this is.

use super::live::{heading, time_left};
use crate::api::{Shop, gil};
use crate::browser;
use crate::components::{
    Crafters, Footer, GilIcon, GlyphIcon, LodestoneIcon, XIcon, YouTubeIcon, how_to_order,
    name_words,
};
use crate::display::{self, SocialSite, icon_url};
use crate::live::{self, Live, State};
use crate::pages;
use crate::tales::{self, Author};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::time::Duration;

/// How long the homepage waits for the tales service, which sends Sigrid's
/// picture and the livestreams. Neither holds the page up: each section fills
/// in when its answer comes.
const WAIT_MS: i32 = 15_000;
/// How often the time left until a stream is worked out again.
const COUNT_EVERY: Duration = Duration::from_secs(20);

/// Sigrid's picture for when the tales service can't send the one from her
/// Ghost profile. It's Aether & Allure's own picture of her, not code: all
/// rights reserved, and not covered by the BSD licence (see docs/NOTICE.md).
const SIGRID_PICTURE: &str = "/assets/img/sigrid.webp";

// Sigrid's introduction, in her own words, as she writes her tales. Like the
// tales, the words are Jason Telford's, all rights reserved, and not covered
// by the BSD licence (see docs/NOTICE.md). If you reuse this file, write your
// own in their place.
const MEET_SIGRID: [&str; 4] = [
    "I am Sigrid Halvorsen, Master Artisan of Aether & Allure. Most days you will find me at my workbench, with the kettle on and something half finished in my hands.",
    "I make gear for fighters and gatherers, meals for long roads and furnishings for the homes you come back to. Years at the bench have taught me that good work is slow work, and that every stitch and rivet must earn its place.",
    "When the work is done, I write my travels down in my journal. Some evenings I leave the workshop door open, so you can watch the road unfold as I walk it.",
    "Pull up a chair. Tell me what you need, and I will see it made.",
];

/// The words on the way into the shop: Order Now while it takes orders, and
/// Browse the Shop while it's closed (SHOP_STATUS in .env.example).
fn way_in(shop: &Shop) -> &'static str {
    if shop.shop.status.takes_orders() {
        "Order Now"
    } else {
        "Browse the Shop"
    }
}

/// The welcome: the shop's title, name and tagline, and the way in.
fn welcome_view(shop: &'static Shop) -> impl IntoView {
    let info = &shop.shop;
    view! {
        <section class="window home-welcome" aria-labelledby="home-title">
            <div class="window-body">
                {info.title.clone().map(|title| view! { <p class="home-overline">{title}</p> })}
                <h1 id="home-title" class="home-name">
                    {name_words(&info.name)}
                </h1>
                {info.tagline.clone().map(|tagline| view! { <p class="home-lore">{tagline}</p> })}
                <p>
                    <a class="btn btn-primary btn-large" href=pages::SHOP>
                        {way_in(shop)}
                    </a>
                </p>
            </div>
        </section>
    }
}

/// What the shop crafts: the crafting jobs and their levels, then a card for
/// each kind of ware, which opens the shop at that kind.
fn crafts_view(shop: &'static Shop) -> impl IntoView {
    let kinds = shop
        .categories
        .iter()
        .filter_map(|category| {
            let count = shop
                .items
                .iter()
                .filter(|item| item.category == category.key)
                .count();
            // A kind with nothing on sale has nothing to open.
            (count > 0).then(|| {
                let wares = if count == 1 {
                    "1 ware".to_string()
                } else {
                    format!("{count} wares")
                };
                view! {
                    <li class="window home-kind">
                        <span class="slot" aria-hidden="true">
                            <GlyphIcon glyph=category.glyph />
                        </span>
                        <span class="home-kind-words">
                            <a
                                class="home-kind-name"
                                href=format!("{}#{}", pages::SHOP, category.key)
                            >
                                {category.label.clone()}
                            </a>
                            <span class="home-kind-count">{wares}</span>
                        </span>
                    </li>
                }
            })
        })
        .collect_view();
    view! {
        <section class="home-shelf" aria-labelledby="home-crafts-title">
            <header class="home-shelf-title">
                <h2 id="home-crafts-title">"What I craft"</h2>
            </header>
            <Crafters shop />
            <ul class="home-kinds">{kinds}</ul>
        </section>
    }
}

/// A few wares shown off (display::featured says which): each with its icon,
/// name, kind and price. The whole card is one link, which opens the shop
/// with a search for that ware, so the list shows it alone (or with any
/// other ware whose name holds its name). The ware has its Eorzea Database
/// link there.
fn featured_view(shop: &'static Shop) -> Option<impl IntoView> {
    let featured = display::featured(shop);
    if featured.is_empty() {
        return None;
    }
    let cards = featured
        .into_iter()
        .map(|index| {
            let item = &shop.items[index];
            let category = shop.category(&item.category);
            let glyph = category.map(|c| c.glyph).unwrap_or_default();
            let kind = category.map(|c| c.label.clone()).unwrap_or_default();
            let icon = item.icon.filter(|_| shop.shop.icons).map(icon_url);
            let icon_failed = RwSignal::new(false);
            view! {
                <li class="window home-ware">
                    <span class="slot" aria-hidden="true">
                        <GlyphIcon glyph />
                        {icon
                            .map(|src| {
                                view! {
                                    <img
                                        src=src
                                        alt=""
                                        width="40"
                                        height="40"
                                        loading="lazy"
                                        decoding="async"
                                        class:gone=move || icon_failed.get()
                                        on:error=move |_| icon_failed.set(true)
                                    />
                                }
                            })}
                    </span>
                    <h3 class="home-ware-name">
                        <a href=pages::shop_search(&item.name)>{item.name.clone()}</a>
                    </h3>
                    <p class="home-ware-kind">{kind}</p>
                    {item
                        .standard
                        .map(|price| {
                            view! {
                                <p class="home-ware-price">
                                    <GilIcon />
                                    <span>{gil(price)}</span>
                                    <span class="home-ware-gil">"gil"</span>
                                </p>
                            }
                        })}
                </li>
            }
        })
        .collect_view();
    Some(view! {
        <section class="home-shelf" aria-labelledby="home-featured-title">
            <header class="home-shelf-title">
                <h2 id="home-featured-title">"Featured wares"</h2>
                <a class="btn home-shelf-more" href=pages::SHOP>
                    "See all the wares"
                </a>
            </header>
            <ul class="home-wares">{cards}</ul>
        </section>
    })
}

/// How ordering works, a step at a time, as Request a craft lists them on
/// the shop page.
fn ordering_view(shop: &'static Shop) -> impl IntoView {
    view! {
        <section class="window home-ordering" aria-labelledby="home-ordering-title">
            <header class="window-title">
                <h2 id="home-ordering-title">"How to order"</h2>
            </header>
            <div class="window-body">
                <ol class="steps">
                    {how_to_order(shop)
                        .into_iter()
                        .map(|step| view! { <li>{step}</li> })
                        .collect_view()}
                </ol>
            </div>
        </section>
    }
}

/// A round icon under Sigrid's picture, to one of her profiles elsewhere.
fn profile_view(address: String, label: String, icon: AnyView) -> impl IntoView {
    view! {
        <li>
            <a
                class="social-icon"
                href=address
                target="_blank"
                rel="noopener"
                aria-label=label.clone()
                title=label
            >
                {icon}
            </a>
        </li>
    }
}

/// Sigrid's introduction, with her picture beside it: the one on her Ghost
/// profile, which the tales service sends, or else the site's own. Under her
/// picture, round icons to her Lodestone profile, the YouTube channel and her
/// X profile, each where the shop has one, on a row with the way to her
/// tales.
///
/// The Lodestone and X addresses are the footer's (SHOP_LODESTONE_PROFILE
/// and SHOP_X_PROFILE in .env.example). The channel's is made from the
/// handle the tales service sends with the livestreams (YOUTUBE_CHANNEL), so
/// the handle is set in one place; its button comes with that answer, and
/// is left out for the sample.
fn sigrid_view(
    shop: &'static Shop,
    author: RwSignal<Option<Author>>,
    streams: RwSignal<Option<Live>>,
) -> impl IntoView {
    // Only the addresses the footer would link to (display::profiles).
    let profiles = display::profiles(&shop.social);
    let profile = |wanted: SocialSite| {
        profiles
            .iter()
            .find(|(site, _)| *site == wanted)
            .map(|(_, address)| address.clone())
    };
    let lodestone = profile(SocialSite::Lodestone).map(|address| {
        profile_view(
            address,
            format!("{} on the Lodestone", shop.shop.owner),
            view! { <LodestoneIcon /> }.into_any(),
        )
    });
    let youtube = move || {
        let live = streams.get().filter(|live| !live.sample)?;
        let address = live::channel_address(&live.channel)?;
        Some(profile_view(
            address,
            "YouTube".to_string(),
            view! { <YouTubeIcon /> }.into_any(),
        ))
    };
    let x = profile(SocialSite::X).map(|address| {
        profile_view(
            address,
            "X (formerly Twitter)".to_string(),
            view! { <XIcon /> }.into_any(),
        )
    });
    // The site's own picture until hers comes, if it does, and again if
    // hers can't be loaded.
    let failed = RwSignal::new(false);
    let picture = move || {
        let hers = author
            .get()
            .and_then(|author| author.picture)
            .filter(|_| !failed.get());
        match hers {
            Some(picture) => view! {
                <img
                    src=picture.src
                    srcset=picture.srcset
                    sizes="200px"
                    alt=""
                    width="200"
                    height="200"
                    on:error=move |_| failed.set(true)
                />
            }
            .into_any(),
            None => view! { <img src=SIGRID_PICTURE alt="" width="200" height="200" /> }.into_any(),
        }
    };
    view! {
        <section class="window home-sigrid" aria-labelledby="home-sigrid-title">
            <header class="window-title">
                <h2 id="home-sigrid-title">"Meet Sigrid"</h2>
            </header>
            <div class="window-body">
                // Her picture, with a line like the one between the footer's
                // panels, lying down, under it (the styles draw it).
                <div class="home-portrait" aria-hidden="true">
                    {picture}
                </div>
                <div class="home-sigrid-words">
                    {MEET_SIGRID.into_iter().map(|words| view! { <p>{words}</p> }).collect_view()}
                </div>
                <ul class="home-profiles">{lodestone} {youtube} {x}</ul>
                <p class="home-sigrid-read">
                    <a class="btn btn-large" href=pages::TALES>
                        // "Read The Tales" where there's room for it (the
                        // styles hide "The" beside her picture).
                        <span>"Read " <span class="home-read-the">"The "</span> "Tales"</span>
                    </a>
                </p>
            </div>
        </section>
    }
}

/// The livestreams: the stream that's live or coming next, with its time,
/// and the way to the Live page. Nothing until the tales service has sent a
/// stream, and nothing for the sample it sends before a channel is set.
fn live_view(live: RwSignal<Option<Live>>, now: RwSignal<f64>) -> impl IntoView {
    move || {
        let stream = live.get().filter(|live| !live.sample)?.feature?;
        let state = stream.state;
        let on_air = state == State::Live;
        let when = match state {
            State::Live => Some(view! { <p class="live-when">"On air now."</p> }.into_any()),
            State::Upcoming => stream.starts.as_deref().and_then(|starts| {
                let at = browser::milliseconds(starts)?;
                let written = browser::local_time(starts, false)?;
                Some(
                    view! {
                        <p class="live-when">
                            <time datetime=starts.to_string()>{written}</time>
                            <span class="tale-dot" aria-hidden="true">
                                "◆"
                            </span>
                            <span class="live-left">
                                {move || time_left((at - now.get()) / 1000.0)}
                            </span>
                        </p>
                    }
                    .into_any(),
                )
            }),
            State::Ended => None,
        };
        Some(view! {
            <section class="window home-live" class:on-air=on_air aria-labelledby="home-live-title">
                <header class="window-title">
                    <h2 id="home-live-title">{heading(state)}</h2>
                    {on_air
                        .then(|| {
                            view! {
                                <span class="live-mark">
                                    <span class="live-dot" aria-hidden="true"></span>
                                    "Live"
                                </span>
                            }
                        })}
                </header>
                <div class="window-body">
                    <h3 class="live-title">{stream.video.title.clone()}</h3>
                    {when}
                    <p>
                        <a class="btn btn-large" href=pages::LIVE>
                            {if on_air { "Watch it live" } else { "See the livestreams" }}
                        </a>
                    </p>
                </div>
            </section>
        })
    }
}

/// The last way into the shop, at the foot of the page.
fn closing_view(shop: &'static Shop) -> impl IntoView {
    view! {
        <section class="home-closing" aria-labelledby="home-closing-title">
            <h2 id="home-closing-title">"Something made just for you"</h2>
            <p class="home-lore">"Browse the wares, or ask for a craft of your own."</p>
            <p>
                <a class="btn btn-primary btn-large" href=pages::SHOP>
                    {way_in(shop)}
                </a>
            </p>
        </section>
    }
}

#[component]
pub fn HomePage(shop: &'static Shop) -> impl IntoView {
    let author = RwSignal::new(None::<Author>);
    let streams = RwSignal::new(None::<Live>);
    let now = RwSignal::new(browser::now());
    // Sigrid's picture and the livestreams, from the tales service. Without
    // an answer, her picture is the site's own and the livestreams' section
    // is left out.
    spawn_local(async move {
        if let Some((200, text)) = browser::get_text(tales::AUTHOR_ADDRESS, WAIT_MS).await {
            author.set(serde_json::from_str(&text).ok());
        }
    });
    spawn_local(async move {
        if let Some((200, text)) = browser::get_text(live::API_ADDRESS, WAIT_MS).await {
            streams.set(serde_json::from_str(&text).ok());
        }
    });
    let counting = set_interval_with_handle(move || now.set(browser::now()), COUNT_EVERY).ok();
    on_cleanup(move || {
        if let Some(timer) = counting {
            timer.clear();
        }
    });

    view! {
        <div class="page home-page">
            <main class="home">
                {welcome_view(shop)} {crafts_view(shop)} {featured_view(shop)} {ordering_view(shop)}
                {sigrid_view(shop, author, streams)} {live_view(streams, now)} {closing_view(shop)}
            </main>
        </div>
        <Footer shop />
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sigrid_speaks_for_herself_in_plain_english() {
        for words in MEET_SIGRID {
            assert!(!words.contains("n't"), "{words}");
            // In the first person, never the third.
            assert!(
                !words.contains("Sigrid is") && !words.contains(" she ") && !words.contains("She ")
            );
        }
        assert!(MEET_SIGRID[0].starts_with("I am Sigrid Halvorsen"));
    }

    #[test]
    fn the_way_in_follows_whether_the_shop_takes_orders() {
        let mut shop = crate::sample_shop();
        assert_eq!(way_in(&shop), "Order Now");
        shop.shop.status = crate::api::Status::Closed;
        assert_eq!(way_in(&shop), "Browse the Shop");
    }
}
