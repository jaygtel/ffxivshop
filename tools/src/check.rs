//! `check`: says what needs fixing in a shop folder, before stock.toml is
//! copied to the server, or on the server itself.
//!
//! It puts the folder together exactly as the orders service does (shop-core's
//! `Catalogue`), so it reports the same problems the service would log, and
//! names each file. Then it adds what only shop-tools can tell: an item file
//! whose `hq`, `stack` or `yields` disagrees with the game, files no entry in
//! stock.toml uses, files that aren't where they belong, items with no file
//! yet, and items whose price was last worked out from the market over a
//! week ago.

use crate::folder::Folder;
use crate::game::Game;
use crate::prices;
use shop_core::ids::StockPath;
use shop_core::item::ItemFile;

/// What `check` found.
#[derive(Debug, Default, PartialEq)]
pub struct Found {
    /// How many items are on sale.
    pub on_sale: usize,
    /// What needs fixing. With any of these, `check` fails.
    pub problems: Vec<String>,
    /// What's worth knowing but stops nothing.
    pub notes: Vec<String>,
}

/// Checks the folder. The error is for a shop.toml or stock.toml that can't
/// be used at all.
pub fn look(folder: &Folder, game: &Game, now_ms: u64) -> Result<Found, String> {
    let contents = folder.read()?;
    let catalogue = contents.catalogue()?;
    let mut found = Found {
        on_sale: catalogue.items.len(),
        problems: catalogue.problems.iter().map(ToString::to_string).collect(),
        notes: Vec::new(),
    };

    let market_priced = prices::market_priced(&catalogue.stock);
    let mut misplaced = Vec::new();
    let mut old = Vec::new();
    for (path, text) in &contents.items {
        // A file that doesn't read is among the catalogue's problems already.
        let Ok(file) = ItemFile::from_toml(text) else {
            continue;
        };
        let id = file.item.id;
        let Some(details) = game.details(id.get()) else {
            found.problems.push(format!(
                "{path}: the game has no item with id {id} (after a game patch, try --refresh)"
            ));
            continue;
        };
        let mut differs = |what: &str, written: String, game: String| {
            found.problems.push(format!(
                "{path}: {what} is {written}, but the game says {game}; `fill` puts it right"
            ));
        };
        if file.item.hq != details.hq {
            differs("hq", file.item.hq.to_string(), details.hq.to_string());
        }
        if file.item.stack != details.stack {
            differs(
                "stack",
                file.item.stack.to_string(),
                details.stack.to_string(),
            );
        }
        if file.item.yields != details.yields {
            differs(
                "yields",
                file.item.yields.to_string(),
                details.yields.to_string(),
            );
        }
        let Some(entry) = catalogue.stock.entry(id) else {
            continue;
        };
        let belongs = StockPath::new(&entry.category, &details.name);
        if path != belongs.as_str() {
            misplaced.push(format!("{path} (it belongs at {belongs})"));
        }
        if market_priced.contains(&id)
            && let Some(age) = prices::old_market(&file, now_ms)
        {
            old.push(format!("{} ({age})", file.item.name));
        }
    }

    if !catalogue.missing.is_empty() {
        found.notes.push(format!(
            "{} item(s) in {} have no file yet, so they aren't on sale. `fill` builds them, and on the server the prices service does within a minute: {}.",
            catalogue.missing.len(),
            contents.stock_name,
            catalogue
                .missing
                .iter()
                .map(|id| format!("{} ({id})", game.name(id.get())))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !misplaced.is_empty() {
        found.notes.push(format!(
            "{} file(s) aren't in their category's folder under their item's name. They still work, and `fill` moves them: {}.",
            misplaced.len(),
            misplaced.join(", ")
        ));
    }
    if !catalogue.unused.is_empty() {
        found.notes.push(format!(
            "{} file(s) belong to no entry in {}. Nothing deletes them: {}.",
            catalogue.unused.len(),
            contents.stock_name,
            catalogue.unused.join(", ")
        ));
    }
    if !old.is_empty() {
        found.notes.push(format!(
            "{} item(s) were last priced from the market over {} days ago. Their prices stay, with the floor underneath; check them in game: {}.",
            old.len(),
            prices::OLD_AFTER_DAYS,
            old.join(", ")
        ));
    }
    found.notes.extend(catalogue.warnings());
    Ok(found)
}

/// Runs `check` and prints what it found. False when something needs fixing.
pub fn run(folder: &Folder, game: &Game) -> Result<bool, String> {
    let found = look(folder, game, prices::now_ms())?;
    println!(
        "{}: {} item(s) on sale.",
        folder.root.display(),
        found.on_sale
    );
    if !found.notes.is_empty() {
        println!("\nWorth knowing:");
        for note in &found.notes {
            println!("  {note}");
        }
    }
    if found.problems.is_empty() {
        println!("\nNothing needs fixing.");
        return Ok(true);
    }
    println!("\n{} thing(s) need fixing:", found.problems.len());
    for problem in &found.problems {
        println!("  {problem}");
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files;
    use crate::fill;
    use crate::folder::tests::sample;
    use crate::game::tests::game;
    use std::fs;

    const NOW: u64 = 1_795_429_609_978;
    const RAPIER: &str = "stock/arms/courtly-lovers-rapier.toml";

    /// The test game's three items, filled in and not yet priced.
    fn shop(name: &str) -> Folder {
        let folder = sample(name);
        fs::remove_dir_all(folder.root.join("stock")).unwrap();
        fs::write(
            folder.root.join("stock.toml"),
            r#"[stock]
version = 1

[[stock.categories]]
key = "arms"
label = "Arms"
glyph = "sword"

[[stock.categories]]
key = "consumables"
label = "Medicine & meals"
glyph = "potion"

[[stock.categories]]
key = "housing"
label = "Housing"
glyph = "house"

[[stock.items]]
id = 49263
category = "arms"

[[stock.items]]
id = 49234
category = "consumables"

[[stock.items]]
id = 51271
category = "housing"
auto_price = false
"#,
        )
        .unwrap();
        fill::run(&folder, &game()).unwrap();
        folder
    }

    fn rewrite(folder: &Folder, path: &str, change: impl Fn(&str) -> String) {
        let at = folder.root.join(path);
        let text = fs::read_to_string(&at).unwrap();
        fs::write(&at, change(&text)).unwrap();
    }

    #[test]
    fn a_filled_folder_needs_nothing() {
        let folder = shop("check-clean");
        let found = look(&folder, &game(), NOW).unwrap();
        assert_eq!(found.on_sale, 3);
        assert_eq!(found.problems, Vec::<String>::new());
        // The stage's line in the ID list isn't an ID, so it has no link.
        assert_eq!(found.notes.len(), 2, "{:?}", found.notes);
        assert!(found.notes[0].contains("sample shop"), "{:?}", found.notes);
        assert!(found.notes[1].contains("Semicircular Outdoor Stage"));
        fs::remove_dir_all(&folder.root).unwrap();
    }

    #[test]
    fn refuses_what_the_game_disagrees_with() {
        let folder = shop("check-game");
        // The game makes the Rapier in HQ, and the gemdraught 3 at a time in
        // stacks of 999.
        rewrite(&folder, RAPIER, |text| text.replace("hq = true\n", ""));
        rewrite(
            &folder,
            "stock/consumables/grade-4-gemdraught-of-strength.toml",
            |text| {
                text.replace("stack = 999", "stack = 99 ")
                    .replace("yields = 3", "yields = 1")
            },
        );
        let found = look(&folder, &game(), NOW).unwrap();
        assert_eq!(found.problems.len(), 3, "{:?}", found.problems);
        assert_eq!(
            found.problems[0],
            format!("{RAPIER}: hq is false, but the game says true; `fill` puts it right")
        );
        assert!(found.problems[1].contains("stack is 99, but the game says 999"));
        assert!(found.problems[2].contains("yields is 1, but the game says 3"));

        // `fill` does put them right.
        fill::run(&folder, &game()).unwrap();
        assert!(look(&folder, &game(), NOW).unwrap().problems.is_empty());
        fs::remove_dir_all(&folder.root).unwrap();
    }

    #[test]
    fn reports_what_the_orders_service_would() {
        let folder = shop("check-broken");
        rewrite(&folder, RAPIER, |text| text.replace("id = 49263", "id = "));
        let found = look(&folder, &game(), NOW).unwrap();
        assert_eq!(found.on_sale, 2);
        assert_eq!(found.problems.len(), 1, "{:?}", found.problems);
        assert!(
            found.problems[0].starts_with(RAPIER),
            "{:?}",
            found.problems
        );

        // A stock.toml that can't be used stops the check, as it stops a
        // reload.
        fs::write(folder.root.join("stock.toml"), "[stock]\nversion = 2\n").unwrap();
        assert!(look(&folder, &game(), NOW).is_err());
        fs::remove_dir_all(&folder.root).unwrap();
    }

    #[test]
    fn names_what_is_out_of_place_or_out_of_date() {
        let folder = shop("check-notes");
        // The Rapier's file sits in the wrong folder, priced nine days ago.
        let text = fs::read_to_string(folder.root.join(RAPIER)).unwrap();
        let priced = files::with_prices(
            RAPIER,
            &text,
            files::Prices {
                standard: Some(91_482),
                own_mats: Some(15_565),
                min_price: Some(91_482),
            },
            Some(&files::Market {
                world: "Sagittarius".to_string(),
                updated: prices::iso_time(NOW - 9 * prices::DAY_MS),
            }),
        )
        .unwrap();
        fs::remove_file(folder.root.join(RAPIER)).unwrap();
        fs::write(
            folder.root.join("stock/housing/courtly-lovers-rapier.toml"),
            priced,
        )
        .unwrap();
        // The gemdraught's entry goes, and a new entry has no file yet.
        rewrite(&folder, "stock.toml", |text| {
            text.replace(
                "id = 49234\ncategory = \"consumables\"",
                "id = 16\ncategory = \"consumables\"",
            )
        });
        let found = look(&folder, &game(), NOW).unwrap();
        assert!(found.problems.is_empty(), "{:?}", found.problems);
        let notes = found.notes.join("\n");
        assert!(notes.contains("have no file yet"), "{notes}");
        assert!(notes.contains("Wind Cluster (16)"), "{notes}");
        assert!(
            notes.contains("stock/housing/courtly-lovers-rapier.toml (it belongs at stock/arms/courtly-lovers-rapier.toml)"),
            "{notes}"
        );
        assert!(
            notes.contains("belong to no entry in stock.toml. Nothing deletes them: stock/consumables/grade-4-gemdraught-of-strength.toml"),
            "{notes}"
        );
        assert!(
            notes.contains("Courtly Lover's Rapier (9 days ago)"),
            "{notes}"
        );
        fs::remove_dir_all(&folder.root).unwrap();
    }
}
