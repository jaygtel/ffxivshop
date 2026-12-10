//! An order as the service accepts it: checked, and priced from the
//! catalogue the service holds, never from anything the browser sent. The
//! checks are the order panel's own (core/src/basket.rs), made again here
//! because anyone can send anything to the service.
//!
//! The page and the service share one catalogue, but a page can stay open
//! while the catalogue changes. So each order says which catalogue its page
//! showed and what one of each item cost there. When that catalogue is no
//! longer the one in use, the order still goes through, priced from today's,
//! unless one of the buyer's own items has changed price or can no longer be
//! ordered. Then it's refused, and the panel loads the shop again, so nobody
//! is ever charged a price they didn't see.

use crate::api::{Ready, Shop, gil};
use crate::basket::{self, EmailOrder, Sold, Totals};

/// One line of the order.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The item's place in the shop's list.
    pub index: usize,
    pub quantity: u32,
    /// The price of one. None is "Ask".
    pub each: Option<u64>,
    /// What the item costs and how it's sold, for the line's amount.
    sold: Sold,
    /// The buyer brings the materials for it.
    own_mats: bool,
}

impl Line {
    /// What the line comes to. None is "Ask": the item has no price, or the
    /// line is for more than one of the game's stacks.
    pub fn amount(&self) -> Option<u64> {
        basket::line_amount(self.sold, self.quantity, self.own_mats)
    }
}

#[derive(Debug, Clone)]
pub struct Order {
    pub lines: Vec<Line>,
    /// Some item in the order has a price for when the buyer brings the
    /// materials, so the panel offered the tick.
    pub mats_offered: bool,
    /// The buyer will bring the materials.
    pub own_mats: bool,
    pub note: String,
    pub character: String,
    pub world: String,
    pub email: String,
    pub totals: Totals,
    pub ready: Ready,
    /// Which catalogue the buyer's page showed. None for an older page,
    /// from before orders said.
    pub revision: Option<String>,
}

impl Order {
    /// How many things are in the order, as the order panel counts them.
    pub fn count(&self) -> u32 {
        self.lines.iter().map(|line| line.quantity).sum()
    }
}

/// Why an order was turned away.
#[derive(Debug, Clone, PartialEq)]
pub struct Refused {
    /// What to tell the buyer.
    pub problem: String,
    /// The shop has changed since the buyer's page loaded it, so the panel
    /// loads it again before the buyer checks the order.
    pub reload: bool,
}

fn refused(problem: impl Into<String>) -> Refused {
    Refused {
        problem: problem.into(),
        reload: false,
    }
}

fn stale(problem: impl Into<String>) -> Refused {
    Refused {
        problem: problem.into(),
        reload: true,
    }
}

/// Checks an order from the panel against the shop.
pub fn check(shop: &Shop, sent: &EmailOrder) -> Result<Order, Refused> {
    if sent.items.is_empty() {
        return Err(refused("Your order is empty. Add something to it first."));
    }
    if sent.items.len() > shop.items.len() {
        return Err(stale(NOT_IN_THE_SHOP));
    }
    let mut lines: Vec<(usize, u32)> = Vec::new();
    for ordered in &sent.items {
        // A page from before the shop moved to IDs names its items.
        let index = match (ordered.id, &ordered.name) {
            (Some(id), _) => shop.item_index(id),
            (None, Some(name)) => shop.item_index_by_name(name),
            (None, None) => None,
        };
        let Some(index) = index else {
            return Err(stale(NOT_IN_THE_SHOP));
        };
        let item = &shop.items[index];
        let sold = Sold::from(item);
        let (step, most) = (basket::step(sold), basket::most_of(sold));
        if !(1..=most).contains(&ordered.quantity) {
            return Err(refused(format!(
                "You can order {step} to {} of {}.",
                gil(u64::from(most)),
                item.name
            )));
        }
        // The panel only ever sends whole crafts. Anything else is from a
        // page that loaded before the item was sold this way.
        if !ordered.quantity.is_multiple_of(step) {
            return Err(stale(format!(
                "{} is made {step} at a time, so it is ordered in {step}s. Reload the page, then check your order and send it again.",
                item.name
            )));
        }
        // The panel never sends an item twice, but if something else does,
        // the two are added together.
        match lines.iter_mut().find(|(i, _)| *i == index) {
            Some((_, quantity)) => *quantity = (*quantity + ordered.quantity).min(most),
            None => lines.push((index, ordered.quantity)),
        }
    }
    if let Some(problem) = sent.details_problem() {
        return Err(refused(problem));
    }

    let mats_offered = basket::mats_offered(shop, &lines);
    let own_mats = sent.own_mats && mats_offered;
    // The page showed another catalogue. That only matters if the price of
    // one of the buyer's own items isn't what the page showed.
    if let Some(shown) = &sent.revision
        && *shown != shop.revision
    {
        for ordered in &sent.items {
            let now = ordered
                .id
                .and_then(|id| shop.item_index(id))
                .and_then(|index| basket::unit_price(Sold::from(&shop.items[index]), own_mats));
            if ordered.each != now {
                return Err(stale(PRICE_CHANGED));
            }
        }
    }

    Ok(Order {
        lines: lines
            .iter()
            .map(|&(index, quantity)| {
                let sold = Sold::from(&shop.items[index]);
                Line {
                    index,
                    quantity,
                    each: basket::unit_price(sold, own_mats),
                    sold,
                    own_mats,
                }
            })
            .collect(),
        mats_offered,
        own_mats,
        note: basket::tidy(&sent.note),
        character: basket::tidy(&sent.character),
        world: basket::tidy_world(&sent.world),
        email: sent.email.trim().to_string(),
        totals: Totals::of(shop, &lines, own_mats),
        ready: basket::longest_wait(shop, &lines),
        revision: sent.revision.clone(),
    })
}

const NOT_IN_THE_SHOP: &str = "Something in your order is no longer in the shop. Reload the page, then check your order and send it again.";

const PRICE_CHANGED: &str = "A price in your order has changed since you opened this page. Reload the page, then check your order and send it again.";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basket::Ordered;
    use crate::catalogue::tests::sample as shop;
    use crate::ids::ItemId;

    const RAPIER: u32 = 900_001;
    const HATCHET: u32 = 900_004;
    const GEMDRAUGHT: u32 = 900_005;
    const STAGE: u32 = 900_007;
    const LANTERN: u32 = 900_008;

    /// An order from the page as it is now: by ID, saying which catalogue
    /// it showed and what one of each cost there.
    fn order(shop: &Shop, items: &[(u32, u32)]) -> EmailOrder {
        priced(shop, items, false)
    }

    fn priced(shop: &Shop, items: &[(u32, u32)], own_mats: bool) -> EmailOrder {
        let lines: Vec<(usize, u32)> = items
            .iter()
            .filter_map(|(id, quantity)| Some((shop.item_index(ItemId::new(*id)?)?, *quantity)))
            .collect();
        let own_mats = own_mats && basket::mats_offered(shop, &lines);
        EmailOrder {
            revision: Some(shop.revision.clone()),
            items: items
                .iter()
                .map(|(id, quantity)| Ordered {
                    id: ItemId::new(*id),
                    name: None,
                    quantity: *quantity,
                    each: ItemId::new(*id)
                        .and_then(|id| shop.item_index(id))
                        .and_then(|index| {
                            basket::unit_price(Sold::from(&shop.items[index]), own_mats)
                        }),
                })
                .collect(),
            own_mats,
            note: " Jet Black,\n please ".into(),
            character: " Mira   Ashwood ".into(),
            world: "cerberus".into(),
            email: " mira@example.com ".into(),
            website: String::new(),
        }
    }

    /// An order from a page from before the shop moved to IDs: by name,
    /// with nothing about what the page showed.
    fn by_name(items: &[(&str, u32)]) -> EmailOrder {
        EmailOrder {
            revision: None,
            items: items
                .iter()
                .map(|(name, quantity)| Ordered {
                    id: None,
                    name: Some(name.to_string()),
                    quantity: *quantity,
                    each: None,
                })
                .collect(),
            character: "Mira Ashwood".into(),
            world: "Cerberus".into(),
            email: "mira@example.com".into(),
            ..EmailOrder::default()
        }
    }

    #[test]
    fn an_order_is_priced_from_the_shop() {
        let shop = shop();
        let checked = check(
            &shop,
            &order(&shop, &[(RAPIER, 1), (GEMDRAUGHT, 9), (STAGE, 1)]),
        )
        .unwrap();
        assert_eq!(checked.count(), 11);
        let amounts: Vec<Option<u64>> = checked.lines.iter().map(Line::amount).collect();
        assert_eq!(amounts, [Some(380_000), Some(40_500), None]);
        assert_eq!(checked.totals.gil, 420_500);
        assert_eq!(checked.totals.unpriced, 1);
        assert_eq!(checked.ready.label(), "1 week");
        assert!(checked.mats_offered && !checked.own_mats);
        assert_eq!(checked.revision.as_deref(), Some(shop.revision.as_str()));
        // Tidied as the panel tidies them.
        assert_eq!(checked.character, "Mira Ashwood");
        assert_eq!(checked.world, "Cerberus");
        assert_eq!(checked.email, "mira@example.com");
        assert_eq!(checked.note, "Jet Black, please");
    }

    #[test]
    fn bringing_the_materials_uses_the_lower_prices() {
        let shop = shop();
        let checked = check(&shop, &priced(&shop, &[(RAPIER, 2), (HATCHET, 1)], true)).unwrap();
        assert!(checked.own_mats);
        assert_eq!(checked.lines[0].each, Some(90_000));
        // No price of its own with materials: the standard one.
        assert_eq!(checked.lines[1].each, Some(129_800));
        assert_eq!(checked.totals.gil, 309_800);

        // "Ask" with the buyer's materials is still a price for them.
        let checked = check(&shop, &priced(&shop, &[(LANTERN, 1)], true)).unwrap();
        assert!(checked.own_mats);
        assert_eq!(checked.lines[0].each, None);

        // Ticked, but nothing in the order has a price for it.
        let mut sent = order(&shop, &[(HATCHET, 1)]);
        sent.own_mats = true;
        let checked = check(&shop, &sent).unwrap();
        assert!(!checked.mats_offered && !checked.own_mats);
    }

    #[test]
    fn items_that_stack_are_ordered_in_whole_crafts() {
        let shop = shop();
        // Made 3 at a time, in stacks of 999: 3 to 999 are priced.
        let checked = check(&shop, &order(&shop, &[(GEMDRAUGHT, 999)])).unwrap();
        assert_eq!(checked.lines[0].amount(), Some(999 * 4_500));
        // Above one stack is a price to agree, up to 9,999.
        let checked = check(&shop, &order(&shop, &[(GEMDRAUGHT, 1_002)])).unwrap();
        assert_eq!(checked.lines[0].each, Some(4_500));
        assert_eq!(checked.lines[0].amount(), None);
        assert_eq!(checked.totals.unpriced, 1);
        assert!(check(&shop, &order(&shop, &[(GEMDRAUGHT, 9_999)])).is_ok());

        let over = check(&shop, &order(&shop, &[(GEMDRAUGHT, 10_002)])).unwrap_err();
        assert_eq!(
            over,
            refused("You can order 3 to 9,999 of Sample Gemdraught.")
        );
        // Not a whole number of crafts: the page is from before the item was
        // sold this way.
        let part = check(&shop, &order(&shop, &[(GEMDRAUGHT, 10)])).unwrap_err();
        assert!(part.reload);
        assert!(part.problem.starts_with(
            "Sample Gemdraught is made 3 at a time, so it is ordered in 3s. Reload the page"
        ));

        // An item that doesn't stack: 1 to 999, each one priced.
        let checked = check(&shop, &order(&shop, &[(RAPIER, 999)])).unwrap();
        assert_eq!(checked.lines[0].amount(), Some(999 * 380_000));
        assert_eq!(
            check(&shop, &order(&shop, &[(RAPIER, 1_000)])).unwrap_err(),
            refused("You can order 1 to 999 of Sample Rapier.")
        );
        assert!(check(&shop, &order(&shop, &[(RAPIER, 0)])).is_err());
    }

    /// The receipt prices every line as the order panel does. The panel
    /// works a line out with shop-core's `line_amount` from the item it was
    /// sent, so this asks the same of every item on sale, at every kind of
    /// quantity, with and without the buyer's materials.
    #[test]
    fn every_line_comes_to_what_the_panel_showed() {
        let shop = shop();
        let mut checked_lines = 0;
        for item in &shop.items {
            let sold = Sold::from(item);
            let (step, most) = (basket::step(sold), basket::most_of(sold));
            // One craft, a few, the last priced number, the first "Ask" one
            // for an item that stacks, and the most an order holds.
            let stack = (item.stack / step * step).max(step);
            let mut quantities = vec![step, 2 * step, 7 * step, stack, most];
            if stack + step <= most {
                quantities.push(stack + step);
            }
            for quantity in quantities {
                for own_mats in [false, true] {
                    let sent = priced(&shop, &[(item.id.get(), quantity)], own_mats);
                    let checked = check(&shop, &sent).unwrap();
                    let using_mats = own_mats && basket::has_own_mats_price(sold);
                    assert_eq!(
                        checked.lines[0].amount(),
                        basket::line_amount(sold, quantity, using_mats),
                        "{} x {quantity}, own materials {own_mats}",
                        item.name
                    );
                    assert_eq!(checked.lines[0].each, basket::unit_price(sold, using_mats));
                    // And the total, which the panel adds up the same way.
                    let index = shop.item_index(item.id).unwrap();
                    assert_eq!(
                        checked.totals,
                        Totals::of(&shop, &[(index, quantity)], using_mats)
                    );
                    checked_lines += 1;
                }
            }
        }
        assert!(checked_lines >= 7 * 5 * 2);
    }

    #[test]
    fn the_same_item_twice_is_added_together() {
        let shop = shop();
        let checked = check(&shop, &order(&shop, &[(RAPIER, 998), (RAPIER, 5)])).unwrap();
        assert_eq!(checked.lines.len(), 1);
        assert_eq!(checked.lines[0].quantity, 999);
    }

    #[test]
    fn an_order_from_an_older_page_names_its_items() {
        let shop = shop();
        let checked = check(
            &shop,
            &by_name(&[("Sample Rapier", 2), ("Sample Gemdraught", 3)]),
        )
        .unwrap();
        assert_eq!(checked.lines[0].amount(), Some(760_000));
        assert_eq!(checked.lines[1].amount(), Some(13_500));
        assert_eq!(checked.revision, None);

        // Its stack lines have to be whole crafts too.
        let part = check(&shop, &by_name(&[("Sample Gemdraught", 10)])).unwrap_err();
        assert!(part.reload && part.problem.contains("Reload the page"));
        // A name the shop doesn't have, or an item that's off sale.
        for name in ["Excalibur", "Sample Shield"] {
            let gone = check(&shop, &by_name(&[(name, 1)])).unwrap_err();
            assert_eq!(gone, stale(NOT_IN_THE_SHOP), "{name}");
        }
    }

    #[test]
    fn an_order_from_a_stale_page_is_only_refused_over_its_own_items() {
        let page = shop();
        let sent = order(&page, &[(RAPIER, 1), (GEMDRAUGHT, 3)]);

        // The catalogue has changed since, but not the buyer's items: the
        // order goes through, and the receipt can say what the page showed.
        let mut now = page.clone();
        now.revision = "0123456789abcdef".to_string();
        let longcoat = now.item_index(ItemId::new(900_002).unwrap()).unwrap();
        now.items[longcoat].standard = Some(250_000);
        let checked = check(&now, &sent).unwrap();
        assert_eq!(checked.totals.gil, 380_000 + 13_500);
        assert_eq!(checked.revision.as_deref(), Some(page.revision.as_str()));

        // One of the buyer's own items has a new price: refused, with the
        // panel told to load the shop again.
        let mut dearer = now.clone();
        dearer.items[0].standard = Some(390_000);
        assert_eq!(check(&dearer, &sent).unwrap_err(), stale(PRICE_CHANGED));
        // The same when a price has become "Ask", or "Ask" a price.
        let mut ask = now.clone();
        ask.items[0].standard = None;
        assert_eq!(check(&ask, &sent).unwrap_err(), stale(PRICE_CHANGED));
        let mut priced_now = now.clone();
        let stage = priced_now.item_index(ItemId::new(STAGE).unwrap()).unwrap();
        priced_now.items[stage].standard = Some(250_000);
        assert_eq!(
            check(&priced_now, &order(&page, &[(STAGE, 1)])).unwrap_err(),
            stale(PRICE_CHANGED)
        );

        // With the buyer's materials, it's that price that has to match.
        let with_mats = priced(&page, &[(RAPIER, 1)], true);
        assert_eq!(with_mats.items[0].each, Some(90_000));
        assert!(check(&dearer, &with_mats).is_ok());
        let mut own_dearer = now.clone();
        own_dearer.items[0].own_mats = Some(95_000);
        assert_eq!(
            check(&own_dearer, &with_mats).unwrap_err(),
            stale(PRICE_CHANGED)
        );
        // Sold in the same page's catalogue, nothing is compared at all.
        assert!(check(&page, &sent).is_ok());

        // An item that can no longer be ordered.
        let mut gone = now.clone();
        gone.items.remove(0);
        assert_eq!(check(&gone, &sent).unwrap_err(), stale(NOT_IN_THE_SHOP));
    }

    #[test]
    fn orders_that_cannot_be_right_are_turned_away() {
        let shop = shop();
        let empty = check(&shop, &order(&shop, &[])).unwrap_err();
        assert!(empty.problem.contains("empty") && !empty.reload);
        assert_eq!(
            check(&shop, &order(&shop, &[(123, 1)])).unwrap_err(),
            stale(NOT_IN_THE_SHOP)
        );
        // A line that names nothing.
        let mut nameless = order(&shop, &[(RAPIER, 1)]);
        nameless.items[0].id = None;
        assert!(check(&shop, &nameless).is_err());
        let too_many: Vec<(u32, u32)> = (0..=shop.items.len()).map(|_| (RAPIER, 1)).collect();
        assert!(check(&shop, &order(&shop, &too_many)).is_err());

        for (field, value) in [
            ("character", "Mira"),
            ("world", "Cerberus (Chaos)"),
            ("email", "mira@example"),
            ("note", "https://example.com"),
        ] {
            let mut sent = order(&shop, &[(RAPIER, 1)]);
            match field {
                "character" => sent.character = value.into(),
                "world" => sent.world = value.into(),
                "email" => sent.email = value.into(),
                _ => sent.note = value.into(),
            }
            let turned_away = check(&shop, &sent).unwrap_err();
            assert!(!turned_away.reload, "{field}");
        }
    }

    #[test]
    fn its_words_are_plain_english() {
        let shop = shop();
        for words in [
            NOT_IN_THE_SHOP.to_string(),
            PRICE_CHANGED.to_string(),
            check(&shop, &order(&shop, &[])).unwrap_err().problem,
            check(&shop, &order(&shop, &[(RAPIER, 0)]))
                .unwrap_err()
                .problem,
            check(&shop, &order(&shop, &[(GEMDRAUGHT, 10)]))
                .unwrap_err()
                .problem,
        ] {
            assert!(!words.contains("n't"), "{words}");
        }
    }
}
