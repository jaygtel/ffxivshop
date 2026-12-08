//! The shop details kept out of the code: shop.toml's `${SHOP_…}` values,
//! such as the Discord name and email (see core/src/vars.rs). They aren't
//! built into the site. The page fills them in when it opens, before it shows
//! anything (src/main.rs loads them), from /details.json, which the site's
//! container writes from the server's .env when it starts
//! (deploy/details.sh). Without that file, as under trunk serve, it uses the
//! values build.rs found in your .env instead.
//!
//! A value set in neither place shows shop.toml's example on a sample shop
//! (demo = true), and the sample-shop notice says so. The live site
//! (demo = false) never shows an example: it leaves that line of shop.toml
//! out, so a contact it hasn't been given isn't shown at all.
//!
//! The same file carries the settings that aren't in shop.toml: whether the
//! shop takes orders, and the note beside that (model::SETTINGS).

use crate::model::Shop;
use crate::vars::{self, Unset};
use std::collections::HashMap;

/// Where the server serves the file (see deploy/nginx.conf).
pub const ADDRESS: &str = "/details.json";

/// The details by name, such as SHOP_EMAIL and its address.
pub type Details = HashMap<String, String>;

/// shop.toml as build.rs checked it, with its `${SHOP_…}` values still in
/// it.
const SHOP_TOML: &str = include_str!(concat!(env!("OUT_DIR"), "/shop.toml"));

/// The values build.rs found when it built the site: on your computer, the
/// ones in your .env. The images GitHub builds have none, as .env never goes
/// there.
const FROM_THE_BUILD: &str = include_str!(concat!(env!("OUT_DIR"), "/details.json"));

/// Reads a details file. Ok(None) when the text isn't one at all, such as the
/// page `trunk serve` sends for a file it doesn't have.
pub fn read(text: &str) -> Result<Option<Details>, String> {
    if !text.trim_start().starts_with('{') {
        return Ok(None);
    }
    serde_json::from_str(text)
        .map(Some)
        .map_err(|e| e.to_string())
}

/// The shop, with its `${SHOP_…}` values and settings filled in from
/// `served` (/details.json, if the page could load it), or else from the
/// values build.rs found.
pub fn open_shop(served: Option<&Details>) -> Result<Shop, String> {
    let built = read(FROM_THE_BUILD).ok().flatten().unwrap_or_default();
    let lookup = |name: &str| {
        served
            .and_then(|served| served.get(name))
            .or_else(|| built.get(name))
            .cloned()
    };
    let mut shop = fill_in(SHOP_TOML, lookup)?;
    if let Some(problem) = shop.apply_settings(lookup) {
        leptos::logging::warn!("{problem}");
    }
    Ok(shop)
}

/// Reads `text` (shop.toml) with its values filled in. On the live site,
/// anything that isn't set is left out rather than shown as its example.
fn fill_in(text: &str, lookup: impl Fn(&str) -> Option<String>) -> Result<Shop, String> {
    let filled = vars::fill(text, Unset::Example, &lookup)?;
    let mut shop = Shop::from_toml(&filled.text)?;
    let unset = if shop.shop.demo || filled.unset.is_empty() {
        filled.unset
    } else {
        let left_out = vars::fill(text, Unset::LeaveOut, &lookup)?;
        shop = Shop::from_toml(&left_out.text)?;
        left_out.unset
    };
    shop.unset = unset.into_iter().map(|(name, _)| name).collect();
    Ok(shop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            pairs
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.to_string())
        }
    }

    /// shop.toml as a sample shop or as the live site, whichever it is now.
    fn shop_toml(demo: bool) -> String {
        let text = SHOP_TOML
            .replacen("\ndemo = true\n", "\ndemo = false\n", 1)
            .replacen("\ndemo = false\n", &format!("\ndemo = {demo}\n"), 1);
        assert!(text.contains(&format!("\ndemo = {demo}\n")));
        text
    }

    #[test]
    fn reads_what_the_container_writes() {
        let details =
            read("{\"SHOP_DISCORD\":\"mira.crafts\",\"SHOP_EMAIL\":\"mira@example.com\"}\n")
                .unwrap()
                .unwrap();
        assert_eq!(details["SHOP_DISCORD"], "mira.crafts");
        assert_eq!(details["SHOP_EMAIL"], "mira@example.com");
        assert_eq!(read("{}\n"), Ok(Some(Details::new())));
        // What `trunk serve` answers for a file it doesn't have.
        assert_eq!(read("<!DOCTYPE html><html></html>"), Ok(None));
        assert!(read("{\"SHOP_EMAIL\":1}").is_err());
        assert!(read("{\"SHOP_EMAIL\":").is_err());
    }

    #[test]
    fn what_build_rs_found_is_readable() {
        assert!(
            matches!(read(FROM_THE_BUILD), Ok(Some(_))),
            "{FROM_THE_BUILD}"
        );
    }

    #[test]
    fn a_sample_shop_shows_the_examples_it_needs() {
        let shop = fill_in(
            &shop_toml(true),
            from(&[
                ("SHOP_EMAIL", "mira@example.com"),
                ("SHOP_DISCORD_PROFILE", "https://discord.com/users/123"),
                (
                    "SHOP_LODESTONE_PROFILE",
                    "https://eu.finalfantasyxiv.com/lodestone/character/1/",
                ),
            ]),
        )
        .unwrap();
        assert!(shop.shop.demo);
        assert_eq!(shop.contact.discord.as_deref(), Some("your.discord.name"));
        assert_eq!(shop.contact.email.as_deref(), Some("mira@example.com"));
        assert_eq!(shop.social.x.as_deref(), Some("https://x.com/your-handle"));
        assert_eq!(shop.unset, ["SHOP_DISCORD", "SHOP_X_PROFILE"]);
    }

    #[test]
    fn the_live_site_never_shows_an_example() {
        let live = shop_toml(false);
        let shop = fill_in(
            &live,
            from(&[
                ("SHOP_EMAIL", "mira@example.com"),
                ("SHOP_X_PROFILE", "https://x.com/mira"),
            ]),
        )
        .unwrap();
        assert!(!shop.shop.demo);
        assert_eq!(shop.contact.discord, None);
        assert_eq!(shop.contact.email.as_deref(), Some("mira@example.com"));
        assert_eq!(shop.social.discord, None);
        assert_eq!(shop.social.x.as_deref(), Some("https://x.com/mira"));
        assert_eq!(shop.social.lodestone, None);
        assert_eq!(
            shop.unset,
            [
                "SHOP_DISCORD",
                "SHOP_DISCORD_PROFILE",
                "SHOP_LODESTONE_PROFILE"
            ]
        );

        let shop = fill_in(&live, from(&[])).unwrap();
        assert_eq!((shop.contact.discord, shop.contact.email), (None, None));
        assert!(shop.social.profiles().is_empty());
        assert_eq!(
            shop.unset,
            [
                "SHOP_DISCORD",
                "SHOP_EMAIL",
                "SHOP_DISCORD_PROFILE",
                "SHOP_X_PROFILE",
                "SHOP_LODESTONE_PROFILE"
            ]
        );

        let shop = fill_in(
            &live,
            from(&[
                ("SHOP_DISCORD", "mira.crafts"),
                ("SHOP_EMAIL", "mira@example.com"),
                ("SHOP_DISCORD_PROFILE", "https://discord.com/users/123"),
                ("SHOP_X_PROFILE", "https://x.com/mira"),
                (
                    "SHOP_LODESTONE_PROFILE",
                    "https://eu.finalfantasyxiv.com/lodestone/character/1/",
                ),
            ]),
        )
        .unwrap();
        assert_eq!(shop.contact.discord.as_deref(), Some("mira.crafts"));
        assert_eq!(shop.social.profiles().len(), 3);
        assert!(shop.unset.is_empty());
    }

    #[test]
    fn the_served_file_comes_before_what_build_rs_found() {
        let served = Details::from([("SHOP_DISCORD".to_string(), "mira.crafts".to_string())]);
        let shop = open_shop(Some(&served)).unwrap();
        assert_eq!(shop.contact.discord.as_deref(), Some("mira.crafts"));
        assert!(!shop.unset.contains(&"SHOP_DISCORD".to_string()));
        // Without the file, the page still opens.
        open_shop(None).unwrap();
    }

    #[test]
    fn the_served_file_says_whether_the_shop_is_open() {
        let served = Details::from([
            ("SHOP_STATUS".to_string(), "closed".to_string()),
            (
                "SHOP_STATUS_NOTE".to_string(),
                "Back on 12 February.".to_string(),
            ),
        ]);
        let shop = open_shop(Some(&served)).unwrap();
        assert!(!shop.shop.status.takes_orders());
        assert_eq!(shop.closed_note(), "Back on 12 February.");
        // They're settings, not shop.toml values, so nothing is left out.
        assert!(
            !shop
                .unset
                .iter()
                .any(|name| name.starts_with("SHOP_STATUS"))
        );
    }

    /// One service's part of compose.yaml.
    fn service(compose: &str, name: &str) -> String {
        let mut lines = compose
            .lines()
            .skip_while(|line| *line != format!("  {name}:"));
        let mut part: Vec<&str> = lines.next().into_iter().collect();
        assert!(!part.is_empty(), "compose.yaml has no {name} service");
        part.extend(lines.take_while(|line| line.is_empty() || line.starts_with("    ")));
        part.join("\n") + "\n"
    }

    /// The server passes every `${SHOP_…}` value shop.toml uses, and every
    /// setting, to the site's container, which writes them where nginx serves
    /// them from.
    #[test]
    fn the_server_hands_the_page_every_value_it_needs() {
        let compose = include_str!("../compose.yaml");
        let nginx = include_str!("../deploy/nginx.conf");
        let script = include_str!("../deploy/details.sh");
        let dockerfile = include_str!("../Dockerfile");
        let names = vars::fill(SHOP_TOML, Unset::Example, |_| None)
            .unwrap()
            .unset;
        assert!(!names.is_empty());
        let site = service(compose, "site");
        let settings = crate::model::SETTINGS.map(String::from);
        for name in names.into_iter().map(|(name, _)| name).chain(settings) {
            assert!(
                site.contains(&format!("      {name}: ${{{name}:-}}\n")),
                "compose.yaml doesn't pass {name} to the site: add `{name}: ${{{name}:-}}` under its environment"
            );
        }
        // The orders service turns orders away while the shop is closed.
        assert!(
            service(compose, "orders").contains("      SHOP_STATUS: ${SHOP_STATUS:-}\n"),
            "compose.yaml doesn't pass SHOP_STATUS to the orders service"
        );
        assert!(nginx.contains(&format!(
            "location = {ADDRESS} {{\n        alias /tmp/details.json;\n    }}"
        )));
        assert!(script.contains("\nfile=/tmp/details.json\n"));
        assert!(dockerfile.contains(
            "\nCOPY --chmod=0755 deploy/details.sh /docker-entrypoint.d/40-details.sh\n"
        ));
    }
}
