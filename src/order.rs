//! The visitor's order: what they've picked, how many, their details, and the
//! messages they can send you. It's saved in their browser so it survives a
//! reload, and cleared once it has gone 12 hours without a change. The sums
//! and checks behind it are in shop-core (core/src/basket.rs), which the
//! orders service uses too: what a line comes to, how many a click adds, and
//! the most an order can hold.

use crate::api::{Ready, Shop, gil};
use crate::basket::{self, EmailOrder, Ordered, Sold, Totals};
use crate::browser;
use crate::ids::ItemId;
use leptos::prelude::*;
use std::time::Duration;

const STORAGE_KEY: &str = "ffxiv-shop.order";

/// The cookie that keeps a saved order. Each change to the order sets it
/// again for 12 hours; when the browser deletes it, the order is cleared.
/// Its value is the time it runs out, in milliseconds since 1970.
const KEEP_COOKIE: &str = "ffxiv-shop.order-expires";

/// How a saved order's lines start now that they name their items by ID:
/// `item`, the ID, then how many. An order saved before then has lines of
/// how many, then the item's name.
const ITEM_KEY: &str = "item";

/// In the copied order when the buyer will bring the materials: they must
/// bring all of them, apart from the crystals, which the shop supplies. It's
/// in the buyer's words, as the message is theirs. The order panel says the
/// same in the shop's words, under the tick (basket::MATS_RULE).
const MATS_WRITTEN: &str = "I will bring all the materials except the crystals, which you supply. If I cannot bring them all, you will craft my order at the standard price, with your own materials. I know you will not take only some of the materials.";
const KEEP_FOR_SECONDS: u32 = 12 * 60 * 60;

#[derive(Clone, Copy)]
pub struct Order {
    shop: &'static Shop,
    /// (item index, quantity), in the order they were added.
    lines: RwSignal<Vec<(usize, u32)>>,
    /// The buyer will bring the materials.
    pub own_mats: RwSignal<bool>,
    /// The buyer's character's first and last name.
    pub character: RwSignal<String>,
    /// The buyer's world.
    pub world: RwSignal<String>,
    /// Where replies to an emailed order go.
    pub email: RwSignal<String>,
    pub note: RwSignal<String>,
}

impl Order {
    pub fn new(shop: &'static Shop) -> Self {
        let mut lines = Vec::new();
        let mut own_mats = false;
        let mut character = String::new();
        let mut world = String::new();
        let mut email = String::new();
        let mut note = String::new();
        for line in browser::load(STORAGE_KEY).unwrap_or_default().lines() {
            let Some((key, rest)) = line.split_once('\t') else {
                continue;
            };
            match key {
                "mats" => own_mats = rest == "1",
                "me" => character = rest.to_string(),
                "world" => world = rest.to_string(),
                "email" => email = rest.to_string(),
                "note" => note = rest.to_string(),
                key => {
                    if let Some((index, qty)) = saved_line(shop, key, rest)
                        && !lines.iter().any(|(i, _)| *i == index)
                    {
                        lines.push((index, qty));
                    }
                }
            }
        }
        // Saved before the name and world had a box each: "Name @ World".
        if world.is_empty()
            && let Some((name, saved_world)) = split_name_and_world(&character)
        {
            character = name;
            world = saved_world;
        }

        let order = Order {
            shop,
            lines: RwSignal::new(lines),
            own_mats: RwSignal::new(own_mats),
            character: RwSignal::new(character),
            world: RwSignal::new(world),
            email: RwSignal::new(email),
            note: RwSignal::new(note),
        };
        // An order left for 12 hours is gone before the page shows it.
        order.forget_if_stale();

        Effect::new(move |before: Option<String>| {
            let text = order.saved_text();
            browser::save(STORAGE_KEY, &text);
            if !order.holds_anything() {
                // Nothing left to keep.
                browser::set_cookie(KEEP_COOKIE, "", 0);
            } else if before.is_some_and(|before| before != text) {
                // A change, so the 12 hours start again. Opening the page
                // isn't a change: the order keeps the time it had.
                let until = browser::now() + f64::from(KEEP_FOR_SECONDS) * 1000.0;
                browser::set_cookie(KEEP_COOKIE, &format!("{until:.0}"), KEEP_FOR_SECONDS);
            }
            text
        });

        // While the page is open, it checks once a minute, and straight away
        // when the visitor comes back to the tab or returns to the page with
        // Back, so an order left open overnight goes too.
        let check = move || order.forget_if_stale();
        let every_minute = set_interval_with_handle(check, Duration::from_secs(60)).ok();
        let on_return = window_event_listener_untyped("visibilitychange", move |_| check());
        let on_back = window_event_listener_untyped("pageshow", move |_| check());
        on_cleanup(move || {
            if let Some(timer) = every_minute {
                timer.clear();
            }
            on_return.remove();
            on_back.remove();
        });
        order
    }

    /// Clears the whole order (items, note, materials tick and the buyer's
    /// details) once it has gone 12 hours without a change, which is when
    /// the browser deletes its cookie. Where cookies are turned off, there's
    /// no cookie to go by, so the order is kept.
    fn forget_if_stale(&self) {
        if !self.holds_anything() || !browser::cookies_enabled() {
            return;
        }
        let fresh = browser::cookie(KEEP_COOKIE)
            .and_then(|until| until.parse::<f64>().ok())
            .is_some_and(|until| browser::now() < until);
        if !fresh {
            self.lines.set(Vec::new());
            self.own_mats.set(false);
            self.character.set(String::new());
            self.world.set(String::new());
            self.email.set(String::new());
            self.note.set(String::new());
        }
    }

    /// Whether there's anything to save: items, the materials tick, the
    /// buyer's details or a note.
    fn holds_anything(&self) -> bool {
        self.lines.with_untracked(|lines| !lines.is_empty())
            || self.own_mats.get_untracked()
            || [self.character, self.world, self.email, self.note]
                .iter()
                .any(|text| text.with_untracked(|text| !text.is_empty()))
    }

    fn saved_text(&self) -> String {
        let mut text = String::new();
        // Items are remembered by ID, so nothing done to the shop's files
        // scrambles anyone's saved order.
        for (index, qty) in self.lines.get() {
            text.push_str(&format!(
                "{ITEM_KEY}\t{}\t{qty}\n",
                self.shop.items[index].id
            ));
        }
        let clean = |s: String| s.replace(['\t', '\n'], " ");
        text.push_str(&format!("mats\t{}\n", u8::from(self.own_mats.get())));
        text.push_str(&format!("me\t{}\n", clean(self.character.get())));
        text.push_str(&format!("world\t{}\n", clean(self.world.get())));
        text.push_str(&format!("email\t{}\n", clean(self.email.get())));
        text.push_str(&format!("note\t{}\n", clean(self.note.get())));
        text
    }

    pub fn lines(&self) -> Vec<(usize, u32)> {
        self.lines.get()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.with(Vec::is_empty)
    }

    /// Total number of things ordered.
    pub fn count(&self) -> u32 {
        self.lines
            .with(|lines| lines.iter().map(|(_, qty)| qty).sum())
    }

    pub fn quantity(&self, index: usize) -> u32 {
        self.lines.with(|lines| {
            lines
                .iter()
                .find(|(i, _)| *i == index)
                .map_or(0, |(_, qty)| *qty)
        })
    }

    fn sold(&self, index: usize) -> Sold {
        Sold::from(&self.shop.items[index])
    }

    /// How many the − and + buttons move an item by: one craft's worth.
    pub fn step(&self, index: usize) -> u32 {
        basket::step(self.sold(index))
    }

    /// The most of an item one order can hold.
    pub fn most(&self, index: usize) -> u32 {
        basket::most_of(self.sold(index))
    }

    /// Adds one craft's worth of an item: one of most things, three of
    /// something made three at a time.
    pub fn add(&self, index: usize) {
        let (step, most) = (self.step(index), self.most(index));
        self.lines
            .update(|lines| match lines.iter_mut().find(|(i, _)| *i == index) {
                Some((_, qty)) => *qty = (*qty + step).min(most),
                None => lines.push((index, step)),
            });
    }

    /// Sets a quantity, rounded up to whole crafts; zero removes the line.
    pub fn set(&self, index: usize, qty: u32) {
        let qty = basket::whole_crafts(self.sold(index), qty);
        self.lines.update(|lines| {
            if qty == 0 {
                lines.retain(|(i, _)| *i != index);
            } else if let Some(line) = lines.iter_mut().find(|(i, _)| *i == index) {
                line.1 = qty;
            }
        });
    }

    pub fn clear(&self) {
        self.lines.set(Vec::new());
    }

    /// Once the order has been emailed: the items, note and materials tick
    /// go, ready for the next order. The buyer's details stay.
    pub fn sent(&self) {
        self.lines.set(Vec::new());
        self.own_mats.set(false);
        self.note.set(String::new());
    }

    /// Whether any item in the order has a bring-your-own-materials price,
    /// even if that price is "Ask".
    pub fn mats_option(&self) -> bool {
        self.lines
            .with(|lines| basket::mats_offered(self.shop, lines))
    }

    fn using_own_mats(&self) -> bool {
        self.own_mats.get() && self.mats_option()
    }

    /// What a line comes to, taking "I'll bring the materials" into
    /// account. None is "Ask": the item has no price, or the line is for
    /// more than one of the game's stacks.
    pub fn line_amount(&self, index: usize) -> Option<u64> {
        basket::line_amount(self.sold(index), self.quantity(index), self.own_mats.get())
    }

    pub fn totals(&self) -> Totals {
        self.lines
            .with(|lines| Totals::of(self.shop, lines, self.own_mats.get()))
    }

    /// The longest wait in the order.
    pub fn ready(&self) -> Ready {
        self.lines
            .with(|lines| basket::longest_wait(self.shop, lines))
    }

    /// What's wrong with the buyer's details for sending the order by email,
    /// if anything, in the order the boxes come.
    pub fn problem_before_emailing(&self) -> Option<&'static str> {
        EmailOrder {
            note: self.note.get(),
            character: self.character.get(),
            world: self.world.get(),
            email: self.email.get(),
            ..EmailOrder::default()
        }
        .details_problem()
    }

    /// The order as the orders service takes it, with the buyer's details
    /// tidied. `website` is the hidden box's value. It says which catalogue
    /// this page is showing and what one of each item costs here, so the
    /// service can tell if a price has changed since the page loaded.
    pub fn for_email(&self, website: String) -> EmailOrder {
        let own_mats = self.using_own_mats();
        EmailOrder {
            revision: Some(self.shop.revision.clone()),
            items: self
                .lines
                .get()
                .into_iter()
                .map(|(index, quantity)| Ordered {
                    id: Some(self.shop.items[index].id),
                    name: None,
                    quantity,
                    each: basket::unit_price(self.sold(index), own_mats),
                })
                .collect(),
            own_mats,
            note: basket::tidy(&self.note.get()),
            character: basket::tidy(&self.character.get()),
            world: basket::tidy_world(&self.world.get()),
            email: self.email.get().trim().to_string(),
            website,
        }
    }

    /// A message to paste into Discord.
    pub fn written_message(&self) -> String {
        let mut text = format!("Hi! I'd like to order from {}:\n", self.shop.shop.name);
        for (index, qty) in self.lines.get() {
            let name = &self.shop.items[index].name;
            match self.line_amount(index) {
                Some(amount) => text.push_str(&format!("- {qty}x {name} ({} gil)\n", gil(amount))),
                None => text.push_str(&format!("- {qty}x {name} (no price yet)\n")),
            }
        }
        let totals = self.totals();
        match totals.in_words() {
            Some(total) => text.push_str(&format!("Total: {total}\n")),
            None if totals.unpriced > 0 => text.push_str("Please tell me the price.\n"),
            None => {}
        }
        if self.using_own_mats() {
            text.push_str(MATS_WRITTEN);
            text.push('\n');
        }
        let note = self.note.get();
        if !note.trim().is_empty() {
            text.push_str(note.trim());
            text.push('\n');
        }
        let me = character_line(&self.character.get(), &self.world.get());
        if !me.is_empty() {
            text.push_str(&format!("My character: {me}\n"));
        }
        text.trim_end().to_string()
    }
}

/// One line of a saved order as (item index, quantity), if the shop still
/// sells the item. The quantity is rounded up to whole crafts, and brought
/// down to the most an order holds, as the item may be sold differently now.
///
/// A line saved since the shop moved to IDs is `item`, the ID, then how
/// many. One saved before is how many, then the item's name: it's matched
/// this once, and saved again by ID. A name that matches nothing, or more
/// than one item, is dropped, never guessed at.
fn saved_line(shop: &Shop, key: &str, rest: &str) -> Option<(usize, u32)> {
    let (index, qty) = if key == ITEM_KEY {
        let (id, qty) = rest.split_once('\t')?;
        let id = ItemId::new(id.parse().ok()?)?;
        (shop.item_index(id)?, qty)
    } else {
        (shop.item_index_by_name(rest)?, key)
    };
    let qty = basket::whole_crafts(Sold::from(&shop.items[index]), qty.parse().ok()?);
    (qty > 0).then_some((index, qty))
}

/// "Mira Ashwood @ Cerberus", or as much of it as the buyer gave.
fn character_line(name: &str, world: &str) -> String {
    let (name, world) = (basket::tidy(name), basket::tidy_world(world));
    match (name.is_empty(), world.is_empty()) {
        (false, false) => format!("{name} @ {world}"),
        (false, true) => name,
        (true, false) => format!("@ {world}"),
        (true, true) => String::new(),
    }
}

/// An order saved before the name and world had a box each held them
/// together, as "Name @ World" or "Name@World".
fn split_name_and_world(saved: &str) -> Option<(String, String)> {
    let (name, world) = saved.split_once('@')?;
    let (name, world) = (basket::tidy(name), basket::tidy(world));
    (!name.is_empty() && !world.is_empty()).then_some((name, world))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_materials_rule_is_in_plain_english() {
        for line in [MATS_WRITTEN, basket::MATS_RULE] {
            assert!(!line.contains("n't"), "no negative contractions: {line}");
            assert!(line.contains("the standard price"));
        }
        assert!(MATS_WRITTEN.starts_with(
            "I will bring all the materials except the crystals, which you supply. If I cannot"
        ));
        // Both say who supplies the crystals.
        assert!(basket::MATS_RULE.contains("except the crystals, which I supply"));
    }

    #[test]
    fn a_saved_order_names_its_items_by_id() {
        let shop = crate::sample_shop();
        let index = |name: &str| shop.items.iter().position(|item| item.name == name);
        // Saved since the shop moved to IDs.
        assert_eq!(
            saved_line(&shop, ITEM_KEY, "900001\t2"),
            Some((index("Sample Rapier").unwrap(), 2))
        );
        // No such item now, not an ID, or nothing of it.
        assert_eq!(saved_line(&shop, ITEM_KEY, "900009\t2"), None);
        assert_eq!(saved_line(&shop, ITEM_KEY, "0\t2"), None);
        assert_eq!(saved_line(&shop, ITEM_KEY, "Sample Rapier\t2"), None);
        assert_eq!(saved_line(&shop, ITEM_KEY, "900001"), None);
        assert_eq!(saved_line(&shop, ITEM_KEY, "900001\t0"), None);
    }

    #[test]
    fn an_order_saved_by_name_is_matched_once() {
        let mut shop = crate::sample_shop();
        let index = |shop: &Shop, name: &str| shop.items.iter().position(|i| i.name == name);
        assert_eq!(
            saved_line(&shop, "2", "Sample Rapier"),
            Some((index(&shop, "Sample Rapier").unwrap(), 2))
        );
        // A name that matches nothing is dropped.
        assert_eq!(saved_line(&shop, "2", "Excalibur"), None);
        assert_eq!(saved_line(&shop, "lots", "Sample Rapier"), None);
        // And so is one that matches more than one item, rather than guess.
        let ring = index(&shop, "Sample Ring").unwrap();
        shop.items[ring].name = "Sample Rapier".into();
        assert_eq!(saved_line(&shop, "2", "Sample Rapier"), None);
    }

    #[test]
    fn saved_quantities_round_up_to_whole_crafts() {
        let shop = crate::sample_shop();
        let gemdraught = shop
            .items
            .iter()
            .position(|item| item.name == "Sample Gemdraught")
            .unwrap();
        // Made 3 at a time: 10 saved earlier becomes 12.
        assert_eq!(
            saved_line(&shop, "10", "Sample Gemdraught"),
            Some((gemdraught, 12))
        );
        assert_eq!(
            saved_line(&shop, ITEM_KEY, "900005\t1"),
            Some((gemdraught, 3))
        );
        // And never more than an order holds: 9,999 of something that
        // stacks, 999 of something that doesn't.
        assert_eq!(
            saved_line(&shop, ITEM_KEY, "900005\t50000"),
            Some((gemdraught, 9_999))
        );
        assert_eq!(saved_line(&shop, ITEM_KEY, "900001\t50000").unwrap().1, 999);
    }

    #[test]
    fn a_saved_name_and_world_are_split_into_their_boxes() {
        assert_eq!(
            split_name_and_world("Mira Ashwood @ Cerberus"),
            Some(("Mira Ashwood".into(), "Cerberus".into()))
        );
        assert_eq!(
            split_name_and_world("Mira Ashwood@Cerberus"),
            Some(("Mira Ashwood".into(), "Cerberus".into()))
        );
        assert_eq!(split_name_and_world("Mira Ashwood"), None);
        assert_eq!(split_name_and_world("Mira Ashwood @ "), None);
    }

    #[test]
    fn the_character_line_uses_what_was_given() {
        assert_eq!(
            character_line(" Mira  Ashwood ", "cerberus"),
            "Mira Ashwood @ Cerberus"
        );
        assert_eq!(character_line("Mira Ashwood", ""), "Mira Ashwood");
        assert_eq!(character_line("", "Cerberus"), "@ Cerberus");
        assert_eq!(character_line(" ", " "), "");
    }
}
