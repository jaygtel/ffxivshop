//! The shop as the page is sent it: what `GET /api/shop` answers, in JSON.
//!
//! The orders service builds a [`Shop`] from the shop folder (see
//! `catalogue`) and answers the page with it. The site reads it when it
//! opens and shows everything from it, and the orders service prices orders
//! and writes its receipts from the same one, so the receipt says what the
//! page said. Nothing in it is private: no price floors, no market details
//! and no file paths.
//!
//! The small value types the files and the page share live here too, such as
//! a ready time or a housing district, with the words the page and the
//! receipt both print for them. The site uses shop-core without its `toml`
//! feature, so everything in this module works without a TOML parser. Keep
//! it free of browser-only code, and of anything that reads a file.

use crate::ids::ItemId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Where the page asks for the shop: the orders service, behind the site's
/// own web server (see deploy/nginx.conf).
pub const ADDRESS: &str = "/api/shop";

/// Disciples of the Hand and Land, in the order the game lists them: the
/// eight crafting jobs, then the three gathering jobs. shop-tools splits the
/// list after the eighth to label gear that every crafter, or every gatherer,
/// can wear, so keep that order.
pub const CRAFTERS: [(&str, &str); 11] = [
    ("CRP", "Carpenter"),
    ("BSM", "Blacksmith"),
    ("ARM", "Armorer"),
    ("GSM", "Goldsmith"),
    ("LTW", "Leatherworker"),
    ("WVR", "Weaver"),
    ("ALC", "Alchemist"),
    ("CUL", "Culinarian"),
    ("MIN", "Miner"),
    ("BTN", "Botanist"),
    ("FSH", "Fisher"),
];

/// Square Enix's notice for the game's material. The site's footer and the
/// emails' footers both print it, so it's written once, here.
pub const SQUARE_ENIX: &str = "FINAL FANTASY XIV \u{a9} SQUARE ENIX CO., LTD. All Rights Reserved.";

// ---------------------------------------------------------------------------
// Small value types
// ---------------------------------------------------------------------------

/// Whether the shop takes orders. It comes from the server's `.env`
/// (SHOP_STATUS), never from a file in the shop folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Open,
    Busy,
    Closed,
}

impl Status {
    /// Reads "open", "busy" or "closed", in any case. None for anything else.
    pub fn read(given: &str) -> Option<Status> {
        match given.trim().to_ascii_lowercase().as_str() {
            "open" => Some(Status::Open),
            "busy" => Some(Status::Busy),
            "closed" => Some(Status::Closed),
            _ => None,
        }
    }

    /// Whether the shop takes orders: it does while it's open or busy.
    pub fn takes_orders(self) -> bool {
        self != Status::Closed
    }
}

/// Which Lodestone the item links open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Region {
    #[default]
    Na,
    Eu,
    Fr,
    De,
    Jp,
}

impl Region {
    pub fn host(self) -> &'static str {
        match self {
            Region::Na => "na.finalfantasyxiv.com",
            Region::Eu => "eu.finalfantasyxiv.com",
            Region::Fr => "fr.finalfantasyxiv.com",
            Region::De => "de.finalfantasyxiv.com",
            Region::Jp => "jp.finalfantasyxiv.com",
        }
    }
}

/// The picture a category shows when an item has no icon.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Glyph {
    Sword,
    Shield,
    Armor,
    Ring,
    Tool,
    Potion,
    Food,
    House,
    Gem,
    #[default]
    Crate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum District {
    Mist,
    LavenderBeds,
    Goblet,
    Shirogane,
    Empyreum,
}

impl TryFrom<String> for District {
    type Error = String;

    fn try_from(raw: String) -> Result<Self, String> {
        let squashed: String = raw
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect();
        let key = squashed.strip_prefix("the").unwrap_or(&squashed);
        match key {
            "mist" => Ok(District::Mist),
            "lavenderbeds" => Ok(District::LavenderBeds),
            "goblet" => Ok(District::Goblet),
            "shirogane" => Ok(District::Shirogane),
            "empyreum" => Ok(District::Empyreum),
            _ => Err(format!(
                "\"{raw}\" isn't a housing district; use Mist, The Lavender Beds, The Goblet, Shirogane or Empyreum"
            )),
        }
    }
}

impl From<District> for String {
    fn from(district: District) -> String {
        district.name().to_string()
    }
}

impl District {
    pub fn name(self) -> &'static str {
        match self {
            District::Mist => "Mist",
            District::LavenderBeds => "The Lavender Beds",
            District::Goblet => "The Goblet",
            District::Shirogane => "Shirogane",
            District::Empyreum => "Empyreum",
        }
    }

    /// The Teleport destination whose aetheryte offers the ward list.
    pub fn aetheryte(self) -> &'static str {
        match self {
            District::Mist => "Limsa Lominsa Lower Decks",
            District::LavenderBeds => "New Gridania",
            District::Goblet => "Ul'dah - Steps of Nald",
            District::Shirogane => "Kugane",
            District::Empyreum => "Foundation",
        }
    }
}

/// An Eorzea Database item ID: the 11 characters after `/db/item/` in an
/// item's Lodestone address. shop-tools checks the IDs it finds with this
/// same rule before it writes one into an item file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct LodestoneId(String);

impl TryFrom<String> for LodestoneId {
    type Error = String;

    fn try_from(raw: String) -> Result<Self, String> {
        let text = raw.trim();
        // A whole address pasted from the Lodestone works too.
        let id = match text.find("/db/item/") {
            Some(at) => text[at + "/db/item/".len()..]
                .split(['/', '?', '#'])
                .next()
                .unwrap_or(""),
            None => text,
        };
        if id.len() == 11 && id.chars().all(|c| c.is_ascii_hexdigit()) {
            Ok(LodestoneId(id.to_ascii_lowercase()))
        } else {
            Err(format!(
                "\"{raw}\" isn't an Eorzea Database item ID; it looks like \"6246afd2ba5\", the 11 characters after /db/item/ in the item's Lodestone address"
            ))
        }
    }
}

impl From<LodestoneId> for String {
    fn from(id: LodestoneId) -> String {
        id.0
    }
}

impl LodestoneId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// How long until an item is ready for delivery, in minutes. The page is sent
/// the minutes; the files in the shop folder write it in words, like "2d"
/// (see [`Ready::from_str`](std::str::FromStr::from_str)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Ready {
    pub minutes: u32,
}

impl std::str::FromStr for Ready {
    type Err = String;

    /// Reads "now", "in stock", "45m", "6h", "2d", "1w", "1d 12h",
    /// "2 days", "1 day and 12 hours" or "1.5d".
    fn from_str(raw: &str) -> Result<Self, String> {
        let text = raw.trim().to_ascii_lowercase();
        let unreadable = || {
            format!(
                "can't read the ready time \"{raw}\"; write it like \"now\", \"6h\", \"2d\", \"1d 12h\" or \"1w\""
            )
        };
        if matches!(text.as_str(), "now" | "in stock" | "ready" | "0") {
            return Ok(Ready { minutes: 0 });
        }

        let mut rest = text.as_str();
        let mut total = 0.0_f64;
        let mut parts = 0;
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
            if rest.is_empty() {
                break;
            }
            if let Some(after) = rest.strip_prefix("and ") {
                rest = after;
                continue;
            }
            let number_len = rest
                .find(|c: char| !(c.is_ascii_digit() || c == '.'))
                .unwrap_or(rest.len());
            if number_len == 0 {
                return Err(unreadable());
            }
            let amount: f64 = rest[..number_len].parse().map_err(|_| unreadable())?;
            rest = rest[number_len..].trim_start();
            let unit_len = rest
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(rest.len());
            let minutes_per = match &rest[..unit_len] {
                "m" | "min" | "mins" | "minute" | "minutes" => 1.0,
                "h" | "hr" | "hrs" | "hour" | "hours" => 60.0,
                "d" | "day" | "days" => 1440.0,
                "w" | "wk" | "wks" | "week" | "weeks" => 10080.0,
                _ => return Err(unreadable()),
            };
            rest = &rest[unit_len..];
            total += amount * minutes_per;
            parts += 1;
        }
        if parts == 0 || !total.is_finite() || total > f64::from(u32::MAX) {
            return Err(unreadable());
        }
        Ok(Ready {
            minutes: total.round() as u32,
        })
    }
}

impl Ready {
    pub const NOW: Ready = Ready { minutes: 0 };

    /// "In stock", "45 minutes", "6 hours", "1 day 12 hours", "2 weeks".
    pub fn label(self) -> String {
        const DAY: u32 = 1440;
        const WEEK: u32 = 7 * DAY;
        let m = self.minutes;
        if m == 0 {
            return "In stock".into();
        }
        if m < 60 {
            return count(m, "minute");
        }
        if m < DAY {
            let (h, rest) = (m / 60, m % 60);
            return if rest == 0 {
                count(h, "hour")
            } else {
                format!("{} {}", count(h, "hour"), count(rest, "minute"))
            };
        }
        if m.is_multiple_of(WEEK) {
            return count(m / WEEK, "week");
        }
        let (d, h) = (m / DAY, (m % DAY) / 60);
        if h == 0 {
            count(d, "day")
        } else {
            format!("{} {}", count(d, "day"), count(h, "hour"))
        }
    }
}

fn count(n: u32, unit: &str) -> String {
    if n == 1 {
        format!("1 {unit}")
    } else {
        format!("{n} {unit}s")
    }
}

/// Reads a ready time written in words in one of the shop folder's files,
/// where it's optional. The page's JSON carries the minutes instead.
#[cfg(feature = "toml")]
pub(crate) fn ready_in_words<'de, D>(from: D) -> Result<Option<Ready>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let words: Option<String> = Option::deserialize(from)?;
    words
        .map(|words| words.parse().map_err(serde::de::Error::custom))
        .transpose()
}

// ---------------------------------------------------------------------------
// The shop
// ---------------------------------------------------------------------------

/// Everything the page shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shop {
    pub site: Site,
    pub shop: ShopInfo,
    pub location: Location,
    pub contact: Contact,
    #[serde(default)]
    pub social: Social,
    pub categories: Vec<Category>,
    /// The items on sale, in `stock.toml`'s order.
    pub items: Vec<Item>,
    /// The `${SHOP_…}` values the server's `.env` didn't set, by name. A
    /// sample shop shows their examples, and its notice says which; the live
    /// site leaves them out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unset: Vec<String>,
    /// Which catalogue this is: it changes whenever anything the page shows
    /// does. The page sends it back with each order, so the orders service
    /// can tell an order made from an older page.
    pub revision: String,
}

/// About the website itself, as opposed to the shop in the game.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Site {
    /// Where the site lives, e.g. `https://aetherandallure.com`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Who owns the copyright in the site's design. Shown in the footer.
    pub copyright: String,
    /// The year the copyright notice starts from.
    pub since: u16,
}

impl Site {
    /// The full address of `path` on the site, such as
    /// `https://aetherandallure.com/tales` for `/tales`. None when shop.toml
    /// gives the site no address. The pages' canonical addresses and the
    /// tales service's link previews are all built with it, so they can't
    /// disagree about the slash between the two.
    pub fn url(&self, path: &str) -> Option<String> {
        self.address
            .as_deref()
            .map(|address| format!("{}{path}", address.trim_end_matches('/')))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShopInfo {
    /// The shop's name, shown large at the top of the page.
    pub name: String,
    /// Shown in «angle quotes» above the name, like an NPC title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The character who owns the shop, e.g. "Sigrid Halvorsen".
    pub owner: String,
    /// How the owner is described, e.g. "Owned and designed by".
    pub owner_role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tagline: Option<String>,
    pub status: Status,
    /// A line beside the status, in the owner's own words (SHOP_STATUS_NOTE).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_note: Option<String>,
    /// Job abbreviation → level, e.g. `GSM = 100`.
    #[serde(default)]
    pub crafters: BTreeMap<String, u16>,
    /// The steps shown under "How ordering works".
    #[serde(default)]
    pub how_to_order: Vec<String>,
    pub lodestone: Region,
    /// Show item icons (loaded from XIVAPI).
    pub icons: bool,
    /// Load Square Enix's Eorzea Database hover tooltips.
    pub tooltips: bool,
    /// Shows a "sample shop" notice.
    pub demo: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Location {
    pub data_center: String,
    pub world: String,
    pub district: District,
    pub ward: u8,
    pub plot: u8,
    /// "Small", "Medium" or "Large".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Location {
    pub fn subdivision(&self) -> bool {
        self.plot > 30
    }

    /// "Ward 12, Plot 34 (Subdivision)"
    pub fn ward_and_plot(&self) -> String {
        let sub = if self.subdivision() {
            " (Subdivision)"
        } else {
            ""
        };
        format!("Ward {}, Plot {}{sub}", self.ward, self.plot)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    /// For example how quickly you usually reply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Show a ready-made `/tell Name@World` command under Request a craft.
    pub tell: bool,
    /// The order panel's Send by email button.
    pub send_by_email: bool,
    pub friend_request: bool,
    /// Visitors can leave a note in the estate's message book.
    pub message_book: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linkshell: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discord: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discord_server: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub label: String,
    pub url: String,
}

/// The owner's profiles elsewhere, shown as icons in every page's footer.
/// They come from `.env`, so nothing checks them before the page does: the
/// footer leaves out any that isn't a web address.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Social {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discord: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lodestone: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Category {
    /// Short id used by items and in links such as `#housing`.
    pub key: String,
    pub label: String,
    pub glyph: Glyph,
}

/// One item on sale. Every price is for one item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// The game's item ID: how orders name the item.
    pub id: ItemId,
    /// The in-game name.
    pub name: String,
    pub category: String,
    /// The price when the shop uses its own materials. None shows "Ask".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard: Option<u64>,
    /// The price when the buyer brings the materials.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_mats: Option<u64>,
    /// The price with the buyer's materials is "Ask".
    #[serde(default, skip_serializing_if = "is_false")]
    pub own_mats_ask: bool,
    /// How long until it's ready for delivery.
    pub ready: Ready,
    /// Offered in high quality.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hq: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lodestone: Option<LodestoneId>,
    /// The game's icon number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ilvl: Option<u16>,
    /// Level needed to equip it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u16>,
    /// Who can use it, e.g. "RDM" or "PLD WAR DRK GNB".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jobs: Option<String>,
    /// The game's stack size for it: above 1 means it stacks, and the order
    /// panel takes a typed number for it.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub stack: u32,
    /// How many one craft makes. It's ordered that many at a time.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub yields: u32,
}

fn one() -> u32 {
    1
}

fn is_one(n: &u32) -> bool {
    *n == 1
}

fn is_false(yes: &bool) -> bool {
    !yes
}

impl Shop {
    pub fn category(&self, key: &str) -> Option<&Category> {
        self.categories.iter().find(|c| c.key == key)
    }

    /// When the item will be ready. Its own time, or the shop's default, was
    /// settled when the catalogue was put together.
    pub fn ready_of(&self, item: &Item) -> Ready {
        item.ready
    }

    /// Where the item with this ID is in `items`. The page and the orders
    /// service both look an order's lines up with it.
    pub fn item_index(&self, id: ItemId) -> Option<usize> {
        self.items.iter().position(|item| item.id == id)
    }

    /// The same by name, for an order saved or sent by a page from before
    /// orders carried IDs. A name that matches no item, or more than one, is
    /// None: it's dropped rather than guessed.
    pub fn item_index_by_name(&self, name: &str) -> Option<usize> {
        let mut named = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.name == name)
            .map(|(index, _)| index);
        let first = named.next()?;
        named.next().is_none().then_some(first)
    }

    /// The item's Eorzea Database page, or a database search for its name.
    pub fn edb_url(&self, item: &Item) -> String {
        let host = self.shop.lodestone.host();
        match &item.lodestone {
            Some(id) => format!(
                "https://{host}/lodestone/playguide/db/item/{}/",
                id.as_str()
            ),
            None => format!(
                "https://{host}/lodestone/playguide/db/item/?q={}",
                url_encode(&item.name)
            ),
        }
    }

    /// "© 2026 Jason Telford", or "© 2026–2028 Jason Telford" in later years.
    pub fn copyright_notice(&self, this_year: u16) -> String {
        let since = self.site.since;
        let years = if this_year > since {
            format!("{since}\u{2013}{this_year}")
        } else {
            since.to_string()
        };
        format!("\u{a9} {years} {}", self.site.copyright.trim())
    }

    /// The notice for the site's design, as the site's footer and the emails'
    /// footers print it: "Website design © 2026 Jason Telford. All rights
    /// reserved." It's written once, here, because the wording is fixed.
    pub fn design_notice(&self, this_year: u16) -> String {
        format!(
            "Website design {}. All rights reserved.",
            self.copyright_notice(this_year)
        )
    }

    /// The command a visitor types in game, e.g. `/tell Lyra Valewood@Lich`.
    pub fn tell_command(&self) -> String {
        format!("/tell {}@{}", self.shop.owner, self.location.world)
    }

    /// "Lich, The Lavender Beds, Ward 12, Plot 34 (Subdivision)"
    pub fn address(&self) -> String {
        format!(
            "{}, {}, {}",
            self.location.world,
            self.location.district.name(),
            self.location.ward_and_plot()
        )
    }
}

/// 1234567 → "1,234,567", the way the game shows gil.
pub fn gil(amount: u64) -> String {
    grouped(amount, ',')
}

/// 89437 → "89,437" with `,`, or "89_437" with `_`: the digits in threes from
/// the right. `gil` uses `,`, as the game does; shop-tools writes prices into
/// the item files with `_`, which TOML reads as the same number.
pub fn grouped(amount: u64, separator: char) -> String {
    let digits = amount.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(separator);
        }
        out.push(c);
    }
    out
}

fn url_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// A small shop, as the orders service would send it.
    fn shop() -> Shop {
        Shop {
            site: Site {
                address: Some("https://shop.example/".into()),
                copyright: " Mira Ashwood ".into(),
                since: 2026,
            },
            shop: ShopInfo {
                name: "Sample Shop".into(),
                title: None,
                owner: "Mira Ashwood".into(),
                owner_role: "Run by".into(),
                tagline: None,
                status: Status::Open,
                status_note: None,
                crafters: BTreeMap::new(),
                how_to_order: Vec::new(),
                lodestone: Region::Eu,
                icons: true,
                tooltips: true,
                demo: true,
            },
            location: Location {
                data_center: "Chaos".into(),
                world: "Cerberus".into(),
                district: District::LavenderBeds,
                ward: 12,
                plot: 34,
                size: None,
                note: None,
            },
            contact: Contact::default(),
            social: Social::default(),
            categories: vec![Category {
                key: "arms".into(),
                label: "Arms".into(),
                glyph: Glyph::Sword,
            }],
            items: vec![
                item(900_001, "Sample Rapier"),
                item(900_004, "Sample Hatchet"),
            ],
            unset: Vec::new(),
            revision: "0123456789abcdef".into(),
        }
    }

    fn item(id: u32, name: &str) -> Item {
        Item {
            id: ItemId::new(id).unwrap(),
            name: name.into(),
            category: "arms".into(),
            standard: Some(380_000),
            own_mats: Some(90_000),
            own_mats_ask: false,
            ready: Ready { minutes: 2880 },
            hq: true,
            note: None,
            lodestone: Some(LodestoneId::try_from("6246afd2ba5".to_string()).unwrap()),
            icon: Some(36_880),
            ilvl: Some(770),
            level: Some(100),
            jobs: Some("RDM".into()),
            stack: 1,
            yields: 1,
        }
    }

    #[test]
    fn ready_times() {
        let mins = |s: &str| s.parse::<Ready>().unwrap().minutes;
        assert_eq!(mins("now"), 0);
        assert_eq!(mins("In stock"), 0);
        assert_eq!(mins("45m"), 45);
        assert_eq!(mins("6h"), 360);
        assert_eq!(mins("2d"), 2880);
        assert_eq!(mins("1d 12h"), 2160);
        assert_eq!(mins("1 day and 12 hours"), 2160);
        assert_eq!(mins("1.5d"), 2160);
        assert_eq!(mins("2 weeks"), 20160);
        assert!("soon".parse::<Ready>().is_err());
        assert!("2".parse::<Ready>().is_err());
        assert!("".parse::<Ready>().is_err());
    }

    #[test]
    fn ready_labels() {
        let label = |s: &str| s.parse::<Ready>().unwrap().label();
        assert_eq!(label("now"), "In stock");
        assert_eq!(label("30m"), "30 minutes");
        assert_eq!(label("1h"), "1 hour");
        assert_eq!(label("90m"), "1 hour 30 minutes");
        assert_eq!(label("12h"), "12 hours");
        assert_eq!(label("1d"), "1 day");
        assert_eq!(label("36h"), "1 day 12 hours");
        assert_eq!(label("7d"), "1 week");
        assert_eq!(label("3d"), "3 days");
    }

    #[test]
    fn gil_has_thousands_separators() {
        assert_eq!(gil(0), "0");
        assert_eq!(gil(999), "999");
        assert_eq!(gil(1000), "1,000");
        assert_eq!(gil(380000), "380,000");
        assert_eq!(gil(1234567), "1,234,567");
    }

    #[test]
    fn digits_group_in_threes_with_either_separator() {
        assert_eq!(grouped(89_437, ','), "89,437");
        assert_eq!(grouped(995, '_'), "995");
        assert_eq!(grouped(4_500, '_'), "4_500");
        assert_eq!(grouped(1_234_567, '_'), "1_234_567");
    }

    #[test]
    fn lodestone_ids_and_addresses() {
        let id = |s: &str| LodestoneId::try_from(s.to_string()).map(|l| l.0);
        assert_eq!(id("6246afd2ba5").unwrap(), "6246afd2ba5");
        assert_eq!(
            id("https://na.finalfantasyxiv.com/lodestone/playguide/db/item/6246AFD2BA5/").unwrap(),
            "6246afd2ba5"
        );
        assert!(id("6246afd2ba").is_err());
        assert!(id("not-an-id!!").is_err());
    }

    #[test]
    fn districts_are_forgiving() {
        let d = |s: &str| District::try_from(s.to_string());
        assert_eq!(d("The Lavender Beds").unwrap(), District::LavenderBeds);
        assert_eq!(d("lavender beds").unwrap(), District::LavenderBeds);
        assert_eq!(d("Goblet").unwrap(), District::Goblet);
        assert!(d("Gridania").is_err());
    }

    #[test]
    fn the_status_reads_in_any_case() {
        assert_eq!(Status::read(" Closed "), Some(Status::Closed));
        assert_eq!(Status::read("BUSY"), Some(Status::Busy));
        assert_eq!(Status::read("opne"), None);
        assert!(Status::Open.takes_orders() && Status::Busy.takes_orders());
        assert!(!Status::Closed.takes_orders());
    }

    #[test]
    fn copyright_notice_years() {
        let shop = shop();
        assert_eq!(shop.copyright_notice(2026), "\u{a9} 2026 Mira Ashwood");
        assert_eq!(
            shop.copyright_notice(2028),
            "\u{a9} 2026\u{2013}2028 Mira Ashwood"
        );
    }

    #[test]
    fn the_legal_notices_keep_their_wording() {
        // The project's rules fix these words exactly, for the site's footer
        // and for every email's.
        assert_eq!(
            shop().design_notice(2026),
            "Website design \u{a9} 2026 Mira Ashwood. All rights reserved."
        );
        assert_eq!(
            SQUARE_ENIX,
            "FINAL FANTASY XIV \u{a9} SQUARE ENIX CO., LTD. All Rights Reserved."
        );
    }

    #[test]
    fn addresses_on_the_site_join_with_one_slash() {
        let mut site = shop().site;
        assert_eq!(
            site.url("/tales").as_deref(),
            Some("https://shop.example/tales")
        );
        site.address = Some("https://shop.example".into());
        assert_eq!(
            site.url("/tales/day-one").as_deref(),
            Some("https://shop.example/tales/day-one")
        );
        site.address = None;
        assert_eq!(site.url("/tales"), None);
    }

    #[test]
    fn links_to_the_database() {
        let shop = shop();
        let mut item = shop.items[0].clone();
        assert_eq!(
            shop.edb_url(&item),
            "https://eu.finalfantasyxiv.com/lodestone/playguide/db/item/6246afd2ba5/"
        );
        item.lodestone = None;
        item.name = "Courtly Lover's Rapier".into();
        assert!(
            shop.edb_url(&item)
                .ends_with("/db/item/?q=Courtly%20Lover%27s%20Rapier")
        );
        assert_eq!(shop.tell_command(), "/tell Mira Ashwood@Cerberus");
        assert_eq!(
            shop.address(),
            "Cerberus, The Lavender Beds, Ward 12, Plot 34 (Subdivision)"
        );
    }

    #[test]
    fn items_are_found_by_id_and_once_by_name() {
        let mut shop = shop();
        let hatchet = ItemId::new(900_004).unwrap();
        assert_eq!(shop.item_index(hatchet), Some(1));
        assert_eq!(shop.item_index(ItemId::new(5).unwrap()), None);
        assert_eq!(shop.item_index_by_name("Sample Rapier"), Some(0));
        assert_eq!(shop.item_index_by_name("Excalibur"), None);
        // Two items with one name: neither is guessed.
        shop.items[1].name = "Sample Rapier".into();
        assert_eq!(shop.item_index_by_name("Sample Rapier"), None);
    }

    #[test]
    fn the_shop_keeps_its_field_names() {
        // A page opened before a release reads the new orders service's
        // answer, so a renamed field has to fail here first.
        let shop = shop();
        let json = serde_json::to_string(&shop).unwrap();
        assert!(
            json.starts_with(r#"{"site":{"address":"https://shop.example/","copyright":" Mira Ashwood ","since":2026},"shop":{"name":"Sample Shop","owner":"Mira Ashwood","owner_role":"Run by","status":"open","#),
            "{json}"
        );
        assert!(
            json.contains(r#""location":{"data_center":"Chaos","world":"Cerberus","district":"The Lavender Beds","ward":12,"plot":34}"#),
            "{json}"
        );
        assert!(
            json.contains(r#""items":[{"id":900001,"name":"Sample Rapier","category":"arms","standard":380000,"own_mats":90000,"ready":2880,"hq":true,"lodestone":"6246afd2ba5","icon":36880,"ilvl":770,"level":100,"jobs":"RDM"},"#),
            "{json}"
        );
        assert!(
            json.ends_with(r#""revision":"0123456789abcdef"}"#),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<Shop>(&json).unwrap(), shop);
    }
}
