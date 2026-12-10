//! The names things in the shop folder go by: an item's ID, a category's
//! key, and where an item's file belongs.
//!
//! The item ID is the one key for an item everywhere: `stock.toml` lists
//! items by it, each item file carries it, the page sends it with an order,
//! and the orders service looks the item up by it. shop-tools, the orders
//! service and the site all use these from shop-core, so they agree on what
//! an ID is and on where each item's file lives.
//!
//! Nothing here reads a file: [`StockPath`] only works out a path as text.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::num::NonZeroU32;

/// The game's own ID for an item, such as 49263 for the Courtly Lover's
/// Rapier. It's never zero, and no item is listed twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemId(NonZeroU32);

impl ItemId {
    /// None for zero, which the game never uses for an item.
    pub fn new(id: u32) -> Option<ItemId> {
        NonZeroU32::new(id).map(ItemId)
    }

    pub fn get(self) -> u32 {
        self.0.get()
    }
}

impl fmt::Display for ItemId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A category's short id, such as `housing`. It names the category's folder
/// of item files and appears in links like `#housing`, so it's kept to
/// lowercase letters, digits and hyphens.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CategoryKey(String);

impl CategoryKey {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for CategoryKey {
    type Error = String;

    fn try_from(key: String) -> Result<Self, String> {
        let tidy = !key.is_empty()
            && key
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !tidy {
            return Err(format!(
                "the category key \"{key}\" should use only lowercase letters, digits and hyphens; it appears in links like #housing"
            ));
        }
        if key == "all" {
            return Err("the category key \"all\" is taken by the All tab; pick another".into());
        }
        Ok(CategoryKey(key))
    }
}

impl From<CategoryKey> for String {
    fn from(key: CategoryKey) -> String {
        key.0
    }
}

impl fmt::Display for CategoryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where an item's file belongs in the shop folder, made from its category
/// and its name: `stock/arms/courtly-lovers-rapier.toml`. shop-tools writes
/// each file there and moves it when the item's category changes, and
/// `shop-tools check` uses the same rule, so the two always agree. The
/// orders service doesn't rely on it: it finds each file by the ID inside.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StockPath(String);

impl StockPath {
    /// The folder of item files, beside `stock.toml`.
    pub const FOLDER: &'static str = "stock";

    pub fn new(category: &CategoryKey, name: &str) -> StockPath {
        StockPath(format!(
            "{}/{}/{}.toml",
            StockPath::FOLDER,
            category.as_str(),
            file_name(name)
        ))
    }

    /// The path, relative to the shop folder, with `/` between its parts.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for StockPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// "Courtly Lover's Rapier" → "courtly-lovers-rapier". Apostrophes go, so a
/// possessive stays one word, and anything else that isn't a letter or digit
/// becomes one hyphen.
fn file_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !matches!(c, '\'' | '\u{2019}' | '\u{2018}') && !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        // A name with no letters or digits at all still needs a file.
        "item".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> Result<CategoryKey, String> {
        CategoryKey::try_from(text.to_string())
    }

    #[test]
    fn item_ids_are_never_zero() {
        assert_eq!(ItemId::new(0), None);
        let id = ItemId::new(49_263).unwrap();
        assert_eq!(id.get(), 49_263);
        assert_eq!(id.to_string(), "49263");
        assert_eq!(serde_json::to_string(&id).unwrap(), "49263");
        assert_eq!(serde_json::from_str::<ItemId>("49263").unwrap(), id);
        assert!(serde_json::from_str::<ItemId>("0").is_err());
        assert!(serde_json::from_str::<ItemId>("-3").is_err());
    }

    #[test]
    fn category_keys_fit_in_a_link() {
        assert_eq!(key("housing").unwrap().as_str(), "housing");
        assert!(key("medicine-2").is_ok());
        for bad in ["", "Housing", "medicine & meals", "arms/..", "all"] {
            assert!(key(bad).is_err(), "{bad}");
        }
        assert!(key("all").unwrap_err().contains("All tab"));
    }

    #[test]
    fn an_item_file_is_named_after_its_item() {
        let arms = key("arms").unwrap();
        assert_eq!(
            StockPath::new(&arms, "Courtly Lover's Rapier").as_str(),
            "stock/arms/courtly-lovers-rapier.toml"
        );
        assert_eq!(
            StockPath::new(&arms, "Courtly Lover\u{2019}s  Rapier ").as_str(),
            "stock/arms/courtly-lovers-rapier.toml"
        );
        assert_eq!(
            StockPath::new(
                &key("consumables").unwrap(),
                "Grade 4 Gemdraught of Strength"
            )
            .as_str(),
            "stock/consumables/grade-4-gemdraught-of-strength.toml"
        );
        // Nothing in a name can step out of its category's folder.
        assert_eq!(
            StockPath::new(&arms, "../../etc/passwd").as_str(),
            "stock/arms/etc-passwd.toml"
        );
        assert_eq!(
            StockPath::new(&arms, "!!!").as_str(),
            "stock/arms/item.toml"
        );
    }
}
