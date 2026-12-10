//! An item file: one item's details from the game, and its prices from the
//! market. This module reads and checks one.
//!
//! shop-tools writes every item file and is the only thing that does: the
//! name, quality, stack size and the rest come from the game's data, and the
//! prices from the market board. Each file sits in its category's folder
//! (see `ids::StockPath`), and the orders service finds it by the ID inside.
//! What the owner decides about the item is in its `stock.toml` entry
//! instead (see `stock`).
//!
//! The orders service and shop-tools both read the files through here, so
//! `shop-tools check` reports exactly the problems the orders service would.
//! It needs shop-core's `toml` feature, and it only ever sees a file's text.

use crate::api::LodestoneId;
use crate::ids::ItemId;
use crate::stock::Entry;
use serde::Deserialize;

fn one() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemFile {
    pub item: Details,
    /// Only items priced from the market have prices here. A hand-set item's
    /// prices are in its `stock.toml` entry.
    #[serde(default)]
    pub pricing: Pricing,
    /// Where and when the prices were worked out.
    #[serde(default)]
    pub market: Option<Market>,
}

/// What the game says about the item (`[item]`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Details {
    /// The game's item ID, the same as in the item's `stock.toml` entry.
    pub id: ItemId,
    /// The in-game name.
    pub name: String,
    /// Sold in high quality: true whenever the game makes an HQ version.
    #[serde(default)]
    pub hq: bool,
    /// The game's stack size: above 1 means the item stacks.
    #[serde(default = "one")]
    pub stack: u32,
    /// How many one craft makes.
    #[serde(default = "one")]
    pub yields: u32,
    /// The Eorzea Database ID, e.g. "6246afd2ba5".
    #[serde(default)]
    pub lodestone: Option<LodestoneId>,
    /// The game's icon number.
    #[serde(default)]
    pub icon: Option<u32>,
    #[serde(default)]
    pub ilvl: Option<u16>,
    /// Level needed to equip it.
    #[serde(default)]
    pub level: Option<u16>,
    /// Who can use it, e.g. "RDM" or "PLD WAR DRK GNB".
    #[serde(default)]
    pub jobs: Option<String>,
}

/// The item's prices from the market (`[pricing]`), each for one item.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pricing {
    /// The price with the shop's own materials: the market price, never below
    /// `min_price`. Left out, the item shows "Ask".
    #[serde(default)]
    pub standard: Option<u64>,
    /// The price when the buyer brings the materials.
    #[serde(default)]
    pub own_mats: Option<u64>,
    /// The floor under the standard price: what all the materials cost, plus
    /// the margin from shop.toml. The page is never sent it.
    #[serde(default)]
    pub min_price: Option<u64>,
}

/// Where the prices came from (`[market]`). The page is never sent it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Market {
    pub world: String,
    /// When the prices were worked out, in UTC, like `2026-11-23T10:26:49Z`.
    pub updated: String,
    pub source: String,
}

impl ItemFile {
    /// Reads an item file. The error explains every problem found, one per
    /// line.
    pub fn from_toml(text: &str) -> Result<ItemFile, String> {
        let file: ItemFile = toml::from_str(text).map_err(|e| e.to_string())?;
        let problems = file.problems();
        if problems.is_empty() {
            Ok(file)
        } else {
            Err(problems.join("\n"))
        }
    }

    fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.item.name.trim().is_empty() {
            out.push("[item] needs a name".to_string());
        }
        if self.item.stack == 0 {
            out.push("[item] stack is 0, but every item stacks to at least 1".to_string());
        }
        if self.item.yields == 0 {
            out.push("[item] yields is 0, but a craft makes at least 1".to_string());
        }
        out
    }

    /// What's wrong with the file as the file of `entry`, if anything. The
    /// prices are only checked for an item priced from the market: a hand-set
    /// item's prices are its entry's, which `stock` has checked already.
    pub fn problems_for(&self, entry: &Entry) -> Vec<String> {
        let mut out = Vec::new();
        if self.item.id != entry.id {
            out.push(format!(
                "[item] id is {}, which isn't the entry's ({})",
                self.item.id, entry.id
            ));
        }
        if entry.hand_set() {
            return out;
        }
        let Pricing {
            standard,
            own_mats,
            min_price,
        } = self.pricing;
        // A price of 0 would look free. Left out, the item shows "Ask".
        if standard == Some(0) {
            out.push("[pricing] standard is 0; an item with no price leaves it out".to_string());
        }
        if own_mats == Some(0) {
            out.push("[pricing] own_mats is 0; an item with no such price leaves it out".into());
        }
        if let (Some(standard), Some(floor)) = (standard, min_price)
            && standard < floor
        {
            out.push(format!(
                "[pricing] standard ({standard}) is below min_price ({floor})"
            ));
        }
        match (own_mats, standard) {
            (Some(own), Some(standard)) if own > standard => out.push(format!(
                "[pricing] own_mats ({own}) is more than standard ({standard})"
            )),
            // With no standard price the item shows "Ask", whoever brings the
            // materials.
            (Some(_), None) => {
                out.push("[pricing] own_mats needs a standard price beside it".to_string())
            }
            _ => {}
        }
        out
    }
}

// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stock::Stock;

    const RAPIER: &str = include_str!("../tests/sample-shop/stock/arms/sample-rapier.toml");
    const GEMDRAUGHT: &str =
        include_str!("../tests/sample-shop/stock/consumables/sample-gemdraught.toml");
    const STAGE: &str = include_str!("../tests/sample-shop/stock/housing/sample-stage.toml");

    fn entry(id: u32) -> Entry {
        Stock::from_toml(include_str!("../tests/sample-shop/stock.toml"))
            .unwrap()
            .entry(ItemId::new(id).unwrap())
            .unwrap()
            .clone()
    }

    #[test]
    fn the_sample_items_read_cleanly() {
        let rapier = ItemFile::from_toml(RAPIER).unwrap();
        assert_eq!(rapier.item.name, "Sample Rapier");
        assert!(rapier.item.hq);
        // Gear leaves these out, as both are 1.
        assert_eq!((rapier.item.stack, rapier.item.yields), (1, 1));
        assert_eq!(rapier.pricing.standard, Some(380_000));
        assert_eq!(rapier.pricing.own_mats, Some(90_000));
        assert_eq!(rapier.pricing.min_price, Some(82_300));
        assert_eq!(rapier.market.as_ref().unwrap().world, "Cerberus");
        assert!(rapier.problems_for(&entry(900_001)).is_empty());

        let gemdraught = ItemFile::from_toml(GEMDRAUGHT).unwrap();
        assert_eq!((gemdraught.item.stack, gemdraught.item.yields), (999, 3));

        // A hand-set item's file has no prices of its own.
        let stage = ItemFile::from_toml(STAGE).unwrap();
        assert_eq!(stage.pricing, Pricing::default());
        assert!(!stage.item.hq);
        assert!(stage.problems_for(&entry(900_007)).is_empty());
    }

    #[test]
    fn mistakes_are_reported() {
        let typo = RAPIER.replacen("standard = ", "standrad = ", 1);
        assert!(ItemFile::from_toml(&typo).unwrap_err().contains("standrad"));

        let nameless = RAPIER.replacen("name = \"Sample Rapier\"", "name = \" \"", 1);
        assert!(ItemFile::from_toml(&nameless).unwrap_err().contains("name"));

        let none = GEMDRAUGHT.replacen("yields = 3", "yields = 0", 1);
        assert!(ItemFile::from_toml(&none).unwrap_err().contains("yields"));

        let lodestone = RAPIER.replacen("lodestone = \"", "lodestone = \"zz", 1);
        let err = ItemFile::from_toml(&lodestone).unwrap_err();
        assert!(err.contains("Eorzea Database item ID"), "{err}");
    }

    #[test]
    fn market_prices_are_checked_against_the_entry() {
        let rapier = entry(900_001);
        let problems = |text: &str| ItemFile::from_toml(text).unwrap().problems_for(&rapier);

        let wrong = problems(GEMDRAUGHT);
        assert!(wrong[0].contains("isn't the entry's"), "{wrong:?}");

        let below = problems(&RAPIER.replacen("standard = 380_000", "standard = 80_000", 1));
        assert!(
            below.iter().any(|p| p.contains("below min_price")),
            "{below:?}"
        );

        let free = problems(&RAPIER.replacen("standard = 380_000", "standard = 0", 1));
        assert!(free.iter().any(|p| p.contains("standard is 0")), "{free:?}");

        let dearer = problems(&RAPIER.replacen("own_mats = 90_000", "own_mats = 390_000", 1));
        assert!(
            dearer.iter().any(|p| p.contains("more than standard")),
            "{dearer:?}"
        );

        // No standard price is "Ask", and then there's no own-mats price
        // either.
        let ask = problems(&RAPIER.replacen("standard = 380_000", "", 1));
        assert!(
            ask.iter().any(|p| p.contains("needs a standard price")),
            "{ask:?}"
        );

        // A hand-set item's prices are its entry's, so its file's are left
        // alone.
        let mut by_hand = rapier.clone();
        by_hand.auto_price = false;
        let file = ItemFile::from_toml(&RAPIER.replacen("standard = 380_000", "standard = 0", 1));
        assert!(file.unwrap().problems_for(&by_hand).is_empty());
    }
}
