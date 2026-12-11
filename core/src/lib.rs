//! The code the site and its services share, in one crate, so every program
//! that uses it reads, prices and checks things exactly the same way:
//!
//! - `ids` has an item's ID, a category's key and where an item's file goes;
//! - `config` reads and checks shop.toml;
//! - `stock` reads and checks stock.toml, the list of what's on sale;
//! - `item` reads and checks an item's own file;
//! - `catalogue` puts those together into the items on sale;
//! - `api` is the shop as the page is sent it;
//! - `basket` works out what an order costs and checks the buyer's details;
//! - `message` checks a message from the contact page;
//! - `tales` has the Tales pages' addresses, and the cards and tales the
//!   tales service sends them;
//! - `live` has the Live page's address, what the tales service reads from
//!   YouTube for it, and the YouTube addresses the page may use;
//! - `vars` fills in shop.toml's `${SHOP_…}` values and looks settings up.
//!
//! The orders service uses it to read the shop folder, to answer the page
//! with the shop, and to price and check the orders and messages it emails.
//! shop-tools, which the prices service runs, uses it to read the same
//! folder before it writes item files into it. The tales service uses it to
//! read shop.toml and to send the Tales pages their cards and tales, and the
//! Live page its livestreams. The site uses it in the browser, compiled to
//! WebAssembly, to read what the orders service sends and to price an order
//! as the receipt will.
//!
//! Reading the files in the shop folder is behind the `toml` feature, which
//! is on by default. The site turns it off, so the page carries no TOML
//! parser: it gets `api`, `basket`, `ids`, `live`, `message`, `tales` and
//! `vars`.
//!
//! Nothing in it reads a file, the environment or the clock: each program
//! passes in what a function needs, so the same code works in all of them.

pub mod api;
pub mod basket;
#[cfg(feature = "toml")]
pub mod catalogue;
#[cfg(feature = "toml")]
pub mod config;
pub mod ids;
#[cfg(feature = "toml")]
pub mod item;
pub mod live;
pub mod message;
#[cfg(feature = "toml")]
pub mod stock;
pub mod tales;
pub mod vars;
