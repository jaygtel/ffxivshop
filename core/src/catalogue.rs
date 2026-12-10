//! The catalogue: the whole shop folder put together and checked.
//!
//! It takes shop.toml (see `config`), stock.toml (see `stock`) and the item
//! files (see `item`), matches each enabled entry in stock.toml to its file
//! by the ID inside, and gives the items on sale with their prices. From it
//! comes what the page is sent (see `api`).
//!
//! The orders service builds one when it starts and again whenever the
//! folder changes, and `shop-tools check` builds one the same way, so the
//! two report exactly the same problems. One broken item file never stops
//! the rest: that item is reported, and everything else is still on sale.
//!
//! It needs shop-core's `toml` feature. Nothing here opens a file: the
//! caller reads the folder and passes in each file's text.

use crate::api::{self, Ready};
use crate::config::Config;
use crate::ids::{CategoryKey, ItemId};
use crate::item::{Details, ItemFile, Market};
use crate::stock::{Entry, HandSet, Stock};
use std::fmt;

/// The largest stock.toml, item file and number of items on sale the
/// catalogue takes, so one bad file can't use up a service's memory. A real
/// item file is under 1 KiB. Whoever reads the folder checks a file's size
/// against these before reading it.
pub const STOCK_LIMIT: usize = 1024 * 1024;
pub const ITEM_FILE_LIMIT: usize = 64 * 1024;
pub const MOST_ENABLED: usize = 2000;

/// The shop folder's files, as text.
pub struct Files<'a> {
    pub stock_toml: &'a str,
    /// Each item file's path in the folder (with `/` between its parts) and
    /// its text. A file over ITEM_FILE_LIMIT can be passed with an empty
    /// text and is reported by its `too_big` entry instead.
    pub items: &'a [(String, String)],
    /// The paths of item files that were too big to read.
    pub too_big: &'a [String],
}

#[derive(Debug, Clone)]
pub struct Catalogue {
    pub config: Config,
    /// stock.toml as it was read, with every entry, on sale or not.
    pub stock: Stock,
    /// The items on sale, in stock.toml's order.
    pub items: Vec<Listed>,
    /// What's wrong with single items. None of it stops the rest.
    pub problems: Vec<Problem>,
    /// Enabled entries with no file yet: shop-tools hasn't built it. They
    /// aren't on sale until it has.
    pub missing: Vec<ItemId>,
    /// Item files that no entry in stock.toml uses, by path. Nothing deletes
    /// them; `shop-tools check` lists them.
    pub unused: Vec<String>,
    /// A hash of the files' contents. It changes whenever the catalogue does,
    /// so browsers use it to ask whether theirs is still current, and an
    /// order carries it to say which catalogue its page showed.
    pub revision: String,
}

/// One item on sale: its stock.toml entry and its file, put together.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub id: ItemId,
    pub category: CategoryKey,
    pub ready: Ready,
    pub note: Option<String>,
    /// Priced from the market, not by hand.
    pub auto_price: bool,
    pub details: Details,
    /// The price with the shop's own materials. None shows "Ask".
    pub standard: Option<u64>,
    /// The price when the buyer brings the materials.
    pub own_mats: Option<u64>,
    /// The price with the buyer's materials is "Ask".
    pub own_mats_ask: bool,
    /// The floor under a market price. Never sent to the page.
    pub min_price: Option<u64>,
    pub market: Option<Market>,
    /// The file's path in the folder, as it was read.
    pub path: String,
    /// The item's file is broken, so this is the last good version of it,
    /// shown with "Ask" until the file is fixed.
    pub broken: bool,
}

/// Something wrong with one item.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    /// The file it's in, if it's about a file.
    pub path: Option<String>,
    pub id: Option<ItemId>,
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.path, self.id) {
            (Some(path), _) => write!(f, "{path}: {}", self.message),
            (None, Some(id)) => write!(f, "item {id}: {}", self.message),
            (None, None) => f.write_str(&self.message),
        }
    }
}

impl Catalogue {
    /// Puts the folder together. `config` is shop.toml, already opened.
    /// `last_good` is the catalogue in use until now, if there is one: an
    /// item whose file has broken since keeps the version it had there,
    /// shown with "Ask".
    ///
    /// The error is for stock.toml itself: when it can't be read or checked,
    /// there's no catalogue, and the caller keeps the one it has.
    pub fn assemble(
        config: Config,
        files: &Files,
        last_good: Option<&Catalogue>,
    ) -> Result<Catalogue, String> {
        if files.stock_toml.len() > STOCK_LIMIT {
            return Err(format!(
                "stock.toml is over {} KiB, which is more than a shop's list should ever need",
                STOCK_LIMIT / 1024
            ));
        }
        let stock = Stock::from_toml(files.stock_toml)?;
        let enabled: Vec<&Entry> = stock.items.iter().filter(|entry| entry.enabled).collect();
        if enabled.len() > MOST_ENABLED {
            return Err(format!(
                "stock.toml has {} items on sale; the most is {MOST_ENABLED}",
                enabled.len()
            ));
        }
        let unready: Vec<String> = enabled
            .iter()
            .filter(|entry| entry.ready.is_none() && config.shop.default_ready.is_none())
            .map(|entry| entry.id.to_string())
            .collect();
        if !unready.is_empty() {
            return Err(format!(
                "stock.toml: say when these will be ready, e.g. ready = \"2d\" (or set default_ready under [shop] in shop.toml): {}",
                unready.join(", ")
            ));
        }

        let mut problems: Vec<Problem> = files
            .too_big
            .iter()
            .map(|path| Problem {
                path: Some(path.clone()),
                id: None,
                message: format!(
                    "the file is over {} KiB, so it wasn't read",
                    ITEM_FILE_LIMIT / 1024
                ),
            })
            .collect();
        // Each file that reads, by the ID inside it. A file that doesn't read
        // has no ID to go by, so it's remembered by its path.
        let mut read: Vec<(&str, ItemFile)> = Vec::new();
        let mut unreadable: Vec<&str> = files.too_big.iter().map(String::as_str).collect();
        for (path, text) in files.items {
            if text.len() > ITEM_FILE_LIMIT {
                problems.push(Problem {
                    path: Some(path.clone()),
                    id: None,
                    message: format!(
                        "the file is over {} KiB, so it wasn't read",
                        ITEM_FILE_LIMIT / 1024
                    ),
                });
                unreadable.push(path);
                continue;
            }
            match ItemFile::from_toml(text) {
                Ok(file) => read.push((path, file)),
                Err(message) => {
                    problems.push(Problem {
                        path: Some(path.clone()),
                        id: None,
                        message,
                    });
                    unreadable.push(path);
                }
            }
        }

        let mut items: Vec<Listed> = Vec::new();
        let mut missing = Vec::new();
        for entry in &enabled {
            let ready = entry
                .ready
                .or(config.shop.default_ready)
                .unwrap_or(Ready::NOW);
            let theirs: Vec<&(&str, ItemFile)> = read
                .iter()
                .filter(|(_, file)| file.item.id == entry.id)
                .collect();
            let before = last_good.and_then(|catalogue| catalogue.item(entry.id));
            // What's wrong with the item's file, if anything, and where.
            let broken: Option<(Option<&str>, String)> = match theirs.as_slice() {
                [] => {
                    // No file reads as this item's. If the file it had last
                    // time is one that no longer reads, that's why.
                    match before.filter(|before| unreadable.contains(&before.path.as_str())) {
                        Some(_) => Some((None, String::new())),
                        None => {
                            missing.push(entry.id);
                            continue;
                        }
                    }
                }
                [(path, file)] => {
                    let wrong = file.problems_for(entry);
                    if wrong.is_empty() {
                        items.push(listed(entry, ready, path, file));
                        continue;
                    }
                    Some((Some(*path), wrong.join("; ")))
                }
                several => Some((
                    Some(several[0].0),
                    format!(
                        "item {} is in more than one file ({}); it should have one",
                        entry.id,
                        several
                            .iter()
                            .map(|(path, _)| *path)
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                )),
            };
            if let Some((path, message)) = broken {
                if !message.is_empty() {
                    problems.push(Problem {
                        path: path.map(str::to_string),
                        id: Some(entry.id),
                        message,
                    });
                }
                // The last good version stays on show, with "Ask" in place of
                // its prices. An item that has never loaded stays out.
                if let Some(before) = before {
                    items.push(Listed {
                        category: entry.category.clone(),
                        ready,
                        note: entry.note.clone(),
                        standard: None,
                        own_mats: None,
                        own_mats_ask: false,
                        broken: true,
                        ..before.clone()
                    });
                }
            }
        }

        // Old pages, saved orders and receipts name items, so two items on
        // sale can't share a name. The first keeps it.
        let mut named: Vec<String> = Vec::new();
        items.retain(|item| {
            let name = item.details.name.clone();
            if named.contains(&name) {
                problems.push(Problem {
                    path: Some(item.path.clone()),
                    id: Some(item.id),
                    message: format!(
                        "another item on sale is already called \"{name}\", so this one is left out"
                    ),
                });
                false
            } else {
                named.push(name);
                true
            }
        });

        let unused = read
            .iter()
            .filter(|(_, file)| stock.entry(file.item.id).is_none())
            .map(|(path, _)| path.to_string())
            .collect();

        let revision = revision(&config, files, &stock);
        Ok(Catalogue {
            config,
            stock,
            items,
            problems,
            missing,
            unused,
            revision,
        })
    }

    /// The item on sale with this ID.
    pub fn item(&self, id: ItemId) -> Option<&Listed> {
        self.items.iter().find(|item| item.id == id)
    }

    /// Things worth knowing that don't stop the shop from working.
    pub fn warnings(&self) -> Vec<String> {
        let mut out = self.config.warnings();
        let unlinked: Vec<&str> = self
            .items
            .iter()
            .filter(|item| item.details.lodestone.is_none())
            .map(|item| item.details.name.as_str())
            .collect();
        if !unlinked.is_empty() {
            out.push(format!(
                "{} item(s) have no Eorzea Database ID, so they link to a database search instead: {}.",
                unlinked.len(),
                unlinked.join(", ")
            ));
        }
        out
    }

    /// What the page is sent: everything it shows, and nothing else. The
    /// floors, the market details and the file paths stay here.
    pub fn to_api(&self) -> api::Shop {
        api::Shop {
            site: self.config.public_site(),
            shop: self.config.public_shop(),
            location: self.config.public_location(),
            contact: self.config.public_contact(),
            social: self.config.public_social(),
            categories: self
                .stock
                .categories
                .iter()
                .map(|category| api::Category {
                    key: category.key.as_str().to_string(),
                    label: category.label.clone(),
                    glyph: category.glyph,
                })
                .collect(),
            items: self
                .items
                .iter()
                .map(|item| api::Item {
                    id: item.id,
                    name: item.details.name.clone(),
                    category: item.category.as_str().to_string(),
                    standard: item.standard,
                    own_mats: item.own_mats,
                    own_mats_ask: item.own_mats_ask,
                    ready: item.ready,
                    hq: item.details.hq,
                    note: item.note.clone(),
                    lodestone: item.details.lodestone.clone(),
                    icon: item.details.icon,
                    ilvl: item.details.ilvl,
                    level: item.details.level,
                    jobs: item.details.jobs.clone(),
                    stack: item.details.stack,
                    yields: item.details.yields,
                })
                .collect(),
            unset: self.config.unset.clone(),
            revision: self.revision.clone(),
        }
    }
}

/// An entry and its file as one item on sale. A hand-set item takes its
/// prices from the entry, exactly as written; any other takes them from its
/// file, where shop-tools wrote them from the market.
fn listed(entry: &Entry, ready: Ready, path: &str, file: &ItemFile) -> Listed {
    let (standard, own_mats, own_mats_ask) = if entry.hand_set() {
        match entry.own_mats {
            Some(HandSet::Gil(gil)) => (entry.standard, Some(gil), false),
            Some(HandSet::Ask) => (entry.standard, None, true),
            None => (entry.standard, None, false),
        }
    } else {
        (file.pricing.standard, file.pricing.own_mats, false)
    };
    Listed {
        id: entry.id,
        category: entry.category.clone(),
        ready,
        note: entry.note.clone(),
        auto_price: entry.auto_price,
        details: file.item.clone(),
        standard,
        own_mats,
        own_mats_ask,
        min_price: file.pricing.min_price.filter(|_| entry.auto_price),
        market: file.market.clone(),
        path: path.to_string(),
        broken: false,
    }
}

/// The catalogue's revision: a hash of stock.toml, of each item file that
/// belongs to an item on sale (or can't be read, as it may be one), and of
/// the settings from shop.toml and `.env` that the page shows.
fn revision(config: &Config, files: &Files, stock: &Stock) -> String {
    let mut hash = Hash::new();
    hash.add(files.stock_toml);
    let mut theirs: Vec<&(String, String)> = files
        .items
        .iter()
        .filter(|(_, text)| match toml::from_str::<ItemFile>(text) {
            Ok(file) => stock.entry(file.item.id).is_some_and(|entry| entry.enabled),
            Err(_) => true,
        })
        .collect();
    theirs.sort();
    for (path, text) in theirs {
        hash.add(path);
        hash.add(text);
    }
    for path in files.too_big {
        hash.add(path);
    }
    hash.add(&format!(
        "{:?}{:?}{:?}{:?}{:?}{:?}",
        config.public_site(),
        config.public_shop(),
        config.public_location(),
        config.public_contact(),
        config.public_social(),
        config.unset
    ));
    hash.done()
}

/// A hash of one file's text. shop-tools takes it when it reads an item file
/// and again just before it puts a new copy in place, to notice a file that
/// was changed by hand meanwhile.
pub fn content_hash(text: &str) -> String {
    let mut hash = Hash::new();
    hash.add(text);
    hash.done()
}

/// FNV-1a, 64 bits. It only has to notice a change, not withstand someone
/// trying to forge one, and it keeps shop-core free of another dependency.
struct Hash(u64);

impl Hash {
    fn new() -> Hash {
        Hash(0xcbf2_9ce4_8422_2325)
    }

    fn add(&mut self, text: &str) {
        for byte in text.bytes() {
            self.byte(byte);
        }
        // A mark between parts, so "ab" + "c" and "a" + "bc" differ.
        self.byte(0xff);
    }

    fn byte(&mut self, byte: u8) {
        self.0 ^= u64::from(byte);
        self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
    }

    fn done(self) -> String {
        format!("{:016x}", self.0)
    }
}

// ---------------------------------------------------------------------------

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const SHOP_TOML: &str = include_str!("../tests/sample-shop/shop.toml");
    const STOCK_TOML: &str = include_str!("../tests/sample-shop/stock.toml");

    /// The sample shop's item files, as a folder reader would pass them.
    pub(crate) fn item_files() -> Vec<(String, String)> {
        [
            (
                "stock/arms/sample-rapier.toml",
                include_str!("../tests/sample-shop/stock/arms/sample-rapier.toml"),
            ),
            (
                "stock/arms/sample-shield.toml",
                include_str!("../tests/sample-shop/stock/arms/sample-shield.toml"),
            ),
            (
                "stock/armor/sample-longcoat.toml",
                include_str!("../tests/sample-shop/stock/armor/sample-longcoat.toml"),
            ),
            (
                "stock/accessories/sample-ring.toml",
                include_str!("../tests/sample-shop/stock/accessories/sample-ring.toml"),
            ),
            (
                "stock/tools/sample-hatchet.toml",
                include_str!("../tests/sample-shop/stock/tools/sample-hatchet.toml"),
            ),
            (
                "stock/consumables/sample-gemdraught.toml",
                include_str!("../tests/sample-shop/stock/consumables/sample-gemdraught.toml"),
            ),
            (
                "stock/housing/sample-stage.toml",
                include_str!("../tests/sample-shop/stock/housing/sample-stage.toml"),
            ),
            (
                "stock/housing/sample-lantern.toml",
                include_str!("../tests/sample-shop/stock/housing/sample-lantern.toml"),
            ),
        ]
        .into_iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect()
    }

    /// The sample shop's shop.toml, opened as every program opens it, with
    /// nothing set in `.env`.
    fn config() -> Config {
        Config::open(SHOP_TOML, |_| None).unwrap()
    }

    fn assemble(stock_toml: &str, items: &[(String, String)]) -> Result<Catalogue, String> {
        Catalogue::assemble(
            config(),
            &Files {
                stock_toml,
                items,
                too_big: &[],
            },
            None,
        )
    }

    /// The sample shop, put together.
    pub(crate) fn sample() -> Catalogue {
        assemble(STOCK_TOML, &item_files()).unwrap()
    }

    fn id(n: u32) -> ItemId {
        ItemId::new(n).unwrap()
    }

    /// The files with one of them changed.
    fn with(path: &str, change: impl Fn(&str) -> String) -> Vec<(String, String)> {
        let mut files = item_files();
        let file = files.iter_mut().find(|(p, _)| p == path).unwrap();
        file.1 = change(&file.1);
        files
    }

    #[test]
    fn the_sample_shop_comes_together() {
        let catalogue = sample();
        assert!(catalogue.problems.is_empty(), "{:?}", catalogue.problems);
        assert!(catalogue.missing.is_empty() && catalogue.unused.is_empty());
        let names: Vec<&str> = catalogue
            .items
            .iter()
            .map(|item| item.details.name.as_str())
            .collect();
        // stock.toml's order, without the Shield, which isn't enabled.
        assert_eq!(
            names,
            [
                "Sample Rapier",
                "Sample Longcoat",
                "Sample Ring",
                "Sample Hatchet",
                "Sample Gemdraught",
                "Sample Stage",
                "Sample Lantern"
            ]
        );

        let rapier = catalogue.item(id(900_001)).unwrap();
        assert_eq!(
            (rapier.standard, rapier.own_mats),
            (Some(380_000), Some(90_000))
        );
        assert_eq!(rapier.min_price, Some(82_300));
        assert_eq!(rapier.ready.label(), "2 days");
        // No ready time of its own: shop.toml's default.
        assert_eq!(catalogue.item(id(900_002)).unwrap().ready.label(), "1 day");

        // Hand-set items take their prices from stock.toml.
        let stage = catalogue.item(id(900_007)).unwrap();
        assert_eq!(
            (stage.standard, stage.own_mats, stage.own_mats_ask),
            (None, None, false)
        );
        let lantern = catalogue.item(id(900_008)).unwrap();
        assert_eq!(
            (lantern.standard, lantern.own_mats, lantern.own_mats_ask),
            (Some(50_000), None, true)
        );
        assert!(catalogue.warnings()[0].contains("demo = true"));
    }

    #[test]
    fn the_page_is_sent_only_what_it_shows() {
        let catalogue = sample();
        let shop = catalogue.to_api();
        assert_eq!(shop.shop.name, "The Sample Shop");
        assert_eq!(shop.categories.len(), 6);
        assert_eq!(shop.items.len(), 7);
        assert_eq!(shop.revision, catalogue.revision);
        let gemdraught = &shop.items[4];
        assert_eq!((gemdraught.stack, gemdraught.yields), (999, 3));
        assert_eq!(gemdraught.ready, Ready::NOW);

        let json = serde_json::to_string(&shop).unwrap();
        for private in ["min_price", "82300", "universalis", "updated", "stock/"] {
            assert!(
                !json.contains(private),
                "{private} should stay off the page"
            );
        }
        assert_eq!(serde_json::from_str::<api::Shop>(&json).unwrap(), shop);
    }

    /// What GET /api/shop answers for the sample shop, byte for byte. The
    /// orders service's test sends exactly this, and the site's tests read
    /// their shop from it, so the three can't drift apart: renaming a field,
    /// or sending the page something new, fails here first. After a change
    /// that's meant, the failed test prints the new text for the file.
    #[test]
    fn the_sample_shop_as_the_page_is_sent_it() {
        let sent = serde_json::to_string(&sample().to_api()).unwrap();
        assert_eq!(
            format!("{sent}\n"),
            include_str!("../tests/sample-shop.json"),
            "core/tests/sample-shop.json is out of date"
        );
        let read: api::Shop = serde_json::from_str(&sent).unwrap();
        assert_eq!(read, sample().to_api());
    }

    #[test]
    fn a_broken_stock_toml_gives_no_catalogue() {
        assert!(assemble("[stock\n", &item_files()).is_err());
        let unknown = STOCK_TOML.replacen("category = \"arms\"", "category = \"weapons\"", 1);
        assert!(
            assemble(&unknown, &item_files())
                .unwrap_err()
                .contains("weapons")
        );

        // An item with no ready time needs shop.toml's default.
        let mut without = config();
        without.shop.default_ready = None;
        let files = item_files();
        let err = Catalogue::assemble(
            without,
            &Files {
                stock_toml: STOCK_TOML,
                items: &files,
                too_big: &[],
            },
            None,
        )
        .unwrap_err();
        assert!(
            err.contains("900002") && err.contains("default_ready"),
            "{err}"
        );
    }

    #[test]
    fn one_broken_item_never_stops_the_rest() {
        let rapier = "stock/arms/sample-rapier.toml";
        let good = sample();

        // A file that can't be read, with no earlier catalogue: the item
        // isn't known to be the Rapier, so it stays out, and it's reported.
        let files = with(rapier, |text| {
            text.replacen("name = \"Sample Rapier\"", "name = ", 1)
        });
        let catalogue = assemble(STOCK_TOML, &files).unwrap();
        assert_eq!(catalogue.items.len(), 6);
        assert!(catalogue.item(id(900_001)).is_none());
        assert_eq!(catalogue.problems.len(), 1);
        assert_eq!(catalogue.problems[0].path.as_deref(), Some(rapier));

        // With the catalogue from before, its last good version stays on
        // show, with Ask in place of its prices.
        let catalogue = Catalogue::assemble(
            config(),
            &Files {
                stock_toml: STOCK_TOML,
                items: &files,
                too_big: &[],
            },
            Some(&good),
        )
        .unwrap();
        assert_eq!(catalogue.items.len(), 7);
        let kept = catalogue.item(id(900_001)).unwrap();
        assert!(kept.broken);
        assert_eq!(kept.details.name, "Sample Rapier");
        assert_eq!((kept.standard, kept.own_mats), (None, None));
        assert_eq!(catalogue.problems.len(), 1);

        // A file that reads but fails its checks is reported by name.
        let files = with(rapier, |text| {
            text.replacen("own_mats = 90_000", "own_mats = 900_000", 1)
        });
        let catalogue = assemble(STOCK_TOML, &files).unwrap();
        assert!(catalogue.item(id(900_001)).is_none());
        assert_eq!(catalogue.problems[0].id, Some(id(900_001)));
        assert!(
            catalogue.problems[0].to_string().starts_with(rapier),
            "{}",
            catalogue.problems[0]
        );
    }

    #[test]
    fn files_and_entries_that_do_not_match_are_told_apart() {
        // No file yet for an entry: not on sale, and not a problem.
        let mut files = item_files();
        files.retain(|(path, _)| !path.ends_with("sample-ring.toml"));
        let catalogue = assemble(STOCK_TOML, &files).unwrap();
        assert_eq!(catalogue.missing, [id(900_003)]);
        assert!(catalogue.problems.is_empty());
        assert_eq!(catalogue.items.len(), 6);

        // A file whose entry has gone is listed, and nothing else changes.
        let without = STOCK_TOML.replacen(
            "[[stock.items]]\nid = 900003              # Sample Ring\ncategory = \"accessories\"\nready = \"12h\"\nenabled = true\n",
            "",
            1,
        );
        assert_ne!(without, STOCK_TOML);
        let catalogue = assemble(&without, &item_files()).unwrap();
        assert_eq!(catalogue.unused, ["stock/accessories/sample-ring.toml"]);
        assert!(catalogue.problems.is_empty());

        // One item in two files is a broken item.
        let mut files = item_files();
        let copy = files[0].1.clone();
        files.push(("stock/armor/sample-rapier.toml".to_string(), copy));
        let catalogue = assemble(STOCK_TOML, &files).unwrap();
        assert!(catalogue.item(id(900_001)).is_none());
        assert!(catalogue.problems[0].message.contains("more than one file"));

        // A file moved to another folder still belongs to its item.
        let mut files = item_files();
        files[0].0 = "stock/housing/sample-rapier.toml".to_string();
        let catalogue = assemble(STOCK_TOML, &files).unwrap();
        assert_eq!(
            catalogue.item(id(900_001)).unwrap().path,
            "stock/housing/sample-rapier.toml"
        );
    }

    #[test]
    fn names_are_unique_among_the_items_on_sale() {
        let files = with("stock/armor/sample-longcoat.toml", |text| {
            text.replacen("Sample Longcoat", "Sample Rapier", 1)
        });
        let catalogue = assemble(STOCK_TOML, &files).unwrap();
        assert_eq!(catalogue.items.len(), 6);
        assert!(catalogue.item(id(900_001)).is_some());
        assert!(catalogue.item(id(900_002)).is_none());
        assert!(catalogue.problems[0].message.contains("already called"));

        // The Shield isn't on sale, so its name is free.
        let files = with("stock/arms/sample-shield.toml", |text| {
            text.replacen("Sample Shield", "Sample Rapier", 1)
        });
        assert!(assemble(STOCK_TOML, &files).unwrap().problems.is_empty());
    }

    #[test]
    fn the_revision_follows_what_is_on_sale() {
        let revision = sample().revision;
        assert_eq!(revision.len(), 16);
        assert_eq!(sample().revision, revision);

        let dearer = with("stock/arms/sample-rapier.toml", |text| {
            text.replacen("standard = 380_000", "standard = 390_000", 1)
        });
        assert_ne!(assemble(STOCK_TOML, &dearer).unwrap().revision, revision);

        let noted = STOCK_TOML.replacen("ready = \"2d\"", "ready = \"3d\"", 1);
        assert_ne!(assemble(&noted, &item_files()).unwrap().revision, revision);

        // The Shield isn't on sale, so a change to its file changes nothing.
        let shield = with("stock/arms/sample-shield.toml", |text| {
            text.replacen("standard = 200_000", "standard = 210_000", 1)
        });
        assert_eq!(assemble(STOCK_TOML, &shield).unwrap().revision, revision);

        // Closing the shop is something the page shows.
        let mut closed = config();
        closed.apply_settings(|name| (name == "SHOP_STATUS").then(|| "closed".to_string()));
        let files = item_files();
        let catalogue = Catalogue::assemble(
            closed,
            &Files {
                stock_toml: STOCK_TOML,
                items: &files,
                too_big: &[],
            },
            None,
        )
        .unwrap();
        assert_ne!(catalogue.revision, revision);

        assert_eq!(content_hash("a"), content_hash("a"));
        assert_ne!(content_hash("a"), content_hash("b"));
    }

    #[test]
    fn files_that_are_too_big_are_not_read() {
        let mut files = item_files();
        files[0].1 = format!("{}\n# {}\n", files[0].1, "x".repeat(ITEM_FILE_LIMIT));
        let catalogue = assemble(STOCK_TOML, &files).unwrap();
        assert!(catalogue.item(id(900_001)).is_none());
        assert!(catalogue.problems[0].message.contains("64 KiB"));

        let huge = format!("{STOCK_TOML}\n# {}\n", "x".repeat(STOCK_LIMIT));
        assert!(
            assemble(&huge, &item_files())
                .unwrap_err()
                .contains("stock.toml")
        );
    }
}
