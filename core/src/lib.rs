//! The code the site and its services share, in one crate, so every program
//! that uses it reads, prices and checks things exactly the same way:
//!
//! - `model` reads and checks shop.toml;
//! - `basket` works out what an order costs and checks the buyer's details;
//! - `message` checks a message from the contact page;
//! - `prices` reads the market prices the prices service writes;
//! - `tales` has the Tales pages' addresses, and the cards and tales the
//!   tales service sends them;
//! - `vars` fills in shop.toml's `${SHOP_…}` values.
//!
//! The site uses it in the browser, compiled to WebAssembly, and in build.rs,
//! which checks shop.toml before the site is built. The orders service uses it
//! to price and check the orders and messages it emails, and the tales service
//! to read shop.toml and send the Tales pages their cards and tales. Nothing
//! in it reads a file, the environment or the clock: each program passes in
//! what a function needs, so the same code works in all of them.

// Until each file moves into this crate, it's compiled from where it was in
// the site's src/, so the programs can switch to this crate first.
#[path = "../../src/basket.rs"]
pub mod basket;
#[path = "../../src/message.rs"]
pub mod message;
#[path = "../../src/model.rs"]
pub mod model;
#[path = "../../src/prices.rs"]
pub mod prices;
#[path = "../../src/tales.rs"]
pub mod tales;
#[path = "../../src/vars.rs"]
pub mod vars;
