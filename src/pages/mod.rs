//! The site's pages, each at its own address: the homepage at /,
//! the shop at /shop, Tales From Eorzea at /tales (with each tale beneath
//! it, at /tales/<slug>), its livestreams at /live, and the contact page at
//! /contact. src/app.rs shows the page for the address. The navigation at
//! the top (components/site_nav.rs) and the footer (components/footer.rs)
//! link to the pages in `MENU`.
//!
//! The server answers each page's address with the same index.html, then the
//! site shows the right page. So a new page needs its address added to
//! deploy/nginx.conf as well, or the server won't find it: a test below
//! checks that every page is there.

mod contact;
mod home;
mod live;
mod shop;
mod tales;

pub use contact::{ContactPage, MessageDraft};
pub use home::HomePage;
pub use live::LivePage;
pub use shop::ShopPage;
pub use tales::{TalePage, TalesKept, TalesPage};

/// The homepage's address.
pub const HOME: &str = "/";
/// The shop page's address.
pub const SHOP: &str = "/shop";
/// What the shop page's address calls a search for its wares:
/// /shop?search=Rapier opens the shop with "Rapier" in its search box.
pub const SEARCH: &str = "search";

/// The shop page's address with a search for a ware by its name, so the
/// list shows that ware. The homepage's featured wares link to it.
pub fn shop_search(name: &str) -> String {
    let mut address = format!("{SHOP}?{SEARCH}=");
    // Anything but a letter, a digit or one of -._~ is written as its bytes
    // in hex, as addresses need: a space is %20, an apostrophe %27.
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            address.push(byte as char);
        } else {
            address.push_str(&format!("%{byte:02X}"));
        }
    }
    address
}

/// The Tales page's address. Each tale has its own page beneath it.
pub const TALES: &str = crate::tales::ADDRESS;
/// The Live page's address.
pub const LIVE: &str = crate::live::ADDRESS;
/// The contact page's address.
pub const CONTACT: &str = "/contact";

/// Every page's name and address.
pub const PAGES: [(&str, &str); 5] = [
    ("Home", HOME),
    ("Shop", SHOP),
    ("Tales", TALES),
    ("Live", LIVE),
    ("Contact", CONTACT),
];

/// The pages the navigation and the footer list, in their order. The contact
/// page is left out for now. It's still a page, and the order slip still
/// links to it.
///
/// Keep this at four pages, or set the footer out again: where its columns
/// become panels, it lines the last of these up with the tales' pictures
/// (see --pages-drop in assets/scss/components/_footer.scss).
pub const MENU: [(&str, &str); 4] = [
    ("Home", HOME),
    ("Shop", SHOP),
    ("Tales", TALES),
    ("Live", LIVE),
];

/// The page's own address for `path`: the homepage's for its file name,
/// /index.html (which the site sends on to /), and `path` otherwise.
pub fn page_address(path: &str) -> &str {
    if path == "/index.html" { HOME } else { path }
}

/// The name of the page at `path`, if there's a page there.
pub fn name(path: &str) -> Option<&'static str> {
    PAGES
        .iter()
        .find(|(_, address)| *address == path)
        .map(|(name, _)| *name)
}

/// The browser tab's title on the page at `path`: just the shop's name on
/// the homepage, with the page's name before it on the others, and the
/// journal's whole name on the Tales page and the Live page. (Each tale's
/// page sets its own: see src/pages/tales.rs.)
pub fn title(path: &str, shop_name: &str) -> String {
    if path == HOME {
        return shop_name.to_string();
    }
    if path == TALES {
        return crate::tales::list_title(shop_name);
    }
    if path == LIVE {
        return crate::live::title(shop_name);
    }
    let page = name(path).unwrap_or("Page not found");
    format!("{page} – {shop_name}")
}

#[cfg(test)]
mod tests {
    use super::{
        CONTACT, HOME, LIVE, MENU, PAGES, SHOP, TALES, name, page_address, shop_search, title,
    };

    #[test]
    fn a_search_for_a_ware_fits_in_an_address() {
        assert_eq!(shop_search("Rapier"), "/shop?search=Rapier");
        // Spaces, apostrophes, ampersands and accents are written in hex, so
        // none of them ends the search early or reads as something else.
        assert_eq!(
            shop_search("Archon's Ring & Chain"),
            "/shop?search=Archon%27s%20Ring%20%26%20Chain"
        );
        assert_eq!(shop_search("Crème #1"), "/shop?search=Cr%C3%A8me%20%231");
    }

    /// The server's settings, which must answer every page's address.
    const NGINX: &str = include_str!("../../deploy/nginx.conf");

    #[test]
    fn the_server_answers_every_page() {
        for (page, address) in PAGES {
            // The homepage is index.html itself.
            if address == HOME {
                continue;
            }
            assert!(
                NGINX.contains(&format!("location = {address} {{")),
                "deploy/nginx.conf has no `location = {address}` for the {page} page"
            );
        }
    }

    #[test]
    fn the_menus_list_four_pages_without_contact() {
        let listed: Vec<&str> = MENU.iter().map(|(page, _)| *page).collect();
        assert_eq!(listed, ["Home", "Shop", "Tales", "Live"]);
        // Every one of them is a page, by the same name.
        for entry in MENU {
            assert!(PAGES.contains(&entry), "{entry:?}");
        }
        // The contact page is still a page.
        assert_eq!(name(CONTACT), Some("Contact"));
    }

    #[test]
    fn each_page_has_its_own_title() {
        assert_eq!(title(HOME, "Aether & Allure"), "Aether & Allure");
        assert_eq!(title(SHOP, "Aether & Allure"), "Shop – Aether & Allure");
        assert_eq!(
            title(CONTACT, "Aether & Allure"),
            "Contact – Aether & Allure"
        );
        assert_eq!(
            title(TALES, "Aether & Allure"),
            "Tales From Eorzea – Aether & Allure"
        );
        assert_eq!(
            title(LIVE, "Aether & Allure"),
            "Tales From Eorzea: Live – Aether & Allure"
        );
        assert_eq!(
            title("/nowhere", "Aether & Allure"),
            "Page not found – Aether & Allure"
        );
        assert_eq!(name(SHOP), Some("Shop"));
        assert_eq!(name(CONTACT), Some("Contact"));
        assert_eq!(name(TALES), Some("Tales"));
        assert_eq!(name(LIVE), Some("Live"));
        assert_eq!(name("/tales/day-one"), None);
        assert_eq!(name("/shop/"), None);
    }

    #[test]
    fn the_file_name_is_the_homepage() {
        assert_eq!(page_address("/index.html"), HOME);
        assert_eq!(page_address(HOME), HOME);
        assert_eq!(page_address(SHOP), SHOP);
        assert_eq!(page_address(CONTACT), CONTACT);
        assert_eq!(page_address(TALES), TALES);
        assert_eq!(page_address(LIVE), LIVE);
        assert_eq!(page_address("/nowhere"), "/nowhere");
    }
}
