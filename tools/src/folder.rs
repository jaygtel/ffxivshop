//! The shop folder on disk: reading it, and writing item files into it
//! safely.
//!
//! shop-core checks the folder's files but never opens one, so this is where
//! shop-tools reads them. It reads only shop.toml, the stock list it names,
//! and the `.toml` files under `stock/`, and never follows a link, so nothing
//! outside the folder is ever read.
//!
//! shop-tools is the only thing that writes item files, and two of its runs
//! can meet: the prices service's, and one started by hand. So every run
//! that writes takes the folder's lock first. A new copy of a file is
//! written beside it under another name and then renamed into place, so the
//! orders service never reads half a file. And as a quick fix by hand takes
//! no lock, a file that changed between being read and being replaced is
//! left alone, with a warning.

use shop_core::catalogue::{self, Catalogue, Files, ITEM_FILE_LIMIT, STOCK_LIMIT};
use shop_core::config::Config;
use shop_core::ids::StockPath;
use shop_core::vars;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The lock file's name. It starts with a dot and isn't a `.toml` file, so
/// nothing that reads the folder takes it for part of the shop.
const LOCK: &str = ".shop-tools.lock";

/// A lock this old was left behind by a run that was stopped part way, as a
/// run takes seconds or a few minutes. The next run takes it over.
const STALE_AFTER: Duration = Duration::from_secs(15 * 60);

/// How deep under `stock/` item files are looked for. They sit one folder
/// down, in their category's folder.
const DEEPEST: usize = 4;

pub struct Folder {
    pub root: PathBuf,
}

/// The folder's files as they were read.
pub struct Contents {
    pub config: Config,
    /// The stock list's name in the folder, from shop.toml's `[catalogue]`.
    pub stock_name: String,
    pub stock_toml: String,
    /// Each item file's path in the folder, with `/` between its parts, and
    /// its text.
    pub items: Vec<(String, String)>,
    /// Item files too big to read, by path.
    pub too_big: Vec<String>,
}

impl Contents {
    /// The folder put together and checked, exactly as the orders service
    /// does it.
    pub fn catalogue(&self) -> Result<Catalogue, String> {
        Catalogue::assemble(
            self.config.clone(),
            &Files {
                stock_toml: &self.stock_toml,
                items: &self.items,
                too_big: &self.too_big,
            },
            None,
        )
        .map_err(|problem| format!("{} needs fixing:\n{problem}", self.stock_name))
    }

    /// The text of the item file at `path`, as it was read.
    #[cfg(test)]
    pub fn text_of(&self, path: &str) -> Option<&str> {
        self.items
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, text)| text.as_str())
    }
}

/// The folder's lock, held by one run that writes. It's given up when this
/// is dropped.
pub struct Lock {
    path: PathBuf,
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl Folder {
    pub fn new(root: impl Into<PathBuf>) -> Folder {
        Folder { root: root.into() }
    }

    fn at(&self, path: &str) -> PathBuf {
        path.split('/')
            .fold(self.root.clone(), |at, part| at.join(part))
    }

    /// Reads shop.toml, the stock list and every item file.
    pub fn read(&self) -> Result<Contents, String> {
        let shop_toml = self.root.join("shop.toml");
        let text = fs::read_to_string(&shop_toml)
            .map_err(|e| format!("Couldn't read {}: {e}", shop_toml.display()))?;
        // shop-tools only needs the world and the pricing rule from shop.toml,
        // but it opens the file the way every program does, so a mistake in it
        // is reported the same everywhere.
        let config = Config::open(&text, |name| {
            vars::setting(name, |name| std::env::var(name).ok(), &[])
        })
        .map_err(|problem| format!("{} needs fixing:\n{problem}", shop_toml.display()))?;

        let stock_name = config.catalogue.stock.clone();
        let stock_path = self.at(&stock_name);
        let stock_toml = read_file(&stock_path, STOCK_LIMIT)
            .map_err(|problem| format!("Couldn't read {}: {problem}", stock_path.display()))?
            .ok_or_else(|| {
                format!(
                    "{} is over {} KiB, which is more than a shop's list should ever need",
                    stock_path.display(),
                    STOCK_LIMIT / 1024
                )
            })?;

        let mut items = Vec::new();
        let mut too_big = Vec::new();
        self.walk(StockPath::FOLDER, 0, &mut items, &mut too_big)?;
        items.sort();
        too_big.sort();
        Ok(Contents {
            config,
            stock_name,
            stock_toml,
            items,
            too_big,
        })
    }

    /// Collects the `.toml` files under `folder`. Links are skipped, whether
    /// they're to files or folders, so the walk never leaves the shop folder.
    fn walk(
        &self,
        folder: &str,
        depth: usize,
        items: &mut Vec<(String, String)>,
        too_big: &mut Vec<String>,
    ) -> Result<(), String> {
        let here = self.at(folder);
        let entries = match fs::read_dir(&here) {
            Ok(entries) => entries,
            // No item files yet: `fill` makes the folder with the first one.
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("Couldn't read {}: {e}", here.display())),
        };
        for entry in entries {
            let entry = entry.map_err(|e| format!("Couldn't read {}: {e}", here.display()))?;
            let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            let path = format!("{folder}/{name}");
            let kind = entry
                .file_type()
                .map_err(|e| format!("Couldn't read {}: {e}", entry.path().display()))?;
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                if depth < DEEPEST {
                    self.walk(&path, depth + 1, items, too_big)?;
                }
            } else if kind.is_file() && name.ends_with(".toml") {
                match read_file(&entry.path(), ITEM_FILE_LIMIT) {
                    Ok(Some(text)) => items.push((path, text)),
                    Ok(None) => too_big.push(path),
                    Err(problem) => {
                        return Err(format!(
                            "Couldn't read {}: {problem}",
                            entry.path().display()
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// Takes the folder's lock, for a run that writes. The error says another
    /// run has it.
    pub fn lock(&self) -> Result<Lock, String> {
        let path = self.root.join(LOCK);
        for attempt in 0..2 {
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(_) => return Ok(Lock { path }),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    let age = fs::metadata(&path)
                        .and_then(|file| file.modified())
                        .ok()
                        .and_then(|written| SystemTime::now().duration_since(written).ok());
                    if attempt == 0 && age.is_some_and(|age| age > STALE_AFTER) {
                        eprintln!(
                            "Taking over {}: it was left behind by a run that was stopped part way.",
                            path.display()
                        );
                        let _ = fs::remove_file(&path);
                        continue;
                    }
                    return Err(format!(
                        "Another shop-tools run is writing to {} ({} is there). Try again when it has finished.",
                        self.root.display(),
                        path.display()
                    ));
                }
                Err(e) => return Err(format!("Couldn't write {}: {e}", path.display())),
            }
        }
        Err(format!("Couldn't take {}", path.display()))
    }

    /// Writes a file that isn't there yet. It never replaces one.
    pub fn write_new(&self, path: &str, text: &str) -> Result<(), String> {
        let to = self.at(path);
        if to.exists() {
            return Err(format!(
                "{} is already there, and it isn't replaced",
                to.display()
            ));
        }
        self.write_then_rename(&to, text)
    }

    /// Replaces the file at `path`, which read as `seen`, with `text`. If the
    /// file has changed since it was read, it's left as it is and the answer
    /// is false: someone has edited it by hand meanwhile, and the next run
    /// starts from their version.
    pub fn replace(&self, path: &str, seen: &str, text: &str) -> Result<bool, String> {
        let to = self.at(path);
        let now =
            fs::read_to_string(&to).map_err(|e| format!("Couldn't read {}: {e}", to.display()))?;
        if catalogue::content_hash(&now) != catalogue::content_hash(seen) {
            return Ok(false);
        }
        self.write_then_rename(&to, text)?;
        Ok(true)
    }

    /// The whole file goes under a temporary name beside its place, then is
    /// renamed into it, so nothing ever reads half a file.
    fn write_then_rename(&self, to: &Path, text: &str) -> Result<(), String> {
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder)
                .map_err(|e| format!("Couldn't create {}: {e}", folder.display()))?;
        }
        let mut temporary = to.as_os_str().to_owned();
        temporary.push(".new");
        let temporary = PathBuf::from(temporary);
        fs::write(&temporary, text)
            .map_err(|e| format!("Couldn't write {}: {e}", temporary.display()))?;
        fs::rename(&temporary, to).map_err(|e| format!("Couldn't write {}: {e}", to.display()))
    }

    /// Moves an item file to where it belongs now, such as its new category's
    /// folder. It never replaces a file that's already there.
    pub fn move_file(&self, from: &str, to: &str) -> Result<(), String> {
        let (from, to) = (self.at(from), self.at(to));
        if to.exists() {
            return Err(format!(
                "{} should move to {}, but a file is already there",
                from.display(),
                to.display()
            ));
        }
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder)
                .map_err(|e| format!("Couldn't create {}: {e}", folder.display()))?;
        }
        fs::rename(&from, &to)
            .map_err(|e| format!("Couldn't move {} to {}: {e}", from.display(), to.display()))
    }
}

/// A file's text, or None when the file is over `limit` bytes. Its size is
/// checked first, so a huge file is never read into memory.
fn read_file(path: &Path, limit: usize) -> Result<Option<String>, String> {
    let size = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if size.file_type().is_symlink() {
        return Err("it's a link, and only real files in the folder are read".to_string());
    }
    if size.len() > limit as u64 {
        return Ok(None);
    }
    fs::read_to_string(path)
        .map(Some)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A fresh folder for one test, under the system's temporary folder.
    pub fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("shop-tools-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A copy of shop-core's sample shop, for a test to change.
    pub fn sample(name: &str) -> Folder {
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/sample-shop");
        let to = scratch(name);
        copy_all(&from, &to);
        Folder::new(to)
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

    #[test]
    fn the_sample_shop_reads_from_disk() {
        let folder = sample("reads");
        let contents = folder.read().unwrap();
        assert_eq!(contents.stock_name, "stock.toml");
        assert_eq!(contents.items.len(), 8);
        assert!(contents.too_big.is_empty());
        assert_eq!(contents.items[0].0, "stock/accessories/sample-ring.toml");
        let catalogue = contents.catalogue().unwrap();
        assert_eq!(catalogue.items.len(), 7);
        assert!(catalogue.problems.is_empty());
        // The sample shop.toml is a sample shop, so its examples are filled in.
        assert_eq!(catalogue.config.location.world, "Cerberus");
        fs::remove_dir_all(&folder.root).unwrap();
    }

    #[test]
    fn only_real_toml_files_inside_the_folder_are_read() {
        let folder = sample("inside");
        let stock = folder.root.join("stock");
        fs::write(stock.join("arms/notes.txt"), "not an item").unwrap();
        fs::write(stock.join("arms/sample-rapier.toml.new"), "half a file").unwrap();
        fs::write(
            stock.join("arms/huge.toml"),
            "#".repeat(ITEM_FILE_LIMIT + 1),
        )
        .unwrap();
        #[cfg(unix)]
        {
            let outside = scratch("inside-elsewhere");
            fs::write(
                outside.join("secret.toml"),
                "[item]\nid = 1\nname = \"x\"\n",
            )
            .unwrap();
            std::os::unix::fs::symlink(outside.join("secret.toml"), stock.join("arms/link.toml"))
                .unwrap();
            std::os::unix::fs::symlink(&outside, stock.join("elsewhere")).unwrap();
        }
        let contents = folder.read().unwrap();
        assert_eq!(contents.items.len(), 8);
        assert_eq!(contents.too_big, ["stock/arms/huge.toml"]);
        fs::remove_dir_all(&folder.root).unwrap();
    }

    #[test]
    fn one_run_writes_at_a_time() {
        let folder = sample("lock");
        let first = folder.lock().unwrap();
        let second = folder.lock().err().unwrap();
        assert!(second.contains("Another shop-tools run"), "{second}");
        drop(first);
        assert!(!folder.root.join(LOCK).exists());
        drop(folder.lock().unwrap());
        fs::remove_dir_all(&folder.root).unwrap();
    }

    #[test]
    fn a_file_changed_by_hand_is_left_alone() {
        let folder = sample("replace");
        let path = "stock/arms/sample-rapier.toml";
        let seen = folder.read().unwrap().text_of(path).unwrap().to_string();

        assert!(folder.replace(path, &seen, "first\n").unwrap());
        assert_eq!(fs::read_to_string(folder.at(path)).unwrap(), "first\n");
        assert!(!folder.at(&format!("{path}.new")).exists());

        // Changed since it was read: not replaced.
        assert!(!folder.replace(path, &seen, "second\n").unwrap());
        assert_eq!(fs::read_to_string(folder.at(path)).unwrap(), "first\n");

        // New files and moves never replace anything either.
        assert!(folder.write_new(path, "third\n").is_err());
        folder.write_new("stock/tools/new.toml", "new\n").unwrap();
        assert!(folder.move_file(path, "stock/tools/new.toml").is_err());
        folder
            .move_file(path, "stock/housing/sample-rapier.toml")
            .unwrap();
        assert!(!folder.at(path).exists());
        fs::remove_dir_all(&folder.root).unwrap();
    }
}
