//! `prices`: works out each item's prices from the market board on your
//! world, and writes them into the item's file.
//!
//! For every item in stock.toml that's on sale and not hand-set, it asks
//! Universalis for the cheapest listing on the world named under [location]
//! in shop.toml: HQ listings for an item sold in HQ, NQ listings for the
//! rest. Then, following [prices] in shop.toml:
//!
//!   min_price  what all the item's materials cost there, crystals included,
//!              plus `margin` percent, rounded up to the next whole gil
//!   standard   the cheapest listing less `undercut` percent, rounded up,
//!              and never below min_price. With `max_rise` set, it rises by
//!              no more than that percent from one run to the next
//!   own_mats   the standard price less what the materials cost, apart from
//!              the crystals, which the shop always supplies
//!
//! The materials come from the item's recipe (from FFXIV Teamcraft). Each is
//! costed from its cheapest listings of any quality, taking as many as the
//! recipe needs, so one cheap listing of fewer than that can't pull the
//! floor down. Where fewer are on sale than the recipe needs, the rest count
//! at the dearest listing taken. A recipe that makes 3 at once counts a
//! third of its materials for each one, as every price is for one item.
//!
//! When a material has no listings, no floor can be worked out, so the
//! min_price from the last run that had every material stays, and own_mats
//! takes off what the materials came to then. An item that has never had a
//! floor gets no price, and shows "Ask". When the item itself
//! has no listings, its standard price stays, lifted to the floor if the
//! floor has passed it. Hand-set items (auto_price = false in stock.toml) are
//! never touched: their prices are the ones written there.
//!
//! With `--every-days` it keeps running, as the prices service on the server
//! does: it prices everything when it starts and again every so many days,
//! and in between it looks at stock.toml every minute, builds the file of
//! any new item and prices it straight away. Nothing is written unless every
//! lookup has worked, and `--dry-run` writes nothing at all: it only shows
//! each item's prices now beside what they would become.

use crate::files::{self, Prices};
use crate::fill;
use crate::folder::{Contents, Folder};
use crate::game::{Game, Recipe};
use serde::Deserialize;
use shop_core::api::grouped;
use shop_core::catalogue::content_hash;
use shop_core::config::Config;
use shop_core::ids::ItemId;
use shop_core::item::ItemFile;
use shop_core::stock::Stock;
use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Universalis's market board API. One request covers up to 100 items.
const UNIVERSALIS: &str = "https://universalis.app/api/v2/";
const ITEMS_PER_REQUEST: usize = 100;

/// How many of each item's listings to ask for, cheapest first. A material
/// is costed from as many of them as the recipe needs, and where 20 listings
/// don't hold that many, the rest count at the dearest of them. Asking for
/// every listing would make the answer far bigger for nothing: crystals
/// alone have dozens each.
const LISTINGS_PER_ITEM: usize = 20;

/// Market data older than this gets a reminder to check the item in game,
/// here and in `check`.
pub const OLD_AFTER_DAYS: u64 = 7;

/// After a run that fails, how long `--every-days` waits before trying again.
const RETRY_AFTER: Duration = Duration::from_secs(60 * 60);

/// How often `--every-days` looks at stock.toml for new items, the same as
/// the orders service looks at the folder.
const LOOK_EVERY: Duration = Duration::from_secs(60);

/// A changed stock.toml is only used once two reads this far apart agree, so
/// one that's part way through being copied to the server is never used.
const SETTLE: Duration = Duration::from_secs(2);

pub const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// The 18 shards, crystals and clusters, Fire Shard to Water Cluster. The
/// shop always supplies them, so they count in the floor but aren't taken
/// off for a buyer who brings the materials.
const CRYSTALS: RangeInclusive<u32> = 2..=19;

const NO_PRICES: &str = "\
shop.toml has no [prices] section, so shop-tools doesn't know how to set
your prices. Add one, for example:

[prices]
undercut = 0.5                           # percent below the cheapest listing
margin = 20                              # percent added to the materials' cost, for the floor
max_rise = 30                            # most a price may rise in one run, in percent; leave out for no limit";

/// What the command was asked to do.
#[derive(Debug)]
pub struct Options {
    /// The shop folder.
    pub folder: PathBuf,
    /// Keep running, and price everything again every so many days.
    pub every_days: Option<u64>,
    /// Work everything out and show it, but write nothing.
    pub dry_run: bool,
    /// Download the game's data again, rather than using the copies saved
    /// last time.
    pub refresh: bool,
}

impl Options {
    /// Reads the words after `prices`.
    pub fn from_args(args: &[String], refresh: bool) -> Result<Options, String> {
        let mut folder = None;
        let mut every_days = None;
        let mut dry_run = false;
        let mut words = args.iter();
        while let Some(word) = words.next() {
            match word.as_str() {
                "--every-days" => {
                    let days = words
                        .next()
                        .and_then(|days| days.parse::<u64>().ok())
                        .filter(|days| *days >= 1)
                        .ok_or(
                            "--every-days needs a number of days after it, like --every-days 7",
                        )?;
                    every_days = Some(days);
                }
                "--dry-run" => dry_run = true,
                flag if flag.starts_with("--") => {
                    return Err(format!("prices doesn't know {flag}"));
                }
                path if folder.is_none() => folder = Some(PathBuf::from(path)),
                extra => return Err(format!("prices takes one shop folder, not \"{extra}\" too")),
            }
        }
        if dry_run && every_days.is_some() {
            return Err("--dry-run writes nothing, so it doesn't go with --every-days".to_string());
        }
        Ok(Options {
            folder: folder.unwrap_or_else(crate::default_folder),
            every_days,
            dry_run,
            refresh,
        })
    }
}

pub fn run(options: &Options) -> Result<(), String> {
    let folder = Folder::new(&options.folder);
    let Some(days) = options.every_days else {
        let game = Game::load(options.refresh)?;
        if options.dry_run {
            return price(&folder, &game, Which::All, true);
        }
        let _lock = folder.lock()?;
        return price(&folder, &game, Which::All, false);
    };

    // The stock.toml this has acted on, by its hash, so the minute's look
    // only does anything when the file has changed.
    let mut seen: Option<String> = None;
    loop {
        let wait = match everything(&folder, options.refresh, &mut seen) {
            Ok(()) => {
                println!(
                    "Next full update in {days} day{}. Until then, new items in {} are built and priced within a minute.\n",
                    if days == 1 { "" } else { "s" },
                    folder.root.join("stock.toml").display()
                );
                Duration::from_millis(days * DAY_MS)
            }
            Err(message) => {
                eprintln!("{message}\nTrying again in an hour.\n");
                RETRY_AFTER
            }
        };
        let until = Instant::now() + wait;
        while Instant::now() < until {
            thread::sleep(LOOK_EVERY);
            if let Err(message) = new_items(&folder, &mut seen) {
                eprintln!("{message}\n");
            }
        }
    }
}

/// The service's full run: every item's file brought up to date with the
/// game, then every price worked out again.
fn everything(folder: &Folder, refresh: bool, seen: &mut Option<String>) -> Result<(), String> {
    let game = Game::load(refresh)?;
    let _lock = folder.lock()?;
    *seen = Some(content_hash(&folder.read()?.stock_toml));
    fill::run(folder, &game)?;
    price(folder, &game, Which::All, false)
}

/// The service's look at stock.toml, every minute: when it has changed, the
/// files of new items are built and priced.
fn new_items(folder: &Folder, seen: &mut Option<String>) -> Result<(), String> {
    let hash = |contents: &Contents| content_hash(&contents.stock_toml);
    let Ok(first) = folder.read() else {
        // Not readable this minute, as when shop.toml is being replaced. The
        // next look tries again.
        return Ok(());
    };
    let now = hash(&first);
    if seen.as_ref() == Some(&now) {
        return Ok(());
    }
    thread::sleep(SETTLE);
    match folder.read() {
        Ok(second) if hash(&second) == now => {}
        // Still being copied: the next look takes the finished file.
        _ => return Ok(()),
    }
    // Whatever comes of it, this stock.toml has been looked at. A mistake in
    // it is reported once, not every minute, and nothing is built from it.
    *seen = Some(now);
    Stock::from_toml(&first.stock_toml).map_err(|problem| {
        format!(
            "{} has changed, but it needs fixing, so nothing is built from it:\n{problem}",
            folder.root.join(&first.stock_name).display()
        )
    })?;
    println!(
        "{} has changed.",
        folder.root.join(&first.stock_name).display()
    );
    // The game's data as the last full run saved it.
    let game = Game::load(false)?;
    let _lock = folder.lock()?;
    fill::run(folder, &game)?;
    price(folder, &game, Which::New, false)
}

/// Which items a run prices.
#[derive(Clone, Copy, PartialEq)]
enum Which {
    All,
    /// Only items that have never been priced, or not for over a week: the
    /// ones a changed stock.toml has just added or put back on sale.
    New,
}

// ---------------------------------------------------------------------------
// The rule
// ---------------------------------------------------------------------------

/// Where to look, how much to take off and how much to add, from shop.toml.
struct Rule {
    world: String,
    undercut: Percent,
    margin: Percent,
    /// The most a standard price may rise in one run, if shop.toml sets a
    /// limit.
    max_rise: Option<Percent>,
}

impl Rule {
    fn from_config(config: &Config) -> Result<Rule, String> {
        let world = config.location.world.trim();
        if world.is_empty() {
            return Err(
                "shop.toml needs your world under [location], like world = \"Sagittarius\""
                    .to_string(),
            );
        }
        let prices = config.prices.as_ref().ok_or(NO_PRICES)?;
        Ok(Rule {
            world: world.to_string(),
            undercut: Percent::from(prices.undercut),
            margin: Percent::from(prices.margin),
            max_rise: prices.max_rise.map(Percent::from),
        })
    }
}

/// A percentage, kept in millionths so the sums are exact: 0.5% is 5_000.
/// shop-core has checked the numbers already when it read shop.toml: the
/// undercut is from 0 to under 100, and the margin is 0 or more.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Percent(u64);

impl Percent {
    fn from(percent: f64) -> Percent {
        // To the nearest 0.0001%, which is finer than a gil ever needs.
        Percent((percent.max(0.0) * 10_000.0).round() as u64)
    }

    /// `gil` less this percentage, rounded up to the next whole gil.
    fn off(self, gil: u64) -> u64 {
        let kept = u128::from(1_000_000_u64.saturating_sub(self.0));
        let exact = (u128::from(gil) * kept).div_ceil(1_000_000);
        u64::try_from(exact).expect("taking a percentage off never makes a price bigger")
    }

    /// `gil` plus this percentage, rounded up to the next whole gil.
    fn on(self, gil: u64) -> u64 {
        let whole = 1_000_000 + u128::from(self.0);
        let exact = (u128::from(gil) * whole).div_ceil(1_000_000);
        u64::try_from(exact).unwrap_or(u64::MAX)
    }

    /// 5_000 → "0.5%"
    fn label(self) -> String {
        let text = format!("{}.{:04}", self.0 / 10_000, self.0 % 10_000);
        format!("{}%", text.trim_end_matches('0').trim_end_matches('.'))
    }
}

// ---------------------------------------------------------------------------
// Which items to price
// ---------------------------------------------------------------------------

/// An item to price, with its file as it was read.
struct Wanted {
    id: u32,
    name: String,
    hq: bool,
    path: String,
    text: String,
    /// The prices its file holds now.
    before: Prices,
}

/// The items to price, and the ones left alone with the reason why.
fn wanted_items(
    contents: &Contents,
    stock: &Stock,
    game: &Game,
    which: Which,
    now_ms: u64,
) -> (Vec<Wanted>, Vec<(String, String)>) {
    let read: Vec<(&str, &str, ItemFile)> = contents
        .items
        .iter()
        .filter_map(|(path, text)| {
            ItemFile::from_toml(text)
                .ok()
                .map(|file| (path.as_str(), text.as_str(), file))
        })
        .collect();
    let (mut wanted, mut kept) = (Vec::new(), Vec::new());
    for entry in stock.items.iter().filter(|entry| entry.enabled) {
        let theirs: Vec<&(&str, &str, ItemFile)> = read
            .iter()
            .filter(|(_, _, file)| file.item.id == entry.id)
            .collect();
        let name = theirs.first().map_or_else(
            || game.name(entry.id.get()),
            |(_, _, file)| file.item.name.clone(),
        );
        let mut keep = |reason: &str| kept.push((name.clone(), reason.to_string()));
        if entry.hand_set() {
            if which == Which::All {
                keep("auto_price = false, so its prices are the ones in stock.toml");
            }
            continue;
        }
        match theirs.as_slice() {
            [] => keep(
                "no item file that reads yet; run `cargo run -p shop-tools -- fill`, then `check`",
            ),
            [(path, text, file)] => {
                let fresh = file
                    .market
                    .as_ref()
                    .and_then(|market| ms_of(&market.updated))
                    .is_some_and(|priced| now_ms.saturating_sub(priced) <= OLD_AFTER_DAYS * DAY_MS);
                if which == Which::New && fresh {
                    continue;
                }
                wanted.push(Wanted {
                    id: entry.id.get(),
                    name: name.clone(),
                    hq: file.item.hq,
                    path: path.to_string(),
                    text: text.to_string(),
                    before: Prices {
                        standard: file.pricing.standard,
                        own_mats: file.pricing.own_mats,
                        min_price: file.pricing.min_price,
                    },
                });
            }
            _ => keep("it's in more than one file; `cargo run -p shop-tools -- check` names them"),
        }
    }
    (wanted, kept)
}

// ---------------------------------------------------------------------------
// Universalis
// ---------------------------------------------------------------------------

/// One item's market board, as Universalis reports it.
#[derive(Debug, Default, Clone, Deserialize)]
struct Board {
    /// When the item's market board was last seen, in ms since 1970 (0 if
    /// never).
    #[serde(rename = "lastUploadTime", default)]
    updated_ms: u64,
    /// Cheapest price per unit, or 0 when nothing of that quality is listed.
    /// An item for sale is priced from these.
    #[serde(rename = "minPriceNQ", default)]
    cheapest_nq: u64,
    #[serde(rename = "minPriceHQ", default)]
    cheapest_hq: u64,
    /// Its cheapest listings of any quality, cheapest first: at most
    /// `LISTINGS_PER_ITEM` of them. A material is costed from these.
    #[serde(default)]
    listings: Vec<Listing>,
}

/// One listing on the market board: so many on sale at one price each.
#[derive(Debug, Clone, Copy, Deserialize)]
struct Listing {
    #[serde(rename = "pricePerUnit")]
    price: u64,
    quantity: u64,
}

impl Board {
    /// What `amount` of the item costs, bought from its cheapest listings of
    /// any quality, or nothing if Universalis has seen none on sale.
    ///
    /// The floor rests on this, so it has to be what the materials would
    /// really cost me. One listing of a single unit at a silly price says
    /// nothing about the other 29 a recipe needs, which is why each listing
    /// only counts for as many as it has.
    fn cost_of(&self, amount: u64) -> Option<u64> {
        if self.updated_ms == 0 {
            return None;
        }
        let (mut cost, mut still_needed, mut dearest) = (0_u64, amount, None);
        for listing in self
            .listings
            .iter()
            .filter(|listing| listing.price > 0 && listing.quantity > 0)
        {
            if still_needed == 0 {
                break;
            }
            let taken = listing.quantity.min(still_needed);
            cost += taken * listing.price;
            still_needed -= taken;
            dearest = Some(listing.price);
        }
        // Fewer on sale than the recipe needs, or more than I asked
        // Universalis for: the rest count at the dearest listing taken.
        // That errs on the high side, which is the safe side for a floor.
        Some(cost + still_needed * dearest?)
    }
}

fn fetch(agent: &ureq::Agent, world: &str, ids: &[u32]) -> Result<HashMap<u32, Board>, String> {
    let mut found = HashMap::new();
    for batch in ids.chunks(ITEMS_PER_REQUEST) {
        let list: Vec<String> = batch.iter().map(u32::to_string).collect();
        // With more than one item the answer lists them under "items".
        let fields = if batch.len() == 1 {
            "lastUploadTime,minPriceNQ,minPriceHQ,listings.pricePerUnit,listings.quantity"
        } else {
            "items.lastUploadTime,items.minPriceNQ,items.minPriceHQ,items.listings.pricePerUnit,items.listings.quantity"
        };
        let url = format!(
            "{UNIVERSALIS}{}/{}?listings={LISTINGS_PER_ITEM}&entries=0&fields={fields}",
            encode(world),
            list.join(",")
        );
        let body = match agent.get(&url).call() {
            Ok(mut response) => response
                .body_mut()
                .read_to_string()
                .map_err(|e| format!("Couldn't read Universalis's answer: {e}"))?,
            // One item: it isn't sold on the market board (or the world is
            // wrong). More than one: the world is wrong.
            Err(ureq::Error::StatusCode(404)) if batch.len() == 1 => continue,
            Err(ureq::Error::StatusCode(404)) => {
                return Err(format!(
                    "Universalis doesn't know the world \"{world}\". Check [location] world in shop.toml."
                ));
            }
            Err(e) => {
                return Err(format!(
                    "Couldn't get prices from Universalis: {e}\nNothing has been changed."
                ));
            }
        };
        found.extend(parse_market(&body, batch)?);
    }
    Ok(found)
}

/// Reads Universalis's answer for `ids`. Items it has no data for are left
/// out.
fn parse_market(body: &str, ids: &[u32]) -> Result<HashMap<u32, Board>, String> {
    #[derive(Deserialize)]
    struct Many {
        #[serde(default)]
        items: HashMap<String, Board>,
    }
    let unexpected = |e: serde_json::Error| {
        format!(
            "Universalis's answer isn't in the expected format ({e}). Nothing has been changed."
        )
    };
    // Universalis sends each item's listings cheapest first. They're sorted
    // here all the same, as the floor depends on that order.
    let sorted = |mut board: Board| {
        board.listings.sort_by_key(|listing| listing.price);
        board
    };
    if let [id] = ids {
        let one: Board = serde_json::from_str(body).map_err(unexpected)?;
        return Ok(HashMap::from([(*id, sorted(one))]));
    }
    let many: Many = serde_json::from_str(body).map_err(unexpected)?;
    Ok(many
        .items
        .into_iter()
        .filter_map(|(id, board)| id.parse().ok().map(|id| (id, sorted(board))))
        .collect())
}

/// Percent-encodes a world name for the address.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

// ---------------------------------------------------------------------------
// Working out the prices
// ---------------------------------------------------------------------------

/// What the materials for one item came to.
#[derive(Debug, Clone, PartialEq)]
enum Materials {
    /// Gil for one item's share of a craft (a recipe that makes 3 at once
    /// counts a third of its materials for each one).
    Cost {
        /// Every material, crystals included: what the floor is worked out
        /// from.
        all: u64,
        /// Every material but the crystals: what comes off for a buyer who
        /// brings the materials.
        without_crystals: u64,
    },
    /// These materials have no listings.
    Unlisted(Vec<u32>),
}

/// What a run worked out for one item.
struct Priced {
    id: u32,
    label: String,
    path: String,
    text: String,
    before: Prices,
    after: Prices,
    /// The cheapest listing of the item's quality, if there is one.
    cheapest: Option<u64>,
    /// Why there's no listing to price it from, when there's none.
    unlisted: Option<String>,
    materials: Materials,
    /// A recipe that makes more than one at once.
    yields: u64,
    /// How long ago Universalis last saw the item's market board.
    age_ms: Option<u64>,
}

fn price_all(
    rule: &Rule,
    wanted: Vec<Wanted>,
    game: &Game,
    market: &HashMap<u32, Board>,
    now_ms: u64,
    kept: &mut Vec<(String, String)>,
) -> Vec<Priced> {
    let mut priced = Vec::new();
    for want in wanted {
        let Some(recipe) = game.recipes.get(&want.id) else {
            // With no recipe there are no materials to work a floor out
            // from, so the item can't be priced from the market.
            kept.push((
                want.name,
                "it has no recipe, so set auto_price = false and its prices in stock.toml"
                    .to_string(),
            ));
            continue;
        };
        let board = market.get(&want.id).filter(|board| board.updated_ms > 0);
        let (cheapest, unlisted) = match board {
            None => (
                None,
                Some(format!(
                    "Universalis has no market board data for it on {}",
                    rule.world
                )),
            ),
            Some(board) => {
                let (cheapest, quality) = if want.hq {
                    (board.cheapest_hq, "HQ")
                } else {
                    (board.cheapest_nq, "NQ")
                };
                if cheapest == 0 {
                    (
                        None,
                        Some(format!("no {quality} listings on {} right now", rule.world)),
                    )
                } else {
                    (Some(cheapest), None)
                }
            }
        };
        let materials = materials_cost(recipe, market);
        let after = work_out(rule, cheapest, &materials, want.before);
        priced.push(Priced {
            id: want.id,
            label: if want.hq {
                format!("{} (HQ)", want.name)
            } else {
                want.name
            },
            path: want.path,
            text: want.text,
            before: want.before,
            after,
            cheapest,
            unlisted,
            materials,
            yields: recipe.yields,
            age_ms: board.map(|board| now_ms.saturating_sub(board.updated_ms)),
        });
    }
    priced
}

/// What one item's share of a craft costs in materials: as many of each
/// one as the recipe needs, bought from its cheapest listings of any
/// quality, split between as many as the craft makes. Rounded down, so the
/// price that's left rounds up.
fn materials_cost(recipe: &Recipe, market: &HashMap<u32, Board>) -> Materials {
    let (mut all, mut crystals) = (0_u64, 0_u64);
    let mut unlisted = Vec::new();
    for &(id, amount) in &recipe.materials {
        match market.get(&id).and_then(|board| board.cost_of(amount)) {
            Some(gil) => {
                all += gil;
                if CRYSTALS.contains(&id) {
                    crystals += gil;
                }
            }
            None => unlisted.push(id),
        }
    }
    if !unlisted.is_empty() {
        return Materials::Unlisted(unlisted);
    }
    Materials::Cost {
        all: all / recipe.yields,
        without_crystals: (all - crystals) / recipe.yields,
    }
}

/// What the market alone says an item's standard price is: its cheapest
/// listing less the undercut, and never below its floor. `work_out` may hold
/// the price below this, and the report uses it to say when it has.
fn market_price(rule: &Rule, cheapest: u64, floor: u64) -> u64 {
    rule.undercut.off(cheapest).max(floor)
}

/// For an item whose rise `max_rise` held back: what the market says its
/// price is, and what it was held at.
fn held_back(rule: &Rule, item: &Priced) -> Option<(u64, u64)> {
    rule.max_rise?;
    let market = market_price(rule, item.cheapest?, item.after.min_price?);
    let now = item.after.standard?;
    (now < market).then_some((market, now))
}

/// An item's new prices, from the cheapest listing of its quality (if there
/// is one), what its materials cost, and the prices its file holds now.
fn work_out(rule: &Rule, cheapest: Option<u64>, materials: &Materials, before: Prices) -> Prices {
    let min_price = match materials {
        Materials::Cost { all, .. } => Some(rule.margin.on(*all)).filter(|floor| *floor > 0),
        // No floor can be worked out this time, so the one from the last
        // run that had every material stays.
        Materials::Unlisted(_) => before.min_price,
    };
    let Some(floor) = min_price else {
        // It has never had a floor, so nothing says what it costs to make:
        // it shows "Ask" until a run has every material.
        return Prices::default();
    };
    let standard = match cheapest {
        Some(cheapest) => {
            let market = market_price(rule, cheapest, floor);
            // A price can fall as far as its floor in one run, but with
            // max_rise set it only climbs so far above the price it had. One
            // lone listing at four times the going rate would otherwise be
            // the shop's price for a week. The floor still wins: I never
            // sell under what the materials cost, limit or no limit.
            let held = match (rule.max_rise, before.standard) {
                (Some(limit), Some(was)) => market.min(limit.on(was)),
                // No limit set, or no price yet to rise from.
                _ => market,
            };
            Some(held.max(floor))
        }
        // Nothing to price it from: its price stays, but never below the
        // floor.
        None => before.standard.map(|kept| kept.max(floor)),
    };
    let own_mats = standard.and_then(|standard| {
        let own = match materials {
            Materials::Cost {
                without_crystals, ..
            } => standard.saturating_sub(*without_crystals),
            // What the materials come to isn't known this time. The last run
            // that had them all took them off the standard price, so the gap
            // between the two prices in the file is what they came to then,
            // and the same comes off now. Keeping the old own-materials
            // price instead would leave it level with a standard price that
            // has since fallen. With no gap to go by, it shows "Ask".
            Materials::Unlisted(_) => match (before.standard, before.own_mats) {
                (Some(was), Some(own_was)) if was > own_was => {
                    standard.saturating_sub(was - own_was)
                }
                _ => 0,
            },
        };
        (own > 0).then_some(own)
    });
    Prices {
        standard,
        own_mats,
        min_price: Some(floor),
    }
}

/// One run: reads the folder, asks Universalis, works the prices out and
/// writes each changed item file.
fn price(folder: &Folder, game: &Game, which: Which, dry_run: bool) -> Result<(), String> {
    let contents = folder.read()?;
    let rule = Rule::from_config(&contents.config)?;
    let stock = Stock::from_toml(&contents.stock_toml)
        .map_err(|problem| format!("{} needs fixing:\n{problem}", contents.stock_name))?;
    let now = now_ms();
    let (wanted, kept) = wanted_items(&contents, &stock, game, which, now);
    if wanted.is_empty() {
        match which {
            Which::All => println!("No items in {} to price.", folder.root.display()),
            Which::New => println!("No new items to price."),
        }
        print_kept(&kept);
        return Ok(());
    }

    let mut lookup: Vec<u32> = wanted.iter().map(|want| want.id).collect();
    for want in &wanted {
        if let Some(recipe) = game.recipes.get(&want.id) {
            lookup.extend(recipe.materials.iter().map(|(id, _)| *id));
        }
    }
    lookup.sort_unstable();
    lookup.dedup();
    eprintln!(
        "Looking up {} items and materials on Universalis...",
        lookup.len()
    );
    let market = fetch(&crate::game::http_agent(), &rule.world, &lookup)?;

    finish(folder, &rule, (wanted, kept), game, &market, now, dry_run).map(|_| ())
}

/// The second half of a run, once Universalis has answered: works the prices
/// out, writes each item file that changes, and prints what happened. The
/// answer is how many files were written.
fn finish(
    folder: &Folder,
    rule: &Rule,
    (wanted, mut kept): (Vec<Wanted>, Vec<(String, String)>),
    game: &Game,
    market: &HashMap<u32, Board>,
    now: u64,
    dry_run: bool,
) -> Result<usize, String> {
    let priced = price_all(rule, wanted, game, market, now, &mut kept);
    let mut written = 0;
    let mut skipped: Vec<&str> = Vec::new();
    if !dry_run {
        let updated = iso_time(now);
        for item in &priced {
            // [market] says when the item's price last came from a listing,
            // so it only moves on when there was one.
            let from = item.cheapest.map(|_| files::Market {
                world: rule.world.clone(),
                updated: updated.clone(),
            });
            let text = files::with_prices(&item.path, &item.text, item.after, from.as_ref())?;
            if text == item.text {
                continue;
            }
            if folder.replace(&item.path, &item.text, &text)? {
                written += 1;
            } else {
                skipped.push(&item.path);
            }
        }
    }
    report(rule, &priced, &kept, game, market, now);
    if dry_run {
        println!("\nA dry run: nothing has been written.");
    } else {
        println!(
            "\nWrote the prices of {written} item(s) into {} at {}; {} had not changed.",
            folder
                .root
                .join(shop_core::ids::StockPath::FOLDER)
                .display(),
            iso_time(now),
            priced.len() - written - skipped.len()
        );
    }
    if !skipped.is_empty() {
        println!(
            "\nThese files were changed by hand while this ran, so they were left as they are.\nThe next run prices them:"
        );
        for path in skipped {
            println!("  {path}");
        }
    }
    Ok(written)
}

/// ms since 1970 → "2026-11-23T10:26:49Z"
pub fn iso_time(ms: u64) -> String {
    let seconds = ms / 1000;
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Days since 1970 to a date (Howard Hinnant's civil_from_days).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// "2026-11-23T10:26:49Z" → ms since 1970: `iso_time` backwards, for telling
/// how old an item file's `[market] updated` is. None when it isn't written
/// that way.
pub fn ms_of(iso: &str) -> Option<u64> {
    let bytes = iso.as_bytes();
    if bytes.len() != 20
        || [bytes[4], bytes[7]] != *b"--"
        || bytes[10] != b'T'
        || [bytes[13], bytes[16]] != *b"::"
        || bytes[19] != b'Z'
    {
        return None;
    }
    let number = |from: usize, to: usize| iso.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    // A date to days since 1970 (Howard Hinnant's days_from_civil).
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let shifted_month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    let seconds = days * 86_400 + hour * 3600 + minute * 60 + second;
    u64::try_from(seconds).ok().map(|seconds| seconds * 1000)
}

// ---------------------------------------------------------------------------
// What happened
// ---------------------------------------------------------------------------

fn report(
    rule: &Rule,
    priced: &[Priced],
    kept: &[(String, String)],
    game: &Game,
    market: &HashMap<u32, Board>,
    now_ms: u64,
) {
    println!(
        "Prices from the {} market board: {} under the cheapest listing, and never",
        rule.world,
        rule.undercut.label()
    );
    println!(
        "below the floor, which is what the materials cost there plus {}. With your own",
        rule.margin.label()
    );
    println!("materials: the standard price less the materials, apart from the crystals.");
    if let Some(limit) = rule.max_rise {
        println!(
            "A price rises by no more than {} from one run to the next.",
            limit.label()
        );
    }
    println!("Market data from Universalis; recipes from FFXIV Teamcraft.");

    if !priced.is_empty() {
        let gil = |amount: Option<u64>| amount.map_or("Ask".to_string(), |gil| grouped(gil, ','));
        let rows: Vec<[String; 8]> = priced
            .iter()
            .map(|p| {
                [
                    p.label.clone(),
                    p.cheapest
                        .map_or("none".to_string(), |gil| grouped(gil, ',')),
                    p.after
                        .min_price
                        .map_or("-".to_string(), |gil| grouped(gil, ',')),
                    gil(p.before.standard),
                    gil(p.after.standard),
                    gil(p.before.own_mats),
                    gil(p.after.own_mats),
                    p.age_ms.map_or("never".to_string(), ago),
                ]
            })
            .collect();
        let head = [
            "Item",
            "Cheapest",
            "Floor",
            "Standard was",
            "now",
            "Own mats was",
            "now",
            "Last checked",
        ];
        let width = |col: usize| {
            rows.iter()
                .map(|row| row[col].chars().count())
                .chain([head[col].len()])
                .max()
                .unwrap_or(0)
        };
        let widths: Vec<usize> = (0..8).map(width).collect();
        let line = |cells: [&str; 8]| {
            let mut text = format!("  {:<w$}", cells[0], w = widths[0]);
            for col in 1..7 {
                text.push_str(&format!("  {:>w$}", cells[col], w = widths[col]));
            }
            text.push_str(&format!("  {}", cells[7]));
            println!("{}", text.trim_end());
        };
        println!();
        line(head);
        for row in &rows {
            line(std::array::from_fn(|col| row[col].as_str()));
        }

        let lifted: Vec<&str> = priced
            .iter()
            .filter(|p| {
                p.after.standard.is_some()
                    && p.after.standard == p.after.min_price
                    && p.cheapest.is_none_or(|cheapest| {
                        rule.undercut.off(cheapest) < p.after.standard.unwrap_or(0)
                    })
            })
            .map(|p| p.label.as_str())
            .collect();
        if !lifted.is_empty() {
            println!(
                "\nThe market price is below the floor, so the standard price is the floor:\n{}.",
                lifted.join(", ")
            );
        }

        let held: Vec<String> = priced
            .iter()
            .filter_map(|p| {
                let (market, now) = held_back(rule, p)?;
                Some(format!(
                    "  {}: the market says {}, held at {}",
                    p.label,
                    grouped(market, ','),
                    grouped(now, ',')
                ))
            })
            .collect();
        if let (Some(limit), false) = (rule.max_rise, held.is_empty()) {
            println!(
                "\nThese would have risen by more than {} in one run, so they were held back.\nThey go up again at the next run if the market still says so:",
                limit.label()
            );
            for line in held {
                println!("{line}");
            }
        }

        let batches: Vec<String> = priced
            .iter()
            .filter(|p| p.yields > 1 && matches!(p.materials, Materials::Cost { .. }))
            .map(|p| format!("{} (makes {})", p.label, p.yields))
            .collect();
        if !batches.is_empty() {
            println!(
                "\nThese recipes make more than one at once, so each one counts its share of\nthe materials: {}.",
                batches.join(", ")
            );
        }

        let no_listing: Vec<String> = priced
            .iter()
            .filter_map(|p| {
                let why = p.unlisted.as_ref()?;
                Some(format!(
                    "  {}: {why}; {}",
                    p.label,
                    match p.after.standard {
                        Some(_) => "its price stays",
                        None => "it has no price to keep, so it shows Ask",
                    }
                ))
            })
            .collect();
        if !no_listing.is_empty() {
            println!("\nNothing to price these from right now:");
            for line in no_listing {
                println!("{line}");
            }
        }

        let unlisted: Vec<String> = priced
            .iter()
            .filter_map(|p| match &p.materials {
                Materials::Unlisted(ids) => Some(format!(
                    "  {}: no listings for {}; {}",
                    p.label,
                    ids.iter()
                        .map(|id| game.name(*id))
                        .collect::<Vec<_>>()
                        .join(", "),
                    match p.after.min_price {
                        Some(_) => "the floor from the last run stays",
                        None => "it has never had a floor, so it shows Ask",
                    }
                )),
                Materials::Cost { .. } => None,
            })
            .collect();
        if !unlisted.is_empty() {
            println!("\nSome materials have no listings right now:");
            for line in unlisted {
                println!("{line}");
            }
        }

        let old_after = OLD_AFTER_DAYS * DAY_MS;
        let mut old: Vec<String> = priced
            .iter()
            .filter_map(|p| Some((p, p.age_ms.filter(|age| *age > old_after)?)))
            .map(|(p, age)| format!("  {}, last checked {}", p.label, ago(age)))
            .collect();
        let mut old_materials: Vec<(u32, u64)> = priced
            .iter()
            .filter_map(|p| game.recipes.get(&p.id))
            .flat_map(|recipe| recipe.materials.iter().map(|(id, _)| *id))
            .collect::<HashSet<u32>>()
            .into_iter()
            .filter_map(|id| {
                let seen = market.get(&id)?.updated_ms;
                let age = now_ms.saturating_sub(seen);
                (seen > 0 && age > old_after).then_some((id, age))
            })
            .collect();
        old_materials.sort_unstable();
        old.extend(old_materials.into_iter().map(|(id, age)| {
            format!(
                "  {} (a material), last checked {}",
                game.name(id),
                ago(age)
            )
        }));
        if !old.is_empty() {
            println!(
                "\nUniversalis's data for these is over a week old, so the listings may\nhave changed. They are priced as usual, with the floor underneath. Check them\nin game:"
            );
            for line in old {
                println!("{line}");
            }
        }
    }

    print_kept(kept);
}

fn print_kept(kept: &[(String, String)]) {
    if kept.is_empty() {
        return;
    }
    println!("\nLeft as they were:");
    for (name, reason) in kept {
        println!("  {name}: {reason}");
    }
}

/// How long ago, in words: "just now", "5 minutes ago", "3 hours ago",
/// "13 days ago".
pub fn ago(ms: u64) -> String {
    let minutes = ms / 60_000;
    let (n, unit) = match minutes {
        0 => return "just now".to_string(),
        1..=59 => (minutes, "minute"),
        60..=2879 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    let s = if n == 1 { "" } else { "s" };
    format!("{n} {unit}{s} ago")
}

/// An item whose prices were last worked out from a listing over a week
/// ago, as its file's `[market] updated` says: how long ago, in words.
/// `check` names these.
pub fn old_market(file: &ItemFile, now_ms: u64) -> Option<String> {
    let priced = ms_of(&file.market.as_ref()?.updated)?;
    let age = now_ms.saturating_sub(priced);
    (age > OLD_AFTER_DAYS * DAY_MS).then(|| ago(age))
}

/// The entries of stock.toml priced from the market, by ID, for `check`.
pub fn market_priced(stock: &Stock) -> HashSet<ItemId> {
    stock
        .items
        .iter()
        .filter(|entry| entry.market_priced())
        .map(|entry| entry.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::tests::sample;
    use crate::game::tests::game;
    use std::fs;

    const HOUR: u64 = 60 * 60 * 1000;
    const NOW: u64 = 1_795_429_609_978;

    /// A market board with plenty on sale at its cheapest price, so a
    /// recipe's materials all cost that much each.
    fn listing(updated_ms: u64, cheapest: u64, nq: u64, hq: u64) -> Board {
        let plenty = Listing {
            price: cheapest,
            quantity: 9_999,
        };
        Board {
            updated_ms,
            cheapest_nq: nq,
            cheapest_hq: hq,
            listings: if cheapest > 0 { vec![plenty] } else { vec![] },
        }
    }

    /// A market board seen a moment ago with these listings on it, each one
    /// (price, quantity).
    fn selling(listings: &[(u64, u64)]) -> Board {
        Board {
            updated_ms: 1,
            listings: listings
                .iter()
                .map(|&(price, quantity)| Listing { price, quantity })
                .collect(),
            ..Board::default()
        }
    }

    fn rule() -> Rule {
        Rule {
            world: "Sagittarius".to_string(),
            undercut: Percent::from(0.5),
            margin: Percent::from(20.0),
            max_rise: None,
        }
    }

    /// The same rule with a rise held to 30% a run.
    fn capped() -> Rule {
        Rule {
            max_rise: Some(Percent::from(30.0)),
            ..rule()
        }
    }

    fn none() -> Prices {
        Prices::default()
    }

    fn args(text: &str) -> Result<Options, String> {
        let words: Vec<String> = text.split_whitespace().map(String::from).collect();
        Options::from_args(&words, false)
    }

    #[test]
    fn takes_half_a_percent_off() {
        let half = Percent::from(0.5);
        // 89,886 less 0.5% is 89,436.57, so 89,437.
        assert_eq!(half.off(89_886), 89_437);
        assert_eq!(half.off(200), 199);
        assert_eq!(half.off(1), 1);
        assert_eq!(Percent::from(0.0).off(500), 500);
        assert_eq!(Percent::from(10.0).off(1_000), 900);
        assert_eq!(half.label(), "0.5%");
        assert_eq!(Percent::from(10.0).label(), "10%");
        assert_eq!(Percent::from(2.25).label(), "2.25%");
    }

    #[test]
    fn adds_the_margin() {
        let margin = Percent::from(20.0);
        assert_eq!(margin.on(76_235), 91_482);
        // The Longcoat's materials on 23 Nov 2026: 127,825.2, so 127,826.
        assert_eq!(margin.on(106_521), 127_826);
        assert_eq!(margin.on(1), 2);
        assert_eq!(Percent::from(0.0).on(500), 500);
        assert_eq!(Percent::from(150.0).on(1_000), 2_500);
        assert_eq!(margin.label(), "20%");
    }

    #[test]
    fn command_words() {
        let plain = args("").unwrap();
        assert!(plain.every_days.is_none() && !plain.dry_run);
        let server = args("--every-days 7 /shop-data").unwrap();
        assert_eq!(server.every_days, Some(7));
        assert_eq!(server.folder, PathBuf::from("/shop-data"));
        assert!(args("--dry-run").unwrap().dry_run);
        assert!(
            args("--dry-run --every-days 7")
                .unwrap_err()
                .contains("writes nothing")
        );
        assert!(args("--every-days").is_err());
        assert!(args("--every-days 0").is_err());
        assert!(args("--every-days soon").is_err());
        // The prices file went with the catalogue's move to item files.
        assert!(args("--json a.json").unwrap_err().contains("--json"));
        assert!(args("a b").is_err());
    }

    #[test]
    fn reads_universalis_answers() {
        // Real answers for Sagittarius, 30 Dec 2026 (shortened).
        let many = r#"{"items":{"49263":{"lastUploadTime":1798611203249,"listings":[{"pricePerUnit":189682,"quantity":1},{"pricePerUnit":189683,"quantity":1}],"minPriceNQ":0,"minPriceHQ":189682},"49214":{"lastUploadTime":1798595683487,"listings":[{"pricePerUnit":10000,"quantity":1},{"pricePerUnit":11499,"quantity":5}],"minPriceNQ":10000,"minPriceHQ":11499}}}"#;
        let found = parse_market(many, &[49263, 49214, 51271]).unwrap();
        assert_eq!(found[&49263].cheapest_hq, 189_682);
        assert_eq!(found[&49214].cheapest_nq, 10_000);
        assert_eq!(found[&49214].cost_of(1), Some(10_000));
        assert_eq!(found[&49214].cost_of(3), Some(32_998));
        assert!(!found.contains_key(&51271));

        let one = r#"{"lastUploadTime":1798368643058,"listings":[{"pricePerUnit":5000,"quantity":1}],"minPriceNQ":5000,"minPriceHQ":0}"#;
        let found = parse_market(one, &[49221]).unwrap();
        assert_eq!(found[&49221].cheapest_nq, 5_000);
        assert_eq!(found[&49221].updated_ms, 1_798_368_643_058);
        assert_eq!(found[&49221].listings.len(), 1);

        // Listings that arrive out of order are put cheapest first.
        let unsorted = r#"{"lastUploadTime":1,"listings":[{"pricePerUnit":300,"quantity":1},{"pricePerUnit":100,"quantity":1}]}"#;
        let found = parse_market(unsorted, &[14]).unwrap();
        assert_eq!(found[&14].cost_of(1), Some(100));

        assert_eq!(listing(0, 500, 500, 0).cost_of(1), None);
        assert_eq!(listing(1, 0, 0, 0).cost_of(1), None);
        assert!(parse_market("<html>", &[1, 2]).is_err());
        assert_eq!(encode("Sagittarius"), "Sagittarius");
        assert_eq!(encode("North America"), "North%20America");
    }

    /// Sagittarius's prices for the Rapier's materials on 23 Nov 2026. Its
    /// recipe is the one in the test game data.
    fn rapier_market() -> HashMap<u32, Board> {
        HashMap::from([
            (49215, listing(1, 15_998, 15_998, 0)), // Rose Garnet
            (49214, listing(1, 9_992, 9_992, 0)),   // Double Duraluminum Ingot
            (44001, listing(1, 699, 699, 0)),       // Ra'Kaznar Ingot
            (49221, listing(1, 1_732, 1_732, 0)),   // Grade 4 Gemsap of Intelligence
            (46246, listing(1, 1_888, 1_888, 0)),   // Levinchrome Aethersand
            (16, listing(1, 76, 76, 0)),            // Wind Cluster
            (14, listing(1, 30, 30, 0)),            // Fire Cluster
        ])
    }

    #[test]
    fn the_rapier_under_the_new_rules() {
        let game = game();
        let materials = materials_cost(&game.recipes[&49263], &rapier_market());
        // Materials 76,235, of which the crystals are 318.
        assert_eq!(
            materials,
            Materials::Cost {
                all: 76_235,
                without_crystals: 75_917
            }
        );
        // The cheapest listing less 0.5% is 89,403, under the floor of
        // 91,482, so the floor is the price. The crystals aren't taken off
        // for a buyer's own materials: 91,482 − 75,917.
        let prices = work_out(&rule(), Some(89_852), &materials, none());
        assert_eq!(
            prices,
            Prices {
                standard: Some(91_482),
                own_mats: Some(15_565),
                min_price: Some(91_482),
            }
        );
        // A dearer market wins over the floor.
        let prices = work_out(&rule(), Some(120_000), &materials, none());
        assert_eq!(prices.standard, Some(119_400));
        assert_eq!(prices.own_mats, Some(119_400 - 75_917));
        assert_eq!(prices.min_price, Some(91_482));
    }

    #[test]
    fn one_cheap_listing_of_too_few_does_not_set_the_floor() {
        // Someone is selling a single ingot for 100 gil; everyone else wants
        // 11,499. A recipe that needs 3 can only get one of them at 100.
        let ingots = selling(&[(100, 1), (11_499, 5), (11_600, 5)]);
        assert_eq!(ingots.cost_of(1), Some(100));
        assert_eq!(ingots.cost_of(3), Some(100 + 2 * 11_499));
        // Listings are taken in turn until the recipe has enough.
        assert_eq!(ingots.cost_of(8), Some(100 + 5 * 11_499 + 2 * 11_600));

        let recipe = Recipe {
            yields: 1,
            materials: vec![(49214, 3), (14, 2)],
        };
        let market = HashMap::from([(49214, ingots), (14, selling(&[(30, 2_000)]))]);
        assert_eq!(
            materials_cost(&recipe, &market),
            Materials::Cost {
                all: 23_158,
                without_crystals: 23_098
            }
        );
    }

    #[test]
    fn too_few_on_sale_counts_the_rest_at_the_dearest_taken() {
        // Only 12 on sale and the recipe needs 30: the other 18 count at
        // 1,200, the dearest of the listings taken, so the floor errs high.
        let scarce = selling(&[(1_000, 2), (1_200, 10)]);
        assert_eq!(scarce.cost_of(30), Some(2 * 1_000 + 28 * 1_200));
        // None on sale at all is still a material with no listings.
        assert_eq!(selling(&[]).cost_of(30), None);
        let recipe = Recipe {
            yields: 1,
            materials: vec![(49221, 30)],
        };
        let market = HashMap::from([(49221, selling(&[]))]);
        assert_eq!(
            materials_cost(&recipe, &market),
            Materials::Unlisted(vec![49221])
        );
    }

    #[test]
    fn a_recipe_that_makes_three_counts_a_third() {
        let recipe = Recipe {
            yields: 3,
            materials: vec![(49221, 1), (14, 2)],
        };
        let market = HashMap::from([
            (49221, listing(1, 1_000, 1_000, 0)),
            (14, listing(1, 50, 0, 50)),
        ]);
        // One craft costs 1,100 and makes 3: 366.67 each, rounded down. The
        // 100 gil of crystals stays out of the buyer's share: 333.33.
        assert_eq!(
            materials_cost(&recipe, &market),
            Materials::Cost {
                all: 366,
                without_crystals: 333
            }
        );
    }

    #[test]
    fn every_own_mats_price_is_above_zero() {
        let costs = Materials::Cost {
            all: 1_000,
            without_crystals: 1_000,
        };
        // The floor is always above the materials, so there's always
        // something left.
        let prices = work_out(&rule(), Some(500), &costs, none());
        assert_eq!(prices.standard, Some(1_200));
        assert_eq!(prices.own_mats, Some(200));
        // With no margin and no crystals nothing is left: no price, not 0.
        let no_margin = Rule {
            margin: Percent::from(0.0),
            ..rule()
        };
        let prices = work_out(&no_margin, Some(500), &costs, none());
        assert_eq!(prices.standard, Some(1_000));
        assert_eq!(prices.own_mats, None);
    }

    #[test]
    fn with_no_floor_yet() {
        let unlisted = Materials::Unlisted(vec![46246]);
        // A material has no listing: the floor from the last run that had
        // every material stays, and the materials count as what they came to
        // then, which is the 75,917 between the two prices in the file.
        let before = Prices {
            standard: Some(91_482),
            own_mats: Some(15_565),
            min_price: Some(91_482),
        };
        assert_eq!(work_out(&rule(), Some(89_852), &unlisted, before), before);
        let dearer = work_out(&rule(), Some(120_000), &unlisted, before);
        assert_eq!(dearer.standard, Some(119_400));
        assert_eq!(dearer.own_mats, Some(119_400 - 75_917));
        assert_eq!(dearer.min_price, Some(91_482));
        // When the standard price falls, the own-materials price falls with
        // it and stays below it.
        let low = Prices {
            standard: Some(500),
            own_mats: Some(450),
            min_price: Some(300),
        };
        assert_eq!(
            work_out(&rule(), Some(400), &unlisted, low).own_mats,
            Some(348)
        );
        // An earlier run left the two prices level, so nothing says what
        // the materials came to: Ask, not the standard price over again.
        let level = Prices {
            standard: Some(500),
            own_mats: Some(500),
            min_price: Some(300),
        };
        let prices = work_out(&rule(), Some(400), &unlisted, level);
        assert_eq!((prices.standard, prices.own_mats), (Some(398), None));

        // It has never had a floor: Ask, whatever the market says.
        let never = Prices {
            standard: Some(380_000),
            own_mats: Some(90_000),
            min_price: None,
        };
        assert_eq!(work_out(&rule(), Some(89_852), &unlisted, never), none());

        let (game, mut market) = (game(), rapier_market());
        market.remove(&46246);
        assert_eq!(
            materials_cost(&game.recipes[&49263], &market),
            Materials::Unlisted(vec![46246])
        );
        market.insert(46246, listing(1, 0, 0, 0));
        assert_eq!(
            materials_cost(&game.recipes[&49263], &market),
            Materials::Unlisted(vec![46246])
        );
    }

    #[test]
    fn a_sudden_rise_is_held_at_the_limit() {
        let costs = Materials::Cost {
            all: 12_000,
            without_crystals: 11_000,
        };
        // The Everkeep Sofa on 30 Dec 2026: 73,530 last time, and now one
        // listing on the whole board, at 299,999.
        let before = Prices {
            standard: Some(73_530),
            own_mats: Some(62_530),
            min_price: Some(14_400),
        };
        // With no max_rise in shop.toml the price follows the market.
        let free = work_out(&rule(), Some(299_999), &costs, before);
        assert_eq!(free.standard, Some(298_500));
        // With max_rise = 30 it stops at 73,530 plus 30%.
        let held = work_out(&capped(), Some(299_999), &costs, before);
        assert_eq!(held.standard, Some(95_589));
        assert_eq!(held.own_mats, Some(95_589 - 11_000));
        assert_eq!(held.min_price, Some(14_400));
        // A rise inside the limit isn't touched.
        let small = work_out(&capped(), Some(90_000), &costs, before);
        assert_eq!(small.standard, Some(89_550));
        // The next run starts from the held price, so a market that stays
        // up is reached in steps.
        let next = work_out(&capped(), Some(299_999), &costs, held);
        assert_eq!(next.standard, Some(124_266));
    }

    #[test]
    fn the_limit_never_stops_a_fall_or_the_floor() {
        let costs = Materials::Cost {
            all: 12_000,
            without_crystals: 11_000,
        };
        let before = Prices {
            standard: Some(73_530),
            own_mats: Some(62_530),
            min_price: Some(14_400),
        };
        // A price falls as far as the market says in one run, down to the
        // floor.
        let fallen = work_out(&capped(), Some(20_000), &costs, before);
        assert_eq!(fallen.standard, Some(19_900));
        let floored = work_out(&capped(), Some(2_298), &costs, before);
        assert_eq!(floored.standard, Some(14_400));

        // The materials have gone up so far that the floor is above the
        // limit: the floor wins, as selling under cost is the worse mistake.
        let dear = Materials::Cost {
            all: 100_000,
            without_crystals: 99_000,
        };
        let lifted = work_out(&capped(), Some(299_999), &dear, before);
        assert_eq!(lifted.standard, Some(120_000));
        assert_eq!(lifted.min_price, Some(120_000));

        // An item with no price yet has nothing to rise from.
        let new = work_out(&capped(), Some(299_999), &costs, none());
        assert_eq!(new.standard, Some(298_500));
    }

    #[test]
    fn an_item_nobody_is_selling_keeps_its_price() {
        let costs = Materials::Cost {
            all: 76_235,
            without_crystals: 75_917,
        };
        let before = Prices {
            standard: Some(95_000),
            own_mats: Some(19_000),
            min_price: Some(90_000),
        };
        // The floor is still worked out, and the price is still for sale.
        let kept = work_out(&rule(), None, &costs, before);
        assert_eq!(kept.standard, Some(95_000));
        assert_eq!(kept.own_mats, Some(95_000 - 75_917));
        assert_eq!(kept.min_price, Some(91_482));
        // If the floor has passed the price it kept, the floor wins.
        let low = Prices {
            standard: Some(89_403),
            ..before
        };
        assert_eq!(work_out(&rule(), None, &costs, low).standard, Some(91_482));
        // Never priced and nothing to price it from: Ask, with its floor
        // ready for when there is.
        let new = work_out(&rule(), None, &costs, none());
        assert_eq!((new.standard, new.own_mats), (None, None));
        assert_eq!(new.min_price, Some(91_482));
    }

    #[test]
    fn times_in_utc() {
        assert_eq!(iso_time(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_time(951_782_400_000), "2000-02-29T00:00:00Z");
        assert_eq!(iso_time(NOW), "2026-11-23T10:26:49Z");
        assert_eq!(iso_time(4_102_444_799_000), "2099-12-31T23:59:59Z");
        // And back again, to the second.
        for ms in [0, 951_782_400_000, NOW, 4_102_444_799_000] {
            assert_eq!(ms_of(&iso_time(ms)), Some(ms / 1000 * 1000));
        }
        for wrong in [
            "",
            "yesterday",
            "2026-11-23",
            "2026-11-23 10:26:49Z",
            "2026-13-23T10:26:49Z",
            "2026-11-23T10:26:49+",
            "2026-11-23T10:2x:49Z",
        ] {
            assert_eq!(ms_of(wrong), None, "{wrong}");
        }
    }

    /// A shop folder with the test game's three items in it: the Rapier and
    /// the gemdraught priced from the market, and the stage hand-set.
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
standard = 50_000
"#,
        )
        .unwrap();
        fill::run(&folder, &game()).unwrap();
        folder
    }

    fn shop_market() -> HashMap<u32, Board> {
        let mut market = rapier_market();
        market.insert(49263, listing(NOW - 3 * HOUR, 89_852, 0, 89_852));
        // Only NQ listed, but the shop sells it HQ.
        market.insert(49234, listing(NOW - 10 * 24 * HOUR, 300, 300, 0));
        market
    }

    #[test]
    fn works_out_a_whole_shop() {
        let folder = shop("whole-shop");
        let contents = folder.read().unwrap();
        let stock = Stock::from_toml(&contents.stock_toml).unwrap();
        let game = game();
        let (wanted, mut kept) = wanted_items(&contents, &stock, &game, Which::All, NOW);
        assert_eq!(wanted.len(), 2);
        let priced = price_all(&rule(), wanted, &game, &shop_market(), NOW, &mut kept);

        assert_eq!(priced[0].label, "Courtly Lover's Rapier (HQ)");
        assert_eq!(priced[0].path, "stock/arms/courtly-lovers-rapier.toml");
        assert_eq!(priced[0].after.standard, Some(91_482));
        assert_eq!(priced[0].after.own_mats, Some(15_565));
        assert_eq!(ago(priced[0].age_ms.unwrap()), "3 hours ago");

        // Nothing to price the gemdraught from, and it has never had a
        // price: Ask, with its floor worked out. One craft is 1,732 + 60 and
        // makes 3: 597 each, plus 20%, rounded up.
        assert_eq!(priced[1].cheapest, None);
        assert_eq!(
            priced[1].unlisted.as_deref(),
            Some("no HQ listings on Sagittarius right now")
        );
        assert_eq!(priced[1].after.standard, None);
        assert_eq!(priced[1].after.min_price, Some(717));
        assert_eq!(priced[1].yields, 3);
        assert_eq!(ago(priced[1].age_ms.unwrap()), "10 days ago");

        assert_eq!(
            kept,
            [(
                "Semicircular Outdoor Stage".to_string(),
                "auto_price = false, so its prices are the ones in stock.toml".to_string()
            )]
        );
        fs::remove_dir_all(&folder.root).unwrap();
    }

    #[test]
    fn the_report_names_a_price_that_was_held() {
        let folder = shop("held-back");
        let contents = folder.read().unwrap();
        let stock = Stock::from_toml(&contents.stock_toml).unwrap();
        let game = game();
        // The Rapier was 100,000, and the only one on the board is now
        // 300,000.
        let mut market = shop_market();
        market.insert(49263, listing(NOW - 3 * HOUR, 300_000, 0, 300_000));
        let wanted = |before: u64| {
            let (mut wanted, _) = wanted_items(&contents, &stock, &game, Which::All, NOW);
            wanted[0].before.standard = Some(before);
            wanted
        };

        let priced = price_all(&capped(), wanted(100_000), &game, &market, NOW, &mut vec![]);
        assert_eq!(priced[0].after.standard, Some(130_000));
        assert_eq!(held_back(&capped(), &priced[0]), Some((298_500, 130_000)));
        // The gemdraught has nothing to price it from, so nothing held it.
        assert_eq!(held_back(&capped(), &priced[1]), None);

        // A rise the limit allows isn't reported, and neither is any rise
        // when shop.toml sets no limit.
        let priced = price_all(&capped(), wanted(250_000), &game, &market, NOW, &mut vec![]);
        assert_eq!(priced[0].after.standard, Some(298_500));
        assert_eq!(held_back(&capped(), &priced[0]), None);
        let priced = price_all(&rule(), wanted(100_000), &game, &market, NOW, &mut vec![]);
        assert_eq!(priced[0].after.standard, Some(298_500));
        assert_eq!(held_back(&rule(), &priced[0]), None);
        fs::remove_dir_all(&folder.root).unwrap();
    }

    #[test]
    fn writes_the_prices_into_the_item_files() {
        let folder = shop("writes");
        let game = game();
        let run = |dry_run: bool, now: u64| {
            let contents = folder.read().unwrap();
            let stock = Stock::from_toml(&contents.stock_toml).unwrap();
            let (wanted, kept) = wanted_items(&contents, &stock, &game, Which::All, now);
            finish(
                &folder,
                &rule(),
                (wanted, kept),
                &game,
                &shop_market(),
                now,
                dry_run,
            )
            .unwrap()
        };
        let before = folder.read().unwrap().items;

        // A dry run writes nothing.
        assert_eq!(run(true, NOW), 0);
        assert_eq!(folder.read().unwrap().items, before);

        // A real one writes both files: the Rapier's prices, and the
        // gemdraught's floor.
        assert_eq!(run(false, NOW), 2);
        let contents = folder.read().unwrap();
        let rapier = contents
            .text_of("stock/arms/courtly-lovers-rapier.toml")
            .unwrap();
        assert!(rapier.ends_with(
            "[pricing]\nstandard = 91_482\nown_mats = 15_565\nmin_price = 91_482\n\n[market]\nworld = \"Sagittarius\"\nupdated = \"2026-11-23T10:26:49Z\"\nsource = \"universalis\"\n"
        ), "{rapier}");
        let gemdraught = contents
            .text_of("stock/consumables/grade-4-gemdraught-of-strength.toml")
            .unwrap();
        // Nothing to price it from yet, so [market] waits too.
        assert!(
            gemdraught.ends_with("[pricing]\nmin_price = 717\n"),
            "{gemdraught}"
        );
        // The hand-set stage's file is never touched.
        assert_eq!(
            contents.text_of("stock/housing/semicircular-outdoor-stage.toml"),
            before
                .iter()
                .find(|(path, _)| path.contains("stage"))
                .map(|(_, text)| text.as_str())
        );
        // The folder is still one the orders service takes.
        let catalogue = contents.catalogue().unwrap();
        assert!(catalogue.problems.is_empty(), "{:?}", catalogue.problems);
        assert_eq!(catalogue.items[0].standard, Some(91_482));
        assert_eq!(catalogue.items[1].standard, None);

        // The same market an hour later only moves the Rapier's time on.
        assert_eq!(run(false, NOW + HOUR), 1);
        fs::remove_dir_all(&folder.root).unwrap();
    }

    #[test]
    fn only_new_items_are_priced_between_full_runs() {
        let folder = shop("new-items");
        let path = "stock/arms/courtly-lovers-rapier.toml";
        let game = game();
        let wanted = |folder: &Folder, which| {
            let contents = folder.read().unwrap();
            let stock = Stock::from_toml(&contents.stock_toml).unwrap();
            let (wanted, _) = wanted_items(&contents, &stock, &game, which, NOW);
            wanted.into_iter().map(|w| w.id).collect::<Vec<_>>()
        };
        // Neither has been priced yet.
        assert_eq!(wanted(&folder, Which::New), [49263, 49234]);

        // The Rapier was priced an hour ago: it waits for the full run.
        let text = folder.read().unwrap().text_of(path).unwrap().to_string();
        let priced = |updated: u64| {
            files::with_prices(
                path,
                &text,
                Prices {
                    standard: Some(91_482),
                    own_mats: Some(15_565),
                    min_price: Some(91_482),
                },
                Some(&files::Market {
                    world: "Sagittarius".to_string(),
                    updated: iso_time(updated),
                }),
            )
            .unwrap()
        };
        fs::write(folder.root.join(path), priced(NOW - HOUR)).unwrap();
        assert_eq!(wanted(&folder, Which::New), [49234]);
        assert_eq!(wanted(&folder, Which::All), [49263, 49234]);

        // Priced over a week ago, as an item put back on sale may be: it
        // counts as new again.
        fs::write(folder.root.join(path), priced(NOW - 8 * 24 * HOUR)).unwrap();
        assert_eq!(wanted(&folder, Which::New), [49263, 49234]);
        let file = ItemFile::from_toml(&priced(NOW - 8 * 24 * HOUR)).unwrap();
        assert_eq!(old_market(&file, NOW).as_deref(), Some("8 days ago"));
        let file = ItemFile::from_toml(&priced(NOW - HOUR)).unwrap();
        assert_eq!(old_market(&file, NOW), None);
        fs::remove_dir_all(&folder.root).unwrap();
    }

    #[test]
    fn says_what_is_missing() {
        let folder = sample("rule");
        let mut config = folder.read().unwrap().config;
        let rule = Rule::from_config(&config).unwrap();
        assert_eq!(rule.world, "Cerberus");
        assert_eq!(
            (rule.undercut, rule.margin),
            (Percent(5_000), Percent(200_000))
        );
        config.prices = None;
        assert!(
            Rule::from_config(&config)
                .err()
                .unwrap()
                .contains("no [prices] section")
        );
        fs::remove_dir_all(&folder.root).unwrap();
    }

    #[test]
    fn ages_in_words() {
        assert_eq!(ago(0), "just now");
        assert_eq!(ago(60_000), "1 minute ago");
        assert_eq!(ago(45 * 60_000), "45 minutes ago");
        assert_eq!(ago(HOUR), "1 hour ago");
        assert_eq!(ago(47 * HOUR), "47 hours ago");
        assert_eq!(ago(48 * HOUR), "2 days ago");
    }
}
