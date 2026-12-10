//! What the game knows about items: names, icons, item levels, who can wear
//! what, whether an item comes in high quality, how far it stacks, and its
//! recipe. `find`, `fill`, `check`, `migrate` and `prices` all read it from
//! here.
//!
//! The data comes from FFXIV Teamcraft's game-data files and Asvel's Eorzea
//! Database ID list. Each file is downloaded once and kept in
//! shop-tools-cache inside the Cargo target directory; `--refresh` downloads
//! them again, which is worth doing after a game patch.

use serde::Deserialize;
use shop_core::api::{CRAFTERS, LodestoneId};
use shop_core::ids::CategoryKey;
use shop_core::stock::Category;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs};

const TEAMCRAFT: &str = "https://raw.githubusercontent.com/ffxiv-teamcraft/ffxiv-teamcraft/staging/libs/data/src/lib/json/";
const LODESTONE_IDS: &str =
    "https://raw.githubusercontent.com/Asvel/ffxiv-lodestone-item-id/master/lodestone-item-id.txt";

#[derive(Deserialize)]
struct Names {
    #[serde(default)]
    en: String,
}

#[derive(Deserialize)]
struct Equip {
    level: u16,
    #[serde(default)]
    jobs: Vec<String>,
}

/// What one craft needs and makes.
#[derive(Debug, Clone, PartialEq)]
pub struct Recipe {
    /// How many one craft makes.
    pub yields: u64,
    /// Each material's item ID and how many one craft needs, crystals
    /// included.
    pub materials: Vec<(u32, u64)>,
}

#[derive(Default)]
pub struct Game {
    pub names: HashMap<u32, String>,
    by_name: HashMap<String, Vec<u32>>,
    lodestone: Vec<String>,
    icons: HashMap<u32, u32>,
    ilvls: HashMap<u32, u16>,
    equipment: HashMap<u32, (u16, Vec<String>)>,
    ui_category: HashMap<u32, u32>,
    ui_names: HashMap<u32, String>,
    /// The items the game makes in high quality.
    hq: HashSet<u32>,
    stacks: HashMap<u32, u32>,
    pub recipes: HashMap<u32, Recipe>,
}

/// Everything the game says about one item, ready to write into its file.
#[derive(Debug, Clone, PartialEq)]
pub struct Details {
    pub id: u32,
    pub name: String,
    pub lodestone: Option<LodestoneId>,
    pub icon: Option<u32>,
    pub ilvl: Option<u16>,
    pub level: Option<u16>,
    pub jobs: Option<String>,
    /// The game's own name for the kind of item, such as "Rapier Arm".
    pub kind: String,
    /// The game's number for that kind, for suggesting a category.
    pub ui_category: u32,
    /// Sold in high quality: the game makes an HQ version.
    pub hq: bool,
    /// The game's stack size: above 1 means it stacks.
    pub stack: u32,
    /// How many one craft makes.
    pub yields: u32,
}

impl Game {
    pub fn load(refresh: bool) -> Result<Game, String> {
        let agent = http_agent();
        let get = |file: &str, url: &str| fetch_cached(&agent, file, url, refresh);
        let teamcraft = |file: &str| get(file, &format!("{TEAMCRAFT}{file}"));

        let names: HashMap<String, Names> = parse("items.json", &teamcraft("items.json")?)?;
        let icons: HashMap<String, String> =
            parse("item-icons.json", &teamcraft("item-icons.json")?)?;
        let ilvls: HashMap<String, u16> = parse("ilvls.json", &teamcraft("ilvls.json")?)?;
        let equipment: HashMap<String, Equip> =
            parse("equipment.json", &teamcraft("equipment.json")?)?;
        let ui_category: HashMap<String, u32> =
            parse("ui-categories.json", &teamcraft("ui-categories.json")?)?;
        let ui_names: HashMap<String, Names> =
            parse("item-category.json", &teamcraft("item-category.json")?)?;
        let hq: HashMap<String, u8> = parse("hq-flags.json", &teamcraft("hq-flags.json")?)?;
        let stacks: HashMap<String, u32> =
            parse("stack-sizes.json", &teamcraft("stack-sizes.json")?)?;
        let recipes = read_recipes(&teamcraft("recipes.json")?)?;
        let lodestone = get("lodestone-item-id.txt", LODESTONE_IDS)?;

        fn ids<V>(map: HashMap<String, V>) -> HashMap<u32, V> {
            map.into_iter()
                .filter_map(|(k, v)| k.parse().ok().map(|id| (id, v)))
                .collect()
        }

        let names: HashMap<u32, String> = ids(names)
            .into_iter()
            .map(|(id, n): (u32, Names)| (id, n.en))
            .filter(|(_, name)| !name.trim().is_empty())
            .collect();
        Ok(Game {
            by_name: by_name(&names),
            names,
            lodestone: lodestone.lines().map(|l| l.trim().to_string()).collect(),
            icons: ids(icons)
                .into_iter()
                .filter_map(|(id, path): (u32, String)| icon_number(&path).map(|icon| (id, icon)))
                .collect(),
            ilvls: ids(ilvls),
            equipment: ids(equipment)
                .into_iter()
                .map(|(id, equip): (u32, Equip)| (id, (equip.level, equip.jobs)))
                .collect(),
            ui_category: ids(ui_category),
            ui_names: ids(ui_names)
                .into_iter()
                .map(|(id, n): (u32, Names)| (id, n.en))
                .collect(),
            hq: ids(hq)
                .into_iter()
                .filter(|(_, flag)| *flag != 0)
                .map(|(id, _)| id)
                .collect(),
            stacks: ids(stacks),
            recipes,
        })
    }

    /// The item's Eorzea Database ID, if Asvel's list has one that passes the
    /// check the orders service makes when it reads an item file
    /// (shop-core's `LodestoneId`). A line that fails it isn't an ID, so it's
    /// never written into a file.
    fn lodestone_id(&self, id: u32) -> Option<LodestoneId> {
        let line = self.lodestone.get(id.checked_sub(1)? as usize)?;
        LodestoneId::try_from(line.clone()).ok()
    }

    /// The best item for a name: prefer ones listed in the Eorzea Database,
    /// then the newest.
    pub fn by_exact_name(&self, name: &str) -> Option<(u32, usize)> {
        let ids = self.by_name.get(&normalise(name))?;
        let best = ids
            .iter()
            .copied()
            .max_by_key(|id| (self.lodestone_id(*id).is_some(), *id))?;
        Some((best, ids.len()))
    }

    pub fn search(&self, words: &str) -> Vec<u32> {
        let wanted: Vec<String> = normalise(words)
            .split_whitespace()
            .map(String::from)
            .collect();
        let mut hits: Vec<u32> = self
            .names
            .iter()
            .filter(|(_, name)| {
                let name = normalise(name);
                wanted.iter().all(|w| name.contains(w.as_str()))
            })
            .map(|(id, _)| *id)
            .collect();
        let exact = normalise(words);
        hits.sort_by_key(|id| {
            let name = normalise(&self.names[id]);
            (
                name != exact,
                !name.starts_with(&exact),
                name.len(),
                u32::MAX - id,
            )
        });
        hits
    }

    /// The item's details. None when the game has no item with this ID.
    pub fn details(&self, id: u32) -> Option<Details> {
        let name = self.names.get(&id)?.clone();
        let equip = self.equipment.get(&id);
        let ui = self.ui_category.get(&id).copied().unwrap_or(0);
        Some(Details {
            id,
            name,
            lodestone: self.lodestone_id(id),
            icon: self.icons.get(&id).copied(),
            // The game only shows item level on gear.
            ilvl: equip.and_then(|_| self.ilvls.get(&id).copied()),
            level: equip.map(|(level, _)| *level),
            jobs: equip.and_then(|(_, jobs)| jobs_label(jobs)),
            kind: self.ui_names.get(&ui).cloned().unwrap_or_default(),
            ui_category: ui,
            hq: self.hq.contains(&id),
            stack: self.stacks.get(&id).copied().unwrap_or(1).max(1),
            yields: self
                .recipes
                .get(&id)
                .map_or(1, |recipe| u32::try_from(recipe.yields).unwrap_or(1).max(1)),
        })
    }

    /// An item's name, for a message about one of an item's materials.
    pub fn name(&self, id: u32) -> String {
        self.names
            .get(&id)
            .filter(|name| !name.is_empty())
            .cloned()
            .unwrap_or_else(|| format!("item {id}"))
    }
}

fn by_name(names: &HashMap<u32, String>) -> HashMap<String, Vec<u32>> {
    let mut by_name: HashMap<String, Vec<u32>> = HashMap::new();
    for (id, name) in names {
        by_name.entry(normalise(name)).or_default().push(*id);
    }
    by_name
}

/// Teamcraft's recipes.json, by the item each makes.
fn read_recipes(text: &str) -> Result<HashMap<u32, Recipe>, String> {
    // IDs are signed because Island Sanctuary's buildings are in the file
    // with negative ones. Only real items are kept.
    #[derive(Deserialize)]
    struct Row {
        result: i64,
        #[serde(default = "one")]
        yields: u64,
        #[serde(default)]
        ingredients: Vec<Ingredient>,
    }
    #[derive(Deserialize)]
    struct Ingredient {
        id: i64,
        amount: u64,
    }
    fn one() -> u64 {
        1
    }

    let rows: Vec<Row> = parse("recipes.json", text)?;
    let mut recipes = HashMap::new();
    for row in rows {
        let Ok(result) = u32::try_from(row.result) else {
            continue;
        };
        // Every item in the shop so far has one recipe. If one ever has more,
        // the first is used.
        recipes.entry(result).or_insert_with(|| Recipe {
            yields: row.yields.max(1),
            materials: row
                .ingredients
                .iter()
                .filter(|ingredient| ingredient.amount > 0)
                .filter_map(|ingredient| {
                    u32::try_from(ingredient.id)
                        .ok()
                        .map(|id| (id, ingredient.amount))
                })
                .collect(),
        });
    }
    Ok(recipes)
}

pub fn http_agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig};
    ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(180)))
        .user_agent("ffxiv-shop shop-tools")
        .build()
        .into()
}

/// Downloads are kept with the build output, so they survive between runs:
/// in $CARGO_TARGET_DIR if it's set (as in the dev container), else ./target.
fn cache_dir() -> PathBuf {
    let target = env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../target"));
    target.join("shop-tools-cache")
}

fn fetch_cached(
    agent: &ureq::Agent,
    file: &str,
    url: &str,
    refresh: bool,
) -> Result<String, String> {
    let dir = cache_dir();
    let path = dir.join(file);
    if !refresh && let Ok(text) = fs::read_to_string(&path) {
        return Ok(text);
    }
    eprintln!("Downloading {file}...");
    let text = agent
        .get(url)
        .call()
        .and_then(|mut response| {
            response
                .body_mut()
                .with_config()
                .limit(200 * 1024 * 1024)
                .read_to_string()
        })
        .map_err(|e| format!("Couldn't download {url}: {e}"))?;
    fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    fs::write(&path, &text).map_err(|e| format!("Couldn't save {}: {e}", path.display()))?;
    Ok(text)
}

fn parse<T: serde::de::DeserializeOwned>(file: &str, text: &str) -> Result<T, String> {
    serde_json::from_str(text).map_err(|e| {
        format!("{file} isn't in the expected format ({e}). Try again with --refresh.")
    })
}

/// "/api/asset?path=ui/icon/065000/065002_hr1.tex&format=png" → 65002
fn icon_number(path: &str) -> Option<u32> {
    let file = path.split("ui/icon/").nth(1)?.split('/').nth(1)?;
    file.split(['_', '.']).next()?.parse().ok()
}

/// Lowercase with straight apostrophes, so "Lover’s" finds "Lover's".
fn normalise(text: &str) -> String {
    text.trim()
        .to_lowercase()
        .replace(['\u{2019}', '\u{2018}'], "'")
}

const BASE_CLASSES: [&str; 9] = [
    "GLA", "PGL", "MRD", "LNC", "ARC", "CNJ", "THM", "ACN", "ROG",
];
// Both come from shop-core's CRAFTERS, so shop-tools and the page share one
// job list. It lists the eight Disciples of the Hand first, then the three
// Disciples of the Land.
const HAND: [&str; 8] = job_abbreviations(0);
const LAND: [&str; 3] = job_abbreviations(HAND.len());

/// `N` job abbreviations from CRAFTERS, starting with the one at `from`.
const fn job_abbreviations<const N: usize>(from: usize) -> [&'static str; N] {
    let mut out = [""; N];
    let mut i = 0;
    while i < N {
        out[i] = CRAFTERS[from + i].0;
        i += 1;
    }
    out
}

/// ["GLA","MRD","PLD","WAR","DRK","GNB"] → "PLD WAR DRK GNB"
fn jobs_label(jobs: &[String]) -> Option<String> {
    if jobs.is_empty() {
        return None;
    }
    let set: HashSet<&str> = jobs.iter().map(String::as_str).collect();
    if set.contains("ADV") {
        return Some("All classes".into());
    }
    if set.len() == HAND.len() && HAND.iter().all(|j| set.contains(j)) {
        return Some("Disciples of the Hand".into());
    }
    if set.len() == LAND.len() && LAND.iter().all(|j| set.contains(j)) {
        return Some("Disciples of the Land".into());
    }
    let has_jobs = jobs.iter().any(|j| !BASE_CLASSES.contains(&j.as_str()));
    let shown: Vec<&str> = jobs
        .iter()
        .map(String::as_str)
        .filter(|j| !(has_jobs && BASE_CLASSES.contains(j)))
        .collect();
    Some(shown.join(" "))
}

/// Maps the game's kind of item to one of shop-core's default category keys
/// (`stock::Category::defaults`).
fn default_category(ui_category: u32) -> &'static str {
    match ui_category {
        1..=11 | 84 | 87..=89 | 96..=98 | 105..=111 | 113 => "arms",
        12..=33 | 99 => "tools",
        34..=39 => "armor",
        40..=43 => "accessories",
        44 | 46 => "consumables",
        45 | 47..=56 => "materials",
        57 | 65..=80 | 82 | 95 => "housing",
        _ => "other",
    }
}

/// The category to suggest for a new item: the default one for its kind, but
/// only when the shop has a category with that key. Suggesting a key the
/// shop doesn't have would only give an entry stock.toml refuses.
pub fn suggest_category(ui_category: u32, shop: &[Category]) -> Option<&CategoryKey> {
    let key = default_category(ui_category);
    shop.iter()
        .map(|category| &category.key)
        .find(|have| have.as_str() == key)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A few items as the game describes them, for the other modules' tests:
    /// the Rapier with its real recipe, a gemdraught made 3 at a time, and a
    /// housing item with no HQ version.
    pub fn game() -> Game {
        let names: HashMap<u32, String> = [
            (49263, "Courtly Lover's Rapier"),
            (49234, "Grade 4 Gemdraught of Strength"),
            (51271, "Semicircular Outdoor Stage"),
            (49215, "Rose Garnet"),
            (49214, "Double Duraluminum Ingot"),
            (44001, "Ra'Kaznar Ingot"),
            (49221, "Grade 4 Gemsap of Intelligence"),
            (46246, "Levinchrome Aethersand"),
            (16, "Wind Cluster"),
            (14, "Fire Cluster"),
        ]
        .into_iter()
        .map(|(id, name)| (id, name.to_string()))
        .collect();
        let mut lodestone = vec![String::new(); 51271];
        lodestone[49263 - 1] = "6246afd2ba5".into();
        lodestone[49234 - 1] = "29ed6727b55".into();
        // Not an ID: eleven characters, but not hex digits.
        lodestone[51271 - 1] = "not-an-id!!".into();
        Game {
            by_name: by_name(&names),
            names,
            lodestone,
            icons: HashMap::from([(49263, 36880), (49234, 20710), (51271, 52611)]),
            ilvls: HashMap::from([(49263, 770), (49234, 730)]),
            equipment: HashMap::from([(49263, (100, vec!["RDM".to_string()]))]),
            ui_category: HashMap::from([(49263, 97), (49234, 44), (51271, 57)]),
            ui_names: HashMap::from([
                (97, "Rapier Arm".to_string()),
                (44, "Medicine".to_string()),
                (57, "Outdoor Furnishing".to_string()),
            ]),
            hq: HashSet::from([49263, 49234]),
            stacks: HashMap::from([(49263, 1), (49234, 999), (51271, 1)]),
            recipes: HashMap::from([
                (
                    49263,
                    Recipe {
                        yields: 1,
                        materials: vec![
                            (49215, 3),
                            (49214, 2),
                            (44001, 1),
                            (49221, 2),
                            (46246, 2),
                            (16, 3),
                            (14, 3),
                        ],
                    },
                ),
                (
                    49234,
                    Recipe {
                        yields: 3,
                        materials: vec![(49221, 1), (14, 2)],
                    },
                ),
            ]),
        }
    }

    #[test]
    fn icon_numbers() {
        assert_eq!(
            icon_number("/api/asset?path=ui/icon/065000/065002_hr1.tex&format=png"),
            Some(65002)
        );
        assert_eq!(icon_number("ui/icon/031000/031234.tex"), Some(31234));
        assert_eq!(icon_number("nope"), None);
    }

    #[test]
    fn job_labels() {
        let label =
            |jobs: &[&str]| jobs_label(&jobs.iter().map(|j| j.to_string()).collect::<Vec<_>>());
        assert_eq!(
            label(&["GLA", "MRD", "PLD", "WAR", "DRK", "GNB"]).unwrap(),
            "PLD WAR DRK GNB"
        );
        assert_eq!(label(&["ARC", "BRD"]).unwrap(), "BRD");
        assert_eq!(label(&["ACN"]).unwrap(), "ACN");
        assert_eq!(label(&HAND).unwrap(), "Disciples of the Hand");
        assert_eq!(label(&LAND).unwrap(), "Disciples of the Land");
        assert_eq!(label(&[]), None);
    }

    #[test]
    fn shop_cores_job_list_splits_into_hand_and_land() {
        // jobs_label names gear by these two lists, so shop-core's CRAFTERS
        // has to keep the crafting jobs first.
        assert_eq!(
            HAND,
            ["CRP", "BSM", "ARM", "GSM", "LTW", "WVR", "ALC", "CUL"]
        );
        assert_eq!(LAND, ["MIN", "BTN", "FSH"]);
    }

    #[test]
    fn categories_are_suggested_from_the_shops_own() {
        let defaults = Category::defaults();
        for (ui, key) in [
            (97, "arms"),
            (35, "armor"),
            (43, "accessories"),
            (30, "tools"),
            (44, "consumables"),
            (57, "housing"),
            (49, "materials"),
            (81, "other"),
        ] {
            assert_eq!(default_category(ui), key);
            // Every key the mapping can give is one shop-core defines.
            assert_eq!(
                suggest_category(ui, &defaults).map(CategoryKey::as_str),
                Some(key)
            );
        }
        // A shop without "materials" or "other" is never offered them.
        let six = &defaults[..6];
        assert_eq!(suggest_category(49, six), None);
        assert_eq!(suggest_category(81, six), None);
        assert_eq!(
            suggest_category(97, six).map(CategoryKey::as_str),
            Some("arms")
        );
    }

    #[test]
    fn an_items_details_come_from_the_game() {
        let game = game();
        let rapier = game.details(49263).unwrap();
        assert_eq!(rapier.name, "Courtly Lover's Rapier");
        assert_eq!(rapier.lodestone.unwrap().as_str(), "6246afd2ba5");
        assert_eq!((rapier.ilvl, rapier.level), (Some(770), Some(100)));
        assert_eq!(rapier.jobs.as_deref(), Some("RDM"));
        assert!(rapier.hq);
        assert_eq!((rapier.stack, rapier.yields), (1, 1));

        let gemdraught = game.details(49234).unwrap();
        assert_eq!((gemdraught.stack, gemdraught.yields), (999, 3));
        // The game only shows item level on gear.
        assert_eq!(gemdraught.ilvl, None);

        // No HQ version, and a line in the ID list that isn't an ID is never
        // taken for one.
        let stage = game.details(51271).unwrap();
        assert!(!stage.hq);
        assert_eq!(stage.lodestone, None);
        assert_eq!(game.details(5), None);
        assert_eq!(
            game.by_exact_name("courtly lover\u{2019}s rapier"),
            Some((49263, 1))
        );
        assert_eq!(game.search("rapier"), [49263]);
        assert_eq!(game.name(16), "Wind Cluster");
        assert_eq!(game.name(7), "item 7");
    }

    #[test]
    fn recipes_read_from_teamcraft() {
        let recipes = read_recipes(
            r#"[{"result":49234,"yields":3,"ingredients":[{"id":49221,"amount":1},{"id":14,"amount":2},{"id":5,"amount":0}]},
               {"result":49234,"ingredients":[{"id":1,"amount":1}]},
               {"result":-12,"ingredients":[]},
               {"result":49263,"ingredients":[{"id":-3,"amount":1},{"id":16,"amount":3}]}]"#,
        )
        .unwrap();
        assert_eq!(recipes.len(), 2);
        assert_eq!(
            recipes[&49234],
            Recipe {
                yields: 3,
                materials: vec![(49221, 1), (14, 2)]
            }
        );
        assert_eq!(recipes[&49263].yields, 1);
        assert_eq!(recipes[&49263].materials, [(16, 3)]);
    }
}
