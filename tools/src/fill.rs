//! `fill`: builds the file of every item in stock.toml that has none, and
//! keeps the others in step with the game and with stock.toml.
//!
//! A new item's file is written whole from the game's data: its name,
//! whether it comes in high quality, how far it stacks, how many one craft
//! makes, its Eorzea Database ID, icon, and for gear its item level, level
//! and jobs. A file that's already there has only the values the game has
//! changed rewritten, as after a patch. And each file is kept in its
//! category's folder under the item's name (shop-core's `StockPath`), so one
//! whose category has changed in stock.toml is moved.
//!
//! It covers every entry, on sale or not, so an item that's hidden for now
//! is ready when it's put back. Nothing is ever deleted: a file whose entry
//! has gone stays where it is, and `check` lists it.

use crate::files;
use crate::folder::Folder;
use crate::game::Game;
use shop_core::ids::StockPath;
use shop_core::item::ItemFile;
use shop_core::stock::Stock;

/// Runs `fill` on the folder. Whoever calls it holds the folder's lock.
pub fn run(folder: &Folder, game: &Game) -> Result<(), String> {
    let contents = folder.read()?;
    let stock = Stock::from_toml(&contents.stock_toml)
        .map_err(|problem| format!("{} needs fixing:\n{problem}", contents.stock_name))?;
    let read: Vec<(&str, &str, ItemFile)> = contents
        .items
        .iter()
        .filter_map(|(path, text)| {
            ItemFile::from_toml(text)
                .ok()
                .map(|file| (path.as_str(), text.as_str(), file))
        })
        .collect();
    // Every path that's taken, whether or not its file reads.
    let mut taken: Vec<String> = contents
        .items
        .iter()
        .map(|(path, _)| path.clone())
        .chain(contents.too_big.iter().cloned())
        .collect();

    let (mut built, mut updated, mut moved, mut complete) = (0, 0, 0, 0);
    let mut problems: Vec<String> = Vec::new();
    for entry in &stock.items {
        let Some(details) = game.details(entry.id.get()) else {
            problems.push(format!(
                "item {}: the game has no item with this ID (after a game patch, try --refresh)",
                entry.id
            ));
            continue;
        };
        let belongs = StockPath::new(&entry.category, &details.name);
        let theirs: Vec<&(&str, &str, ItemFile)> = read
            .iter()
            .filter(|(_, _, file)| file.item.id == entry.id)
            .collect();
        match theirs.as_slice() {
            [] => {
                if taken.iter().any(|path| path == belongs.as_str()) {
                    problems.push(format!(
                        "{}: its file would be {belongs}, but another file is there; `check` says what's wrong with it",
                        details.name
                    ));
                    continue;
                }
                folder.write_new(belongs.as_str(), &files::new_file(&details, None))?;
                taken.push(belongs.as_str().to_string());
                println!("  built {belongs}");
                built += 1;
            }
            [(path, text, _)] => {
                let mut changed = false;
                if let Some(newer) = files::with_details(path, text, &details)? {
                    if !folder.replace(path, text, &newer)? {
                        problems.push(format!(
                            "{path} was changed by hand while this ran, so it was left as it is; run fill again"
                        ));
                        continue;
                    }
                    println!("  updated {path} from the game's data");
                    updated += 1;
                    changed = true;
                }
                if *path != belongs.as_str() {
                    match folder.move_file(path, belongs.as_str()) {
                        Ok(()) => {
                            taken.push(belongs.as_str().to_string());
                            println!("  moved {path} to {belongs}");
                            moved += 1;
                            changed = true;
                        }
                        Err(problem) => problems.push(problem),
                    }
                }
                if !changed {
                    complete += 1;
                }
            }
            several => problems.push(format!(
                "item {} is in more than one file ({}); it should have one, so none was changed",
                entry.id,
                several
                    .iter()
                    .map(|(path, _, _)| *path)
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    println!(
        "Built {built} new item file(s) in {}, updated {updated} and moved {moved}; {complete} were already complete.",
        folder.root.display()
    );
    if !problems.is_empty() {
        println!("Couldn't fill {} item(s):", problems.len());
        for problem in &problems {
            println!("  {problem}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::tests::sample;
    use crate::game::tests::game;
    use std::fs;

    const STOCK: &str = r#"[stock]
version = 1

[[stock.categories]]
key = "arms"
label = "Arms"
glyph = "sword"

[[stock.categories]]
key = "consumables"
label = "Medicine & meals"
glyph = "potion"

[[stock.items]]
id = 49263
category = "arms"

[[stock.items]]
id = 49234
category = "consumables"
enabled = false

[[stock.items]]
id = 5
category = "arms"
"#;

    fn shop(name: &str) -> Folder {
        let folder = sample(name);
        fs::remove_dir_all(folder.root.join("stock")).unwrap();
        fs::write(folder.root.join("stock.toml"), STOCK).unwrap();
        folder
    }

    #[test]
    fn builds_the_file_of_every_entry_that_has_none() {
        let folder = shop("fill-builds");
        let game = game();
        run(&folder, &game).unwrap();
        let contents = folder.read().unwrap();
        let paths: Vec<&str> = contents.items.iter().map(|(p, _)| p.as_str()).collect();
        // The hidden one too. Item 5 isn't an item, so it gets no file.
        assert_eq!(
            paths,
            [
                "stock/arms/courtly-lovers-rapier.toml",
                "stock/consumables/grade-4-gemdraught-of-strength.toml"
            ]
        );
        let gemdraught = ItemFile::from_toml(&contents.items[1].1).unwrap();
        assert!(gemdraught.item.hq);
        assert_eq!((gemdraught.item.stack, gemdraught.item.yields), (999, 3));

        // A second run changes nothing.
        let before = contents.items.clone();
        run(&folder, &game).unwrap();
        assert_eq!(folder.read().unwrap().items, before);
        fs::remove_dir_all(&folder.root).unwrap();
    }

    #[test]
    fn a_file_follows_its_category_and_the_game() {
        let folder = shop("fill-moves");
        let game = game();
        run(&folder, &game).unwrap();
        let old = "stock/arms/courtly-lovers-rapier.toml";
        // Prices already in the file stay through everything below.
        let priced = files::with_prices(
            old,
            folder.read().unwrap().text_of(old).unwrap(),
            files::Prices {
                standard: Some(91_482),
                own_mats: Some(15_565),
                min_price: Some(91_482),
            },
            None,
        )
        .unwrap()
        // And the file says NQ, which the game disagrees with.
        .replace("hq = true\n", "");
        fs::write(folder.root.join(old), &priced).unwrap();

        // The Rapier moves to another category in stock.toml.
        fs::write(
            folder.root.join("stock.toml"),
            STOCK.replacen("category = \"arms\"", "category = \"consumables\"", 1),
        )
        .unwrap();
        run(&folder, &game).unwrap();
        let contents = folder.read().unwrap();
        let new = "stock/consumables/courtly-lovers-rapier.toml";
        assert!(contents.text_of(old).is_none());
        let file = ItemFile::from_toml(contents.text_of(new).unwrap()).unwrap();
        assert!(file.item.hq);
        assert_eq!(file.pricing.standard, Some(91_482));
        fs::remove_dir_all(&folder.root).unwrap();
    }

    #[test]
    fn a_file_in_the_way_is_never_replaced() {
        let folder = shop("fill-in-the-way");
        let path = folder.root.join("stock/arms/courtly-lovers-rapier.toml");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "not an item file").unwrap();
        run(&folder, &game()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "not an item file");
        fs::remove_dir_all(&folder.root).unwrap();
    }
}
