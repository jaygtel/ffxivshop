//! An order's sums and checks, without the page: what each item costs, the
//! total, the longest wait, and whether the details a buyer types in look
//! right. The order panel (src/order.rs and src/components/order_slip.rs)
//! and the orders service (orders/, which emails the receipt) both use it
//! from shop-core, so the receipt always says what the panel said. Keep it
//! free of browser-only code.
//!
//! The rules for quantities are here too: an item is ordered a whole craft
//! at a time, an item that stacks shows "Ask" above one of the game's
//! stacks, and how many one order can hold depends on whether it stacks.

use crate::api::{Item, Ready, Shop, gil};
use crate::ids::ItemId;
use serde::{Deserialize, Serialize};

/// Where the order panel sends an order to be emailed: the orders service,
/// behind the site's own web server (see deploy/nginx.conf).
pub const SEND_ADDRESS: &str = "/api/order";

/// The rule for bringing materials, in the shop's words: under the tick in
/// the order panel, and on the receipt.
pub const MATS_RULE: &str = "Bring every material except the crystals, which I supply. If you cannot bring them all, I will use my own and charge the standard price.";

/// The most characters the order panel's "Anything else?" box takes.
pub const NOTE_LIMIT: usize = 200;

/// What an email address that doesn't look like one is told, wherever one is
/// typed in: the order panel, the contact page, and the orders service's own
/// answers.
pub const EMAIL_LOOK: &str = "Check your email address. It should look like name@example.com.";

/// The most of one item an order can hold: more for an item that stacks.
const MOST_THAT_STACKS: u32 = 9_999;
const MOST_OTHERWISE: u32 = 999;

/// What the rules need to know about an item to price a line of an order:
/// the price of one, the price with the buyer's own materials, the game's
/// stack size and how many one craft makes. An item as the page is sent it
/// gives one, and so does an item in the catalogue, so the order panel and
/// the orders service's check run the same code on the same numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sold {
    /// The price of one with the shop's own materials. None is "Ask".
    pub standard: Option<u64>,
    /// The price of one when the buyer brings the materials.
    pub own_mats: Option<u64>,
    /// The price with the buyer's materials is "Ask".
    pub own_mats_ask: bool,
    /// The game's stack size: above 1 means the item stacks.
    pub stack: u32,
    /// How many one craft makes.
    pub yields: u32,
}

impl From<&Item> for Sold {
    fn from(item: &Item) -> Sold {
        Sold {
            standard: item.standard,
            own_mats: item.own_mats,
            own_mats_ask: item.own_mats_ask,
            stack: item.stack,
            yields: item.yields,
        }
    }
}

#[cfg(feature = "toml")]
impl From<&crate::catalogue::Listed> for Sold {
    fn from(item: &crate::catalogue::Listed) -> Sold {
        Sold {
            standard: item.standard,
            own_mats: item.own_mats,
            own_mats_ask: item.own_mats_ask,
            stack: item.details.stack,
            yields: item.details.yields,
        }
    }
}

/// Whether the item has a price for when the buyer brings the materials,
/// even if that price is "Ask".
pub fn has_own_mats_price(sold: Sold) -> bool {
    sold.own_mats.is_some() || sold.own_mats_ask
}

/// The price of one, with or without the buyer's materials. None is "Ask".
pub fn unit_price(sold: Sold, own_mats: bool) -> Option<u64> {
    if !own_mats {
        sold.standard
    } else if sold.own_mats_ask {
        None
    } else {
        sold.own_mats.or(sold.standard)
    }
}

/// How many the − and + buttons move by: a whole craft at a time, so an item
/// made 3 at a time is ordered in 3s.
pub fn step(sold: Sold) -> u32 {
    sold.yields.max(1)
}

/// The most of the item one order can hold: 9,999 if it stacks and 999 if it
/// doesn't, brought down to a whole number of crafts.
pub fn most_of(sold: Sold) -> u32 {
    let most = if sold.stack > 1 {
        MOST_THAT_STACKS
    } else {
        MOST_OTHERWISE
    };
    let step = step(sold);
    (most - most % step).max(step)
}

/// A typed number as an order can hold it: rounded up to the next whole
/// craft, and no more than the most the order takes. The buyer gets, and
/// pays for, the number this gives. Zero stays zero, which takes the item
/// out of the order.
pub fn whole_crafts(sold: Sold, typed: u32) -> u32 {
    if typed == 0 {
        return 0;
    }
    let step = step(sold);
    typed.div_ceil(step).saturating_mul(step).min(most_of(sold))
}

/// What a line of an order comes to: the price of one times the quantity.
/// None is "Ask": the item has no price, or it stacks and the line is for
/// more than one of the game's stacks, which is a price to agree.
pub fn line_amount(sold: Sold, quantity: u32, own_mats: bool) -> Option<u64> {
    if sold.stack > 1 && quantity > sold.stack {
        return None;
    }
    unit_price(sold, own_mats).map(|each| each * u64::from(quantity))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Totals {
    /// What the lines with a price come to.
    pub gil: u64,
    /// Lines with a price.
    pub priced: usize,
    /// Lines with no price yet ("Ask").
    pub unpriced: usize,
}

impl Totals {
    /// Adds up an order's lines: (item index, quantity) pairs.
    pub fn of(shop: &Shop, lines: &[(usize, u32)], own_mats: bool) -> Totals {
        let mut totals = Totals {
            gil: 0,
            priced: 0,
            unpriced: 0,
        };
        for &(index, qty) in lines {
            match line_amount(Sold::from(&shop.items[index]), qty, own_mats) {
                Some(amount) => {
                    totals.gil += amount;
                    totals.priced += 1;
                }
                None => totals.unpriced += 1,
            }
        }
        totals
    }

    /// The total for a message: "12,000 gil", or "12,000 gil, plus the items
    /// with no price yet". None when nothing has a price yet, because a total
    /// of 0 gil would look free.
    pub fn in_words(&self) -> Option<String> {
        if self.priced == 0 {
            return None;
        }
        let mut words = format!("{} gil", gil(self.gil));
        if self.unpriced > 0 {
            words.push_str(", plus the items with no price yet");
        }
        Some(words)
    }
}

/// The longest wait among an order's lines.
pub fn longest_wait(shop: &Shop, lines: &[(usize, u32)]) -> Ready {
    lines
        .iter()
        .map(|&(index, _)| shop.ready_of(&shop.items[index]))
        .max()
        .unwrap_or(Ready::NOW)
}

/// Whether any line of the order has a price for when the buyer brings the
/// materials, even if that price is "Ask". The order panel offers the tick
/// only then, and the orders service only honours it then.
pub fn mats_offered(shop: &Shop, lines: &[(usize, u32)]) -> bool {
    lines
        .iter()
        .any(|&(index, _)| has_own_mats_price(Sold::from(&shop.items[index])))
}

// ---------------------------------------------------------------------------
// Sending an order by email
// ---------------------------------------------------------------------------

/// An order to email, as the order panel sends it to the orders service.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EmailOrder {
    /// Which catalogue the page showed (see `api::Shop::revision`). A page
    /// from before orders carried it sends none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    /// What's in the order.
    pub items: Vec<Ordered>,
    /// The buyer ticked "I'll bring the materials".
    #[serde(default)]
    pub own_mats: bool,
    /// What they wrote under "Anything else?".
    #[serde(default)]
    pub note: String,
    pub character: String,
    pub world: String,
    /// Where replies to the order go. Nothing is sent to it automatically.
    pub email: String,
    /// A box that's hidden on the page, so people never fill it in. Bots
    /// that fill in every box do.
    #[serde(default)]
    pub website: String,
}

/// One line of an order. The page names the item by its ID. A page from
/// before the shop moved to IDs sends the item's name instead, which the
/// orders service still takes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Ordered {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<ItemId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub quantity: u32,
    /// The price of one as the page showed it, with the buyer's materials if
    /// they ticked that. None is "Ask". The orders service never charges it:
    /// it only uses it to tell whether the price has changed since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub each: Option<u64>,
}

/// The orders service's answer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    /// The order number, once the order is sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// What went wrong, in words the order panel shows the buyer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// The order came from a page whose shop has changed since: the panel
    /// loads the shop again, and the buyer checks the order before sending
    /// it again.
    #[serde(default, skip_serializing_if = "is_false")]
    pub reload: bool,
}

fn is_false(yes: &bool) -> bool {
    !yes
}

impl EmailOrder {
    /// What's wrong with the buyer's details, if anything, in the order the
    /// boxes come: the note, the character, the world, then the email. The
    /// order panel and the orders service both ask this, so the buyer is
    /// told about the same problem first wherever it's found.
    pub fn details_problem(&self) -> Option<&'static str> {
        note_problem(&self.note)
            .or_else(|| character_problem(&self.character))
            .or_else(|| world_problem(&self.world))
            .or_else(|| email_problem(&self.email))
    }
}

/// Text as the buyer meant it: no spaces at the ends, one space between
/// words, and no line breaks or tabs.
pub fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "cerberus" or "CERBERUS" becomes "Cerberus", as the game writes worlds.
pub fn tidy_world(world: &str) -> String {
    let world = tidy(world);
    let mut letters = world.chars();
    match letters.next() {
        Some(first) => first
            .to_uppercase()
            .chain(letters.flat_map(char::to_lowercase))
            .collect(),
        None => world,
    }
}

/// What's wrong with a character's name, if anything. The game gives every
/// character a first and a last name, each 2 to 15 letters (apostrophes and
/// hyphens allowed), with no more than 20 between them.
pub fn character_problem(name: &str) -> Option<&'static str> {
    let name = tidy(name);
    if name.is_empty() {
        return Some("Enter your character's name.");
    }
    let names: Vec<&str> = name.split(' ').collect();
    if names.len() != 2 {
        return Some("Enter your character's first and last name, like Mira Ashwood.");
    }
    if !names.iter().all(|part| {
        part.chars()
            .all(|c| c.is_alphabetic() || c == '\'' || c == '-')
    }) {
        return Some("A character's name has only letters, apostrophes and hyphens.");
    }
    let lengths: Vec<usize> = names.iter().map(|part| part.chars().count()).collect();
    if lengths.iter().any(|n| !(2..=15).contains(n)) || lengths.iter().sum::<usize>() > 20 {
        return Some(
            "Check your character's name. Each name has 2 to 15 letters, and 20 or fewer between them.",
        );
    }
    None
}

/// What's wrong with a world's name, if anything.
pub fn world_problem(world: &str) -> Option<&'static str> {
    let world = tidy(world);
    if world.is_empty() {
        return Some("Enter your world, like Cerberus.");
    }
    if !(3..=20).contains(&world.chars().count()) || !world.chars().all(char::is_alphabetic) {
        return Some("Enter only the name of your world, like Cerberus.");
    }
    None
}

/// What's wrong with an email address, if anything. It only checks the
/// address looks like one: a mistyped address can still look right.
pub fn email_problem(email: &str) -> Option<&'static str> {
    let email = email.trim();
    if email.is_empty() {
        return Some("Enter your email address, so I can reply.");
    }
    (!looks_like_an_email(email)).then_some(EMAIL_LOOK)
}

/// Whether an email address looks like one, with nothing else around it.
/// The contact page's checks (core/src/message.rs) use it too.
pub fn looks_like_an_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    let fine = |c: char| !(c.is_whitespace() || c.is_control() || "<>()[]\\,;:\"@".contains(c));
    let labels: Vec<&str> = domain.split('.').collect();
    email.len() <= 254
        && (1..=64).contains(&local.len())
        && local.chars().all(fine)
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
        && labels.len() >= 2
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_alphanumeric() || c == '-')
        })
        && labels
            .last()
            .is_some_and(|top| top.chars().count() >= 2 && top.chars().all(char::is_alphabetic))
}

/// What's wrong with the note, if anything. It goes in the order email, and
/// so in any reply to the address the buyer gave, so it can't carry web
/// links: otherwise anyone could use the shop to pass links on.
pub fn note_problem(note: &str) -> Option<&'static str> {
    let note = tidy(note);
    if note.chars().count() > NOTE_LIMIT {
        return Some("Keep \"Anything else?\" to 200 characters or fewer.");
    }
    has_web_address(&note).then_some("Leave web addresses out of \"Anything else?\".")
}

/// Whether the text holds something that looks like a web address. The
/// contact page's checks (core/src/message.rs) use it too.
pub fn has_web_address(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("://") || lower.contains("www.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn totals(gil: u64, priced: usize, unpriced: usize) -> Totals {
        Totals {
            gil,
            priced,
            unpriced,
        }
    }

    #[test]
    fn a_priced_order_gives_its_total() {
        assert_eq!(
            totals(12_000, 2, 0).in_words().as_deref(),
            Some("12,000 gil")
        );
    }

    #[test]
    fn items_with_no_price_are_named_after_the_total() {
        assert_eq!(
            totals(12_000, 1, 1).in_words().as_deref(),
            Some("12,000 gil, plus the items with no price yet")
        );
    }

    #[test]
    fn an_order_with_no_prices_has_no_total_rather_than_zero() {
        assert_eq!(totals(0, 0, 2).in_words(), None);
    }

    /// An item as the rules see it.
    fn sold(standard: Option<u64>, own_mats: Option<u64>, stack: u32, yields: u32) -> Sold {
        Sold {
            standard,
            own_mats,
            own_mats_ask: false,
            stack,
            yields,
        }
    }

    #[cfg(feature = "toml")]
    #[test]
    fn prices_with_and_without_the_buyers_materials() {
        let catalogue = crate::catalogue::tests::sample();
        let shop = catalogue.to_api();
        let index = |name: &str| shop.item_index_by_name(name).unwrap();
        let rapier = index("Sample Rapier");
        let stage = index("Sample Stage");
        let hatchet = index("Sample Hatchet");
        let lantern = index("Sample Lantern");
        let of = |index: usize| Sold::from(&shop.items[index]);
        assert_eq!(unit_price(of(rapier), false), Some(380_000));
        assert_eq!(unit_price(of(rapier), true), Some(90_000));
        // No price of its own with materials: the standard price.
        assert_eq!(unit_price(of(hatchet), true), Some(129_800));
        assert!(!has_own_mats_price(of(hatchet)));
        assert_eq!(unit_price(of(stage), true), None);
        // "ask" for the buyer's materials, beside a standard price.
        assert_eq!(unit_price(of(lantern), false), Some(50_000));
        assert_eq!(unit_price(of(lantern), true), None);
        assert!(has_own_mats_price(of(lantern)));

        let lines = [(rapier, 2), (stage, 1)];
        let sum = Totals::of(&shop, &lines, true);
        assert_eq!((sum.gil, sum.priced, sum.unpriced), (180_000, 1, 1));
        assert_eq!(longest_wait(&shop, &lines).label(), "1 week");
        assert_eq!(longest_wait(&shop, &[]), Ready::NOW);
        assert!(mats_offered(&shop, &lines));
        assert!(!mats_offered(&shop, &[(hatchet, 1), (stage, 1)]));
        assert!(!mats_offered(&shop, &[]));

        // The page's view of an item and the catalogue's price a line alike.
        for (item, listed) in shop.items.iter().zip(&catalogue.items) {
            assert_eq!(Sold::from(item), Sold::from(listed), "{}", item.name);
        }
    }

    #[test]
    fn a_line_is_the_price_of_one_times_the_quantity() {
        let rapier = sold(Some(380_000), Some(90_000), 1, 1);
        assert_eq!(line_amount(rapier, 1, false), Some(380_000));
        assert_eq!(line_amount(rapier, 3, false), Some(1_140_000));
        assert_eq!(line_amount(rapier, 3, true), Some(270_000));
        // Gear doesn't stack, so every quantity it can be ordered in is priced.
        assert_eq!(line_amount(rapier, 999, false), Some(379_620_000));
        assert_eq!(line_amount(sold(None, None, 1, 1), 2, false), None);
    }

    #[test]
    fn items_that_stack_show_ask_above_one_stack() {
        // Made 3 at a time, and the game stacks it to 999.
        let gemdraught = sold(Some(4_500), Some(900), 999, 3);
        assert_eq!(line_amount(gemdraught, 3, false), Some(13_500));
        assert_eq!(line_amount(gemdraught, 999, false), Some(4_495_500));
        assert_eq!(line_amount(gemdraught, 999, true), Some(899_100));
        assert_eq!(line_amount(gemdraught, 1_002, false), None);
        assert_eq!(line_amount(gemdraught, 9_999, true), None);
    }

    #[test]
    fn items_are_ordered_a_whole_craft_at_a_time() {
        let gear = sold(Some(1), None, 1, 1);
        assert_eq!((step(gear), most_of(gear)), (1, 999));
        assert_eq!(whole_crafts(gear, 5), 5);
        assert_eq!(whole_crafts(gear, 1_000), 999);
        assert_eq!(whole_crafts(gear, 0), 0);

        let in_threes = sold(Some(1), None, 999, 3);
        assert_eq!((step(in_threes), most_of(in_threes)), (3, 9_999));
        // A typed 4 becomes 6: two crafts.
        assert_eq!(whole_crafts(in_threes, 4), 6);
        assert_eq!(whole_crafts(in_threes, 1), 3);
        assert_eq!(whole_crafts(in_threes, 999), 999);
        assert_eq!(whole_crafts(in_threes, 1_000), 1_002);
        assert_eq!(whole_crafts(in_threes, 50_000), 9_999);
        assert_eq!(whole_crafts(in_threes, u32::MAX), 9_999);

        // The most is always a whole number of crafts too.
        let in_twos = sold(Some(1), None, 999, 2);
        assert_eq!(most_of(in_twos), 9_998);
        assert_eq!(whole_crafts(in_twos, 9_999), 9_998);
        let pairs_of_gear = sold(Some(1), None, 1, 2);
        assert_eq!(most_of(pairs_of_gear), 998);
        // A file that said a craft makes none is treated as making one.
        assert_eq!(step(sold(Some(1), None, 1, 0)), 1);
    }

    #[test]
    fn the_buyers_details_are_checked_in_the_order_of_the_boxes() {
        let mut order = EmailOrder {
            note: "see https://example.com".into(),
            character: "Mira".into(),
            world: "Cerberus (Chaos)".into(),
            email: "mira@example".into(),
            ..EmailOrder::default()
        };
        assert_eq!(order.details_problem(), note_problem(&order.note));
        order.note = "Jet Black".into();
        assert_eq!(order.details_problem(), character_problem("Mira"));
        order.character = "Mira Ashwood".into();
        assert_eq!(order.details_problem(), world_problem("Cerberus (Chaos)"));
        order.world = "Cerberus".into();
        assert_eq!(order.details_problem(), Some(EMAIL_LOOK));
        order.email = "mira@example.com".into();
        assert_eq!(order.details_problem(), None);
    }

    #[test]
    fn character_names_follow_the_games_rules() {
        assert_eq!(character_problem("Mira Ashwood"), None);
        assert_eq!(character_problem("  Mira   Ashwood "), None);
        assert_eq!(character_problem("Y'shtola Rhul"), None);
        assert_eq!(character_problem("Ul-dah Born"), None);
        assert!(character_problem("").is_some());
        assert!(character_problem("Mira").is_some());
        assert!(character_problem("Mira Ashwood Smith").is_some());
        assert!(character_problem("Mira@Cerberus Ashwood").is_some());
        assert!(character_problem("M Ashwood").is_some());
        assert!(character_problem("Abcdefghijklmnop Ashwood").is_some());
        // 11 + 10 letters is over 20.
        assert!(character_problem("Abcdefghijk Abcdefghij").is_some());
        assert_eq!(character_problem("Abcdefghij Abcdefghij"), None);
    }

    #[test]
    fn worlds_are_one_word() {
        assert_eq!(world_problem("Cerberus"), None);
        assert_eq!(world_problem(" sagittarius "), None);
        assert!(world_problem("").is_some());
        assert!(world_problem("Cerberus (Chaos)").is_some());
        assert!(world_problem("Ce").is_some());
        assert_eq!(tidy_world("  sAGITTARIUS "), "Sagittarius");
        assert_eq!(tidy_world("cerberus"), "Cerberus");
        assert_eq!(tidy_world(""), "");
    }

    #[test]
    fn email_addresses_must_look_like_one() {
        for good in [
            "mira@example.com",
            "mira.ashwood+shop@mail.example.co.uk",
            " mira@example.com ",
            "o'neill@example.ie",
        ] {
            assert_eq!(email_problem(good), None, "{good}");
        }
        for bad in [
            "",
            "mira",
            "mira@",
            "@example.com",
            "mira@example",
            "mira@example.c",
            "mira@@example.com",
            "mira ashwood@example.com",
            "mira@exa mple.com",
            "mira@-example.com",
            "mira@example..com",
            ".mira@example.com",
            "mira..ashwood@example.com",
            "\"mira\"@example.com",
            "mira@example.com, other@example.com",
            "mira@example.com\r\nBcc: other@example.com",
            "<mira@example.com>",
        ] {
            assert!(email_problem(bad).is_some(), "{bad:?}");
        }
    }

    #[test]
    fn notes_are_tidied_and_kept_short() {
        assert_eq!(
            tidy(" Jet\tBlack dye,\r\n please "),
            "Jet Black dye, please"
        );
        assert_eq!(note_problem(&"a".repeat(NOTE_LIMIT)), None);
        assert!(note_problem(&"a".repeat(NOTE_LIMIT + 1)).is_some());
        assert_eq!(note_problem("Jet Black dye, two in HQ. Thanks!"), None);
        assert!(note_problem("See https://example.com").is_some());
        assert!(note_problem("go to WWW.example.com").is_some());
    }

    #[test]
    fn the_words_here_are_plain_english() {
        let messages = [
            MATS_RULE,
            character_problem("").unwrap(),
            character_problem("Mira").unwrap(),
            character_problem("Mira 4shwood").unwrap(),
            character_problem("M Ashwood").unwrap(),
            world_problem("").unwrap(),
            world_problem("Cerberus (Chaos)").unwrap(),
            email_problem("").unwrap(),
            email_problem("mira").unwrap(),
            note_problem(&"a".repeat(NOTE_LIMIT + 1)).unwrap(),
            note_problem("www.example.com").unwrap(),
        ];
        for line in messages {
            assert!(!line.contains("n't"), "no negative contractions: {line}");
        }
    }

    #[test]
    fn orders_travel_as_json() {
        let order = EmailOrder {
            revision: Some("0123456789abcdef".into()),
            items: vec![Ordered {
                id: ItemId::new(900_001),
                name: None,
                quantity: 2,
                each: Some(380_000),
            }],
            own_mats: true,
            note: "Jet Black".into(),
            character: "Mira Ashwood".into(),
            world: "Cerberus".into(),
            email: "mira@example.com".into(),
            website: String::new(),
        };
        let text = serde_json::to_string(&order).unwrap();
        assert_eq!(serde_json::from_str::<EmailOrder>(&text).unwrap(), order);
        // The hidden box and the optional parts can be left out.
        let short: EmailOrder = serde_json::from_str(
            r#"{"items":[],"character":"Mira Ashwood","world":"Cerberus","email":"mira@example.com"}"#,
        )
        .unwrap();
        assert!(!short.own_mats && short.website.is_empty() && short.revision.is_none());
        let sent = Answer {
            number: Some("AA-2611-7K3Q".into()),
            problem: None,
            reload: false,
        };
        assert_eq!(
            serde_json::to_string(&sent).unwrap(),
            r#"{"number":"AA-2611-7K3Q"}"#
        );
        let stale = Answer {
            number: None,
            problem: Some("Check your order.".into()),
            reload: true,
        };
        assert_eq!(
            serde_json::to_string(&stale).unwrap(),
            r#"{"problem":"Check your order.","reload":true}"#
        );
    }

    #[test]
    fn an_order_keeps_its_field_names() {
        // A page opened before a release still posts this to the new orders
        // service. Every field holds something other than its default, so a
        // renamed field fails here instead of quietly reading as empty.
        const SENT: &str = r#"{"revision":"0123456789abcdef","items":[{"id":900001,"quantity":2,"each":90000}],"own_mats":true,"note":"Jet Black","character":"Mira Ashwood","world":"Cerberus","email":"mira@example.com","website":"bot.example"}"#;
        let order = EmailOrder {
            revision: Some("0123456789abcdef".into()),
            items: vec![Ordered {
                id: ItemId::new(900_001),
                name: None,
                quantity: 2,
                each: Some(90_000),
            }],
            own_mats: true,
            note: "Jet Black".into(),
            character: "Mira Ashwood".into(),
            world: "Cerberus".into(),
            email: "mira@example.com".into(),
            website: "bot.example".into(),
        };
        assert_eq!(serde_json::from_str::<EmailOrder>(SENT).unwrap(), order);
        assert_eq!(serde_json::to_string(&order).unwrap(), SENT);
    }

    #[test]
    fn an_order_from_an_older_page_still_reads() {
        // Before orders carried IDs, a line named its item, and there was no
        // revision or price of one.
        const SENT: &str = r#"{"items":[{"name":"Sample Rapier","quantity":2}],"own_mats":true,"note":"Jet Black","character":"Mira Ashwood","world":"Cerberus","email":"mira@example.com","website":""}"#;
        let order: EmailOrder = serde_json::from_str(SENT).unwrap();
        assert_eq!(order.revision, None);
        assert_eq!(
            order.items,
            [Ordered {
                id: None,
                name: Some("Sample Rapier".into()),
                quantity: 2,
                each: None,
            }]
        );
    }
}
