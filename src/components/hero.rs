//! The artwork the welcome overlay, the navigation, its menu and the footer
//! share: the crystal emblem, the gold corner pieces and the divider, and the
//! shop's name set as the overlay sets it.
//!
//! The welcome overlay itself is in index.html, not here, so it shows while
//! the site loads: the emblem floating over a panel of dark glass framed in
//! gold, holding «Master Artisan», the name, the divider, the tagline and
//! Enter. When someone opens the homepage's own address, assets/js/intro.js
//! writes the name in aether fire and the rest gathers around it (not with
//! reduced motion). index.html carries its own copy of the emblem, the
//! corners and the divider, which a test below keeps the same as these.

use leptos::prelude::*;

// EMBLEM, CORNERS and DIVIDER are Aether & Allure artwork, not code: all
// rights reserved, and not covered by the BSD licence (see docs/NOTICE.md).
// If you reuse this file, draw your own in their place. The navigation, its
// menu (site_nav.rs) and the footer (footer.rs) show them through the
// functions below, and index.html has the welcome overlay's copy.

/// The emblem, as on the coming-soon page: the night disc, the turning gold
/// and aether rings, and the floating crystal with its glint.
const EMBLEM: &str = r##"<div class="disc"></div><svg class="ring" viewBox="0 0 200 200" fill="none"><circle cx="100" cy="100" r="97" stroke="#d9b45a" stroke-opacity=".45" stroke-width=".8"/><circle cx="100" cy="100" r="90" stroke="#d9b45a" stroke-opacity=".55" stroke-width=".7" stroke-dasharray="1.2 5.8"/><g fill="#f0d68c"><path d="M100 0 l4 4 l-4 4 l-4 -4 z"/><path d="M200 100 l-4 4 l-4 -4 l4 -4 z"/><path d="M100 200 l-4 -4 l4 -4 l4 4 z"/><path d="M0 100 l4 -4 l4 4 l-4 4 z"/></g><g fill="#d9b45a" fill-opacity=".8"><circle cx="168.6" cy="31.4" r="1.4"/><circle cx="168.6" cy="168.6" r="1.4"/><circle cx="31.4" cy="168.6" r="1.4"/><circle cx="31.4" cy="31.4" r="1.4"/></g></svg><svg class="ring inner" viewBox="0 0 200 200" fill="none"><circle cx="100" cy="100" r="96" stroke="#7fd8ff" stroke-opacity=".28" stroke-width="1" stroke-dasharray="26 10 3 10"/></svg><svg class="crystal" viewBox="0 0 100 170"><defs><linearGradient id="fTL" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#f2fbff"/><stop offset="1" stop-color="#8fd4ff"/></linearGradient><linearGradient id="fTR" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#c2eaff"/><stop offset="1" stop-color="#3e94e2"/></linearGradient><linearGradient id="fBL" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#63b8f2"/><stop offset="1" stop-color="#1c4fa0"/></linearGradient><linearGradient id="fBR" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#2f84d4"/><stop offset="1" stop-color="#0f2a69"/></linearGradient></defs><path d="M50 2 L12 68 L50 84 Z" fill="url(#fTL)"/><path d="M50 2 L50 84 L88 68 Z" fill="url(#fTR)"/><path d="M12 68 L50 84 L50 168 Z" fill="url(#fBL)"/><path d="M50 84 L88 68 L50 168 Z" fill="url(#fBR)"/><path d="M50 2 L50 168 M12 68 L50 84 L88 68" stroke="#ffffff" stroke-opacity=".55" stroke-width=".8" fill="none"/><path d="M50 2 L12 68 L50 168 L88 68 Z" stroke="#e6f6ff" stroke-opacity=".7" stroke-width="1" fill="none" stroke-linejoin="round"/><path d="M36 30 l3 -7 l3 7 l-3 7 z" fill="#ffffff" fill-opacity=".85"/><path class="glint" d="M50 -6 l2 6 l6 2 l-6 2 l-2 6 l-2 -6 l-6 -2 l6 -2 z" fill="#ffffff"/></svg>"##;

/// The panel's gold corner pieces.
pub(super) const CORNERS: &str = r##"<svg class="corner tl" viewBox="0 0 30 30" fill="none"><path d="M1.5 29 V9.5 L9.5 1.5 H29" stroke="currentColor" stroke-width="1.3"/><path d="M5.5 5.5 l3 -3 l3 3 l-3 3 z" fill="currentColor"/></svg><svg class="corner tr" viewBox="0 0 30 30" fill="none"><path d="M1.5 29 V9.5 L9.5 1.5 H29" stroke="currentColor" stroke-width="1.3"/><path d="M5.5 5.5 l3 -3 l3 3 l-3 3 z" fill="currentColor"/></svg><svg class="corner bl" viewBox="0 0 30 30" fill="none"><path d="M1.5 29 V9.5 L9.5 1.5 H29" stroke="currentColor" stroke-width="1.3"/><path d="M5.5 5.5 l3 -3 l3 3 l-3 3 z" fill="currentColor"/></svg><svg class="corner br" viewBox="0 0 30 30" fill="none"><path d="M1.5 29 V9.5 L9.5 1.5 H29" stroke="currentColor" stroke-width="1.3"/><path d="M5.5 5.5 l3 -3 l3 3 l-3 3 z" fill="currentColor"/></svg>"##;

/// The divider under the name.
const DIVIDER: &str = r##"<svg class="divider" viewBox="0 0 300 22"><defs><linearGradient id="dl" gradientUnits="userSpaceOnUse" x1="0" y1="11" x2="124" y2="11"><stop offset="0" stop-color="#d9b45a" stop-opacity="0"/><stop offset="1" stop-color="#d9b45a"/></linearGradient><linearGradient id="dr" gradientUnits="userSpaceOnUse" x1="300" y1="11" x2="176" y2="11"><stop offset="0" stop-color="#d9b45a" stop-opacity="0"/><stop offset="1" stop-color="#d9b45a"/></linearGradient></defs><path d="M0 11 H124" stroke="url(#dl)" stroke-width="1"/><path d="M176 11 H300" stroke="url(#dr)" stroke-width="1"/><circle cx="130" cy="11" r="1.6" fill="#d9b45a"/><circle cx="170" cy="11" r="1.6" fill="#d9b45a"/><path d="M150 1 L158 11 L150 21 L142 11 Z" fill="none" stroke="#f0d68c" stroke-width="1.1"/><path d="M150 6 L154 11 L150 16 L146 11 Z" fill="#7fd8ff"/><path d="M139 11 L143 9 L143 13 Z" fill="#d9b45a"/><path d="M161 11 L157 9 L157 13 Z" fill="#d9b45a"/></svg>"##;

/// The emblem, for a copy on the page (the navigation's, or the footer's),
/// with `prefix` put before each of its gradients' ids, so the copies don't
/// share ids with each other or with the welcome overlay's.
pub(super) fn emblem_art(prefix: &str) -> String {
    EMBLEM
        .replace("id=\"f", &format!("id=\"{prefix}f"))
        .replace("url(#f", &format!("url(#{prefix}f"))
}

/// The divider, for another copy on the same page (the menu's, or a
/// playlist's overlay's), renamed in the same way.
pub fn divider_art(prefix: &str) -> String {
    DIVIDER
        .replace("id=\"d", &format!("id=\"{prefix}d"))
        .replace("url(#d", &format!("url(#{prefix}d"))
}

/// The shop's name, set like the coming-soon title: the words in Cinzel, an
/// ampersand in italic Cormorant. Each word is its own span, as the welcome
/// overlay's are in index.html, where intro.js and the phone layout (a word
/// per line) both rely on that. The navigation, its menu, the footer and the
/// homepage set the name this way.
pub fn name_words(name: &str) -> impl IntoView + use<> {
    name.split_whitespace()
        .enumerate()
        .map(|(i, word)| {
            let class = if word == "&" { "amp" } else { "w" };
            view! {
                {(i != 0).then_some(" ")}
                <span class=class>{word.to_string()}</span>
            }
        })
        .collect_view()
}

#[cfg(test)]
mod tests {
    use super::{CORNERS, DIVIDER, EMBLEM, divider_art, emblem_art};

    #[test]
    fn the_copies_have_their_own_ids() {
        let emblem = emblem_art("nav-");
        for id in ["fTL", "fTR", "fBL", "fBR"] {
            assert!(EMBLEM.contains(&format!("id=\"{id}\"")));
            assert!(emblem.contains(&format!("id=\"nav-{id}\"")));
            assert!(emblem.contains(&format!("url(#nav-{id})")));
            assert!(!emblem.contains(&format!("\"{id}\"")));
            assert!(!emblem.contains(&format!("#{id})")));
        }
        let divider = divider_art("menu-");
        for id in ["dl", "dr"] {
            assert!(DIVIDER.contains(&format!("id=\"{id}\"")));
            assert!(divider.contains(&format!("id=\"menu-{id}\"")));
            assert!(divider.contains(&format!("url(#menu-{id})")));
        }
        // Nothing else changes.
        assert_eq!(emblem.replace("nav-", ""), EMBLEM);
        assert_eq!(divider.replace("menu-", ""), DIVIDER);
    }

    /// The welcome overlay is in index.html, so it shows while the site
    /// loads. Its artwork is a copy of the artwork here.
    #[test]
    fn the_welcome_overlay_has_the_same_artwork() {
        let page = include_str!("../../index.html");
        for (name, art) in [
            ("EMBLEM", EMBLEM),
            ("CORNERS", CORNERS),
            ("DIVIDER", DIVIDER),
        ] {
            assert!(
                page.contains(art),
                "index.html's welcome overlay doesn't have {name} as it is here"
            );
        }
        // The name, a word to a span, as `name_words` sets it and as
        // assets/js/intro.js needs it.
        assert!(page.contains(
            r#"<h1 id="title"><span class="w">Aether</span> <span class="amp">&amp;</span> <span class="w">Allure</span></h1>"#
        ));
        // Enter is its only way on.
        assert_eq!(page.matches("<button").count(), 1);
        assert_eq!(page.matches("<a ").count(), 0);
    }
}
