//! The orders service: the shop's backend. It reads the shop folder
//! (shop.toml, stock.toml and the item files), holds the catalogue in memory
//! and answers the page with it (GET /api/shop), so nothing about the shop
//! is built into the site. See catalogue.rs.
//!
//! The order panel's Send by email sends it each order (POST /api/order). It
//! checks the order, prices it from that same catalogue, and emails a
//! receipt through Postmark to the shop, with Reply-To set to the buyer, so
//! replying answers them. The buyer gets no copy, as the address they gave
//! hasn't been confirmed.
//!
//! The contact page sends it each message too (POST /api/contact). It checks
//! the message and emails it through Postmark to the shop, with Reply-To set
//! to the visitor, so replying answers them.
//!
//! On the server it runs in its own container next to the site, and the
//! site's nginx passes all three on to it (see compose.yaml and
//! deploy/nginx.conf). Run `shop-orders --help` for its options and
//! settings.

// The shop's own code, shared with the site (core/), so the page is sent
// the types it reads, the receipt prices and checks an order exactly as the
// order panel does, and a message is checked exactly as the contact page
// checks it.
#[cfg(test)]
use shop_core::ids;
use shop_core::{api, basket, message, vars};

mod catalogue;
mod clock;
mod letter;
mod limits;
mod look;
mod mail;
mod order;
mod receipt;
mod settings;

use axum::Json;
use axum::Router;
use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use basket::{Answer, EmailOrder};
use catalogue::Shelf;
use lettre::message::Mailbox;
use limits::{Limits, Reached};
use mail::{Addresses, Mailer};
use message::{ContactMessage, Reply};
use settings::{Lookup, Settings};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Service {
    /// The shop: its settings from shop.toml, read when the service starts,
    /// and the catalogue, read again whenever the shop folder changes.
    shelf: Shelf,
    /// None when the settings for sending orders are missing.
    mailer: Option<Mailer>,
    limits: Limits,
    /// The same for the contact page's messages, which have limits of their
    /// own.
    messenger: Option<Mailer>,
    message_limits: Limits,
    /// Where the email's pictures and fonts come from.
    assets: String,
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let settings = match Settings::read(&args, &Lookup::new()) {
        Ok(settings) => settings,
        Err(problem) => {
            if problem.is_empty() {
                print!("{}", settings::USAGE);
                return;
            }
            eprintln!("shop-orders: {problem}\n\n{}", settings::USAGE);
            std::process::exit(2);
        }
    };
    if settings.check {
        let listen = settings.listen;
        let answering = tokio::task::spawn_blocking(move || check(listen))
            .await
            .unwrap_or(false);
        std::process::exit(if answering { 0 } else { 1 });
    }
    let lookup = Lookup::new();
    let config = match catalogue::open_config(&settings.shop_folder, |name| lookup.get(name)) {
        Ok(config) => config,
        Err(problem) => {
            eprintln!("shop-orders: {problem}");
            std::process::exit(1);
        }
    };
    let shelf = Shelf::open(settings.shop_folder.clone(), config);
    let shop = shelf.about();
    if !shop.shop.status.takes_orders() {
        println!(
            "The shop is closed (SHOP_STATUS), so orders are turned away. Messages from the contact page still go through."
        );
    }

    let missing = settings.missing();
    let mailer = if !missing.is_empty() {
        println!(
            "Orders can't be emailed until these are set in .env: {}. Until then the order panel says so.",
            missing.join(", ")
        );
        None
    } else {
        Some(make_mailer(
            &settings,
            &Addresses {
                shop_name: &shop.shop.name,
                from: settings.from.as_deref().unwrap_or_default(),
                to: settings.to.as_deref().unwrap_or_default(),
                settings: "ORDER_EMAIL",
            },
        ))
    };
    let missing = settings.missing_for_messages();
    let messenger = if !missing.is_empty() {
        println!(
            "Messages from the contact page can't be emailed until these are set in .env: {}. Until then the contact page says so.",
            missing.join(", ")
        );
        None
    } else {
        Some(make_mailer(
            &settings,
            &Addresses {
                shop_name: &shop.shop.name,
                from: settings.contact_from.as_deref().unwrap_or_default(),
                to: settings.contact_to.as_deref().unwrap_or_default(),
                settings: "CONTACT_EMAIL",
            },
        ))
    };

    let assets = settings
        .assets
        .clone()
        .or_else(|| shop.site.address.clone())
        .unwrap_or_default();
    let service = Arc::new(Service {
        shelf,
        mailer,
        limits: Limits::new(settings.per_hour, settings.per_day),
        messenger,
        message_limits: Limits::new(settings.messages_per_hour, settings.messages_per_day),
        assets,
    });
    let app = router(service.clone());

    let listener = match tokio::net::TcpListener::bind(settings.listen).await {
        Ok(listener) => listener,
        Err(e) => {
            eprintln!("shop-orders: can't listen on {}: {e}", settings.listen);
            std::process::exit(1);
        }
    };
    // The shop folder is looked at every minute from here on, for a new
    // stock.toml or item files shop-tools has written.
    tokio::spawn(keep_looking(service.clone()));
    println!(
        "Answering the page with the shop on {}{}, from {}.",
        settings.listen,
        api::ADDRESS,
        settings.shop_folder.display()
    );
    println!(
        "Taking orders on {}{}, {}; at most {} an hour from one visitor or to one address, and {} a day.",
        settings.listen,
        basket::SEND_ADDRESS,
        service
            .mailer
            .as_ref()
            .map_or("but not sending them".to_string(), |mailer| mailer
                .describe("orders")),
        settings.per_hour,
        settings.per_day,
    );
    println!(
        "Taking messages on {}{}, {}; at most {} an hour from one visitor or from one address, and {} a day.",
        settings.listen,
        message::SEND_ADDRESS,
        service
            .messenger
            .as_ref()
            .map_or("but not sending them".to_string(), |messenger| messenger
                .describe("messages")),
        settings.messages_per_hour,
        settings.messages_per_day,
    );
    let served = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(stopped())
    .await;
    if let Err(e) = served {
        eprintln!("shop-orders: {e}");
        std::process::exit(1);
    }
}

/// Everything the service answers: the page's request for the shop, the
/// order panel's orders, the contact page's messages, and Docker's health
/// check.
fn router(service: Arc<Service>) -> Router {
    Router::new()
        .route(api::ADDRESS, get(shop))
        .route(basket::SEND_ADDRESS, post(take_order))
        .route(message::SEND_ADDRESS, post(take_message))
        .route("/health", get(|| async { "ok\n" }))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(service)
}

/// Looks at the shop folder every minute, for as long as the service runs.
/// Reading files would hold up the orders being answered, so each look has a
/// thread of its own.
async fn keep_looking(service: Arc<Service>) {
    let mut every = tokio::time::interval(catalogue::LOOK_EVERY);
    // The first tick comes at once, and the folder has just been read.
    every.tick().await;
    loop {
        every.tick().await;
        let service = service.clone();
        let _ = tokio::task::spawn_blocking(move || service.shelf.look(catalogue::SETTLE)).await;
    }
}

/// Whether the service is answering at `listen`, for Docker's health check.
/// It asks /health in plain HTTP, as the tales service's check does.
fn check(listen: SocketAddr) -> bool {
    let ip = match listen.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    let wait = Duration::from_secs(3);
    let Ok(mut stream) = TcpStream::connect_timeout(&SocketAddr::new(ip, listen.port()), wait)
    else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(wait));
    let _ = stream.set_write_timeout(Some(wait));
    if stream
        .write_all(b"GET /health HTTP/1.0\r\nHost: localhost\r\n\r\n")
        .is_err()
    {
        return false;
    }
    let mut answer = [0_u8; 12];
    stream.read_exact(&mut answer).is_ok() && answer.ends_with(b" 200")
}

/// GET /api/shop: everything the page shows, as JSON. Browsers always ask
/// whether theirs is still current (no-cache), and the answer to that is
/// short: the ETag is the catalogue's revision, so a browser that already
/// has this catalogue is only told so.
async fn shop(State(service): State<Arc<Service>>, headers: HeaderMap) -> Response {
    let robots = (header::HeaderName::from_static("x-robots-tag"), "noindex");
    let Some(held) = service.shelf.held() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-store"),
                robots,
            ],
            "{\"problem\":\"The shop cannot be loaded right now.\"}",
        )
            .into_response();
    };
    let has_it = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|tags| {
            tags.split(',')
                .map(|tag| tag.trim().trim_start_matches("W/"))
                .any(|tag| tag == held.etag || tag == "*")
        });
    let kept = [
        (header::CACHE_CONTROL, "no-cache".to_string()),
        (header::ETAG, held.etag.clone()),
    ];
    if has_it {
        return (StatusCode::NOT_MODIFIED, kept).into_response();
    }
    (
        StatusCode::OK,
        kept,
        [(header::CONTENT_TYPE, "application/json"), robots],
        held.json.clone(),
    )
        .into_response()
}

/// A mailer for `addresses`: one that sends through Postmark, or one that
/// saves the emails in a folder (--save-to). A mistake in the settings stops
/// the service.
fn make_mailer(settings: &Settings, addresses: &Addresses) -> Mailer {
    let made = match &settings.save_to {
        Some(folder) => Mailer::files(addresses, folder.clone(), &settings.stream),
        None => Mailer::postmark(
            addresses,
            settings.token.as_deref().unwrap_or_default(),
            &settings.smtp_host,
            settings.smtp_port,
            &settings.stream,
        ),
    };
    made.unwrap_or_else(|problem| {
        eprintln!("shop-orders: {problem}");
        std::process::exit(1);
    })
}

/// Waits for Docker (or Ctrl-C) to stop the service.
async fn stopped() {
    let interrupt = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = interrupt => {},
        () = terminate => {},
    }
}

impl Service {
    /// The end of the words for an order that wasn't sent.
    fn otherwise(&self) -> &'static str {
        if self.shelf.about().contact.discord.is_some() {
            " Or copy it for Discord."
        } else {
            ""
        }
    }
}

fn answer(status: StatusCode, problem: String) -> (StatusCode, Json<Answer>) {
    (
        status,
        Json(Answer {
            number: None,
            problem: Some(problem),
            reload: false,
        }),
    )
}

/// Where an order came from: the visitor's address as Cloudflare saw it, or
/// as the proxies in front passed it on, or the connection's own.
fn visitor(headers: &HeaderMap, peer: SocketAddr) -> String {
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(|value| {
                value
                    .split(',')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string()
            })
            .filter(|value| !value.is_empty())
    };
    header("cf-connecting-ip")
        .or_else(|| header("x-real-ip"))
        .or_else(|| header("x-forwarded-for"))
        .unwrap_or_else(|| peer.ip().to_string())
}

/// An order number: the shop's initials, the year and month, and four
/// random letters and digits, such as AA-2611-7K3Q. Letters and digits that
/// look alike (0 and O, 1 and I) are left out.
fn order_number(shop_name: &str, now: &clock::UkTime) -> String {
    const CHARS: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
    let initials: String = shop_name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .filter(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_uppercase())
        .take(3)
        .collect();
    let initials = if initials.is_empty() {
        "ORD".to_string()
    } else {
        initials
    };
    let mut random = [0u8; 4];
    if getrandom::fill(&mut random).is_err() {
        random = (clock::now() as u32).to_be_bytes();
    }
    let code: String = random
        .iter()
        .map(|b| CHARS[*b as usize % CHARS.len()] as char)
        .collect();
    format!("{initials}-{:02}{:02}-{code}", now.year % 100, now.month)
}

async fn take_order(
    State(service): State<Arc<Service>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    sent: Result<Json<EmailOrder>, JsonRejection>,
) -> (StatusCode, Json<Answer>) {
    // The page doesn't offer to order while the shop is closed. This is for a
    // page opened before it closed, or anything sent another way.
    if !service.shelf.config().shop.status.takes_orders() {
        println!("Turned an order away: the shop is closed");
        return answer(
            StatusCode::SERVICE_UNAVAILABLE,
            "The shop is closed for orders right now, so this order was not sent.".to_string(),
        );
    }
    let otherwise = service.otherwise();
    let Ok(Json(sent)) = sent else {
        return answer(
            StatusCode::BAD_REQUEST,
            format!("Your order could not be read. Reload the page and try again.{otherwise}"),
        );
    };
    let Some(mailer) = &service.mailer else {
        return answer(
            StatusCode::SERVICE_UNAVAILABLE,
            format!("Sending orders by email is not ready yet.{otherwise}"),
        );
    };
    if !sent.website.trim().is_empty() {
        println!("Turned an order away: the hidden box was filled in, so it's probably from a bot");
        return answer(
            StatusCode::BAD_REQUEST,
            format!("Your order could not be sent.{otherwise}"),
        );
    }

    // The catalogue as it is right now, for the whole of this order: the
    // check, the prices and the receipt all read the same one, even if the
    // folder is read again meanwhile.
    let Some(held) = service.shelf.held() else {
        return answer(
            StatusCode::SERVICE_UNAVAILABLE,
            format!("The shop cannot be loaded right now, so this order was not sent.{otherwise}"),
        );
    };
    let shop = &held.shop;
    let order = match order::check(shop, &sent) {
        Ok(order) => order,
        // The shop has changed under the buyer's page: the panel loads it
        // again, and the buyer checks the order before sending it again.
        Err(refused) if refused.reload => {
            println!("Turned an order away: the shop has changed since its page loaded");
            return (
                StatusCode::CONFLICT,
                Json(Answer {
                    number: None,
                    problem: Some(refused.problem),
                    reload: true,
                }),
            );
        }
        Err(refused) => return answer(StatusCode::BAD_REQUEST, refused.problem),
    };
    let from = visitor(&headers, peer);
    let place = match service.limits.take(&from, &order.email, Instant::now()) {
        Ok(place) => place,
        Err(Reached::Hour) => {
            println!(
                "Turned an order away: too many in the last hour from one visitor or to one address"
            );
            return answer(
                StatusCode::TOO_MANY_REQUESTS,
                format!(
                    "Too many orders have been sent from here, or to this email address, in the last hour. Please try again later.{otherwise}"
                ),
            );
        }
        Err(Reached::Day) => {
            println!("Turned an order away: the shop has taken today's most orders by email");
            return answer(
                StatusCode::TOO_MANY_REQUESTS,
                format!(
                    "The shop has had a lot of orders by email today. Please try again tomorrow.{otherwise}"
                ),
            );
        }
    };

    let now = clock::UkTime::at(clock::now());
    let number = order_number(&shop.shop.name, &now);
    let receipt = receipt::write(shop, &order, &number, &now.written(), &service.assets);
    let buyer = match order.email.parse() {
        Ok(address) => Mailbox::new(Some(order.character.clone()), address),
        Err(_) => {
            service.limits.give_back(place);
            return answer(StatusCode::BAD_REQUEST, basket::EMAIL_LOOK.into());
        }
    };
    let sent = match mailer.message(&receipt, &number, buyer) {
        Ok(message) => {
            mailer
                .send(message, &number, &receipt.html, &receipt.text)
                .await
        }
        Err(problem) => Err(problem),
    };
    match sent {
        Ok(()) => {
            println!(
                "{} order {number} ({}, {})",
                mailer.done(),
                receipt::items_word(order.count()),
                order
                    .totals
                    .in_words()
                    .unwrap_or_else(|| "no prices yet".into())
            );
            (
                StatusCode::OK,
                Json(Answer {
                    number: Some(number),
                    problem: None,
                    reload: false,
                }),
            )
        }
        Err(problem) => {
            service.limits.give_back(place);
            println!("Could not send order {number}: {problem}");
            answer(
                StatusCode::BAD_GATEWAY,
                format!(
                    "Your order could not be sent just now. Please try again in a few minutes.{otherwise}"
                ),
            )
        }
    }
}

fn not_sent(status: StatusCode, problem: &str) -> (StatusCode, Json<Reply>) {
    (
        status,
        Json(Reply {
            sent: false,
            problem: Some(problem.to_string()),
        }),
    )
}

/// A name for a message, for its Message-ID and the service's log: the
/// UK date and time it was sent, and random letters and digits, such as
/// message-20261124-1152-3fa9c1d2.
fn message_reference(now: &clock::UkTime) -> String {
    format!(
        "message-{:04}{:02}{:02}-{:02}{:02}-{}",
        now.year,
        now.month,
        now.day,
        now.hour,
        now.minute,
        mail::random_hex(4)
    )
}

async fn take_message(
    State(service): State<Arc<Service>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    sent: Result<Json<ContactMessage>, JsonRejection>,
) -> (StatusCode, Json<Reply>) {
    let Ok(Json(sent)) = sent else {
        return not_sent(
            StatusCode::BAD_REQUEST,
            "Your message could not be read. Reload the page and try again.",
        );
    };
    let Some(messenger) = &service.messenger else {
        return not_sent(
            StatusCode::SERVICE_UNAVAILABLE,
            "Sending messages is not ready yet.",
        );
    };
    if !sent.website.trim().is_empty() {
        println!(
            "Turned a message away: the hidden box was filled in, so it's probably from a bot"
        );
        return not_sent(StatusCode::BAD_REQUEST, "Your message could not be sent.");
    }
    if let Some((_, problem)) = sent.problem() {
        return not_sent(StatusCode::BAD_REQUEST, problem);
    }
    let message = sent.tidied();

    let from = visitor(&headers, peer);
    let place = match service
        .message_limits
        .take(&from, &message.email, Instant::now())
    {
        Ok(place) => place,
        Err(Reached::Hour) => {
            println!(
                "Turned a message away: too many in the last hour from one visitor or from one address"
            );
            return not_sent(
                StatusCode::TOO_MANY_REQUESTS,
                "Too many messages have been sent from here, or from this email address, in the last hour. Please try again later.",
            );
        }
        Err(Reached::Day) => {
            println!("Turned a message away: the site has taken today's most messages");
            return not_sent(
                StatusCode::TOO_MANY_REQUESTS,
                "The shop has had a lot of messages today. Please try again tomorrow.",
            );
        }
    };

    let now = clock::UkTime::at(clock::now());
    let reference = message_reference(&now);
    let letter = letter::write(
        service.shelf.about(),
        &message,
        &now.written(),
        &service.assets,
    );
    let reply_to = match message.email.parse() {
        Ok(address) => Mailbox::new(Some(message.name.clone()), address),
        Err(_) => {
            service.message_limits.give_back(place);
            return not_sent(StatusCode::BAD_REQUEST, basket::EMAIL_LOOK);
        }
    };
    let sent = match messenger.letter(&letter, &reference, reply_to) {
        Ok(email) => {
            messenger
                .send(email, &reference, &letter.html, &letter.text)
                .await
        }
        Err(problem) => Err(problem),
    };
    match sent {
        Ok(()) => {
            println!("{} {reference} from the contact page", messenger.done());
            (
                StatusCode::OK,
                Json(Reply {
                    sent: true,
                    problem: None,
                }),
            )
        }
        Err(problem) => {
            service.message_limits.give_back(place);
            println!("Could not send {reference}: {problem}");
            not_sent(
                StatusCode::BAD_GATEWAY,
                "Your message could not be sent just now. Please try again in a few minutes.",
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_numbers_read_easily() {
        let now = clock::UkTime {
            year: 2026,
            month: 11,
            day: 23,
            hour: 12,
            minute: 41,
        };
        let number = order_number("Aether & Allure", &now);
        assert_eq!(&number[..8], "AA-2611-");
        assert_eq!(&order_number("The Sample Shop", &now)[..9], "TSS-2611-");
        assert_eq!(number.len(), 12);
        assert!(
            number[8..]
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        );
        assert!(!number[8..].contains(['0', 'O', '1', 'I']));
        assert_eq!(&order_number("The Moonlit Forge", &now)[..4], "TMF-");
        assert_eq!(&order_number("& &", &now)[..4], "ORD-");
    }

    #[test]
    fn the_visitor_is_who_cloudflare_saw() {
        let peer: SocketAddr = "172.18.0.3:40000".parse().unwrap();
        let mut headers = HeaderMap::new();
        assert_eq!(visitor(&headers, peer), "172.18.0.3");
        headers.insert(
            "x-forwarded-for",
            "198.51.100.4, 172.18.0.2".parse().unwrap(),
        );
        assert_eq!(visitor(&headers, peer), "198.51.100.4");
        headers.insert("cf-connecting-ip", "203.0.113.7".parse().unwrap());
        assert_eq!(visitor(&headers, peer), "203.0.113.7");
    }

    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use catalogue::tests::{sample, sample_config, sample_folder};
    use tower::ServiceExt;

    fn service(mailer: Option<Mailer>, per_hour: u32) -> Arc<Service> {
        service_with(mailer, None, per_hour)
    }

    /// A service for the contact page's messages only.
    fn messaging(messenger: Option<Mailer>, per_hour: u32) -> Arc<Service> {
        service_with(None, messenger, per_hour)
    }

    fn service_with(
        mailer: Option<Mailer>,
        messenger: Option<Mailer>,
        per_hour: u32,
    ) -> Arc<Service> {
        on_shelf(
            Shelf::open(sample_folder(), sample_config()),
            mailer,
            messenger,
            per_hour,
        )
    }

    /// A service for the sample shop in the repository
    /// (core/tests/sample-shop), or a copy of it that a test has changed.
    fn on_shelf(
        shelf: Shelf,
        mailer: Option<Mailer>,
        messenger: Option<Mailer>,
        per_hour: u32,
    ) -> Arc<Service> {
        Arc::new(Service {
            shelf,
            mailer,
            limits: Limits::new(per_hour, 20),
            messenger,
            message_limits: Limits::new(per_hour, 20),
            assets: "https://shop.example".into(),
        })
    }

    fn saving(folder: &std::path::Path) -> Mailer {
        let addresses = Addresses {
            shop_name: "The Sample Shop",
            from: "shop@example.com",
            to: "shop@example.com",
            settings: "ORDER_EMAIL",
        };
        Mailer::files(&addresses, folder.to_path_buf(), "outbound").unwrap()
    }

    fn saving_messages(folder: &std::path::Path) -> Mailer {
        let addresses = Addresses {
            shop_name: "The Sample Shop",
            from: "support@example.com",
            to: "support@example.com",
            settings: "CONTACT_EMAIL",
        };
        Mailer::files(&addresses, folder.to_path_buf(), "outbound").unwrap()
    }

    /// An order as a page from before the shop moved to IDs sends it: its
    /// items by name, and nothing about the catalogue it showed. The service
    /// still takes these.
    const ORDER: &str = r#"{"items":[{"name":"Sample Rapier","quantity":2}],
        "own_mats":true,"note":"","character":"Mira Ashwood","world":"Cerberus",
        "email":"mira@example.com","website":""}"#;

    /// An order as the page sends it now: its items by ID, with the
    /// catalogue the page showed and what one of each cost there.
    fn order_now(revision: &str, each: u64) -> String {
        format!(
            r#"{{"revision":"{revision}","items":[{{"id":900001,"quantity":2,"each":{each}}}],
            "own_mats":true,"note":"","character":"Mira Ashwood","world":"Cerberus",
            "email":"mira@example.com","website":""}}"#
        )
    }

    /// Asks the service for `path`, as the page or Docker would. `has` is
    /// the ETag of the copy the browser already has, if any.
    async fn ask(service: &Arc<Service>, path: &str, has: Option<&str>) -> Response {
        let mut request = Request::get(path);
        if let Some(etag) = has {
            request = request.header("if-none-match", etag);
        }
        let request = request.body(Body::empty()).unwrap();
        router(service.clone()).oneshot(request).await.unwrap()
    }

    async fn body(response: Response) -> String {
        let bytes = to_bytes(response.into_body(), 256 * 1024).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    /// Sends `body` to the service as the order panel would, from `from`.
    async fn send(service: &Arc<Service>, body: &str, from: &str) -> (StatusCode, Answer) {
        let mut request = Request::post(basket::SEND_ADDRESS)
            .header("content-type", "application/json")
            .header("cf-connecting-ip", from)
            .body(Body::from(body.to_string()))
            .unwrap();
        let peer: SocketAddr = "172.18.0.3:40000".parse().unwrap();
        request.extensions_mut().insert(ConnectInfo(peer));
        let response = router(service.clone()).oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    /// Sends `body` to the service as the contact page would, from `from`.
    async fn send_message(service: &Arc<Service>, body: &str, from: &str) -> (StatusCode, Reply) {
        let mut request = Request::post(message::SEND_ADDRESS)
            .header("content-type", "application/json")
            .header("cf-connecting-ip", from)
            .body(Body::from(body.to_string()))
            .unwrap();
        let peer: SocketAddr = "172.18.0.3:40000".parse().unwrap();
        request.extensions_mut().insert(ConnectInfo(peer));
        let response = router(service.clone()).oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    fn folder() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("shop-orders-service-{}", mail::random_hex(4)))
    }

    const MESSAGE: &str = r#"{"name":" Mira Ashwood ","email":"mira@example.com",
        "subject":"Question about my order","message":"Hello!\n\nCan you craft a rapier?",
        "website":""}"#;

    /// The emails saved in `folder`, by name.
    fn saved(folder: &std::path::Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[tokio::test]
    async fn an_order_is_emailed_and_numbered() {
        let folder = folder();
        let service = service(Some(saving(&folder)), 3);
        let (status, answer) = send(&service, ORDER, "203.0.113.7").await;
        assert_eq!(status, StatusCode::OK);
        let number = answer.number.unwrap();
        assert!(number.starts_with("TSS-"));
        assert!(!answer.reload);
        let email = std::fs::read_to_string(folder.join(format!("{number}.eml"))).unwrap();
        // To the shop only, with replies going to the buyer.
        assert!(email.contains("Reply-To: \"Mira Ashwood\" <mira@example.com>"));
        assert!(!email.contains("\r\nCc:"), "{email}");
        let text = std::fs::read_to_string(folder.join(format!("{number}.txt"))).unwrap();
        // Priced by the service, with the buyer's materials.
        assert!(text.contains("2 \u{d7} 90,000 gil = 180,000 gil"), "{text}");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn bots_and_broken_orders_are_turned_away() {
        let folder = folder();
        let service = service(Some(saving(&folder)), 3);
        let trap = ORDER.replace(r#""website":"""#, r#""website":"https://spam.example""#);
        let (status, answer) = send(&service, &trap, "203.0.113.7").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(answer.problem.unwrap().ends_with("Or copy it for Discord."));
        let (status, answer) = send(&service, "{not json", "203.0.113.7").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            answer
                .problem
                .unwrap()
                .starts_with("Your order could not be read.")
        );
        let wrong = ORDER.replace("Mira Ashwood", "Mira");
        let (status, answer) = send(&service, &wrong, "203.0.113.7").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(answer.problem.unwrap().contains("first and last name"));
        // Nothing was sent.
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn the_limits_hold() {
        let folder = folder();
        let service = service(Some(saving(&folder)), 1);
        assert_eq!(send(&service, ORDER, "203.0.113.7").await.0, StatusCode::OK);
        let (status, answer) = send(&service, ORDER, "198.51.100.4").await;
        // Another visitor, but the same email address.
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert!(answer.problem.unwrap().contains("in the last hour"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// A service whose shop is open, busy or closed, as SHOP_STATUS sets it.
    fn with_status(
        mailer: Option<Mailer>,
        messenger: Option<Mailer>,
        status: api::Status,
    ) -> Arc<Service> {
        let mut config = sample_config();
        config.shop.status = status;
        on_shelf(Shelf::open(sample_folder(), config), mailer, messenger, 3)
    }

    #[tokio::test]
    async fn a_closed_shop_turns_orders_away() {
        let folder = folder();
        let closed = with_status(
            Some(saving(&folder)),
            Some(saving_messages(&folder)),
            api::Status::Closed,
        );
        let (status, answer) = send(&closed, ORDER, "203.0.113.7").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            answer.problem.as_deref(),
            Some("The shop is closed for orders right now, so this order was not sent.")
        );
        assert!(saved(&folder).is_empty());
        // Messages from the contact page still go through.
        assert_eq!(
            send_message(&closed, MESSAGE, "203.0.113.7").await.0,
            StatusCode::OK
        );
        // The page still gets the shop, and is told it's closed.
        let response = ask(&closed, api::ADDRESS, None).await;
        assert_eq!(response.status(), StatusCode::OK);
        let shop: api::Shop = serde_json::from_str(&body(response).await).unwrap();
        assert_eq!(shop.shop.status, api::Status::Closed);
        // A busy shop still takes orders.
        let busy = with_status(Some(saving(&folder)), None, api::Status::Busy);
        assert_eq!(send(&busy, ORDER, "203.0.113.7").await.0, StatusCode::OK);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn the_page_is_sent_the_shop() {
        let service = service(None, 3);
        let response = ask(&service, api::ADDRESS, None).await;
        assert_eq!(response.status(), StatusCode::OK);
        let header = |name: &str| response.headers()[name].to_str().unwrap().to_string();
        assert_eq!(header("content-type"), "application/json");
        // Browsers always ask whether theirs is still current.
        assert_eq!(header("cache-control"), "no-cache");
        assert_eq!(header("x-robots-tag"), "noindex");
        let etag = header("etag");

        let json = body(response).await;
        // Byte for byte the answer shop-core's own test makes for the sample
        // shop, which the site's tests read their shop from.
        assert_eq!(
            format!("{json}\n"),
            include_str!("../../core/tests/sample-shop.json")
        );
        let shop: api::Shop = serde_json::from_str(&json).unwrap();
        assert_eq!(shop, sample());
        assert_eq!(etag, format!("\"{}\"", shop.revision));
        assert_eq!(shop.items.len(), 7);
        // Everything the page shows about an item, and nothing it doesn't:
        // no floor, no market details, no file path.
        assert!(json.contains(
            r#"{"id":900005,"name":"Sample Gemdraught","category":"consumables","standard":4500,"own_mats":900,"ready":0,"hq":true,"lodestone":"0000000000e","icon":20710,"stack":999,"yields":3}"#
        ), "{json}");
        for private in ["min_price", "universalis", "stock/", "Sample Shield"] {
            assert!(!json.contains(private), "{private}");
        }

        // A browser that has this catalogue is only told it's current.
        for has in [
            etag.clone(),
            format!("W/{etag}"),
            format!("\"old\", {etag}"),
        ] {
            let response = ask(&service, api::ADDRESS, Some(&has)).await;
            assert_eq!(response.status(), StatusCode::NOT_MODIFIED, "{has}");
            assert_eq!(response.headers()["etag"].to_str().unwrap(), etag);
            assert!(body(response).await.is_empty());
        }
        // One with an older catalogue gets the new one.
        let response = ask(&service, api::ADDRESS, Some("\"0123456789abcdef\"")).await;
        assert_eq!(response.status(), StatusCode::OK);

        let response = ask(&service, "/health", None).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body(response).await, "ok\n");
    }

    #[tokio::test]
    async fn an_order_from_the_page_as_it_is_now() {
        let folder = folder();
        let service = service(Some(saving(&folder)), 3);
        let revision = sample().revision;
        let (status, answer) = send(&service, &order_now(&revision, 90_000), "203.0.113.7").await;
        assert_eq!(status, StatusCode::OK);
        let number = answer.number.unwrap();
        let text = std::fs::read_to_string(folder.join(format!("{number}.txt"))).unwrap();
        assert!(text.contains("2 \u{d7} 90,000 gil = 180,000 gil"), "{text}");
        // The receipt says which catalogue the page showed.
        assert!(
            text.contains(&format!("  Page       Catalogue {revision}\n")),
            "{text}"
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn an_order_from_a_stale_page_is_sent_back_to_be_checked() {
        let folder = folder();
        let shop_folder = catalogue::tests::copy("stale-page");
        let service = on_shelf(
            Shelf::open(shop_folder.clone(), sample_config()),
            Some(saving(&folder)),
            None,
            3,
        );
        // The page loads the shop. Then shop-tools writes new prices for
        // the Rapier, and the service picks them up.
        let page = service.shelf.held().unwrap().shop.revision.clone();
        let rapier = shop_folder.join("stock/arms/sample-rapier.toml");
        let text = std::fs::read_to_string(&rapier).unwrap();
        std::fs::write(
            &rapier,
            text.replace("own_mats = 90_000", "own_mats = 95_000"),
        )
        .unwrap();
        service.shelf.look(Duration::ZERO);

        // The buyer's order has the old price: nothing is sent, and the
        // panel is told to load the shop again.
        let (status, answer) = send(&service, &order_now(&page, 90_000), "203.0.113.7").await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(answer.reload);
        assert!(answer.number.is_none());
        assert!(answer.problem.unwrap().contains("has changed since"));
        assert!(saved(&folder).is_empty());

        // An order for something that hasn't changed still goes through
        // from that same page, and the refused one didn't count towards the
        // limits.
        let other = order_now(&page, 240_000).replace("900001", "900002");
        let other = other.replace("\"own_mats\":true", "\"own_mats\":false");
        assert_eq!(
            send(&service, &other, "203.0.113.7").await.0,
            StatusCode::OK
        );
        // And so does the Rapier, once the buyer has seen the new price.
        let now = service.shelf.held().unwrap().shop.revision.clone();
        let (status, answer) = send(&service, &order_now(&now, 95_000), "203.0.113.7").await;
        assert_eq!(status, StatusCode::OK, "{answer:?}");
        let number = answer.number.unwrap();
        let text = std::fs::read_to_string(folder.join(format!("{number}.txt"))).unwrap();
        assert!(text.contains("2 \u{d7} 95,000 gil = 190,000 gil"), "{text}");
        std::fs::remove_dir_all(folder).unwrap();
        std::fs::remove_dir_all(shop_folder).unwrap();
    }

    #[tokio::test]
    async fn without_a_catalogue_it_says_so() {
        let folder = folder();
        let shop_folder = catalogue::tests::copy("no-catalogue");
        std::fs::write(shop_folder.join("stock.toml"), "[stock").unwrap();
        let service = on_shelf(
            Shelf::open(shop_folder.clone(), sample_config()),
            Some(saving(&folder)),
            Some(saving_messages(&folder)),
            3,
        );
        let response = ask(&service, api::ADDRESS, None).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert!(body(response).await.contains("cannot be loaded"));
        let (status, answer) = send(&service, ORDER, "203.0.113.7").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            answer.problem.as_deref(),
            Some(
                "The shop cannot be loaded right now, so this order was not sent. Or copy it for Discord."
            )
        );
        // Messages need no catalogue.
        assert_eq!(
            send_message(&service, MESSAGE, "203.0.113.7").await.0,
            StatusCode::OK
        );
        std::fs::remove_dir_all(folder).unwrap();
        std::fs::remove_dir_all(shop_folder).unwrap();
    }

    #[tokio::test]
    async fn without_its_settings_it_says_so() {
        let (status, answer) = send(&service(None, 3), ORDER, "203.0.113.7").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        let words = answer.problem.unwrap();
        assert_eq!(
            words,
            "Sending orders by email is not ready yet. Or copy it for Discord."
        );
    }

    #[tokio::test]
    async fn a_message_is_emailed_with_replies_to_the_visitor() {
        let folder = folder();
        let service = messaging(Some(saving_messages(&folder)), 3);
        let (status, reply) = send_message(&service, MESSAGE, "203.0.113.7").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            reply,
            Reply {
                sent: true,
                problem: None
            }
        );
        let names = saved(&folder);
        assert_eq!(names.len(), 3, "{names:?}");
        let eml = names.iter().find(|name| name.ends_with(".eml")).unwrap();
        assert!(eml.starts_with("message-"), "{eml}");
        let email = std::fs::read_to_string(folder.join(eml)).unwrap();
        for header in [
            "<support@example.com>\r\nTo: ",
            "Reply-To: \"Mira Ashwood\" <mira@example.com>\r\n",
            "Subject: Question about my order\r\n",
            "X-PM-Tag: contact\r\n",
        ] {
            assert!(email.contains(header), "missing {header:?} in\n{email}");
        }
        assert!(!email.contains("Cc:"));
        let text = std::fs::read_to_string(folder.join(eml.replace(".eml", ".txt"))).unwrap();
        assert!(
            text.contains("MESSAGE\n  Hello!\n\n  Can you craft a rapier?\n"),
            "{text}"
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn bots_and_broken_messages_are_turned_away() {
        let folder = folder();
        let service = messaging(Some(saving_messages(&folder)), 3);
        let trap = MESSAGE.replace(r#""website":"""#, r#""website":"https://spam.example""#);
        let (status, reply) = send_message(&service, &trap, "203.0.113.7").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            reply.problem.as_deref(),
            Some("Your message could not be sent.")
        );
        let (status, reply) = send_message(&service, "{not json", "203.0.113.7").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            reply
                .problem
                .unwrap()
                .starts_with("Your message could not be read.")
        );
        let nameless = MESSAGE.replace(" Mira Ashwood ", " ");
        let (status, reply) = send_message(&service, &nameless, "203.0.113.7").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(reply.problem.as_deref(), Some("Enter your name."));
        assert!(!reply.sent);
        // Nothing was sent, and nothing counted towards the limits.
        assert!(saved(&folder).is_empty());
        assert_eq!(
            send_message(&service, MESSAGE, "203.0.113.7").await.0,
            StatusCode::OK
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn messages_have_limits_of_their_own() {
        let folder = folder();
        let service = service_with(Some(saving(&folder)), Some(saving_messages(&folder)), 1);
        assert_eq!(
            send_message(&service, MESSAGE, "203.0.113.7").await.0,
            StatusCode::OK
        );
        // Another visitor, but the same address to reply to.
        let (status, reply) = send_message(&service, MESSAGE, "198.51.100.4").await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert!(reply.problem.unwrap().contains("in the last hour"));
        // The first visitor again, with another address.
        let other = MESSAGE.replace("mira@example.com", "mira.ashwood@example.com");
        assert_eq!(
            send_message(&service, &other, "203.0.113.7").await.0,
            StatusCode::TOO_MANY_REQUESTS
        );
        // Orders are counted apart from messages.
        assert_eq!(send(&service, ORDER, "203.0.113.7").await.0, StatusCode::OK);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn without_its_settings_the_contact_page_says_so() {
        // Orders can be ready while messages aren't.
        let folder = folder();
        let service = service(Some(saving(&folder)), 3);
        let (status, reply) = send_message(&service, MESSAGE, "203.0.113.7").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            reply.problem.as_deref(),
            Some("Sending messages is not ready yet.")
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn message_references_read_easily() {
        let now = clock::UkTime {
            year: 2026,
            month: 11,
            day: 24,
            hour: 9,
            minute: 5,
        };
        let reference = message_reference(&now);
        assert_eq!(&reference[..22], "message-20261124-0905-");
        assert_eq!(reference.len(), 30);
    }

    #[test]
    fn the_shop_loads_with_its_examples() {
        // The sample shop is a sample (demo = true), so a contact that .env
        // doesn't set shows its example.
        let shop = sample();
        assert!(!shop.items.is_empty());
        assert_eq!(shop.contact.discord.as_deref(), Some("your.discord.name"));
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
    }

    /// compose.yaml's lines for one service.
    fn service_lines(compose: &str, name: &str) -> String {
        let mut lines = compose
            .lines()
            .skip_while(|line| *line != format!("  {name}:"));
        let mut part: Vec<&str> = lines.next().into_iter().collect();
        assert!(!part.is_empty(), "compose.yaml has no {name} service");
        part.extend(lines.take_while(|line| line.is_empty() || line.starts_with("    ")));
        part.join("\n") + "\n"
    }

    /// The server gives this service every `${SHOP_…}` value shop.toml uses
    /// and both status settings, mounts the shop folder where the images
    /// look for it, and passes the page's three requests on to it. The site
    /// itself is given nothing about the shop.
    #[test]
    fn the_server_hands_the_service_the_shop() {
        let compose = include_str!("../../compose.yaml");
        let orders = service_lines(compose, "orders");
        // With nothing set, the sample shop names every value it uses.
        let names = sample().unset;
        assert!(!names.is_empty());
        let settings = shop_core::config::SETTINGS.map(String::from);
        for name in names.into_iter().chain(settings) {
            assert!(
                orders.contains(&format!("      {name}: ${{{name}:-}}\n")),
                "compose.yaml doesn't pass {name} to the orders service: add `{name}: ${{{name}:-}}` under its environment"
            );
        }
        let site = service_lines(compose, "site");
        assert!(
            !site.contains("SHOP_") && !site.contains("shop-data"),
            "{site}"
        );

        // Only the prices service can write to the shop folder.
        let read_only = "      - ./shop-data:/shop-data:ro\n";
        assert!(orders.contains(read_only));
        assert!(service_lines(compose, "tales").contains(read_only));
        let prices = service_lines(compose, "prices");
        assert!(prices.contains("      - ./shop-data:/shop-data\n"));
        assert!(prices.contains(r#""--every-days", "7", "/shop-data"]"#));
        let dockerfile = include_str!("../../Dockerfile");
        assert!(dockerfile.contains(r#"CMD ["--listen", "0.0.0.0:8080", "/shop-data"]"#));
        assert!(!dockerfile.contains("shop.toml /app"));
        assert!(
            orders.contains(r#"["CMD", "shop-orders", "--check", "--listen", "0.0.0.0:8080"]"#)
        );

        let nginx = include_str!("../../deploy/nginx.conf");
        let trunk = include_str!("../../Trunk.toml");
        for address in [api::ADDRESS, basket::SEND_ADDRESS, message::SEND_ADDRESS] {
            assert!(
                nginx.contains(&format!("location = {address} {{")),
                "deploy/nginx.conf doesn't pass {address} on"
            );
            assert!(
                trunk.contains(&format!("backend = \"http://127.0.0.1:8081{address}\"")),
                "Trunk.toml doesn't pass {address} on"
            );
        }
        // nginx leaves the shop's own caching words alone.
        assert!(nginx.contains(r#""~^/api/shop$""#));
    }

    #[test]
    fn the_health_check_asks_the_service_itself() {
        // Nothing is listening here.
        assert!(!check("127.0.0.1:9".parse().unwrap()));
        // Something answers 200 to GET /health, on every address.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let answering = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut asked = [0_u8; 16];
            stream.read_exact(&mut asked).unwrap();
            assert_eq!(&asked, b"GET /health HTTP");
            stream
                .write_all(b"HTTP/1.0 200 OK\r\ncontent-length: 3\r\n\r\nok\n")
                .unwrap();
        });
        assert!(check(format!("0.0.0.0:{port}").parse().unwrap()));
        answering.join().unwrap();
    }
}
