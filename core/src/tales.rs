//! Tales From Eorzea, the journal on the Tales pages, as the site and the
//! tales service share it: its addresses and words, and the cards and tales
//! the service reads from Ghost for the site. The Tales pages
//! (src/pages/tales.rs) and the tales service (tales/, which writes them)
//! both use it from shop-core, so they always agree. Keep it free of
//! browser-only code.

use serde::{Deserialize, Serialize};

/// The journal's name: the Tales page's window title, and the end of each
/// tale's browser tab title.
pub const NAME: &str = "Tales From Eorzea";

/// The line under the name on the Tales page, which its link previews share
/// too.
pub const ABOUT: &str = "Sigrid Halvorsen's journal of her journey through Evercold.";

/// The Tales page, with every tale's card, newest first. Each tale has its
/// own page beneath it, at `/tales/<slug>`.
pub const ADDRESS: &str = "/tales";

/// Where the site reads the cards and the tales: the tales service, behind
/// the site's own web server (see deploy/nginx.conf).
pub const API_ADDRESS: &str = "/api/tales/posts";

/// Where the tales' pictures are. The tales service reads them from Ghost.
pub const PICTURES: &str = "/tales/images/";

/// The picture link previews of the Tales page share (made the way
/// og-card.png was), with its size and its description for people who
/// can't see it. Tales with spoilers share it too, when they have no
/// picture of their own for sharing.
pub const CARD_PICTURE: &str = "/assets/img/tales-card.png";
pub const CARD_SIZE: (u32, u32) = (1200, 630);
pub const CARD_ALT: &str =
    "Tales From Eorzea: Sigrid Halvorsen's journal of her journey through Evercold.";

/// Cards to a page. Older tales load a page at a time.
pub const PER_PAGE: u32 = 12;

/// A tale's own page: `/tales/<slug>`.
pub fn address(slug: &str) -> String {
    format!("{ADDRESS}/{slug}")
}

/// The slug of the tale whose page is at `path`, if it's a tale's page.
pub fn slug_at(path: &str) -> Option<&str> {
    path.strip_prefix(ADDRESS)?
        .strip_prefix('/')
        .filter(|slug| is_slug(slug))
}

/// Whether `text` could be a tale's slug: the end of its address, which
/// Ghost makes from the title. Ghost's slugs are lower-case letters, digits,
/// hyphens and underscores, at most 191 characters long.
pub fn is_slug(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 191
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Where the site reads a page of cards, from 1 (the newest).
pub fn cards_address(page: u32) -> String {
    format!("{API_ADDRESS}?page={page}")
}

/// Where the site reads a tale.
pub fn tale_address(slug: &str) -> String {
    format!("{API_ADDRESS}/{slug}")
}

/// The browser tab's title on the Tales page.
pub fn list_title(shop_name: &str) -> String {
    format!("{NAME} – {shop_name}")
}

/// The browser tab's title on a tale's page.
pub fn tab_title(title: &str) -> String {
    format!("{title} – {NAME}")
}

/// A picture, and its description for people who can't see it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    /// Where it is. Ghost's own pictures are under /tales/images/.
    pub src: String,
    /// The same picture at other widths, for the browser to choose from (an
    /// `<img>`'s srcset), when Ghost can make them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub srcset: Option<String>,
    /// Empty when the picture has no description.
    #[serde(default)]
    pub alt: String,
}

/// A tale's card on the Tales page.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub slug: String,
    pub title: String,
    /// The day it was published, written out: "1 December 2026".
    pub date: String,
    /// When it was published, as Ghost gives it, such as
    /// "2026-12-01T10:00:00.000+00:00", for the page's `<time>`.
    pub published: String,
    /// The excerpt written for it, or else a line that gives nothing away.
    pub summary: String,
    /// The card's picture. A tale with spoilers only shows a picture chosen
    /// for sharing, never its feature picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
    /// Minutes to read it, as Ghost works it out, or 0 when Ghost didn't say.
    #[serde(default)]
    pub minutes: u32,
    /// Tagged #spoilers in Ghost.
    #[serde(default)]
    pub spoilers: bool,
}

/// A page of cards, newest first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Cards {
    pub tales: Vec<Card>,
    /// Which page this is, from 1, and how many there are.
    pub page: u32,
    pub pages: u32,
}

/// Who wrote a tale, from their Ghost profile.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Author {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bio: Option<String>,
}

/// The tale before or after another, for the links at the foot of a tale.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Neighbour {
    pub slug: String,
    pub title: String,
}

/// A tale, as its page shows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Tale {
    #[serde(flatten)]
    pub card: Card,
    /// The feature picture, at the top of the tale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<Picture>,
    /// The feature picture's caption, as HTML the tales service has cleaned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<Author>,
    /// The tale itself, as HTML the tales service has cleaned (see
    /// tales/src/clean.rs).
    pub html: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub newer: Option<Neighbour>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub older: Option<Neighbour>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_what_ghost_makes() {
        assert!(is_slug("day-one-of-early-access"));
        assert!(is_slug("2026_recap"));
        assert!(!is_slug(""));
        assert!(!is_slug("Day-One"));
        assert!(!is_slug("day one"));
        assert!(!is_slug("../tales"));
        assert!(!is_slug("caf\u{e9}"));
        assert!(is_slug(&"a".repeat(191)));
        assert!(!is_slug(&"a".repeat(192)));
    }

    #[test]
    fn a_tale_has_its_own_address() {
        assert_eq!(address("day-one"), "/tales/day-one");
        assert_eq!(slug_at("/tales/day-one"), Some("day-one"));
        assert_eq!(slug_at("/tales"), None);
        assert_eq!(slug_at("/tales/"), None);
        assert_eq!(slug_at("/tales/day-one/"), None);
        assert_eq!(slug_at("/talesday-one"), None);
        assert_eq!(slug_at("/tales/images/2026/12/a.jpg"), None);
        assert_eq!(cards_address(2), "/api/tales/posts?page=2");
        assert_eq!(tale_address("day-one"), "/api/tales/posts/day-one");
        assert_eq!(
            list_title("Aether & Allure"),
            "Tales From Eorzea – Aether & Allure"
        );
        assert_eq!(
            tab_title("Day One of Early Access"),
            "Day One of Early Access – Tales From Eorzea"
        );
    }

    #[test]
    fn a_tale_reads_back_as_it_was_written() {
        let tale = Tale {
            card: Card {
                slug: "day-one".into(),
                title: "Day One".into(),
                date: "1 December 2026".into(),
                published: "2026-12-01T10:00:00.000+00:00".into(),
                summary: "A tale by Sigrid Halvorsen.".into(),
                picture: None,
                minutes: 4,
                spoilers: true,
            },
            html: "<p>Snow.</p>".into(),
            older: Some(Neighbour {
                slug: "arrival".into(),
                title: "Arrival".into(),
            }),
            ..Tale::default()
        };
        let json = serde_json::to_string(&tale).unwrap();
        // The card's details sit beside the tale's own, and what isn't there
        // is left out.
        assert!(
            json.starts_with(r#"{"slug":"day-one","title":"Day One""#),
            "{json}"
        );
        assert!(
            !json.contains("picture") && !json.contains("newer"),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<Tale>(&json).unwrap(), tale);
    }
}
