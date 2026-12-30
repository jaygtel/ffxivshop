//! `shop.toml`: the shop's own settings, read when a service starts. This
//! module reads and checks that file.
//!
//! It holds what rarely changes: the site, the shop, the house, how to get in
//! touch, how prices are worked out, and where the catalogue is. What's on
//! sale isn't here any more: that's `stock.toml` and the item files (see
//! `stock`, `item` and `catalogue`).
//!
//! The orders service opens it to answer the page and to price orders, the
//! tales service for the shop's name and address, and shop-tools for the
//! world and the pricing rule. They all open it the same way, with
//! [`Config::open`], so a contact the server's `.env` doesn't set is treated
//! the same everywhere. It needs shop-core's `toml` feature, which the site
//! leaves off: the page is sent what it shows instead (see `api`).
//!
//! Nothing here reads a file or the environment. Each program passes in the
//! file's text and a lookup for the settings.

use crate::api::{self, CRAFTERS, District, Ready, Region, Status};
use crate::vars::{self, Unset};
use serde::Deserialize;
use std::collections::BTreeMap;

/// The settings the server's `.env` can change without a new release:
/// whether the shop takes orders (open, busy or closed), and a line about
/// that in the owner's own words. They aren't in shop.toml. The orders
/// service reads them when it starts, so `docker compose up -d` after
/// changing `.env` puts a change live.
pub const SETTINGS: [&str; 2] = ["SHOP_STATUS", "SHOP_STATUS_NOTE"];

fn yes() -> bool {
    true
}

fn owned_by() -> String {
    "Run by".to_string()
}

// ---------------------------------------------------------------------------
// The file
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub site: Site,
    pub shop: ShopInfo,
    pub location: Location,
    pub contact: Contact,
    #[serde(default)]
    pub social: Social,
    #[serde(default)]
    pub prices: Option<PricingRule>,
    pub catalogue: CatalogueFiles,
    /// The `${SHOP_…}` values that weren't set when the file was opened, by
    /// name. A sample shop shows their examples, and its notice says which;
    /// the live site leaves them out. Not read from shop.toml.
    #[serde(skip)]
    pub unset: Vec<String>,
}

/// About the website itself, as opposed to the shop in the game.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Site {
    /// Where the site lives, e.g. `https://aetherandallure.com`.
    #[serde(default)]
    pub address: Option<String>,
    /// Who owns the copyright in the site's design. Shown in the footer.
    pub copyright: String,
    /// The year the copyright notice starts from.
    pub since: u16,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShopInfo {
    /// The shop's name, shown large at the top of the page.
    pub name: String,
    /// Shown in «angle quotes» above the name, like an NPC title.
    #[serde(default)]
    pub title: Option<String>,
    /// The character who owns the shop, e.g. "Sigrid Halvorsen".
    pub owner: String,
    /// How the owner is described, e.g. "Owned and designed by".
    #[serde(default = "owned_by")]
    pub owner_role: String,
    #[serde(default)]
    pub tagline: Option<String>,
    /// Whether the shop takes orders. Set by SHOP_STATUS (see SETTINGS), not
    /// shop.toml: open until the server says otherwise.
    #[serde(skip)]
    pub status: Status,
    /// A line beside the status, in the owner's own words (SHOP_STATUS_NOTE).
    #[serde(skip)]
    pub status_note: Option<String>,
    /// Used for any item without its own `ready` time.
    #[serde(default, deserialize_with = "api::ready_in_words")]
    pub default_ready: Option<Ready>,
    /// Job abbreviation → level, e.g. `GSM = 100`.
    #[serde(default)]
    pub crafters: BTreeMap<String, u16>,
    /// The steps shown under "How ordering works".
    #[serde(default)]
    pub how_to_order: Vec<String>,
    /// Which Lodestone the item links open: na, eu, fr, de or jp.
    #[serde(default)]
    pub lodestone: Region,
    /// Show item icons (loaded from XIVAPI).
    #[serde(default = "yes")]
    pub icons: bool,
    /// Load Square Enix's Eorzea Database hover tooltips.
    #[serde(default = "yes")]
    pub tooltips: bool,
    /// Shows a "sample shop" notice while you're still filling things in.
    #[serde(default)]
    pub demo: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Location {
    pub data_center: String,
    pub world: String,
    pub district: District,
    pub ward: u8,
    pub plot: u8,
    /// "Small", "Medium" or "Large".
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    /// For example how quickly you usually reply.
    #[serde(default)]
    pub note: Option<String>,
    /// Show a ready-made `/tell Name@World` command under Request a craft.
    #[serde(default = "yes")]
    pub tell: bool,
    /// The order panel's Send by email button, which needs the orders
    /// service's settings in `.env`.
    #[serde(default)]
    pub send_by_email: bool,
    #[serde(default)]
    pub friend_request: bool,
    /// Visitors can leave a note in your estate's message book.
    #[serde(default)]
    pub message_book: bool,
    /// A linkshell or cross-world linkshell people can find you in.
    #[serde(default)]
    pub linkshell: Option<String>,
    #[serde(default)]
    pub discord: Option<String>,
    /// An invite link, starting with `https://`
    #[serde(default)]
    pub discord_server: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub links: Vec<Link>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub label: String,
    pub url: String,
}

/// Your profiles elsewhere, shown as icons in every page's footer, beside
/// your email from `[contact]`. They come from `.env` (see shop.toml), so
/// they aren't checked here: the footer leaves out any that isn't a web
/// address.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Social {
    /// Your Discord profile, such as `https://discord.com/users/…`
    #[serde(default)]
    pub discord: Option<String>,
    /// Your X profile, such as `https://x.com/…`
    #[serde(default)]
    pub x: Option<String>,
    /// Your character's page on the Lodestone.
    #[serde(default)]
    pub lodestone: Option<String>,
}

/// How shop-tools sets prices from the market board (`[prices]`). The page
/// never sees this; it's read here so a mistake stops every program the
/// same way.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PricingRule {
    /// Percent below the cheapest listing, e.g. 0.5.
    pub undercut: f64,
    /// Percent added to what an item's materials cost, to give the floor its
    /// standard price never goes below, e.g. 20.
    pub margin: f64,
    /// The most a standard price may rise from one run of shop-tools to the
    /// next, as a percent of the price before, e.g. 30. Without the line
    /// there's no limit, and a price rises to whatever the market says. That
    /// also keeps a shop.toml written before this setting existed reading
    /// exactly as it did.
    #[serde(default)]
    pub max_rise: Option<f64>,
}

/// Where the catalogue is (`[catalogue]`), relative to shop.toml's own
/// folder.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogueFiles {
    /// The master list of what's on sale, e.g. `stock.toml`.
    pub stock: String,
}

// ---------------------------------------------------------------------------
// Reading and checking
// ---------------------------------------------------------------------------

impl Config {
    /// Reads shop.toml as text that already has its `${SHOP_…}` values
    /// filled in. The error explains every problem found, one per line.
    pub fn from_toml(text: &str) -> Result<Config, String> {
        let config: Config = toml::from_str(text).map_err(|e| e.to_string())?;
        let problems = config.problems();
        if problems.is_empty() {
            Ok(config)
        } else {
            Err(problems.join("\n"))
        }
    }

    /// Opens shop.toml the one way every program does: its `${SHOP_…}`
    /// values come from `lookup`, and one that isn't set shows its example
    /// on a sample shop (demo = true) but is left out of the live shop, so
    /// the live site never shows a contact it hasn't been given.
    pub fn open(text: &str, lookup: impl Fn(&str) -> Option<String>) -> Result<Config, String> {
        let filled = vars::fill(text, Unset::Example, &lookup)?;
        let mut config = Config::from_toml(&filled.text)?;
        let unset = if config.shop.demo || filled.unset.is_empty() {
            filled.unset
        } else {
            let left_out = vars::fill(text, Unset::LeaveOut, &lookup)?;
            config = Config::from_toml(&left_out.text)?;
            left_out.unset
        };
        config.unset = unset.into_iter().map(|(name, _)| name).collect();
        Ok(config)
    }

    /// Takes the shop's status and its note from the server's settings (see
    /// SETTINGS), through `lookup`. Left empty, the shop is open, with no
    /// note. Gives back what was wrong, if anything: a status that isn't
    /// open, busy or closed counts as closed, so a mistake never opens the
    /// shop.
    pub fn apply_settings(&mut self, lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
        let [status_setting, note_setting] = SETTINGS;
        let given = |name: &str| {
            lookup(name)
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        };
        self.shop.status_note = given(note_setting);
        let (status, problem) = match given(status_setting) {
            None => (Status::Open, None),
            Some(given) => match Status::read(&given) {
                Some(status) => (status, None),
                None => (
                    Status::Closed,
                    Some(format!(
                        "{status_setting} is \"{given}\", which isn't open, busy or closed, so the shop counts as closed"
                    )),
                ),
            },
        };
        self.shop.status = status;
        problem
    }

    fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();

        if self.site.copyright.trim().is_empty() {
            out.push("[site] copyright needs the name of whoever owns the site design".into());
        }
        if !(2000..=2200).contains(&self.site.since) {
            out.push(format!(
                "[site] since should be a year, like 2026 (got {})",
                self.site.since
            ));
        }
        if let Some(address) = &self.site.address
            && !is_web_url(address)
        {
            out.push(format!(
                "[site] address \"{address}\" should start with https://"
            ));
        }

        for job in self.shop.crafters.keys() {
            if !CRAFTERS.iter().any(|(abbr, _)| abbr == job) {
                out.push(format!(
                    "[shop.crafters] \"{job}\" isn't a crafting or gathering job; use {}",
                    CRAFTERS.map(|(abbr, _)| abbr).join(", ")
                ));
            }
        }

        if !(1..=60).contains(&self.location.plot) {
            out.push(format!(
                "[location] plot is {}, but plots run from 1 to 60 (31-60 are the subdivision)",
                self.location.plot
            ));
        }
        if !(1..=30).contains(&self.location.ward) {
            out.push(format!(
                "[location] ward is {}, but wards run from 1 to 30",
                self.location.ward
            ));
        }

        if let Some(prices) = &self.prices {
            out.extend(undercut_problem(prices.undercut));
            if !(prices.margin.is_finite() && prices.margin >= 0.0) {
                out.push(format!(
                    "[prices] margin should be a percentage of 0 or more, like margin = 20 (it's {})",
                    prices.margin
                ));
            }
            // 0 would stop every price ever rising again, which nobody
            // means. For no limit, the line is left out.
            if let Some(max_rise) = prices.max_rise
                && !(max_rise.is_finite() && max_rise > 0.0)
            {
                out.push(format!(
                    "[prices] max_rise should be a percentage above 0, like max_rise = 30 (it's {max_rise}). For no limit, leave the line out."
                ));
            }
        }

        if let Some(url) = &self.contact.discord_server
            && !is_web_url(url)
        {
            out.push(format!(
                "[contact] discord_server \"{url}\" should be an invite link starting with https://"
            ));
        }
        for link in &self.contact.links {
            if !is_web_url(&link.url) {
                out.push(format!(
                    "[[contact.links]] \"{}\" needs an address starting with https://",
                    link.label
                ));
            }
        }

        // The file is read from the shop folder, so it can only name a file
        // inside that folder.
        let stock = &self.catalogue.stock;
        let inside = !stock.trim().is_empty()
            && !stock.starts_with(['/', '\\'])
            && !stock.contains(':')
            && !stock.split(['/', '\\']).any(|part| part == "..");
        if !inside {
            out.push(format!(
                "[catalogue] stock \"{stock}\" should name a file in the shop folder, like stock = \"stock.toml\""
            ));
        }

        out
    }

    /// Things worth knowing that don't stop the shop from working.
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.shop.demo {
            out.push(
                "demo = true, so the page says it's a sample shop. Set demo = false under [shop] once your own details are in."
                    .to_string(),
            );
        }
        out
    }

    /// The site's part of the file, as the page and the link previews use
    /// it.
    pub fn public_site(&self) -> api::Site {
        api::Site {
            address: self.site.address.clone(),
            copyright: self.site.copyright.clone(),
            since: self.site.since,
        }
    }

    pub(crate) fn public_shop(&self) -> api::ShopInfo {
        let shop = &self.shop;
        api::ShopInfo {
            name: shop.name.clone(),
            title: shop.title.clone(),
            owner: shop.owner.clone(),
            owner_role: shop.owner_role.clone(),
            tagline: shop.tagline.clone(),
            status: shop.status,
            status_note: shop.status_note.clone(),
            crafters: shop.crafters.clone(),
            how_to_order: shop.how_to_order.clone(),
            lodestone: shop.lodestone,
            icons: shop.icons,
            tooltips: shop.tooltips,
            demo: shop.demo,
        }
    }

    pub(crate) fn public_location(&self) -> api::Location {
        let place = &self.location;
        api::Location {
            data_center: place.data_center.clone(),
            world: place.world.clone(),
            district: place.district,
            ward: place.ward,
            plot: place.plot,
            size: place.size.clone(),
            note: place.note.clone(),
        }
    }

    pub(crate) fn public_contact(&self) -> api::Contact {
        let contact = &self.contact;
        api::Contact {
            note: contact.note.clone(),
            tell: contact.tell,
            send_by_email: contact.send_by_email,
            friend_request: contact.friend_request,
            message_book: contact.message_book,
            linkshell: contact.linkshell.clone(),
            discord: contact.discord.clone(),
            discord_server: contact.discord_server.clone(),
            email: contact.email.clone(),
            links: contact
                .links
                .iter()
                .map(|link| api::Link {
                    label: link.label.clone(),
                    url: link.url.clone(),
                })
                .collect(),
        }
    }

    pub(crate) fn public_social(&self) -> api::Social {
        api::Social {
            discord: self.social.discord.clone(),
            x: self.social.x.clone(),
            lodestone: self.social.lodestone.clone(),
        }
    }
}

/// Only `https://` addresses pass: the messages have always asked for one,
/// and a plain `http://` link on a shop page would be a step down for
/// whoever follows it.
fn is_web_url(text: &str) -> bool {
    text.starts_with("https://")
}

/// What's wrong with `[prices] undercut`, if anything. It has to be a
/// percentage from 0 to under 100: taking 100% or more off a price would
/// leave nothing to sell for. Reading shop.toml checks it with this, and
/// shop-tools reads shop.toml through here before it sets any prices, so
/// there is one check and one message for it.
pub fn undercut_problem(undercut: f64) -> Option<String> {
    if (0.0..100.0).contains(&undercut) {
        None
    } else {
        Some(format!(
            "[prices] undercut should be a percentage from 0 to under 100 (it's {undercut})"
        ))
    }
}

// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../tests/sample-shop/shop.toml");

    fn from(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            pairs
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.to_string())
        }
    }

    /// The sample shop's shop.toml with its examples filled in.
    fn filled() -> String {
        vars::fill(SAMPLE, Unset::Example, from(&[])).unwrap().text
    }

    /// shop.toml as a sample shop or as the live site.
    fn shop_toml(demo: bool) -> String {
        let text = SAMPLE.replacen("\ndemo = true\n", &format!("\ndemo = {demo}\n"), 1);
        assert!(text.contains(&format!("\ndemo = {demo}\n")));
        text
    }

    #[test]
    fn the_sample_shop_reads_cleanly() {
        let config = Config::from_toml(&filled()).expect("the sample shop.toml should be valid");
        assert_eq!(config.shop.name, "The Sample Shop");
        assert_eq!(config.catalogue.stock, "stock.toml");
        let prices = config.prices.unwrap();
        assert_eq!((prices.undercut, prices.margin), (0.5, 20.0));
        assert_eq!(config.shop.default_ready, Some(Ready { minutes: 1440 }));
    }

    #[test]
    fn mistakes_are_reported() {
        let base = filled();
        let typo = base.replacen("owner = ", "onwer = ", 1);
        let err = Config::from_toml(&typo).unwrap_err();
        assert!(err.contains("onwer"), "{err}");

        // What's on sale lives in stock.toml now: an item left in shop.toml
        // is a mistake, and so is a category.
        let old = format!("{base}\n[[item]]\nname = \"Sample Rapier\"\n");
        assert!(Config::from_toml(&old).unwrap_err().contains("item"));
        let old = format!("{base}\n[[category]]\nkey = \"arms\"\nlabel = \"Arms\"\n");
        assert!(Config::from_toml(&old).unwrap_err().contains("category"));

        let nowhere = base.replacen("stock = \"stock.toml\"", "stock = \"../stock.toml\"", 1);
        let err = Config::from_toml(&nowhere).unwrap_err();
        assert!(err.contains("[catalogue] stock"), "{err}");
    }

    /// The sample shop.toml with no `max_rise` line.
    fn without_max_rise(text: &str) -> String {
        text.lines()
            .filter(|line| !line.starts_with("max_rise"))
            .map(|line| format!("{line}\n"))
            .collect()
    }

    #[test]
    fn price_settings_are_checked() {
        let base = filled();
        assert!(Config::from_toml(&base).unwrap().prices.is_some());

        let too_much = base.replacen("undercut = 0.5 ", "undercut = 100 ", 1);
        let err = Config::from_toml(&too_much).unwrap_err();
        assert!(err.contains("[prices] undercut"), "{err}");

        let below = base.replacen("margin = 20 ", "margin = -5 ", 1);
        let err = Config::from_toml(&below).unwrap_err();
        assert!(err.contains("[prices] margin"), "{err}");

        // Without the line there's no limit on a rise, which is also how a
        // shop.toml from before max_rise existed reads. With it, the limit
        // is whatever the line says.
        let before = without_max_rise(&base);
        let prices = Config::from_toml(&before).unwrap().prices.unwrap();
        assert_eq!(prices.max_rise, None);
        let set = before.replacen("[prices]\n", "[prices]\nmax_rise = 12.5\n", 1);
        let prices = Config::from_toml(&set).unwrap().prices.unwrap();
        assert_eq!(prices.max_rise, Some(12.5));
        let never = before.replacen("[prices]\n", "[prices]\nmax_rise = 0\n", 1);
        let err = Config::from_toml(&never).unwrap_err();
        assert!(err.contains("[prices] max_rise"), "{err}");

        // The old 2% rule is gone: a leftover own_mats stops the file.
        let old = base.replacen("[prices]\n", "[prices]\nown_mats = 2\n", 1);
        let err = Config::from_toml(&old).unwrap_err();
        assert!(err.contains("own_mats"), "{err}");

        let typo = base.replacen("undercut = ", "undercutt = ", 1);
        let err = Config::from_toml(&typo).unwrap_err();
        assert!(err.contains("undercutt"), "{err}");
    }

    #[test]
    fn the_undercut_runs_from_0_to_under_100() {
        assert_eq!(undercut_problem(0.0), None);
        assert_eq!(undercut_problem(99.9999), None);
        // A whole number, as `undercut = 2` reads.
        assert_eq!(undercut_problem(2.0), None);
        assert_eq!(
            undercut_problem(100.0).as_deref(),
            Some("[prices] undercut should be a percentage from 0 to under 100 (it's 100)")
        );
        assert!(undercut_problem(-0.5).is_some());
        assert!(undercut_problem(f64::NAN).is_some());
    }

    #[test]
    fn addresses_start_with_https() {
        let base = filled();
        let plain = base.replacen(
            "address = \"https://shop.example\"",
            "address = \"http://shop.example\"",
            1,
        );
        let err = Config::from_toml(&plain).unwrap_err();
        assert!(err.contains("should start with https://"), "{err}");

        // The link goes under [contact], so it's added before [social].
        let link = base.replacen(
            "\n[social]\n",
            "\n[[contact.links]]\nlabel = \"Carrd\"\nurl = \"http://example.com\"\n\n[social]\n",
            1,
        );
        let err = Config::from_toml(&link).unwrap_err();
        assert!(
            err.contains("\"Carrd\" needs an address starting with https://"),
            "{err}"
        );
    }

    #[test]
    fn the_house_is_at_a_ward_and_plot_the_game_has() {
        let base = filled();
        let at = |ward: u8, plot: u8| {
            let text = base
                .replacen("ward = 12", &format!("ward = {ward}"), 1)
                .replacen("plot = 34", &format!("plot = {plot}"), 1);
            assert_ne!(text, base);
            Config::from_toml(&text)
        };
        // Each district has 30 wards of 60 plots, counting the subdivision.
        assert!(at(1, 1).is_ok());
        assert!(at(30, 60).is_ok());
        for ward in [0, 31] {
            let err = at(ward, 34).unwrap_err();
            assert!(err.contains("wards run from 1 to 30"), "{err}");
        }
        for plot in [0, 61] {
            let err = at(12, plot).unwrap_err();
            assert!(err.contains("plots run from 1 to 60"), "{err}");
        }
    }

    #[test]
    fn the_server_says_whether_the_shop_is_open() {
        let mut config = Config::from_toml(&filled()).unwrap();

        // Nothing set: open, with no note.
        assert_eq!(config.apply_settings(from(&[])), None);
        assert_eq!(config.shop.status, Status::Open);
        assert_eq!(config.shop.status_note, None);

        assert_eq!(
            config.apply_settings(from(&[
                ("SHOP_STATUS", " Closed "),
                ("SHOP_STATUS_NOTE", " Back on 12 February. ")
            ])),
            None
        );
        assert_eq!(config.shop.status, Status::Closed);
        assert_eq!(
            config.shop.status_note.as_deref(),
            Some("Back on 12 February.")
        );

        // A note of only spaces is no note.
        assert_eq!(
            config.apply_settings(from(&[
                ("SHOP_STATUS", "closed"),
                ("SHOP_STATUS_NOTE", " ")
            ])),
            None
        );
        assert_eq!(config.shop.status_note, None);

        assert_eq!(
            config.apply_settings(from(&[("SHOP_STATUS", "BUSY")])),
            None
        );
        assert_eq!(config.shop.status, Status::Busy);

        // A mistake never opens the shop.
        let problem = config
            .apply_settings(from(&[("SHOP_STATUS", "opne")]))
            .unwrap();
        assert_eq!(config.shop.status, Status::Closed);
        assert!(problem.contains("\"opne\""), "{problem}");

        // Back to open once it's emptied again.
        assert_eq!(config.apply_settings(from(&[("SHOP_STATUS", "")])), None);
        assert_eq!(config.shop.status, Status::Open);
    }

    #[test]
    fn the_status_is_not_set_in_shop_toml() {
        // It comes from the server's .env, so a status left in shop.toml stops
        // the service and says which line.
        let old = filled().replacen("\n[shop]\n", "\n[shop]\nstatus = \"open\"\n", 1);
        let err = Config::from_toml(&old).unwrap_err();
        assert!(err.contains("status"), "{err}");
    }

    #[test]
    fn the_copyright_needs_a_name() {
        let missing = filled().replacen("copyright = \"Mira Ashwood\"", "copyright = \" \"", 1);
        assert!(
            Config::from_toml(&missing)
                .unwrap_err()
                .contains("copyright")
        );
    }

    #[test]
    fn the_sample_shop_fills_in_every_way() {
        // Nothing set: a sample shop shows its examples and says which.
        let config = Config::open(&shop_toml(true), from(&[])).unwrap();
        assert_eq!(config.contact.discord.as_deref(), Some("your.discord.name"));
        assert!(config.unset.contains(&"SHOP_DISCORD".to_string()));

        // Set: the value is used, on a sample shop and on the live one.
        let set = from(&[
            ("SHOP_DISCORD", "mira.crafts"),
            ("SHOP_EMAIL", "mira@example.com"),
        ]);
        let config = Config::open(&shop_toml(true), &set).unwrap();
        assert_eq!(config.contact.discord.as_deref(), Some("mira.crafts"));
        let config = Config::open(&shop_toml(false), &set).unwrap();
        assert_eq!(config.contact.email.as_deref(), Some("mira@example.com"));
    }

    #[test]
    fn the_live_site_never_shows_an_example() {
        let config = Config::open(&shop_toml(false), from(&[])).unwrap();
        assert_eq!(config.contact.discord, None);
        assert_eq!(config.contact.email, None);
        assert_eq!(config.social.x, None);
        assert!(config.unset.contains(&"SHOP_EMAIL".to_string()));
        assert!(config.warnings().is_empty());
        assert!(
            Config::open(&shop_toml(true), from(&[]))
                .unwrap()
                .warnings()[0]
                .contains("demo = true")
        );
    }
}
