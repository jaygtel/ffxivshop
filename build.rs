//! Checks shop.toml before the site is built, with the same code the site
//! uses to read it. A mistake stops the build and says what to fix.
//!
//! The site is built from the copy it checked, written to OUT_DIR, with its
//! `${SHOP_…}` values, such as the Discord name and email, still in it: the
//! page fills them in when it opens (see src/details.rs), from /details.json,
//! which the site's container writes from the server's .env when it starts.
//! Here they're looked up in the environment, then in `.env`, to check
//! shop.toml with, and written to OUT_DIR/details.json, which the page falls
//! back on when there's no /details.json, as under trunk serve. A Docker build
//! has none of them (.dockerignore keeps .env out), so an image's copy is
//! empty.
//!
//! A value that isn't set shows its example on a sample shop, with a warning.
//! The live site (demo = false) leaves it out instead.
//!
//! The settings that aren't in shop.toml (SHOP_STATUS and SHOP_STATUS_NOTE,
//! see model::SETTINGS) go into OUT_DIR/details.json the same way, so
//! `trunk serve` shows the shop open, busy or closed as your .env says.

#[allow(dead_code)]
#[path = "src/model.rs"]
mod model;
// Leaving values out is for the live site, when the page opens.
#[allow(dead_code)]
#[path = "src/vars.rs"]
mod vars;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

fn main() {
    println!("cargo:rerun-if-changed=shop.toml");
    println!("cargo:rerun-if-changed=src/model.rs");
    println!("cargo:rerun-if-changed=src/vars.rs");
    // Watched even before it exists, so creating it is noticed too.
    println!("cargo:rerun-if-changed=.env");

    let text = match std::fs::read_to_string("shop.toml") {
        Ok(text) => text,
        Err(e) => {
            eprintln!("\nCouldn't read shop.toml: {e}\n");
            std::process::exit(1);
        }
    };

    // On your computer, .env is read directly. A Docker build has no .env and
    // no SHOP_ settings, so no image ever holds their values.
    let dotenv: HashMap<String, String> = std::fs::read_to_string(".env")
        .map(|text| vars::read_env_file(&text).into_iter().collect())
        .unwrap_or_default();
    // The values found, for OUT_DIR/details.json.
    let found = RefCell::new(BTreeMap::new());
    let value = |name: &str| {
        println!("cargo:rerun-if-env-changed={name}");
        let value = std::env::var(name)
            .ok()
            .filter(|value| !value.is_empty())
            .or_else(|| dotenv.get(name).cloned())
            .filter(|value| !value.is_empty());
        if let Some(value) = &value {
            found.borrow_mut().insert(name.to_string(), value.clone());
        }
        value
    };
    let filled = vars::fill(&text, vars::Unset::Example, value);
    let filled = match filled {
        Ok(filled) => filled,
        Err(problems) => fail(&problems),
    };

    let mut shop = match model::Shop::from_toml(&filled.text) {
        Ok(shop) => shop,
        Err(problems) => fail(&problems),
    };
    // Whether the shop is open, as your .env says. A mistake there only
    // closes the shop, so it's a warning.
    if let Some(problem) = shop.apply_settings(value) {
        println!("cargo:warning=.env: {problem}");
    }

    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let json = serde_json::to_string(&found.into_inner()).expect("names and values are text");
    for (name, contents) in [
        ("shop.toml", text.as_str()),
        ("details.json", json.as_str()),
    ] {
        if let Err(e) = std::fs::write(out.join(name), contents) {
            eprintln!("\nCouldn't write {}: {e}\n", out.join(name).display());
            std::process::exit(1);
        }
    }

    for (name, example) in &filled.unset {
        let shown = if shop.shop.demo {
            format!("shows the example \"{example}\"")
        } else {
            "leaves it out, as the live site (demo = false) never shows an example".to_string()
        };
        println!(
            "cargo:warning=shop.toml: {name} isn't set in .env, so on your computer the page {shown}. On the server, the site gets it from the server's .env."
        );
    }
    for warning in shop.warnings() {
        println!("cargo:warning=shop.toml: {warning}");
    }
}

fn fail(problems: &str) -> ! {
    eprintln!("\nshop.toml needs fixing before the site can be built:\n");
    for line in problems.lines() {
        eprintln!("  {line}");
    }
    eprintln!();
    std::process::exit(1);
}
