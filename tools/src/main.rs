//! shop-tools: keeps the shop folder's item files, from the game's data and
//! the market board.
//!
//!     cargo run -p shop-tools -- find courtly lover's rapier
//!     cargo run -p shop-tools -- fill
//!     cargo run -p shop-tools -- prices
//!     cargo run -p shop-tools -- check
//!     cargo run -p shop-tools -- migrate old/shop.toml shop-data
//!
//! The shop folder (shop-data/ in the project, and on the server) holds
//! shop.toml, stock.toml and one file per item under stock/. The owner edits
//! stock.toml by hand; shop-tools writes every item file, and nothing else
//! does. The orders service reads the folder and never writes to it.
//!
//! `find` prints matching items, each with a ready-to-paste `[[stock.items]]`
//! entry for stock.toml. `fill` builds the file of every entry that has none
//! (see fill.rs). `prices` works out each item's prices from your world's
//! market board and writes them into the item files; with `--every-days` it
//! keeps doing it, as the prices service on the server does (see prices.rs).
//! `check` says what needs fixing before stock.toml is copied to the server
//! (see check.rs). `migrate` makes a shop folder from a shop.toml of the
//! kind used before there was one (see migrate.rs).
//!
//! The commands take the shop folder as their last word. Without one they
//! use shop-data in the folder they're run from, or the project's.
//!
//! Add `--refresh` after a game patch to download fresh data. It comes from
//! FFXIV Teamcraft's game-data files and Asvel's Eorzea Database ID list, and
//! is kept in shop-tools-cache inside the Cargo target directory (see
//! game.rs). `prices` asks Universalis every time it runs.

mod check;
mod files;
mod fill;
mod folder;
mod game;
mod migrate;
mod prices;

use folder::Folder;
use game::{Details, Game};
use shop_core::stock::{Category, Stock};
use std::path::{Path, PathBuf};
use std::{env, process};

const USAGE: &str = "\
Usage:
  cargo run -p shop-tools -- find <item name words>
  cargo run -p shop-tools -- fill [shop folder]
  cargo run -p shop-tools -- prices [--dry-run] [shop folder]
  cargo run -p shop-tools -- prices --every-days <days> [shop folder]
  cargo run -p shop-tools -- check [shop folder]
  cargo run -p shop-tools -- migrate <old shop.toml> <new shop folder>

The shop folder is shop-data unless you name another.

Options:
  --refresh          download fresh item data and recipes (do this after a game patch)
  --dry-run          with prices: show each price beside what it would become, and write nothing
  --every-days <n>   with prices: keep running; price everything every n days, and build
                     and price new items within a minute of stock.toml changing";

fn main() {
    let mut refresh = false;
    let mut args = Vec::new();
    for arg in env::args().skip(1) {
        match arg.as_str() {
            "--refresh" => refresh = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                return;
            }
            _ => args.push(arg),
        }
    }

    let folder_from =
        |word: Option<&String>| Folder::new(word.map_or_else(default_folder, PathBuf::from));
    let result = match args.first().map(String::as_str) {
        Some("find") if args.len() > 1 => Game::load(refresh).map(|game| {
            find(&game, &args[1..].join(" "), &Folder::new(default_folder()));
        }),
        Some("fill") if args.len() <= 2 => {
            let folder = folder_from(args.get(1));
            Game::load(refresh).and_then(|game| {
                let _lock = folder.lock()?;
                fill::run(&folder, &game)
            })
        }
        Some("prices") => prices::Options::from_args(&args[1..], refresh)
            .and_then(|options| prices::run(&options)),
        Some("check") if args.len() <= 2 => {
            let folder = folder_from(args.get(1));
            match Game::load(refresh).and_then(|game| check::run(&folder, &game)) {
                Ok(true) => Ok(()),
                // What needs fixing has been printed already.
                Ok(false) => process::exit(1),
                Err(message) => Err(message),
            }
        }
        Some("migrate") if args.len() == 3 => Game::load(refresh)
            .and_then(|game| migrate::run(Path::new(&args[1]), Path::new(&args[2]), &game)),
        _ => Err(USAGE.to_string()),
    };
    if let Err(message) = result {
        eprintln!("{message}");
        process::exit(1);
    }
}

/// The shop folder when none is named: shop-data in the folder the command
/// is run from, or else the project's.
fn default_folder() -> PathBuf {
    let here = PathBuf::from("shop-data");
    if here.is_dir() {
        here
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../shop-data")
    }
}

/// Prints the items that match `words`, each with an entry to paste into
/// stock.toml. The category it suggests is one of the shop's own, read from
/// the shop folder's stock.toml.
fn find(game: &Game, words: &str, folder: &Folder) {
    let stock = folder
        .read()
        .and_then(|contents| Stock::from_toml(&contents.stock_toml));
    let (categories, listed) = match &stock {
        Ok(stock) => (stock.categories.clone(), Some(stock)),
        Err(problem) => {
            eprintln!(
                "Couldn't read the shop's categories from {}, so these are suggested from the usual ones:\n{problem}\n",
                folder.root.display()
            );
            (Category::defaults(), None)
        }
    };
    let hits = game.search(words);
    if hits.is_empty() {
        println!("No items match \"{words}\". Check the spelling against the in-game name.");
        return;
    }
    for details in hits.iter().take(8).filter_map(|id| game.details(*id)) {
        let on_sale = listed
            .is_some_and(|stock| stock.items.iter().any(|entry| entry.id.get() == details.id));
        print!("{}", entry(game, &details, &categories, on_sale));
        println!();
    }
    if hits.len() > 8 {
        println!(
            "...and {} more. Add more words to narrow it down.",
            hits.len() - 8
        );
    }
}

/// An item's entry for stock.toml, under a line saying what it is.
fn entry(game: &Game, details: &Details, categories: &[Category], on_sale: bool) -> String {
    let mut text = format!(
        "# {} ({}{})\n",
        details.name,
        details.kind,
        summary(details)
    );
    if on_sale {
        text.push_str("# It's in stock.toml already. No game item is listed twice.\n");
    }
    if details.lodestone.is_none() {
        text.push_str("# Not in the Eorzea Database yet; its link will search for it by name.\n");
    }
    text.push_str("[[stock.items]]\n");
    text.push_str(&format!(
        "{:<25}# {}\n",
        format!("id = {}", details.id),
        details.name
    ));
    match game::suggest_category(details.ui_category, categories) {
        Some(key) => text.push_str(&format!("category = \"{key}\"\n")),
        None => text.push_str(&format!(
            "{:<25}# choose one of yours: {}\n",
            "category = \"\"",
            categories
                .iter()
                .map(|category| category.key.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
    text.push_str("ready = \"1d\"\n");
    text.push_str("enabled = true\n");
    if !game.recipes.contains_key(&details.id) {
        // With no recipe there are no materials to work a floor out from.
        text.push_str(
            "auto_price = false       # it has no recipe, so set its prices by hand:\n# standard = 0\n",
        );
    }
    text
}

fn summary(details: &Details) -> String {
    let mut parts = Vec::new();
    if details.hq {
        parts.push("HQ".to_string());
    }
    if let Some(ilvl) = details.ilvl {
        parts.push(format!("i{ilvl}"));
    }
    if let Some(level) = details.level {
        parts.push(format!("Lv. {level}"));
    }
    if let Some(jobs) = &details.jobs {
        parts.push(jobs.clone());
    }
    if details.stack > 1 {
        parts.push(format!("stacks to {}", details.stack));
    }
    if details.yields > 1 {
        parts.push(format!("made {} at a time", details.yields));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(", {}", parts.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::tests::game;

    #[test]
    fn find_prints_an_entry_for_stock_toml() {
        let game = game();
        let categories = Category::defaults();
        let rapier = game.details(49263).unwrap();
        let text = entry(&game, &rapier, &categories, false);
        assert_eq!(
            text,
            "# Courtly Lover's Rapier (Rapier Arm, HQ, i770, Lv. 100, RDM)\n[[stock.items]]\nid = 49263               # Courtly Lover's Rapier\ncategory = \"arms\"\nready = \"1d\"\nenabled = true\n"
        );
        // Pasted under a shop's categories, it's an entry stock.toml takes.
        let sample = include_str!("../../core/tests/sample-shop/stock.toml");
        let stock = Stock::from_toml(&format!("{sample}\n{text}")).unwrap();
        assert_eq!(stock.items.last().unwrap().id.get(), 49263);

        let gemdraught = entry(&game, &game.details(49234).unwrap(), &categories, true);
        assert!(gemdraught.starts_with(
            "# Grade 4 Gemdraught of Strength (Medicine, HQ, stacks to 999, made 3 at a time)\n# It's in stock.toml already."
        ));
    }

    #[test]
    fn find_only_suggests_the_shops_categories() {
        let game = game();
        // The stage has no recipe in the test data and no Eorzea Database ID,
        // and this shop has no housing category.
        let shop = &Category::defaults()[..2];
        let text = entry(&game, &game.details(51271).unwrap(), shop, false);
        assert!(text.contains("# Not in the Eorzea Database yet"));
        assert!(text.contains("category = \"\"            # choose one of yours: arms, armor\n"));
        assert!(text.contains("auto_price = false       # it has no recipe"));
    }
}
