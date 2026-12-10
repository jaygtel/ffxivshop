//! `stock.toml`: the master list of what's on sale. This module reads and
//! checks that file.
//!
//! It's the one file in the shop folder that is edited by hand. It names the
//! categories, and for each item its ID, its category and the details only
//! the owner can decide: when it will be ready, a note, whether it's on sale,
//! and its prices when they're set by hand. Everything the game or the market
//! knows about an item is in that item's own file, which shop-tools writes
//! (see `item`).
//!
//! The orders service reads it for the page and for pricing orders, and
//! shop-tools reads it to know which item files to build and price; neither
//! ever writes it. It needs shop-core's `toml` feature. It's checked as text:
//! nothing here opens a file.

use crate::api::{self, Glyph, Ready};
use crate::ids::{CategoryKey, ItemId};
use serde::Deserialize;

/// The layout of stock.toml this code reads, written at the top of the file
/// as `version = 1`.
pub const VERSION: u32 = 1;

fn yes() -> bool {
    true
}

/// The whole file: everything is under `[stock]`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    stock: Stock,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stock {
    pub version: u32,
    /// The shop's categories, in the order their tabs show.
    #[serde(default)]
    pub categories: Vec<Category>,
    /// What's on sale, in the order the page lists it.
    #[serde(default)]
    pub items: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Category {
    /// Short id used by items, in links such as `#housing`, and as the name
    /// of the category's folder of item files.
    pub key: CategoryKey,
    pub label: String,
    /// The picture shown when an item has no icon.
    #[serde(default)]
    pub glyph: Glyph,
}

/// One item on sale: its ID, and the details only the owner sets.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// The game's item ID. shop-tools builds the item's file from it.
    pub id: ItemId,
    pub category: CategoryKey,
    /// How long until it's ready for delivery: "now", "6h", "2d", "1w"...
    /// Without one, the item takes `default_ready` from shop.toml.
    #[serde(default, deserialize_with = "api::ready_in_words")]
    pub ready: Option<Ready>,
    #[serde(default)]
    pub note: Option<String>,
    /// false hides the item and keeps its file.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// false makes the item hand-set: `standard` and `own_mats` here are its
    /// prices, and shop-tools never prices it from the market.
    #[serde(default = "yes")]
    pub auto_price: bool,
    /// A hand-set item's price with the shop's own materials. Left out, the
    /// item shows "Ask".
    #[serde(default)]
    pub standard: Option<u64>,
    /// A hand-set item's price when the buyer brings the materials: a number,
    /// or "ask".
    #[serde(default)]
    pub own_mats: Option<HandSet>,
}

/// A price written by hand: gil, or the word "ask".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Written")]
pub enum HandSet {
    Gil(u64),
    Ask,
}

/// What can stand after `own_mats =` in stock.toml.
#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
    Gil(u64),
    Word(String),
}

impl TryFrom<Written> for HandSet {
    type Error = String;

    fn try_from(written: Written) -> Result<Self, String> {
        match written {
            Written::Gil(gil) => Ok(HandSet::Gil(gil)),
            Written::Word(word) if word.trim().eq_ignore_ascii_case("ask") => Ok(HandSet::Ask),
            Written::Word(word) => Err(format!(
                "\"{word}\" isn't a price; write a number of gil, or \"ask\""
            )),
        }
    }
}

impl Category {
    /// Used when stock.toml doesn't define any `[[stock.categories]]`.
    /// shop-tools maps the game's own item categories onto these keys when it
    /// suggests a category for a new item.
    pub fn defaults() -> Vec<Category> {
        [
            ("arms", "Arms", Glyph::Sword),
            ("armor", "Armor", Glyph::Armor),
            ("accessories", "Accessories", Glyph::Ring),
            ("tools", "Tools", Glyph::Tool),
            ("consumables", "Medicine & meals", Glyph::Potion),
            ("housing", "Housing", Glyph::House),
            ("materials", "Materials", Glyph::Gem),
            ("other", "Other", Glyph::Crate),
        ]
        .into_iter()
        .map(|(key, label, glyph)| Category {
            key: CategoryKey::try_from(key.to_string()).expect("the default keys are tidy"),
            label: label.into(),
            glyph,
        })
        .collect()
    }
}

impl Entry {
    /// The entry's prices are written here by hand, not worked out from the
    /// market.
    pub fn hand_set(&self) -> bool {
        !self.auto_price
    }

    /// Whether shop-tools prices this entry from the market: it's on sale and
    /// not hand-set.
    pub fn market_priced(&self) -> bool {
        self.enabled && self.auto_price
    }
}

impl Stock {
    /// Reads stock.toml. The error explains every problem found, one per
    /// line.
    pub fn from_toml(text: &str) -> Result<Stock, String> {
        let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut stock = file.stock;
        if stock.categories.is_empty() {
            stock.categories = Category::defaults();
        }
        let problems = stock.problems();
        if problems.is_empty() {
            Ok(stock)
        } else {
            Err(problems.join("\n"))
        }
    }

    pub fn category(&self, key: &CategoryKey) -> Option<&Category> {
        self.categories.iter().find(|c| &c.key == key)
    }

    pub fn entry(&self, id: ItemId) -> Option<&Entry> {
        self.items.iter().find(|entry| entry.id == id)
    }

    fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.version != VERSION {
            out.push(format!(
                "[stock] version is {}, but this reads version {VERSION}",
                self.version
            ));
        }

        let mut keys: Vec<&CategoryKey> = Vec::new();
        for category in &self.categories {
            if keys.contains(&&category.key) {
                out.push(format!(
                    "[[stock.categories]] key \"{}\" is used twice",
                    category.key
                ));
            }
            keys.push(&category.key);
        }

        let mut ids: Vec<ItemId> = Vec::new();
        for entry in &self.items {
            let at = format!("[[stock.items]] id {}", entry.id);
            // The ID is the one key for an item, so no item is listed twice.
            if ids.contains(&entry.id) {
                out.push(format!("{at} is listed twice"));
            }
            ids.push(entry.id);
            if !keys.contains(&&entry.category) {
                out.push(format!(
                    "{at}: category \"{}\" isn't one of the [[stock.categories]] keys ({})",
                    entry.category,
                    keys.iter()
                        .map(|key| key.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            if entry.auto_price {
                if entry.standard.is_some() || entry.own_mats.is_some() {
                    out.push(format!(
                        "{at}: standard and own_mats are hand-set prices, so they need auto_price = false beside them"
                    ));
                }
                continue;
            }
            // A price of 0 would look free. Left out, the item shows "Ask".
            if entry.standard == Some(0) {
                out.push(format!("{at}: standard is 0; leave it out to show \"Ask\""));
            }
            match (entry.own_mats, entry.standard) {
                (Some(HandSet::Gil(0)), _) => out.push(format!(
                    "{at}: own_mats is 0; write \"ask\", or leave it out"
                )),
                (Some(HandSet::Gil(_)), None) => out.push(format!(
                    "{at}: own_mats needs a standard price beside it; write own_mats = \"ask\", or add standard"
                )),
                (Some(HandSet::Gil(own)), Some(standard)) if own > standard => out.push(format!(
                    "{at}: own_mats ({own}) is more than standard ({standard}); bringing the materials should never cost more"
                )),
                _ => {}
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../tests/sample-shop/stock.toml");

    fn id(n: u32) -> ItemId {
        ItemId::new(n).unwrap()
    }

    #[test]
    fn the_sample_stock_reads_cleanly() {
        let stock = Stock::from_toml(SAMPLE).expect("the sample stock.toml should be valid");
        assert_eq!(stock.version, VERSION);
        assert_eq!(stock.categories.len(), 6);
        assert_eq!(stock.categories[4].label, "Medicine & meals");

        let rapier = stock.entry(id(900_001)).unwrap();
        assert_eq!(rapier.category.as_str(), "arms");
        assert_eq!(rapier.ready, Some(Ready { minutes: 2880 }));
        assert!(rapier.enabled && rapier.auto_price && !rapier.hand_set());

        // Hand-set, with no standard written: it shows Ask.
        let stage = stock.entry(id(900_007)).unwrap();
        assert!(stage.hand_set());
        assert_eq!((stage.standard, stage.own_mats), (None, None));
        assert!(stage.note.is_some());

        let lantern = stock.entry(id(900_008)).unwrap();
        assert_eq!(lantern.standard, Some(50_000));
        assert_eq!(lantern.own_mats, Some(HandSet::Ask));

        assert!(!stock.entry(id(900_009)).unwrap().enabled);
    }

    #[test]
    fn without_categories_it_uses_the_default_ones() {
        let stock = Stock::from_toml(
            "[stock]\nversion = 1\n\n[[stock.items]]\nid = 5\ncategory = \"materials\"\n",
        )
        .unwrap();
        assert_eq!(stock.categories.len(), 8);
        assert!(stock.items[0].enabled);
        assert_eq!(stock.items[0].ready, None);
    }

    #[test]
    fn mistakes_are_reported() {
        let broken = SAMPLE.replacen("category = \"arms\"", "category = \"weapons\"", 1);
        let err = Stock::from_toml(&broken).unwrap_err();
        assert!(err.contains("\"weapons\""), "{err}");
        assert!(err.contains("id 900001"), "{err}");

        let typo = SAMPLE.replacen("\nenabled = ", "\nenabeld = ", 1);
        assert!(Stock::from_toml(&typo).unwrap_err().contains("enabeld"));

        let twice = SAMPLE.replacen("id = 900002 ", "id = 900001 ", 1);
        let err = Stock::from_toml(&twice).unwrap_err();
        assert!(err.contains("id 900001 is listed twice"), "{err}");

        let newer = SAMPLE.replacen("version = 1", "version = 2", 1);
        assert!(Stock::from_toml(&newer).unwrap_err().contains("version"));

        // The game never uses 0 for an item.
        let zero = SAMPLE.replacen("id = 900002 ", "id = 0 ", 1);
        assert!(Stock::from_toml(&zero).is_err());

        let key = SAMPLE.replacen("key = \"housing\"", "key = \"Housing\"", 1);
        let err = Stock::from_toml(&key).unwrap_err();
        assert!(err.contains("lowercase letters"), "{err}");

        let ready = SAMPLE.replacen("ready = \"2d\"", "ready = \"soon\"", 1);
        let err = Stock::from_toml(&ready).unwrap_err();
        assert!(err.contains("ready time"), "{err}");
    }

    #[test]
    fn hand_set_prices_are_checked() {
        let lantern = "standard = 50_000\nown_mats = \"ask\"\n";
        assert_eq!(SAMPLE.matches(lantern).count(), 1);
        let with = |prices: &str| Stock::from_toml(&SAMPLE.replacen(lantern, prices, 1));

        assert!(with("standard = 50_000\nown_mats = 20_000\n").is_ok());
        assert!(with("").is_ok());
        assert!(with("own_mats = \"Ask\"\n").is_ok());

        let err = with("standard = 0\n").unwrap_err();
        assert!(err.contains("standard is 0"), "{err}");
        let err = with("standard = 50_000\nown_mats = 0\n").unwrap_err();
        assert!(err.contains("own_mats is 0"), "{err}");
        let err = with("standard = 50_000\nown_mats = 60_000\n").unwrap_err();
        assert!(err.contains("more than standard"), "{err}");
        let err = with("own_mats = 20_000\n").unwrap_err();
        assert!(err.contains("needs a standard price"), "{err}");
        let err = with("standard = 50_000\nown_mats = \"cheap\"\n").unwrap_err();
        assert!(err.contains("isn't a price"), "{err}");

        // Prices beside an item the market prices would never be used.
        let priced = SAMPLE.replacen("ready = \"2d\"\n", "ready = \"2d\"\nstandard = 5\n", 1);
        let err = Stock::from_toml(&priced).unwrap_err();
        assert!(err.contains("auto_price = false"), "{err}");
    }
}
