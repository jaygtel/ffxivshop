//! The service's settings. Where things are comes from the command line;
//! Ghost's address and key from the environment (on the server, compose.yaml
//! passes them in from the server's .env), or else from a .env file in the
//! folder it runs in, as when you try it out on your computer.

use crate::vars;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;

pub const USAGE: &str = "\
Reads Tales From Eorzea from Ghost for the site: the cards, the tales and
their pictures, and each Tales page's link-preview tags.

Usage: shop-tales [--listen ADDRESS] [--page FILE] [--check] [SHOP_TOML]

  --listen ADDRESS   where to answer (default 127.0.0.1:8082)
  --page FILE        the site's built index.html, which the Tales pages are
                     made from (on the server, /app/index.html); without it,
                     only the cards, tales and pictures are answered
  --check            check that the service is answering at --listen, for
                     Docker's health check
  SHOP_TOML          the shop, for its name and address (default shop.toml)

Settings, from the environment or .env (see .env.example):
  GHOST_CONTENT_API_KEY   the Content API key of Ghost's Tales service
                          integration
  GHOST_URL               where to read Ghost
                          (default http://aether-allure-ghost:2368)
";

/// Where Ghost is on the server: its container, on the traefik_proxy
/// network.
pub const GHOST_ON_THE_SERVER: &str = "http://aether-allure-ghost:2368";

pub struct Settings {
    pub listen: SocketAddr,
    pub page: Option<PathBuf>,
    pub shop_toml: PathBuf,
    /// Only check that the service is answering, then stop.
    pub check: bool,
    /// Ghost's address, with no / at the end.
    pub ghost: String,
    pub key: Option<String>,
}

/// Looks a setting up in the environment, then in the .env file's lines.
pub struct Lookup {
    /// Whether to look in the environment (the tests don't).
    environment: bool,
    dotenv: HashMap<String, String>,
}

impl Lookup {
    pub fn new() -> Lookup {
        let dotenv = std::fs::read_to_string(".env")
            .map(|text| vars::read_env_file(&text).into_iter().collect())
            .unwrap_or_default();
        Lookup {
            environment: true,
            dotenv,
        }
    }

    pub fn get(&self, name: &str) -> Option<String> {
        self.environment
            .then(|| std::env::var(name).ok())
            .flatten()
            .or_else(|| self.dotenv.get(name).cloned())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    }
}

impl Settings {
    /// Reads the command line (without the program's name) and the settings.
    pub fn read(args: &[String], lookup: &Lookup) -> Result<Settings, String> {
        let mut listen = "127.0.0.1:8082".to_string();
        let mut page = None;
        let mut shop_toml = None;
        let mut check = false;
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let mut value = |name: &str| {
                args.next()
                    .cloned()
                    .ok_or_else(|| format!("{name} needs a value after it"))
            };
            match arg.as_str() {
                "--listen" => listen = value("--listen")?,
                "--page" => page = Some(PathBuf::from(value("--page")?)),
                "--check" => check = true,
                "-h" | "--help" => return Err(String::new()),
                other if other.starts_with('-') => {
                    return Err(format!("unknown option {other}"));
                }
                other => {
                    if shop_toml.replace(PathBuf::from(other)).is_some() {
                        return Err("only one shop.toml, please".into());
                    }
                }
            }
        }
        let listen: SocketAddr = listen.parse().map_err(|_| {
            format!("--listen {listen} should be an address and port, like 0.0.0.0:8080")
        })?;
        let ghost = lookup
            .get("GHOST_URL")
            .unwrap_or_else(|| GHOST_ON_THE_SERVER.into())
            .trim_end_matches('/')
            .to_string();
        if !ghost.starts_with("http://") && !ghost.starts_with("https://") {
            return Err(format!(
                "GHOST_URL should start with http:// or https:// (it's {ghost})"
            ));
        }
        Ok(Settings {
            listen,
            page,
            shop_toml: shop_toml.unwrap_or_else(|| PathBuf::from("shop.toml")),
            check,
            ghost,
            key: lookup.get("GHOST_CONTENT_API_KEY"),
        })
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
        assert_eq!(settings.listen.to_string(), "127.0.0.1:8082");
        assert_eq!(settings.page, None);
        assert_eq!(settings.shop_toml, PathBuf::from("shop.toml"));
        assert!(!settings.check);
        assert_eq!(settings.ghost, "http://aether-allure-ghost:2368");
        assert_eq!(settings.key, None);
    }

    #[test]
    fn the_server_and_its_env() {
        let settings = Settings::read(
            &args("--listen 0.0.0.0:8080 --page /app/index.html /app/shop.toml"),
            &lookup(&[("GHOST_CONTENT_API_KEY", " 0123456789abcdef0123456789 ")]),
        )
        .unwrap();
        assert_eq!(settings.listen.to_string(), "0.0.0.0:8080");
        assert_eq!(settings.page, Some(PathBuf::from("/app/index.html")));
        assert_eq!(settings.shop_toml, PathBuf::from("/app/shop.toml"));
        assert_eq!(settings.key.as_deref(), Some("0123456789abcdef0123456789"));
    }

    #[test]
    fn your_computer_reads_ghost_through_cms() {
        let settings = Settings::read(
            &args("--check"),
            &lookup(&[("GHOST_URL", "https://cms.aetherandallure.com/")]),
        )
        .unwrap();
        assert!(settings.check);
        assert_eq!(settings.ghost, "https://cms.aetherandallure.com");
    }

    #[test]
    fn mistakes_are_explained() {
        assert!(Settings::read(&args("--listen nowhere"), &lookup(&[])).is_err());
        assert!(Settings::read(&args("--page"), &lookup(&[])).is_err());
        assert!(Settings::read(&args("--colour gold"), &lookup(&[])).is_err());
        assert!(Settings::read(&args("a.toml b.toml"), &lookup(&[])).is_err());
        assert!(Settings::read(&[], &lookup(&[("GHOST_URL", "cms.example.com")])).is_err());
        assert_eq!(
            Settings::read(&args("--help"), &lookup(&[])).err(),
            Some(String::new())
        );
    }
}
