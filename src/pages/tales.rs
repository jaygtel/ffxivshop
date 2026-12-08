//! The Tales pages: Tales From Eorzea, Sigrid Halvorsen's journal. The tales
//! are written in Ghost, and the tales service (tales/) reads them from it,
//! cleaning each tale on the server. /tales shows a card for each tale,
//! newest first, a page of cards at a time, and /tales/<slug> shows a tale.
//! core/src/tales.rs, in shop-core, has what the pages and the service share.
//!
//! The service also gives each page its own title and link-preview tags
//! when it's first opened (tales/src/page.rs); the pages keep the title in
//! step as the visitor moves around.

use super::TALES;
use crate::browser;
use crate::components::{BackToTop, Footer};
use crate::model::Shop;
use crate::tales::{self, Author, Card, Cards, Neighbour, Picture, Tale};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::use_params_map;

/// How long the pages wait for the tales service.
const WAIT_MS: i32 = 15_000;

/// What the pages say when there's nothing to show.
const NO_TALES: &str = "There are no tales yet.";
const CANNOT_LOAD: &str = "The tales cannot be loaded right now. Please try again later.";
const CANNOT_LOAD_OLDER: &str =
    "The older tales cannot be loaded right now. Please try again later.";
const CANNOT_LOAD_TALE: &str = "This tale cannot be loaded right now. Please try again later.";
const NOT_FOUND: &str = "This tale could not be found.";
const SPOILERS: &str = "This tale has spoilers.";

/// The picture widths for a card, by the card's width (see .tale-cards in
/// assets/scss/pages/_tales.scss): a card is never wider than about 440px
/// beside others, or the window's width alone on a phone.
const CARD_SIZES: &str = "(min-width: 700px) 440px, 100vw";

/// The cards loaded so far, which src/app.rs keeps for the whole visit:
/// coming back to the Tales page from a tale shows them straight away, as
/// they were. Every page's footer shows the newest tales' pictures from them
/// too (components/footer.rs), so the first page of cards is asked for once,
/// by whichever wants it first.
#[derive(Clone, Copy)]
pub struct TalesKept {
    cards: RwSignal<Option<Cards>>,
    /// Whether the first page of cards is on its way.
    asking: StoredValue<bool>,
    /// Whether the last try at the first page failed.
    failed: RwSignal<bool>,
}

impl TalesKept {
    pub fn new() -> Self {
        TalesKept {
            cards: RwSignal::new(None),
            asking: StoredValue::new(false),
            failed: RwSignal::new(false),
        }
    }

    /// Asks the tales service for the first page of cards, unless they're
    /// kept already or on their way.
    pub fn load_first(self) {
        if self.cards.with_untracked(Option::is_some) || self.asking.get_value() {
            return;
        }
        self.asking.set_value(true);
        self.failed.set(false);
        spawn_local(async move {
            match get::<Cards>(&tales::cards_address(1)).await {
                Got::Found(first) => self.cards.set(Some(first)),
                Got::Missing | Got::Failed => self.failed.set(true),
            }
            self.asking.set_value(false);
        });
    }

    /// The newest tales' cards, up to `count`: none until the first page has
    /// come.
    pub fn newest(self, count: usize) -> Vec<Card> {
        self.cards.with(|cards| {
            cards
                .iter()
                .flat_map(|cards| cards.tales.iter().take(count).cloned())
                .collect()
        })
    }
}

/// What the tales service answered.
#[derive(Clone)]
enum Got<T> {
    Found(T),
    /// There's no such tale, or page of cards.
    Missing,
    /// It couldn't be loaded: the service or Ghost is down, or the visitor
    /// is offline.
    Failed,
}

/// Reads an answer from the tales service.
async fn get<T: serde::de::DeserializeOwned>(address: &str) -> Got<T> {
    match browser::get_text(address, WAIT_MS).await {
        Some((200, text)) => serde_json::from_str(&text).map_or(Got::Failed, Got::Found),
        Some((404, _)) => Got::Missing,
        _ => Got::Failed,
    }
}

/// A picture as an `<img>`, at the widths `sizes` gives.
fn picture_view(picture: Picture, sizes: &'static str, class: &'static str) -> impl IntoView {
    let srcset = picture.srcset.clone();
    let sizes = srcset.as_ref().map(|_| sizes);
    view! {
        <img class=class src=picture.src srcset=srcset sizes=sizes alt=picture.alt loading="lazy" />
    }
}

/// When a tale was published, and how long it takes to read.
fn meta_view(card: &Card) -> impl IntoView + use<> {
    let minutes = (card.minutes > 0).then(|| {
        view! {
            <span class="tale-dot" aria-hidden="true">
                "·"
            </span>
            {format!("{} min read", card.minutes)}
        }
    });
    view! {
        <time datetime=card.published.clone()>{card.date.clone()}</time>
        {minutes}
    }
}

fn card_view(card: Card) -> impl IntoView {
    let address = tales::address(&card.slug);
    let meta = meta_view(&card);
    let picture = match card.picture.clone() {
        Some(picture) => picture_view(picture, CARD_SIZES, "tale-picture-img").into_any(),
        None => view! { <span class="tale-picture-none" aria-hidden="true"></span> }.into_any(),
    };
    view! {
        <article class="window tale-card">
            <div class="tale-picture">
                {picture}
                {card
                    .spoilers
                    .then(|| {
                        view! { <span class="spoiler-mark">"Spoilers"</span> }
                    })}
            </div>
            <div class="tale-card-body">
                // The whole card opens the tale (assets/scss/pages/_tales.scss
                // stretches the link across it).
                <h2 class="tale-card-title">
                    <a href=address>{card.title}</a>
                </h2>
                <p class="tale-meta">{meta}</p>
                <p class="tale-summary">{card.summary}</p>
            </div>
        </article>
    }
}

/// Whether loading the next page of cards is under way, or failed.
#[derive(Clone, Copy, PartialEq)]
enum More {
    Ready,
    Loading,
    Failed,
}

/// /tales: a card for each tale, newest first.
#[component]
pub fn TalesPage(shop: &'static Shop, kept: TalesKept) -> impl IntoView {
    let TalesKept { cards, failed, .. } = kept;
    let more = RwSignal::new(More::Ready);
    // The cards kept from earlier in the visit, or else the first page.
    kept.load_first();
    let load_more = move |_| {
        if more.get_untracked() == More::Loading {
            return;
        }
        let Some(next) = cards.with_untracked(|cards| cards.as_ref().map(|cards| cards.page + 1))
        else {
            return;
        };
        more.set(More::Loading);
        spawn_local(async move {
            match get::<Cards>(&tales::cards_address(next)).await {
                Got::Found(page) => {
                    cards.update(|cards| {
                        if let Some(cards) = cards {
                            // A tale published since the first page came
                            // moves the others along, so one could show up
                            // twice.
                            for card in page.tales {
                                if !cards.tales.iter().any(|kept| kept.slug == card.slug) {
                                    cards.tales.push(card);
                                }
                            }
                            cards.page = page.page;
                            cards.pages = page.pages;
                        }
                    });
                    more.set(More::Ready);
                }
                Got::Missing | Got::Failed => more.set(More::Failed),
            }
        });
    };

    // Under the journal's name while there are no cards to show.
    let status = move || match cards.with(|cards| cards.as_ref().map(|cards| cards.tales.len())) {
        None if failed.get() => Some(
            view! {
                <p class="tales-status" role="alert">
                    {CANNOT_LOAD}
                </p>
            }
            .into_any(),
        ),
        None => Some(
            view! {
                <p class="tales-status" role="status">
                    "Loading the tales…"
                </p>
            }
            .into_any(),
        ),
        Some(0) => Some(view! { <p class="tales-status">{NO_TALES}</p> }.into_any()),
        Some(_) => None,
    };
    let list = move || {
        let loaded = cards.get().filter(|cards| !cards.tales.is_empty())?;
        let older = (loaded.page < loaded.pages).then(|| {
            view! {
                <div class="tales-more">
                    <button
                        type="button"
                        class="btn"
                        aria-disabled=move || (more.get() == More::Loading).then_some("true")
                        on:click=load_more
                    >
                        {move || {
                            if more.get() == More::Loading { "Loading…" } else { "Older tales" }
                        }}
                    </button>
                    <Show when=move || more.get() == More::Failed>
                        <p class="small" role="alert">
                            {CANNOT_LOAD_OLDER}
                        </p>
                    </Show>
                </div>
            }
        });
        Some(view! {
            <div class="tale-cards">{loaded.tales.into_iter().map(card_view).collect_view()}</div>
            {older}
        })
    };

    view! {
        <div class="page tales-page">
            <main class="tales">
                <section class="window tales-window" aria-labelledby="tales-title">
                    <header class="window-title">
                        <h1 id="tales-title">{tales::NAME}</h1>
                    </header>
                    <div class="window-body">
                        <p class="tales-about">{tales::ABOUT}</p>
                        {status}
                    </div>
                </section>
                {list}
            </main>
        </div>
        <Footer shop />
    }
}

/// The links at the foot of a tale: the tales either side, and all tales.
fn links_view(newer: Option<Neighbour>, older: Option<Neighbour>) -> impl IntoView {
    let link = |neighbour: Neighbour, label: &'static str, class: &'static str| {
        view! {
            <a class=class href=tales::address(&neighbour.slug)>
                <span class="tale-link-label">{label}</span>
                <span class="tale-link-title">{neighbour.title}</span>
            </a>
        }
    };
    view! {
        <nav class="tale-links" aria-label="More tales">
            {newer.map(|newer| link(newer, "Newer tale", "tale-link tale-newer"))}
            {older.map(|older| link(older, "Older tale", "tale-link tale-older"))}
            <a class="tale-link tale-all" href=TALES>
                <span class="tale-link-label">"All tales"</span>
                <span class="tale-link-title">{tales::NAME}</span>
            </a>
        </nav>
    }
}

fn author_view(author: Author) -> impl IntoView {
    view! {
        <section class="tale-author" aria-label="About the author">
            {author.picture.map(|picture| picture_view(picture, "80px", "tale-author-picture"))}
            <div class="tale-author-words">
                <p class="tale-author-name">{author.name}</p>
                {author.bio.map(|bio| view! { <p class="tale-author-bio">{bio}</p> })}
            </div>
        </section>
    }
}

/// The tale itself: its picture and words. With spoilers, they wait behind
/// a note until the visitor chooses to read on.
fn tale_view(tale: Tale) -> impl IntoView {
    let shown = RwSignal::new(!tale.card.spoilers);
    let Tale {
        card,
        feature,
        caption,
        author,
        html,
        newer,
        older,
    } = tale;
    let byline = author
        .as_ref()
        .map(|author| author.name.clone())
        .filter(|name| !name.is_empty())
        .map(|name| {
            view! {
                {format!("By {name}")}
                <span class="tale-dot" aria-hidden="true">
                    "·"
                </span>
            }
        });
    let meta = meta_view(&card);
    let content = move || {
        if !shown.get() {
            return view! {
                <div class="spoiler-note">
                    <p>{SPOILERS}</p>
                    <button
                        type="button"
                        class="btn"
                        on:click=move |_| {
                            shown.set(true);
                            request_animation_frame(|| browser::focus_quietly("tale-start"));
                        }
                    >
                        "Show the tale"
                    </button>
                </div>
            }
            .into_any();
        }
        let feature = feature.clone().map(|feature| {
            let caption = caption.clone();
            view! {
                <figure class="tale-feature">
                    {picture_view(feature, "(min-width: 1100px) 1000px, 100vw", "tale-feature-img")}
                    {caption.map(|caption| view! { <figcaption inner_html=caption></figcaption> })}
                </figure>
            }
        });
        view! {
            // Keyboard focus moves here once a tale with spoilers is shown.
            <div class="tale-content" id="tale-start" tabindex="-1">
                {feature}
                <div class="tale-text" inner_html=html.clone()></div>
            </div>
        }
        .into_any()
    };
    view! {
        <article class="window tale-window" aria-labelledby="tale-title">
            <header class="window-title">
                <h1 id="tale-title">{card.title.clone()}</h1>
            </header>
            <div class="window-body tale-body">
                <p class="tale-byline">{byline} {meta}</p>
                {content}
                <footer class="tale-foot">
                    {author.map(author_view)} {links_view(newer, older)}
                </footer>
            </div>
        </article>
    }
}

/// A window with a title and a line of words, for a tale that isn't there.
fn notice_view(title: &'static str, words: &'static str, alert: bool) -> impl IntoView {
    view! {
        <section class="window tale-window" aria-labelledby="tale-title">
            <header class="window-title">
                <h1 id="tale-title">{title}</h1>
            </header>
            <div class="window-body tale-body">
                <p class="lede" role=alert.then_some("alert")>
                    {words}
                </p>
                <p>
                    <a href=TALES>"See all the tales"</a>
                </p>
            </div>
        </section>
    }
}

/// /tales/<slug>: a tale.
#[component]
pub fn TalePage(shop: &'static Shop) -> impl IntoView {
    let params = use_params_map();
    let slug = Memo::new(move |_| params.with(|params| params.get("slug").unwrap_or_default()));
    let tale = LocalResource::new(move || {
        let slug = slug.get();
        async move {
            if tales::is_slug(&slug) {
                get::<Tale>(&tales::tale_address(&slug)).await
            } else {
                Got::Missing
            }
        }
    });
    // The browser tab's title and the page's canonical address, once the
    // tale has come.
    Effect::new(move |_| {
        let Some(got) = tale.get() else {
            return;
        };
        match got {
            Got::Found(tale) => {
                browser::set_title(&tales::tab_title(&tale.card.title));
                let canonical = shop.site.address.as_deref().map(|address| {
                    format!(
                        "{}{}",
                        address.trim_end_matches('/'),
                        tales::address(&tale.card.slug)
                    )
                });
                browser::set_canonical(canonical.as_deref());
            }
            Got::Missing => {
                browser::set_title(&tales::tab_title("Tale not found"));
                browser::set_canonical(None);
            }
            Got::Failed => {
                browser::set_title(&tales::list_title(&shop.shop.name));
                browser::set_canonical(None);
            }
        }
    });

    view! {
        <div class="page tale-page">
            <main>
                {move || match tale.get() {
                    None => {
                        view! {
                            <section class="window tale-window" aria-label="Tale">
                                <div class="window-body tale-body">
                                    <p class="tales-status" role="status">
                                        "Loading the tale…"
                                    </p>
                                </div>
                            </section>
                        }
                            .into_any()
                    }
                    Some(Got::Found(tale)) => tale_view(tale).into_any(),
                    Some(Got::Missing) => notice_view("Tale not found", NOT_FOUND, false).into_any(),
                    Some(Got::Failed) => notice_view(tales::NAME, CANNOT_LOAD_TALE, true).into_any(),
                }}
            </main>
        </div>
        <Footer shop />
        <BackToTop content=".tale-window" />
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_own_words_are_plain_english() {
        for words in [
            NO_TALES,
            CANNOT_LOAD,
            CANNOT_LOAD_OLDER,
            CANNOT_LOAD_TALE,
            NOT_FOUND,
            SPOILERS,
            tales::ABOUT,
        ] {
            assert!(!words.contains("n't"), "{words}");
            assert!(words.ends_with('.'), "{words}");
        }
    }
}
