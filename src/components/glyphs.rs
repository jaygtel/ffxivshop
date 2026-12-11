//! Small line drawings used around the shop. They're drawn here rather than
//! loaded, so they always appear.

use crate::api::Glyph;
use leptos::prelude::*;

/// Shown in an item's slot until (or instead of) its game icon.
#[component]
pub fn GlyphIcon(glyph: Glyph) -> impl IntoView {
    let paths: &[&str] = match glyph {
        Glyph::Sword => &[
            "M19.5 4.5 L19.5 8 L10.5 17 L7 13.5 L16 4.5 Z",
            "M5.5 12 L12 18.5",
            "M8.7 15.3 L4.8 19.2",
            "M3.8 18.6 a1.1 1.1 0 1 0 1.6 1.6 a1.1 1.1 0 1 0 -1.6 -1.6",
        ],
        Glyph::Shield => &[
            "M12 3 L19 5.8 V11 C19 15.6 16 19 12 21 C8 19 5 15.6 5 11 V5.8 Z",
            "M12 6.5 V17.5 M8.2 10.5 H15.8",
        ],
        Glyph::Armor => &[
            "M8.5 4 L4 6.8 L5.7 11.2 L7 10.6 V20 H17 V10.6 L18.3 11.2 L20 6.8 L15.5 4 C14.8 5.8 13.5 6.8 12 6.8 C10.5 6.8 9.2 5.8 8.5 4 Z",
            "M9.5 13.5 H14.5",
        ],
        Glyph::Ring => &[
            "M6 14.5 a6 6 0 1 0 12 0 a6 6 0 1 0 -12 0",
            "M9.4 5.6 L12 3 L14.6 5.6 L12 8.6 Z",
        ],
        Glyph::Tool => &[
            "M10.7 6.6 L14.4 2.9 L21.1 9.6 L17.4 13.3 Z",
            "M12.9 10.8 L4.2 19.5",
        ],
        Glyph::Potion => &[
            "M9.5 3 H14.5",
            "M10.5 3 V8.8 L6.2 16.6 C5.4 18.3 6.5 20.5 8.4 20.5 H15.6 C17.5 20.5 18.6 18.3 17.8 16.6 L13.5 8.8 V3",
            "M7.8 14.2 H16.2",
        ],
        Glyph::Food => &[
            "M4 11.5 H20 C20 15.9 16.4 19 12 19 C7.6 19 4 15.9 4 11.5 Z",
            "M9 8.5 C9 7 10 7 10 5.5 M13.5 8.5 C13.5 7 14.5 7 14.5 5.5",
            "M9 21 H15",
        ],
        Glyph::House => &[
            "M3.5 11 L12 4 L20.5 11",
            "M6 9.3 V20 H18 V9.3",
            "M10 20 V15 H14 V20",
        ],
        Glyph::Gem => &[
            "M7 4.5 H17 L21 9.5 L12 20 L3 9.5 Z",
            "M3 9.5 H21",
            "M9.5 4.5 L8 9.5 L12 20 L16 9.5 L14.5 4.5",
        ],
        Glyph::Crate => &[
            "M4 7.2 L12 3.4 L20 7.2 V16.8 L12 20.6 L4 16.8 Z",
            "M4 7.2 L12 11 L20 7.2",
            "M12 11 V20.6",
        ],
    };
    view! {
        <svg
            class="glyph"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
        >
            {paths.iter().map(|d| view! { <path d=*d></path> }).collect_view()}
        </svg>
    }
}

/// The gil coin.
#[component]
pub fn GilIcon() -> impl IntoView {
    view! {
        <svg class="gil" viewBox="0 0 16 16" aria-hidden="true">
            <circle class="gil-rim" cx="8" cy="8" r="7.2"></circle>
            <circle class="gil-face" cx="8" cy="8" r="5.5"></circle>
            <path class="gil-shine" d="M5.2 6.4 A3.3 3.3 0 0 1 9.2 4.8"></path>
        </svg>
    }
}

#[component]
pub fn ClockIcon() -> impl IntoView {
    view! {
        <svg
            class="clock"
            viewBox="0 0 16 16"
            fill="none"
            stroke="currentColor"
            stroke-width="1.4"
            stroke-linecap="round"
            aria-hidden="true"
        >
            <circle cx="8" cy="8" r="6.3"></circle>
            <path d="M8 4.6 V8 L10.4 9.6"></path>
        </svg>
    }
}

#[component]
pub fn SearchIcon() -> impl IntoView {
    view! {
        <svg
            class="search-icon"
            viewBox="0 0 16 16"
            fill="none"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-linecap="round"
            aria-hidden="true"
        >
            <circle cx="7" cy="7" r="4.6"></circle>
            <path d="M10.4 10.4 L14 14"></path>
        </svg>
    }
}

// Discord's, X's and YouTube's marks, for the links to the shop's profiles.
// The drawings are from Simple Icons (https://simpleicons.org), under CC0
// 1.0; the marks are trademarks of Discord Inc., X Corp. and Google LLC (see
// docs/NOTICE.md).

/// Discord's mark.
#[component]
pub fn DiscordIcon() -> impl IntoView {
    view! {
        <svg class="brand-icon" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
            <path d="M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z"></path>
        </svg>
    }
}

/// X's mark.
#[component]
pub fn XIcon() -> impl IntoView {
    view! {
        <svg class="brand-icon" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
            <path d="M14.234 10.162 22.977 0h-2.072l-7.591 8.824L7.251 0H.258l9.168 13.343L.258 24H2.33l8.016-9.318L16.749 24h6.993zm-2.837 3.299-.929-1.329L3.076 1.56h3.182l5.965 8.532.929 1.329 7.754 11.09h-3.182z"></path>
        </svg>
    }
}

/// The footer's link to the owner's character on the Lodestone: a
/// character's profile card.
#[component]
pub fn LodestoneIcon() -> impl IntoView {
    view! {
        <svg
            class="glyph-icon"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.6"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
        >
            <rect x="2.5" y="5" width="19" height="14" rx="2"></rect>
            <circle cx="8.5" cy="10.3" r="2.1"></circle>
            <path d="M5.4 15.9 C5.9 14.2 7.1 13.3 8.5 13.3 C9.9 13.3 11.1 14.2 11.6 15.9"></path>
            <path d="M14.2 9.6 H18.6 M14.2 12.4 H18.6 M14.2 15.2 H17"></path>
        </svg>
    }
}

/// An envelope, for the footer's link to the shop's email.
#[component]
pub fn MailIcon() -> impl IntoView {
    view! {
        <svg
            class="glyph-icon"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.6"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
        >
            <rect x="2.5" y="5" width="19" height="14" rx="2"></rect>
            <path d="M3.5 6.5 L12 13 L20.5 6.5"></path>
        </svg>
    }
}

/// The arrow on the footer's round Subscribe button.
#[component]
pub fn ArrowRightIcon() -> impl IntoView {
    view! {
        <svg
            class="arrow-right"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
        >
            <path d="M5 12 H18.5"></path>
            <path d="M13 6.5 L18.5 12 L13 17.5"></path>
        </svg>
    }
}

/// YouTube's mark, for the homepage's link to the channel.
#[component]
pub fn YouTubeIcon() -> impl IntoView {
    view! {
        <svg class="brand-icon" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
            <path d="M23.498 6.186a3.016 3.016 0 0 0-2.122-2.136C19.505 3.545 12 3.545 12 3.545s-7.505 0-9.377.505A3.017 3.017 0 0 0 .502 6.186C0 8.07 0 12 0 12s0 3.93.502 5.814a3.016 3.016 0 0 0 2.122 2.136c1.871.505 9.376.505 9.376.505s7.505 0 9.377-.505a3.015 3.015 0 0 0 2.122-2.136C24 15.93 24 12 24 12s0-3.93-.502-5.814zM9.545 15.568V8.432L15.818 12l-6.273 3.568z"></path>
        </svg>
    }
}

/// The arrow on the Back to top button.
#[component]
pub fn ArrowUpIcon() -> impl IntoView {
    view! {
        <svg
            class="arrow-up"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.8"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
        >
            <path d="M12 19 V5.5"></path>
            <path d="M6.5 11 L12 5.5 L17.5 11"></path>
        </svg>
    }
}
