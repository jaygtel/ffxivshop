//! The service's settings. Where things are comes from the command line;
//! everything else from the environment (on the server, compose.yaml passes
//! it in from the server's .env), or else from a .env file in the folder it
//! runs in, as when you try it out on your computer.

use crate::vars;
use std::net::SocketAddr;
use std::path::PathBuf;

pub const USAGE: &str = "\
Answers the page with the shop (its details, and what is on sale), and
emails the orders sent from the order panel, and the messages sent from the
contact page, through Postmark.

Usage: shop-orders [--listen ADDRESS] [--save-to FOLDER] [--assets ADDRESS]
                   [--check] [SHOP_FOLDER]

  --listen ADDRESS   where to answer (default 127.0.0.1:8081)
  --save-to FOLDER   save each email in FOLDER instead of sending it
  --assets ADDRESS   where the email's pictures and fonts come from
                     (default: [site] address in shop.toml)
  --check            check that the service is answering at --listen, for
                     Docker's health check
  SHOP_FOLDER        the shop folder: shop.toml, stock.toml and the item
                     files under stock/ (default shop-data)

Settings, from the environment or .env (see .env.example):
  POSTMARK_SERVER_TOKEN   Postmark server token (a secret)
  ORDER_EMAIL_FROM        the address orders come from, e.g. shop@your.domain
  ORDER_EMAIL_TO          the address orders go to
  POSTMARK_SMTP_PORT      587 (the default) or 2525
  ORDERS_PER_HOUR         orders an hour from one visitor, or one address (3)
  ORDERS_PER_DAY          orders a day for the whole shop (20)
  CONTACT_EMAIL_FROM      where messages come from, e.g. support@your.domain
  CONTACT_EMAIL_TO        the address messages go to
  MESSAGES_PER_HOUR       messages an hour from one visitor, or one address (3)
  MESSAGES_PER_DAY        messages a day for the whole site (20)
  SHOP_STATUS             open, busy or closed (open)
  SHOP_STATUS_NOTE        a line shown beside the status
  SHOP_...                the values shop.toml's ${SHOP_...} placeholders name,
                          such as SHOP_DISCORD and SHOP_EMAIL
";

pub struct Settings {
    pub listen: SocketAddr,
    pub shop_folder: PathBuf,
    /// Only check that the service is answering, then stop.
    pub check: bool,
    pub save_to: Option<PathBuf>,
    pub assets: Option<String>,
    pub token: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub stream: String,
    pub per_hour: u32,
    pub per_day: u32,
    /// The contact page's messages: where they come from and go to.
    pub contact_from: Option<String>,
    pub contact_to: Option<String>,
    pub messages_per_hour: u32,
    pub messages_per_day: u32,
}

/// Looks a setting up in the environment, then in the .env file's lines, by
/// the rule the tales service uses too (shop-core's `vars::setting`).
pub struct Lookup {
    /// Whether to look in the environment (the tests don't).
    environment: bool,
    dotenv: Vec<(String, String)>,
}

impl Lookup {
    pub fn new() -> Lookup {
        let dotenv = std::fs::read_to_string(".env")
            .map(|text| vars::read_env_file(&text))
            .unwrap_or_default();
        Lookup {
            environment: true,
            dotenv,
        }
    }

    pub fn get(&self, name: &str) -> Option<String> {
        vars::setting(
            name,
            |name| self.environment.then(|| std::env::var(name).ok()).flatten(),
            &self.dotenv,
        )
    }
}

impl Settings {
    /// Reads the command line (without the program's name) and the settings.
    pub fn read(args: &[String], lookup: &Lookup) -> Result<Settings, String> {
        let mut listen = "127.0.0.1:8081".to_string();
        let mut shop_folder = None;
        let mut check = false;
        let mut save_to = None;
        let mut assets = None;
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let mut value = |name: &str| {
                args.next()
                    .cloned()
                    .ok_or_else(|| format!("{name} needs a value after it"))
            };
            match arg.as_str() {
                "--listen" => listen = value("--listen")?,
                "--save-to" => save_to = Some(PathBuf::from(value("--save-to")?)),
                "--assets" => assets = Some(value("--assets")?),
                "--check" => check = true,
                "-h" | "--help" => return Err(String::new()),
                other if other.starts_with('-') => {
                    return Err(format!("unknown option {other}"));
                }
                other => {
                    if shop_folder.replace(PathBuf::from(other)).is_some() {
                        return Err("only one shop folder, please".into());
                    }
                }
            }
        }
        let listen: SocketAddr = listen.parse().map_err(|_| {
            format!("--listen {listen} should be an address and port, like 0.0.0.0:8080")
        })?;
        let number = |name: &str, default: u32| -> Result<u32, String> {
            match lookup.get(name) {
                None => Ok(default),
                Some(value) => value.parse::<u32>().ok().filter(|n| *n > 0).ok_or_else(|| {
                    format!("{name} should be a whole number above 0 (it's {value})")
                }),
            }
        };
        let smtp_port = number("POSTMARK_SMTP_PORT", 587)?;
        let smtp_port = u16::try_from(smtp_port)
            .map_err(|_| format!("POSTMARK_SMTP_PORT {smtp_port} isn't a port"))?;
        Ok(Settings {
            listen,
            shop_folder: shop_folder.unwrap_or_else(|| PathBuf::from("shop-data")),
            check,
            save_to,
            assets,
            token: lookup.get("POSTMARK_SERVER_TOKEN"),
            from: lookup.get("ORDER_EMAIL_FROM"),
            to: lookup.get("ORDER_EMAIL_TO"),
            smtp_host: lookup
                .get("POSTMARK_SMTP_HOST")
                .unwrap_or_else(|| "smtp.postmarkapp.com".into()),
            smtp_port,
            stream: lookup
                .get("POSTMARK_MESSAGE_STREAM")
                .unwrap_or_else(|| "outbound".into()),
            per_hour: number("ORDERS_PER_HOUR", 3)?,
            per_day: number("ORDERS_PER_DAY", 20)?,
            contact_from: lookup.get("CONTACT_EMAIL_FROM"),
            contact_to: lookup.get("CONTACT_EMAIL_TO"),
            messages_per_hour: number("MESSAGES_PER_HOUR", 3)?,
            messages_per_day: number("MESSAGES_PER_DAY", 20)?,
        })
    }

    /// The settings that sending orders needs and doesn't have. Saving to
    /// files doesn't need the token.
    pub fn missing(&self) -> Vec<&'static str> {
        self.missing_with(&self.from, "ORDER_EMAIL_FROM", &self.to, "ORDER_EMAIL_TO")
    }

    /// The same for sending the contact page's messages.
    pub fn missing_for_messages(&self) -> Vec<&'static str> {
        self.missing_with(
            &self.contact_from,
            "CONTACT_EMAIL_FROM",
            &self.contact_to,
            "CONTACT_EMAIL_TO",
        )
    }

    fn missing_with(
        &self,
        from: &Option<String>,
        from_name: &'static str,
        to: &Option<String>,
        to_name: &'static str,
    ) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if self.save_to.is_none() && self.token.is_none() {
            missing.push("POSTMARK_SERVER_TOKEN");
        }
        if from.is_none() {
            missing.push(from_name);
        }
        if to.is_none() {
            missing.push(to_name);
        }
        missing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(pairs: &[(&str, &str)]) -> Lookup {
        Lookup {
            environment: false,
            dotenv: pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }

    fn args(text: &str) -> Vec<String> {
        text.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn defaults() {
        let settings = Settings::read(&[], &lookup(&[])).unwrap();
        assert_eq!(settings.listen.to_string(), "127.0.0.1:8081");
        assert_eq!(settings.shop_folder, PathBuf::from("shop-data"));
        assert!(!settings.check);
        assert_eq!(settings.smtp_host, "smtp.postmarkapp.com");
        assert_eq!(settings.smtp_port, 587);
        assert_eq!(settings.stream, "outbound");
        assert_eq!((settings.per_hour, settings.per_day), (3, 20));
        assert_eq!(
            (settings.messages_per_hour, settings.messages_per_day),
            (3, 20)
        );
        assert_eq!(
            settings.missing(),
            [
                "POSTMARK_SERVER_TOKEN",
                "ORDER_EMAIL_FROM",
                "ORDER_EMAIL_TO"
            ]
        );
        assert_eq!(
            settings.missing_for_messages(),
            [
                "POSTMARK_SERVER_TOKEN",
                "CONTACT_EMAIL_FROM",
                "CONTACT_EMAIL_TO"
            ]
        );
    }

    #[test]
    fn the_server_and_its_env() {
        let settings = Settings::read(
            &args("--listen 0.0.0.0:8080 /shop-data"),
            &lookup(&[
                ("POSTMARK_SERVER_TOKEN", " secret "),
                ("ORDER_EMAIL_FROM", "shop@example.com"),
                ("ORDER_EMAIL_TO", "shop@example.com"),
                ("POSTMARK_SMTP_PORT", "2525"),
                ("ORDERS_PER_DAY", "50"),
                ("CONTACT_EMAIL_FROM", "support@example.com"),
                ("CONTACT_EMAIL_TO", "support@example.com"),
                ("MESSAGES_PER_HOUR", "5"),
            ]),
        )
        .unwrap();
        assert_eq!(settings.listen.to_string(), "0.0.0.0:8080");
        assert_eq!(settings.shop_folder, PathBuf::from("/shop-data"));
        assert_eq!(settings.token.as_deref(), Some("secret"));
        assert_eq!(settings.smtp_port, 2525);
        assert_eq!(settings.per_day, 50);
        assert!(settings.missing().is_empty());
        assert_eq!(
            settings.contact_from.as_deref(),
            Some("support@example.com")
        );
        assert_eq!(settings.contact_to.as_deref(), Some("support@example.com"));
        assert_eq!(
            (settings.messages_per_hour, settings.messages_per_day),
            (5, 20)
        );
        assert!(settings.missing_for_messages().is_empty());
    }

    #[test]
    fn orders_and_messages_are_set_up_apart() {
        // Messages only: orders aren't ready, but messages are.
        let settings = Settings::read(
            &[],
            &lookup(&[
                ("POSTMARK_SERVER_TOKEN", "secret"),
                ("CONTACT_EMAIL_FROM", "support@example.com"),
                ("CONTACT_EMAIL_TO", "support@example.com"),
            ]),
        )
        .unwrap();
        assert_eq!(settings.missing(), ["ORDER_EMAIL_FROM", "ORDER_EMAIL_TO"]);
        assert!(settings.missing_for_messages().is_empty());
    }

    #[test]
    fn saving_to_files_needs_no_token() {
        let settings = Settings::read(
            &args("--save-to target/emails --assets http://localhost:8080"),
            &lookup(&[
                ("ORDER_EMAIL_FROM", "shop@example.com"),
                ("ORDER_EMAIL_TO", "shop@example.com"),
            ]),
        )
        .unwrap();
        assert!(settings.missing().is_empty());
        assert_eq!(settings.assets.as_deref(), Some("http://localhost:8080"));
    }

    #[test]
    fn the_health_check_asks_the_same_address() {
        let settings =
            Settings::read(&args("--listen 0.0.0.0:8080 --check"), &lookup(&[])).unwrap();
        assert!(settings.check);
        assert_eq!(settings.listen.to_string(), "0.0.0.0:8080");
    }

    #[test]
    fn an_empty_setting_counts_as_not_set() {
        // The later line wins, spaces are dropped, and an empty value is no
        // value: shop-core's rule, the same as the tales service's.
        let lookup = lookup(&[
            ("ORDER_EMAIL_TO", "old@example.com"),
            ("ORDER_EMAIL_TO", " shop@example.com "),
            ("ORDER_EMAIL_FROM", "   "),
        ]);
        assert_eq!(
            lookup.get("ORDER_EMAIL_TO").as_deref(),
            Some("shop@example.com")
        );
        assert_eq!(lookup.get("ORDER_EMAIL_FROM"), None);
        assert_eq!(lookup.get("CONTACT_EMAIL_TO"), None);
    }

    #[test]
    fn mistakes_are_explained() {
        assert!(Settings::read(&args("--listen nowhere"), &lookup(&[])).is_err());
        assert!(Settings::read(&args("--save-to"), &lookup(&[])).is_err());
        // The prices file went when the shop moved to its folder.
        assert!(Settings::read(&args("--prices prices.json"), &lookup(&[])).is_err());
        assert!(Settings::read(&args("--colour gold"), &lookup(&[])).is_err());
        assert!(Settings::read(&args("shop-data other-shop"), &lookup(&[])).is_err());
        assert!(Settings::read(&[], &lookup(&[("ORDERS_PER_HOUR", "lots")])).is_err());
        assert!(Settings::read(&[], &lookup(&[("ORDERS_PER_DAY", "0")])).is_err());
        assert!(Settings::read(&[], &lookup(&[("POSTMARK_SMTP_PORT", "70000")])).is_err());
        assert!(Settings::read(&[], &lookup(&[("MESSAGES_PER_HOUR", "-1")])).is_err());
        assert!(Settings::read(&[], &lookup(&[("MESSAGES_PER_DAY", "0")])).is_err());
    }
}
