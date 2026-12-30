//! `migrate`: turns a shop.toml from before the shop folder into one.
//!
//! Until the catalogue moved, one shop.toml held everything: the settings,
//! the categories and every item. `migrate` reads that file and writes a new
//! folder with the three kinds of file the shop uses now:
//!
//!   shop.toml         the settings, as they were, without the categories
//!                     and items, and with `margin` and `[catalogue]` added
//!   stock.toml        the categories, and each item's entry: its ID,
//!                     category, ready time and note, and its prices if it
//!                     was hand-set (auto_price = false)
//!   stock/<category>  one file per item, with the details that came from
//!                     the game and, for items priced from the market, the
//!                     prices the old file had
//!
//! Each price was for whatever `per` said, and is now for one item, so `per`
//! goes. Whether an item is HQ, how far it stacks and how many one craft
//! makes come from the game's data, as `fill` writes them.
//!
//! It only ever writes into a new, empty folder, and never replaces a file,
//! so it can be run on a copy of the live file and the result looked over
//! before anything changes on the server. It's needed once.

use crate::files::{self, Prices};
use crate::folder::Folder;
use crate::game::{Details, Game};
use shop_core::api::{LodestoneId, grouped};
use shop_core::catalogue::{Catalogue, Files};
use shop_core::config::Config;
use shop_core::ids::{CategoryKey, StockPath};
use shop_core::vars;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use toml_edit::{DocumentMut, Item as TomlItem, Table};

/// The margin the floors had when they were worked out by hand: what the
/// materials cost, plus 20%.
const MARGIN: i64 = 20;

const SHOP_HEADER: &str = "\
# ─────────────────────────────────────────────────────────────────
#  Your shop's own settings: the site, the shop, your house, how to get in
#  touch and how prices are worked out. You edit this file by hand, rarely,
#  on the server. The services read it when they start, so a change needs a
#  restart: docker compose restart orders tales prices
#  Then copy it down to shop-data/ on your computer, so local runs match.
#
#  What's on sale isn't here. That's stock.toml, beside this file, and the
#  item files in stock/, which shop-tools writes.
#
#  A mistake here stops the services with a message saying what to fix.
#  Your Discord name and email come from .env rather than this file: see
#  [contact] below. So does whether you're taking orders: see [shop].
# ─────────────────────────────────────────────────────────────────
";

const PRICES_COMMENT: &str = "
# How shop-tools works out prices from the market board. The standard price
# is the cheapest listing on your world less `undercut`, and never below the
# item's floor: what all its materials cost there, plus `margin`. With your
# own materials, the price is the standard price less what the materials
# cost, apart from the crystals, which the shop always supplies. With
# `max_rise`, a standard price rises by no more than that from one run of
# shop-tools to the next, so one odd week on the market board can't multiply
# it. Without the line there's no limit, and it rises as far as the market
# says.
";

const CATALOGUE_COMMENT: &str = "
# Where the catalogue is, relative to this file's folder.
";

/// The comment the old shop.toml had above `discord` under [contact], and
/// what's true now: the orders service fills the values in, not the site's
/// build. It's only replaced where it still reads exactly like this.
const OLD_CONTACT_COMMENT: &str = "\
# Your Discord username and email are set in .env, as SHOP_DISCORD and
# SHOP_EMAIL, so they stay out of the code. The page still shows them: on the
# server, the site reads them from .env each time it starts. Where they aren't
# set, the examples after :- are shown instead, and the build warns you; with
# demo = false they're left out instead. Any \"double-quoted\" value in this
# file can do the same with a name of its own that starts with SHOP_, if it's
# also listed under the site's environment in compose.yaml.
";
const NEW_CONTACT_COMMENT: &str = "\
# Your Discord username and email are set in .env, as SHOP_DISCORD and
# SHOP_EMAIL, so they stay out of this file. The page still shows them: the
# orders service fills them in when it starts. Where one isn't set, a sample
# shop (demo = true) shows the example after :- instead, and a live shop
# leaves it out. Any \"double-quoted\" value in this file can do the same with
# a name of its own that starts with SHOP_, if it's also listed under the
# orders service's environment in compose.yaml.
";

const STOCK_HEADER: &str = "\
# ─────────────────────────────────────────────────────────────────
#  What's on sale. This is the only file in the shop folder you edit by
#  hand: on your computer, then copied to the server. Nothing needs
#  restarting: the orders service reloads it within a minute, and the
#  prices service builds and prices the file of any new item.
#
#  Each item needs its game ID and a category. The rest is what only you
#  can decide: when it will be ready, a note, whether it's on sale, and its
#  prices if you set them by hand. Everything else about an item (its name,
#  icon, item level and market prices) is in its own file under stock/,
#  which shop-tools writes. Those files are never edited by hand.
#
#  For a new item, `shop-tools find <name>` prints the entry to paste here.
#  Before copying this file up, `shop-tools check` says what needs fixing.
# ─────────────────────────────────────────────────────────────────

[stock]
version = 1

# The tabs above the item list, in this order. `key` is what items use, what
# appears in links such as yoursite/shop#housing, and the name of the
# category's folder under stock/. `glyph` is the picture shown when an item
# has no icon: sword, shield, armor, ring, tool, potion, food, house, gem or
# crate.
";

const ITEMS_COMMENT: &str = "
# The items, in the order the page lists them. `ready` is how long until an
# item is ready for delivery (\"now\", \"6h\", \"2d\", \"1w\"); without one, it takes
# default_ready from shop.toml. `enabled = false` hides an item and keeps its
# file. `auto_price = false` makes an item hand-set: shop-tools never prices
# it from the market, and the `standard` and `own_mats` written here are used
# as they are (`own_mats = \"ask\"` shows \"Ask\"). With no `standard`, the item
# shows \"Ask\".
";

/// The new folder's files, as text.
#[derive(Debug)]
pub struct Migrated {
    pub shop_toml: String,
    pub stock_toml: String,
    /// Each item file's path in the folder, and its text.
    pub items: Vec<(String, String)>,
    /// What the owner should know about single items.
    pub notes: Vec<String>,
}

/// Works out the new folder's files from the old shop.toml's text.
pub fn convert(old: &str, game: &Game) -> Result<Migrated, String> {
    let mut doc: DocumentMut = old
        .parse()
        .map_err(|e| format!("The old shop.toml isn't valid TOML:\n{e}"))?;
    let mut notes = Vec::new();

    // The categories, as they were.
    let mut stock_toml = String::from(STOCK_HEADER);
    let mut keys: Vec<CategoryKey> = Vec::new();
    if let Some(categories) = doc.get("category").and_then(TomlItem::as_array_of_tables) {
        for table in categories {
            let text = |key: &str| table.get(key).and_then(TomlItem::as_str).unwrap_or("");
            let key = CategoryKey::try_from(text("key").to_string())?;
            stock_toml.push_str(&format!(
                "\n[[stock.categories]]\nkey = {}\nlabel = {}\nglyph = {}\n",
                files::quoted(key.as_str()),
                files::quoted(text("label")),
                files::quoted(text("glyph"))
            ));
            keys.push(key);
        }
    }
    if keys.is_empty() {
        return Err("The old shop.toml has no [[category]] entries, so there's nothing to turn into a shop folder. Is it a shop.toml from before the shop folder?".to_string());
    }

    // The items: an entry in stock.toml and a file each.
    stock_toml.push_str(ITEMS_COMMENT);
    let mut items: Vec<(String, String)> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    let old_items = doc.get("item").and_then(TomlItem::as_array_of_tables);
    for table in old_items.into_iter().flatten() {
        match item(table, &keys, game, &mut notes) {
            Ok((entry, path, file)) => {
                if items.iter().any(|(taken, _)| *taken == path) {
                    problems.push(format!(
                        "two items would both have the file {path}; no game item is listed twice"
                    ));
                    continue;
                }
                stock_toml.push_str(&entry);
                items.push((path, file));
            }
            Err(problem) => problems.push(problem),
        }
    }
    if !problems.is_empty() {
        return Err(format!(
            "The old shop.toml has items that can't be carried over. Nothing has been written:\n  {}",
            problems.join("\n  ")
        ));
    }

    // shop.toml: what it was, less what has moved out.
    doc.remove("category");
    doc.remove("item");
    if let Some(prices) = doc.get_mut("prices").and_then(TomlItem::as_table_mut) {
        prices.decor_mut().set_prefix(PRICES_COMMENT);
        if !prices.contains_key("margin") {
            prices.insert("margin", toml_edit::value(MARGIN));
            if let Some(margin) = prices.get_mut("margin").and_then(TomlItem::as_value_mut) {
                margin.decor_mut().set_suffix(
                    "                              # percent added to the materials' cost, for the floor",
                );
            }
        }
    }
    let mut catalogue = Table::new();
    catalogue.decor_mut().set_prefix(CATALOGUE_COMMENT);
    catalogue.insert("stock", toml_edit::value("stock.toml"));
    doc.insert("catalogue", TomlItem::Table(catalogue));
    let shop_toml = with_header(&doc.to_string()).replace(OLD_CONTACT_COMMENT, NEW_CONTACT_COMMENT);

    Ok(Migrated {
        shop_toml,
        stock_toml,
        items,
        notes,
    })
}

/// The file with the comment at its top replaced by the new one: the old
/// one said everything on the website comes from this file.
fn with_header(shop_toml: &str) -> String {
    let body_at = shop_toml
        .lines()
        .scan(0, |at, line| {
            let here = *at;
            *at += line.len() + 1;
            Some((here, line))
        })
        .find(|(_, line)| {
            let line = line.trim();
            !line.is_empty() && !line.starts_with('#')
        })
        .map_or(shop_toml.len(), |(at, _)| at);
    format!("{SHOP_HEADER}\n{}", &shop_toml[body_at..])
}

/// One old `[[item]]` as its stock.toml entry, its file's path and its
/// file's text.
fn item(
    table: &Table,
    categories: &[CategoryKey],
    game: &Game,
    notes: &mut Vec<String>,
) -> Result<(String, String, String), String> {
    let text = |key: &str| table.get(key).and_then(TomlItem::as_str);
    let number = |key: &str| {
        table
            .get(key)
            .and_then(TomlItem::as_integer)
            .and_then(|n| u64::try_from(n).ok())
    };
    let written_name = text("name").unwrap_or("").trim().to_string();

    // The item's ID: the one written, or the game's for its name, as `fill`
    // used to look it up.
    let id = match table.get("id").and_then(TomlItem::as_integer) {
        Some(id) => u32::try_from(id)
            .map_err(|_| format!("\"{written_name}\": id = {id} isn't an item ID"))?,
        None => match game.by_exact_name(&written_name) {
            Some((id, matches)) => {
                if matches > 1 {
                    notes.push(format!(
                        "{matches} items are called \"{written_name}\"; used id {id}. Change it in stock.toml if that's the wrong one."
                    ));
                }
                id
            }
            None => {
                return Err(format!(
                    "\"{written_name}\": it has no id, and no item in the game has that exact name"
                ));
            }
        },
    };
    let mut details: Details = game
        .details(id)
        .ok_or_else(|| format!("\"{written_name}\": the game has no item with id = {id}"))?;
    if details.name != written_name {
        notes.push(format!(
            "\"{written_name}\" is called \"{}\" in the game, so that's its name now.",
            details.name
        ));
    }
    let name = details.name.clone();

    // What shop.toml said about the item wins over the game's data, so
    // nothing the shop showed changes. Quality is the exception: every item
    // is now sold in HQ exactly when the game makes it in HQ.
    if let Some(lodestone) = text("lodestone") {
        details.lodestone = Some(
            LodestoneId::try_from(lodestone.to_string())
                .map_err(|problem| format!("\"{name}\": {problem}"))?,
        );
    }
    let small = |key: &str| number(key).and_then(|n| u16::try_from(n).ok());
    details.icon = number("icon")
        .and_then(|n| u32::try_from(n).ok())
        .or(details.icon);
    details.ilvl = small("ilvl").or(details.ilvl);
    details.level = small("level").or(details.level);
    details.jobs = text("jobs").map(str::to_string).or(details.jobs);
    let was_hq = table.get("hq").and_then(TomlItem::as_bool) == Some(true);
    if was_hq != details.hq {
        notes.push(format!(
            "{name}: shop.toml said hq = {was_hq}, but the game {}, so it's listed in {}.",
            if details.hq {
                "makes it in high quality"
            } else {
                "has no high-quality version of it"
            },
            if details.hq { "HQ" } else { "NQ" }
        ));
    }

    let category = text("category").unwrap_or("");
    let category = categories
        .iter()
        .find(|key| key.as_str() == category)
        .ok_or_else(|| {
            format!("\"{name}\": its category \"{category}\" isn't one of the [[category]] keys")
        })?;

    // Every price is for one item now. A price that was for more can't be
    // carried over as it is.
    let per = text("per").map(str::trim).filter(|per| !per.is_empty());
    let for_one = per.is_none_or(|per| per.eq_ignore_ascii_case("each"));
    if !for_one {
        notes.push(format!(
            "{name}: its prices were per {}, and every price is for one item now, so they weren't carried over.",
            per.unwrap_or_default()
        ));
    }
    let price = |key: &str| number(key).filter(|gil| for_one && *gil > 0);
    let (standard, own_mats) = (price("price"), price("price_own_mats"));
    let hand_set = table.get("auto_price").and_then(TomlItem::as_bool) == Some(false);

    let mut entry = format!(
        "\n[[stock.items]]\n{:<25}# {name}\ncategory = {}\n",
        format!("id = {id}"),
        files::quoted(category.as_str())
    );
    if let Some(ready) = text("ready") {
        entry.push_str(&format!("ready = {}\n", files::quoted(ready)));
    }
    if let Some(note) = text("note") {
        entry.push_str(&format!("note = {}\n", files::quoted(note)));
    }
    entry.push_str("enabled = true\n");
    if hand_set {
        entry.push_str(match standard {
            Some(_) => {
                "auto_price = false       # hand-set: the prices below are used as they are\n"
            }
            None => "auto_price = false       # hand-set; with no standard written, it shows Ask\n",
        });
        if let Some(standard) = standard {
            entry.push_str(&format!("standard = {}\n", grouped(standard, '_')));
            if let Some(own_mats) = own_mats {
                entry.push_str(&format!("own_mats = {}\n", grouped(own_mats, '_')));
            }
        }
    }

    // A hand-set item's prices are its entry's. Any other keeps the prices
    // and the floor it had, in its file, until `prices` next runs.
    let prices = (!hand_set).then(|| Prices {
        standard,
        own_mats: own_mats.filter(|_| standard.is_some()),
        min_price: number("min_price").filter(|gil| for_one && *gil > 0),
    });
    let path = StockPath::new(category, &name).as_str().to_string();
    Ok((entry, path, files::new_file(&details, prices)))
}

/// Runs `migrate`: reads `old`, and writes the new folder at `new`.
pub fn run(old: &Path, new: &Path, game: &Game) -> Result<(), String> {
    let text =
        fs::read_to_string(old).map_err(|e| format!("Couldn't read {}: {e}", old.display()))?;
    match fs::read_dir(new) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                return Err(format!(
                    "{} has files in it already. migrate only writes into a new, empty folder, and never replaces a file.",
                    new.display()
                ));
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Couldn't read {}: {e}", new.display())),
    }
    let migrated = convert(&text, game)?;

    // Checked as the orders service will check it, before anything is
    // written: a folder that wouldn't load isn't worth having.
    let config = Config::open(&migrated.shop_toml, |name| {
        vars::setting(name, |name| std::env::var(name).ok(), &[])
    })
    .map_err(|problem| {
        format!("The new shop.toml would need fixing, so nothing has been written:\n{problem}")
    })?;
    let catalogue = Catalogue::assemble(
        config,
        &Files {
            stock_toml: &migrated.stock_toml,
            items: &migrated.items,
            too_big: &[],
        },
        None,
    )
    .map_err(|problem| {
        format!("The new stock.toml would need fixing, so nothing has been written:\n{problem}")
    })?;

    let folder = Folder::new(new);
    folder.write_new("shop.toml", &migrated.shop_toml)?;
    folder.write_new("stock.toml", &migrated.stock_toml)?;
    for (path, text) in &migrated.items {
        folder.write_new(path, text)?;
    }

    println!(
        "Wrote {}: shop.toml, stock.toml and {} item file(s), {} of them on sale.",
        new.display(),
        migrated.items.len(),
        catalogue.items.len()
    );
    if !migrated.notes.is_empty() {
        println!("\nWorth knowing:");
        for note in &migrated.notes {
            println!("  {note}");
        }
    }
    if !catalogue.problems.is_empty() {
        println!("\n{} thing(s) need fixing:", catalogue.problems.len());
        for problem in &catalogue.problems {
            println!("  {problem}");
        }
    }
    println!(
        "\nLook it over, and read shop.toml's comments once: any that describe building\nthe site no longer apply. Then:\n  cargo run -p shop-tools -- check {0}\n  cargo run -p shop-tools -- prices --dry-run {0}",
        new.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::tests::scratch;
    use crate::game::tests::game;
    use shop_core::api::Ready;

    /// A shop.toml as they were before the shop folder: the sample shop's
    /// settings, six categories and the test game's three items.
    const OLD: &str = include_str!("../tests/old-shop.toml");

    #[test]
    fn the_whole_shop_comes_back_unchanged() {
        let dir = scratch("migrate");
        let (old, new) = (dir.join("old-shop.toml"), dir.join("shop-data"));
        fs::write(&old, OLD).unwrap();
        run(&old, &new, &game()).unwrap();

        let contents = Folder::new(&new).read().unwrap();
        let catalogue = contents.catalogue().unwrap();
        assert!(catalogue.problems.is_empty(), "{:?}", catalogue.problems);
        assert!(catalogue.missing.is_empty() && catalogue.unused.is_empty());

        // The six categories, in order.
        let categories: Vec<(&str, &str)> = catalogue
            .stock
            .categories
            .iter()
            .map(|category| (category.key.as_str(), category.label.as_str()))
            .collect();
        assert_eq!(
            categories,
            [
                ("arms", "Arms"),
                ("armor", "Armor"),
                ("accessories", "Accessories"),
                ("tools", "Tools"),
                ("consumables", "Medicine & meals"),
                ("housing", "Housing"),
            ]
        );

        // Every item and every field, apart from `per` going and `stack`
        // and `yields` arriving.
        let [rapier, gemdraught, stage] = catalogue.items.as_slice() else {
            panic!("{} items", catalogue.items.len());
        };
        assert_eq!(rapier.id.get(), 49263);
        assert_eq!(rapier.details.name, "Courtly Lover's Rapier");
        assert_eq!(rapier.category.as_str(), "arms");
        assert_eq!(rapier.ready, "2d".parse::<Ready>().unwrap());
        assert!(rapier.details.hq && rapier.auto_price);
        assert_eq!(
            (rapier.standard, rapier.own_mats, rapier.min_price),
            (Some(380_000), Some(90_000), Some(82_300))
        );
        assert_eq!(
            rapier.details.lodestone.as_ref().unwrap().as_str(),
            "6246afd2ba5"
        );
        assert_eq!(rapier.details.icon, Some(36880));
        assert_eq!(
            (rapier.details.ilvl, rapier.details.level),
            (Some(770), Some(100))
        );
        assert_eq!(rapier.details.jobs.as_deref(), Some("RDM"));
        assert_eq!((rapier.details.stack, rapier.details.yields), (1, 1));
        assert_eq!(rapier.path, "stock/arms/courtly-lovers-rapier.toml");

        assert_eq!(gemdraught.details.name, "Grade 4 Gemdraught of Strength");
        assert_eq!(gemdraught.ready, Ready::NOW);
        assert_eq!(gemdraught.note.as_deref(), Some("Sold in threes."));
        assert_eq!(
            (
                gemdraught.standard,
                gemdraught.own_mats,
                gemdraught.min_price
            ),
            (Some(4_500), None, Some(700))
        );
        assert_eq!(
            (gemdraught.details.stack, gemdraught.details.yields),
            (999, 3)
        );

        // The hand-set one keeps its prices in stock.toml, and takes the
        // default ready time, as it had none of its own.
        assert_eq!(stage.details.name, "Semicircular Outdoor Stage");
        assert!(!stage.auto_price && !stage.details.hq);
        assert_eq!(stage.ready, "1d".parse::<Ready>().unwrap());
        assert_eq!(
            (stage.standard, stage.own_mats),
            (Some(250_000), Some(40_000))
        );
        assert_eq!(
            stage.note.as_deref(),
            Some("Price depends on materials; ask me.")
        );
        assert_eq!(stage.details.icon, Some(52611));
        let stock = fs::read_to_string(new.join("stock.toml")).unwrap();
        assert!(stock.contains(
            "[[stock.items]]\nid = 51271               # Semicircular Outdoor Stage\ncategory = \"housing\"\nnote = \"Price depends on materials; ask me.\"\nenabled = true\nauto_price = false       # hand-set: the prices below are used as they are\nstandard = 250_000\nown_mats = 40_000\n"
        ), "{stock}");
        assert!(
            !stock.contains("per")
                && !contents
                    .items
                    .iter()
                    .any(|(_, text)| text.contains("per ="))
        );

        // shop.toml keeps its settings and its ${SHOP_…} placeholders, loses
        // the categories and items, and gains the margin and the catalogue.
        let shop = fs::read_to_string(new.join("shop.toml")).unwrap();
        assert!(shop.starts_with(SHOP_HEADER));
        assert!(!shop.contains("Everything on the website comes from this file"));
        assert!(!shop.contains("[[category]]") && !shop.contains("[[item]]"));
        assert!(shop.contains("discord = \"${SHOP_DISCORD:-your.discord.name}\""));
        assert!(shop.contains(NEW_CONTACT_COMMENT) && !shop.contains("the build warns you"));
        assert!(shop.contains(&format!(
            "{PRICES_COMMENT}[prices]\nundercut = 0.5                           # percent below the cheapest listing\nmargin = 20                              # percent added to the materials' cost, for the floor\n"
        )), "{shop}");
        assert!(shop.ends_with(&format!(
            "{CATALOGUE_COMMENT}[catalogue]\nstock = \"stock.toml\"\n"
        )));
        let prices = catalogue.config.prices.as_ref().unwrap();
        assert_eq!((prices.undercut, prices.margin), (0.5, 20.0));
        assert_eq!(catalogue.config.shop.name, "The Sample Shop");
        assert_eq!(catalogue.config.location.world, "Cerberus");

        // It never writes into a folder that has anything in it.
        let again = run(&old, &new, &game()).unwrap_err();
        assert!(
            again.contains("only writes into a new, empty folder"),
            "{again}"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_item_that_cannot_be_carried_over_stops_it() {
        let game = game();
        let unknown = OLD.replace("id = 49263", "id = 7");
        let problem = convert(&unknown, &game).unwrap_err();
        assert!(
            problem.contains("the game has no item with id = 7"),
            "{problem}"
        );
        assert!(problem.contains("Nothing has been written"));

        let no_category = OLD.replacen("category = \"arms\"", "category = \"swords\"", 1);
        assert!(
            convert(&no_category, &game)
                .unwrap_err()
                .contains("\"swords\"")
        );

        // With no id, the game's item of that exact name is used.
        let by_name = OLD.replace("id = 49263\n", "");
        let migrated = convert(&by_name, &game).unwrap();
        assert!(migrated.stock_toml.contains("id = 49263 "));
        let no_such = by_name.replace("Courtly Lover's Rapier", "Courtly Lover's Spoon");
        assert!(
            convert(&no_such, &game)
                .unwrap_err()
                .contains("no item in the game")
        );

        assert!(convert("[shop]\nname = \"x\"\n", &game).is_err());
    }

    #[test]
    fn what_changes_is_said() {
        let game = game();
        // A price for a stack can't become a price for one by itself.
        let stack = OLD.replace("per = \"each\"", "per = \"stack of 99\"");
        let migrated = convert(&stack, &game).unwrap();
        assert!(
            migrated
                .notes
                .iter()
                .any(|note| note.contains("per stack of 99"))
        );
        let gemdraught = &migrated
            .items
            .iter()
            .find(|(path, _)| path.contains("gemdraught"))
            .unwrap()
            .1;
        assert!(!gemdraught.contains("[pricing]"), "{gemdraught}");

        // The game decides HQ.
        let nq = OLD.replacen("hq = true\n", "", 1);
        let migrated = convert(&nq, &game).unwrap();
        assert!(
            migrated.notes.iter().any(
                |note| note.contains("Courtly Lover's Rapier") && note.contains("listed in HQ")
            ),
            "{:?}",
            migrated.notes
        );
        assert!(migrated.items[0].1.contains("hq = true"));
    }
}
