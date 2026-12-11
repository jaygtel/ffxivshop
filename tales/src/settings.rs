//! The service's settings. Where things are comes from the command line;
//! Ghost's address and key, and the YouTube channel and key, from the
//! environment (on the server, compose.yaml passes them in from the server's
//! .env), or else from a .env file in the folder it runs in, as when you try
//! it out on your computer.

use crate::vars;
use shop_core::live;
use std::net::SocketAddr;
use std::path::PathBuf;

pub const USAGE: &str = "\
Reads Tales From Eorzea from Ghost for the site: the cards, the tales and
their pictures, and each Tales page's link-preview tags. Reads the Live
page's livestreams, playlists and Shorts from YouTube.

Usage: shop-tales [--listen ADDRESS] [--page FILE] [--check] [SHOP_FOLDER]

  --listen ADDRESS   where to answer (default 127.0.0.1:8082)
  --page FILE        the site's built index.html, which the Tales pages are
                     made from (on the server, /app/index.html); without it,
                     only the cards, tales and pictures are answered
  --check            check that the service is answering at --listen, for
                     Docker's health check
  SHOP_FOLDER        the shop folder, for the name and address in its
                     shop.toml (default shop-data)

Settings, from the environment or .env (see .env.example):
  GHOST_CONTENT_API_KEY   the Content API key of Ghost's Tales service
                          integration
  GHOST_URL               where to read Ghost
                          (default http://aether-allure-ghost:2368)
  YOUTUBE_CHANNEL         the handle of the YouTube channel the Live page
                          shows, such as @yourchannel
  YOUTUBE_API_KEY         a Google API key allowed to use the YouTube Data
                          API v3; until both are set, the Live page shows
                          sample content
";

/// Where Ghost is on the server: its container, on the traefik_proxy
/// network.
pub const GHOST_ON_THE_SERVER: &str = "http://aether-allure-ghost:2368";

pub struct Settings {
    pub listen: SocketAddr,
    pub page: Option<PathBuf>,
    pub shop_folder: PathBuf,
    /// Only check that the service is answering, then stop.
    pub check: bool,
    /// Ghost's address, with no / at the end.
    pub ghost: String,
    pub key: Option<String>,
    /// The YouTube channel's handle, with its @.
    pub youtube_channel: Option<String>,
    pub youtube_key: Option<String>,
}

/// Looks a setting up in the environment, then in the .env file's lines, by
/// the rule the orders service uses too (shop-core's `vars::setting`).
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
        let mut listen = "127.0.0.1:8082".to_string();
        let mut page = None;
        let mut shop_folder = None;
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
                    if shop_folder.replace(PathBuf::from(other)).is_some() {
                        return Err("only one shop folder, please".into());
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
        // The handle as YouTube shows it, with or without its @.
        let youtube_channel = match lookup.get("YOUTUBE_CHANNEL") {
            Some(channel) => {
                let handle = format!("@{}", channel.trim_start_matches('@'));
                if !live::is_handle(&handle) {
                    return Err(format!(
                        "YOUTUBE_CHANNEL should be the channel's handle, like @yourchannel (it's {channel})"
                    ));
                }
                Some(handle)
            }
            None => None,
        };
        Ok(Settings {
            listen,
            page,
            shop_folder: shop_folder.unwrap_or_else(|| PathBuf::from("shop-data")),
            check,
            ghost,
            key: lookup.get("GHOST_CONTENT_API_KEY"),
            youtube_channel,
            youtube_key: lookup.get("YOUTUBE_API_KEY"),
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
        assert_eq!(settings.shop_folder, PathBuf::from("shop-data"));
        assert!(!settings.check);
        assert_eq!(settings.ghost, "http://aether-allure-ghost:2368");
        assert_eq!(settings.key, None);
        assert_eq!(settings.youtube_channel, None);
        assert_eq!(settings.youtube_key, None);
    }

    #[test]
    fn the_channel_is_a_handle() {
        for written in ["@yourchannel", "yourchannel", " @yourchannel "] {
            let settings = Settings::read(
                &[],
                &lookup(&[("YOUTUBE_CHANNEL", written), ("YOUTUBE_API_KEY", "a-key")]),
            )
            .unwrap();
            assert_eq!(settings.youtube_channel.as_deref(), Some("@yourchannel"));
            assert_eq!(settings.youtube_key.as_deref(), Some("a-key"));
        }
        for wrong in ["https://www.youtube.com/@yourchannel", "your channel", "@"] {
            assert!(
                Settings::read(&[], &lookup(&[("YOUTUBE_CHANNEL", wrong)])).is_err(),
                "{wrong}"
            );
        }
    }

    #[test]
    fn the_server_and_its_env() {
        let settings = Settings::read(
            &args("--listen 0.0.0.0:8080 --page /app/index.html /shop-data"),
            &lookup(&[("GHOST_CONTENT_API_KEY", " 0123456789abcdef0123456789 ")]),
        )
        .unwrap();
        assert_eq!(settings.listen.to_string(), "0.0.0.0:8080");
        assert_eq!(settings.page, Some(PathBuf::from("/app/index.html")));
        assert_eq!(settings.shop_folder, PathBuf::from("/shop-data"));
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
        assert!(Settings::read(&args("shop-data other-shop"), &lookup(&[])).is_err());
        assert!(Settings::read(&[], &lookup(&[("GHOST_URL", "cms.example.com")])).is_err());
        assert_eq!(
            Settings::read(&args("--help"), &lookup(&[])).err(),
            Some(String::new())
        );
    }
}
