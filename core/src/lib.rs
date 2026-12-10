//! The code the site and its services share, in one crate, so every program
//! that uses it reads, prices and checks things exactly the same way:
//!
//! - `model` reads and checks shop.toml;
//! - `basket` works out what an order costs and checks the buyer's details;
//! - `message` checks a message from the contact page;
//! - `prices` writes and reads the market prices file;
//! - `tales` has the Tales pages' addresses, and the cards and tales the
//!   tales service sends them;
//! - `vars` fills in shop.toml's `${SHOP_…}` values.
//!
//! The site uses it in the browser, compiled to WebAssembly, and in build.rs,
//! which checks shop.toml before the site is built. The orders service uses it
//! to price and check the orders and messages it emails, and the tales service
//! to read shop.toml and send the Tales pages their cards and tales. shop-tools,
//! which the prices service runs, uses it to write the prices file. Nothing
//! in it reads a file, the environment or the clock: each program passes in
//! what a function needs, so the same code works in all of them.

pub mod basket;
pub mod message;
pub mod model;
pub mod prices;
pub mod tales;
pub mod vars;
