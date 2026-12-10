//! The shop's catalogue, as the service holds it: read from the shop folder
//! when the service starts, kept in memory, and read again whenever the
//! folder's files change.
//!
//! One catalogue serves the page (GET /api/shop) and prices every order, so
//! the two can't disagree. Checking the folder is shop-core's work (its
//! `catalogue` module); this module does what shop-core never does: it opens
//! the files, looks for changes every minute, and keeps the last catalogue
//! that checked out when a new one doesn't.
//!
//! It only reads. shop.toml is read once, when the service starts, so a
//! change to it needs a restart. stock.toml and the item files are picked up
//! by themselves. No request ever names a file: the page gets the whole
//! shop, and an order names its items by their IDs.

use crate::api;
use shop_core::catalogue::{Catalogue, Files, ITEM_FILE_LIMIT, STOCK_LIMIT};
use shop_core::config::Config;
use shop_core::ids::StockPath;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

/// How often the folder is looked at for changes. The tales service keeps
/// its answers as long.
pub const LOOK_EVERY: Duration = Duration::from_secs(60);

/// A changed stock.toml is only used once two reads this far apart agree, so
/// one that's part way through being copied to the server is never loaded.
pub const SETTLE: Duration = Duration::from_secs(2);

/// How deep under `stock/` item files are looked for. They sit one folder
/// down, in their category's folder.
const DEEPEST: usize = 4;

/// A stock list with nothing in it, for the shop's own details before any
/// catalogue has loaded.
const EMPTY_STOCK: &str = "[stock]\nversion = 1\n";

/// A catalogue the service is using.
pub struct Held {
    pub catalogue: Catalogue,
    /// What the page is sent, and what orders are checked against and priced
    /// from.
    pub shop: api::Shop,
    /// GET /api/shop's answer, made once for each catalogue.
    pub json: String,
    /// The catalogue's revision in quotes, as the ETag header carries it.
    pub etag: String,
    /// stock.toml as it was read, to tell when it has changed.
    stock_toml: String,
}

pub struct Shelf {
    folder: PathBuf,
    /// shop.toml, as it was when the service started, with the shop's
    /// status from `.env`.
    config: Config,
    /// The shop's own details with nothing on sale, for the emails'
    /// headings and footers, which need no catalogue.
    about: api::Shop,
    held: RwLock<Option<Arc<Held>>>,
    /// What the log was last told about the folder, so the same trouble is
    /// logged once, not every minute.
    said: Mutex<Said>,
}

/// The last thing the log was told about the folder.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Said {
    words: String,
    /// It said the folder couldn't be used. Once it can be again, the log
    /// says so, even when the shop is the one already held.
    trouble: bool,
}

/// The folder's files, as text.
struct Read {
    stock_toml: String,
    items: Vec<(String, String)>,
    too_big: Vec<String>,
}

impl Shelf {
    /// Loads the catalogue from `folder`. `config` is its shop.toml, opened
    /// already. A folder that doesn't load yet leaves the shelf empty, with
    /// the reason in the log, and the next look tries again.
    pub fn open(folder: PathBuf, config: Config) -> Shelf {
        let about = Catalogue::assemble(
            config.clone(),
            &Files {
                stock_toml: EMPTY_STOCK,
                items: &[],
                too_big: &[],
            },
            None,
        )
        .expect("a stock list with nothing in it always checks out")
        .to_api();
        let shelf = Shelf {
            folder,
            config,
            about,
            held: RwLock::new(None),
            said: Mutex::new(Said::default()),
        };
        shelf.look(Duration::ZERO);
        shelf
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// The shop's own details, with nothing on sale.
    pub fn about(&self) -> &api::Shop {
        &self.about
    }

    /// The catalogue in use. None until one has loaded.
    pub fn held(&self) -> Option<Arc<Held>> {
        self.held
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Looks at the folder once, and takes up what it holds if that has
    /// changed and checks out. `settle` is how long to wait before reading a
    /// changed stock.toml a second time.
    pub fn look(&self, settle: Duration) {
        let read = match self.read() {
            Ok(read) => read,
            Err(problem) => {
                return self.trouble(format!(
                    "Can't read the shop folder, so the shop stays as it is: {problem}"
                ));
            }
        };
        let held = self.held();
        let stock_changed = held
            .as_ref()
            .is_none_or(|held| held.stock_toml != read.stock_toml);
        let read = if stock_changed && !settle.is_zero() {
            std::thread::sleep(settle);
            match self.read() {
                Ok(again) if again.stock_toml == read.stock_toml => again,
                // Still being copied. The next look takes the finished file.
                _ => return,
            }
        } else {
            read
        };

        let assembled = Catalogue::assemble(
            self.config.clone(),
            &Files {
                stock_toml: &read.stock_toml,
                items: &read.items,
                too_big: &read.too_big,
            },
            held.as_ref().map(|held| &held.catalogue),
        );
        let catalogue = match assembled {
            Ok(catalogue) => catalogue,
            Err(problem) => {
                return self.trouble(format!(
                    "{} needs fixing, so the shop stays as it is:\n{problem}",
                    self.folder.join(&self.config.catalogue.stock).display()
                ));
            }
        };
        if held
            .as_ref()
            .is_some_and(|held| held.catalogue.revision == catalogue.revision)
        {
            // Nothing has changed, which is only worth a line when the last
            // one said the folder couldn't be used: the log then shows that
            // it has been put right, and the same mistake made again later
            // is logged again rather than taken for one already reported.
            if self.in_trouble() {
                self.say(format!(
                    "{} can be used again. The shop is as it was: {} item(s) on sale, revision {}.",
                    self.folder.display(),
                    catalogue.items.len(),
                    catalogue.revision
                ));
            }
            return;
        }

        let mut words = format!(
            "Loaded the shop from {}: {} item(s) on sale, revision {}.",
            self.folder.display(),
            catalogue.items.len(),
            catalogue.revision
        );
        for problem in &catalogue.problems {
            words.push_str(&format!("\n  {problem}"));
        }
        if !catalogue.missing.is_empty() {
            words.push_str(&format!(
                "\n  Not on sale until shop-tools has built their files: {}",
                catalogue
                    .missing
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let shop = catalogue.to_api();
        let json = serde_json::to_string(&shop).expect("the shop is plain data");
        *self
            .held
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::new(Held {
            etag: format!("\"{}\"", catalogue.revision),
            catalogue,
            shop,
            json,
            stock_toml: read.stock_toml,
        }));
        self.say(words);
    }

    /// Logs `words`, unless they're what was said last.
    fn say(&self, words: String) {
        self.tell(Said {
            words,
            trouble: false,
        });
    }

    /// Logs that the folder can't be used, and why, unless that's what was
    /// said last.
    fn trouble(&self, words: String) {
        self.tell(Said {
            words,
            trouble: true,
        });
    }

    /// Whether the last thing said was that the folder couldn't be used.
    fn in_trouble(&self) -> bool {
        self.said
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .trouble
    }

    /// Logs `now`, unless it's what the log was last told.
    fn tell(&self, now: Said) {
        let mut said = self
            .said
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *said != now {
            println!("{}", now.words);
            *said = now;
        }
    }

    /// Reads stock.toml and every item file under `stock/`.
    fn read(&self) -> Result<Read, String> {
        let root = self
            .folder
            .canonicalize()
            .map_err(|e| format!("{}: {e}", self.folder.display()))?;
        let stock = root.join(&self.config.catalogue.stock);
        let stock_toml = read_file(&root, &stock, STOCK_LIMIT)
            .map_err(|problem| format!("{}: {problem}", stock.display()))?
            .ok_or_else(|| {
                format!(
                    "{} is over {} KiB, which is more than a shop's list should ever need",
                    stock.display(),
                    STOCK_LIMIT / 1024
                )
            })?;
        let mut read = Read {
            stock_toml,
            items: Vec::new(),
            too_big: Vec::new(),
        };
        walk(&root, StockPath::FOLDER, 0, &mut read)?;
        read.items.sort();
        read.too_big.sort();
        Ok(read)
    }
}

/// Reads shop.toml from the shop folder, with its `${SHOP_…}` values filled
/// in from `lookup`, then the shop's status from SHOP_STATUS. A shop.toml
/// that can't be read or checked stops the service from starting.
pub fn open_config(
    folder: &Path,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<Config, String> {
    let path = folder.join("shop.toml");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("can't read {}: {e}", path.display()))?;
    let mut config = Config::open(&text, &lookup)
        .map_err(|problem| format!("{} needs fixing:\n{problem}", path.display()))?;
    if let Some(problem) = config.apply_settings(&lookup) {
        println!("{problem}");
    }
    Ok(config)
}

/// Collects the `.toml` files under `folder`, a path inside `root`. Links
/// are skipped, so nothing outside the shop folder is ever read.
fn walk(root: &Path, folder: &str, depth: usize, read: &mut Read) -> Result<(), String> {
    let here = folder
        .split('/')
        .fold(root.to_path_buf(), |at, part| at.join(part));
    let entries = match std::fs::read_dir(&here) {
        Ok(entries) => entries,
        // No item files yet: shop-tools makes the folder with the first one.
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("{}: {e}", here.display())),
    };
    for entry in entries {
        let entry = entry.map_err(|e| format!("{}: {e}", here.display()))?;
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let path = format!("{folder}/{name}");
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if depth < DEEPEST {
                walk(root, &path, depth + 1, read)?;
            }
        } else if kind.is_file() && name.ends_with(".toml") {
            match read_file(root, &entry.path(), ITEM_FILE_LIMIT) {
                Ok(Some(text)) => read.items.push((path, text)),
                Ok(None) => read.too_big.push(path),
                // Gone or unreadable this time, as when shop-tools is moving
                // it. shop-core reports an item with no file.
                Err(_) => {}
            }
        }
    }
    Ok(())
}

/// A file's text, or None when the file is over `limit` bytes. Its size is
/// checked first, so a huge file is never read into memory, and its real
/// place is checked to be inside `root`, in case of links.
fn read_file(root: &Path, path: &Path, limit: usize) -> Result<Option<String>, String> {
    let real = path.canonicalize().map_err(|e| e.to_string())?;
    if !real.starts_with(root) {
        return Err("it isn't inside the shop folder".to_string());
    }
    let size = std::fs::metadata(&real).map_err(|e| e.to_string())?.len();
    if size > limit as u64 {
        return Ok(None);
    }
    std::fs::read_to_string(&real)
        .map(Some)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fs;

    /// The sample shop in the repository (core/tests/sample-shop).
    pub fn sample_folder() -> PathBuf {
        PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../core/tests/sample-shop"
        ))
    }

    /// The sample shop's shop.toml, opened with nothing set in `.env`.
    pub fn sample_config() -> Config {
        open_config(&sample_folder(), |_| None).unwrap()
    }

    /// The sample shop as the page is sent it.
    pub fn sample() -> api::Shop {
        Shelf::open(sample_folder(), sample_config())
            .held()
            .unwrap()
            .shop
            .clone()
    }

    /// A copy of the sample shop, for a test to change.
    pub fn copy(name: &str) -> PathBuf {
        let to =
            std::env::temp_dir().join(format!("shop-orders-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&to);
        copy_all(&sample_folder(), &to);
        to
    }

    fn copy_all(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_all(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).unwrap();
            }
        }
    }

    fn names(shelf: &Shelf) -> Vec<String> {
        shelf
            .held()
            .unwrap()
            .shop
            .items
            .iter()
            .map(|item| item.name.clone())
            .collect()
    }

    const RAPIER: &str = "stock/arms/sample-rapier.toml";

    #[test]
    fn the_sample_shop_loads() {
        let shelf = Shelf::open(sample_folder(), sample_config());
        let held = shelf.held().unwrap();
        assert_eq!(held.shop.items.len(), 7);
        assert_eq!(held.shop.shop.name, "The Sample Shop");
        assert!(held.catalogue.problems.is_empty());
        assert_eq!(held.etag, format!("\"{}\"", held.shop.revision));
        assert!(held.json.contains("\"revision\":\""));
        // The floors, the market details and the file paths stay here.
        for private in ["min_price", "universalis", "stock/"] {
            assert!(!held.json.contains(private), "{private}");
        }
        // The shop's own details need no catalogue.
        assert_eq!(shelf.about().shop.name, "The Sample Shop");
        assert!(shelf.about().items.is_empty());
    }

    #[test]
    fn a_change_is_picked_up_and_nothing_else_is() {
        let folder = copy("reload");
        let shelf = Shelf::open(folder.clone(), sample_config());
        let before = shelf.held().unwrap();

        // Nothing has changed: the same catalogue stays.
        shelf.look(Duration::ZERO);
        assert!(Arc::ptr_eq(&before, &shelf.held().unwrap()));

        // A file nothing uses changes nothing either.
        fs::write(folder.join("stock/arms/notes.txt"), "not an item").unwrap();
        shelf.look(Duration::ZERO);
        assert!(Arc::ptr_eq(&before, &shelf.held().unwrap()));

        // shop-tools writes a new price.
        let text = fs::read_to_string(folder.join(RAPIER)).unwrap();
        fs::write(
            folder.join(RAPIER),
            text.replace("standard = 380_000", "standard = 390_000"),
        )
        .unwrap();
        shelf.look(Duration::ZERO);
        let after = shelf.held().unwrap();
        assert_ne!(before.shop.revision, after.shop.revision);
        assert_eq!(after.shop.items[0].standard, Some(390_000));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_broken_file_keeps_the_last_good_copy() {
        let folder = copy("broken-file");
        let shelf = Shelf::open(folder.clone(), sample_config());
        let good = fs::read_to_string(folder.join(RAPIER)).unwrap();

        fs::write(
            folder.join(RAPIER),
            good.replace("name = \"Sample Rapier\"", "name = "),
        )
        .unwrap();
        shelf.look(Duration::ZERO);
        let held = shelf.held().unwrap();
        // Still on show, as it last was, with "Ask" in place of its prices.
        // Everything else is as it was.
        assert_eq!(names(&shelf).len(), 7);
        let rapier = &held.shop.items[0];
        assert_eq!(rapier.name, "Sample Rapier");
        assert_eq!((rapier.standard, rapier.own_mats), (None, None));
        assert_eq!(held.shop.items[1].standard, Some(240_000));
        assert_eq!(held.catalogue.problems.len(), 1);

        // It stays that way while the file stays broken.
        shelf.look(Duration::ZERO);
        assert_eq!(shelf.held().unwrap().shop.items[0].standard, None);

        // Fixed: its prices are back.
        fs::write(folder.join(RAPIER), &good).unwrap();
        shelf.look(Duration::ZERO);
        assert_eq!(shelf.held().unwrap().shop.items[0].standard, Some(380_000));

        // A service that starts while the file is broken has no last good
        // copy, so the item stays out.
        fs::write(folder.join(RAPIER), "not = \"an item file\"").unwrap();
        let fresh = Shelf::open(folder.clone(), sample_config());
        assert_eq!(names(&fresh).len(), 6);
        assert!(!names(&fresh).contains(&"Sample Rapier".to_string()));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_broken_stock_list_keeps_the_last_good_catalogue() {
        let folder = copy("broken-stock");
        let shelf = Shelf::open(folder.clone(), sample_config());
        let before = shelf.held().unwrap();
        let good = fs::read_to_string(folder.join("stock.toml")).unwrap();

        fs::write(folder.join("stock.toml"), "[stock\nversion = 1").unwrap();
        shelf.look(Duration::ZERO);
        assert!(Arc::ptr_eq(&before, &shelf.held().unwrap()));

        // A service that starts with it has nothing to show until it's
        // fixed, and then picks it up by itself.
        let fresh = Shelf::open(folder.clone(), sample_config());
        assert!(fresh.held().is_none());
        fs::write(folder.join("stock.toml"), &good).unwrap();
        fresh.look(Duration::ZERO);
        assert_eq!(names(&fresh).len(), 7);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_log_says_when_the_folder_is_put_right() {
        let folder = copy("put-right");
        let shelf = Shelf::open(folder.clone(), sample_config());
        let said = || shelf.said.lock().unwrap().clone();
        let loaded = said();
        assert!(loaded.words.starts_with("Loaded the shop from "));
        assert!(!loaded.trouble);
        // Nothing has changed, so there's nothing to say.
        shelf.look(Duration::ZERO);
        assert_eq!(said(), loaded);

        let stock = folder.join("stock.toml");
        let good = fs::read_to_string(&stock).unwrap();
        fs::write(&stock, "[stock\nversion = 1").unwrap();
        shelf.look(Duration::ZERO);
        let broken = said();
        assert!(broken.words.contains("needs fixing"), "{broken:?}");
        assert!(broken.trouble);

        // Put right, the shop is the one already held. The log says so,
        // once.
        fs::write(&stock, &good).unwrap();
        shelf.look(Duration::ZERO);
        let right = said();
        assert!(right.words.contains("can be used again"), "{right:?}");
        assert!(right.words.contains("7 item(s) on sale"), "{right:?}");
        assert!(!right.trouble);
        shelf.look(Duration::ZERO);
        assert_eq!(said(), right);

        // The same mistake again is new trouble, so it's logged again.
        fs::write(&stock, "[stock\nversion = 1").unwrap();
        shelf.look(Duration::ZERO);
        assert_eq!(said(), broken);

        // A folder that can't be read is put right the same way.
        fs::remove_file(&stock).unwrap();
        shelf.look(Duration::ZERO);
        let unread = said();
        assert!(unread.words.starts_with("Can't read the shop folder"));
        assert!(unread.trouble);
        fs::write(&stock, &good).unwrap();
        shelf.look(Duration::ZERO);
        assert_eq!(said(), right);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_stock_list_caught_half_way_through_a_copy_is_never_used() {
        let folder = copy("half-copied");
        let shelf = Shelf::open(folder.clone(), sample_config());
        let before = shelf.held().unwrap();
        let good = fs::read_to_string(folder.join("stock.toml")).unwrap();
        // The new list has the Rapier off sale. Half of it is on disk when
        // the service looks, and the rest lands before it looks again.
        let new = good.replacen("enabled = true", "enabled = false", 1);
        let half = &new[..new.len() / 2];
        fs::write(folder.join("stock.toml"), half).unwrap();
        let landing = {
            let (path, new) = (folder.join("stock.toml"), new.clone());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                fs::write(path, new).unwrap();
            })
        };
        shelf.look(Duration::from_millis(400));
        landing.join().unwrap();
        // The two reads disagreed, so nothing was taken up, half or whole.
        assert!(Arc::ptr_eq(&before, &shelf.held().unwrap()));

        // The next look finds it settled, and uses it.
        shelf.look(Duration::from_millis(50));
        assert_eq!(names(&shelf).len(), 6);
        assert!(!names(&shelf).contains(&"Sample Rapier".to_string()));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_moved_to_another_folder_keeps_its_item() {
        let folder = copy("moved");
        let shelf = Shelf::open(folder.clone(), sample_config());
        // The Rapier's category changes, and shop-tools moves its file.
        let stock = fs::read_to_string(folder.join("stock.toml")).unwrap();
        fs::write(
            folder.join("stock.toml"),
            stock.replacen("category = \"arms\"", "category = \"tools\"", 1),
        )
        .unwrap();
        fs::rename(
            folder.join(RAPIER),
            folder.join("stock/tools/sample-rapier.toml"),
        )
        .unwrap();
        shelf.look(Duration::ZERO);
        let held = shelf.held().unwrap();
        assert_eq!(names(&shelf).len(), 7);
        assert_eq!(held.shop.items[0].name, "Sample Rapier");
        assert_eq!(held.shop.items[0].category, "tools");
        assert_eq!(held.shop.items[0].standard, Some(380_000));
        assert!(held.catalogue.problems.is_empty());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn nothing_outside_the_folder_is_read() {
        let folder = copy("links");
        let outside = copy("links-outside");
        // Too big to be an item file, and never read.
        fs::write(
            folder.join("stock/arms/huge.toml"),
            "#".repeat(ITEM_FILE_LIMIT + 1),
        )
        .unwrap();
        #[cfg(unix)]
        {
            // A link to another shop's Rapier, at twice the price, and a
            // link to its whole folder of tools.
            let theirs = fs::read_to_string(outside.join(RAPIER)).unwrap();
            fs::write(
                outside.join(RAPIER),
                theirs
                    .replace("id = 900001", "id = 900010")
                    .replace("Sample Rapier", "Their Rapier"),
            )
            .unwrap();
            std::os::unix::fs::symlink(outside.join(RAPIER), folder.join("stock/arms/link.toml"))
                .unwrap();
            std::os::unix::fs::symlink(outside.join("stock/tools"), folder.join("stock/elsewhere"))
                .unwrap();
        }
        let shelf = Shelf::open(folder.clone(), sample_config());
        let held = shelf.held().unwrap();
        assert_eq!(held.shop.items.len(), 7);
        assert_eq!(held.catalogue.problems.len(), 1);
        assert_eq!(
            held.catalogue.problems[0].path.as_deref(),
            Some("stock/arms/huge.toml")
        );
        assert!(
            held.catalogue.unused.is_empty(),
            "{:?}",
            held.catalogue.unused
        );

        // A stock list that's a link out of the folder isn't read at all.
        #[cfg(unix)]
        {
            fs::remove_file(folder.join("stock.toml")).unwrap();
            std::os::unix::fs::symlink(outside.join("stock.toml"), folder.join("stock.toml"))
                .unwrap();
            assert!(
                Shelf::open(folder.clone(), sample_config())
                    .held()
                    .is_none()
            );
        }
        fs::remove_dir_all(folder).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn a_shop_toml_that_cannot_be_used_stops_the_service() {
        let folder = copy("config");
        // Its ${SHOP_…} values come from the lookup, and SHOP_STATUS with
        // them.
        let config = open_config(&folder, |name| match name {
            "SHOP_DISCORD" => Some("mira.ashwood".to_string()),
            "SHOP_STATUS" => Some("busy".to_string()),
            _ => None,
        })
        .unwrap();
        assert_eq!(config.contact.discord.as_deref(), Some("mira.ashwood"));
        assert_eq!(config.shop.status, api::Status::Busy);

        let shop_toml = folder.join("shop.toml");
        let good = fs::read_to_string(&shop_toml).unwrap();
        fs::write(&shop_toml, good.replace("since = 2026", "since = 26")).unwrap();
        let problem = open_config(&folder, |_| None).unwrap_err();
        assert!(
            problem.contains("needs fixing") && problem.contains("since"),
            "{problem}"
        );
        fs::remove_file(&shop_toml).unwrap();
        assert!(
            open_config(&folder, |_| None)
                .unwrap_err()
                .contains("can't read")
        );
        fs::remove_dir_all(folder).unwrap();
    }
}
