//! How the page shows the plain values it's sent: the words and the colour
//! for whether the shop takes orders, how soon an item is ready, which of
//! the shop's profiles the footer links to, and where an item's icon and the
//! Eorzea Database's tooltips come from.
//!
//! The values themselves are shop-core's (core/src/api.rs), which the orders
//! service sends. Only the page shows them, so how they look lives here and
//! not in shop-core.

use crate::api::{Ready, Shop, Social, Status};

/// Square Enix's official script that shows an Eorzea Database tooltip when a
/// visitor hovers a link to the database.
pub const EDB_TOOLTIP_SCRIPT: &str =
    "https://img.finalfantasyxiv.com/lds/pc/global/js/eorzeadb/loader.js?v2";

/// What a closed shop says after "Closed for orders." when SHOP_STATUS_NOTE
/// says nothing.
pub const CLOSED_NOTE: &str = "Please check back soon.";

/// Whether the shop takes orders, in words.
pub fn status_label(status: Status) -> &'static str {
    match status {
        Status::Open => "Taking orders",
        Status::Busy => "Busy, orders may take longer",
        Status::Closed => "Not taking orders right now",
    }
}

/// The class that colours the status, in the hero and the footer
/// (assets/scss/components/_hero.scss and _footer.scss).
pub fn status_class(status: Status) -> &'static str {
    match status {
        Status::Open => "status-open",
        Status::Busy => "status-busy",
        Status::Closed => "status-closed",
    }
}

/// The closed shop's line: the owner's own note, or else the standard one.
pub fn closed_note(shop: &Shop) -> &str {
    shop.shop.status_note.as_deref().unwrap_or(CLOSED_NOTE)
}

/// How soon something will be ready, for colouring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Soon {
    Now,
    WithinADay,
    Later,
}

pub fn soon(ready: Ready) -> Soon {
    match ready.minutes {
        0 => Soon::Now,
        1..=1440 => Soon::WithinADay,
        _ => Soon::Later,
    }
}

/// Where one of the shop's profiles is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocialSite {
    Discord,
    X,
    Lodestone,
}

/// Each profile that's set to a web address, by the name of the site it's
/// on, in the order the footer shows them. Anything that isn't an https://
/// address is left out, so the footer never makes a link out of a stray
/// word: the orders service checks shop.toml's own addresses, but these come
/// from `.env`.
pub fn profiles(social: &Social) -> Vec<(SocialSite, String)> {
    [
        (SocialSite::Discord, &social.discord),
        (SocialSite::X, &social.x),
        (SocialSite::Lodestone, &social.lodestone),
    ]
    .into_iter()
    .filter_map(|(site, url)| {
        let url = url.as_deref()?.trim();
        url.starts_with("https://").then(|| (site, url.to_string()))
    })
    .collect()
}

/// How many wares the homepage shows off.
pub const FEATURED: usize = 4;

/// The wares the homepage shows off, as their places in the shop's list: the
/// dearest ware in each category, then the dearest few of those, dearest
/// first. Taking one from each category keeps them varied, where the dearest
/// few of all might come from a single category. A ware priced "Ask" has no
/// price to compare, so it's left out.
pub fn featured(shop: &Shop) -> Vec<usize> {
    let mut dearest: Vec<(usize, u64)> = Vec::new();
    for category in &shop.categories {
        let best = shop
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.category == category.key)
            .filter_map(|(index, item)| Some((index, item.standard?)))
            // The first of them in the shop's list, where prices tie.
            .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)));
        dearest.extend(best);
    }
    dearest.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    dearest.truncate(FEATURED);
    dearest.into_iter().map(|(index, _)| index).collect()
}

/// XIVAPI serves the game's icons as PNGs.
pub fn icon_url(icon: u32) -> String {
    let folder = icon / 1000 * 1000;
    format!("https://v2.xivapi.com/api/asset?path=ui/icon/{folder:06}/{icon:06}_hr1.tex&format=png")
}

/// The words under an item's price that say what the price buys. An item
/// that stacks is priced for one of them ("each"), and one made several at a
/// time is sold in whole crafts ("each · sold in 3s"). Gear, sold one at a
/// time, needs no words.
pub fn per_words(stack: u32, yields: u32) -> Option<String> {
    match (stack > 1, yields > 1) {
        (_, true) => Some(format!("each \u{b7} sold in {yields}s")),
        (true, false) => Some("each".to_string()),
        (false, false) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_homepage_shows_off_the_dearest_ware_of_each_kind() {
        let shop = crate::sample_shop();
        let names: Vec<&str> = featured(&shop)
            .into_iter()
            .map(|index| shop.items[index].name.as_str())
            .collect();
        // One from each category, dearest first, and four at most. The
        // housing category's dearest priced ware is 50,000 gil, behind
        // these; its other ware is priced "Ask", so it isn't counted.
        assert_eq!(
            names,
            [
                "Sample Rapier",
                "Sample Longcoat",
                "Sample Hatchet",
                "Sample Ring"
            ]
        );

        // Nothing to show off in a shop where everything is "Ask".
        let mut asking = shop.clone();
        for item in &mut asking.items {
            item.standard = None;
        }
        assert!(featured(&asking).is_empty());

        // Where prices tie, the first in the shop's list.
        let mut tied = shop.clone();
        tied.items[6].category = "arms".into();
        tied.items[6].standard = tied.items[0].standard;
        assert_eq!(featured(&tied)[0], 0);
    }

    #[test]
    fn the_status_has_its_words_and_colour() {
        assert_eq!(status_label(Status::Open), "Taking orders");
        assert_eq!(status_class(Status::Busy), "status-busy");
        assert_eq!(status_class(Status::Closed), "status-closed");
        for status in [Status::Open, Status::Busy, Status::Closed] {
            assert!(!status_label(status).contains("n't"));
        }
    }

    #[test]
    fn a_closed_shop_says_the_owners_note_or_the_standard_one() {
        let mut shop = crate::sample_shop();
        assert_eq!(closed_note(&shop), CLOSED_NOTE);
        shop.shop.status_note = Some("Back on 12 February.".into());
        assert_eq!(closed_note(&shop), "Back on 12 February.");
    }

    #[test]
    fn how_soon_is_coloured_by_the_day() {
        let ready = |minutes| Ready { minutes };
        assert_eq!(soon(ready(0)), Soon::Now);
        assert_eq!(soon(ready(1)), Soon::WithinADay);
        assert_eq!(soon(ready(1440)), Soon::WithinADay);
        assert_eq!(soon(ready(1441)), Soon::Later);
    }

    #[test]
    fn the_footer_only_links_to_web_addresses() {
        let social = Social {
            discord: Some("https://discord.com/users/123".into()),
            x: Some("x.com/someone".into()),
            lodestone: Some(" https://eu.finalfantasyxiv.com/lodestone/character/1/ ".into()),
        };
        assert_eq!(
            profiles(&social),
            vec![
                (
                    SocialSite::Discord,
                    "https://discord.com/users/123".to_string()
                ),
                (
                    SocialSite::Lodestone,
                    "https://eu.finalfantasyxiv.com/lodestone/character/1/".to_string()
                ),
            ]
        );
        // A plain http:// address is no better than a stray word.
        let plain = Social {
            x: Some("http://x.com/someone".into()),
            ..Social::default()
        };
        assert!(profiles(&plain).is_empty());
        assert!(profiles(&Social::default()).is_empty());
    }

    #[test]
    fn icons_come_from_xivapi() {
        assert_eq!(
            icon_url(36880),
            "https://v2.xivapi.com/api/asset?path=ui/icon/036000/036880_hr1.tex&format=png"
        );
    }

    #[test]
    fn the_card_says_what_the_price_buys() {
        // Gear: one at a time, and nothing to say.
        assert_eq!(per_words(1, 1), None);
        // Stacks, made one at a time.
        assert_eq!(per_words(999, 1).as_deref(), Some("each"));
        // Stacks, made three at a time.
        assert_eq!(per_words(999, 3).as_deref(), Some("each \u{b7} sold in 3s"));
        let shop = crate::sample_shop();
        let words: Vec<Option<String>> = shop
            .items
            .iter()
            .map(|item| per_words(item.stack, item.yields))
            .collect();
        assert_eq!(words.iter().flatten().count(), 1);
        assert_eq!(words[4].as_deref(), Some("each \u{b7} sold in 3s"));
    }
}
