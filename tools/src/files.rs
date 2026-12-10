//! The text of item files: a new one written whole, and the changes
//! shop-tools makes to one that's already there.
//!
//! shop-tools is the only thing that writes item files. `fill` and `migrate`
//! write a new item's file whole, `fill` brings a file's `[item]` up to date
//! with the game, and `prices` writes `[pricing]` and `[market]`. A change to
//! a file goes through toml_edit and touches only the values that differ, so
//! a file whose item hasn't changed stays byte for byte as it was, and the
//! orders service has nothing to reload.
//!
//! This module only makes text. folder.rs puts it on disk.

use crate::game::Details;
use shop_core::api::grouped;
use toml_edit::{DocumentMut, Item as TomlItem, Table, Value};

const HEADER: &str = "\
# Written by shop-tools: never edited by hand. The orders service reloads it
# within a minute of a change.
# [item] comes from the game's data (shop-tools fill).
";

const PRICING_COMMENT: &str = "
# The prices of one, from the market board (shop-tools prices). min_price is
# the floor: what all the materials cost, plus the margin in shop.toml.
";

/// What `[market] source` says. Universalis is the only source there is.
pub const SOURCE: &str = "universalis";

/// An item's prices from the market, each for one item, as `[pricing]` holds
/// them. A price that's None is left out of the file.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Prices {
    /// Left out, the item shows "Ask".
    pub standard: Option<u64>,
    pub own_mats: Option<u64>,
    /// The floor under the standard price.
    pub min_price: Option<u64>,
}

/// Where and when prices were worked out, as `[market]` holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct Market {
    pub world: String,
    /// In UTC, like `2026-11-23T10:26:49Z`.
    pub updated: String,
}

/// A new item's file, whole. `prices` is for `migrate`, which carries over
/// the prices shop.toml had; `fill` passes None, and `prices` adds them on
/// its next run.
pub fn new_file(details: &Details, prices: Option<Prices>) -> String {
    let mut text = String::from(HEADER);
    text.push_str("[item]\n");
    text.push_str(&format!("id = {}\n", details.id));
    text.push_str(&format!("name = {}\n", quoted(&details.name)));
    if details.hq {
        text.push_str("hq = true\n");
    }
    // Gear leaves these out, as both are 1 when they aren't written.
    if details.stack > 1 {
        text.push_str(&format!(
            "stack = {:<15}# the game's stack size: above 1 means it stacks\n",
            details.stack
        ));
    }
    if details.yields > 1 {
        text.push_str(&format!(
            "yields = {:<14}# one craft makes {}, so it is sold in {}s\n",
            details.yields, details.yields, details.yields
        ));
    }
    if let Some(lodestone) = &details.lodestone {
        text.push_str(&format!("lodestone = {}\n", quoted(lodestone.as_str())));
    }
    if let Some(icon) = details.icon {
        text.push_str(&format!("icon = {icon}\n"));
    }
    if let Some(ilvl) = details.ilvl {
        text.push_str(&format!("ilvl = {ilvl}\n"));
    }
    if let Some(level) = details.level {
        text.push_str(&format!("level = {level}\n"));
    }
    if let Some(jobs) = &details.jobs {
        text.push_str(&format!("jobs = {}\n", quoted(jobs)));
    }
    let Some(prices) = prices.filter(|prices| *prices != Prices::default()) else {
        return text;
    };
    text.push_str(PRICING_COMMENT);
    text.push_str("[pricing]\n");
    for (key, gil) in [
        ("standard", prices.standard),
        ("own_mats", prices.own_mats),
        ("min_price", prices.min_price),
    ] {
        if let Some(gil) = gil {
            text.push_str(&format!("{key} = {}\n", grouped(gil, '_')));
        }
    }
    text
}

/// `text` as a TOML string, quoted and escaped.
pub fn quoted(text: &str) -> String {
    Value::from(text).to_string().trim().to_string()
}

fn parse(path: &str, text: &str) -> Result<DocumentMut, String> {
    text.parse()
        .map_err(|e| format!("{path} isn't valid TOML:\n{e}"))
}

/// The file with its `[item]` brought up to date with the game: the name,
/// quality, stack size, yield, Eorzea Database ID, icon, item level, level
/// and jobs. Something the game's data doesn't give is left as it is, so a
/// detail is never lost to a gap in the data. None when nothing differs.
pub fn with_details(path: &str, text: &str, details: &Details) -> Result<Option<String>, String> {
    let mut doc = parse(path, text)?;
    let item = doc
        .get_mut("item")
        .and_then(TomlItem::as_table_mut)
        .ok_or_else(|| format!("{path} has no [item] section"))?;

    set(item, "name", Value::from(details.name.as_str()), "id");
    set_or_remove(item, "hq", details.hq.then(|| Value::from(true)), "name");
    let after_quality = if details.hq { "hq" } else { "name" };
    set_or_remove(
        item,
        "stack",
        (details.stack > 1).then(|| Value::from(i64::from(details.stack))),
        after_quality,
    );
    let after_stack = if details.stack > 1 {
        "stack"
    } else {
        after_quality
    };
    set_or_remove(
        item,
        "yields",
        (details.yields > 1).then(|| Value::from(i64::from(details.yields))),
        after_stack,
    );
    let mut last = if details.yields > 1 {
        "yields"
    } else {
        after_stack
    };
    for (key, value) in [
        (
            "lodestone",
            details
                .lodestone
                .as_ref()
                .map(|id| Value::from(id.as_str())),
        ),
        (
            "icon",
            details.icon.map(|icon| Value::from(i64::from(icon))),
        ),
        (
            "ilvl",
            details.ilvl.map(|ilvl| Value::from(i64::from(ilvl))),
        ),
        (
            "level",
            details.level.map(|level| Value::from(i64::from(level))),
        ),
        ("jobs", details.jobs.as_deref().map(Value::from)),
    ] {
        if let Some(value) = value {
            set(item, key, value, last);
        }
        if item.contains_key(key) {
            last = key;
        }
    }

    let after = doc.to_string();
    Ok((after != text).then_some(after))
}

/// The file with these prices in `[pricing]`, and `[market]` saying where
/// and when they were worked out. `market` is None for a run that had no
/// listing to price the item from: `[market]` then stays as it was, so the
/// file still says when the item's price last came from the market.
pub fn with_prices(
    path: &str,
    text: &str,
    prices: Prices,
    market: Option<&Market>,
) -> Result<String, String> {
    let mut doc = parse(path, text)?;
    if !doc.contains_table("pricing") {
        let mut table = Table::new();
        table.decor_mut().set_prefix(PRICING_COMMENT);
        doc.insert("pricing", TomlItem::Table(table));
    }
    let pricing = doc
        .get_mut("pricing")
        .and_then(TomlItem::as_table_mut)
        .ok_or_else(|| format!("{path}: [pricing] isn't a section"))?;
    let gil = |gil: u64| -> Value {
        grouped(gil, '_')
            .parse()
            .expect("digits and underscores are a valid TOML number")
    };
    set_or_remove(pricing, "standard", prices.standard.map(gil), "");
    set_or_remove(pricing, "own_mats", prices.own_mats.map(gil), "standard");
    let after = if pricing.contains_key("own_mats") {
        "own_mats"
    } else {
        "standard"
    };
    set_or_remove(pricing, "min_price", prices.min_price.map(gil), after);

    if let Some(market) = market {
        if !doc.contains_table("market") {
            let mut table = Table::new();
            table.decor_mut().set_prefix("\n");
            doc.insert("market", TomlItem::Table(table));
        }
        let table = doc
            .get_mut("market")
            .and_then(TomlItem::as_table_mut)
            .ok_or_else(|| format!("{path}: [market] isn't a section"))?;
        set(table, "world", Value::from(market.world.as_str()), "");
        set(
            table,
            "updated",
            Value::from(market.updated.as_str()),
            "world",
        );
        set(table, "source", Value::from(SOURCE), "updated");
    }
    Ok(doc.to_string())
}

fn set_or_remove(table: &mut Table, key: &str, value: Option<Value>, after: &str) {
    match value {
        Some(value) => set(table, key, value, after),
        None => {
            table.remove(key);
        }
    }
}

/// Sets `key`. A value that's already right is left exactly as it's written,
/// and a comment after the old value stays. A new key goes straight after
/// `after`, or first when there's no such key.
fn set(table: &mut Table, key: &str, mut value: Value, after: &str) {
    if let Some(old) = table.get_mut(key) {
        if let Some(old_value) = old.as_value() {
            if same(old_value, &value) {
                return;
            }
            *value.decor_mut() = old_value.decor().clone();
        }
        *old = TomlItem::Value(value);
        return;
    }
    let keys: Vec<String> = table.iter().map(|(k, _)| k.to_string()).collect();
    let at = keys.iter().position(|k| k == after).map_or(0, |i| i + 1);
    let moved: Vec<_> = keys[at..]
        .iter()
        .filter_map(|k| table.remove_entry(k))
        .collect();
    table.insert(key, TomlItem::Value(value));
    for (k, item) in moved {
        table.insert_formatted(&k, item);
    }
}

/// Whether two values mean the same, however they're written (91482 and
/// 91_482 do).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::String(a), Value::String(b)) => a.value() == b.value(),
        (Value::Integer(a), Value::Integer(b)) => a.value() == b.value(),
        (Value::Boolean(a), Value::Boolean(b)) => a.value() == b.value(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::tests::game;
    use shop_core::item::ItemFile;

    const RAPIER: &str = "\
# Written by shop-tools: never edited by hand. The orders service reloads it
# within a minute of a change.
# [item] comes from the game's data (shop-tools fill).
[item]
id = 49263
name = \"Courtly Lover's Rapier\"
hq = true
lodestone = \"6246afd2ba5\"
icon = 36880
ilvl = 770
level = 100
jobs = \"RDM\"
";

    #[test]
    fn a_new_file_reads_back_as_the_item() {
        let game = game();
        let rapier = game.details(49263).unwrap();
        let text = new_file(&rapier, None);
        assert_eq!(text, RAPIER);
        let read = ItemFile::from_toml(&text).unwrap();
        assert_eq!(read.item.id.get(), 49263);
        assert_eq!(read.item.name, "Courtly Lover's Rapier");
        assert!(read.item.hq);
        assert_eq!((read.item.stack, read.item.yields), (1, 1));
        assert_eq!(read.pricing, Default::default());
        assert_eq!(read.market, None);

        // An item that stacks says so, as the game does.
        let text = new_file(&game.details(49234).unwrap(), None);
        assert!(
            text.contains(
                "stack = 999            # the game's stack size: above 1 means it stacks\n"
            )
        );
        assert!(text.contains("yields = 3             # one craft makes 3, so it is sold in 3s\n"));
        let read = ItemFile::from_toml(&text).unwrap();
        assert_eq!((read.item.stack, read.item.yields), (999, 3));

        // No HQ version: the line is left out, and so is the ID that isn't
        // one.
        let text = new_file(&game.details(51271).unwrap(), None);
        assert!(!text.contains("hq") && !text.contains("lodestone"));
        assert!(!ItemFile::from_toml(&text).unwrap().item.hq);
    }

    #[test]
    fn migrated_prices_go_in_with_a_new_file() {
        let game = game();
        let text = new_file(
            &game.details(49263).unwrap(),
            Some(Prices {
                standard: Some(380_000),
                own_mats: Some(90_000),
                min_price: Some(82_300),
            }),
        );
        assert!(
            text.ends_with(
                "[pricing]\nstandard = 380_000\nown_mats = 90_000\nmin_price = 82_300\n"
            )
        );
        let read = ItemFile::from_toml(&text).unwrap();
        assert_eq!(read.pricing.standard, Some(380_000));
        assert_eq!(read.pricing.min_price, Some(82_300));
        // No prices to carry over: no empty section.
        assert_eq!(
            new_file(&game.details(49263).unwrap(), Some(Prices::default())),
            RAPIER
        );
    }

    #[test]
    fn a_file_that_matches_the_game_is_left_alone() {
        let game = game();
        let rapier = game.details(49263).unwrap();
        assert_eq!(with_details("rapier.toml", RAPIER, &rapier).unwrap(), None);
    }

    #[test]
    fn only_what_the_game_changed_is_rewritten() {
        let game = game();
        let mut rapier = game.details(49263).unwrap();
        // A patch renames it, makes it stack and gives its craft a yield.
        rapier.name = "Courtly Lover's Estoc".to_string();
        rapier.stack = 999;
        rapier.yields = 3;
        rapier.ilvl = Some(780);
        // A gap in the data never takes a detail away.
        rapier.icon = None;
        let priced = format!(
            "{RAPIER}\n[pricing]\nstandard = 91_482      # market price\nmin_price = 91_482\n"
        );
        let after = with_details("rapier.toml", &priced, &rapier)
            .unwrap()
            .unwrap();
        assert_eq!(
            after,
            priced
                .replace("Rapier\"", "Estoc\"")
                .replace("hq = true\n", "hq = true\nstack = 999\nyields = 3\n")
                .replace("ilvl = 770", "ilvl = 780")
        );
        let read = ItemFile::from_toml(&after).unwrap();
        assert_eq!((read.item.stack, read.item.yields), (999, 3));
        assert_eq!(read.item.icon, Some(36880));

        // And back: the lines go again.
        let back = with_details("rapier.toml", &after, &game.details(49263).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(back, priced);
        assert!(with_details("x.toml", "[pricing]\n", &rapier).is_err());
        assert!(with_details("x.toml", "[item", &rapier).is_err());
    }

    #[test]
    fn prices_are_written_into_the_file() {
        let market = Market {
            world: "Sagittarius".to_string(),
            updated: "2026-11-23T10:26:49Z".to_string(),
        };
        let prices = Prices {
            standard: Some(91_482),
            own_mats: Some(15_565),
            min_price: Some(91_482),
        };
        let first = with_prices("rapier.toml", RAPIER, prices, Some(&market)).unwrap();
        assert_eq!(
            first,
            format!(
                "{RAPIER}{PRICING_COMMENT}[pricing]\nstandard = 91_482\nown_mats = 15_565\nmin_price = 91_482\n\n[market]\nworld = \"Sagittarius\"\nupdated = \"2026-11-23T10:26:49Z\"\nsource = \"universalis\"\n"
            )
        );
        let read = ItemFile::from_toml(&first).unwrap();
        assert_eq!(read.pricing.own_mats, Some(15_565));
        assert_eq!(read.market.unwrap().updated, "2026-11-23T10:26:49Z");

        // The same again changes nothing.
        assert_eq!(
            with_prices("rapier.toml", &first, prices, Some(&market)).unwrap(),
            first
        );

        // A price that can't be worked out any more comes out, and a run with
        // no listing leaves [market] as it was.
        let later = with_prices(
            "rapier.toml",
            &first,
            Prices {
                standard: Some(95_000),
                own_mats: None,
                min_price: Some(91_482),
            },
            None,
        )
        .unwrap();
        assert_eq!(
            later,
            first
                .replace("standard = 91_482", "standard = 95_000")
                .replace("own_mats = 15_565\n", "")
        );
        // And goes back in where it belongs.
        assert_eq!(
            with_prices("rapier.toml", &later, prices, None).unwrap(),
            first
        );
    }
}
