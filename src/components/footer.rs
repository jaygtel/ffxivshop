//! The foot of every page, across the whole width of the window, in two
//! bands.
//!
//! The upper band is dark glass, like the navigation bar, with the bar's
//! gold line along its top and the emblem sitting on that line. From 961px
//! wide it has three columns: the pages, the shop's profiles and the Member
//! Login button on the left; «title», the shop's name and the divider, as the
//! welcome overlay sets them, then the tagline, whether orders are open and
//! the note beside it, under the emblem, in the middle; and pictures of
//! the newest tales, with a box to subscribe to the mailing list under them,
//! on the right. The first line of each column sits level with the others,
//! and Member Login sits level with the subscribe box.
//!
//! Where the pages and the tales fit side by side, but not beside the middle
//! column too (641–960px wide), the columns become two panels in one place:
//! first the pages (with a Navigation heading) and the tales, with a fading
//! gold line between them, row by row: the email box beside the profiles,
//! as round as their icons, and Subscribe beside Member Login; then the
//! middle column. On phones they become three panels, one column each: the
//! pages, then the tales (the newest one only), then the middle column.
//! Swiping, with a finger or the mouse, or the diamonds under them, switch
//! panels: swiping left shows the next, swiping right the one before, round
//! and round. Moving keyboard focus into a panel brings it into view.
//!
//! The lower band, deeper night, holds who owns what: the site design, the
//! shop in game, and the game itself.
//!
//! The pages here are the navigation's pages (`MENU` in src/pages/mod.rs),
//! so the contact page isn't among them.

use super::glyphs::{ArrowRightIcon, DiscordIcon, LodestoneIcon, MailIcon, XIcon};
use super::hero::{divider_art, emblem_art, name_words};
use crate::api::{SQUARE_ENIX, Shop};
use crate::browser;
use crate::display::{self, SocialSite};
use crate::pages::{self, TalesKept};
use crate::tales::{self, Card};
use leptos::prelude::*;
use leptos_router::components::A;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use wasm_bindgen::JsCast;

/// How many of the newest tales have pictures in the footer: a 2×2 grid.
const NEWEST: usize = 4;

/// The picture widths for the footer's tales (see .footer-pictures in
/// assets/scss/components/_footer.scss): the grid is never wider than 260px,
/// which one picture fills and two share across. On phones only the newest
/// shows, filling it.
const ONE_SIZE: &str = "260px";
const SHARED_SIZE: &str = "(max-width: 640px) 260px, 125px";

/// Where the columns become two panels that swipe: where the pages and the
/// tales fit side by side, but not beside the middle column too. The same
/// as the breakpoint the footer's styles lay them out at (media.panels, in
/// assets/scss/abstracts/_media.scss).
const TWO_PANELS: &str = "(640px < width <= 960px)";

/// Where they become three: phones (media.phone).
const THREE_PANELS: &str = "(max-width: 640px)";

/// How far a finger or the mouse has to move sideways to swipe, in pixels.
const SWIPE: f64 = 48.0;

/// How far the mouse can move while pressed and still click, in pixels:
/// any further, it was dragging.
const SLOP: f64 = 8.0;

/// Which panel shows where the columns swipe: the pages, the tales, or the
/// middle column. Where there are two panels, the pages and the tales are
/// one.
#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Nav,
    Tales,
    Shop,
}

/// How the columns lay out: side by side, or as two or three panels.
#[derive(Clone, Copy, PartialEq)]
enum Layout {
    Columns,
    Two,
    Three,
}

impl Layout {
    fn now() -> Self {
        if browser::media_matches(TWO_PANELS) {
            Self::Two
        } else if browser::media_matches(THREE_PANELS) {
            Self::Three
        } else {
            Self::Columns
        }
    }

    fn swipes(self) -> bool {
        self != Self::Columns
    }

    /// The panels, in order.
    fn panels(self) -> &'static [Panel] {
        match self {
            Self::Two => &[Panel::Nav, Panel::Shop],
            _ => &[Panel::Nav, Panel::Tales, Panel::Shop],
        }
    }

    /// Where a panel comes among them.
    fn place(self, panel: Panel) -> usize {
        match (self, panel) {
            (_, Panel::Nav) | (Self::Two, Panel::Tales) => 0,
            (_, Panel::Tales) => 1,
            (Self::Two, Panel::Shop) => 1,
            (_, Panel::Shop) => 2,
        }
    }

    /// What the footer's styles call a panel (data-panel and data-from).
    fn name(self, panel: Panel) -> &'static str {
        match (self, panel) {
            (Self::Two, Panel::Nav | Panel::Tales) => "more",
            (_, Panel::Nav) => "nav",
            (_, Panel::Tales) => "tales",
            (_, Panel::Shop) => "shop",
        }
    }
}

/// Which way the panels are moving while they slide, so the new one comes
/// in from the side the old one leaves by. Once it's in place, they're still
/// again, so laying the footer out afresh (a phone turned round, say) doesn't
/// play the slide over.
#[derive(Clone, Copy, PartialEq)]
enum Moved {
    Not,
    Left,
    Right,
}

/// Footers made so far. Each footer's emblem and divider get ids of their
/// own, as two footers can be on the page at once: the shop page stays in the
/// site, hidden, while another page shows.
static FOOTERS: AtomicUsize = AtomicUsize::new(0);

#[component]
pub fn Footer(shop: &'static Shop) -> impl IntoView {
    let this_year = js_sys::Date::new_0().get_full_year() as u16;
    let ids = format!("foot{}-", FOOTERS.fetch_add(1, Ordering::Relaxed));
    let emblem = emblem_art(&ids);
    let divider = divider_art(&ids);
    let status = shop.shop.status;

    // Where the columns swipe, the pages show first.
    let layout = RwSignal::new(Layout::now());
    let on_resize = window_event_listener(leptos::ev::resize, move |_| {
        let now = Layout::now();
        if layout.get_untracked() != now {
            layout.set(now);
        }
    });
    on_cleanup(move || on_resize.remove());
    let panel = RwSignal::new(Panel::Nav);
    // The panel that showed before, which slides out while the next comes in.
    let from = RwSignal::new(Panel::Shop);
    let moved = RwSignal::new(Moved::Not);
    let show = move |next: Panel, way: Moved| {
        let now = layout.get_untracked();
        let current = panel.get_untracked();
        if now.place(current) != now.place(next) {
            from.set(current);
            moved.set(way);
            panel.set(next);
        }
    };
    // A diamond, or keyboard focus, brings its panel in from its own side.
    let go_to = move |next: Panel| {
        let now = layout.get_untracked();
        let way = if now.place(next) > now.place(panel.get_untracked()) {
            Moved::Left
        } else {
            Moved::Right
        };
        show(next, way);
    };
    // Where a swipe began, and whether a drag has just ended: the click a
    // mouse makes at the end of one mustn't open a link, as a link dragged
    // anywhere else wouldn't open either.
    let start = StoredValue::new(None::<(f64, f64)>);
    let dragged = StoredValue::new(false);
    let swipe_start = move |ev: leptos::ev::PointerEvent| {
        let other_button = ev.pointer_type() == "mouse" && ev.button() != 0;
        // Dragging in the email box selects its words instead.
        let in_box = ev
            .target()
            .and_then(|target| target.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|element| element.closest("input").ok().flatten().is_some());
        let swiping =
            layout.get_untracked().swipes() && ev.is_primary() && !other_button && !in_box;
        start.set_value(swiping.then(|| (f64::from(ev.client_x()), f64::from(ev.client_y()))));
    };
    let swipe_end = move |ev: leptos::ev::PointerEvent| {
        let Some((x, y)) = start.get_value() else {
            return;
        };
        start.set_value(None);
        let across = f64::from(ev.client_x()) - x;
        let down = f64::from(ev.client_y()) - y;
        if across.abs() >= SLOP || down.abs() >= SLOP {
            dragged.set_value(true);
            // The click, if there is one, comes straight after.
            set_timeout(move || dragged.set_value(false), Duration::ZERO);
        }
        if across.abs() >= SWIPE && across.abs() > down.abs() * 1.5 {
            // Swiping with the mouse is dragging, which selects the words
            // it passes over; that isn't what it was for.
            if ev.pointer_type() == "mouse" {
                browser::clear_selection();
            }
            // Left for the next panel, right for the one before, going
            // round from the last to the first and back.
            let now = layout.get_untracked();
            let panels = now.panels();
            let here = now.place(panel.get_untracked());
            let (next, way) = if across < 0.0 {
                ((here + 1) % panels.len(), Moved::Left)
            } else {
                ((here + panels.len() - 1) % panels.len(), Moved::Right)
            };
            show(panels[next], way);
        }
    };

    view! {
        <footer class="footer">
            <div class="footer-top">
                // On the gold line, over the middle column.
                <span class="emblem" aria-hidden="true" inner_html=emblem></span>
                // The middle column comes first, so the page reads in the
                // order it shows on narrow screens; it has nothing to tab to.
                <div
                    class="footer-columns"
                    data-panel=move || layout.get().name(panel.get())
                    data-from=move || layout.get().name(from.get())
                    data-moved=move || match moved.get() {
                        Moved::Not => "not",
                        Moved::Left => "left",
                        Moved::Right => "right",
                    }
                    on:pointerdown=swipe_start
                    on:pointerup=swipe_end
                    on:pointercancel=move |_| start.set_value(None)
                    on:animationend=move |ev| {
                        if ev.animation_name().starts_with("footer-in-") {
                            moved.set(Moved::Not);
                        }
                    }
                    // A link or picture dragged with the mouse would be
                    // picked up instead of swiping.
                    on:dragstart=move |ev| {
                        if layout.get_untracked().swipes() {
                            ev.prevent_default();
                        }
                    }
                    on:click:capture=move |ev| {
                        if dragged.get_value() {
                            ev.prevent_default();
                            ev.stop_propagation();
                        }
                    }
                >
                    // «title», the name and the divider, as the welcome
                    // overlay sets them, then the tagline, whether orders
                    // are open and the note.
                    <div class="footer-brand">
                        {shop
                            .shop
                            .title
                            .clone()
                            .map(|title| view! { <p class="footer-overline">{title}</p> })}
                        <p class="footer-name">{name_words(&shop.shop.name)}</p>
                        <span class="divider-line" aria-hidden="true" inner_html=divider></span>
                        {shop
                            .shop
                            .tagline
                            .clone()
                            .map(|tagline| view! { <p class="footer-lore">{tagline}</p> })}
                        // Whether orders are open, and the note beside it.
                        <p class=format!("footer-status {}", display::status_class(status))>
                            <span class="status-dot" aria-hidden="true"></span>
                            {display::status_label(status)}
                        </p>
                        {shop
                            .shop
                            .status_note
                            .clone()
                            .map(|note| view! { <p class="footer-note">{note}</p> })}
                    </div>
                    // The first panel where there are two; on phones it
                    // holds the first two of three; elsewhere their parts
                    // lay out with the rest. Keyboard focus moving into a
                    // panel brings it into view.
                    <div class="footer-more">
                        <div
                            class="footer-nav-panel"
                            on:focusin=move |_| {
                                if layout.get_untracked().swipes() {
                                    go_to(Panel::Nav);
                                }
                            }
                        >
                            <FooterLinks shop />
                            // Member Login and the subscribe box share a row,
                            // so they sit level with each other. Where there
                            // are two panels, the email box sits beside the
                            // profiles and Subscribe beside Member Login.
                            // There are no members yet, so this does nothing
                            // for now. It's in place for when members can log
                            // in.
                            <button type="button" class="btn btn-primary btn-large footer-login">
                                "Member Login"
                            </button>
                        </div>
                        <div
                            class="footer-tales-panel"
                            on:focusin=move |_| {
                                if layout.get_untracked().swipes() {
                                    go_to(Panel::Tales);
                                }
                            }
                        >
                            <NewestTales />
                            // The mailing list isn't ready yet, so this does
                            // nothing for now. It's in place for when it is.
                            <form
                                class="footer-subscribe"
                                novalidate
                                on:submit=|event| event.prevent_default()
                            >
                                <label class="footer-email">
                                    <span class="sr-only">"Your email"</span>
                                    <input
                                        type="email"
                                        name="email"
                                        maxlength="254"
                                        placeholder="Your email"
                                        autocomplete="email"
                                    />
                                </label>
                                // Round, with the arrow, where it sits
                                // beside the email box; under the box, a
                                // large button with its word.
                                <button
                                    type="submit"
                                    class="btn btn-primary btn-large footer-join"
                                    aria-label="Subscribe"
                                >
                                    <ArrowRightIcon />
                                    <span class="footer-join-word">"Subscribe"</span>
                                </button>
                            </form>
                        </div>
                    </div>
                    // Where the columns swipe: a diamond for each panel, the
                    // current one filled, which shows it when chosen. The
                    // tales' one only shows on phones.
                    <div class="footer-dots">
                        {[Panel::Nav, Panel::Tales, Panel::Shop]
                            .into_iter()
                            .map(|each| {
                                let label = move || match (layout.get(), each) {
                                    (Layout::Two | Layout::Columns, Panel::Nav) => {
                                        format!("Show Navigation and {}", tales::NAME)
                                    }
                                    (_, Panel::Nav) => "Show Navigation".to_string(),
                                    (_, Panel::Tales) => format!("Show {}", tales::NAME),
                                    (_, Panel::Shop) => "Show the shop's details".to_string(),
                                };
                                let current = move || {
                                    let now = layout.get();
                                    (now.place(panel.get()) == now.place(each)).then_some("true")
                                };
                                view! {
                                    <button
                                        type="button"
                                        class="footer-dot"
                                        class:footer-dot-tales=each == Panel::Tales
                                        aria-label=label
                                        aria-current=current
                                        on:click=move |_| go_to(each)
                                    ></button>
                                }
                            })
                            .collect_view()}
                    </div>
                </div>
            </div>
            <div class="footer-notices">
                // The two legal notices are worded once, in shop-core, for
                // this footer and the emails' footers alike.
                <p class="footer-copyright">{shop.design_notice(this_year)}</p>
                <p>
                    {shop.shop.name.clone()} " is a player-run shop in FINAL FANTASY XIV, "
                    {shop.shop.owner_role.to_lowercase()} " " {shop.shop.owner.clone()} "."
                </p>
                <p>
                    {SQUARE_ENIX} " "
                    "FINAL FANTASY is a registered trademark of Square Enix Holdings Co., Ltd. "
                    "This is an unofficial fan site and isn't affiliated with or endorsed by Square Enix. "
                    "Item links open The Lodestone's Eorzea Database; item icons are served by XIVAPI."
                </p>
                <p>"Built with Rust and WebAssembly."</p>
            </div>
        </footer>
    }
}

/// The pages, and the shop's profiles elsewhere and its email.
#[component]
fn FooterLinks(shop: &'static Shop) -> impl IntoView {
    let mut profiles: Vec<_> = display::profiles(&shop.social)
        .into_iter()
        .map(|(site, url)| {
            let (label, icon) = match site {
                SocialSite::Discord => {
                    ("Discord".to_string(), view! { <DiscordIcon /> }.into_any())
                }
                SocialSite::X => (
                    "X (formerly Twitter)".to_string(),
                    view! { <XIcon /> }.into_any(),
                ),
                SocialSite::Lodestone => (
                    format!("{} on the Lodestone", shop.shop.owner),
                    view! { <LodestoneIcon /> }.into_any(),
                ),
            };
            view! {
                <li>
                    <a
                        class="social-icon"
                        href=url
                        target="_blank"
                        rel="noopener"
                        aria-label=label.clone()
                        title=label
                    >
                        {icon}
                    </a>
                </li>
            }
            .into_any()
        })
        .collect();
    if let Some(email) = shop.contact.email.clone() {
        profiles.push(
            view! {
                <li>
                    <a
                        class="social-icon"
                        href=format!("mailto:{email}")
                        aria-label="Email"
                        title="Email"
                    >
                        <MailIcon />
                    </a>
                </li>
            }
            .into_any(),
        );
    }
    let profiles = (!profiles.is_empty()).then(|| {
        view! { <ul class="footer-profiles">{profiles}</ul> }
    });

    view! {
        <div class="footer-links">
            // Only where the columns swipe, beside the tales' heading.
            <h2 class="footer-heading footer-nav-heading">
                <span>"Navigation"</span>
            </h2>
            <nav aria-label="Footer">
                <ul class="footer-pages">
                    {pages::MENU
                        .into_iter()
                        .map(|(page, address)| {
                            view! {
                                <li>
                                    <A href=address exact=true>
                                        {page}
                                    </A>
                                </li>
                            }
                        })
                        .collect_view()}
                </ul>
            </nav>
            {profiles}
        </div>
    }
}

/// Pictures of the newest tales, each opening its tale. Until there are any
/// to show (while they load, if they can't be loaded, or before the first
/// tale), the journal's line about itself stands in.
#[component]
fn NewestTales() -> impl IntoView {
    // The Tales page keeps the same cards (src/app.rs), so the tales service
    // is asked for them once a visit, by whichever wants them first.
    let kept = use_context::<TalesKept>();
    if let Some(kept) = kept {
        kept.load_first();
    }
    let pictures = move || {
        let cards = kept.map(|kept| kept.newest(NEWEST)).unwrap_or_default();
        if cards.is_empty() {
            return view! { <p class="footer-lore">{tales::ABOUT}</p> }.into_any();
        }
        let one = cards.len() == 1;
        let sizes = if one { ONE_SIZE } else { SHARED_SIZE };
        view! {
            <ul class="footer-pictures" class:one=one>
                {cards.into_iter().map(|card| picture_view(card, sizes)).collect_view()}
            </ul>
        }
        .into_any()
    };
    view! {
        <div class="footer-tales">
            <h2 class="footer-heading">
                <a href=pages::TALES>{tales::NAME}</a>
            </h2>
            {pictures}
        </div>
    }
}

/// A tale's picture, opening the tale. The tale's title is what a screen
/// reader reads, and what shows under the pointer.
fn picture_view(card: Card, sizes: &'static str) -> impl IntoView {
    let picture = match card.picture {
        Some(picture) => {
            let sizes = picture.srcset.as_ref().map(|_| sizes);
            view! { <img src=picture.src srcset=picture.srcset sizes=sizes alt="" loading="lazy" /> }
                .into_any()
        }
        None => view! { <span class="tale-picture-none" aria-hidden="true"></span> }.into_any(),
    };
    let title = card.title.clone();
    view! {
        <li>
            <a class="footer-picture" href=tales::address(&card.slug) title=title>
                {picture}
                <span class="sr-only">{card.title}</span>
                {card
                    .spoilers
                    .then(|| {
                        view! { <span class="spoiler-mark">"Spoilers"</span> }
                    })}
            </a>
        </li>
    }
}
